[Setup]
AppId=NovaLauncherDesktop
AppName=NOVA Launcher
AppVersion=0.3.1
DefaultDirName={localappdata}\Programs\Nova Launcher
DefaultGroupName=NOVA Launcher
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=dist
OutputBaseFilename=Nova-Setup-x64
SetupIconFile=assets\nova.ico
UninstallDisplayIcon={app}\nova-launcher.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
DisableProgramGroupPage=yes
UsePreviousGroup=no
UsePreviousLanguage=no
ShowLanguageDialog=no
[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
[Files]
Source: "dist\nova-launcher.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "docs\*"; DestDir: "{app}\docs"; Flags: recursesubdirs ignoreversion
Source: "README.md"; DestDir: "{app}"; Flags: ignoreversion
[Icons]
Name: "{group}\NOVA Launcher"; Filename: "{app}\nova-launcher.exe"
[Run]
Filename: "{app}\nova-launcher.exe"; Description: "Open NOVA Launcher"; Flags: nowait postinstall skipifsilent




