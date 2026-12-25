@echo off
rem AI Quota uninstaller: turns the codex shim off (the User PATH loses only its entry), then
rem removes bin\, versions\ and the Start Menu shortcut. Accounts, logins and settings are kept.
rem
rem cmd.exe reads a batch file as it runs, and this file usually lives in the folder that the
rem uninstaller deletes. So it first copies itself and install.ps1 to a new folder in %TEMP% and
rem continues from there; the working folder moves to %TEMP% too, so nothing holds bin\ open.
rem The copy removes its folder as it ends.
if "%AQ_UNINSTALL_COPY%"=="1" goto run
set "AQ_UNINSTALL_FROM=%~dp0"
set "n=0"
:mk
set /a n+=1
if %n% gtr 20 (echo Not uninstalled: could not create a folder in %TEMP%. & pause & exit /b 2)
set "t=%TEMP%\ai-quota-uninstall-%RANDOM%%RANDOM%"
mkdir "%t%" 2>nul || goto mk
copy /y "%~dp0install.ps1" "%t%\install.ps1" >nul || (echo Not uninstalled: could not copy install.ps1 to %t%. & pause & exit /b 2)
copy /y "%~f0" "%t%\uninstall.cmd" >nul || (echo Not uninstalled: could not copy uninstall.cmd to %t%. & pause & exit /b 2)
set "AQ_UNINSTALL_COPY=1"
cd /d "%TEMP%"
(goto) 2>nul & "%t%\uninstall.cmd" %*
:run
setlocal
set "AQ_UNINSTALL_COPY="
set "PSModulePath="
cd /d "%TEMP%"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0install.ps1" -Uninstall %*
set "rc=%errorlevel%"
if not "%rc%"=="0" pause
rem Only a folder this file made is removed (never bin\, should this run there).
set "d=%~dp0"
set "own="
if not "%d:\ai-quota-uninstall-=%"=="%d%" set "own=%~dp0"
(goto) 2>nul & (if not "%own%"=="" rmdir /s /q "%own%" 2>nul) & exit /b %rc%
