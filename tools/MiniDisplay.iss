[Setup]
AppId=MiniDisplay.SmartMonitor.HID04830065
AppName=MiniDisplay
AppVersion=2.1.1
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
OutputBaseFilename=MiniDisplay-2.1.1-Setup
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
Source: "..\build\Collection01\Themes\*"; DestDir: "{app}\Themes"; Excludes: "Terminal - Phosphor\*"; Flags: recursesubdirs onlyifdoesntexist uninsneveruninstall
Source: "..\build\Collection01\Themes\Terminal - Phosphor\*"; DestDir: "{app}\Themes\Terminal - Phosphor"; Check: CanUpdateGraph; Flags: recursesubdirs ignoreversion uninsneveruninstall
Source: "..\assets\Themes\*"; DestDir: "{app}\Themes"; Flags: recursesubdirs onlyifdoesntexist uninsneveruninstall
[Icons]
Name: "{userprograms}\MiniDisplay"; Filename: "{app}\MiniDisplay2.exe"; IconFilename: "{app}\MiniDisplay.ico"
[Run]
Filename: "{app}\MiniDisplay2.exe"; Description: "MiniDisplay"; Flags: nowait postinstall skipifsilent
[Code]
var UpdateGraph: Boolean;
function CanUpdateGraph: Boolean;
begin
  Result := UpdateGraph;
end;
procedure CheckGraph;
var Dir: String;
begin
  Dir := ExpandConstant('{app}\Themes\Terminal - Phosphor');
  UpdateGraph := not DirExists(Dir);
  if not UpdateGraph then
  try
    UpdateGraph := True
    and (GetSHA256OfFile(Dir + '\editor.json') = 'a194f5ab59b7668380b641205f289666ba3cfccd374196d25bb169074f524954')
    and (GetSHA256OfFile(Dir + '\layout.dat') = 'd9eee6467f8317890befc91e337b43cfa1e0ed1eb65537b21941e3c28be30e83')
    and (GetSHA256OfFile(Dir + '\layout.json') = '2c023d0ccbca168cc2cc4778f8f1693cc99b85ee9e6dd36f7ba511a8ed68373f')
    and (GetSHA256OfFile(Dir + '\mapping.json') = '26022835e750fde11fc79124f800e43fa133f24463c025eeb752461af4b46cc9')
    and (GetSHA256OfFile(Dir + '\preview.png') = '27d5512d06e3c3eaacf22156909084891ccd832caf0e78afc10be669faea86f1')
    and (GetSHA256OfFile(Dir + '\report.json') = '74ec290094115b7fb95ef5eb7be8139966605cd4c10177aa4b6a5189e3e4e42b')
    and (GetSHA256OfFile(Dir + '\resources.json') = '004e3cbd4441442f7f3bf62a10275a8b9439d8c2946402d1f41f442099f15e91')
    and (GetSHA256OfFile(Dir + '\theme.dat') = 'faad7c2281002caf8cba1695c1a07648a79290d81f1cc991eaa51f77e5420ff7');
  except
    UpdateGraph := False;
  end;
end;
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
  if Step = ssInstall then CheckGraph;
  if Step = ssPostInstall then Configure('');
end;
procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step = usUninstall then Configure('-Remove');
end;
