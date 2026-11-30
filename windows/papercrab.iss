; Inno Setup script for Papercrab.
; Build: cargo build --release, then
;   iscc /DAppVersion=<version> windows\papercrab.iss
; Output: windows\Output\papercrab-setup-<version>-windows-x86_64.exe
;
; Installs for the current user by default (no administrator prompt). The uninstaller it
; leaves beside papercrab.exe (unins000.exe) is how the app knows it may update itself
; (src/update.rs).

#define AppName "Papercrab"
#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#define AppExe "papercrab.exe"

[Setup]
AppId={{3F6B2C91-8D4E-4A57-B1C0-5E9A7D2F4B68}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=Ninso112
AppPublisherURL=https://github.com/Ninso112/papercrab
AppSupportURL=https://github.com/Ninso112/papercrab/issues
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputBaseFilename=papercrab-setup-{#AppVersion}-windows-x86_64
Compression=lzma2/ultra
SolidCompression=yes
WizardStyle=modern
SetupIconFile=..\assets\logo\papercrab.ico
UninstallDisplayIcon={app}\{#AppExe}
CloseApplications=yes
LicenseFile=..\LICENSE

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "german"; MessagesFile: "compiler:Languages\German.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{group}\{cm:UninstallProgram,{#AppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; What an in-app update leaves behind until the next start.
Type: files; Name: "{app}\papercrab.old.exe"
Type: filesandordirs; Name: "{app}\.update"
