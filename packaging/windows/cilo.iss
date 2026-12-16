; Inno Setup 6 installer script for Cilo (Windows x64 user-level install — zero UAC required)
; Installed into %LOCALAPPDATA%\Programs\Cilo so the built-in Rust auto-updater can swap binaries
; seamlessly without Administrator elevation prompts.

#ifndef MyAppVersion
  #define MyAppVersion "1.1.8"
#endif

[Setup]
AppId={{B80718AC-0E0C-404C-9B92-089F75B6F071}
AppName=Cilo
AppVersion={#MyAppVersion}
AppVerName=Cilo {#MyAppVersion}
AppPublisher=Cilo Contributors
AppPublisherURL=https://github.com/nikelegend/Cilo
AppSupportURL=https://github.com/nikelegend/Cilo/issues
AppUpdatesURL=https://github.com/nikelegend/Cilo/releases
DefaultDirName={autopf}\Cilo
DefaultGroupName=Cilo
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\..\dist
OutputBaseFilename=Cilo-Setup-x64
SetupIconFile=..\..\assets\cilo.ico
UninstallDisplayIcon={app}\cilo.exe
UninstallDisplayName=Cilo
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\..\target\release\cilo.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\assets\cilo.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\assets\cilo.png"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\dist\cilo-windows-x64\bin\ffmpeg.exe"; DestDir: "{app}\bin"; Flags: ignoreversion
Source: "..\..\dist\cilo-windows-x64\bin\ffprobe.exe"; DestDir: "{app}\bin"; Flags: ignoreversion
Source: "..\..\dist\cilo-windows-x64\bin\FFMPEG-LICENSE.txt"; DestDir: "{app}\bin"; Flags: ignoreversion skipifsourcedoesntexist

[Icons]
Name: "{autoprograms}\Cilo"; Filename: "{app}\cilo.exe"; IconFilename: "{app}\cilo.ico"
Name: "{autodesktop}\Cilo"; Filename: "{app}\cilo.exe"; IconFilename: "{app}\cilo.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\cilo.exe"; Description: "{cm:LaunchProgram,Cilo}"; Flags: nowait postinstall skipifsilent
