; The installer for Windows.
;
;   iscc /DVersion=0.1.0 /DSource=<folder with lanlah.exe> packaging\windows\lanlah.iss
;
; It installs for the current user without asking for anything. Whoever installs
; for everybody can also open the firewall, so that Windows does not ask later.

#ifndef Version
  #error "Pass the version with /DVersion="
#endif
#ifndef Source
  #error "Pass the folder with lanlah.exe with /DSource="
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
OutputDir={#Source}
OutputBaseFilename=LANlah-{#Version}-windows-x64-setup
SetupIconFile=..\..\assets\icon\lanlah.ico
UninstallDisplayIcon={app}\lanlah.exe
UninstallDisplayName=LANlah
WizardStyle=modern dynamic
ShowLanguageDialog=auto
Compression=lzma2/ultra64
SolidCompression=yes
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ar"; MessagesFile: "compiler:Languages\Arabic.isl"

[CustomMessages]
en.Networks=Networks:
ar.Networks=الشبكات:
en.Firewall=Let people on your networks connect to you (opens the Windows firewall for LANlah)
ar.Firewall=السماح لمن على شبكاتك بالاتصال بك (يفتح جدار حماية Windows لبرنامج LANlah)

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "firewall"; Description: "{cm:Firewall}"; GroupDescription: "{cm:Networks}"; Check: IsAdminInstallMode

[Files]
Source: "{#Source}\lanlah.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\LANlah"; Filename: "{app}\lanlah.exe"
Name: "{autodesktop}\LANlah"; Filename: "{app}\lanlah.exe"; Tasks: desktopicon

[Run]
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""LANlah"" program=""{app}\lanlah.exe"""; Flags: runhidden; Tasks: firewall
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall add rule name=""LANlah"" dir=in action=allow protocol=udp program=""{app}\lanlah.exe"" enable=yes"; Flags: runhidden; Tasks: firewall
Filename: "{app}\lanlah.exe"; Description: "{cm:LaunchProgram,LANlah}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""LANlah"" program=""{app}\lanlah.exe"""; Flags: runhidden; RunOnceId: "Firewall"; Check: IsAdminInstallMode
