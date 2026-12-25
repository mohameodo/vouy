@echo off
setlocal EnableExtensions DisableDelayedExpansion
set "PROGRAM=%~dp0bin\vouy-dream.exe"
if not defined VOUY_DREAM_HOME set "VOUY_DREAM_HOME=%LOCALAPPDATA%\Vouy Dream data"
if not exist "%VOUY_DREAM_HOME%\" mkdir "%VOUY_DREAM_HOME%"
if not exist "%VOUY_DREAM_HOME%\" exit /b 1
set "HOME=%VOUY_DREAM_HOME%"
set "VOUY_HOME="
set "VOUY_AUTO_UPGRADE=0"
"%PROGRAM%" %*
exit /b %errorlevel%
