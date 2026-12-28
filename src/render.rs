//! 描画。Direct2D の DC レンダーターゲットで 32bpp DIB に描き、
//! `UpdateLayeredWindow` でピクセル単位のアルファ付きでウィンドウに反映する。
//! アルファ 0 の部分は表示されず、クリックも下のウィンドウへ抜ける。

use std::ffi::c_void;

use windows::core::{w, Interface, Result, PCWSTR};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{BOOL, COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

use crate::icons::IconImage;
use crate::layout::RectF;

pub struct Renderer {
    factory: ID2D1Factory,
    dwrite: IDWriteFactory,
    rt: Option<ID2D1DCRenderTarget>,
    ctx: Option<ID2D1DeviceContext>,
    /// 今描いている先（ふだんは rt。`render_layer` の間は画像の描画先）
    cur: Option<ID2D1RenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
    /// レンダーターゲットを作り直すたびに増える（ビットマップの作り直しの判定用）
    pub generation: u64,
    mem_dc: HDC,
    dib: HBITMAP,
    /// DIB のピクセル（上から下、幅 cap.0）
    bits: *mut u8,
    old: HGDIOBJ,
    cap: (i32, i32),
    /// レンダーターゲットを今の DIB につないであるか
    bound: bool,
    label: Option<IDWriteTextFormat>,
    label_px: f32,
    label_font: String,
    label_weight: i32,
    origin: (f32, f32),
    /// 直前のラベルのレイアウト（文字列、レイアウト、幅、高さ）
    label_last: Option<(String, IDWriteTextLayout, f32, f32)>,
    /// 描いておいたラベルの画像
    label_bmp: Option<LabelBitmap>,
}

/// 縁取りと影まで描いたラベルの画像。条件が同じ間は使い回す。
struct LabelBitmap {
    text: String,
    style: crate::theme::LabelStyle,
    /// 倍率、文字サイズ、背景の幅と高さ、背景の中の文字の位置（横・縦）
    dims: [f32; 6],
    /// フォントの名前と太さ
    font: (String, i32),
    gen: u64,
    bmp: ID2D1Bitmap,
    /// 背景の図形の外側に取った余白（縁取りと影の分）
    pad: f32,
    size: (f32, f32),
}

/// 2 つの変換をつなぐ（先に a、次に b）。
pub fn mul(a: &Matrix3x2, b: &Matrix3x2) -> Matrix3x2 {
    Matrix3x2 {
        M11: a.M11 * b.M11 + a.M12 * b.M21,
        M12: a.M11 * b.M12 + a.M12 * b.M22,
        M21: a.M21 * b.M11 + a.M22 * b.M21,
        M22: a.M21 * b.M12 + a.M22 * b.M22,
        M31: a.M31 * b.M11 + a.M32 * b.M21 + b.M31,
        M32: a.M31 * b.M12 + a.M32 * b.M22 + b.M32,
    }
}

fn color(rgb: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
        g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
        b: (rgb & 0xFF) as f32 / 255.0,
        a,
    }
}

fn rect(r: &RectF) -> D2D_RECT_F {
    D2D_RECT_F { left: r.l, top: r.t, right: r.r, bottom: r.b }
}

