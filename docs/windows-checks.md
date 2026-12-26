# Windows checks and memory benchmarks

## Windows

Build from the repository root with Rust MSVC and Zig 0.17.1 on PATH. The following PowerShell commands reuse the root target folder.

```powershell
$env:CARGO_TARGET_DIR = "$PWD\target"
$env:CARGO_PROFILE_DEV_DEBUG = "0"
cargo build --locked --manifest-path app/Cargo.toml
cargo test --locked --manifest-path app/Cargo.toml
python scripts/test_windows_mcp.py target/debug/vouy-app.exe
```

The MCP check creates disposable profiles, registers a loopback server, discovers a tool, removes the server and confirms rejection of a publicly readable profile. It uses no third-party accounts. External connectors still need an authorized browser login and a real tool call for verification.

In Appearance, choose a wallpaper and set its visibility to 100% to remove the tint. Glass applies a transparent gradient to the chat input. On Windows the optional 160 ms streaming speech pack downloads separately. The interval is a chunk size, not a guarantee of latency or recognition accuracy.

In Providers, install and authenticate the desired CLI and choose Use models. For a custom ACP stdio program, set VOUY_ACP_BIN to its absolute executable path before launching Vouy. Some agents expose their catalogs only after the first session. Use the default model for that session.

For visual verification, check the pet, input bubble and listening pill at 100%, 125% and 150% scaling. Move them across displays and expand and collapse multi-line input. Check that the corners stay transparent and the top left of the main window retains the sidebar toggle.

## Measurements

The backdrop test checks the decoded frame size and retention rule across all animation steps. One theme uses 7,526,400 RGBA bytes for twelve frames, 2,508,800 for four, or 627,200 for a still. These counts exclude GPU copies, in-flight work and other process allocations.

A local Windows PowerShell helper check against c3c5991 made 100 read-only mouse position queries after startup. Warm median round-trip time was 1.642 ms before and 1.487 ms after. The original helper failed to exit within two seconds of closing stdin. The modified one exited within that window. One run under load cannot establish an app-wide speedup.

## ADEBench agent memory

The [ADEBench suite](https://github.com/adecubed/adebench/tree/02784f2b66ee4b1632850fd0142fa6c64c5ccaac) exercises memory retrieval, updates, time and abstention. The local adapter uses a fresh in-memory SQLite database, the real memory tool and synthetic data. It passes explicit dates and entity/attribute metadata as tags and returns the tool text unchanged. No model, persistent profile or remote service participates. The adapter imports fixtures directly, bypassing the conversational consent step. This measures memory alone.

| Set | Retrieval | Updates | Time | Abstention | Total | Passed / failed / skipped |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| Quick | 18.8 | 10 | 8 | 10 | 46.8 / 55 | 17 / 3 / 1 |
| Public2 | 25 | 10 | 8 | 10 | 53 / 55 | 43 / 1 / 1 |

Both sets were used during development. Neither is a held-out result. The 45 points outside Core were excluded. Some facts lack event dates. Quick also reported a stale version and expected a phone number absent from the imported world. Both runs skipped machine-signed episodes and warned about unavailable update traces.

To reproduce, build the tests above, set ADE_ROOT to the checked-out ADEBench directory at the linked commit and run from Vouy's root. Use the test executable path printed by Cargo if the target layout differs.

```powershell
$env:PYTHONPATH = "$PWD\scripts"
$env:PYTHONUTF8 = "1"
$env:VOUY_MEMORY_TEST_EXE = (Get-ChildItem target/debug/build/vouy-app*/*/out/vouy_app-*.exe | Sort-Object LastWriteTime -Descending | Select-Object -First 1).FullName
& $env:VOUY_MEMORY_TEST_EXE --exact backdrop::backdrop_frame_budget --nocapture
Push-Location $env:ADE_ROOT
try {
    foreach ($set in "quick","public2") {
        $env:ADEBENCH_SET = "sets/$set"
        python -m adebench --adapter vouy_ade:Vouy --sections door updates time abstention --cases "sets/$set/cases" --history "$env:TEMP\vouy-results-$set" --no-sandbox-test
    }
} finally {
    Pop-Location
}
```
