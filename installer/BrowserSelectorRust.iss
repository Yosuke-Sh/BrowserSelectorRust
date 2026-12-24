; BrowserSelector (Rust) installer. Build: scripts/build-installer.ps1
; Per-user install (no admin): the in-app updater replaces the exe in place.
; /DMyAppVersion=x.y.z[-pre] is passed by the build script; /DSourceExe=<path> points at the built exe.

#ifndef MyAppVersion
  #define MyAppVersion "1.0.0-rc.1"
#endif
#ifndef MyAppNumericVersion
  #define MyAppNumericVersion "1.0.0.0"
#endif
#ifndef SourceExe
  #define SourceExe "..\target\release\browser-selector.exe"
#endif
#ifndef OutDir
  #define OutDir "..\dist"
#endif
#define MyAppName "BrowserSelector (Rust)"
#define MyAppPublisher "Yosuke-Sh"
#define MyAppURL "https://github.com/Yosuke-Sh/BrowserSelectorRust"
#define MyAppExeName "browser-selector.exe"

[Setup]
; Never change this GUID: it identifies the installed app (uninstall entry, upgrade in place).
; It is deliberately different from the WPF version's AppId.
AppId={{06DFBE41-4A8D-4C77-9AD2-2C8156331EBF}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
AppUpdatesURL={#MyAppURL}
PrivilegesRequired=lowest
DefaultDirName={autopf}\BrowserSelectorRust
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
OutputDir={#OutDir}
OutputBaseFilename=BrowserSelectorRust-Setup-{#MyAppVersion}
SetupIconFile=..\assets\icons\app.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
VersionInfoVersion={#MyAppNumericVersion}
VersionInfoCompany={#MyAppPublisher}
VersionInfoDescription={#MyAppName} Setup
; The exe is stopped with --quit (see [Code]); this is the fallback for a stuck instance.
CloseApplications=yes
CloseApplicationsFilter={#MyAppExeName}
RestartApplications=no

[Languages]
Name: "japanese"; MessagesFile: "compiler:Languages\Japanese.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
japanese.TaskRegister=既定のブラウザ候補として登録する（Windows の「既定のアプリ」に表示されます）
english.TaskRegister=Register as a browser (shows up in Windows "Default apps")
japanese.TaskAutostart=Windows 起動時にトレイ常駐で自動起動する
english.TaskAutostart=Start with Windows (resident in the tray)
japanese.AskRemoveData=設定とログ（%APPDATA%\BrowserSelectorRust）も削除しますか？
english.AskRemoveData=Also delete your settings and logs (%APPDATA%\BrowserSelectorRust)?

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "autostart"; Description: "{cm:TaskAutostart}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "register"; Description: "{cm:TaskRegister}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\icons\app.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\CHANGELOG.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#OutDir}\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\app.ico"
Name: "{group}\{cm:UninstallProgram,{#MyAppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\app.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Parameters: "--register"; Tasks: register; Flags: runhidden waituntilterminated
Filename: "{app}\{#MyAppExeName}"; Parameters: "--enable-autostart"; Tasks: autostart; Flags: runhidden waituntilterminated
; Interactive: offer to launch. /SILENT (the in-app updater): relaunch to the tray. /VERYSILENT: never launch.
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#MyAppName}}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\{#MyAppExeName}"; Parameters: "--tray"; Flags: nowait; Check: IsPlainSilent

[UninstallRun]
Filename: "{app}\{#MyAppExeName}"; Parameters: "--quit"; Flags: runhidden waituntilterminated; RunOnceId: "Quit"
Filename: "{app}\{#MyAppExeName}"; Parameters: "--unregister"; Flags: runhidden waituntilterminated; RunOnceId: "Unregister"
Filename: "{app}\{#MyAppExeName}"; Parameters: "--disable-autostart"; Flags: runhidden waituntilterminated; RunOnceId: "DisableAutostart"

[UninstallDelete]
; Update downloads only; settings stay unless the user agrees (see [Code]).
Type: filesandordirs; Name: "{localappdata}\BrowserSelectorRust\updates"

[Code]
// /SILENT but not /VERYSILENT (the in-app updater uses /SILENT).
function IsPlainSilent(): Boolean;
begin
  Result := WizardSilent() and (Pos('/VERYSILENT', Uppercase(GetCmdTail())) = 0);
end;

// Ask a running instance to exit and give it a moment, so the exe can be replaced.
procedure QuitRunningInstance(const Exe: String);
var
  Code: Integer;
begin
  if FileExists(Exe) then
  begin
    Exec(Exe, '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
    Sleep(1500);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  QuitRunningInstance(ExpandConstant('{app}\{#MyAppExeName}'));
  Result := '';
end;

function InitializeUninstall(): Boolean;
begin
  QuitRunningInstance(ExpandConstant('{app}\{#MyAppExeName}'));
  Result := True;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  // Default is to keep user data; a silent uninstall never deletes it.
  if (CurUninstallStep = usPostUninstall) and not UninstallSilent() then
    if MsgBox(CustomMessage('AskRemoveData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
      DelTree(ExpandConstant('{userappdata}\BrowserSelectorRust'), True, True, True);
end;
