# Vouy Dream packages

These packages are a trial. They run the released Vouy app 0.1.41 with a new engine. The app is unchanged, except for a few names and folders in the Windows package. The engine is the part that talks to the model and runs the tools. It is written in the Dream language.

This is not an official release. Use it with a copy of a project, and change the mode below the text field from Auto to Ask.

## The files
| File | For | What is in it |
|---|---|---|
| `Vouy-Dream-x86_64.AppImage` | Linux on Intel or AMD | app and new engine, one file to start |
| `vouy-dream-engine-linux-x86_64.tar.gz` | Linux on Intel or AMD | the new engine alone, for a terminal or an editor |
| `vouy-dream-engine-linux-aarch64.tar.gz` | Linux on ARM | the new engine alone |
| `Vouy-Dream-macos-arm64.zip` | Mac with an Apple chip | new engine and a start file for the Vouy app that you have installed |
| `vouy-dream-engine-macos-arm64.tar.gz` | Mac with an Apple chip | the new engine alone |
| `VouyDreamSetup.exe` | Windows on Intel or AMD | setup with app and new engine, stands beside a real Vouy |
| `Vouy-Dream-windows-x86_64.zip` | Windows on Intel or AMD | the same without a setup |
| `vouy-dream-engine-windows-x86_64.zip` | Windows on Intel or AMD | the new engine alone |
| `vouy-dream-source.tar.gz` | everyone | the source of the engine and of these packages |
| `SHA256SUMS` | everyone | check sums |

This page explains the Linux files. The packages for macOS and Windows have their own README inside. Read it first: it says what the system will warn about and where your data goes, and these packages were not tried on a real Mac. On real Windows only an earlier version ran, on one computer with Windows 11.

Check a download, in its folder:

    sha256sum --ignore-missing -c SHA256SUMS

The files have no signature. The sums show that a file arrived whole. They do not prove who made it.

## Linux: start the app
    chmod +x Vouy-Dream-x86_64.AppImage
    ./Vouy-Dream-x86_64.AppImage

In a file manager, open the properties of the file, allow it to run, and then open it. Linux shows no warning about a missing signature, but some file managers ask whether you trust the file.

The app starts empty. Add a provider under Settings, Providers.

If it says that it cannot mount the AppImage, FUSE is missing. Install the package `fuse3`, or start it like this:

    APPIMAGE_EXTRACT_AND_RUN=1 ./Vouy-Dream-x86_64.AppImage

That unpacks the app into a folder `appimage_extracted_...` in `/tmp`, which you can delete later.

## Linux: where your data is
Chats, settings and keys are in `~/.local/share/vouy-dream`. The trial does not read or change `~/.vouy`, the folder of your real Vouy, and both can be installed at once. To choose another folder:

    VOUY_DREAM_HOME=/path/to/folder ./Vouy-Dream-x86_64.AppImage

Keys are saved in a file in that folder that only you can read, not in a keyring.

For the app and for commands of the agent, this folder is the home folder. So:
- Your git name and settings are read from your own git settings. Changes with `git config --global` stay in the trial.
- Other programs that keep settings in the home folder start without them, for example `gh`, `npm` or `rustup`.
- `~` in a command means the folder of the trial.
- The folder protects your Vouy data, not your computer. Commands of the agent run as you and can reach all your files.

## Linux: remove
Close the app. Delete the AppImage and the folder `~/.local/share/vouy-dream`. Nothing else is installed.

## Limits
- The processor needs AVX2, which most have since 2013. The app says so if it is missing.
- There is no AppImage for ARM, because the release has no app for it. The ARM engine was tried only in an emulator, not on real hardware.
- The trial does not update itself. "Check for updates" in the settings fails on purpose, because an update would put the original engine back.
- Tides run while the app is open. Running them in the background is switched off in the trial, because it would use the same system service as your real Vouy.
- There is no terminal interface. The engine alone answers `ask`, `acp` and the commands in `--help`.
- Signing in with Google needs a secret that only the real release has.
- All checks used a made-up model provider on the same computer. Real providers were not called.
- KNOWN_DIFFERENCES.md in the source lists the known differences from the original engine.

## Build the packages
On Linux with Python 3, curl, `squashfs-tools`, `nsis`, `gcc-mingw-w64-x86-64` and the Dream compiler (version 0.2.0, commit 5a583d4):

    DREAM=/path/to/dream package/build_all.sh ENGINE_SOURCE OUTPUT_FOLDER

`ENGINE_SOURCE` is the folder `dream-trial`. Add `linux`, `macos` or `windows` to build only these. `package/setup.sh ENGINE_SOURCE OUTPUT_FOLDER` makes only the Windows setup and the zip file with the same content. If the source stands alone, set `VOUY_SOURCE` to a folder of the Vouy repository, for the icon and the licences. The script downloads the released app and compares it with a fixed check sum. It checks the version that each Linux program prints; for ARM it needs `qemu-user-static`. It ends with an error if a package failed, and still keeps the others.

## Licence
Vouy is AGPL-3.0-or-later. Dream is under the MIT licence. All licence texts are in the packages: in `usr/share/doc/vouy` of the AppImage (`--appimage-extract` unpacks it) and in `licenses` of the archives.
