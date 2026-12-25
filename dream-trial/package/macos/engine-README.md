# Vouy engine in Dream, version @VERSION@, Macs with an Apple chip

This is a trial. It holds only the engine of Vouy, written in the Dream language. There is no window and no terminal interface. If you want the app, take `Vouy-Dream-macos-arm64.zip`.

**Nobody has started this program on a Mac yet.** It was built on Linux, and only its form and its seal were checked there.

It needs macOS 14.4 or newer and an Apple chip. It uses no other libraries.

## Start
    ./vouy-dream --version
    ./vouy-dream --help
    ./vouy-dream acp

`acp` speaks the Agent Client Protocol over stdin and stdout, for an editor or another app.

There is no developer signature. If you got the file with a browser, macOS stops it and says that it could not check it for malware. First compare the check sum with `shasum -a 256`. If it is right and you trust where you got the file, take the download mark from this one file:

    xattr -d com.apple.quarantine vouy-dream

Do not switch off Gatekeeper or other protection of your Mac for this.

## Your data
Unlike the app package, this program uses `.vouy` in your home folder, the same folder as a real Vouy. It does not use the Keychain, so it does not find keys that a real Vouy saved there. Give the trial a folder of its own:

    mkdir -p ~/vouy-dream-data
    HOME=~/vouy-dream-data ./vouy-dream ask -- "What is in this folder?"

Commands that the model starts run as you. The folder protects your Vouy data, not your computer.

## Remove
Delete the program and the data folder.

## Licence
AGPL-3.0-or-later. See the folder `licenses`. The source is in `vouy-dream-source.tar.gz`.
