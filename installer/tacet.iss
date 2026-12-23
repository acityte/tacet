; Makes TacetSetup.exe. Run build.ps1 instead of this file: it fills in the version and the paths.

[Setup]
AppId={{7B0C2B0E-6B0F-4C0B-9C55-7A1D6A2E9F41}
AppName=Tacet
AppVersion={#Version}
AppPublisher=acityte
AppPublisherURL=https://github.com/acityte/tacet
AppSupportURL=https://github.com/acityte/tacet/issues
; Only for this user, so it needs no administrator.
PrivilegesRequired=lowest
DefaultDirName={autopf}\Tacet
DisableDirPage=yes
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; The first Windows that lets programs control another program's music.
MinVersion=10.0.17763
OutputDir={#Out}
OutputBaseFilename=TacetSetup-{#Version}
SetupIconFile=..\assets\tacet.ico
UninstallDisplayIcon={app}\tacet.exe
WizardStyle=modern dynamic
WizardSmallImageFile=icon.png
WizardSmallImageFileDynamicDark=icon.png
; Tacet is closed in the code below.
CloseApplications=no

[Tasks]
Name: startup; Description: "Start Tacet when I sign in to Windows"; Flags: unchecked
Name: desktop; Description: "Add an icon to the desktop"; Flags: unchecked

[Files]
Source: "{#Program}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}\licenses"; DestName: "Tacet.txt"; Flags: ignoreversion
Source: "..\fonts\licenses\*"; DestDir: "{app}\licenses\fonts"; Flags: ignoreversion
Source: "{#WindowsLicense}"; DestDir: "{app}\licenses"; DestName: "windows-rs.txt"; Flags: ignoreversion
Source: "{#RustLicense}"; DestDir: "{app}\licenses"; DestName: "Rust.html"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Tacet"; Filename: "{app}\tacet.exe"
Name: "{autodesktop}\Tacet"; Filename: "{app}\tacet.exe"; Tasks: desktop

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Tacet"; ValueData: """{app}\tacet.exe"""; Flags: uninsdeletevalue; Tasks: startup
; Turned off when installing again.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Tacet"; Flags: deletevalue; Tasks: not startup

[Run]
Filename: "{app}\tacet.exe"; Description: "Open Tacet"; Flags: nowait postinstall skipifsilent

[Code]
const
  WM_CLOSE = $0010;

{ Windows can't replace or delete a program that is open. }
function CloseTacet: Boolean;
var
  Window: HWND;
  Tries: Integer;
begin
  Window := FindWindowByClassName('TacetOverlay');
  if Window <> 0 then
    PostMessage(Window, WM_CLOSE, 0, 0);
  Tries := 0;
  while CheckForMutexes('TacetSingleInstance') and (Tries < 50) do
  begin
    Sleep(100);
    Tries := Tries + 1;
  end;
  Result := not CheckForMutexes('TacetSingleInstance');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if not CloseTacet then
    Result := 'Tacet is still open. Close it and try again.';
end;

function InitializeUninstall: Boolean;
begin
  Result := CloseTacet;
  if not Result then
    SuppressibleMsgBox('Tacet is still open. Close it and try again.', mbError, MB_OK, IDOK);
end;