/// 上から下の 32bpp の情報（DIB の作成と、画素の読み取りに使う）。
pub fn bmi32(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// 描画先の 32bpp の DIB を作る。ハンドルとピクセルの先頭を返す。
pub fn create_dib(dc: HDC, w: i32, h: i32) -> Option<(HBITMAP, *mut u8)> {
    let mut bits: *mut c_void = std::ptr::null_mut();
    let dib = unsafe { CreateDIBSection(dc, &bmi32(w, h), DIB_RGB_COLORS, &mut bits, None, 0) }.ok()?;
    Some((dib, bits as *mut u8))
}

/// 解放済みでヒープに残っている領域を Windows へ返す。
fn compact_heaps() {
    #[repr(C)]
    struct OptimizeResources {
        version: u32,
        flags: u32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn HeapSetInformation(heap: *mut c_void, class: i32, info: *const c_void, len: usize) -> i32;
    }
    const HEAP_OPTIMIZE_RESOURCES: i32 = 3;
    let info = OptimizeResources { version: 1, flags: 0 };
    unsafe {
        // ヒープを指定しなければ、プロセスのすべてのヒープが対象。失敗しても動作に影響はない
        HeapSetInformation(std::ptr::null_mut(), HEAP_OPTIMIZE_RESOURCES, &info as *const _ as *const c_void, std::mem::size_of::<OptimizeResources>());
    }
}

impl Renderer {
    pub fn new() -> Result<Self> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mem_dc = CreateCompatibleDC(None);
            Ok(Renderer {
                factory,
                dwrite,
                rt: None,
                ctx: None,
                cur: None,
                brush: None,
                generation: 0,
                mem_dc,
                dib: HBITMAP::default(),
                bits: std::ptr::null_mut(),
                old: HGDIOBJ::default(),
                cap: (0, 0),
                bound: false,
                label: None,
                label_px: 14.0,
                label_font: crate::theme::DEFAULT_FONT.to_string(),
                label_weight: 700,
                origin: (0.0, 0.0),
                label_last: None,
                label_bmp: None,
            })
        }
    }

    /// ラベルの文字（フォント、太さ、大きさ）。変わったときだけ作り直す。
    pub fn set_label_font(&mut self, font: &str, weight: i32, px: f32) {
        if (self.label_px - px).abs() > 0.01 || self.label_font != font || self.label_weight != weight {
            self.label_px = px;
            self.label_font = font.to_string();
            self.label_weight = weight;
            self.label = None;
            self.label_last = None;
            self.label_bmp = None;
        }
    }

    fn ensure_rt(&mut self) -> Result<()> {
        if self.rt.is_some() {
            return Ok(());
        }
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            // 小さな画像を描くだけなので、GPU ドライバーを読み込まないソフトウェア描画で軽くする
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        unsafe {
            let rt = self.factory.CreateDCRenderTarget(&props)?;
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            self.brush = Some(rt.CreateSolidColorBrush(&color(0xFFFFFF, 1.0), None)?);
            self.ctx = rt.cast::<ID2D1DeviceContext>().ok();
            self.cur = rt.cast::<ID2D1RenderTarget>().ok();
            self.rt = Some(rt);
        }
        self.bound = false;
        self.generation += 1;
        Ok(())
    }

    /// 検証用（`--mem-report`）: 描画先の DIB と、描いておいたラベルの画像のバイト数。
    pub fn mem_bytes(&self) -> (usize, usize) {
        let dib = (self.cap.0.max(0) as usize) * (self.cap.1.max(0) as usize) * 4;
        let label = self.label_bmp.as_ref().map_or(0, |l| bitmap_bytes(&l.bmp));
        (dib, label)
    }

    /// 描画の作業領域を手放す（次の描画で作り直す）。画面に出ている内容はそのまま残る。
    /// 作ったビットマップも作業領域を抱えているので、呼ぶ側で一緒に捨てること。
    pub fn release(&mut self) {
        self.label_last = None;
        self.label_bmp = None;
        self.brush = None;
        self.ctx = None;
        self.cur = None;
        self.rt = None;
        // 文字の描画などのキャッシュはファクトリーが持っているので、作り直して手放す
        if let Ok(f) = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) } {
            self.factory = f;
        }
        if !self.dib.is_invalid() {
            unsafe {
                SelectObject(self.mem_dc, self.old);
                let _ = DeleteObject(HGDIOBJ(self.dib.0));
            }
            self.dib = HBITMAP::default();
            self.bits = std::ptr::null_mut();
            self.cap = (0, 0);
        }
        compact_heaps();
    }

    fn ensure_dib(&mut self, w: i32, h: i32) -> Result<()> {
        if w <= self.cap.0 && h <= self.cap.1 && !self.dib.is_invalid() {
            return Ok(());
        }
        let cw = w.max(self.cap.0).max(1) + 64;
        let ch = h.max(self.cap.1).max(1) + 64;
        unsafe {
            let (dib, bits) = create_dib(self.mem_dc, cw, ch).ok_or_else(windows::core::Error::from_win32)?;
            let prev = SelectObject(self.mem_dc, HGDIOBJ(dib.0));
            if self.dib.is_invalid() {
                self.old = prev;
            } else {
                let _ = DeleteObject(HGDIOBJ(self.dib.0));
            }
            self.dib = dib;
            self.bits = bits;
            self.cap = (cw, ch);
            self.bound = false;
        }
        Ok(())
    }

    /// 描画を始める。`origin` はウィンドウ左上のスクリーン座標（以降の描画はスクリーン座標で指定する）。
    pub fn begin(&mut self, origin: (i32, i32), w: i32, h: i32) -> Result<()> {
        self.ensure_rt()?;
        self.ensure_dib(w, h)?;
        self.origin = (origin.0 as f32, origin.1 as f32);
        let rt = self.rt.as_ref().unwrap();
        unsafe {
            // つなぎ直しは 1 コマの描画と同じくらい重いので、DIB 全体に 1 度だけつなぎ、描く範囲は切り抜きで決める
            if !self.bound {
                rt.BindDC(self.mem_dc, &RECT { left: 0, top: 0, right: self.cap.0, bottom: self.cap.1 })?;
                self.bound = true;
            }
            rt.BeginDraw();
            rt.SetTransform(&Matrix3x2::identity());
            // `end` で戻す
            rt.PushAxisAlignedClip(&D2D_RECT_F { left: 0.0, top: 0.0, right: w as f32, bottom: h as f32 }, D2D1_ANTIALIAS_MODE_ALIASED);
            rt.SetTransform(&Matrix3x2::translation(-self.origin.0, -self.origin.1));
            rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
        }
        Ok(())
    }

    /// `w`x`h` px の透明な画像に `draw` で描き、その画像を返す（毎フレーム同じものを描く部分を使い回すため）。
    /// `draw` の中の座標は画像の左上が (0, 0)。描画中（`begin` と `end` の間）に呼んでよい。
    pub fn render_layer(&mut self, w: u32, h: u32, draw: impl FnOnce(&Renderer)) -> Option<ID2D1Bitmap> {
        let rt = self.rt.as_ref()?;
        let sz = D2D_SIZE_F { width: w.max(1) as f32, height: h.max(1) as f32 };
        let t = unsafe { rt.CreateCompatibleRenderTarget(Some(&sz), None, None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE).ok()? };
        let saved_cur = self.cur.replace(t.cast::<ID2D1RenderTarget>().ok()?);
        let saved_ctx = self.ctx.take();
        let saved_origin = std::mem::replace(&mut self.origin, (0.0, 0.0));
        unsafe {
            t.BeginDraw();
            t.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
            t.SetTransform(&Matrix3x2::identity());
        }
        draw(&*self);
        let ok = unsafe { t.EndDraw(None, None).is_ok() };
        self.cur = saved_cur;
        self.ctx = saved_ctx;
        self.origin = saved_origin;
        if !ok {
            return None;
        }
        unsafe { t.GetBitmap().ok() }
    }

    /// 以降の描画を、ローカル座標 → スクリーン座標の変換 `m` で行う。
    pub fn set_local(&self, m: &Matrix3x2) {
        if let Some(rt) = self.cur.as_ref() {
            let t = mul(m, &Matrix3x2::translation(-self.origin.0, -self.origin.1));
            unsafe { rt.SetTransform(&t) };
        }
    }

    /// 変換をスクリーン座標に戻す。
    pub fn reset_local(&self) {
        self.set_local(&Matrix3x2::identity());
    }

    /// 以降の描画を `r` の中だけに出す。必ず `pop_clip` と組で使う。
    pub fn push_clip(&self, r: &RectF) {
        if let Some(rt) = self.cur.as_ref() {
            unsafe { rt.PushAxisAlignedClip(&D2D_RECT_F { left: r.l, top: r.t, right: r.r, bottom: r.b }, D2D1_ANTIALIAS_MODE_ALIASED) };
        }
    }

    pub fn pop_clip(&self) {
        if let Some(rt) = self.cur.as_ref() {
            unsafe { rt.PopAxisAlignedClip() };
        }
    }

    /// 図形の縁のアンチエイリアス（9 分割画像のつなぎ目に隙間を出さないため、切れるようにする）。
    pub fn set_antialias(&self, on: bool) {
        if let Some(rt) = self.cur.as_ref() {
            let m = if on { D2D1_ANTIALIAS_MODE_PER_PRIMITIVE } else { D2D1_ANTIALIAS_MODE_ALIASED };
            unsafe { rt.SetAntialiasMode(m) };
        }
    }

    /// 2 色の線形グラデーションのブラシ（`p0` が `c0`、`p1` が `c1`）。
    fn linear_brush(&self, p0: (f32, f32), c0: u32, a0: f32, p1: (f32, f32), c1: u32, a1: f32) -> Option<ID2D1LinearGradientBrush> {
        let rt = self.cur.as_ref()?;
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: color(c0, a0) },
            D2D1_GRADIENT_STOP { position: 1.0, color: color(c1, a1) },
        ];
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: D2D_POINT_2F { x: p0.0, y: p0.1 },
            endPoint: D2D_POINT_2F { x: p1.0, y: p1.1 },
        };
        unsafe {
            let coll = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
            rt.CreateLinearGradientBrush(&props, None, &coll).ok()
        }
    }

    /// 2 色の線形グラデーションで角丸矩形を塗る。
    #[allow(clippy::too_many_arguments)]
    pub fn fill_round_linear(&self, r: &RectF, radius: f32, p0: (f32, f32), c0: u32, a0: f32, p1: (f32, f32), c1: u32, a1: f32) {
        let (Some(rt), Some(brush)) = (self.cur.as_ref(), self.linear_brush(p0, c0, a0, p1, c1, a1)) else { return };
        unsafe {
            let rr = D2D1_ROUNDED_RECT { rect: rect(r), radiusX: radius, radiusY: radius };
            rt.FillRoundedRectangle(&rr, &brush);
        }
    }

    pub fn draw_line(&self, p0: (f32, f32), p1: (f32, f32), rgb: u32, a: f32, width: f32) {
        let (Some(rt), Some(b)) = (self.cur.as_ref(), self.brush(rgb, a)) else { return };
        unsafe {
            rt.DrawLine(D2D_POINT_2F { x: p0.0, y: p0.1 }, D2D_POINT_2F { x: p1.0, y: p1.1 }, b, width, None);
        }
    }

    /// 描画を終える。デバイスが失われたら false（次の描画で作り直す）。
    pub fn end(&mut self) -> bool {
        let Some(rt) = self.rt.as_ref() else { return false };
        let r = unsafe {
            rt.PopAxisAlignedClip();
            rt.EndDraw(None, None)
        };
        if r.is_err() {
            crate::log!("EndDraw に失敗: {:?}（レンダーターゲットを作り直します）", r);
            self.rt = None;
            self.ctx = None;
            self.cur = None;
            self.brush = None;
            return false;
        }
        true
    }

    /// 直前に描いた内容（左上 w x h）を画像として取り出す（乗算済み BGRA）。
    pub fn pixels(&self, w: i32, h: i32) -> Option<IconImage> {
        if self.bits.is_null() || w <= 0 || h <= 0 || w > self.cap.0 || h > self.cap.1 {
            return None;
        }
        unsafe {
            let _ = GdiFlush();
            let stride = self.cap.0 as usize * 4;
            let mut data = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h as usize {
                let row = std::slice::from_raw_parts(self.bits.add(y * stride), w as usize * 4);
                data.extend_from_slice(row);
            }
            Some(IconImage { w: w as u32, h: h as u32, data })
        }
    }

    pub fn present(&self, hwnd: HWND, x: i32, y: i32, w: i32, h: i32) {
        self.present_alpha(hwnd, x, y, w, h, 255);
    }

    /// 全体の不透明度 `alpha` を掛けて反映する（フェード用）。
    pub fn present_alpha(&self, hwnd: HWND, x: i32, y: i32, w: i32, h: i32, alpha: u8) {
        unsafe {
            let screen = GetDC(None);
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let r = UpdateLayeredWindow(
                hwnd,
                screen,
                Some(&POINT { x, y }),
                Some(&SIZE { cx: w, cy: h }),
                self.mem_dc,
                Some(&POINT { x: 0, y: 0 }),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            if let Err(e) = r {
                crate::log!("UpdateLayeredWindow に失敗: {e}");
            }
            ReleaseDC(None, screen);
        }
    }

    fn brush(&self, rgb: u32, a: f32) -> Option<&ID2D1SolidColorBrush> {
        let b = self.brush.as_ref()?;
        unsafe { b.SetColor(&color(rgb, a)) };
        Some(b)
    }

    pub fn fill_round(&self, r: &RectF, radius: f32, rgb: u32, a: f32) {
        let (Some(rt), Some(b)) = (self.cur.as_ref(), self.brush(rgb, a)) else { return };
        let rr = D2D1_ROUNDED_RECT { rect: rect(r), radiusX: radius, radiusY: radius };
        unsafe { rt.FillRoundedRectangle(&rr, b) };
    }

    pub fn stroke_round(&self, r: &RectF, radius: f32, rgb: u32, a: f32, width: f32) {
        let (Some(rt), Some(b)) = (self.cur.as_ref(), self.brush(rgb, a)) else { return };
        let h = width / 2.0;
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: r.l + h, top: r.t + h, right: r.r - h, bottom: r.b - h },
            radiusX: (radius - h).max(0.0),
            radiusY: (radius - h).max(0.0),
        };
        unsafe { rt.DrawRoundedRectangle(&rr, b, width, None) };
    }

    /// ハイライト（塗りと縁取り）を `r` に描く。`level` は現れ具合（0〜1）、`s` は表示倍率。
    pub fn highlight(&self, r: &RectF, h: &crate::theme::Highlight, pressed: bool, level: f32, s: f32) {
        if r.w() <= 0.0 || r.h() <= 0.0 {
            return;
        }
        let radius = h.radius as f32 * s;
        if h.fill && h.gradient {
            self.fill_round_linear(r, radius, (r.l, r.t), h.color, h.alpha(h.op, pressed) * level, (r.l, r.b), h.color2, h.alpha(h.op2, pressed) * level);
        } else if h.fill && h.op > 0 {
            self.fill_round(r, radius, h.color, h.alpha(h.op, pressed) * level);
        }
        if h.border_w > 0 && h.border_op > 0 {
            // 細い縁が小さな表示倍率で消えないように、1 px は残す
            self.stroke_round(r, radius, h.border, h.alpha(h.border_op, pressed) * level, (h.border_w as f32 * s).max(1.0));
        }
    }

    pub fn fill_ellipse(&self, cx: f32, cy: f32, r: f32, rgb: u32, a: f32) {
        let (Some(rt), Some(b)) = (self.cur.as_ref(), self.brush(rgb, a)) else { return };
        let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: r, radiusY: r };
        unsafe { rt.FillEllipse(&e, b) };
    }

    pub fn create_bitmap(&mut self, img: &IconImage) -> Option<ID2D1Bitmap> {
        if !img.valid() {
            return None;
        }
        self.ensure_rt().ok()?;
        let rt = self.rt.as_ref()?;
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        unsafe {
            rt.CreateBitmap(
                D2D_SIZE_U { width: img.w, height: img.h },
                Some(img.data.as_ptr() as *const c_void),
                img.w * 4,
                &props,
            )
            .ok()
        }
    }

    pub fn draw_bitmap(&self, bmp: &ID2D1Bitmap, r: &RectF, opacity: f32) {
        let dest = rect(r);
        unsafe {
            if let Some(ctx) = self.ctx.as_ref() {
                // 高品質の補間（HIGH_QUALITY_CUBIC）はソフトウェア描画で作業用のメモリを多く確保するので使わない。
                // 大きく縮めるものは、先に icons::resized で近い大きさにしておく
                ctx.DrawBitmap(bmp, Some(&dest), opacity, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
            } else if let Some(rt) = self.cur.as_ref() {
                rt.DrawBitmap(bmp, Some(&dest), opacity, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
        }
    }

    /// 9 分割の画像（左上から右下へ 9 枚）を `dest` に描く。`edge` は伸ばさない縁の幅（画像の px：左・上・右・下）、
    /// `k` はその拡大率。縁が描く先より大きいときは比率を保って縮め、つなぎ目が出ないよう整数の位置に描く。
    pub fn draw_nine(&self, parts: &[Option<ID2D1Bitmap>], edge: [u32; 4], k: f32, dest: &RectF, opacity: f32) {
        let (mut el, mut er) = (edge[0] as f32 * k, edge[2] as f32 * k);
        let (mut et, mut eb) = (edge[1] as f32 * k, edge[3] as f32 * k);
        if el + er > dest.w() {
            let f = dest.w() / (el + er);
            el *= f;
            er *= f;
        }
        if et + eb > dest.h() {
            let f = dest.h() / (et + eb);
            et *= f;
            eb *= f;
        }
        let xs = [dest.l, dest.l + el, dest.r - er, dest.r].map(f32::round);
        let ys = [dest.t, dest.t + et, dest.b - eb, dest.b].map(f32::round);
        self.set_antialias(false);
        for row in 0..3 {
            for col in 0..3 {
                if let Some(Some(b)) = parts.get(row * 3 + col) {
                    let r = RectF::new(xs[col], ys[row], xs[col + 1], ys[row + 1]);
                    if !r.is_empty() {
                        self.draw_bitmap(b, &r, opacity);
                    }
                }
            }
        }
        self.set_antialias(true);
    }

    /// 角丸の影。`rect` から `spread` まで少しずつ大きい角丸を `layers` 枚、薄く重ねてぼかしたように見せる。
    /// `color` は色と 1 枚あたりの不透明度。
    pub fn round_shadow(&self, rect: &RectF, radius: f32, color: (u32, f32), spread: f32, layers: u32) {
        let n = layers.max(1);
        for k in (1..=n).rev() {
            let d = spread * k as f32 / n as f32;
            self.fill_round(&rect.inflate(d), radius + d, color.0, color.1);
        }
    }

    /// 画像の並びを、描画先の画像にする（9 分割の部品など）。
    pub fn create_bitmaps(&mut self, imgs: &[Option<IconImage>]) -> Vec<Option<ID2D1Bitmap>> {
        imgs.iter().map(|i| i.as_ref().and_then(|i| self.create_bitmap(i))).collect()
    }

    fn label_format(&mut self) -> Option<IDWriteTextFormat> {
        if let Some(f) = &self.label {
            return Some(f.clone());
        }
        let font = crate::icons::wide(&self.label_font);
        let weight = DWRITE_FONT_WEIGHT(self.label_weight.clamp(1, 999));
        let f = unsafe {
            self.dwrite
                .CreateTextFormat(
                    PCWSTR(font.as_ptr()),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    self.label_px,
                    w!("ja-jp"),
                )
                .ok()?
        };
        unsafe {
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            // 可変フォントなら、太さの軸（wght）に値をそのまま渡す（名前付きの太さ以外の値も使える）
            if font_weights(&self.label_font).range.is_some() {
                if let Ok(f3) = f.cast::<IDWriteTextFormat3>() {
                    let axis = [DWRITE_FONT_AXIS_VALUE { axisTag: DWRITE_FONT_AXIS_TAG_WEIGHT, value: self.label_weight as f32 }];
                    let _ = f3.SetFontAxisValues(&axis);
                }
            }
        }
        self.label = Some(f.clone());
        Some(f)
    }

    /// ラベル用のテキストレイアウトと、文字の大きさ（幅、高さ）。
    pub fn label_layout(&mut self, text: &str) -> Option<(IDWriteTextLayout, f32, f32)> {
        if let Some((_, l, w, h)) = self.label_last.as_ref().filter(|c| c.0 == text) {
            return Some((l.clone(), *w, *h));
        }
        let f = self.label_format()?;
        let t: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let layout = self.dwrite.CreateTextLayout(&t, &f, 4096.0, 1024.0).ok()?;
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m).ok()?;
            let (w, h) = (m.widthIncludingTrailingWhitespace.ceil(), m.height.ceil());
            self.label_last = Some((text.to_string(), layout.clone(), w, h));
            Some((layout, w, h))
        }
    }

    /// 多角形を塗る（吹き出しの矢印など）。
    /// 多角形を塗る。
    pub fn fill_polygon(&self, pts: &[(f32, f32)], rgb: u32, a: f32) {
        let Some((first, rest)) = pts.split_first() else { return };
        let geometry = || unsafe {
            let g = self.factory.CreatePathGeometry().ok()?;
            let sink = g.Open().ok()?;
            sink.BeginFigure(D2D_POINT_2F { x: first.0, y: first.1 }, D2D1_FIGURE_BEGIN_FILLED);
            for p in rest {
                sink.AddLine(D2D_POINT_2F { x: p.0, y: p.1 });
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close().ok()?;
            Some(g)
        };
        if let Some(g) = geometry() {
            self.fill_any(&g, rgb, a);
        }
    }

    /// 角丸の四角と多角形（吹き出しの矢印）を 1 つの輪郭にまとめた形。
    pub fn balloon_geometry(&self, r: &RectF, radius: f32, pts: &[(f32, f32)]) -> Option<ID2D1PathGeometry> {
        unsafe {
            let rr = D2D1_ROUNDED_RECT { rect: rect(r), radiusX: radius, radiusY: radius };
            let body = self.factory.CreateRoundedRectangleGeometry(&rr).ok()?;
            let tri = self.factory.CreatePathGeometry().ok()?;
            {
                let sink = tri.Open().ok()?;
                sink.BeginFigure(D2D_POINT_2F { x: pts[0].0, y: pts[0].1 }, D2D1_FIGURE_BEGIN_FILLED);
                for p in &pts[1..] {
                    sink.AddLine(D2D_POINT_2F { x: p.0, y: p.1 });
                }
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close().ok()?;
            }
            let out = self.factory.CreatePathGeometry().ok()?;
            let sink = out.Open().ok()?;
            body.CombineWithGeometry(&tri, D2D1_COMBINE_MODE_UNION, None, 0.25, &sink).ok()?;
            sink.Close().ok()?;
            Some(out)
        }
    }

    /// 線形グラデーションで塗る（`p0` が `c0`、`p1` が `c1`）。
    #[allow(clippy::too_many_arguments)]
    pub fn fill_geometry_linear(&self, g: &ID2D1Geometry, p0: (f32, f32), c0: u32, a0: f32, p1: (f32, f32), c1: u32, a1: f32) {
        let (Some(rt), Some(brush)) = (self.cur.as_ref(), self.linear_brush(p0, c0, a0, p1, c1, a1)) else { return };
        unsafe {
            rt.FillGeometry(g, &brush, None);
        }
    }

    /// 角丸の四角の輪郭（塗り分けや縁取りに使う）。
    pub fn round_geometry(&self, r: &RectF, radius: f32) -> Option<ID2D1Geometry> {
        let rr = D2D1_ROUNDED_RECT { rect: rect(r), radiusX: radius, radiusY: radius };
        unsafe { self.factory.CreateRoundedRectangleGeometry(&rr).ok().map(|g| g.into()) }
    }

    pub fn stroke_any(&self, g: &ID2D1Geometry, rgb: u32, a: f32, width: f32) {
        let (Some(rt), Some(b)) = (self.cur.as_ref(), self.brush(rgb, a)) else { return };
        unsafe { rt.DrawGeometry(g, b, width, None) };
    }

    pub fn fill_any(&self, g: &ID2D1Geometry, rgb: u32, a: f32) {
        let (Some(rt), Some(b)) = (self.cur.as_ref(), self.brush(rgb, a)) else { return };
        unsafe { rt.FillGeometry(g, b, None) };
    }

    /// ラベルと同じフォントで、大きさと太さを指定したテキストレイアウト（幅、高さ付き）。
    pub fn text_layout(&mut self, family: &str, text: &str, px: f32, weight: i32) -> Option<(IDWriteTextLayout, f32, f32)> {
        let font = crate::icons::wide(family);
        let variable = font_weights(family).range.is_some();
        let weight = DWRITE_FONT_WEIGHT(weight.clamp(1, 999));
        let t: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let f = self
                .dwrite
                .CreateTextFormat(PCWSTR(font.as_ptr()), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, px, w!("ja-jp"))
                .ok()?;
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            if variable {
                if let Ok(f3) = f.cast::<IDWriteTextFormat3>() {
                    let _ = f3.SetFontAxisValues(&[DWRITE_FONT_AXIS_VALUE { axisTag: DWRITE_FONT_AXIS_TAG_WEIGHT, value: weight.0 as f32 }]);
                }
            }
            let layout = self.dwrite.CreateTextLayout(&t, &f, 4096.0, 1024.0).ok()?;
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m).ok()?;
            Some((layout, m.widthIncludingTrailingWhitespace.ceil(), m.height.ceil()))
        }
    }

    /// 幅 `max_w` に収まらなければ末尾を「…」にしたテキストレイアウト。
    pub fn text_layout_fit(&mut self, family: &str, text: &str, px: f32, weight: i32, max_w: f32) -> Option<(IDWriteTextLayout, f32, f32)> {
        let first = self.text_layout(family, text, px, weight)?;
        if first.1 <= max_w {
            return Some(first);
        }
        let chars: Vec<char> = text.chars().collect();
        let (mut lo, mut hi) = (0usize, chars.len());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            let s: String = chars[..mid].iter().collect::<String>() + "…";
            match self.text_layout(family, &s, px, weight) {
                Some((_, w, _)) if w <= max_w => lo = mid,
                _ => hi = mid - 1,
            }
        }
        let s: String = chars[..lo].iter().collect::<String>() + "…";
        self.text_layout(family, &s, px, weight)
    }

    pub fn draw_text(&self, layout: &IDWriteTextLayout, x: f32, y: f32, rgb: u32, a: f32) {
        let (Some(rt), Some(b)) = (self.cur.as_ref(), self.brush(rgb, a)) else { return };
        unsafe { rt.DrawTextLayout(D2D_POINT_2F { x, y }, layout, b, D2D1_DRAW_TEXT_OPTIONS_NONE) };
    }

    /// テーマの指定どおりにラベルを描く。`bg` は背景の図形の矩形、`(x, y)` は文字の左上、`s` は DPI の倍率。
    pub fn draw_label(&self, layout: &IDWriteTextLayout, bg: &RectF, x: f32, y: f32, st: &crate::theme::LabelStyle, s: f32) {
        if let Some(rt) = self.cur.as_ref() {
            self.draw_label_on(rt, layout, bg, x, y, st, s);
        }
    }

    /// `draw_label` と同じ見た目で、一度描いた画像を使い回す（毎フレーム描くとき用）。
    #[allow(clippy::too_many_arguments)]
    pub fn draw_label_cached(&mut self, text: &str, layout: &IDWriteTextLayout, bg: &RectF, x: f32, y: f32, st: &crate::theme::LabelStyle, s: f32) {
        let dims = [s, self.label_px, bg.w(), bg.h(), x - bg.l, y - bg.t];
        let hit = self.label_bmp.as_ref().is_some_and(|c| {
            c.gen == self.generation && c.dims == dims && c.text == text && c.style == *st && c.font.0 == self.label_font && c.font.1 == self.label_weight
        });
        if !hit {
            self.label_bmp = self.make_label_bitmap(text, layout, bg, (x - bg.l, y - bg.t), st, s, dims);
        }
        match self.label_bmp.as_ref() {
            Some(c) => {
                let (l, t) = (bg.l.round() - c.pad, bg.t.round() - c.pad);
                self.draw_bitmap(&c.bmp, &RectF::new(l, t, l + c.size.0, t + c.size.1), 1.0);
            }
            None => self.draw_label(layout, bg, x, y, st, s),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn make_label_bitmap(&self, text: &str, layout: &IDWriteTextLayout, bg: &RectF, off: (f32, f32), st: &crate::theme::LabelStyle, s: f32, dims: [f32; 6]) -> Option<LabelBitmap> {
        let rt = self.rt.as_ref()?;
        let shadow = if st.shadow { st.shadow_dx.abs().max(st.shadow_dy.abs()) as f32 * s } else { 0.0 };
        let border = if st.bg { st.bg_border_w as f32 * s } else { 0.0 };
        let pad = (shadow.max(border).max(s) + 3.0).ceil();
        let size = ((bg.w() + pad * 2.0).ceil(), (bg.h() + pad * 2.0).ceil());
        unsafe {
            let sz = D2D_SIZE_F { width: size.0, height: size.1 };
            let t = rt.CreateCompatibleRenderTarget(Some(&sz), None, None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE).ok()?;
            t.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            t.BeginDraw();
            t.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
            let b = RectF::new(pad, pad, pad + bg.w(), pad + bg.h());
            self.draw_label_on(&t, layout, &b, pad + off.0, pad + off.1, st, s);
            t.EndDraw(None, None).ok()?;
            let bmp = t.GetBitmap().ok()?;
            Some(LabelBitmap {
                text: text.to_string(),
                style: st.clone(),
                dims,
                font: (self.label_font.clone(), self.label_weight),
                gen: self.generation,
                bmp,
                pad,
                size,
            })
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_label_on(&self, rt: &ID2D1RenderTarget, layout: &IDWriteTextLayout, bg: &RectF, x: f32, y: f32, st: &crate::theme::LabelStyle, s: f32) {
        let op = |v: i32| v as f32 / 100.0;
        if st.bg {
            let radius = (st.bg_radius as f32 * s).min(bg.h() / 2.0).min(bg.w() / 2.0);
            if st.bg_op > 0 {
                if let Some(b) = self.brush(st.bg_color, op(st.bg_op)) {
                    unsafe { rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(bg), radiusX: radius, radiusY: radius }, b) };
                }
            }
            if st.bg_border_w > 0 && st.bg_border_op > 0 {
                let w = (st.bg_border_w as f32 * s).max(1.0);
                if let Some(b) = self.brush(st.bg_border, op(st.bg_border_op)) {
                    let rr = D2D1_ROUNDED_RECT { rect: rect(&bg.inflate(-w / 2.0)), radiusX: (radius - w / 2.0).max(0.0), radiusY: (radius - w / 2.0).max(0.0) };
                    unsafe { rt.DrawRoundedRectangle(&rr, b, w, None) };
                }
            }
        }
        let text = |dx: f32, dy: f32, rgb: u32, a: f32| unsafe {
            if let Some(b) = self.brush(rgb, a) {
                rt.DrawTextLayout(D2D_POINT_2F { x: x + dx, y: y + dy }, layout, b, D2D1_DRAW_TEXT_OPTIONS_NONE);
            }
        };
        if st.shadow && st.shadow_op > 0 {
            text(st.shadow_dx as f32 * s, st.shadow_dy as f32 * s, st.shadow_color, op(st.shadow_op));
        }
        if st.outline && st.outline_op > 0 {
            let d = s.max(1.0);
            for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (1.0, -1.0)] {
                text(dx * d, dy * d, st.outline_color, op(st.outline_op));
            }
        }
        text(0.0, 0.0, st.color, op(st.op));
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            if !self.dib.is_invalid() {
                SelectObject(self.mem_dc, self.old);
                let _ = DeleteObject(HGDIOBJ(self.dib.0));
            }
            let _ = DeleteDC(self.mem_dc);
        }
    }
}

