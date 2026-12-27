; RSDock インストーラー（Inno Setup 7）
; build.ps1 で release\rsdock\ を作ってから、このファイルを開いてコンパイルする。
; バージョンは、release\rsdock\rsdock.exe のバージョン情報から取る。
; 出力は release\RSDock-Setup-<バージョン>.exe

#define MyAppName "RSDock"
#define MyAppPublisher "Zheneha"
#define MyAppExeName "rsdock.exe"
#define MyAppVersion GetStringFileInfo("release\rsdock\" + MyAppExeName, "ProductVersion")
#define MyAppURL "https://github.com/Zheneha/RSDock"

[Setup]
AppId={{8E7A5C2E-4B1D-4E6F-9A3C-5D2F1A9B7C04}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
VersionInfoVersion={#MyAppVersion}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
DefaultDirName={autopf}\{#MyAppName}
DisableProgramGroupPage=yes
LicenseFile=LICENSE
OutputDir=release
OutputBaseFilename=RSDock-Setup-{#MyAppVersion}
SetupIconFile=assets\icon.ico
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; 管理者権限なしで、使う人ごとにインストールする
PrivilegesRequired=lowest
; ドックが起動中なら、終了するよう知らせて待つ（テーマエディタの保存していない変更を失わないように、こちらからは閉じない）
AppMutex=RSDock.SingleInstance
CloseApplications=no
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\{#MyAppExeName}
UninstallDisplayName={#MyAppName}

[Languages]
Name: "japanese"; MessagesFile: "compiler:Languages\Japanese.isl"

[Tasks]
Name: "desktopicon"; Description: "デスクトップにショートカットを作る"; GroupDescription: "追加のショートカット:"; Flags: unchecked

[Files]
Source: "release\rsdock\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "release\rsdock\licenses.html"; DestDir: "{app}"; Flags: ignoreversion
; 見本テーマは、更新で上書きしない（使う人が直したものを残す）
Source: "release\rsdock\themes\*"; DestDir: "{app}\themes"; Flags: ignoreversion recursesubdirs createallsubdirs onlyifdoesntexist

[Dirs]
; アイコンの画像を置く空のフォルダ
Name: "{app}\icons"

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{#MyAppName} を起動する"; Flags: nowait postinstall skipifsilent unchecked

; アンインストールでは設定（%APPDATA%\RSDock\）を残す。
; 自動起動は既定オフで、アプリ側の設定で切り替えるため、ここでは登録しない。
; ただし、アプリが作った自動起動のショートカットがこの exe を指しているときは、行き先が無くなるので一緒に消す。

[Code]
procedure DeleteAutorunLink;
var
  Link, Target: String;
  Shell: Variant;
begin
  Link := ExpandConstant('{userstartup}\{#MyAppName}.lnk');
  if not FileExists(Link) then
    Exit;
  try
    Shell := CreateOleObject('WScript.Shell');
    Target := Shell.CreateShortcut(Link).TargetPath;
    if CompareText(Target, ExpandConstant('{app}\{#MyAppExeName}')) = 0 then
      DeleteFile(Link);
  except
    Log('自動起動のショートカットを確かめられませんでした: ' + GetExceptionMessage);
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    DeleteAutorunLink;
end;
