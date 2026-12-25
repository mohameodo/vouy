# Vouy engine in Dream, version @VERSION@, Linux @TARGET@

This is a trial. It holds only the engine of Vouy, written in the Dream language. There is no window and no terminal interface. If you want the app, take `Vouy-Dream-x86_64.AppImage`.

## Start
The program is one file and needs no other libraries.

    ./vouy-dream --version
    ./vouy-dream --help
    ./vouy-dream ask -- "What is in this folder?"
    ./vouy-dream acp

`acp` speaks the Agent Client Protocol over stdin and stdout, for an editor or another app.

## Your data
Unlike the app package, this program uses `.vouy` in your home folder, the same folder as a real Vouy. Give the trial a folder of its own:

    mkdir -p ~/vouy-dream-data
    HOME=~/vouy-dream-data ./vouy-dream ask -- "What is in this folder?"

Commands that the model starts run as you. The folder protects your Vouy data, not your computer.

## Needs
- x86_64: a processor with AVX2, which most have since 2013.
- aarch64: any 64-bit ARM processor. It was tried only in an emulator (qemu), not on real hardware.

## Remove
Delete the program and the data folder.

## Licence
AGPL-3.0-or-later. See the folder `licenses`. The source is in `vouy-dream-source.tar.gz`.
