; Windows installer for NeoKit Hub (Inno Setup 6).
;   iscc /DVersion=1.2.0 /DBuildDir=<target\release> /DElectronDir=<neokit-runtime --electron-dir> packaging\windows\neokit.iss
; Installs for the current user only: no administrator prompt.

#ifndef Version
  #define Version "0.0.0"
#endif
#ifndef BuildDir
  #define BuildDir "..\..\target\release"
#endif
; The Electron folder to ship: `neokit-runtime --electron-dir` prints it.
#ifndef ElectronDir
  #define ElectronDir BuildDir + "\electron"
#endif

[Setup]
AppId={{5F8B5C62-4121-4D9E-BC81-2FB8892FE627}
AppName=NeoKit Hub
AppVersion={#Version}
AppPublisher=NeoKit
AppPublisherURL=https://github.com/arc360alt/NeoKit-Hub
DefaultDirName={localappdata}\Programs\NeoKit Hub
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputBaseFilename=NeoKit-Hub-{#Version}-windows-x64-setup
SetupIconFile=..\icons\icon.ico
UninstallDisplayIcon={app}\neokit.ico
UninstallDisplayName=NeoKit Hub
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#BuildDir}\neokit.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BuildDir}\neokit-runtime.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#ElectronDir}\*"; DestDir: "{app}\electron"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\icons\icon.ico"; DestDir: "{app}"; DestName: "neokit.ico"; Flags: ignoreversion

[InstallDelete]
; A new Electron version replaces the old one completely.
Type: filesandordirs; Name: "{app}\electron"

[Icons]
Name: "{autoprograms}\NeoKit Hub"; Filename: "{app}\neokit.exe"; IconFilename: "{app}\neokit.ico"
Name: "{autodesktop}\NeoKit Hub"; Filename: "{app}\neokit.exe"; IconFilename: "{app}\neokit.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\neokit.exe"; Description: "{cm:LaunchProgram,NeoKit Hub}"; Flags: nowait postinstall skipifsilent
