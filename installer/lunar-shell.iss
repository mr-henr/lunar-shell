; Lunar Shell installer (Inno Setup 6).
;
; A per-user install: no administrator rights, no UAC prompt, files in
; %LOCALAPPDATA%\Programs\Lunar Shell, and sign-in start the same way the
; settings make it (a logon task for the current user, or the Run key where
; tasks are not allowed). No services or elevation.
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

[Run]
; One way to start at sign-in, shared with Settings > Start with Windows.
Filename: "{app}\lunar.exe"; Parameters: "--install-autostart"; Flags: runhidden waituntilterminated; Tasks: autostart
Filename: "{app}\lunar.exe"; Description: "{cm:StartNow}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; Stop starting at sign-in, unless that start runs another copy of Lunar.
Filename: "{app}\lunar-ui.exe"; Parameters: "--remove-autostart"; Flags: runhidden waituntilterminated; RunOnceId: "RemoveAutostart"
; Ask Lunar to close (it restores the native taskbar on the way out), force
; it if it does not, then make sure the taskbar is back.
Filename: "{sys}\taskkill.exe"; Parameters: "/IM lunar.exe"; Flags: runhidden waituntilterminated; RunOnceId: "StopSupervisor"
Filename: "{sys}\taskkill.exe"; Parameters: "/IM lunar-ui.exe"; Flags: runhidden waituntilterminated; RunOnceId: "StopUi"
Filename: "{sys}\timeout.exe"; Parameters: "/t 2 /nobreak"; Flags: runhidden waituntilterminated; RunOnceId: "Wait"
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM lunar.exe"; Flags: runhidden waituntilterminated; RunOnceId: "KillSupervisor"
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM lunar-ui.exe"; Flags: runhidden waituntilterminated; RunOnceId: "KillUi"
Filename: "{app}\lunar-ui.exe"; Parameters: "--restore-taskbar"; Flags: runhidden waituntilterminated; RunOnceId: "RestoreTaskbar"
; Windows' own screen saver and lock screen picture, as they were.
Filename: "{app}\lunar-ui.exe"; Parameters: "--restore-screens"; Flags: runhidden waituntilterminated; RunOnceId: "RestoreScreens"

[UninstallDelete]
; The wallpaper cache (light copies of videos) is rebuilt freely. Settings
; in %APPDATA%\Lunar and the logs are kept, so a reinstall keeps them and
; a problem can still be reported after uninstalling.
Type: filesandordirs; Name: "{localappdata}\Lunar\wallpapers"
; Windows keeps a copy of its own of the lock screen's picture.
Type: filesandordirs; Name: "{localappdata}\Lunar\lockscreen"
