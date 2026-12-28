@echo off
rem miner.cmd - Lance le mineur Nostra officiel (solo, processeur, reseau principal).
rem Le mineur est son propre noeud : au premier lancement il telecharge la chaine,
rem puis il mine. Arret : Ctrl+C dans cette fenetre.
setlocal

rem ====================== A REGLER ======================
rem Ton adresse Nostra complete : 0x suivi de 64 caracteres.
set "ADRESSE=0xTON_ADRESSE"
rem Nombre de threads. Vide : tous les coeurs sauf un (choix du mineur).
set "THREADS="
rem ======================================================

if "%ADRESSE%"=="0xTON_ADRESSE" goto noaddress

set "NOSTRA=%USERPROFILE%\nostra\bin\nostra.cmd"
if not "%NOSTRA_HOME%"=="" set "NOSTRA=%NOSTRA_HOME%\bin\nostra.cmd"
if not exist "%NOSTRA%" goto notinstalled

echo Mineur Nostra - adresse %ADRESSE%
if "%THREADS%"=="" goto auto
echo Threads : %THREADS%
call "%NOSTRA%" mine %ADRESSE% --threads %THREADS%
goto stopped

:auto
echo Threads : tous les coeurs sauf un
call "%NOSTRA%" mine %ADRESSE%
goto stopped

:stopped
echo.
echo Le mineur s'est arrete, code %errorlevel%.
pause
exit /b 0

:noaddress
echo Aucune adresse n'est reglee.
echo Ouvre ce fichier dans le Bloc-notes, remplace 0xTON_ADRESSE par ton adresse
echo Nostra complete sur la ligne ADRESSE, enregistre, puis relance.
pause
exit /b 1

:notinstalled
echo Nostra n'est pas installe : "%NOSTRA%" est absent.
echo Lance d'abord install-miner.cmd.
pause
exit /b 1
