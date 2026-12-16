; Built with Inno Setup 7: ISCC /DParts=<directory> Vertolis.iss
; The parts are vertolis.exe, engine, setup, android and runtime (the Visual C++ libraries).
; Installs for the current user, as each one has a separate Android.

#define Version "0.1.0"

[Setup]
AppId={{6C0B7E3E-2A5B-4F0C-9C55-0E4B7B1D9A41}
AppName=Vertolis
AppVersion={#Version}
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

[Code]
const
  RESTART_REQUIRED = 3010;

var
  RestartNeeded: Boolean;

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
  end;
  if (CurUninstallStep = usPostUninstall)
    and (SuppressibleMsgBox(CustomMessage('DeleteData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES) then
    DelTree(ExpandConstant('{localappdata}\Vertolis'), True, True, True);
end;
