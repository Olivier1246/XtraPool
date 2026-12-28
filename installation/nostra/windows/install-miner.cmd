@echo off
rem install-miner.cmd - Lance install-miner.ps1 sans avoir a regler PowerShell.
rem   Double-clic            : installe ou met a jour le mineur Nostra.
rem   install-miner.cmd -InstallNode  : installe aussi Node.js par winget s'il manque.
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0install-miner.ps1" %*
echo.
pause
