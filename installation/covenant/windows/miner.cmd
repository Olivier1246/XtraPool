@echo off
rem miner.cmd - Mine du Covenant Standard (CVN) sur le reseau d'essai (cvn_testnet).
rem Les pieces de ce reseau n'ont aucune valeur. Arret : Ctrl+C dans cette fenetre.
rem
rem Deux facons de miner, selon la ligne NOEUD :
rem   NOEUD rempli : ce PC ne fait que calculer. Le mineur rapide (XMRig edition CVN)
rem       prend son travail a cette adresse, sur le port PORT :
rem         - ton noeud (install-node.sh --work-for ADRESSE_DE_CE_PC ...) : PORT=18083 ;
rem         - ta pool en reseau local (install-pool.sh) : PORT=3347 (PPLNS) ou 3348 (solo) ;
rem         - la pool par Internet : NOEUD=xtrapool.net et PORT=3347 (PPLNS) ou 3348 (solo).
rem   NOEUD vide : le programme officiel est son propre noeud sur ce PC. Au premier
rem       lancement il telecharge la chaine, puis il mine (c'est LaunchMiner.bat du projet).
setlocal

rem ====================== A REGLER ======================
rem Ton adresse CVN complete : CVN_ suivi de 48 caracteres.
set "ADRESSE=CVN_TON_ADRESSE"
rem Adresse du noeud ou de la pool (exemple 192.168.0.49, ou xtrapool.net). Vide : noeud sur ce PC.
set "NOEUD="
rem Port : 18083 pour un noeud ; pour la pool, 3347 (PPLNS, blocs partages) ou 3348 (solo).
set "PORT=18083"
rem Nombre de threads. Vide : tous (choix du mineur).
set "THREADS="
rem ======================================================

if "%ADRESSE%"=="CVN_TON_ADRESSE" goto noaddress

set "DOSSIER=%USERPROFILE%\cvn\cvn_rust"
if not "%CVN_HOME%"=="" set "DOSSIER=%CVN_HOME%\cvn_rust"
if not exist "%DOSSIER%\cvn_miner.exe" goto notinstalled

if "%NOEUD%"=="" goto ownnode

rem ---------------------------------------------- sur le noeud du conteneur
set "XMRIG=%DOSSIER%\xmrig-cvn\xmrig.exe"
if not exist "%XMRIG%" goto nofastminer
set "OPTIONS="
if not "%THREADS%"=="" set "OPTIONS=-t %THREADS%"
echo Mineur CVN (XMRig edition CVN) - %NOEUD%:%PORT%
echo Adresse payee : %ADRESSE%
"%XMRIG%" -o %NOEUD%:%PORT% -u %ADRESSE%.%COMPUTERNAME% -a rx/0 --keepalive %OPTIONS%
goto stopped

rem ---------------------------------------------- noeud sur ce PC
:ownnode
set "OPTIONS="
if not "%THREADS%"=="" set "OPTIONS=--threads %THREADS%"
cd /d "%DOSSIER%"
echo Mineur CVN officiel - noeud sur ce PC, reseau cvn_testnet
echo Adresse payee : %ADRESSE%
"%DOSSIER%\cvn_miner.exe" --network cvn_testnet --miner-address %ADRESSE% %OPTIONS%
goto stopped

:stopped
echo.
echo Le mineur s'est arrete, code %errorlevel%.
pause
exit /b 0

:noaddress
echo Aucune adresse n'est reglee.
echo Ouvre ce fichier dans le Bloc-notes, remplace CVN_TON_ADRESSE par ton adresse
echo CVN complete sur la ligne ADRESSE, enregistre, puis relance.
echo Pas encore d'adresse : double-clic sur wallet.cmd, choix 5.
pause
exit /b 1

:notinstalled
echo CVN n'est pas installe : "%DOSSIER%\cvn_miner.exe" est absent.
echo Lance d'abord install-miner.cmd.
pause
exit /b 1

:nofastminer
echo Le mineur rapide est absent : "%XMRIG%"
echo Il est necessaire pour miner sur un noeud ou sur une pool. L'antivirus l'a peut-etre
echo retire : exclus le dossier, puis relance install-miner.cmd. Ou vide la ligne NOEUD
echo pour miner avec un noeud sur ce PC.
pause
exit /b 1
