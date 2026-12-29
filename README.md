# Fire Remote

Use an Amazon Fire TV Bluetooth remote as a programmable remote for a Windows 11 PC.

![The set-up window](assets/window.png)

Work in progress. Tested with one remote so far: VID 0171, PID 042F (Fire TV Stick 4K, 2nd gen).

| Folder | What it is |
| --- | --- |
| `src/` | The app, in Rust (version 2) |
| `driver/` | A small user-mode driver. Windows rejects this remote's report map because of one byte. The driver corrects it and passes button presses to the app. |
| `tools/` | `install-app.ps1` installs or updates the app. `ui-check.ps1` tests the window on a paused copy. |
| `legacy/` | The first version of the app, in C#. `driver/install.ps1` still expects this one. |

## Build and test

```sh
cargo test
cargo build --release
powershell -File tools/ui-check.ps1 -Exe target/release/fire-remote.exe
```

If the linker says it cannot open an output file, the folder path is too long for Windows. Set `CARGO_TARGET_DIR` to a short folder.
