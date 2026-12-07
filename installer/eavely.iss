; Instalador do Eavely (Inno Setup 6.3+). Por usuário, sem UAC. Gerado por installer\empacotar.ps1:
;   ISCC /DCanal=stable|dev /DVersao=x.y.z[-beta.n] /DOrigem=<pasta do pacote> installer\eavely.iss
; As fontes do Windows NÃO vão no instalador: ele copia as do próprio PC na hora de instalar.

#ifndef Canal
  #define Canal "stable"
#endif
#ifndef Versao
  #error Informe /DVersao=x.y.z
#endif
#ifndef Origem
  #error Informe /DOrigem=<pasta gerada pelo empacotar.ps1>
#endif
#define VcNome "vcruntime140.dll"
; Trocável só para testar o aviso de VCRUNTIME ausente (a mensagem continua a de verdade).
#ifndef VcDll
  #define VcDll VcNome
#endif

#if Canal == "dev"
  #define Nome "Eavely Dev"
  #define Pasta "EavelyDev"
  #define Id "{{6F0B7C2E-5B7A-4C0B-9E55-0E4A7E1D2D11}"
#else
  #define Nome "Eavely"
  #define Pasta "Eavely"
  #define Id "{{3A9D2C61-8E24-4B53-A1E7-9C5F6B20A7D4}"
#endif

[Setup]
AppId={#Id}
AppName={#Nome}
AppVersion={#Versao}
AppVerName={#Nome} {#Versao}
AppPublisher=LimaEdu-7x
AppPublisherURL=https://github.com/LimaEdu-7x/eavely
DefaultDirName={localappdata}\Programs\{#Pasta}
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.22000
LicenseFile={#Origem}\LICENSE
; Página seguinte à licença: o que a Apache não cobre (o personagem) e o código de terceiros.
InfoBeforeFile={#Origem}\NOTICE
OutputBaseFilename={#Pasta}-Setup-{#Versao}
; Ícone do instalador; o atalho e a entrada de desinstalação usam o do eavely.exe.
SetupIconFile={#SourcePath}..\assets\eavely.ico
UninstallDisplayName={#Nome}
UninstallDisplayIcon={app}\eavely.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[Files]
Source: "{#Origem}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs
; Copiadas do Windows deste PC (external): o Eavely não redistribui fontes da Microsoft.
Source: "{win}\Fonts\SegUIVar.ttf"; DestDir: "{app}\eavely_ui\resources"; Flags: external ignoreversion
Source: "{win}\Fonts\consola.ttf"; DestDir: "{app}\eavely_ui\resources"; Flags: external ignoreversion
Source: "{win}\Fonts\consolab.ttf"; DestDir: "{app}\eavely_ui\resources"; Flags: external ignoreversion

[Icons]
Name: "{autoprograms}\{#Nome}"; Filename: "{app}\eavely.exe"; Parameters: "--canal {#Canal}"; WorkingDir: "{app}"

[Run]
Filename: "{app}\eavely.exe"; Parameters: "--canal {#Canal}"; Description: "Abrir o {#Nome}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; Fecha só os processos DESTA pasta (o outro canal continua aberto).
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -NonInteractive -Command ""Get-Process eavely, eavely-cli -ErrorAction SilentlyContinue | Where-Object {{ $_.Path -like '{app}\*' } | Stop-Process -Force"""; Flags: runhidden waituntilterminated; RunOnceId: "fechar"
; Tira o início com o Windows e os hooks do Claude Code que apontam para esta instalação.
Filename: "{app}\eavely.exe"; Parameters: "--limpar-instalacao --canal {#Canal}"; Flags: runhidden waituntilterminated; RunOnceId: "limpar"

[UninstallDelete]
; Sobras da atualização automática (os dados em %APPDATA% ficam).
Type: files; Name: "{app}\*.backup"
Type: files; Name: "{app}\*.novo"
Type: files; Name: "{app}\*.desfeito"
Type: files; Name: "{app}\*.velho*"
Type: dirifempty; Name: "{app}"

[Code]
function InitializeSetup(): Boolean;
begin
  Result := FileExists(ExpandConstant('{sys}\{#VcDll}'));
  if not Result then
    SuppressibleMsgBox(
      'O {#Nome} precisa do Microsoft Visual C++ Redistributable (x64), que não está neste computador ({#VcNome}).' + #13#10#13#10 +
      'Sem ele o {#Nome} não pode ser instalado. Instale o pacote da Microsoft e rode este instalador de novo:' + #13#10 +
      'https://aka.ms/vs/17/release/vc_redist.x64.exe',
      mbCriticalError, MB_OK, IDOK);
end;
