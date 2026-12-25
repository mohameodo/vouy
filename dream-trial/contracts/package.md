# package

Scripts in `package/` make the files that people can start. Each takes ENGINE_SOURCE and OUTPUT_FOLDER.

- `notices.sh ENGINE_SOURCE FOLDER [app|engine]` copies the licence texts and writes NOTICES.txt. Every package uses it, `app` for one with the released app inside, `engine` for the engine alone.
- `build_all.sh ENGINE_SOURCE OUTPUT_FOLDER` runs every `linux.sh`, `macos.sh` and `windows.sh` that is there, checks versions and writes SHA256SUMS. A script leaves only finished packages in OUTPUT_FOLDER.

Facts about the released app 0.1.41 that every package with the app must handle:
- The app looks for a new release when it starts, and "Update" replaces the whole app with the released one. Set `VOUY_SITE=http://127.0.0.1:9` for the app: it is used for nothing else, and the check then fails quietly.
- The app writes the path of `provider-key` into settings.json. That path must still exist after a restart. It is `APPIMAGE` when set, otherwise the app program itself.
- Background Tides use the service name of a real Vouy on the same computer. Switching them off in the trial would switch off the real ones.

Inside the AppImage:
- `AppRun` with no words starts the app, with words it is the command line. The launcher closes all open files when it starts the engine or the app. The AppImage runtime sees that as the end and unmounts, so `AppRun` starts the app itself, and stays as the parent for commands.
- `APPIMAGE` points to `.vouy-dream-start/vouy` in the data folder. This path stays right when the mount changes, and it uses the open mount when there is one, so a key is there in some milliseconds.
