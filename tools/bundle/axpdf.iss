; Inno Setup script for axpdf's Windows installer. Build it with
; tools/bundle/windows.sh (or `just installer`), which passes:
;
;   /DAppVersion=<version>   the workspace version, e.g. 0.1.0 or 0.1.0-rc.1
;   /DSourceDir=<dir>        the directory holding the release axpdf.exe
;   /DOutputDir=<dir>        where axpdf-<version>-windows-<arch>-setup.exe goes
;   /DArch=<arch>            x86_64 or aarch64
;
; The installer is per-user by default, so it needs no administrator
; rights; the first page offers an all-users install instead. axpdf joins
; Explorer's "Open with" list for PDF files but takes over no
; default, as on macOS, where it registers at rank Alternate.

#ifndef AppVersion
  #error AppVersion must be defined (/DAppVersion=x.y.z)
#endif
#ifndef SourceDir
  #error SourceDir must be defined (/DSourceDir=<dir holding axpdf.exe>)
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
#define ProgId "axpdf.Document"
; Windows version resources take numbers only: 0.1.0-rc.1 becomes 0.1.0.
#define NumericVersion Copy(AppVersion, 1, Pos("-", AppVersion + "-") - 1)

[Setup]
; Never change AppId: Windows uses it to match upgrades and uninstalls.
AppId={{5E0A7C41-93D2-4B6F-A1C8-7D24F06B3E59}
AppName=AxPDF
AppVersion={#AppVersion}
AppVerName=AxPDF {#AppVersion}
AppPublisher=The AxPDF Authors
AppPublisherURL=https://github.com/rahadulx1/axpdf
AppSupportURL=https://github.com/rahadulx1/axpdf/issues
AppUpdatesURL=https://github.com/rahadulx1/axpdf/releases
VersionInfoVersion={#NumericVersion}
DefaultDirName={autopf}\AxPDF
DefaultGroupName=AxPDF
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed={#ArchAllowed}
ArchitecturesInstallIn64BitMode={#ArchAllowed}
ChangesAssociations=yes
CloseApplications=yes
SetupIconFile={#RepoRoot}\assets\icon\axpdf.ico
UninstallDisplayIcon={app}\axpdf.exe
OutputDir={#OutputDir}
OutputBaseFilename=axpdf-{#AppVersion}-windows-{#Arch}-setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\axpdf.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#RepoRoot}\NOTICE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#RepoRoot}\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#RepoRoot}\LICENSE-MIT"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\AxPDF"; Filename: "{app}\axpdf.exe"
Name: "{autodesktop}\AxPDF"; Filename: "{app}\axpdf.exe"; Tasks: desktopicon

[Registry]
; HKA is HKCU for a per-user install and HKLM for an all-users one.
; The ProgID Explorer uses to open a file with axpdf.
Root: HKA; Subkey: "Software\Classes\{#ProgId}"; ValueType: string; ValueName: ""; ValueData: "PDF Document"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#ProgId}\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\axpdf.exe"",0"
Root: HKA; Subkey: "Software\Classes\{#ProgId}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\axpdf.exe"" ""%1"""
; Describes axpdf.exe to "Open with" and Default Apps.
Root: HKA; Subkey: "Software\Classes\Applications\axpdf.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "AxPDF"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\axpdf.exe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\axpdf.exe"" ""%1"""
; PDF files: offered under "Open with", never made the default.
Root: HKA; Subkey: "Software\Classes\.pdf\OpenWithProgids"; ValueType: string; ValueName: "{#ProgId}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\axpdf.exe\SupportedTypes"; ValueType: string; ValueName: ".pdf"; ValueData: ""

[Run]
Filename: "{app}\axpdf.exe"; Description: "{cm:LaunchProgram,AxPDF}"; Flags: nowait postinstall skipifsilent
