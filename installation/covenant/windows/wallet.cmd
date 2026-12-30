@echo off
rem wallet.cmd - Ouvre le portefeuille texte officiel de Covenant Standard (CVN)
rem sur le reseau d'essai (cvn_testnet). Il ne lance pas de noeud : il interroge
rem le noeud de ce PC s'il y en a un, sinon les noeuds de depart du projet.
rem
rem   Choix 5 : creer un portefeuille (adresse, cle privee, 24 mots).
rem   Choix 1 : voir un solde.
rem
rem La cle privee et les 24 mots ne sont montres qu'une fois et ne sont enregistres
rem nulle part : note-les sur papier. Ne les donne a personne, ni a un mineur, ni a
rem une pool : pour miner, seule l'adresse CVN_... sert.
rem La fenetre graphique du projet est LaunchWallet.bat, dans le meme dossier.
setlocal

set "DOSSIER=%USERPROFILE%\cvn\cvn_rust"
if not "%CVN_HOME%"=="" set "DOSSIER=%CVN_HOME%\cvn_rust"
if not exist "%DOSSIER%\cvn_miner.exe" goto notinstalled

cd /d "%DOSSIER%"
"%DOSSIER%\cvn_miner.exe" --network cvn_testnet --wallet
echo.
pause
exit /b 0

:notinstalled
echo CVN n'est pas installe : "%DOSSIER%\cvn_miner.exe" est absent.
echo Lance d'abord install-miner.cmd.
pause
exit /b 1
