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
VersionInfoProductName=Canal
VersionInfoProductTextVersion={#Version}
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

[InstallDelete]
; An earlier name for the entry below.
Type: files; Name: "{autoprograms}\Start Canal.lnk"

[Icons]
; "Canal" is the web app. The other starts the program, and Windows also takes the name shown in
; Task Manager from the entry that points at it.
Name: "{autoprograms}\Canal"; Filename: "{#WebApp}"; IconFilename: "{app}\canal.exe"
Name: "{autoprograms}\Canal Headset Bridge"; Filename: "{app}\canal.exe"; Parameters: "--allow-origin {#Origin}"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Canal"; ValueData: """{app}\canal.exe"" --allow-origin {#Origin}"; Flags: uninsdeletevalue; Tasks: startup
; Installing again with the box cleared takes the old entry away.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Canal"; Flags: deletevalue; Tasks: not startup
; canal: links let the web app start a Canal that is not running. Canal reads nothing after --link,
; so whatever a page puts in the link cannot become an option.
Root: HKCU; Subkey: "Software\Classes\canal"; ValueType: string; ValueData: "URL:Canal"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\canal"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\canal\DefaultIcon"; ValueType: string; ValueData: "{app}\canal.exe,0"
Root: HKCU; Subkey: "Software\Classes\canal\shell\open\command"; ValueType: string; ValueData: """{app}\canal.exe"" --allow-origin {#Origin} --link ""%1"""

[Run]
Filename: "{app}\canal.exe"; Parameters: "--allow-origin {#Origin}"; Flags: nowait runasoriginaluser
Filename: "{#WebApp}"; Description: "Open Canal"; Flags: postinstall shellexec nowait skipifsilent

[Code]
var
  { The version already installed, or empty on a first install. }
  Previous: String;

{ Whether a file calls itself Canal. A downloaded copy can have any name. }
function IsCanal(const Path: String): Boolean;
var
  Shell, Item: Variant;
begin
  Result := False;
  try
    Shell := CreateOleObject('Shell.Application');
    Item := Shell.Namespace(ExtractFileDir(Path)).ParseName(ExtractFileName(Path));
    Result := Item.ExtendedProperty('System.FileDescription') = 'Canal Headset Bridge';
  except
    Log('Could not read what ' + Path + ' is: ' + GetExceptionMessage);
  end;
end;

{ Goes through the running programs for the installed Canal and, with Others, any copy started
  from somewhere else, which would keep the port from the new one. Stops them if asked to, and
  returns where the others are. }
function EachCanal(Stop, Others: Boolean): String;
var
  Locator, Service, Found, Process: Variant;
  Path: String;
  I, Stopped: Integer;
  Installed: Boolean;
begin
  Result := '';
  Stopped := 0;
  try
    Locator := CreateOleObject('WbemScripting.SWbemLocator');
    Service := Locator.ConnectServer('.', 'root\cimv2');
    Found := Service.ExecQuery('SELECT * FROM Win32_Process WHERE Name LIKE ''canal%.exe''');
    for I := 0 to Found.Count - 1 do begin
      Process := Found.ItemIndex(I);
      { Another account's programs do not show where they are. }
      if VarIsNull(Process.ExecutablePath) then
        continue;
      Path := Process.ExecutablePath;
      Installed := CompareText(Path, ExpandConstant('{app}\canal.exe')) = 0;
      if not Installed then begin
        if not Others or not IsCanal(Path) then
          continue;
        Result := Result + '      ' + ExtractFileDir(Path) + #13#10;
      end;
      if Stop then begin
        Log('Closing ' + Path);
        Process.Terminate();
        Stopped := Stopped + 1;
      end;
    end;
    if Stopped > 0 then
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
  { Where Windows lists installed apps; the number is AppId above. }
  if not RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{62A84D16-9AFD-486B-B355-9B051657485E}_is1', 'DisplayVersion', Previous) then
    Previous := '';
  if not HasRazerLibrary() then
    SuppressibleMsgBox('Razer''s THX files were not found for this Windows account.' + #13#10#13#10 +
      'Canal needs them for the sound and microphone settings. Install Razer Synapse and let it set up the headset once; it does not have to stay running.' + #13#10#13#10 +
      'You can carry on: battery, sidetone and auto power-off work without them.',
      mbInformation, MB_OK, IDOK);
  Result := True;
end;

{ An update has nothing new to agree to or to explain. }
function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := (Previous <> '') and ((PageID = wpLicense) or (PageID = wpInfoBefore));
end;

{ Over an installed Canal, the pages that are left say what is about to happen. }
procedure CurPageChanged(CurPageID: Integer);
var
  Verb: String;
begin
  if Previous = '' then
    exit;
  if Previous = '{#Version}' then
    Verb := 'Reinstall'
  else
    Verb := 'Update';
  if (CurPageID = wpSelectTasks) or (CurPageID = wpReady) then
    WizardForm.PageDescriptionLabel.Caption := 'Canal ' + Previous + ' is installed. Setup closes it, installs {#Version} and starts it again.';
  if CurPageID = wpReady then begin
    WizardForm.PageNameLabel.Caption := 'Ready to ' + Lowercase(Verb);
    WizardForm.NextButton.Caption := '&' + Verb;
  end;
  if CurPageID = wpFinished then
    WizardForm.FinishedLabel.Caption := 'Canal {#Version} is installed and running. Open the web app and connect again.';
end;

{ The last page before installing also names any copy from elsewhere that will be closed. }
function UpdateReadyMemo(Space, NewLine, MemoUserInfoInfo, MemoDirInfo, MemoTypeInfo, MemoComponentsInfo, MemoGroupInfo, MemoTasksInfo: String): String;
var
  Others: String;
begin
  Result := MemoTasksInfo;
  Others := EachCanal(False, True);
  if Others <> '' then
    Result := Result + NewLine + NewLine + 'Only one Canal can run, so this copy is closed too:' + NewLine + Others;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  EachCanal(True, True);
  Result := '';
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  { Removing Canal leaves a copy kept somewhere else alone. }
  if CurUninstallStep = usUninstall then
    EachCanal(True, False);
end;
