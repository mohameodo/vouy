VOUY DREAM FOR WINDOWS, 64-BIT INTEL OR AMD (engine @VERSION@)

This is a trial, not an official release. It holds the released Vouy app
0.1.41, unchanged, and a new engine. The engine is the part that talks to the
model and runs the tools. It is written in the Dream language.

It was made on Linux and tried only in Wine, a program that imitates Windows.
The engine and the start files work there. The app starts there and makes its
data folder, but Wine showed no window. Nobody tried this package on a real
Windows computer. Use a copy of a project, and change
the mode below the text field from Auto to Ask.


START
1. Unpack the whole zip file into a folder of your own.
2. Open "Start Vouy Dream.cmd".
Always use this file. If you open bin\vouy-app.exe itself, or click a
notification while the app is closed, the app uses the original engine that is
inside it.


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
safety. To check the zip file, compare this with the file SHA256SUMS:
  certutil -hashfile Vouy-Dream-windows-x86_64.zip SHA256
The sum shows that the file arrived whole. It does not prove who made it.


YOUR DATA
The released app always keeps its data in the folder .vouy of the Windows user
(%USERPROFILE%\.vouy). On Windows it has no setting for another folder. So this
package cannot give the app a data folder of its own beside a real Vouy.
"Start Vouy Dream.cmd" protects your real data like this:
- If the folder .vouy is there and does not come from the trial, it stops and
  changes nothing.
- If there is no such folder, it asks you first. Then it makes the folder and
  puts the file vouy-dream-trial.txt in it.
To try the app on a computer with a real Vouy, use another Windows user or
Windows Sandbox. Do not install the real Vouy for the same Windows user during
the trial: it would use the data of the trial.

Keys are saved in a file in that folder. The file has no extra lock. It is as
private as your user folder is.


THE ENGINE ALONE
vouy-dream.cmd starts only the engine, in a terminal or for an editor:
  vouy-dream.cmd --help
  vouy-dream.cmd ask -- "What is in this folder?"
  vouy-dream.cmd acp
It keeps its data in %LOCALAPPDATA%\Vouy Dream data and does not read or change
.vouy. To choose another folder, set VOUY_DREAM_HOME first. This folder is also
the home folder for git and for other programs that look at HOME, so your git
name is not known there. The folder protects your Vouy data, not your computer:
commands of the agent run as you and can reach all your files.


NEEDS
- Windows 10 (version 1903 or later) or 11, 64-bit, with a processor that has AVX2.
- The Microsoft Visual C++ Redistributable for x64, only for the app.
- Git for Windows, if you want to use git.
Commands run in PowerShell 7 if it is installed, else in Windows PowerShell.


LIMITS
- Interactive terminal sessions of the agent were not tried at all.
- "Check for updates" fails on purpose. An update would put the original engine
  back.
- Commands cannot call tools of MCP servers from a script. The model itself can.
- Hooks run in PowerShell. Hooks written for a Unix shell do not work.
- Signing in with Google needs a secret that only the real release has.
- Real model providers were not called in the checks.
- ARCHITECTURE.md in the source lists the known differences from the original.


REMOVE
In the app, switch off running Tides in the background if you switched it on.
Close the app. Delete the unpacked folder. Delete %USERPROFILE%\.vouy only if
the file vouy-dream-trial.txt is in it. Delete %LOCALAPPDATA%\Vouy Dream data.
After a notification, Windows also remembers this app for links that begin with
vouy: under HKEY_CURRENT_USER\Software\Classes\vouy. The real Vouy writes that
entry again when it needs it.


LICENCE
AGPL-3.0-or-later. See the folder licenses. The source is in
vouy-dream-source.tar.gz, beside this package.
