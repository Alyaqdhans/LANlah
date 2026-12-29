; The setup for Windows. build.ps1 makes it.
;
;   iscc /DVersion=0.1.0 /DSource=<folder with lanlah.exe> /DOutput=<folder> packaging\windows\lanlah.iss
;
; It installs for the current user without asking for anything. Whoever installs
; for everybody can also open the firewall, so that Windows does not ask later.
;
; Its uninstaller asks whether everything that LANlah has kept should go as well.
; With /SILENT or /VERYSILENT it does not ask, and only /REMOVEDATA removes that.

#ifndef Version
  #error "Pass the version with /DVersion="
#endif
#ifndef Source
  #error "Pass the folder with lanlah.exe with /DSource="
#endif
#ifndef Output
  #error "Pass the folder for the setup with /DOutput="
#endif
#define Home "https://github.com/Alyaqdhans/LANlah"

[Setup]
AppId={{6E3B0B7C-6A0B-4B7E-9E57-2F0B5D1C4A91}
AppName=LANlah
AppVersion={#Version}
AppVerName=LANlah {#Version}
AppPublisher=Alyaqdhans
AppPublisherURL={#Home}
AppSupportURL={#Home}/issues
AppUpdatesURL={#Home}/releases
VersionInfoVersion={#Version}
DefaultDirName={autopf}\LANlah
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog commandline
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputDir={#Output}
OutputBaseFilename=LANlah-{#Version}-windows-x64-setup
SetupIconFile=..\..\assets\icon\lanlah.ico
UninstallDisplayIcon={app}\lanlah.exe
UninstallDisplayName=LANlah
WizardStyle=modern dynamic
ShowLanguageDialog=auto
Compression=lzma2/ultra64
SolidCompression=yes
; A LANlah that runs says goodbye, and is there again after an update.
CloseApplications=yes
RestartApplications=yes
; Tells everybody else right away.
ChangesAssociations=yes
ChangesEnvironment=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ar"; MessagesFile: "compiler:Languages\Arabic.isl"

[CustomMessages]
en.Networks=Networks:
ar.Networks=الشبكات:
en.Firewall=Let people on your networks connect to you (opens the Windows firewall for LANlah)
ar.Firewall=السماح لمن على شبكاتك بالاتصال بك (يفتح جدار حماية Windows لبرنامج LANlah)

en.Terminal=Terminals:
ar.Terminal=الطرفيات:
en.Path=Let terminals find the command lanlah (adds its folder to PATH)
ar.Path=السماح للطرفيات بالعثور على الأمر lanlah (يضيف مجلده إلى PATH)
en.Plugin=Plugin for LANlah
ar.Plugin=إضافة لبرنامج LANlah

en.Msi=LANlah was installed with the MSI package. Update it with that, or uninstall it first. Your messages stay.
ar.Msi=ثُبّت LANlah بحزمة MSI. حدّثه بها، أو أزله أولًا. ستبقى رسائلك.

en.RemoveData=Should your ID, your messages, your settings and small files go as well?%n%nNobody can bring them back. If you may come back one day, choose No. What you have downloaded stays in any case.
ar.RemoveData=هل تريد أيضًا إزالة معرّفك ورسائلك وإعداداتك والملفات الصغيرة؟%n%nلا يستطيع أحد استعادتها. إن كنت قد تعود يومًا فاختر «لا». ويبقى ما نزّلته في كل الأحوال.
en.NotRemoved=Not everything could be removed. What is left is in this folder:%n%n%1
ar.NotRemoved=لم يُزَل كل شيء. ما بقي موجود في هذا المجلد:%n%n%1

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "firewall"; Description: "{cm:Firewall}"; GroupDescription: "{cm:Networks}"; Check: IsAdminInstallMode
Name: "path"; Description: "{cm:Path}"; GroupDescription: "{cm:Terminal}"; Flags: unchecked

[Files]
Source: "{#Source}\lanlah.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Source}\lanlah.com"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "{#Source}\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\LANlah"; Filename: "{app}\lanlah.exe"
Name: "{autodesktop}\LANlah"; Filename: "{app}\lanlah.exe"; Tasks: desktopicon

[Registry]
; Files with plugins, and links that begin with lanlah:, open LANlah.
Root: HKA; Subkey: "Software\Classes\.lanlah"; ValueType: string; ValueData: "LANlah.Plugin"; Flags: uninsdeletevalue uninsdeletekeyifempty
Root: HKA; Subkey: "Software\Classes\.lanlah\OpenWithProgids"; ValueType: string; ValueName: "LANlah.Plugin"; ValueData: ""; Flags: uninsdeletevalue uninsdeletekeyifempty
Root: HKA; Subkey: "Software\Classes\LANlah.Plugin"; ValueType: string; ValueData: "{cm:Plugin}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\LANlah.Plugin\DefaultIcon"; ValueType: string; ValueData: "{app}\lanlah.exe,0"
Root: HKA; Subkey: "Software\Classes\LANlah.Plugin\shell\open\command"; ValueType: string; ValueData: """{app}\lanlah.exe"" ""%1"""
Root: HKA; Subkey: "Software\Classes\lanlah"; ValueType: string; ValueData: "URL:LANlah"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\lanlah"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKA; Subkey: "Software\Classes\lanlah\DefaultIcon"; ValueType: string; ValueData: "{app}\lanlah.exe,0"
Root: HKA; Subkey: "Software\Classes\lanlah\shell\open\command"; ValueType: string; ValueData: """{app}\lanlah.exe"" ""%1"""

[Run]
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""LANlah"" program=""{app}\lanlah.exe"""; Flags: runhidden; Tasks: firewall
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall add rule name=""LANlah"" dir=in action=allow protocol=udp program=""{app}\lanlah.exe"" enable=yes"; Flags: runhidden; Tasks: firewall
Filename: "{app}\lanlah.exe"; Description: "{cm:LaunchProgram,LANlah}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""LANlah"" program=""{app}\lanlah.exe"""; Flags: runhidden; RunOnceId: "Firewall"; Check: IsAdminInstallMode

[Code]
function RmStartSession(var Session: Cardinal; Flags: Cardinal; Key: String): Cardinal;
  external 'RmStartSession@rstrtmgr.dll stdcall uninstallonly';
function RmRegisterResources(Session, FileCount: Cardinal; var FileName: String;
  ProgramCount, Programs, ServiceCount, Services: Cardinal): Cardinal;
  external 'RmRegisterResources@rstrtmgr.dll stdcall uninstallonly';
function RmShutdown(Session, Flags, Progress: Cardinal): Cardinal;
  external 'RmShutdown@rstrtmgr.dll stdcall uninstallonly';
function RmEndSession(Session: Cardinal): Cardinal;
  external 'RmEndSession@rstrtmgr.dll stdcall uninstallonly';

// A setup can end programs that use its files, but its uninstaller cannot. So this asks Windows
// for the same thing. Without it, a LANlah that runs would keep its file until the next start of
// the computer.
function EndPrograms(FileName: String): Boolean;
var
  Session: Cardinal;
begin
  Result := False;
  // The key has 32 letters and a zero at its end.
  if RmStartSession(Session, 0, StringOfChar(' ', 33)) <> 0 then
    exit;
  if RmRegisterResources(Session, 1, FileName, 0, 0, 0, 0) = 0 then
    // 1 also ends those that do not answer within half a minute.
    Result := RmShutdown(Session, 1, 0) = 0;
  RmEndSession(Session);
end;

// Where Windows keeps PATH, for everybody or for the current user.
function PathRoot: Integer;
begin
  if IsAdminInstallMode then
    Result := HKEY_LOCAL_MACHINE
  else
    Result := HKEY_CURRENT_USER;
end;

function PathKey: String;
begin
  if IsAdminInstallMode then
    Result := 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment'
  else
    Result := 'Environment';
end;

// Adds the folder of LANlah to PATH, or takes it out again. Everything else stays as it is.
procedure ChangePath(IsThere: Boolean);
var
  Path, Folder, Rest: String;
  Place: Integer;
begin
  Folder := ExpandConstant('{app}');
  if not RegQueryStringValue(PathRoot, PathKey, 'Path', Path) then
    Path := '';
  Rest := ';' + Path + ';';
  Place := Pos(';' + Lowercase(Folder) + ';', Lowercase(Rest));
  if IsThere = (Place > 0) then
    exit;
  if IsThere then
  begin
    if (Path <> '') and (Path[Length(Path)] <> ';') then
      Path := Path + ';';
    Path := Path + Folder;
  end
  else
  begin
    Delete(Rest, Place, Length(Folder) + 1);
    // Without the two that were only added to look for it.
    Path := Copy(Rest, 2, Length(Rest) - 2);
  end;
  RegWriteExpandStringValue(PathRoot, PathKey, 'Path', Path);
end;

procedure CurStepChanged(Step: TSetupStep);
begin
  if Step = ssPostInstall then
    ChangePath(WizardIsTaskSelected('path'));
end;

// Whether everything that LANlah has kept should go as well.
function LeavesForGood(Folder: String): Boolean;
var
  Place: Integer;
begin
  Result := False;
  for Place := 1 to ParamCount do
    if CompareText(ParamStr(Place), '/REMOVEDATA') = 0 then
      Result := True;
  if not Result and not UninstallSilent and DirExists(Folder) then
    Result := MsgBox(CustomMessage('RemoveData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES;
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  FileName, Folder, Option: String;
  Leaves: Boolean;
  Tries, Code: Integer;
begin
  if Step <> usUninstall then
    exit;
  FileName := ExpandConstant('{app}\lanlah.exe');
  Folder := ExpandConstant('{localappdata}\LANlah\data');
  Leaves := LeavesForGood(Folder);
  // Windows itself may look into the file for a moment, and as long as it does, nobody is ended.
  for Tries := 1 to 20 do
  begin
    if EndPrograms(FileName) then
      break;
    Sleep(500);
  end;
  if Leaves then
    Option := '--remove-data'
  else
    Option := '--unregister';
  if not Exec(FileName, Option, '', SW_HIDE, ewWaitUntilTerminated, Code) then
    Code := 1;
  ChangePath(False);
  if Leaves and (Code <> 0) and not UninstallSilent then
    MsgBox(FmtMessage(CustomMessage('NotRemoved'), [Folder]), mbError, MB_OK);
end;

// Nobody should end up with LANlah twice.
function InitializeSetup: Boolean;
begin
  Result := not IsMsiProductInstalled('{F1C0A2B4-6D0E-4F0B-8B0A-6B2D1A7C9E35}', 0);
  if not Result then
    SuppressibleMsgBox(CustomMessage('Msi'), mbError, MB_OK, IDOK);
end;
