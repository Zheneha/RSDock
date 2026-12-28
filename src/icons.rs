//! アイコンの取得。結果は乗算済みアルファの BGRA（32bppPBGRA）で返す。
//!
//! 取得の順番:
//! 1. アイテムの Icon 指定（画像ファイル、または「ファイル,番号」のリソース）
//! 2. 対象のシェルアイコン（IShellItemImageFactory、256px）

use std::ffi::c_void;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{GENERIC_READ, SIZE};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP,
    DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::UI::Shell::{
    IShellItem, IShellItemImageFactory, SHCreateItemFromParsingName, SHDefExtractIconW, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

use crate::config::{IconCrop, Item};

#[derive(Clone)]
pub struct IconImage {
    pub w: u32,
    pub h: u32,
    /// 32bppPBGRA、上から下
    pub data: Vec<u8>,
}

/// 原寸のまま読む画像（テーマの画像など）の上限。縦横それぞれと、全体の画素数（約 128 MB）
pub const MAX_SIDE: u32 = 8192;
pub const MAX_PIXELS: u64 = 32_000_000;
/// 縮めながら読むアイコンの、元の画像の縦横の上限
const MAX_ICON_SIDE: u32 = 32_768;

/// `w` x `h` の 32bpp の画像に要るバイト数。0 か、数えられない大きさなら None。
fn bytes_of(w: u32, h: u32) -> Option<usize> {
    (w as usize).checked_mul(h as usize)?.checked_mul(4).filter(|n| *n > 0 && u32::try_from(*n).is_ok())
}

/// 0 で埋めた画像の領域。大きすぎるか、メモリが足りなければ None（確保に失敗して異常終了しないように）。
fn alloc(w: u32, h: u32) -> Option<Vec<u8>> {
    let n = bytes_of(w, h)?;
    let mut v = Vec::new();
    v.try_reserve_exact(n).ok()?;
    v.resize(n, 0);
    Some(v)
}

/// 原寸のまま読んでよい大きさか。
fn fits_limit(w: u32, h: u32) -> bool {
    w > 0 && h > 0 && w <= MAX_SIDE && h <= MAX_SIDE && w as u64 * h as u64 <= MAX_PIXELS
}

/// 縦横比を保って `size` の正方形に収めた大きさ。
fn fit_size(w: u32, h: u32, size: u32) -> (u32, u32) {
    let scale = size as f32 / w.max(h).max(1) as f32;
    (((w as f32 * scale).round() as u32).clamp(1, size), ((h as f32 * scale).round() as u32).clamp(1, size))
}

impl IconImage {
    /// 大きさとデータの長さが合っているか（合わないまま描画に渡すと、範囲の外を読む）。
    pub fn valid(&self) -> bool {
        bytes_of(self.w, self.h) == Some(self.data.len())
    }

    /// 見えている部分（不透明度がおよそ 6% 以上）の範囲を、画像の幅・高さに対する割合（左, 上, 右, 下）で返す。
    /// 全部透明なら None。
    pub fn opaque_bounds(&self) -> Option<(f32, f32, f32, f32)> {
        let (w, h) = (self.w as usize, self.h as usize);
        if w == 0 || h == 0 || self.data.len() < w * h * 4 {
            return None;
        }
        let (mut l, mut t, mut r, mut b) = (w, h, 0usize, 0usize);
        for y in 0..h {
            let row = &self.data[y * w * 4..(y + 1) * w * 4];
            for (x, px) in row.as_chunks::<4>().0.iter().enumerate() {
                if px[3] >= 16 {
                    l = l.min(x);
                    r = r.max(x + 1);
                    t = t.min(y);
                    b = b.max(y + 1);
                }
            }
        }
        (r > l && b > t).then(|| (l as f32 / w as f32, t as f32 / h as f32, r as f32 / w as f32, b as f32 / h as f32))
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub fn expand_env(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let w = wide(s);
    unsafe {
        let n = ExpandEnvironmentStringsW(PCWSTR(w.as_ptr()), None);
        if n == 0 {
            return s.to_string();
        }
        let mut buf = vec![0u16; n as usize];
        let n2 = ExpandEnvironmentStringsW(PCWSTR(w.as_ptr()), Some(&mut buf));
        if n2 == 0 || n2 as usize > buf.len() {
            return s.to_string();
        }
        String::from_utf16_lossy(&buf[..(n2 as usize).saturating_sub(1)])
    }
}

/// 画像として読む拡張子（選ぶ画面の一覧は `dialogs::IMAGES`）。webp は Windows に対応の部品があるときだけ読める
pub const IMAGE_EXTS: [&str; 9] = ["png", "ico", "jpg", "jpeg", "bmp", "gif", "tif", "tiff", "webp"];

fn ext_of(path: &str) -> String {
    std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default()
}

/// 切り取る前の画像を読む大きさの上限
const MAX_CROP_SRC: u32 = 1024;

/// アイテムのアイコンを、切り取りの範囲だけにして余白を付け、 `size` x `size` で返す。
pub fn load(wic: &IWICImagingFactory, item: &Item, size: u32) -> Option<IconImage> {
    if item.crop.is_default() {
        return load_whole(wic, item, size);
    }
    // 切り取ったあとで `size` になるように、大きめに読む
    let (w, h) = item.crop.shape();
    let part = w.max(h).max(1.0) as u32;
    let need = (size * IconCrop::FULL as u32).div_ceil(part).min(MAX_CROP_SRC.max(size));
    load_whole(wic, item, need).map(|i| fit(wic, cropped(&i, &item.crop), size))
}

/// 画像の、切り取りの範囲だけに余白を付けた複製。
fn cropped(img: &IconImage, crop: &IconCrop) -> IconImage {
    if crop.is_default() || !img.valid() {
        return img.clone();
    }
    let at = |v: i32, n: u32| (v as f32 / IconCrop::FULL as f32 * n as f32).round() as u32;
    let [l, t, r, b] = crop.area;
    let (x0, y0) = (at(l, img.w).min(img.w - 1), at(t, img.h).min(img.h - 1));
    let (x1, y1) = (at(r, img.w).clamp(x0 + 1, img.w), at(b, img.h).clamp(y0 + 1, img.h));
    let [pl, pt, pr, pb] = crop.pad;
    let (pl, pt, pr, pb) = (at(pl, img.w), at(pt, img.h), at(pr, img.w), at(pb, img.h));
    let (w, h) = (pl + (x1 - x0) + pr, pt + (y1 - y0) + pb);
    let Some(mut data) = alloc(w, h) else { return img.clone() };
    let line = (x1 - x0) as usize * 4;
    for y in y0..y1 {
        let from = (y * img.w + x0) as usize * 4;
        let to = ((y - y0 + pt) * w + pl) as usize * 4;
        data[to..to + line].copy_from_slice(&img.data[from..from + line]);
    }
    IconImage { w, h, data }
}

/// 画像を切り取って `size` px の正方形に収める（プロパティのプレビュー用）。
pub fn crop_to(img: &IconImage, crop: &IconCrop, size: u32) -> IconImage {
    fit(&factory(), cropped(img, crop), size.max(1))
}

/// アイテムのアイコンを、切り取らずに `size` x `size` で返す。
pub fn load_whole(wic: &IWICImagingFactory, item: &Item, size: u32) -> Option<IconImage> {
    let custom = item.icon.trim();
    let mut img = None;
    if !custom.is_empty() {
        img = load_custom(wic, &expand_env(custom), size);
        if img.is_none() {
            crate::log!("アイコンを読めません: {custom}");
        }
    }
    if img.is_none() {
        // URL 形式の対象は、ドックに入れたときに保存したアイコンを使う
        let saved = crate::shellitem::url_icon_file(&item.path).filter(|f| f.is_file());
        img = saved.and_then(|f| load_custom(wic, &f.to_string_lossy(), size));
    }
    if img.is_none() && !item.path.trim().is_empty() {
        let path = crate::shellitem::resolve(&item.path);
        // アプリ実行エイリアスは、指しているストアアプリのアイコンを使う
        img = crate::shellitem::alias_app(&path).and_then(|app| shell_icon(&app)).or_else(|| shell_icon(&path));
        if img.is_none() {
            crate::log!("シェルアイコンを取得できません: {path}");
        }
    }
    img.map(|i| fit(wic, i, size))
}

fn load_custom(wic: &IWICImagingFactory, spec: &str, size: u32) -> Option<IconImage> {
    if let Some((file, idx)) = spec.rsplit_once(',') {
        if let Ok(idx) = idx.trim().parse::<i32>() {
            return resource_icon(file.trim(), idx, size);
        }
    }
    if IMAGE_EXTS.contains(&ext_of(spec).as_str()) {
        // 原寸で広げずに、使う大きさまで縮めながら読む
        decode(wic, &open(wic, spec)?, Some(size))
    } else {
        shell_icon(spec)
    }
}

fn shell_icon(path: &str) -> Option<IconImage> {
    let w = wide(path);
    let si: IShellItem = unsafe { SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None).ok()? };
    shell_item_image(&si)
}

/// シェルアイテムそのものからアイコンを取る（パスから辿れないアイテム用）。
pub fn shell_item_image(si: &IShellItem) -> Option<IconImage> {
    unsafe {
        let f: IShellItemImageFactory = windows::core::Interface::cast(si).ok()?;
        let hbm = f.GetImage(SIZE { cx: 256, cy: 256 }, SIIGBF_ICONONLY).ok()?;
        let img = hbitmap_pixels(hbm);
        let _ = DeleteObject(HGDIOBJ(hbm.0));
        let (w, h, mut data) = img?;
        fix_alpha(&mut data, None);
        Some(IconImage { w, h, data })
    }
}

/// アイコン画像を PNG として保存する（圧縮なしの zlib で書く）。
pub fn save_png(img: &IconImage, path: &std::path::Path) -> bool {
    if !img.valid() {
        return false;
    }
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in data {
            crc ^= b as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        !crc
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let mut crc_data = kind.to_vec();
        crc_data.extend_from_slice(data);
        out.extend_from_slice(&crc32(&crc_data).to_be_bytes());
    }
    // 透明な余白を切り取る（小さいアイコンが大きな透明の真ん中に来ることがある）
    let (mut x0, mut y0, mut x1, mut y1) = (img.w, img.h, 0u32, 0u32);
    for y in 0..img.h {
        for x in 0..img.w {
            if img.data[((y * img.w + x) * 4 + 3) as usize] > 128 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    let (x0, y0, x1, y1) = if x1 > x0 && y1 > y0 { (x0, y0, x1, y1) } else { (0, 0, img.w, img.h) };
    let (cw, ch) = (x1 - x0, y1 - y0);
    // BGRA（乗算済み）から RGBA（乗算なし）へ、各行の先頭にフィルタ 0 を付ける
    let mut raw = Vec::with_capacity((cw as usize * 4 + 1) * ch as usize);
    for y in y0..y1 {
        raw.push(0);
        for px in img.data[(y * img.w + x0) as usize * 4..(y * img.w + x1) as usize * 4].as_chunks::<4>().0 {
            let a = px[3] as u32;
            let un = |c: u8| if a == 0 { 0 } else { ((c as u32 * 255 + a / 2) / a).min(255) as u8 };
            raw.extend_from_slice(&[un(px[2]), un(px[1]), un(px[0]), px[3]]);
        }
    }
    // zlib: 圧縮なしブロック（最大 65535 バイトずつ）+ Adler-32
    let mut idat = vec![0x78, 0x01];
    let mut rest = &raw[..];
    loop {
        let n = rest.len().min(65535);
        idat.push(if n == rest.len() { 1 } else { 0 });
        idat.extend_from_slice(&(n as u16).to_le_bytes());
        idat.extend_from_slice(&(!(n as u16)).to_le_bytes());
        idat.extend_from_slice(&rest[..n]);
        rest = &rest[n..];
        if rest.is_empty() {
            break;
        }
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    idat.extend_from_slice(&((b << 16) | a).to_be_bytes());

    let mut png = vec![137, 80, 78, 71, 13, 10, 26, 10];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&cw.to_be_bytes());
    ihdr.extend_from_slice(&ch.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"IDAT", &idat);
    chunk(&mut png, b"IEND", &[]);
    std::fs::write(path, png).is_ok()
}
fn resource_icon(file: &str, index: i32, size: u32) -> Option<IconImage> {
    let w = wide(file);
    unsafe {
        let mut hicon = HICON::default();
        let px = size.clamp(16, 256);
        SHDefExtractIconW(PCWSTR(w.as_ptr()), index, 0, Some(&mut hicon), None, px).ok().ok()?;
        if hicon.is_invalid() {
            return None;
        }
        let img = hicon_pixels(hicon);
        let _ = DestroyIcon(hicon);
        img
    }
}

/// このアプリのアイコン。
pub fn app_icon(size: i32) -> Option<IconImage> {
    unsafe {
        let m = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).ok()?;
        let icon = windows::Win32::UI::Controls::LoadIconWithScaleDown(m, crate::ui::APP_ICON, size, size).ok()?;
        let img = hicon_pixels(icon);
        let _ = DestroyIcon(icon);
        img
    }
}

unsafe fn hicon_pixels(hicon: HICON) -> Option<IconImage> {
    let mut ii = ICONINFO::default();
    GetIconInfo(hicon, &mut ii).ok()?;
    let color = if ii.hbmColor.is_invalid() { None } else { hbitmap_pixels(ii.hbmColor) };
    let mask = if ii.hbmMask.is_invalid() { None } else { hbitmap_pixels(ii.hbmMask) };
    if !ii.hbmColor.is_invalid() {
        let _ = DeleteObject(HGDIOBJ(ii.hbmColor.0));
    }
    if !ii.hbmMask.is_invalid() {
        let _ = DeleteObject(HGDIOBJ(ii.hbmMask.0));
    }
    let (w, h, mut data) = color?;
    let mask_data = mask.and_then(|(mw, mh, m)| if mw == w && mh >= h { Some(m) } else { None });
    fix_alpha(&mut data, mask_data.as_deref());
    Some(IconImage { w, h, data })
}

/// HBITMAP を上から下の 32bpp BGRA にする。
unsafe fn hbitmap_pixels(hbm: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    let mut bm = BITMAP::default();
    if GetObjectW(HGDIOBJ(hbm.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut c_void)) == 0 {
        return None;
    }
    let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
    if w <= 0 || h <= 0 {
        return None;
    }
    let mut bi = crate::render::bmi32(w, h);
    let mut data = alloc(w as u32, h as u32)?;
    let dc = GetDC(None);
    let lines = GetDIBits(dc, hbm, 0, h as u32, Some(data.as_mut_ptr() as *mut c_void), &mut bi, DIB_RGB_COLORS);
    ReleaseDC(None, dc);
    if lines == 0 {
        return None;
    }
    Some((w as u32, h as u32, data))
}

/// アルファを乗算済みにそろえる。アルファが全く無い画像はマスク（白 = 透明）か不透明として扱う。
fn fix_alpha(data: &mut [u8], mask: Option<&[u8]>) {
    let has_alpha = data.as_chunks::<4>().0.iter().any(|p| p[3] != 0);
    if !has_alpha {
        match mask {
            Some(m) => {
                for (p, mp) in data.as_chunks_mut::<4>().0.iter_mut().zip(m.as_chunks::<4>().0) {
                    if mp[0] > 127 {
                        p.copy_from_slice(&[0, 0, 0, 0]);
                    } else {
                        p[3] = 255;
                    }
                }
            }
            None => data.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255),
        }
        return;
    }
    let premultiplied = data.as_chunks::<4>().0.iter().all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]);
    if !premultiplied {
        for p in data.as_chunks_mut::<4>().0 {
            let a = p[3] as u32;
            for c in &mut p[..3] {
                *c = ((*c as u32 * a + 127) / 255) as u8;
            }
        }
    }
}

