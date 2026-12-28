@echo off
rem wallet.cmd - Portefeuille Nostra sous Windows, par les commandes officielles "nostra wallet".
rem Le portefeuille en ligne de commande est installe avec le mineur (install-miner.cmd).
rem Ce script ne voit jamais ton mot de passe ni tes 24 mots : c'est nostra qui les demande.
rem Fichier du portefeuille : %USERPROFILE%\nostra\wallet.json
setlocal EnableDelayedExpansion

set "NOSTRA=%USERPROFILE%\nostra\bin\nostra.cmd"
if not "%NOSTRA_HOME%"=="" set "NOSTRA=%NOSTRA_HOME%\bin\nostra.cmd"
if not exist "%NOSTRA%" goto notinstalled

:menu
echo.
echo ===== Portefeuille Nostra =====
echo  1. Creer le portefeuille : mot de passe de 16 caracteres au moins, puis 24 mots
echo  2. Afficher mon adresse
echo  3. Solde - le mineur ou un noeud doit tourner sur ce PC
echo  4. Historique des paiements - idem
echo  5. Copie de sauvegarde du fichier du portefeuille
echo  6. Revoir les 24 mots
echo  7. Quitter
echo.
set "CHOIX="
set /p "CHOIX=Ton choix, de 1 a 7 : "
if "!CHOIX!"=="1" goto new
if "!CHOIX!"=="2" goto address
if "!CHOIX!"=="3" goto balance
if "!CHOIX!"=="4" goto history
if "!CHOIX!"=="5" goto backup
if "!CHOIX!"=="6" goto words
if "!CHOIX!"=="7" goto end
goto menu

:new
echo.
echo Note les 24 mots sur papier, dans l'ordre. Sans eux et sans le mot de passe,
echo le portefeuille est perdu. Ne les donne a personne.
echo.
call "%NOSTRA%" wallet new
goto menu

:address
echo.
call "%NOSTRA%" wallet address
echo.
echo C'est cette adresse qu'il faut mettre sur la ligne ADRESSE de miner.cmd.
goto menu

:balance
echo.
call "%NOSTRA%" wallet balance
goto menu

:history
echo.
call "%NOSTRA%" wallet history
goto menu

:backup
echo.
pushd "%USERPROFILE%"
call "%NOSTRA%" wallet export-backup
popd
echo.
echo Sans message d'erreur ci-dessus, la copie est dans %USERPROFILE%
echo sous le nom nostra-wallet-backup-DATE.json. Elle est verrouillee par ton mot de passe.
echo Mets-la sur une cle USB.
goto menu

:words
echo.
echo Assure-toi que personne ne voit ton ecran.
call "%NOSTRA%" wallet export-backup --words
goto menu

:notinstalled
echo Nostra n'est pas installe : "%NOSTRA%" est absent.
echo Lance d'abord install-miner.cmd.
pause
exit /b 1

:end
endlocal
exit /b 0
