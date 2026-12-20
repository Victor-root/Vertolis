; Built with Inno Setup 7: ISCC /DParts=<directory> /DCommit=<short hash> /DDate=<when, in seconds> Vertolis.iss
; The commit is the one that the parts were made from. Its date tells which of two versions is newer.
; The parts are vertolis.exe, engine, setup, android and runtime (the Visual C++ libraries).
; Installs for the current user, as each one has a separate Android.

#ifndef Commit
  #error The commit is missing
#endif
#ifndef Date
  #error The date of the commit is missing
#endif
#define Version "0.1.0-" + Commit
#define State "Software\Vertolis"

[Setup]
AppId={{6C0B7E3E-2A5B-4F0C-9C55-0E4B7B1D9A41}
AppName=Vertolis
AppVersion={#Version}
AppVerName=Vertolis {#Version}
AppPublisher=Vertolis
AppPublisherURL=https://github.com/Victor-root/Vertolis
DefaultDirName={localappdata}\Programs\Vertolis
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.22000
DisableProgramGroupPage=yes
ShowLanguageDialog=no
DisableWelcomePage=no
CloseApplications=no
WizardStyle=modern dynamic
WizardImageFile=wizard.png
WizardImageFileDynamicDark=wizard.png
WizardSmallImageFile=wizard-small.png
WizardSmallImageFileDynamicDark=wizard-small.png
SetupIconFile=..\setup\Assets\Vertolis.ico
UninstallDisplayIcon={app}\setup\VertolisSetup.exe
UninstallDisplayName=Vertolis
Compression=lzma2/max
SolidCompression=no
OutputBaseFilename=Vertolis-{#Version}-setup

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"

[CustomMessages]
en.Diagnostics=Troubleshooting:
fr.Diagnostics=Diagnostic :
en.DetailedJournal=Keep a detailed journal on this computer, to look into problems
fr.DetailedJournal=Tenir un journal détaillé sur cet ordinateur, pour étudier les problèmes
en.TurningOn=Turning on the Windows Hypervisor Platform...
fr.TurningOn=Activation de la plateforme de l'hyperviseur Windows...
en.NotTurnedOn=The Windows Hypervisor Platform could not be turned on. Vertolis needs it: it can be turned on in "Turn Windows features on or off", then the computer must be restarted.
fr.NotTurnedOn=La plateforme de l'hyperviseur Windows n'a pas pu être activée. Vertolis en a besoin : elle s'active dans « Activer ou désactiver des fonctionnalités Windows », puis l'ordinateur doit être redémarré.
en.NoVirtualization=Virtualization seems to be turned off in the BIOS of this computer (SVM on AMD processors, VT-x on Intel processors). Vertolis needs it to run Android apps.
fr.NoVirtualization=La virtualisation semble désactivée dans le BIOS de cet ordinateur (SVM sur les processeurs AMD, VT-x sur les processeurs Intel). Vertolis en a besoin pour ouvrir les applications Android.
en.UpdateTitle=Update Vertolis
fr.UpdateTitle=Mettre à jour Vertolis
en.ReinstallTitle=Reinstall Vertolis
fr.ReinstallTitle=Réinstaller Vertolis
en.DowngradeTitle=Go back to an older version
fr.DowngradeTitle=Revenir à une version plus ancienne
en.UpdateVersions=Installed version: %1%nNew version: %2
fr.UpdateVersions=Version installée : %1%nNouvelle version : %2
en.ReinstallVersions=Version %1 is already installed.
fr.ReinstallVersions=La version %1 est déjà installée.
en.DowngradeVersions=Installed version: %1%nVersion in this installer: %2, which is older%n%nThe apps could lose what the newer version brought them.
fr.DowngradeVersions=Version installée : %1%nVersion de cet installateur : %2, plus ancienne%n%nLes applications pourraient perdre ce que la version plus récente leur apportait.
en.DataIsKept=The Android apps and all their data are kept. Android is stopped during the installation.
fr.DataIsKept=Les applications Android et toutes leurs données sont conservées. Android est arrêté pendant l'installation.
en.Update=&Update
fr.Update=&Mettre à jour
en.Reinstall=&Reinstall
fr.Reinstall=&Réinstaller
en.Downgrade=&Continue
fr.Downgrade=&Continuer
en.Updated=Vertolis is up to date
fr.Updated=Vertolis est à jour
en.UpdatedText=Version %1 is installed.
fr.UpdatedText=La version %1 est installée.
en.OpenVertolis=Open Vertolis
fr.OpenVertolis=Ouvrir Vertolis
en.DeleteData=Also delete the Android apps and all their data?
fr.DeleteData=Supprimer aussi les applications Android et toutes leurs données ?

[Tasks]
Name: detailedjournal; Description: "{cm:DetailedJournal}"; GroupDescription: "{cm:Diagnostics}"

[Files]
Source: "{#Parts}\vertolis.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Parts}\runtime\*"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Parts}\runtime\*"; DestDir: "{app}\engine"; Flags: ignoreversion
Source: "{#Parts}\engine\*"; DestDir: "{app}\engine"; Flags: ignoreversion
Source: "{#Parts}\setup\*"; DestDir: "{app}\setup"; Flags: ignoreversion recursesubdirs
Source: "{#Parts}\android\*"; DestDir: "{app}\android"; Flags: ignoreversion
; The last file: whether to restart is decided before the steps that follow the files.
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion; AfterInstall: TurnHypervisorOn

[Icons]
Name: "{autoprograms}\Vertolis"; Filename: "{app}\setup\VertolisSetup.exe"

[Registry]
Root: HKCU; Subkey: "{#State}"; ValueType: string; ValueName: "Version"; ValueData: "{#Version}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "{#State}"; ValueType: dword; ValueName: "CommitDate"; ValueData: "{#Date}"
; The name and the icon of the notifications of Vertolis itself.
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\Vertolis"; ValueType: string; ValueName: "DisplayName"; ValueData: "Vertolis"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\Vertolis"; ValueType: string; ValueName: "IconUri"; ValueData: "{app}\setup\Assets\Vertolis.ico"

[Run]
Filename: "{app}\setup\VertolisSetup.exe"; Description: "{cm:OpenVertolis}"; Flags: postinstall nowait skipifsilent

[Code]
const
  RESTART_REQUIRED = 3010;
  UNINSTALL_KEY = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{6C0B7E3E-2A5B-4F0C-9C55-0E4B7B1D9A41}_is1';

type
  TChange = (Fresh, Update, Reinstall, Downgrade);

var
  RestartNeeded: Boolean;
  Change: TChange;
  InstalledVersion: String;

{ The first versions did not keep the date of their commit, so they count as older. }
function InitializeSetup: Boolean;
var
  Date: Cardinal;
begin
  Result := True;
  Change := Fresh;
  if not RegQueryStringValue(HKCU, '{#State}', 'Version', InstalledVersion)
    and not RegQueryStringValue(HKCU, UNINSTALL_KEY, 'DisplayVersion', InstalledVersion) then
    Exit;
  if not RegQueryDWordValue(HKCU, '{#State}', 'CommitDate', Date) then
    Date := 0;
  if InstalledVersion = '{#Version}' then
    Change := Reinstall
  else if Int64(Date) > Int64({#Date}) then
    Change := Downgrade
  else
    Change := Update;
end;

procedure InitializeWizard;
var
  Title, Versions: String;
begin
  case Change of
    Fresh: Exit;
    Update: begin Title := 'UpdateTitle'; Versions := 'UpdateVersions'; end;
    Reinstall: begin Title := 'ReinstallTitle'; Versions := 'ReinstallVersions'; end;
    Downgrade: begin Title := 'DowngradeTitle'; Versions := 'DowngradeVersions'; end;
  end;
  WizardForm.Caption := CustomMessage(Title);
  WizardForm.WelcomeLabel1.Caption := CustomMessage(Title);
  WizardForm.WelcomeLabel2.Caption := FmtMessage(CustomMessage(Versions), [InstalledVersion, '{#Version}'])
    + #13#10#13#10 + CustomMessage('DataIsKept');
end;

{ The choices of the first installation are kept. }
function ShouldSkipPage(Page: Integer): Boolean;
begin
  Result := (Change <> Fresh) and ((Page = wpSelectDir) or (Page = wpSelectTasks) or (Page = wpReady));
end;

procedure CurPageChanged(Page: Integer);
begin
  if Change = Fresh then
    Exit;
  if Page = wpWelcome then
    case Change of
      Update: WizardForm.NextButton.Caption := CustomMessage('Update');
      Reinstall: WizardForm.NextButton.Caption := CustomMessage('Reinstall');
      Downgrade: WizardForm.NextButton.Caption := CustomMessage('Downgrade');
    end;
  if Page = wpFinished then
  begin
    WizardForm.FinishedHeadingLabel.Caption := CustomMessage('Updated');
    if not RestartNeeded then
      WizardForm.FinishedLabel.Caption := FmtMessage(CustomMessage('UpdatedText'), ['{#Version}']);
  end;
end;

{ Vertolis shows its errors in a window unless it has somewhere to write them. }
function Vertolis(const Command: String): Boolean;
var
  Code: Integer;
begin
  Result := Exec(ExpandConstant('{cmd}'),
    '/c ""' + ExpandConstant('{app}\vertolis.exe') + '" ' + Command + ' > nul 2>&1"',
    '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
end;

{ The programs that run keep their files in use. }
procedure EndVertolis;
var
  Code: Integer;
begin
  if not FileExists(ExpandConstant('{app}\vertolis.exe')) then
    Exit;
  Vertolis('stop');
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/f /im VertolisSetup.exe /im vertolis.exe',
    '', SW_HIDE, ewWaitUntilTerminated, Code);
  Sleep(1000);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  EndVertolis;
  { An older version may refuse the settings of a newer one. }
  if Change = Downgrade then
    RenameFile(ExpandConstant('{localappdata}\Vertolis\settings.json'),
      ExpandConstant('{localappdata}\Vertolis\settings.newer.json'));
end;

{ The hypervisor may already run for the security of Windows, the feature is then not needed. }
procedure TurnHypervisorOn;
var
  Code: Integer;
begin
  if Vertolis('check') then
    Exit;
  WizardForm.StatusLabel.Caption := CustomMessage('TurningOn');
  if not ShellExec('runas', ExpandConstant('{sys}\dism.exe'),
    '/online /enable-feature /featurename:HypervisorPlatform /all /norestart /quiet',
    '', SW_HIDE, ewWaitUntilTerminated, Code)
    or ((Code <> 0) and (Code <> RESTART_REQUIRED)) then
  begin
    SuppressibleMsgBox(CustomMessage('NotTurnedOn'), mbError, MB_OK, IDOK);
    Exit;
  end;
  { The feature was already on, so something else keeps the hypervisor from starting. }
  if Code = 0 then
    SuppressibleMsgBox(CustomMessage('NoVirtualization'), mbError, MB_OK, IDOK);
  RestartNeeded := Code = RESTART_REQUIRED;
end;

{ The firewall lets the devices of the network through to Android only with the consent of an administrator. }
procedure ChangeFirewall(const Command: String);
var
  Code: Integer;
begin
  ShellExec('runas', ExpandConstant('{app}\vertolis.exe'), 'firewall ' + Command, '', SW_HIDE,
    ewWaitUntilTerminated, Code);
end;

{ An earlier version shared the network without asking. }
procedure OpenFirewallIfShared;
var
  Settings: AnsiString;
begin
  if LoadStringFromFile(ExpandConstant('{localappdata}\Vertolis\settings.json'), Settings)
    and (Pos('"shared_network": true', Settings) > 0) and not Vertolis('firewall check') then
    ChangeFirewall('open');
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Settings: String;
begin
  if CurStep <> ssPostInstall then
    Exit;
  Settings := ExpandConstant('{localappdata}\Vertolis\settings.json');
  if WizardIsTaskSelected('detailedjournal') and not FileExists(Settings) then
  begin
    ForceDirectories(ExtractFileDir(Settings));
    SaveStringToFile(Settings, '{"detailed_journal": true}', False);
  end;
  Vertolis('register');
  OpenFirewallIfShared;
end;

function NeedRestart: Boolean;
begin
  Result := RestartNeeded;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    EndVertolis;
    Vertolis('unregister');
    if Vertolis('firewall check') then
      ChangeFirewall('close');
  end;
  if (CurUninstallStep = usPostUninstall)
    and (SuppressibleMsgBox(CustomMessage('DeleteData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES) then
    DelTree(ExpandConstant('{localappdata}\Vertolis'), True, True, True);
end;
