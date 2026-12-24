@echo off
rem AI Quota installer: double-click to install or upgrade this version (see RELEASE-NOTES.md).
setlocal
rem Windows PowerShell 5.1 builds its own module path; one inherited from PowerShell 7 breaks it.
set "PSModulePath="
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0install.ps1" %*
set "rc=%errorlevel%"
if not "%rc%"=="0" pause
exit /b %rc%
