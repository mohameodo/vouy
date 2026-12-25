@echo off
setlocal EnableExtensions DisableDelayedExpansion
title Vouy Dream
set "HERE=%~dp0"
set "DATA=%USERPROFILE%\.vouy"
set "MARK=%DATA%\vouy-dream-trial.txt"
if not defined USERPROFILE goto noprofile
if not exist "%HERE%bin\vouy-app.exe" goto notunpacked
if not exist "%HERE%bin\vouy-dream.exe" goto notunpacked
if not exist "%HERE%bin\vouy.exe" goto notunpacked
if not exist "%SystemRoot%\System32\vcruntime140.dll" goto noruntime
if exist "%MARK%" goto start
if exist "%DATA%" goto taken
echo This is a trial of Vouy with a new engine. It is not an official release.
echo.
echo The app always keeps its data in this folder:
echo   "%DATA%"
echo There is no such folder yet, so the trial can make it and use it.
echo Do not install the real Vouy for this Windows user while you try this.
echo.
set "ANSWER="
set /p "ANSWER=Type yes and press Enter to go on: "
if /i not "%ANSWER%"=="yes" goto stopped
mkdir "%DATA%"
if errorlevel 1 goto nofolder
>"%MARK%" echo Data of the Vouy Dream trial. Delete the folder .vouy to remove it.
if not exist "%MARK%" goto nofolder
:start
set "ANSWER="
set "HOME="
set "VOUY_HOME="
set "VOUY_BIN=%HERE%bin\vouy.exe"
set "VOUY_ENGINE=%HERE%bin\vouy-dream.exe"
set "VOUY_APP=%HERE%bin\vouy-app.exe"
set "VOUY_AUTO_UPGRADE=0"
set "VOUY_DISABLE_KEYCHAIN=1"
set "VOUY_SITE=http://127.0.0.1:9"
start "" "%HERE%bin\vouy-app.exe" --gui
if errorlevel 1 goto nostart
exit /b 0
:taken
echo Vouy Dream did not start, and nothing was changed.
echo.
echo This Windows user already has data of a real Vouy in
echo   "%DATA%"
echo The app has no setting for another folder, and the trial must not touch
echo your real data. Use another Windows user or Windows Sandbox for the trial.
echo The file vouy-dream.cmd starts the engine alone with a folder of its own.
goto failed
:notunpacked
echo The folder bin is missing or not complete. Unpack the whole zip file first,
echo then open this file again.
goto failed
:noruntime
echo The app needs the Microsoft Visual C++ Redistributable for x64.
echo Get it from Microsoft: https://aka.ms/vs/17/release/vc_redist.x64.exe
goto failed
:noprofile
echo Windows did not say where the folder of this user is.
goto failed
:nofolder
echo The data folder could not be made.
goto failed
:nostart
echo Windows did not start the app. README.txt says which warnings can come.
goto failed
:stopped
echo Vouy Dream did not start, and nothing was changed.
:failed
echo.
pause
exit /b 1
