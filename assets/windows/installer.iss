#ifndef AppVersion
  #define AppVersion "0.3.0"
#endif
#ifndef OutputFilename
  #define OutputFilename "txrx-dev-windows-x86_64-setup"
#endif

[Setup]
AppId={{8F6D5A34-9E73-4F2B-9A41-6C53C6E9F01B}
AppName=txrx
AppVersion={#AppVersion}
AppVerName=txrx {#AppVersion}
AppPublisher=orgaworl
AppPublisherURL=https://github.com/orgaworl/txrx
AppSupportURL=https://github.com/orgaworl/txrx/issues
AppUpdatesURL=https://github.com/orgaworl/txrx/releases
DefaultDirName={localappdata}\Programs\txrx
DefaultGroupName=txrx
AllowNoIcons=yes
LicenseFile=..\..\LICENSE
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\..\dist
OutputBaseFilename={#OutputFilename}
SetupIconFile=..\icons\txrx.ico
UninstallDisplayIcon={app}\txrx.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\..\target\release\txrx.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\txrx"; Filename: "{app}\txrx.exe"
Name: "{autodesktop}\txrx"; Filename: "{app}\txrx.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\txrx.exe"; Description: "{cm:LaunchProgram,txrx}"; Flags: nowait postinstall skipifsilent