fn open(wic: &IWICImagingFactory, path: &str) -> Option<IWICBitmapDecoder> {
    let w = wide(path);
    unsafe { wic.CreateDecoderFromFilename(PCWSTR(w.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok() }
}

/// ファイルの更新日時と大きさ。同じ名前で上書きされたかを見分ける。
pub type Stamp = Option<(std::time::SystemTime, u64)>;

/// ファイルの今の更新日時と大きさ（無ければ None）。
pub fn stamp(path: &std::path::Path) -> Stamp {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// 画像を原寸で読む。`MAX_SIDE`・`MAX_PIXELS` を超えるものは読まない。
pub fn decode_file(wic: &IWICImagingFactory, path: &str) -> Option<IconImage> {
    decode(wic, &open(wic, path)?, None)
}

/// `most` があれば、長いほうの辺がそれを超える画像を、縮めながら読む（原寸の分のメモリを使わない）。
fn decode(wic: &IWICImagingFactory, dec: &IWICBitmapDecoder, most: Option<u32>) -> Option<IconImage> {
    unsafe {
        // ico などは一番大きいフレームを使う
        let count = dec.GetFrameCount().ok()?;
        let mut best: Option<(u64, IWICBitmapFrameDecode)> = None;
        for i in 0..count {
            if let Ok(f) = dec.GetFrame(i) {
                let (mut fw, mut fh) = (0, 0);
                let _ = f.GetSize(&mut fw, &mut fh);
                let area = fw as u64 * fh as u64;
                if best.as_ref().map(|(a, _)| area > *a).unwrap_or(true) {
                    best = Some((area, f));
                }
            }
        }
        let (_, frame) = best?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)
            .ok()?;
        let (mut fw, mut fh) = (0, 0);
        conv.GetSize(&mut fw, &mut fh).ok()?;
        if let Some(size) = most.filter(|m| fw.max(fh) > *m) {
            if fw == 0 || fh == 0 || fw.max(fh) > MAX_ICON_SIDE {
                crate::log!("画像が大きすぎるので読みません: {fw}x{fh}");
                return None;
            }
            let (nw, nh) = fit_size(fw, fh, size);
            let scaler = wic.CreateBitmapScaler().ok()?;
            scaler.Initialize(&conv, nw, nh, WICBitmapInterpolationModeHighQualityCubic).ok()?;
            let mut data = alloc(nw, nh)?;
            scaler.CopyPixels(std::ptr::null(), nw * 4, &mut data).ok()?;
            return Some(IconImage { w: nw, h: nh, data });
        }
        if !fits_limit(fw, fh) {
            crate::log!("画像が大きすぎるので読みません: {fw}x{fh}");
            return None;
        }
        let mut data = alloc(fw, fh)?;
        conv.CopyPixels(std::ptr::null(), fw * 4, &mut data).ok()?;
        Some(IconImage { w: fw, h: fh, data })
    }
}

thread_local! {
    static WIC: std::cell::RefCell<Option<IWICImagingFactory>> = const { std::cell::RefCell::new(None) };
}

fn factory() -> IWICImagingFactory {
    WIC.with(|w| {
        w.borrow_mut()
            .get_or_insert_with(|| unsafe {
                windows::Win32::System::Com::CoCreateInstance(&CLSID_WICImagingFactory, None, windows::Win32::System::Com::CLSCTX_INPROC_SERVER)
                    .expect("WIC")
            })
            .clone()
    })
}

/// exe に埋め込んだ画像ファイル（png など）を読む。
pub fn decode_embedded(bytes: &'static [u8]) -> Option<IconImage> {
    let wic = factory();
    unsafe {
        let st = wic.CreateStream().ok()?;
        st.InitializeFromMemory(bytes).ok()?;
        let dec = wic.CreateDecoderFromStream(&st, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        decode(&wic, &dec, None)
    }
}

/// 画像を読む部品（WIC）を手放す（COM を終える前に呼ぶ）。
pub fn release() {
    WIC.with(|w| w.borrow_mut().take());
}

/// 画像を `size` px の正方形に高品質に縮小した複製を返す（描画時の拡大・縮小を軽い補間で済ませるため）。
pub fn resized(img: &IconImage, size: u32) -> IconImage {
    let size = size.max(1);
    if img.w == size && img.h == size {
        return img.clone();
    }
    fit(&factory(), img.clone(), size)
}

/// 縦横比を保って `size` の正方形に収める（高品質キュービック）。
fn fit(wic: &IWICImagingFactory, img: IconImage, size: u32) -> IconImage {
    if img.w == size && img.h == size {
        return img;
    }
    if !img.valid() {
        return img;
    }
    let (nw, nh) = fit_size(img.w, img.h, size);
    let scaled = unsafe {
        (|| -> windows::core::Result<Vec<u8>> {
            let src = wic.CreateBitmapFromMemory(img.w, img.h, &GUID_WICPixelFormat32bppPBGRA, img.w * 4, &img.data)?;
            let scaler = wic.CreateBitmapScaler()?;
            scaler.Initialize(&src, nw, nh, WICBitmapInterpolationModeHighQualityCubic)?;
            let mut out = vec![0u8; (nw * nh * 4) as usize];
            scaler.CopyPixels(std::ptr::null(), nw * 4, &mut out)?;
            Ok(out)
        })()
    };
    let Ok(scaled) = scaled else { return img };
    let mut data = vec![0u8; (size * size * 4) as usize];
    let ox = (size - nw) / 2;
    let oy = (size - nh) / 2;
    for y in 0..nh {
        let s = (y * nw * 4) as usize;
        let d = (((y + oy) * size + ox) * 4) as usize;
        data[d..d + (nw * 4) as usize].copy_from_slice(&scaled[s..s + (nw * 4) as usize]);
    }
    IconImage { w: size, h: size, data }
}

/// アイコンの形をぼかした影の画像（乗算済み BGRA）。周りに余白を付ける（`radius` を 3 の倍数に切り上げた px）。
/// 1 方向のぼかしを 3 回重ねて、ガウスぼかしに近づける。3 回でぼけが広がる幅（1 回の半径の 3 倍）を
/// 余白にするので、端で切れない。
pub fn shadow_image(img: &IconImage, rgb: u32, opacity: f32, radius: u32) -> IconImage {
    let pad = if radius > 0 { radius.div_ceil(3).max(1) * 3 } else { 0 };
    let (w, h) = ((img.w + pad * 2) as usize, (img.h + pad * 2) as usize);
    let mut a = vec![0f32; w * h];
    for y in 0..img.h as usize {
        for x in 0..img.w as usize {
            a[(y + pad as usize) * w + x + pad as usize] = img.data[(y * img.w as usize + x) * 4 + 3] as f32 / 255.0;
        }
    }
    if radius > 0 {
        let r = radius.div_ceil(3).max(1) as usize;
        let mut tmp = vec![0f32; w * h];
        for _ in 0..3 {
            box_blur(&a, &mut tmp, w, h, r, true);
            box_blur(&tmp, &mut a, w, h, r, false);
        }
    }
    let (cr, cg, cb) = (((rgb >> 16) & 0xFF) as f32, ((rgb >> 8) & 0xFF) as f32, (rgb & 0xFF) as f32);
    let mut data = vec![0u8; w * h * 4];
    for (i, v) in a.iter().enumerate() {
        let al = (v * opacity).clamp(0.0, 1.0);
        data[i * 4] = (cb * al).round() as u8;
        data[i * 4 + 1] = (cg * al).round() as u8;
        data[i * 4 + 2] = (cr * al).round() as u8;
        data[i * 4 + 3] = (al * 255.0).round() as u8;
    }
    IconImage { w: w as u32, h: h as u32, data }
}

/// 画像の上に色 `rgb`（不透明度 `a`）の面を重ねた見え方にする。同じ面を敷いた上に描くと、全体に 1 枚重ねたのと同じになる。
/// `r` が 0 でなければ、その半径の平均を 3 回かけてぼかす。返す画像は四辺に余白が付き、その幅を一緒に返す。
pub fn under_sheet(img: &IconImage, rgb: u32, a: f32, r: usize) -> (IconImage, f32) {
    let pad = r * 3;
    let (iw, ih) = (img.w as usize, img.h as usize);
    let (w, h) = (iw + pad * 2, ih + pad * 2);
    let mut ch = Vec::with_capacity(4);
    for c in 0..4 {
        let mut p = vec![0f32; w * h];
        for y in 0..ih {
            for x in 0..iw {
                p[(y + pad) * w + x + pad] = img.data[(y * iw + x) * 4 + c] as f32;
            }
        }
        if r > 0 {
            let mut q = vec![0f32; w * h];
            for _ in 0..3 {
                box_blur(&p, &mut q, w, h, r, true);
                box_blur(&q, &mut p, w, h, r, false);
            }
        }
        ch.push(p);
    }
    let color = [(rgb & 255) as f32, (rgb >> 8 & 255) as f32, (rgb >> 16 & 255) as f32];
    let mut data = vec![0u8; w * h * 4];
    for (i, d) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let al = ch[3][i];
        for c in 0..3 {
            d[c] = (ch[c][i] * (1.0 - a) + color[c] * a * al / 255.0).round().clamp(0.0, 255.0) as u8;
        }
        d[3] = al.round().clamp(0.0, 255.0) as u8;
    }
    (IconImage { w: w as u32, h: h as u32, data }, pad as f32)
}

/// 半径 r の平均（横または縦）。範囲外は 0 として扱う。
fn box_blur(src: &[f32], dst: &mut [f32], w: usize, h: usize, r: usize, horizontal: bool) {
    let (len, lines) = if horizontal { (w, h) } else { (h, w) };
    let idx = |line: usize, k: usize| if horizontal { line * w + k } else { k * w + line };
    let n = (2 * r + 1) as f32;
    for line in 0..lines {
        let mut sum = 0f32;
        for k in 0..=r.min(len - 1) {
            sum += src[idx(line, k)];
        }
        for k in 0..len {
            dst[idx(line, k)] = sum / n;
            if k + r + 1 < len {
                sum += src[idx(line, k + r + 1)];
            }
            if k >= r {
                sum -= src[idx(line, k - r)];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 画像として読む拡張子は、選ぶ画面の一覧にも必ずある。
    #[test]
    fn image_exts_match_dialog() {
        let list = crate::dialogs::IMAGES.split('\0').nth(1).unwrap();
        let shown: Vec<&str> = list.split(';').map(|x| x.trim_start_matches("*.")).collect();
        assert_eq!(shown, IMAGE_EXTS);
    }

    /// 同じ名前で上書きしたファイルを見分ける。
    #[test]
    fn stamp_changes_when_overwritten() {
        let p = std::env::temp_dir().join(format!("rsdock-stamp-{}.png", std::process::id()));
        assert_eq!(stamp(&p), None);
        std::fs::write(&p, b"a").unwrap();
        let a = stamp(&p);
        assert!(a.is_some() && a == stamp(&p));
        std::fs::write(&p, b"bb").unwrap();
        assert_ne!(a, stamp(&p));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn under_sheet_tints_and_pads() {
        let img = IconImage { w: 2, h: 1, data: vec![200, 100, 0, 255, 0, 0, 0, 0] };
        // ぼかしなし: 半分の黒を重ねると半分の明るさ。透明な所は透明のまま
        let (o, pad) = under_sheet(&img, 0x000000, 0.5, 0);
        assert_eq!((o.w, o.h, pad, &o.data[..]), (2, 1, 0.0, &[100, 50, 0, 255, 0, 0, 0, 0][..]));
        // 不透明なら面の色だけになる
        assert_eq!(&under_sheet(&img, 0x102030, 1.0, 0).0.data[..4], &[0x30, 0x20, 0x10, 255]);
        let (o, pad) = under_sheet(&img, 0, 0.0, 2);
        assert_eq!((o.w, o.h, pad), (14, 13, 6.0));
        assert!(o.valid());
    }

    #[test]
    fn crops_to_the_range() {
        // 4x4。各画素の青に番号を入れる
        let data = (0..16u8).flat_map(|n| [n, 0, 0, 255]).collect();
        let img = IconImage { w: 4, h: 4, data };
        let c = cropped(&img, &IconCrop::new([250, 500, 750, 1000]));
        assert_eq!((c.w, c.h), (2, 2));
        assert_eq!(c.data.iter().step_by(4).copied().collect::<Vec<_>>(), [9, 10, 13, 14]);
        // 余白は透明で、付けた側だけ広がる
        let c = cropped(&img, &IconCrop { area: [250, 500, 750, 1000], pad: [250, 0, 0, 250] });
        assert_eq!((c.w, c.h), (3, 3));
        assert_eq!(c.data.iter().step_by(4).copied().collect::<Vec<_>>(), [0, 9, 10, 0, 13, 14, 0, 0, 0]);
        assert_eq!(c.data[3], 0);
        // 1 画素より狭い範囲や端でも、空にならない
        for r in [[0, 0, 20, 20], [980, 980, 1000, 1000]] {
            let c = cropped(&img, &IconCrop::new(r));
            assert!(c.valid() && (c.w, c.h) == (1, 1));
        }
        assert_eq!(cropped(&img, &IconCrop::default()).data, img.data);
    }

    #[test]
    fn image_sizes_are_checked() {
        assert_eq!(bytes_of(256, 256), Some(256 * 256 * 4));
        for (w, h) in [(0, 5), (5, 0), (u32::MAX, u32::MAX), (65_536, 65_536), (40_000, 40_000)] {
            assert_eq!(bytes_of(w, h), None, "{w}x{h}");
            assert!(alloc(w, h).is_none(), "{w}x{h}");
        }
        assert!(fits_limit(4000, 8000) && fits_limit(8192, 100));
        assert!(!fits_limit(8000, 8000) && !fits_limit(8193, 1) && !fits_limit(0, 1));
        assert_eq!(fit_size(8000, 4000, 100), (100, 50));
        assert_eq!(fit_size(30_000, 1, 48), (48, 1));
        assert!(IconImage { w: 2, h: 2, data: vec![0; 16] }.valid());
        assert!(!IconImage { w: 2, h: 3, data: vec![0; 16] }.valid());
    }

    /// 横長の BMP（24bpp）を書く。
    fn bmp(path: &std::path::Path, w: u32, h: u32, px: impl Fn(u32, u32) -> [u8; 3]) {
        let row = (w * 3).div_ceil(4) * 4;
        let mut b = Vec::with_capacity((54 + row * h) as usize);
        b.extend_from_slice(b"BM");
        for v in [54 + row * h, 0, 54, 40, w, h, 1 | 24 << 16, 0, row * h, 0, 0, 0, 0] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        for y in (0..h).rev() {
            let from = b.len();
            for x in 0..w {
                b.extend_from_slice(&px(x, y));
            }
            b.resize(from + row as usize, 0);
        }
        std::fs::write(path, b).unwrap();
    }

    #[test]
    fn large_icons_are_read_shrunk() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
        let dir = std::env::temp_dir().join(format!("rd-icons-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let wic = factory();
        // 縮めながら読んでも、原寸で読んでから縮めたのと同じ絵になる
        let p = dir.join("a.bmp");
        bmp(&p, 700, 300, |x, y| [(x / 3) as u8, (y * 5 % 256) as u8, ((x + y) % 251) as u8]);
        let spec = p.to_string_lossy().into_owned();
        let item = Item { icon: spec.clone(), ..Default::default() };
        let small = load(&wic, &item, 64).unwrap();
        let full = fit(&wic, decode_file(&wic, &spec).unwrap(), 64);
        assert_eq!((small.w, small.h), (64, 64));
        assert!(small.data == full.data, "縮め方で絵が変わった");
        // 切り取り: 700x300 は正方形の上下 28.6% が余白。右半分の絵だけにすると、350x300 の絵が幅いっぱいになる
        let crop = IconCrop::new([500, 286, 1000, 714]);
        let part = load(&wic, &Item { icon: spec.clone(), crop, ..Default::default() }, 64).unwrap();
        assert_eq!((part.w, part.h), (64, 64));
        let (l, t, r, b) = part.opaque_bounds().unwrap();
        assert!(l == 0.0 && r == 1.0 && (t - 0.07).abs() < 0.03 && (b - 0.93).abs() < 0.03, "{t} {b}");
        // 上限を超える画像は、原寸では読まず、アイコンとしては読める
        let p = dir.join("b.bmp");
        bmp(&p, 9000, 20, |_, _| [0, 0, 255]);
        let spec = p.to_string_lossy().into_owned();
        assert!(decode_file(&wic, &spec).is_none());
        let i = load(&wic, &Item { icon: spec, ..Default::default() }, 48).unwrap();
        assert!(i.valid() && i.w == 48 && i.h == 48);
        let _ = std::fs::remove_dir_all(&dir);
        drop(wic);
        release();
    }

    #[test]
    fn shadow_is_padded_and_soft() {
        // 中央 4x4 だけ不透明な 8x8
        let mut data = vec![0u8; 8 * 8 * 4];
        for y in 2..6 {
            for x in 2..6 {
                data[(y * 8 + x) * 4 + 3] = 255;
            }
        }
        let img = IconImage { w: 8, h: 8, data };
        let s = shadow_image(&img, 0x000000, 1.0, 3);
        assert_eq!((s.w, s.h), (14, 14));
        let a = |x: usize, y: usize| s.data[(y * 14 + x) * 4 + 3];
        // 中心は濃く、外へ行くほど薄く、角は 0
        assert!(a(7, 7) > a(7, 3));
        assert!(a(7, 3) > 0);
        assert_eq!(a(0, 0), 0);
        // 3 の倍数でない半径でも、ぼけが画像の端で切れない（いちばん外側の列は 0）
        for radius in [1, 2, 4, 5, 7] {
            let s = shadow_image(&img, 0x000000, 1.0, radius);
            let pad = radius.div_ceil(3) * 3;
            assert_eq!(s.w, 8 + pad * 2, "radius {radius}");
            let w = s.w as usize;
            let edge_max = (0..w).flat_map(|i| [i, (w - 1) * w + i, i * w, i * w + w - 1]).map(|p| s.data[p * 4 + 3]).max().unwrap();
            assert_eq!(edge_max, 0, "radius {radius}");
        }
        let none = shadow_image(&img, 0xFF0000, 0.5, 0);
        assert_eq!((none.w, none.h), (8, 8));
        assert_eq!(none.data[(3 * 8 + 3) * 4 + 3], 128);
        assert_eq!(none.data[(3 * 8 + 3) * 4 + 2], 128);
    }
}
