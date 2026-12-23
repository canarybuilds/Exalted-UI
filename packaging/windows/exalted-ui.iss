; Exalted-UI Windows x86_64 Installer (Inno Setup 6)
; Per-user install (no admin UAC prompt) with clean previous-install removal and silent upgrades.

#ifndef AppVersion
  #define AppVersion "0.0.14"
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
UsePreviousAppDir=yes
DisableDirPage=auto
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64
ArchitecturesInstallIn64BitMode=x64
Compression=lzma2/fast
SolidCompression=yes
WizardStyle=modern
SetupIconFile=..\..\assets\exalted-icon.ico
UninstallDisplayIcon={app}\exalted-ui.exe
UninstallDisplayName=Exalted-UI
LicenseFile=..\..\LICENSE
OutputDir=..\..\dist
OutputBaseFilename=Exalted-UI-Setup-x86_64
CloseApplications=force
CloseApplicationsFilter=*.exe,*.dll
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "autostart"; Description: "Launch Exalted-UI automatically when Windows starts"; GroupDescription: "Startup:"; Flags: unchecked

[InstallDelete]
; Clear any stale runtime binaries, DLLs, temp files, or legacy folders before copying fresh files
; (user config, hotkeys, saved searches, history, and Notes live in %APPDATA% / Documents and stay intact).
Type: files; Name: "{app}\*.exe"
Type: files; Name: "{app}\*.dll"
Type: files; Name: "{app}\*.old"
Type: files; Name: "{app}\*.tmp"
Type: files; Name: "{app}\*.new"
Type: files; Name: "{app}\README.md"
Type: files; Name: "{app}\LICENSE"
Type: files; Name: "{app}\CHANGELOG.md"
Type: filesandordirs; Name: "{app}\etc"
Type: filesandordirs; Name: "{app}\lib"
Type: filesandordirs; Name: "{app}\share"
Type: filesandordirs; Name: "{app}\bin"

[Files]
Source: "..\..\dist\Exalted-UI-windows-x86_64\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\Exalted-UI"; Filename: "{app}\exalted-ui.exe"
Name: "{autodesktop}\Exalted-UI"; Filename: "{app}\exalted-ui.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Exalted-UI"; ValueData: """{app}\exalted-ui.exe"""; Flags: uninsdeletevalue; Tasks: autostart

[UninstallDelete]
Type: files; Name: "{app}\*.old"
Type: files; Name: "{app}\*.tmp"
Type: files; Name: "{app}\*.new"
Type: files; Name: "{app}\*.log"

[Run]
Filename: "{app}\exalted-ui.exe"; Description: "{cm:LaunchProgram,Exalted-UI}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\exalted-ui.exe"; Flags: nowait skipifnotsilent

[Code]
const
  EXALTED_UNINST_KEY = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{B8F4C712-9D6E-4A3F-8E21-5C7B3E91A4F0}_is1';
  EXALTED_INSTANCE_MUTEX = 'Local\Exalted-UI-SingleInstance-v1';

function IsSafeExaltedDir(const Dir: String): Boolean;
var
  CleanDir, Leaf: String;
begin
  CleanDir := RemoveBackslashUnlessRoot(Trim(Dir));
  Leaf := ExtractFileName(CleanDir);
  Result := (CleanDir <> '') and (CompareText(Leaf, 'Exalted-UI') = 0);
end;

procedure WaitForExaltedMutexClear(MaxWaitMs: Integer);
var
  Elapsed: Integer;
begin
  Elapsed := 0;
  while CheckForMutexes(EXALTED_INSTANCE_MUTEX) and (Elapsed < MaxWaitMs) do
  begin
    Sleep(50);
    Elapsed := Elapsed + 50;
  end;
end;

procedure StopRunningExaltedUI();
var
  ResultCode: Integer;
begin
  // Force-stop any running Exalted-UI instance so Windows releases all .exe and .dll locks cleanly.
  // Never pass /T (tree-kill): during silent self-updates this installer is spawned as a child of
  // exalted-ui.exe, so /T would terminate the installer itself before any files are updated.
  Exec(
    ExpandConstant('{sys}\taskkill.exe'),
    '/F /IM exalted-ui.exe',
    '',
    SW_HIDE,
    ewWaitUntilTerminated,
    ResultCode
  );
  if ResultCode = 0 then
  begin
    WaitForExaltedMutexClear(1000);
    Sleep(150);
  end;
end;

procedure CleanPreviousInstallForRoot(RootKey: Integer);
var
  UninstallStr, UninstallExe, PrevDir: String;
  ResultCode: Integer;
begin
  PrevDir := '';
  RegQueryStringValue(RootKey, EXALTED_UNINST_KEY, 'InstallLocation', PrevDir);

  if RegQueryStringValue(RootKey, EXALTED_UNINST_KEY, 'UninstallString', UninstallStr) then
  begin
    UninstallExe := RemoveQuotes(Trim(UninstallStr));
    if (UninstallExe <> '') and FileExists(UninstallExe) then
    begin
      Exec(
        UninstallExe,
        '/VERYSILENT /NORESTART /SUPPRESSMSGBOXES /CLOSEAPPLICATIONS',
        '',
        SW_HIDE,
        ewWaitUntilTerminated,
        ResultCode
      );
      Sleep(200);
    end;
  end;

  if (PrevDir <> '') and DirExists(PrevDir) and IsSafeExaltedDir(PrevDir) then
  begin
    DelTree(PrevDir, False, True, True);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  TargetDir: String;
begin
  // During silent self-updates, give the previous exalted-ui.exe process a short window to exit
  // cleanly on its own before stopping any lingering instance or running an older uninstaller
  // (older installers/uninstallers may still carry /T, so exalted-ui.exe must be gone first).
  if WizardSilent then
  begin
    WaitForExaltedMutexClear(1200);
  end;
  StopRunningExaltedUI();
  CleanPreviousInstallForRoot(HKCU);
  CleanPreviousInstallForRoot(HKLM);
  // Only stop a second time if an instance somehow relaunched during cleanup.
  if CheckForMutexes(EXALTED_INSTANCE_MUTEX) then
  begin
    StopRunningExaltedUI();
  end;
  TargetDir := ExpandConstant('{app}');
  if DirExists(TargetDir) and IsSafeExaltedDir(TargetDir) then
  begin
    DelTree(TargetDir, False, True, True);
  end;
  Result := '';
end;

function InitializeUninstall(): Boolean;
begin
  StopRunningExaltedUI();
  Result := True;
end;
