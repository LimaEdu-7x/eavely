<#
.SYNOPSIS
  Gera o pacote de release e o instalador de um canal. Não publica nem assina nada.
.EXAMPLE
  .\installer\empacotar.ps1 -Canal stable -Versao 1.0.0
  .\installer\empacotar.ps1 -Canal dev -Versao 1.0.0-beta.1
.NOTES
  Precisa do cargo no PATH, Python e Inno Setup 6.3+ (winget install JRSoftware.InnoSetup --scope user).
  Compila a partir de uma unidade virtual (subst), para o exe não guardar o caminho de quem compilou, em modo
  empacotado do Makepad (recursos lidos ao lado do exe). Saída em dist\<canal>\.
#>
param(
  [Parameter(Mandatory)][ValidateSet('stable', 'dev')][string]$Canal,
  [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+(-beta\.\d+)?$')][string]$Versao,
  [string]$Unidade = 'X:',
  [switch]$SemInstalador
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
if (Test-Path "$Unidade\") { throw "a unidade $Unidade já existe; use -Unidade" }
$iscc = Get-ChildItem "$env:LOCALAPPDATA\Programs\Inno Setup*\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup*\ISCC.exe" -ErrorAction SilentlyContinue | Select-Object -Last 1
if (-not $iscc -and -not $SemInstalador) { throw 'Inno Setup não encontrado' }
$casa = if ($env:CARGO_HOME) { (Resolve-Path $env:CARGO_HOME).Path } else { "$env:USERPROFILE\.cargo" }

# A unidade cobre o repositório e o CARGO_HOME: a pasta comum aos dois.
$base = $repo
while ($base -and -not "$casa\".StartsWith("$base\", 'OrdinalIgnoreCase')) { $base = Split-Path -Parent $base }
if (-not $base) { throw 'o repositório e o CARGO_HOME estão em discos diferentes' }
$virtual = { param($p) "$Unidade$($p.Substring($base.Length))" }

$toml = "$repo\Cargo.toml"; $trava = "$repo\Cargo.lock"
$toml0 = [IO.File]::ReadAllBytes($toml); $trava0 = [IO.File]::ReadAllBytes($trava)
$antes = @{ CARGO_HOME = $env:CARGO_HOME; CARGO_TARGET_DIR = $env:CARGO_TARGET_DIR; MAKEPAD_PACKAGE_DIR = $env:MAKEPAD_PACKAGE_DIR }
subst $Unidade $base
try {
  # A versão pedida vale só durante este build (o Dev usa x.y.z-beta.n).
  $texto = [IO.File]::ReadAllText($toml)
  [IO.File]::WriteAllText($toml, ([regex]'(?m)^version = "[^"]*"').Replace($texto, "version = `"$Versao`"", 1))
  $env:CARGO_HOME = & $virtual $casa
  $env:CARGO_TARGET_DIR = "$(& $virtual $repo)\target\pub"
  $env:MAKEPAD_PACKAGE_DIR = '.'
  Push-Location (& $virtual $repo)
  try {
    # O cargo escreve o progresso no stderr, que o PowerShell 5.1 trataria como erro.
    $ErrorActionPreference = 'Continue'
    cargo build --release -p eavely -p eavely-cli
    if ($LASTEXITCODE -ne 0) { throw 'cargo build falhou' }
    $meta = cargo metadata --format-version 1 | ConvertFrom-Json
  } finally { $ErrorActionPreference = 'Stop'; Pop-Location }

  $saida = "$repo\dist\$Canal"
  if (Test-Path $saida) { Remove-Item -Recurse -Force $saida }
  $pacote = New-Item -ItemType Directory -Force "$saida\pacote"
  Copy-Item "$repo\target\pub\release\eavely.exe", "$repo\target\pub\release\eavely-cli.exe", "$repo\LICENSE", "$repo\NOTICE", "$repo\LICENSE-MIT", "$repo\CREDITS.md" $pacote

  # Fontes do Makepad: conjunto Latin e emoji colorido (sem ela o emoji sai sem cor). Ficam de fora o CJK (o
  # Windows desenha) e a LiberationMono (o app usa a Consolas; e ela é GPL, não OFL). Nenhuma do Windows aqui.
  $widgets = Split-Path -Parent ($meta.packages | Where-Object name -eq 'makepad-widgets').manifest_path
  $widgets = $widgets -replace [regex]::Escape("$Unidade\"), "$base\"
  $fontes = New-Item -ItemType Directory -Force "$pacote\makepad_widgets\resources"
  foreach ($f in 'IBMPlexSans-Text', 'IBMPlexSans-SemiBold', 'IBMPlexSans-Italic', 'IBMPlexSans-BoldItalic', 'NotoSans-Regular',
    'jetbrains_mono_variable', 'fa-solid-900', 'NotoColorEmoji') {
    Copy-Item "$widgets\resources\$f.ttf" $fontes
  }
  python -I "$PSScriptRoot\licencas_fontes.py" $fontes "$widgets\resources\Inter-OFL.txt" "$pacote\FONTES-LICENCAS.txt"
  if ($LASTEXITCODE -ne 0) { throw 'licenças das fontes falharam' }
  Copy-Item (Join-Path (Split-Path -Parent $widgets) 'LICENSE') "$pacote\LICENCA-MAKEPAD.txt"

  # Nenhum caminho de quem compilou dentro dos binários. Procura o usuário como pasta (o nome da conta do GitHub,
  # no endereço dos releases, pode conter o mesmo texto). No instalador o conteúdo vai comprimido: a busca nele
  # pega o que fica fora da compressão (cabeçalho e recursos); o conteúdo é o pacote, conferido aqui.
  $pasta = "(Users|home)[\\/]+$([regex]::Escape($env:USERNAME))|[\\/]$([regex]::Escape($env:USERNAME))[\\/]"
  function Assert-SemCaminho($arquivos) {
    foreach ($exe in $arquivos) {
      $bytes = [IO.File]::ReadAllBytes($exe.FullName)
      $impar = [Text.Encoding]::Unicode.GetString($bytes, 1, $bytes.Length - 1)
      $achados = 0
      foreach ($t in [Text.Encoding]::GetEncoding(28591).GetString($bytes), [Text.Encoding]::Unicode.GetString($bytes), $impar) {
        $achados += ([regex]::Matches($t, $pasta, 'IgnoreCase')).Count
      }
      if ($achados) { throw "$($exe.Name): o caminho do usuário aparece $achados vezes" }
      "$($exe.Name): $($exe.Length) bytes, 0 caminhos do usuário"
    }
  }
  Assert-SemCaminho (Get-ChildItem "$pacote\*.exe")

  if (-not $SemInstalador) {
    & $iscc.FullName /Qp "/DCanal=$Canal" "/DVersao=$Versao" "/DOrigem=$pacote" "/O$saida" "$PSScriptRoot\eavely.iss"
    if ($LASTEXITCODE -ne 0) { throw 'ISCC falhou' }
    Assert-SemCaminho (Get-ChildItem "$saida\*-Setup-*.exe")
    Get-ChildItem "$saida\*.exe" | ForEach-Object { "$($_.FullName): $($_.Length) bytes, SHA256 $((Get-FileHash $_.FullName).Hash)" }
  }
} finally {
  [IO.File]::WriteAllBytes($toml, $toml0); [IO.File]::WriteAllBytes($trava, $trava0)
  foreach ($k in $antes.Keys) { Set-Item "Env:$k" $antes[$k] }
  subst $Unidade /d
}
