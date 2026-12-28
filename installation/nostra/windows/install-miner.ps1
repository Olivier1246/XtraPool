<#
  install-miner.ps1 - Installe ou met a jour le mineur Nostra officiel sous Windows.

  Lancement : double-clic sur install-miner.cmd, ou dans PowerShell :
      .\install-miner.ps1                 installe Nostra (Node.js 22 ou plus doit etre present)
      .\install-miner.ps1 -InstallNode    installe aussi Node.js par winget s'il manque

  Ce que fait le script :
    1. controle Windows 64 bits (x64) et la memoire ;
    2. refuse de continuer si un mineur ou un noeud Nostra tourne deja ;
    3. controle Node.js 22 ou plus (avec -InstallNode : winget install OpenJS.NodeJS.LTS) ;
    4. lance l'installeur officiel : irm https://nostra.sh/install.ps1 | iex
       (programme dans %USERPROFILE%\nostra, sans droits administrateur) ;
    5. controle que la commande nostra repond et affiche sa version.

  Le relancer plus tard met Nostra a jour : sous Windows, "nostra update" ne change rien
  et renvoie a l'installeur. La chaine et le portefeuille sont gardes.

  Aucun portefeuille n'est cree et aucun minage n'est lance : voir miner.cmd.
  Sources : docs.nostra.sh/mine-in-the-terminal, depot NostraPQ/nostra-chain (version 1.2.6).
#>
param(
  [switch]$InstallNode
)

$ErrorActionPreference = 'Stop'
$MinNode = 22
$InstallLine = 'irm https://nostra.sh/install.ps1 | iex'

if ($env:NOSTRA_HOME) { $NostraHome = $env:NOSTRA_HOME } else { $NostraHome = Join-Path $env:USERPROFILE 'nostra' }
$BinDir = Join-Path $NostraHome 'bin'
$Launcher = Join-Path $BinDir 'nostra.cmd'

function Say([string]$Text) { Write-Host ''; Write-Host "==> $Text" -ForegroundColor Cyan }
function Ok([string]$Text) { Write-Host "    OK  $Text" -ForegroundColor Green }
function Note([string]$Text) { Write-Host "    --  $Text" }
function Warn([string]$Text) { Write-Host "    ATTENTION  $Text" -ForegroundColor Yellow }
function Die([string]$Text) { Write-Host ''; Write-Host "ERREUR : $Text" -ForegroundColor Red; exit 1 }

# Version majeure de Node.js, ou 0 s'il est absent.
function Get-NodeMajor {
  if (-not (Get-Command node -ErrorAction SilentlyContinue)) { return 0 }
  try { return [int](& node -p "process.versions.node.split('.')[0]") } catch { return 0 }
}

# Relit le PATH de la machine et de l'utilisateur, pour voir un programme installe a l'instant.
function Update-SessionPath {
  $machine = [Environment]::GetEnvironmentVariable('Path', 'Machine')
  $user = [Environment]::GetEnvironmentVariable('Path', 'User')
  $env:Path = (@($machine, $user) | Where-Object { $_ }) -join ';'
}

function Get-NostraVersion {
  if (-not (Test-Path $Launcher)) { return '' }
  $ErrorActionPreference = 'Continue'   # dans cette fonction seulement
  $out = ''
  try { $out = & $Launcher version } catch { $out = '' }
  return [string]($out | Select-Object -First 1)
}

# ---------------------------------------------------------------- 1. machine
Say 'Machine'
if ($env:PROCESSOR_ARCHITECTURE -ne 'AMD64') {
  Die "Windows x64 est necessaire (architecture lue : $($env:PROCESSOR_ARCHITECTURE)). RandomX n'est livre que pour Windows x64."
}
Ok 'Windows x64'
try {
  $ramGb = [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB, 1)
  if ($ramGb -lt 4) {
    Warn "$ramGb Go de memoire : sous 4 Go le mineur passe en mode leger, environ six fois plus lent."
  } else {
    Ok "$ramGb Go de memoire (4 Go ou plus : RandomX a pleine vitesse)"
  }
} catch {
  Note 'memoire non lue'
}

