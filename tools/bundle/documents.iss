; Inno Setup script for documents's Windows installer. Build it with
; tools/bundle/windows.sh (or `just installer`), which passes:
;
;   /DAppVersion=<version>   the workspace version, e.g. 0.1.0 or 0.1.0-rc.1
;   /DSourceDir=<dir>        the directory holding the release documents.exe
;   /DOutputDir=<dir>        where documents-<version>-windows-<arch>-setup.exe goes
;   /DArch=<arch>            x86_64 or aarch64
;
; The installer is per-user by default, so it needs no administrator
; rights; the first page offers an all-users install instead. documents joins
; Explorer's "Open with" list for PDF files but takes over no
; default, as on macOS, where it registers at rank Alternate.

#ifndef AppVersion
  #error AppVersion must be defined (/DAppVersion=x.y.z)
#endif
#ifndef SourceDir
  #error SourceDir must be defined (/DSourceDir=<dir holding documents.exe>)
#endif
#ifndef OutputDir
  #define OutputDir "."
#endif
#ifndef Arch
  #define Arch "x86_64"
#endif

; Inno Setup's architecture names. x64compatible also admits Windows 11 on
; arm64, which runs the x86_64 build under emulation.
#if Arch == "aarch64"
  #define ArchAllowed "arm64"
#else
  #define ArchAllowed "x64compatible"
#endif

#define RepoRoot AddBackslash(SourcePath) + "..\.."
#define ProgId "io.github.rahadulx1.documents"
; Windows version resources take numbers only: 0.1.0-rc.1 becomes 0.1.0.
#define NumericVersion Copy(AppVersion, 1, Pos("-", AppVersion + "-") - 1)

[Setup]
; Never change AppId: Windows uses it to match upgrades and uninstalls.
AppId={{5E0A7C41-93D2-4B6F-A1C8-7D24F06B3E59}
AppName=Documents
AppVersion={#AppVersion}
AppVerName=Documents {#AppVersion}
AppPublisher=The Documents Authors
AppPublisherURL=https://github.com/rahadulx1/documents
AppSupportURL=https://github.com/rahadulx1/documents/issues
AppUpdatesURL=https://github.com/rahadulx1/documents/releases
VersionInfoVersion={#NumericVersion}
DefaultDirName={autopf}\Documents
DefaultGroupName=Documents
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed={#ArchAllowed}
ArchitecturesInstallIn64BitMode={#ArchAllowed}
ChangesAssociations=yes
CloseApplications=yes
SetupIconFile={#RepoRoot}\assets\icon\documents.ico
UninstallDisplayIcon={app}\documents.exe
OutputDir={#OutputDir}
OutputBaseFilename=documents-{#AppVersion}-windows-{#Arch}-setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\documents.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#RepoRoot}\NOTICE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#RepoRoot}\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#RepoRoot}\LICENSE-MIT"; DestDir: "{app}"; Flags: ignoreversion

; The app was called AxPDF before 0.5.5. An update goes to the folder it was in.
[InstallDelete]
Type: files; Name: "{app}\axpdf.exe"
Type: files; Name: "{autoprograms}\AxPDF.lnk"
Type: files; Name: "{autodesktop}\AxPDF.lnk"

[Icons]
Name: "{autoprograms}\Documents"; Filename: "{app}\documents.exe"
Name: "{autodesktop}\Documents"; Filename: "{app}\documents.exe"; Tasks: desktopicon

[Registry]
; HKA is HKCU for a per-user install and HKLM for an all-users one.
; The ProgID Explorer uses to open a file with documents.
Root: HKA; Subkey: "Software\Classes\{#ProgId}"; ValueType: string; ValueName: ""; ValueData: "PDF Document"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#ProgId}\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\documents.exe"",0"
Root: HKA; Subkey: "Software\Classes\{#ProgId}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\documents.exe"" ""%1"""
; Describes documents.exe to "Open with" and Default Apps.
Root: HKA; Subkey: "Software\Classes\Applications\documents.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "Documents"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\documents.exe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\documents.exe"" ""%1"""
; PDF files: offered under "Open with", never made the default.
Root: HKA; Subkey: "Software\Classes\.pdf\OpenWithProgids"; ValueType: string; ValueName: "{#ProgId}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\documents.exe\SupportedTypes"; ValueType: string; ValueName: ".pdf"; ValueData: ""

; What AxPDF, the former name, left here.
Root: HKA; Subkey: "Software\Classes\axpdf.Document"; ValueType: none; Flags: deletekey
Root: HKA; Subkey: "Software\Classes\Applications\axpdf.exe"; ValueType: none; Flags: deletekey
Root: HKA; Subkey: "Software\Classes\.pdf\OpenWithProgids"; ValueType: none; ValueName: "axpdf.Document"; Flags: deletevalue

[Run]
Filename: "{app}\documents.exe"; Description: "{cm:LaunchProgram,Documents}"; Flags: nowait postinstall skipifsilent
