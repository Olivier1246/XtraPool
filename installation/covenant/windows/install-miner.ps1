<#
  install-miner.ps1 - Installe ou met a jour le paquet officiel Covenant Standard (CVN)
  sous Windows, pour miner sur le reseau d'essai (cvn_testnet, pieces sans valeur).

  Lancement : double-clic sur install-miner.cmd, ou dans PowerShell :
      .\install-miner.ps1                       paquet avec le mineur rapide (XMRig edition CVN)
      .\install-miner.ps1 -SansMineurRapide     paquet sans mineur rapide (rien a regler dans l'antivirus)
      .\install-miner.ps1 -Tag v5.0.0-rc26      une autre version (mise a jour)
      .\install-miner.ps1 -SansPause            ne s'arrete pas pour l'exclusion de l'antivirus

  Ce que fait le script :
    1. controle Windows 64 bits (x64) et la memoire ;
    2. refuse de continuer si un programme CVN de ce dossier tourne deja ;
    3. telecharge le paquet de la version sur GitHub et verifie son empreinte SHA-256 ;
    4. avec le mineur rapide : rappelle l'exclusion a ajouter dans Windows Defender, et attend ;
    5. depaquette dans %USERPROFILE%\cvn (dossier cvn_rust), sans droits administrateur ;
    6. controle les empreintes des programmes depaquetes.

  Le relancer plus tard met a jour : la chaine, miner_config.json et wallet_key.json
  sont gardes (le paquet ne les contient pas).

  Aucun portefeuille n'est cree et aucun minage n'est lance : voir wallet.cmd et miner.cmd.
  Sources : depot kalashnikovski/cvn_rust (Installation_Guide.md, RELEASE_NOTES.md), paquet v5.0.0-rc25.
#>
param(
  [string]$Tag = 'v5.0.0-rc25',
  [switch]$SansMineurRapide,
  [switch]$SansPause
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$RepoUrl = 'https://github.com/kalashnikovski/cvn_rust'
$SumsName = 'SHA256SUMS_windows.txt'
if ($SansMineurRapide) { $PackageName = 'cvn_rust_windows_no_fast_miner.zip' } else { $PackageName = 'cvn_rust_windows.zip' }

if ($env:CVN_HOME) { $CvnHome = $env:CVN_HOME } else { $CvnHome = Join-Path $env:USERPROFILE 'cvn' }
$ProgramDir = Join-Path $CvnHome 'cvn_rust'
$Miner = Join-Path $ProgramDir 'cvn_miner.exe'
$FastMiner = Join-Path (Join-Path $ProgramDir 'xmrig-cvn') 'xmrig.exe'

function Say([string]$Text) { Write-Host ''; Write-Host "==> $Text" -ForegroundColor Cyan }
function Ok([string]$Text) { Write-Host "    OK  $Text" -ForegroundColor Green }
function Note([string]$Text) { Write-Host "    --  $Text" }
function Warn([string]$Text) { Write-Host "    ATTENTION  $Text" -ForegroundColor Yellow }
function Die([string]$Text) { Write-Host ''; Write-Host "ERREUR : $Text" -ForegroundColor Red; exit 1 }

# Empreinte attendue d'un fichier, lue dans la liste publiee, ou '' si elle n'y est pas.
function Get-WantedHash([string]$SumsFile, [string]$Name) {
  foreach ($line in (Get-Content -LiteralPath $SumsFile)) {
    $parts = $line.Trim() -split '\s+', 2
    if ($parts.Count -eq 2 -and $parts[1].TrimStart('*') -eq $Name -and $parts[0] -match '^[0-9a-fA-F]{64}$') {
      return $parts[0].ToLower()
    }
  }
  return ''
}

function Get-Sha256([string]$File) {
  return (Get-FileHash -Algorithm SHA256 -LiteralPath $File).Hash.ToLower()
}

if ($Tag -notmatch '^v[0-9A-Za-z._-]+$') { Die "Etiquette de version inattendue : $Tag (exemple : v5.0.0-rc25)." }

# ---------------------------------------------------------------- 1. machine
Say 'Machine'
if ($env:PROCESSOR_ARCHITECTURE -ne 'AMD64') {
  Die "Windows x64 est necessaire (architecture lue : $($env:PROCESSOR_ARCHITECTURE))."
}
Ok 'Windows x64'
try {
  $ramGb = [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB, 1)
  if ($ramGb -lt 4) {
    Warn "$ramGb Go de memoire : RandomX demande environ 2,5 Go pour miner a pleine vitesse."
  } else {
    Ok "$ramGb Go de memoire"
  }
} catch {
  Note 'memoire non lue'
}

# ---------------------------------------------------------------- 2. programme en marche ?
Say 'Programme CVN deja en marche ?'
$running = @()
try {
  $running = @(Get-Process -Name 'cvn_miner', 'cvn_wallet', 'xmrig' -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -and $_.Path.StartsWith($ProgramDir, [System.StringComparison]::OrdinalIgnoreCase) })
} catch {
  Note 'liste des programmes non lue'
}
if ($running.Count -gt 0) {
  Die "Un programme CVN de $ProgramDir tourne deja ($(($running | ForEach-Object { $_.ProcessName }) -join ', ')). Ferme sa fenetre (Ctrl+C), puis relance ce script : Windows ne remplace pas les fichiers d'un programme en marche."
}
Ok 'aucun'

# ---------------------------------------------------------------- 3. telechargement
Say "Paquet $PackageName ($Tag)"
try { [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12 } catch { }
$TempDir = Join-Path ([System.IO.Path]::GetTempPath()) ("cvn-install-" + [System.Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $TempDir | Out-Null
$ZipFile = Join-Path $TempDir $PackageName
$SumsFile = Join-Path $TempDir $SumsName
$Base = "$RepoUrl/releases/download/$Tag"
try {
  try {
    Invoke-WebRequest -UseBasicParsing -Uri "$Base/$SumsName" -OutFile $SumsFile
    Invoke-WebRequest -UseBasicParsing -Uri "$Base/$PackageName" -OutFile $ZipFile
  } catch {
    Die "Telechargement impossible depuis $Base ($($_.Exception.Message)). L'etiquette $Tag existe-t-elle ?"
  }
  $wanted = Get-WantedHash $SumsFile $PackageName
  if (-not $wanted) { Die "L'empreinte de $PackageName est absente de $SumsName." }
  $got = Get-Sha256 $ZipFile
  if ($got -ne $wanted) {
    Die "Empreinte SHA-256 inattendue pour $PackageName : $got, attendu $wanted. Rien n'est installe."
  }
  Ok "empreinte SHA-256 conforme a $SumsName"

  # -------------------------------------------------------------- 4. antivirus
  if (-not $SansMineurRapide) {
    Say 'Windows Defender et le mineur rapide'
    if (-not (Test-Path -LiteralPath $CvnHome)) { New-Item -ItemType Directory -Path $CvnHome | Out-Null }
    Note 'Defender, comme la plupart des antivirus, s''oppose a tout logiciel de minage : sans exclusion'
    Note 'il peut retirer xmrig.exe ou WinRing0x64.sys au moment du depaquetage.'
    Note "D'apres le guide du projet, il faut exclure ce dossier AVANT de depaqueter :"
    Note "    $CvnHome"
    Note 'Securite Windows > Protection contre les virus et menaces > Gerer les parametres >'
    Note 'Ajouter ou supprimer des exclusions > Ajouter une exclusion > Dossier.'
    Note 'Ce que cela retire : Defender ne surveille plus rien dans ce dossier. N''y mets rien d''autre.'
    Note 'Pour eviter toute exclusion : relance avec -SansMineurRapide (mineur integre, un peu plus lent,'
    Note 'et qui ne peut miner ni sur le noeud du conteneur ni sur une pool).'
    if (-not $SansPause) {
      [void](Read-Host '    Appuie sur Entree quand c''est fait (ou pour continuer sans exclusion)')
    }
  }

  # -------------------------------------------------------------- 5. depaquetage
  Say "Installation dans $CvnHome"
  if (-not (Test-Path -LiteralPath $CvnHome)) { New-Item -ItemType Directory -Path $CvnHome | Out-Null }
  $before = Test-Path -LiteralPath $Miner
  Expand-Archive -LiteralPath $ZipFile -DestinationPath $CvnHome -Force
  if (-not (Test-Path -LiteralPath $Miner)) { Die "Le paquet est depaquete, mais $Miner est absent." }
  if ($before) { Ok 'programmes remplaces ; chaine et reglages gardes' } else { Ok 'premiere installation' }

  # -------------------------------------------------------------- 6. controle
  Say 'Controle'
  foreach ($name in @('cvn_miner.exe', 'cvn_sign.exe', 'cvn_wallet.exe')) {
    $file = Join-Path $ProgramDir $name
    $wantedExe = Get-WantedHash $SumsFile $name
    if (-not (Test-Path -LiteralPath $file)) { Warn "$name est absent de $ProgramDir"; continue }
    if (-not $wantedExe) { Note "$name : pas d'empreinte dans la liste publiee"; continue }
    if ((Get-Sha256 $file) -ne $wantedExe) { Die "Empreinte SHA-256 inattendue pour $name." }
    Ok "$name conforme"
  }
  if (-not $SansMineurRapide) {
    if (Test-Path -LiteralPath $FastMiner) {
      Ok 'mineur rapide present : xmrig-cvn\xmrig.exe'
    } else {
      Warn 'xmrig-cvn\xmrig.exe est absent : l''antivirus l''a sans doute retire.'
      Warn "Ajoute l'exclusion du dossier $CvnHome, puis relance ce script."
      Warn 'Sans lui, miner.cmd ne peut miner qu''avec son propre noeud (NOEUD vide), au mineur integre.'
    }
  }
} finally {
  Remove-Item -LiteralPath $TempDir -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host ''
Write-Host 'Installation terminee.'
Write-Host ''
Write-Host "  Programmes : $ProgramDir"
Write-Host '  1. Portefeuille : double-clic sur wallet.cmd, choix 5 (Create a new wallet).'
Write-Host '     Note sur papier les 24 mots et la cle privee : ils ne sont montres qu''une fois.'
Write-Host '  2. Minage : ouvre miner.cmd dans le Bloc-notes, mets ton adresse CVN_... sur la ligne'
Write-Host '     ADRESSE (et l''adresse du conteneur sur la ligne NOEUD pour miner sur ton noeud),'
Write-Host '     enregistre, puis double-clique sur miner.cmd.'
Write-Host '  Arret du mineur : Ctrl+C dans sa fenetre.'
exit 0
