@echo off
rem run.cmd: start the Windows PC kit (helper port Windows kit). Double-click it, or run it from
rem cmd.exe with options for run.ps1: -Quick, -GitRoot <folder>, -Only <ids>, -Skip <ids>,
rem -AcceptTimes, -Extra (the extra run's x-steps.json instead of steps.json),
rem -Probes -Model <model> -Effort <effort> [-MaxTurns <n>].
rem -ExecutionPolicy Bypass applies to this one PowerShell process only; no setting changes.
rem One run at a time on this PC: run.ps1 refuses a second one (exit 4) while a run of this kit
rem or of another copy is running. The tests run in the snapshot r beside this file.
setlocal
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0run.ps1" %*
set RC=%ERRORLEVEL%
echo.
echo run.ps1 ended with exit %RC%.
pause
exit /b %RC%
