# Handoff: Vouy engine rewritten in Dream

You are taking over a trial that another agent built. Read this whole file first, then `dream-trial/README.md`, `dream-trial/ARCHITECTURE.md` and `dream-trial/KNOWN_DIFFERENCES.md`.

## What the user wants
- The engine of Vouy (Zig, `src/`) written again in Dream (https://github.com/zeronsh/dream), in a new branch, without affecting existing work. The desktop app (Rust, `app/`) keeps its look.
- Problems found in Dream may be fixed in a clone of Dream, in its own branch.
- Windows problems fixed, and idle memory of 15 to 20 MB, 10 if possible.

The user paused the work on 2026-12-25 and asked for this handoff. Ask what to do next before you start large work.

## Rules that stay in force
- Change only `dream-trial/`. Treat `src/`, `app/` and everything else as read only.
- Work on the branch `new-coding-language-rewrite`. No pull request unless the user asks. Never push to zeronsh/dream.
- Run engines only with a throwaway HOME, never on a real `~/.vouy`. Use local fake model providers, no real ones.
- No comments in source. Texts that people read are plain and short, without em dashes.

## Where the code is
- This archive holds the whole repository at commit c8f25c3, plus `vouy-dream-rewrite.bundle` with the history of the branch.
- The branch is NOT on GitHub: every push ended with 403 (the Claude GitHub App had no access).
- The bundle builds on main at 2caed6b (0.1.41). To restore it in a clone of mohameodo/vouy:

      git fetch /path/to/vouy-dream-rewrite.bundle new-coding-language-rewrite:new-coding-language-rewrite
      git switch new-coding-language-rewrite

## Build and test
Compiler: Dream 0.2.0 at commit 5a583d473f0dc93c167b1ae52fedc59336807246, built with `cargo build --release -p dream`. Use it unmodified. Linux with a processor that has AVX2.

    cd dream-trial
    DREAM=/path/to/dream ./build.sh
    $DREAM test src/main.dream
    python3 conformance/run.py --jobs 2 out/vouy-dream

Add `--interop /path/to/original/vouy` (release 0.1.41) to hand chats between both engines.

Windows engine under Wine 9 with the file rules of NTFS (needs mingw-w64, see `conformance/windows/README.md`):

    $DREAM build --target=x86_64-windows -o engine.exe src/main.dream
    sh conformance/windows/build.sh engine.exe /tmp/strict
    python3 conformance/run.py /tmp/strict/engine.py --windows

Packages (needs nsis, gcc-mingw-w64-x86-64-posix, libz-mingw-w64, squashfs-tools; the released app files of v0.1.41 are fetched from GitHub or taken from PACKAGE_CACHE):

    DREAM=/path/to/dream VOUY_SOURCE=/path/to/vouy bash package/build_all.sh "$PWD" /path/to/out

Run `build_all.sh` with bash, not sh. The source folder must not contain a built `engine` file.

## State on 2026-12-25 07:13 UTC
Checked on the released files:
- Linux x86_64: 1018 unit tests and 675 scenarios passed, none skipped. The AppImage was clicked through in a virtual display.
- Windows engine from the setup, under Wine with strict rules and a simulated virus scanner: core, app, config and session groups, 105 passed, 20 cannot run there.
- The engine builds byte for byte the same from this archive as the tested one (Linux x86_64).

Real Windows 11: only the 06:00 package ran, on the user's PC. The window and the Grok sign-in worked, the first prompt failed with "Session could not be saved: permission denied". Cause: Windows refuses to move a folder with an open file in it. It is repaired (`src/session/store.dream`, `src/windows/patience.dream`). The user has not yet reported on the new setup.

Memory on Linux (engine): about 5 MB with a chat open, 7 MB after the first answer, 9 MB after 300 steps. The original: 8, 12 and 17 MB. On Windows not measured. The app window uses about 220 MB on Linux without a graphics card; 80 to 150 MB on Windows is an estimate only.

## Open work, most useful first
1. Get the user's result from real Windows: does a chat save and reopen, and what does Task Manager show for `vouy-app.exe` and `vouy-dream.exe`.
2. Try on real Windows: commands in PowerShell, typing into a running terminal command (failed in Wine, cause unknown), scheduled Tides, notifications, links that lead out of a project folder, deleting a chat.
3. App memory: `dream-trial/dream-patches-app/memory.patch` saves about 20 MB on Linux and needs a new app build. `data-folder.patch` beside it gives the app a separate data folder. Neither is applied. A Windows cross build of the app was looked at and not proven: it needs a newer Rust than 1.97 and fxc.exe or ready shaders.
4. Not built: `vouy mod`, `slack`, `teams`, `acp --log-file` and the `--control-` flags, `vouy usage` for gateway, Codex and Grok. Google sign-in needs a secret of the release.
5. Slower than the original: the first prompt after opening a very old chat. Very large chats (287 MB log) used about twice the memory when last measured.
6. web_fetch ends with CertificateNotTrusted behind a proxy that intercepts https, where the original works.
7. Some secrets in commands still show on the card (PowerShell header tables, `sshpass -p`, `docker login -p`, database URLs). The original shows them too.
8. Some installs run without review in auto mode, as in the original (plain `npm install NAME`, `npm run NAME`).
9. Small: the starter says Windows 1703, the setup and README say 1903. A silent uninstall with the app open reports 0 and does nothing.
10. `src/core/memory.dream` reads the inner layout of the allocator of this compiler version. Check it before any compiler update.
11. Nothing ran on a real Mac. Nothing is signed.

Warning for test scripts: a probe that compares commands in auto mode on both engines really ran package installs on the test machine. Use stand-in programs on PATH.

## A security problem in the ORIGINAL Vouy
Found by reading the code, not fixed, nothing in the original was changed. In Auto mode, harmless looking commands such as `git status` and `git fetch` can run programs that the settings or hooks of a repository name, without a question. See `src/core/shell_command/command_effect.zig` (about lines 230 to 242) and `src/core/agent/runtime/tool_admission.zig` or `src/core/tooling/tool_admission.zig` (about line 1690). The Dream engine asks in these cases; its checks and the scenarios in `conformance/scenarios/zz_guard.py` show the ways around a simple repair. Raise this with the user early.

## Fixes for Dream
`dream-compiler-fixes/all-fixes.diff` is the exact state of all fixes on commit 5a583d4 (`git apply all-fixes.diff`). Use it. `series/` holds the same work as single patches for reading; applied in order it differs from the fixed branch in one file, because a merge is not part of it. The `uncommitted-*.diff` files are leftovers of the clone that were never committed or checked; review them before use. The engine does not need any of these fixes. The licence of Dream is MIT.
