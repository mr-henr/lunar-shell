; Lunar Shell installer (Inno Setup 6).
;
; A per-user install: no administrator rights, no UAC prompt, files in
; %LOCALAPPDATA%\Programs\Lunar Shell, sign-in start through the current
; user's Run key. No services, scheduled tasks or elevation, which keeps
; antivirus heuristics quiet and makes uninstalling complete.
;
; Build (on Windows, after `cargo build --release`):
;   iscc /DAppVersion=0.1.0 installer\lunar-shell.iss
; The release workflow does this for every version tag.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#define AppName "Lunar Shell"
#define Bin "..\target\release"

[Setup]
AppId={{44A1CD6B-7C5A-42E0-AF97-65DE45F795B0}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Flavio Henrique
AppPublisherURL=https://github.com/mr-henr/lunar-shell
DefaultDirName={localappdata}\Programs\Lunar Shell
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
DisableDirPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.18362
OutputDir=..\target\installer
OutputBaseFilename=LunarShell-Setup-{#AppVersion}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
LicenseFile=..\LICENSE
UninstallDisplayName={#AppName}
UninstallDisplayIcon={app}\lunar-ui.exe
; Close a running Lunar before replacing its files (graceful, through the
; Restart Manager); it is started again at the end.
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[CustomMessages]
en.AutoStart=Start Lunar Shell when I sign in
ptbr.AutoStart=Iniciar o Lunar Shell quando eu entrar no Windows
en.StartNow=Start Lunar Shell now
ptbr.StartNow=Iniciar o Lunar Shell agora

[Tasks]
Name: "autostart"; Description: "{cm:AutoStart}"

[Files]
Source: "{#Bin}\lunar.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Bin}\lunar-ui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\packaging\*"; DestDir: "{app}\packaging"; Flags: ignoreversion recursesubdirs
Source: "..\scripts\*"; DestDir: "{app}\scripts"; Flags: ignoreversion recursesubdirs
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.pt-BR.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\{#AppName}"; Filename: "{app}\lunar.exe"; WorkingDir: "{app}"
Name: "{userprograms}\{#AppName} - Restore taskbar"; Filename: "{app}\lunar-ui.exe"; Parameters: "--restore-taskbar"; WorkingDir: "{app}"

[Registry]
; Same value the app's own --install-autostart writes, so either way the
; uninstaller removes it.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "LunarShell"; ValueData: """{app}\lunar.exe"""; Tasks: autostart; Flags: uninsdeletevalue

[Run]
Filename: "{app}\lunar.exe"; Description: "{cm:StartNow}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; Ask Lunar to close (it restores the native taskbar on the way out), force
; it if it does not, then make sure the taskbar is back.
Filename: "{sys}\taskkill.exe"; Parameters: "/IM lunar.exe"; Flags: runhidden waituntilterminated; RunOnceId: "StopSupervisor"
Filename: "{sys}\taskkill.exe"; Parameters: "/IM lunar-ui.exe"; Flags: runhidden waituntilterminated; RunOnceId: "StopUi"
Filename: "{sys}\timeout.exe"; Parameters: "/t 2 /nobreak"; Flags: runhidden waituntilterminated; RunOnceId: "Wait"
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM lunar.exe"; Flags: runhidden waituntilterminated; RunOnceId: "KillSupervisor"
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM lunar-ui.exe"; Flags: runhidden waituntilterminated; RunOnceId: "KillUi"
Filename: "{app}\lunar-ui.exe"; Parameters: "--restore-taskbar"; Flags: runhidden waituntilterminated; RunOnceId: "RestoreTaskbar"

[UninstallDelete]
; Logs and the wallpaper cache are rebuilt freely. Settings in
; %APPDATA%\Lunar are kept, as most apps do, so a reinstall keeps them.
Type: filesandordirs; Name: "{localappdata}\Lunar\wallpapers"
Type: filesandordirs; Name: "{localappdata}\Lunar\logs"
