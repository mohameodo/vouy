# Vouy engine in Dream

This folder is a trial. It holds the engine of Vouy written again in [Dream](https://github.com/zeronsh/dream), next to the original engine in Zig (`../src`) and the desktop app in Rust (`../app`). Nothing outside this folder is changed, and no release uses it. Licence: AGPL-3.0-or-later.

The desktop app 0.1.41 runs with this engine without any change to the app. It starts the program that `VOUY_BIN` names.

## What is here
- `src/` is the engine. [ARCHITECTURE.md](ARCHITECTURE.md) explains it, and `contracts/` has a page for each module.
- `launcher/` is a small program that stands between the app and the engine.
- `conformance/` plays the same scenarios against this engine or the original one.
- `package/` makes the files that people can start, see [package/README.md](package/README.md).
- `dream-patches/` has fixes for the Dream compiler and library. The build does not need them.

## Build
You need the Dream compiler, version 0.2.0 at commit 5a583d4, on Linux.

    DREAM=/path/to/dream ./build.sh

This makes two programs: `out/vouy-dream` is the engine and `out/vouy` is the launcher.

## Try it with the app
Use a throwaway home folder. The trial writes to `.vouy` in the home folder, and your own chats and keys should not be there.

    launcher/try.sh /path/to/Vouy.AppImage

The script makes an empty home folder, prints its name and starts the app in it. To use the same folder again, give it as the second argument. In the app, add a provider under Settings, Providers. A model server on your own computer works too: put this in `.vouy/settings.json` of the throwaway folder.

    {
      "provider": "local",
      "models": {"local": "my-model"},
      "providers": {
        "local": {
          "protocol": "openai-chat-completions",
          "base_url": "http://127.0.0.1:8080/v1",
          "auth": {"type": "none"},
          "model_metadata": {"my-model": {"context_window": 100000, "supports_tool_use": true}}
        }
      }
    }

Things to know:
- Commands of the agent run as you. The throwaway home folder protects your Vouy data, not your computer. Open a copy of a project, and keep the mode on Ask.
- Do not turn on background Tides during a trial. That adds a service of your system.
- An AppImage needs FUSE. Without it, unpack the file with `Vouy.AppImage --appimage-extract` and give `squashfs-root/usr/bin/vouy` to the script.
- When you are done, close the app and delete the folder.

## Why there is a launcher
The app sends every engine command to `VOUY_BIN`. Some of these commands are answered by the app program itself, and the engine cannot know them.

| Command | Who starts it | With the engine alone |
|---|---|---|
| `tides serve`, `tides run` | the app, through `VOUY_BIN` | Tides are listed and saved, but none ever runs |
| `provider-key`, `copilot-token`, `kimi-token` | the engine, with the path in `settings.json`, which is the app | they work, because the app writes its own path there |
| `telegram` | the app, with its own path | works |
| `telegram-send`, `import`, `memory`, `remote-serve`, `login openrouter`, no command | a person in a terminal | not known |

The launcher gives all of these to the app and everything else to the engine: `acp`, `ask`, `session`, `mcp`, `hook`, `config`, `login` and the other `tides` commands. It replaces itself with the chosen program, so there is no extra process. A Tide that the app runs starts its chat through the launcher again, and so with this engine.

It looks for the engine in `VOUY_ENGINE`, then for `vouy-dream` beside itself. It looks for the app in `VOUY_APP`, then for `vouy-app` beside itself, then in `APPIMAGE`.

## Check
    conformance/run.py --jobs 3 out/vouy-dream
    launcher/check.py out/vouy out/vouy-dream /path/to/vouy

The second command needs the unpacked app program. It checks that keys come from the app, that a Tide runs, and that a run ends when the app is gone.

## What is missing
- There is no terminal interface. Without a command, the launcher opens the app.
- `vouy mod`, `vouy slack` and `vouy teams` are not there. They say so.
- The output of a command that you stop is saved, and the model can read it. The card of that command is not shown again when the chat is opened later, as in the Zig engine.
- Dream has no compiler target for Macs with Intel processors.
- Windows is tried in Wine. An earlier version ran on one computer with Windows 11: the window and signing in to Grok worked, saving a chat failed and was repaired since. Interactive terminal sessions were not tried there. See `package/windows/README.txt`.
- Real providers were not called. All checks use a made-up provider on the same computer.
- The Google sign-in needs a client secret that comes from the release build.
- [KNOWN_DIFFERENCES.md](KNOWN_DIFFERENCES.md) lists the known differences, and `contracts/REQUESTS.md` the open points between modules.
