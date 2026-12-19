; Canal's installer: for one user, no administrator rights, nothing outside their profile.
; Build: ISCC /DVersion=0.9.0 installer\canal.iss  (after cargo build --release in bridge\)

#ifndef Version
  #error Pass the version: /DVersion=x.y.z
#endif
#ifndef Exe
  #define Exe "..\bridge\target\release\canal.exe"
#endif

; The one web page the installed Canal will pair with. A fork should change these three.
#define Origin "https://edisonthedev.github.io"
#define WebApp "https://edisonthedev.github.io/canal/"
#define Repo "https://github.com/edisonthedev/canal"

[Setup]
AppId={{62A84D16-9AFD-486B-B355-9B051657485E}
AppName=Canal
AppVersion={#Version}
AppVerName=Canal {#Version}
AppPublisher=edisonthedev
AppPublisherURL={#Repo}
AppSupportURL={#Repo}/issues
AppUpdatesURL={#Repo}/releases
VersionInfoVersion={#Version}
PrivilegesRequired=lowest
DefaultDirName={autopf}\Canal
DisableDirPage=yes
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
InfoBeforeFile=before-install.txt
#if FileExists(AddBackslash(SourcePath) + "..\LICENSE")
LicenseFile=..\LICENSE
#endif
OutputDir=..\dist
OutputBaseFilename=canal-setup-{#Version}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
SetupIconFile=..\bridge\assets\canal.ico
UninstallDisplayName=Canal
UninstallDisplayIcon={app}\canal.exe
; Canal has no window to ask politely, so the code below stops it instead.
CloseApplications=no

[Tasks]
Name: startup; Description: "Start Canal when I sign in"

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "canal.exe"; Flags: ignoreversion
#if FileExists(AddBackslash(SourcePath) + "..\LICENSE")
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
#endif

[Icons]
Name: "{autoprograms}\Canal"; Filename: "{#WebApp}"; IconFilename: "{app}\canal.exe"
Name: "{autoprograms}\Start Canal"; Filename: "{app}\canal.exe"; Parameters: "--allow-origin {#Origin}"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Canal"; ValueData: """{app}\canal.exe"" --allow-origin {#Origin}"; Flags: uninsdeletevalue; Tasks: startup
; Installing again with the box cleared takes the old entry away.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Canal"; Flags: deletevalue; Tasks: not startup

[Run]
Filename: "{app}\canal.exe"; Parameters: "--allow-origin {#Origin}"; Flags: nowait runasoriginaluser
Filename: "{#WebApp}"; Description: "Open Canal"; Flags: postinstall shellexec nowait skipifsilent

[Code]
{ Stops the Canal that runs from the install folder, and no other. }
procedure StopCanal();
var
  Locator, Service, Found: Variant;
  Path: String;
  I: Integer;
begin
  Path := ExpandConstant('{app}\canal.exe');
  StringChangeEx(Path, '\', '\\', True);
  StringChangeEx(Path, '''', '\''', True);
  try
    Locator := CreateOleObject('WbemScripting.SWbemLocator');
    Service := Locator.ConnectServer('.', 'root\cimv2');
    Found := Service.ExecQuery('SELECT * FROM Win32_Process WHERE ExecutablePath = ''' + Path + '''');
    for I := 0 to Found.Count - 1 do
      Found.ItemIndex(I).Terminate();
    if Found.Count > 0 then
      Sleep(500);
  except
    Log('Could not look for a running Canal: ' + GetExceptionMessage);
  end;
end;

function HasRazerLibrary(): Boolean;
var
  Found: TFindRec;
begin
  Result := FindFirst(ExpandConstant('{localappdata}\Razer\RazerAppEngine\User Data\Apps\Common\thxv3common\ThxV3Native*.dll'), Found);
  if Result then
    FindClose(Found);
end;

function InitializeSetup(): Boolean;
begin
  if not HasRazerLibrary() then
    SuppressibleMsgBox('Razer''s THX files were not found for this Windows account.' + #13#10#13#10 +
      'Canal needs them for the sound and microphone settings. Install Razer Synapse and let it set up the headset once; it does not have to stay running.' + #13#10#13#10 +
      'You can carry on: battery, sidetone and auto power-off work without them.',
      mbInformation, MB_OK, IDOK);
  Result := True;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopCanal();
  Result := '';
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    StopCanal();
end;
