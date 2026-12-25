VOUY ENGINE IN DREAM FOR WINDOWS, 64-BIT INTEL OR AMD (version @VERSION@)

This is a trial, not an official release. It holds only the engine of Vouy,
written in the Dream language. There is no window and no terminal interface.
For the app take Vouy-Dream-windows-x86_64.zip.

It was made on Linux and checked in Wine, a program that imitates Windows. An
earlier version ran on one real Windows 11 computer, inside the app. Signing in
to Grok worked, but saving a chat failed. That was repaired since, but the
repair was not yet tried on real Windows.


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
  certutil -hashfile vouy-dream-engine-windows-x86_64.zip SHA256
The sum shows that the file arrived whole. It does not prove who made it.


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
- Git for Windows, if you want to use git.
Commands run in PowerShell 7 if it is installed, else in Windows PowerShell.


LIMITS
- Interactive terminal sessions of the agent were not tried at all.
- Commands cannot call tools of MCP servers from a script. The model itself can.
- Hooks run in PowerShell. Hooks written for a Unix shell do not work.
- Signing in with Google needs a secret that only the real release has.
- Real model providers were not called in the checks.
- KNOWN_DIFFERENCES.md in the source lists the known differences from the original.


REMOVE
Delete the unpacked folder and %LOCALAPPDATA%\Vouy Dream data.


LICENCE
AGPL-3.0-or-later. See the folder licenses. The source is in
vouy-dream-source.tar.gz, beside this package.
