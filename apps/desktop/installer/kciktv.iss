; Windows setup (Inno Setup 6.6 or later) for the folder scripts/build-desktop.ps1 lays out:
;   ISCC /DAppVersion=1.2.3 /DArch=x64|arm64 /DSourceDir=<folder> /DOutputDir=<folder> kciktv.iss
; The pictures in art\ come from art\art.html (scripts/installer_art.py).

#ifndef AppVersion
  #error AppVersion is not defined (see scripts/build-desktop.ps1)
#endif
#ifndef Arch
  #error Arch is not defined
#endif
#ifndef SourceDir
  #error SourceDir is not defined
#endif
#ifndef OutputDir
  #define OutputDir "."
#endif

#define AppName "KCIKTV"
#define AppExe "kciktv.exe"
; Matches the app's own toast registration (chat_view/notify.rs), so notifications belong to the Start menu entry.
#define AppUserModelId "KCIKTV.Desktop"

[Setup]
AppId={{FD6D9022-D61E-43AB-BD60-322C303BC8A3}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=xacnio
AppPublisherURL=https://kcik-tv.xacnio.dev/
AppSupportURL=https://github.com/xacnio/kcik-tv-app/issues
AppUpdatesURL=https://github.com/xacnio/kcik-tv-app/releases
AppCopyright=© 2026 xacnio
VersionInfoVersion={#AppVersion}.0
VersionInfoCompany=xacnio
VersionInfoDescription={#AppName} setup
VersionInfoProductName={#AppName}
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
DisableWelcomePage=no
DisableDirPage=auto
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
; Per user by default (no admin prompt); the dialog offers an install for all users.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
MinVersion=10.0
#if Arch == "arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#else
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif
OutputDir={#OutputDir}
OutputBaseFilename=KCIKTV_{#AppVersion}_windows_{#Arch}_setup
Compression=lzma2/max
SolidCompression=yes
SetupIconFile=..\resources\app-icon.ico
; KCIKTV's own look: black, with the green glow and grid of its site.
WizardStyle=modern dark hidebevels
WizardImageFile=art\sidebar-202.png,art\sidebar-336.png,art\sidebar-430.png
WizardSmallImageFile=art\small-58.png,art\small-97.png,art\small-124.png
WizardBackImageFile=art\back-596.png,art\back-994.png,art\back-1272.png
WizardImageBackColor=#050505
WizardSmallImageBackColor=#0a0a0a
WizardBackColor=#0a0a0a
; Closes a running KCIKTV through Restart Manager before replacing its files.
CloseApplications=yes
RestartApplications=no
ShowLanguageDialog=auto

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "tr"; MessagesFile: "compiler:Languages\Turkish.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "ar"; MessagesFile: "compiler:Languages\Arabic.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
; The captions and translation helpers and the DLLs they load, when the build has them.
Source: "{#SourceDir}\kciktv-*.exe"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "{#SourceDir}\*.dll"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "{#SourceDir}\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; AppUserModelID: "{#AppUserModelId}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#StringChange(AppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent
; The app's updater (system/updater.rs) runs the setup silently with /RELAUNCH=1 and quits; this opens it again.
Filename: "{app}\{#AppExe}"; Flags: nowait runasoriginaluser; Check: Relaunch

; Settings, accounts and the vault live in the user's AppData and stay after uninstall.

[Code]
function Relaunch: Boolean;
begin
  Result := ExpandConstant('{param:relaunch|}') <> '';
end;

{ What KCIKTV registers for the user when it runs: its links, its notifications' click-through and their
  sender. Removed with the app. }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep <> usPostUninstall then Exit;
  RegDeleteKeyIncludingSubkeys(HKEY_CURRENT_USER, 'Software\Classes\kciktv');
  RegDeleteKeyIncludingSubkeys(HKEY_CURRENT_USER, 'Software\Classes\kciktv-notify');
  RegDeleteKeyIncludingSubkeys(HKEY_CURRENT_USER, 'Software\Classes\AppUserModelId\{#AppUserModelId}');
end;