# ---------------------------------------------------------------- 2. mineur en marche ?
Say 'Mineur ou noeud Nostra deja en marche ?'
$running = @()
try {
  $running = @(Get-CimInstance Win32_Process -Filter "Name='node.exe'" |
    Where-Object { $_.CommandLine -and $_.CommandLine -match 'nostra' -and $_.CommandLine -match 'start\.js' })
} catch {
  Note 'liste des programmes non lue'
}
if ($running.Count -gt 0) {
  Die "Nostra tourne deja (processus $(($running | ForEach-Object { $_.ProcessId }) -join ', ')). Arrete-le par Ctrl+C dans sa fenetre, puis relance ce script : Windows ne remplace pas les fichiers d'un programme en marche."
}
Ok 'aucun'

# ---------------------------------------------------------------- 3. Node.js
Say "Node.js $MinNode ou plus"
$major = Get-NodeMajor
if ($major -lt $MinNode) {
  if ($major -eq 0) { Note 'Node.js est absent' } else { Note "Node.js $(& node --version) est trop ancien" }
  if (-not $InstallNode) {
    Die "Node.js $MinNode ou plus est necessaire. Installe la version LTS depuis https://nodejs.org , ou relance avec : install-miner.cmd -InstallNode"
  }
  if (-not (Get-Command winget -ErrorAction SilentlyContinue)) {
    Die 'winget est introuvable sur ce PC. Installe la version LTS de Node.js depuis https://nodejs.org , puis relance ce script.'
  }
  Note 'installation par winget (OpenJS.NodeJS.LTS) : Windows peut demander une confirmation'
  & winget install --id OpenJS.NodeJS.LTS --exact --accept-source-agreements --accept-package-agreements
  Update-SessionPath
  $major = Get-NodeMajor
  if ($major -lt $MinNode) {
    Die "Node.js $MinNode ou plus n'est toujours pas disponible. Ferme cette fenetre, ouvres-en une nouvelle et relance ce script."
  }
}
$nodeArch = (& node -p 'process.arch')
if ($nodeArch -ne 'x64') {
  Die "Node.js est en version $nodeArch. Il faut la version x64 : l'extension RandomX de Nostra n'existe que pour Windows x64."
}
Ok "Node.js $(& node --version) ($nodeArch)"

# ---------------------------------------------------------------- 4. Nostra
Say 'Programme Nostra'
$before = Get-NostraVersion
if ($before) { Note "version en place : $before" } else { Note 'premiere installation' }
Note "installeur officiel : $InstallLine"
& powershell.exe -NoProfile -ExecutionPolicy Bypass -Command $InstallLine
if (-not (Test-Path $Launcher)) {
  Die "L'installeur officiel n'a pas installe Nostra ($Launcher est absent). Ses messages sont ci-dessus."
}
if (($env:Path -split ';') -notcontains $BinDir) { $env:Path = "$env:Path;$BinDir" }

# ---------------------------------------------------------------- 5. controle
Say 'Controle'
$after = Get-NostraVersion
if (-not $after) { Die "La commande '$Launcher version' ne repond pas." }
Ok $after
if ($before -and ($before -ne $after)) { Note "mise a jour : $before -> $after" }
Ok "installe dans $NostraHome"

Write-Host ''
Write-Host 'Installation terminee.'
Write-Host ''
Write-Host '  Pour miner : ouvre miner.cmd dans le Bloc-notes, mets ton adresse Nostra (0x...) sur la'
Write-Host '  ligne ADRESSE, enregistre, puis double-clique sur miner.cmd.'
Write-Host '  Arret du mineur : Ctrl+C dans sa fenetre.'
Write-Host '  Ne saisis jamais tes 24 mots dans le mineur : il n''a besoin que de l''adresse.'
exit 0
