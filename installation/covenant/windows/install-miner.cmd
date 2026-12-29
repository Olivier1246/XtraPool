@echo off
rem install-miner.cmd - Lance install-miner.ps1 sans avoir a regler PowerShell.
rem   Double-clic                          : installe ou met a jour le paquet CVN (avec le mineur rapide).
rem   install-miner.cmd -SansMineurRapide  : paquet sans mineur rapide (rien a regler dans l'antivirus).
rem   install-miner.cmd -Tag v5.0.0-rc26   : une autre version.
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0install-miner.ps1" %*
echo.
pause
