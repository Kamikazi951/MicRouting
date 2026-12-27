; Built by .github/workflows/release.yml:  ISCC /DVersion=0.1.0 installer\MicRouting.iss
#ifndef Version
  #define Version "0.0.0"
#endif
[Setup]
AppId={{7B0C5B0E-6D0B-4B63-9C0E-2A1D5C7E9F41}
AppName=MicRouting
AppVersion={#Version}
AppPublisher=Kamikazi951
AppPublisherURL=https://github.com/Kamikazi951/MicRouting
; Only for this user, so Windows never asks for administrator rights.
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\MicRouting
DisableDirPage=yes
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19041
OutputDir=..\target\installer
OutputBaseFilename=MicRouting-Setup-{#Version}
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\MicRouting.exe
LicenseFile=..\LICENSE
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; MicRouting closes itself when asked with --quit (see below).
CloseApplications=no
; The program has its own switch for this, so the registry says what the user wants now, not the last installation.
UsePreviousTasks=no

[Tasks]
Name: startup; Description: "Start with Windows, quietly beside the clock (recommended)"; Check: not SwitchedOff
Name: startagain; Description: "Start with Windows, quietly beside the clock"; Flags: unchecked; Check: SwitchedOff
Name: desktop; Description: "Put an icon on the desktop"; Flags: unchecked

[Files]
Source: "..\target\release\microuting.exe"; DestDir: "{app}"; DestName: "MicRouting.exe"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\THIRD-PARTY.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\MicRouting"; Filename: "{app}\MicRouting.exe"
Name: "{userdesktop}\MicRouting"; Filename: "{app}\MicRouting.exe"; Tasks: desktop

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "MicRouting"; ValueData: """{app}\MicRouting.exe"" --hidden"; Tasks: startup or startagain

[Run]
Filename: "{app}\MicRouting.exe"; Description: "Open MicRouting"; Flags: nowait postinstall skipifsilent
; The program updates itself with /SILENT /RELAUNCH=--open (or --hidden) and expects to be opened again.
Filename: "{app}\MicRouting.exe"; Parameters: "{param:RELAUNCH|}"; Flags: nowait; Check: Relaunch

[Code]
var
  Closed, Done: Boolean;

const
  Run = 'Software\Microsoft\Windows\CurrentVersion\Run';

{ Installed before, and the user switched "Start with Windows" off since. }
function SwitchedOff(): Boolean;
begin
  Result := FileExists(ExpandConstant('{localappdata}\Programs\MicRouting\MicRouting.exe')) and not RegValueExists(HKCU, Run, 'MicRouting');
end;

function Relaunch(): Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCH|}') <> '';
end;

{ False when the running copy did not close. }
function QuitRunningCopy(): Boolean;
var
  Code: Integer;
begin
  Result := True;
  if FileExists(ExpandConstant('{app}\MicRouting.exe')) then
    Result := Exec(ExpandConstant('{app}\MicRouting.exe'), '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if not QuitRunningCopy() then
    Result := 'MicRouting is still open. Right-click its icon beside the clock, choose Quit, and try again.'
  else
    Closed := True;
end;

{ An update that fails half way must not leave the user without a mic. }
procedure DeinitializeSetup();
var
  Code: Integer;
begin
  if Closed and not Done and Relaunch() then
    Exec(ExpandConstant('{app}\MicRouting.exe'), ExpandConstant('{param:RELAUNCH|}'), '', SW_SHOWNORMAL, ewNoWait, Code);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    Done := True;
  if (CurStep = ssPostInstall) and not WizardIsTaskSelected('startup or startagain') then
    RegDeleteValue(HKCU, Run, 'MicRouting');
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    QuitRunningCopy();
    { The switch inside the program may have written this, not only the installer. }
    RegDeleteValue(HKCU, Run, 'MicRouting');
    { Where Windows notes that the user switched it off in Task Manager; it would block a later installation. }
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run', 'MicRouting');
  end;
end;