/// フォントの太さの情報。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FontWeights {
    /// フォントに入っている太さ（標準の字形のみ。小さい順）
    pub named: Vec<i32>,
    /// 可変フォントの太さの軸（wght）の範囲。固定のフォントは None
    pub range: Option<(i32, i32)>,
}

thread_local! {
    static WEIGHTS: std::cell::RefCell<std::collections::HashMap<String, FontWeights>> = Default::default();
}

/// フォントの太さの情報（ファミリー名ごとに一度だけ調べる）。見つからなければ空。
pub fn font_weights(family: &str) -> FontWeights {
    if let Some(w) = WEIGHTS.with(|m| m.borrow().get(family).cloned()) {
        return w;
    }
    let w = query_weights(family);
    WEIGHTS.with(|m| m.borrow_mut().insert(family.to_string(), w.clone()));
    w
}

fn query_weights(family: &str) -> FontWeights {
    let mut out = FontWeights::default();
    unsafe {
        let Ok(dw) = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) else { return out };
        let mut coll = None;
        if dw.GetSystemFontCollection(&mut coll, false).is_err() {
            return out;
        }
        let Some(coll) = coll else { return out };
        let name = crate::icons::wide(family);
        let mut idx = 0u32;
        let mut found = BOOL(0);
        if coll.FindFamilyName(PCWSTR(name.as_ptr()), &mut idx, &mut found).is_err() || !found.as_bool() {
            return out;
        }
        let Ok(fam) = coll.GetFontFamily(idx) else { return out };
        for i in 0..fam.GetFontCount() {
            let Ok(font) = fam.GetFont(i) else { continue };
            if font.GetStyle() != DWRITE_FONT_STYLE_NORMAL || font.GetSimulations() != DWRITE_FONT_SIMULATIONS_NONE {
                continue;
            }
            out.named.push(font.GetWeight().0);
            if out.range.is_none() {
                out.range = weight_axis(&font);
            }
        }
    }
    out.named.sort();
    out.named.dedup();
    out
}

