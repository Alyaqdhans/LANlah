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

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ar"; MessagesFile: "compiler:Languages\Arabic.isl"

[CustomMessages]
en.Networks=Networks:
ar.Networks=الشبكات:
en.Firewall=Let people on your networks connect to you (opens the Windows firewall for LANlah)
ar.Firewall=السماح لمن على شبكاتك بالاتصال بك (يفتح جدار حماية Windows لبرنامج LANlah)

en.Msi=LANlah was installed with the MSI package. Update it with that, or uninstall it first. Your messages stay.
ar.Msi=ثُبّت LANlah بحزمة MSI. حدّثه بها، أو أزله أولًا. ستبقى رسائلك.

en.RemoveData=Should your ID, your messages, your settings and small files go as well?%n%nNobody can bring them back. If you may come back one day, choose No. What you have downloaded stays in any case.
ar.RemoveData=هل تريد أيضًا إزالة معرّفك ورسائلك وإعداداتك والملفات الصغيرة؟%n%nلا يستطيع أحد استعادتها. إن كنت قد تعود يومًا فاختر «لا». ويبقى ما نزّلته في كل الأحوال.
en.NotRemoved=Not everything could be removed. What is left is in this folder:%n%n%1
ar.NotRemoved=لم يُزَل كل شيء. ما بقي موجود في هذا المجلد:%n%n%1

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "firewall"; Description: "{cm:Firewall}"; GroupDescription: "{cm:Networks}"; Check: IsAdminInstallMode

[Files]
Source: "{#Source}\lanlah.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "{#Source}\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\LANlah"; Filename: "{app}\lanlah.exe"
Name: "{autodesktop}\LANlah"; Filename: "{app}\lanlah.exe"; Tasks: desktopicon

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
