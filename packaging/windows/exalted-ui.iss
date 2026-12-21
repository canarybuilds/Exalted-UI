; Exalted-UI Windows x86_64 Installer (Inno Setup 6)
; Per-user install (no admin UAC prompt) with clean silent in-place auto-upgrades.

#ifndef AppVersion
  #define AppVersion "0.0.2"
#endif

[Setup]
AppId={{B8F4C712-9D6E-4A3F-8E21-5C7B3E91A4F0}}
AppName=Exalted-UI
AppVersion={#AppVersion}
AppVerName=Exalted-UI {#AppVersion}
AppPublisher=CanaryBuilds
AppPublisherURL=https://canarybuilds.com
AppSupportURL=https://github.com/canarybuilds/Exalted-UI/issues
AppUpdatesURL=https://github.com/canarybuilds/Exalted-UI/releases
DefaultDirName={autopf}\Exalted-UI
DefaultGroupName=Exalted-UI
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64
ArchitecturesInstallIn64BitMode=x64
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
SetupIconFile=..\..\assets\exalted-icon.ico
UninstallDisplayIcon={app}\exalted-ui.exe
UninstallDisplayName=Exalted-UI
LicenseFile=..\..\LICENSE
OutputDir=..\..\dist
OutputBaseFilename=Exalted-UI-Setup-x86_64
CloseApplications=yes
CloseApplicationsFilter=*.exe,*.dll
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "autostart"; Description: "Launch Exalted-UI automatically when Windows starts"; GroupDescription: "Startup:"; Flags: unchecked

[Files]
Source: "..\..\dist\Exalted-UI-windows-x86_64\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\Exalted-UI"; Filename: "{app}\exalted-ui.exe"
Name: "{autodesktop}\Exalted-UI"; Filename: "{app}\exalted-ui.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Exalted-UI"; ValueData: """{app}\exalted-ui.exe"""; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\exalted-ui.exe"; Description: "{cm:LaunchProgram,Exalted-UI}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\exalted-ui.exe"; Flags: nowait skipifnotsilent