/// 可変フォントなら、太さの軸の範囲（最小、最大）。
unsafe fn weight_axis(font: &IDWriteFont) -> Option<(i32, i32)> {
    let face = font.CreateFontFace().ok()?.cast::<IDWriteFontFace5>().ok()?;
    if !face.HasVariations().as_bool() {
        return None;
    }
    let res = face.GetFontResource().ok()?;
    let n = res.GetFontAxisCount() as usize;
    let mut ranges = vec![DWRITE_FONT_AXIS_RANGE::default(); n];
    res.GetFontAxisRanges(&mut ranges).ok()?;
    ranges
        .iter()
        .find(|r| r.axisTag == DWRITE_FONT_AXIS_TAG_WEIGHT && r.maxValue > r.minValue)
        .map(|r| (r.minValue.round() as i32, r.maxValue.round() as i32))
}

/// インストールされているフォントのファミリー名（日本語名があればそれを使う）。名前順。
pub fn font_families() -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let Ok(dw) = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) else { return out };
        let mut coll = None;
        if dw.GetSystemFontCollection(&mut coll, false).is_err() {
            return out;
        }
        let Some(coll) = coll else { return out };
        for i in 0..coll.GetFontFamilyCount() {
            let Ok(fam) = coll.GetFontFamily(i) else { continue };
            let Ok(names) = fam.GetFamilyNames() else { continue };
            let mut idx = 0u32;
            let mut found = BOOL(0);
            let _ = names.FindLocaleName(w!("ja-jp"), &mut idx, &mut found);
            if !found.as_bool() {
                let _ = names.FindLocaleName(w!("en-us"), &mut idx, &mut found);
                if !found.as_bool() {
                    idx = 0;
                }
            }
            let len = names.GetStringLength(idx).unwrap_or(0) as usize;
            let mut buf = vec![0u16; len + 1];
            if names.GetString(idx, &mut buf).is_ok() {
                let s = String::from_utf16_lossy(&buf[..len]);
                // 縦書き用（@ で始まる）は除く
                if !s.is_empty() && !s.starts_with('@') {
                    out.push(s);
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// 検証用: Direct2D のビットマップのバイト数（BGRA として数える）。
pub fn bitmap_bytes(b: &ID2D1Bitmap) -> usize {
    let s = unsafe { b.GetPixelSize() };
    s.width as usize * s.height as usize * 4
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reused_target_draws_the_same_pixels() {
        fn frame(r: &mut Renderer, w: i32, h: i32) -> Vec<u8> {
            r.begin((100, 50), w, h).unwrap();
            // 端からはみ出す半透明の図形（前のコマの絵が残っていれば、重なって違う色になる）
            r.fill_round(&RectF::new(90.0, 40.0, 100.0 + w as f32 * 0.8, 60.0 + h as f32), 12.0, 0x3366CC, 0.5);
            r.fill_ellipse(100.0 + w as f32 / 2.0, 50.0 + h as f32 / 2.0, h as f32 / 3.0, 0xFF8800, 0.7);
            assert!(r.end());
            r.pixels(w, h).unwrap().data
        }
        let mut r = Renderer::new().unwrap();
        // 大きさが変わる・DIB を作り直す（最後の 2 つ）場合も、新しく作った描画先と同じ絵になる
        for (i, (w, h)) in [(200, 80), (120, 60), (230, 100), (200, 80), (500, 300), (90, 40)].into_iter().enumerate() {
            if i == 5 {
                r.release();
            }
            assert!(frame(&mut r, w, h) == frame(&mut Renderer::new().unwrap(), w, h), "{i}: {w}x{h}");
        }
    }

    #[test]
    fn weights_of_installed_fonts() {
        // Windows 11 に標準で入っているフォントで確かめる（無い環境では空になるだけ）
        let yu = font_weights("Yu Gothic UI");
        println!("Yu Gothic UI: {yu:?}");
        if !yu.named.is_empty() {
            assert!(yu.named.contains(&400));
            assert!(yu.range.is_none());
        }
        let bahn = font_weights("Bahnschrift");
        println!("Bahnschrift: {bahn:?}");
        if !bahn.named.is_empty() {
            let (lo, hi) = bahn.range.expect("Bahnschrift は可変フォント");
            assert!(lo < 400 && hi > 600);
        }
        println!("Segoe UI Variable Text: {:?}", font_weights("Segoe UI Variable Text"));
        assert_eq!(font_weights("存在しないフォント"), FontWeights::default());
    }
}
