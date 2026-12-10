#define AppName "MarkItDown"
#define AppVersion "0.2.0"
[Setup]
AppId=MarkItDown.GPUI.Workspace
AppName={#AppName}
AppVersion={#AppVersion}
DefaultDirName={localappdata}\Programs\MarkItDown
DefaultGroupName=MarkItDown
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=MarkItDown-Setup-x64
Compression=lzma2
SolidCompression=yes
UninstallDisplayIcon={app}\MarkItDown.exe
[Files]
Source: "..\dist\MarkItDown\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs
[Icons]
Name: "{group}\MarkItDown"; Filename: "{app}\MarkItDown.exe"
[Run]
Filename: "{app}\MarkItDown.exe"; Description: "Open MarkItDown"; Flags: nowait postinstall skipifsilent
