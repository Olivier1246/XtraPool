@echo off
rem Mines Nostra (N) on XtraPool, on Windows.
rem Needs Node.js 22 or later, Nostra installed (https://nostra.sh) and the file
rem xtrapool-nostra-miner.mjs beside this one. Set your address below, then double-click.
setlocal

rem Your Nostra address (0x and 64 characters): what the pool pays to.
set "ADDRESS=0xYOUR_ADDRESS"
rem The pool. Port 3349: PPLNS (blocks are shared). Port 3350: solo (the block you find is yours).
set "POOL=xtrapool.net:3349"
rem A name for this computer on the pool. Empty: the computer's own name.
set "WORKER="
rem Mining threads. Empty: all cores but one.
set "THREADS="
rem RandomX mode. Empty: fast (2 GB of memory). --light: 256 MB, about six times slower.
set "MODE="

if "%ADDRESS%"=="0xYOUR_ADDRESS" (
  echo Open pool-miner.cmd with Notepad and put your Nostra address in place of 0xYOUR_ADDRESS.
  goto :end
)
where node >nul 2>nul
if errorlevel 1 (
  echo Node.js is not installed. Install version 22 or later from https://nodejs.org first.
  goto :end
)
if not exist "%~dp0xtrapool-nostra-miner.mjs" (
  echo The file xtrapool-nostra-miner.mjs must be in the same folder as pool-miner.cmd.
  goto :end
)
set "OPTIONS=--pool %POOL% --address %ADDRESS%"
if not "%WORKER%"=="" set "OPTIONS=%OPTIONS% --worker %WORKER%"
if not "%THREADS%"=="" set "OPTIONS=%OPTIONS% --threads %THREADS%"
if not "%MODE%"=="" set "OPTIONS=%OPTIONS% %MODE%"
title XtraPool - Nostra
node "%~dp0xtrapool-nostra-miner.mjs" %OPTIONS%

:end
echo.
pause
endlocal
