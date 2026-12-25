# Vouy Dream for Macs with an Apple chip, engine version @VERSION@

This is a trial, not an official release. It starts the Vouy app that you have installed with a new engine, written in the Dream language. The engine is the part that talks to the model and runs the tools.

**Nobody has started this package on a Mac yet.** It was built on Linux. The form of the programs and their seals were checked there, but not a single run on macOS. Expect that something may not work.

## You need
- A Mac with an Apple chip (M1 or newer). Dream has no compiler for Intel Macs.
- macOS 14.4 or newer. The Vouy app alone also runs on macOS 12, but the engine does not.
- The app Vouy 0.1.41, in Applications, in Applications of your home folder, or beside `Start Vouy Dream.command`. Get `Vouy.dmg` from https://github.com/mohameodo/vouy/releases/tag/v0.1.41. The trial does not change the app. That app has no developer signature either, so macOS warns about it in the same way when you install it.

## Start
1. Quit Vouy if it is open.
2. Compare the check sum. Open Terminal, type `shasum -a 256 `, drag the zip file into the window and press Return. The result must be the one in `SHA256SUMS`.
3. Unpack the zip file and open `Start Vouy Dream.command`.
4. Leave the Terminal window open. Closing it ends the app.

The app starts empty. Add a provider under Settings, Providers.

## The warning of macOS
There is no developer signature. After a download macOS says that it could not check `Start Vouy Dream.command` for malware, and does not open it. The same can happen for the two programs `vouy` and `vouy-dream` in the folder `bin`. This is expected. Go on only if the check sum was right and you trust where you got the file.

- For each file: click Done, open System Settings, Privacy & Security, scroll down and choose Open Anyway. Then start again. Up to three files ask.
- Or take the download mark from this one folder. In Terminal type `xattr -dr com.apple.quarantine `, with a space at the end, drag the unpacked folder into the window and press Return. Nothing else on your Mac changes.

Do not switch off Gatekeeper or other protection of your Mac for this.

The app itself is started from Terminal here. So macOS may ask again for the microphone, the screen or folders such as Documents, and may name Terminal in the question.

## Your data
Chats, settings and keys are in `vouy-dream-data` in your home folder. The trial does not read or change `.vouy`, the folder of your real Vouy, and keys are not put in the Keychain. They are saved in a file in the data folder that only you can read. For another folder, start it in Terminal, with the path of a new folder:

    VOUY_DREAM_HOME=/path/to/folder "./Start Vouy Dream.command"

For the app and for commands of the agent, this folder is the home folder. So:
- Your git name and settings are read from your own git settings.
- Your `.zshrc` and the settings of other programs, such as `gh` or `npm`, are not used.
- `~` in a command means the data folder.
- The folder protects your Vouy data, not your computer. Commands of the agent run as you and can reach your files. Use a copy of a project, and keep the mode on Ask.

macOS itself may keep a few window settings of the app in your real Library folder, as it does for the real Vouy.

## Limits
- The app does not update itself in the trial. "Check for updates" fails on purpose, because an update would replace your installed app.
- Tides run while the app is open. Running them in the background is switched off, because it would use the same system service as your real Vouy.
- Certificates that you or your company added to the Keychain are not used. Set `SSL_CERT_FILE` to a file with them if a connection needs them.
- Names are looked up with the main DNS server of your Mac. Names that only a VPN knows may not be found.
- Sign-ins of a real Vouy are not taken over.
- Real model providers were not called in any check of this engine.

## Remove
Quit the app. Delete this folder and the folder `vouy-dream-data`. Nothing else is installed.

## Licence
AGPL-3.0-or-later. See the folder `licenses`. The source is in `vouy-dream-source.tar.gz`, given out beside this package.
