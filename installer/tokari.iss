; Build first: cargo build --release -p tokari-desktop
; Then: python tools\lisensi.py installer\output\LICENSE-pustaka.txt
; Then: ISCC.exe /DBinDir=<folder with tokari.exe> installer\tokari.iss
#ifndef BinDir
  #define BinDir "..\target\release"
#endif

; The one place the version is written is Cargo.toml.
#define AppVer ReadIni(AddBackslash(SourcePath) + "..\Cargo.toml", "workspace.package", "version")
#if AppVer == ""
  #error No version in Cargo.toml
#endif

[Setup]
AppId={{7E1B3C52-9C4F-4E55-9B0B-2E2C6A1D5F10}
AppName=Tokari POS
AppVersion={#AppVer}
AppPublisher=Tokari POS
DefaultDirName={autopf}\Tokari POS
DefaultGroupName=Tokari POS
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile=..\LICENSE
OutputDir=output
OutputBaseFilename=tokari-pos-{#AppVer}-setup
SetupIconFile=..\assets\tokari.ico
UninstallDisplayIcon={app}\tokari.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; The app holds this mutex, so setup and uninstall ask to close it first.
AppMutex=TokariPOS

[Files]
Source: "{#BinDir}\tokari.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\crates\tokari-print\fonts\OFL.txt"; DestDir: "{app}"; DestName: "LICENSE-font.txt"; Flags: ignoreversion
Source: "output\LICENSE-pustaka.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Tokari POS"; Filename: "{app}\tokari.exe"
Name: "{autodesktop}\Tokari POS"; Filename: "{app}\tokari.exe"; Tasks: desktopicon

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Run]
Filename: "{app}\tokari.exe"; Description: "{cm:LaunchProgram,Tokari POS}"; Flags: nowait postinstall skipifsilent

; Sales data in %LOCALAPPDATA%\TokariPOS is not listed here on purpose:
; uninstalling must not delete it.
