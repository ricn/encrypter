[Setup]
AppId=com.mooseoft.encrypter
AppName=Mooseoft Encrypter
AppPublisher=Mooseoft
AppVersion={#ProductVersion}
ArchitecturesAllowed={#NativeArch}
ArchitecturesInstallIn64BitMode={#NativeArch}
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Mooseoft Encrypter
DisableProgramGroupPage=yes
SetupIconFile=..\assets\Mooseoft.ico
UninstallDisplayIcon={app}\mooseoft-desktop.exe
OutputBaseFilename=Mooseoft-Encrypter-Setup
SolidCompression=yes

[Files]
Source: "{#Payload}\mooseoft-desktop.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\DM-Sans-LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\Lucide-LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Mooseoft Encrypter"; Filename: "{app}\mooseoft-desktop.exe"
