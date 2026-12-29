[Setup]
AppId=MiniDisplay.SmartMonitor.HID04830065
AppName=MiniDisplay
AppVersion=2.1.0
AppPublisher=l1pa88
AppPublisherURL=https://github.com/l1pa88/MiniDisplay
DefaultDirName={localappdata}\MiniDisplay
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableProgramGroupPage=yes
SetupIconFile=..\assets\MiniDisplay.ico
UninstallDisplayIcon={app}\MiniDisplay.ico
OutputDir=..\build\release
OutputBaseFilename=MiniDisplay-2.1.0-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
[Files]
Source: "..\build\rust-native\MiniDisplay2.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\MiniDisplay.ico"; DestDir: "{app}"
Source: "..\build\rust-native\LibreHardwareMonitor-LICENSE.txt"; DestDir: "{app}"
Source: "Initialize-MiniDisplay.ps1"; DestDir: "{app}"
Source: "..\build\Collection01\Themes\*"; DestDir: "{app}\Themes"; Flags: recursesubdirs onlyifdoesntexist uninsneveruninstall
[Icons]
Name: "{userprograms}\MiniDisplay"; Filename: "{app}\MiniDisplay2.exe"; IconFilename: "{app}\MiniDisplay.ico"
[Run]
Filename: "{app}\MiniDisplay2.exe"; Description: "MiniDisplay"; Flags: nowait postinstall skipifsilent
[Code]
procedure Configure(Options: String);
var Status: Integer;
begin
  if not Exec(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
    ExpandConstant('-NoProfile -NonInteractive -ExecutionPolicy Bypass -File "{app}\Initialize-MiniDisplay.ps1" ')+Options,
    '', SW_HIDE, ewWaitUntilTerminated, Status) or (Status <> 0) then
    SuppressibleMsgBox('MiniDisplay setup failed. Check Initialize-MiniDisplay.ps1 and Task Scheduler.', mbError, MB_OK, IDOK);
end;
procedure CurStepChanged(Step: TSetupStep);
begin
  if Step = ssPostInstall then Configure('');
end;
procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step = usUninstall then Configure('-Remove');
end;
