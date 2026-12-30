; The installer, for Inno Setup 6. tools/installer.py runs it.
;
; It installs for this user only, so it needs no administrator. The program keeps its settings and log next to itself,
; in a folder where the user may write. Updating is done by the program, see src/update/mod.rs.

#ifndef AppVersion
  #error Run tools/installer.py, which gives the version.
#endif

[Setup]
; Never change this number: Windows and the program know the installed one by it.
AppId={{6E1B4A53-7C2D-4F0E-9B5A-3D8C1F27A640}
AppName=Armchair Copy
AppVersion={#AppVersion}
AppPublisherURL=https://github.com/maferick/armchaircopy
AppUpdatesURL=https://github.com/maferick/armchaircopy/releases
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
DefaultDirName={autopf}\Armchair Copy
; Who has the single file already may choose that folder, and keeps the settings and the log.
DirExistsWarning=no
DisableProgramGroupPage=yes
; The program has this open as long as it runs. Then the installer asks the user to close it, and never does so itself.
AppMutex=ArmchairCopyIsOpen
CloseApplications=no
UninstallDisplayIcon={app}\armchaircopy.exe
UninstallDisplayName=Armchair Copy
VersionInfoVersion={#AppVersion}
WizardStyle=modern
ShowLanguageDialog=no
SourceDir=..
OutputDir=dist
OutputBaseFilename=armchaircopy-setup

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "nl"; MessagesFile: "compiler:Languages\Dutch.isl"

[CustomMessages]
en.AskRemove=Also remove your settings, your log and the recordings?%n%nThey are in %1%n%nYour log has all your contacts, and cannot be brought back. Click No to keep everything.
nl.AskRemove=Ook je instellingen, je log en de opnamen verwijderen?%n%nZe staan in %1%n%nIn je log staan al je verbindingen, en die is niet terug te halen. Klik op Nee om alles te houden.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "dist\armchaircopy.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "THIRD-PARTY-NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion

[InstallDelete]
; Left by an update that was cut off.
Type: files; Name: "{app}\armchaircopy.new.exe"
Type: files; Name: "{app}\armchaircopy.old.exe"
Type: files; Name: "{app}\armchaircopy.failed.exe"

[Icons]
Name: "{autoprograms}\Armchair Copy"; Filename: "{app}\armchaircopy.exe"
Name: "{autodesktop}\Armchair Copy"; Filename: "{app}\armchaircopy.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\armchaircopy.exe"; Description: "{cm:LaunchProgram,Armchair Copy}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; What the program fetched or left, and nothing of the user.
Type: files; Name: "{app}\armchaircopy.new.exe"
Type: files; Name: "{app}\armchaircopy.old.exe"
Type: files; Name: "{app}\armchaircopy.failed.exe"
Type: files; Name: "{app}\armchaircopy*.lock"
Type: files; Name: "{app}\armchaircopy*.part"
Type: filesandordirs; Name: "{app}\hamlib-w64-4.7.2"
Type: dirifempty; Name: "{app}"

[Code]
{ The user may have chosen a folder with other things in it. So here are only names that the program itself gives, and a folder
  goes only when nothing else is in it. }

procedure RemoveRecordings(Folder: String);
begin
  DelTree(Folder + '\??????_??????.wav', False, True, False);
  RemoveDir(Folder);
end;

{ Every copy of the program has its own armchaircopy-<name>.json, and folders with the same name. }
procedure RemoveAllRecordings(Place: String);
var
  Found: TFindRec;
  Copy: String;
begin
  if FindFirst(Place + '\armchaircopy*.json', Found) then
  try
    repeat
      Copy := ChangeFileExt(Found.Name, '');
      Delete(Copy, 1, Length('armchaircopy'));
      RemoveRecordings(Place + '\recordings' + Copy);
      RemoveRecordings(Place + '\sent' + Copy);
    until not FindNext(Found);
  finally
    FindClose(Found);
  end;
end;

{ The examples that the program can fetch, each in a folder with the name of a mode. }
procedure RemoveSamples(Samples: String);
var
  Found: TFindRec;
  Folder: String;
begin
  if FindFirst(Samples + '\*', Found) then
  try
    repeat
      if (Found.Attributes and FILE_ATTRIBUTE_DIRECTORY <> 0) and (Found.Name <> '.') and (Found.Name <> '..') then
      begin
        Folder := Samples + '\' + Found.Name;
        DeleteFile(Folder + '\210703_133430.wav');
        DeleteFile(Folder + '\000000_000002.wav');
        DeleteFile(Folder + '\130610_2343.wav');
        DeleteFile(Folder + '\130418_1742.wav');
        DeleteFile(Folder + '\DF2ZC_070926_040700.WAV');
        DeleteFile(Folder + '\150426_0918.wav');
        RemoveDir(Folder);
      end;
    until not FindNext(Found);
  finally
    FindClose(Found);
  end;
  RemoveDir(Samples);
end;

procedure RemoveAllOfTheUser(Place: String);
begin
  { First, because it looks at the names of the settings. }
  RemoveAllRecordings(Place);
  RemoveSamples(Place + '\samples');
  DelTree(Place + '\armchaircopy*.json', False, True, False);
  DelTree(Place + '\armchaircopy-log*.adi', False, True, False);
  DelTree(Place + '\armchaircopy-contacts*.db*', False, True, False);
  DelTree(Place + '\armchaircopy*-messages*.txt', False, True, False);
  DeleteFile(Place + '\cty.dat');
  DeleteFile(Place + '\lotw-user-activity.csv');
end;

{ Before the program goes, so that an empty folder goes too. Without an answer everything stays. }
procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Place: String;
begin
  if (Step = usUninstall) and not UninstallSilent then
  begin
    Place := ExpandConstant('{app}');
    if SuppressibleMsgBox(FmtMessage(CustomMessage('AskRemove'), [Place]), mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
      RemoveAllOfTheUser(Place);
  end;
end;
