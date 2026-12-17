; Windows installer for Northern Lights, built with Inno Setup (free,
; open source: https://jrsoftware.org/isinfo.php). It installs for the
; current user only (no administrator rights), into
; %LOCALAPPDATA%\Programs\<folder>, adds a Start-menu shortcut with the app
; icon and an entry in Settings > Apps to uninstall it.
;
; Built by tools/release/build-installer.ps1, which passes:
;   /DFlavor=basic|full  /DAppVersion=0.2.0  /DNumVersion=0.2.0
;   /DSourceDir=<folder with the program>  /DOutputDir=<folder>
;   /DIconFile=<app.ico>  /DRepo=<owner/name>
;
; Keep the two AppId values below as they are, even if the app is renamed:
; Windows uses them to find the installed copy to update or uninstall.

#ifndef Flavor
  #define Flavor "basic"
#endif
#ifndef AppVersion
  #error Pass the version: /DAppVersion=0.2.0
#endif
#ifndef NumVersion
  #define NumVersion AppVersion
#endif
#ifndef SourceDir
  #error Pass the folder with the program: /DSourceDir=...
#endif
#ifndef OutputDir
  #define OutputDir "."
#endif
#ifndef IconFile
  #error Pass the icon: /DIconFile=app.ico
#endif
#ifndef Repo
  #define Repo "Yuno550/globe-dashboard"
#endif

#define Prefix "northern-lights"
#define ExeName Prefix + ".exe"

#if Flavor == "full"
  #define AppName "Northern Lights (voice + ask)"
  #define AppGuid "{{624EE673-4FAB-41CF-85AB-8614DC55A6B6}"
  #define DirName "Northern Lights Full"
  #define OutBase Prefix + "-full-" + AppVersion + "-windows-x64-setup"
  #define OldAppName "Globe Dashboard (voice + ask)"
#else
  #define AppName "Northern Lights"
  #define AppGuid "{{93B92A7B-08E6-4019-A5E8-F8BF43F58C33}"
  #define DirName "Northern Lights"
  #define OutBase Prefix + "-" + AppVersion + "-windows-x64-setup"
  #define OldAppName "Globe Dashboard"
#endif

[Setup]
AppId={#AppGuid}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Northern Lights contributors
AppPublisherURL=https://github.com/{#Repo}
AppSupportURL=https://github.com/{#Repo}/issues
AppUpdatesURL=https://github.com/{#Repo}/releases
VersionInfoVersion={#NumVersion}
; One product name for both builds (signing services check it).
VersionInfoProductName=Northern Lights
VersionInfoDescription={#AppName} setup
; Per user: no administrator rights, and nothing outside this user's folders.
PrivilegesRequired=lowest
DefaultDirName={autopf}\{#DirName}
DisableProgramGroupPage=yes
UsedUserAreasWarning=no
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutputDir}
OutputBaseFilename={#OutBase}
SetupIconFile={#IconFile}
UninstallDisplayIcon={app}\{#Prefix}.ico
UninstallDisplayName={#AppName}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; If the program is running, the installer offers to close it first.
CloseApplications=yes
RestartApplications=no
SetupLogging=yes

[Tasks]
Name: "desktopicon"; Description: "Add a shortcut on the desktop"; Flags: unchecked

[InstallDelete]
; Before the rename the app was called Globe Dashboard. The same AppId means an
; update installs into the old folder (and keeps its data folder); these take
; away the old program, helper, icon and shortcuts so only one copy is left.
Type: files; Name: "{app}\globe-dashboard.exe"
Type: files; Name: "{app}\globe-dashboard.ico"
Type: files; Name: "{app}\globe-whisper.exe"
Type: files; Name: "{autoprograms}\{#OldAppName}.lnk"
Type: files; Name: "{autodesktop}\{#OldAppName}.lnk"

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#IconFile}"; DestDir: "{app}"; DestName: "{#Prefix}.ico"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#ExeName}"; WorkingDir: "{app}"; IconFilename: "{app}\{#Prefix}.ico"; Comment: "Live public data on a 3D globe"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#ExeName}"; WorkingDir: "{app}"; IconFilename: "{app}\{#Prefix}.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\{#ExeName}"; WorkingDir: "{app}"; Description: "Start {#AppName} now"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; What the program saved while it ran: feed copies, map tiles, downloaded voice
; and Ask models, history and downloaded updates. A .env you made is kept.
Type: filesandordirs; Name: "{app}\data"
