VOUY DREAM FOR WINDOWS, 64-BIT INTEL OR AMD (engine @VERSION@)

This is a trial, not an official release. It holds the released Vouy app
0.1.41 and a new engine. The engine is the part that talks to the model and
runs the tools. It is written in the Dream language. In this copy of the app
only a few names and folders were changed, so that it can stand beside a real
Vouy.

It was made on Linux and checked in Wine, a program that imitates Windows. An
earlier version ran on one real Windows 11 computer: the window and signing in
to Grok worked, but saving a chat failed. That was repaired since, but the
repair was not yet tried on real Windows. Use a copy of a project, and change
the mode below the text field from Auto to Ask.


START
With the setup:
1. Open VouyDreamSetup.exe. It needs no administrator.
2. Open Vouy Dream from the Start menu or the desktop.
The programs go to %LOCALAPPDATA%\Programs\Vouy Dream. To take a newer version,
open the newer setup. Your chats stay.
Without a setup, from Vouy-Dream-windows-x86_64.zip:
1. Unpack the whole zip file into a folder of your own.
2. Open "Vouy Dream.exe".
Both hold the same programs and use the same chats. Always start "Vouy
Dream.exe". If you open bin\vouy-app.exe itself, the app uses the original
engine that is inside it.

For a setup without questions: VouyDreamSetup.exe /S
If Vouy Dream is open, that ends with code 2 and changes nothing. With
/S /CLOSE it closes Vouy Dream first. Code 0 means that all went well.


WARNINGS OF WINDOWS
Nothing here is signed, because there is no signing key.
- Windows may say that the publisher could not be verified, or show a blue
  window "Windows protected your PC". Go on only if you got the files from a
  place that you trust and the check sum is right. The blue window lets you go
  on for this one file: More info, Run anyway.
- Your virus scanner may ask about the programs or hold them back.
- Smart App Control in Windows 11 can block the programs and offers no way to
  allow a single one. Then this package does not work on that computer.
Leave the protection of Windows switched on. This trial is not worth less
safety. To check the setup, compare this with the file SHA256SUMS:
  certutil -hashfile VouyDreamSetup.exe SHA256
The sum shows that the file arrived whole. It does not prove who made it.


YOUR DATA
Chats, settings and keys are in %LOCALAPPDATA%\.vouy. The trial does not use the
folder of a real Vouy (%USERPROFILE%\.vouy), and both can be installed and open
at the same time. The trial begins empty. Add a provider in its settings.

Keys are saved in a file in that folder. The file has no extra lock. It is as
private as your user folder is.


CHATS OF THE FIRST TRIAL
The first zip file of this trial, with "Start Vouy Dream.cmd", kept its data in
%USERPROFILE%\.vouy, with a file vouy-dream-trial.txt in it. This version does
not read or change that folder. If you do not need those chats, do nothing. To
take them along:
1. Close the old and the new Vouy Dream.
2. Open the Explorer, enter %USERPROFILE% in the address bar and open the folder
   .vouy. Go on only if vouy-dream-trial.txt is in it. Without that file the
   folder belongs to a real Vouy.
3. Enter %LOCALAPPDATA% in the address bar. If a folder .vouy is there, rename it
   to .vouy-before. Do not mix two folders. Chats that you made in the new
   version are then in .vouy-before.
4. Copy the folder .vouy from %USERPROFILE% to %LOCALAPPDATA%. Copy, do not move.
5. Open the new Vouy Dream and look at your chats and settings.
This copies the chats, settings and keys. The old folder stays. Delete it later
only if everything is there and you no longer use the old version.


THE ENGINE ALONE
vouy-dream.cmd starts only the engine, in a terminal or for an editor:
  vouy-dream.cmd --help
  vouy-dream.cmd ask -- "What is in this folder?"
  vouy-dream.cmd acp
It keeps its data in %LOCALAPPDATA%\Vouy Dream data, not with the chats of the
app. To choose another folder, set VOUY_DREAM_HOME first. This folder is also
the home folder for git and for other programs that look at HOME, so your git
name is not known there. The folder protects your Vouy data, not your computer:
commands of the agent run as you and can reach all your files.


NEEDS
- Windows 10 (version 1903 or later) or 11, 64-bit, with a processor that has AVX2.
- The Microsoft Visual C++ Redistributable for x64, only for the app. Most
  computers have it. If its file VCRUNTIME140.dll is missing, the setup and Vouy
  Dream say so and offer the download from Microsoft:
  https://aka.ms/vs/17/release/vc_redist.x64.exe
- Git for Windows, if you want to use git.
Commands run in PowerShell 7 if it is installed, else in Windows PowerShell.


LIMITS
- The app finds no chats of Claude Code, Codex and other programs to import.
- Interactive terminal sessions of the agent were not tried at all.
- "Check for updates" fails on purpose. An update would put the original engine
  back.
- Commands cannot call tools of MCP servers from a script. The model itself can.
- Hooks run in PowerShell. Hooks written for a Unix shell do not work.
- Signing in with Google needs a secret that only the real release has.
- Real model providers were not called in the checks.
- KNOWN_DIFFERENCES.md in the source lists the known differences from the original.


REMOVE
With the setup: open Installed apps in the Windows settings and remove "Vouy
Dream (test version)". It asks whether your chats should be deleted too. If you
say No, they stay. Your real Vouy is not touched.
With the zip file: in the app, switch off running Tides in the background if you
switched it on. Close the app and delete the unpacked folder. To delete the
chats too, delete %LOCALAPPDATA%\.vouy and %LOCALAPPDATA%\Vouy Dream data.
Windows can still remember the app for links that begin with vdrm: under
HKEY_CURRENT_USER\Software\Classes\vdrm. The setup removes that entry too.


LICENCE
AGPL-3.0-or-later. See the folder licenses. The source is in
vouy-dream-source.tar.gz, beside this package.
