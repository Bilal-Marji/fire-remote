# Fire Remote

Got an old Fire TV Stick in a drawer? Its Bluetooth remote can control your Windows PC. Fire Remote lets you choose what each button does: volume, play/pause, shortcuts, mouse clicks, or opening a website, file or app.

![Fire Remote's window, with a picture of the remote and an action for each button](assets/window.png)

**This is an unofficial project. It is not affiliated with, or endorsed by, Amazon.** Fire TV and Alexa are trademarks of Amazon.

## Small and quiet

Fire Remote is written in Rust and talks to Windows directly. There is no browser engine, no .NET and no background service.

| | Measured on the test PC |
| --- | --- |
| Memory in the tray | about 2.5 to 3 MB (private memory) |
| Memory with the window open | about 3 MB |
| CPU while idle | 0 ms over 20 seconds |
| App size | 450 KB |
| Download | 371 KB, driver and installer included |

An earlier version of the app, in C#, used about 35 MB for the same job.

How it stays small:

- **It sleeps until Windows reports a button press.** Nothing checks the remote on a schedule. A timer runs only while you hold a button that repeats, such as volume or an arrow.
- **The window exists only while it's open.** Closing it frees the drawing code's resources, and only the tray part stays.
- **It draws its own window** with Windows' built-in graphics, instead of shipping a UI framework.
- **It has few dependencies:** `windows-sys` and `windows` for calling Windows, `serde_json` for the settings file, and a Rust copy of the Opus decoder for the remote's microphone, which only runs while you talk.

## Before you install

- **It has been tested on one remote and one PC**: the remote from a Fire TV Stick 4K (2nd gen), on 64-bit Windows 11. The remote's Bluetooth ID must be **VID 0171, PID 042F**. Setup ignores other remotes.
- **This is an early release.** Installing from the public download, updating and uninstalling have all been tested, but only on that one PC.
- **It installs a driver.** Windows needs that driver to be signed, and this project has no paid certificate. So setup makes a certificate on your PC, adds it to your PC's trusted lists, signs the driver, then destroys the signing key.
- **It leaves Secure Boot alone** and does not use Windows' test mode.
- **The Alexa button doesn't start Alexa.** By default it starts Windows voice typing. That uses your PC's microphone, unless you set up the remote's own (see below).

If you'd rather not trust a certificate made this way, don't install it.

## Install

1. Get `FireRemote-<version>.zip` from the [Releases page](https://github.com/Bilal-Marji/fire-remote/releases) and unzip all of it.
2. Double-click **Install.cmd**. It lists what it will change and asks before doing anything.
3. If the remote isn't paired yet, setup opens Bluetooth settings. Choose **Add device > Bluetooth**, then hold **Home** on the remote until it shows up.

Windows may warn you about the download, because the files aren't signed by a known publisher.

To update, run the new version's Install.cmd. Your button layout is kept.

## Use

- Click a button in the picture or the list, then pick an action.
- **Type your own** takes a shortcut, such as `ctrl+shift+t`, or `open` followed by a website, file or app, such as `open https://www.youtube.com`.
- **Mouse mode** turns the remote into a mouse. Press Channel / guide to switch it on or off, or set another button to **Mouse mode**. While it's on, the arrows move the pointer (hold one to go faster, or two to go diagonally), Center clicks, and Rewind and Fast forward scroll. The other buttons keep their usual jobs.
- To type in a search box, click it in mouse mode, then press Alexa for Windows voice typing. It uses Microsoft's online speech service. Press Alexa again to stop.
- Tap a volume button quickly to change the volume faster. Holding it doesn't work, because the remote reports volume and mute as released the moment you press them.
- Turn on **Test mode** to check the remote. Every button becomes Volume up, and your layout is kept.
- Your layout is saved as you change it, in `%APPDATA%\FireRemote\config.json`. It's a plain text file with one line per button, so you can back it up or copy it to another PC.
- Closing the window keeps the remote working. Fire Remote stays in the tray, where you can also pause it or exit.

The buttons, including volume, only work while Fire Remote is running. Turn on **Start with Windows** if you want that all the time.

![Test mode, with the buttons that work so far in green](assets/test-mode.png)

## Use the remote's own microphone (optional)

Windows can't use the remote's microphone directly. Fire Remote can pass its sound to a virtual microphone, which voice typing then listens to:

1. Install [VB-CABLE](https://vb-audio.com/Cable/), a free driver by VB-Audio. It isn't part of Fire Remote.
2. VB-CABLE may make itself your default speaker, so your sound goes quiet. If it does, choose your own speakers again in **Settings > System > Sound**.
3. Set a button to **Voice typing**. Alexa has it by default.

Press the button, talk into the remote, and press it again to stop. The remote's microphone is on only while you talk, and Fire Remote doesn't save the sound. It makes the virtual microphone the default while you talk, then puts your own back. Without VB-CABLE, voice typing uses your PC's microphone.

## Uninstall

Go to **Settings > Apps > Installed apps > Fire Remote > Uninstall**. This removes the app, the driver and the certificate. Your layout stays in `%APPDATA%\FireRemote`; delete that folder if you don't want it.

## How it works

The remote describes its buttons to the PC in a "report map". Windows rejects this remote's map with Code 10, because one entry is missing its usage. The driver in `driver/` sits on top of Windows' own Bluetooth driver and does two things:

1. It changes one byte, which marks the bad entry as constant. Windows then accepts the map. The change is made only if that exact faulty pattern is found, once.
2. It passes button presses to the app in the remote's own vendor report, which Windows ignores. That way a button does only what you chose.

The driver is written in Rust, on top of a small library made for this project, [`umdf-filter`](https://github.com/Bilal-Marji/umdf-filter). The library does the general work of a Windows filter driver and keeps the unsafe code in one file, so you can use it for other devices too. A copy is in `driver/umdf-filter`.

The driver runs in user mode, and it doesn't store or send anything. The app uses no network connection of its own.

| Folder | What's in it |
| --- | --- |
| `src/` | The app, in Rust |
| `driver/` | The driver, in Rust, and its tests. `umdf-filter` is the general part, `profiles` is what it knows about the remote. |
| `installer/` | Setup and uninstall scripts |
| `tools/` | `package.ps1` builds the download. `ui-check.ps1` tests the window on a paused copy of the app. |

## Build it yourself

For the app, you need Rust and the Windows SDK:

```powershell
cargo test
cargo build --release
powershell -File tools\ui-check.ps1 -Exe target\release\fire-remote.exe
```

For the driver, you also need the Visual Studio 2022 Build Tools, [LLVM](https://github.com/llvm/llvm-project/releases) and the Windows Driver Kit (NuGet package `Microsoft.Windows.WDK.x64`). Unpack the kit, run `driver\build.cmd <kit folder> <LLVM bin folder>`, then run `tools\package.ps1`.

If the linker says it can't open an output file, the folder path is too long for Windows. Set `CARGO_TARGET_DIR` to a short folder.

## Credit

[hackyday/firetv-remote-mapper](https://github.com/hackyday/firetv-remote-mapper) documents the button codes of a similar remote, which helped to work out this one. [fire-remote-client](https://github.com/justanotheruseer/fire-remote-client) and [remotio](https://github.com/todayporton/remotio) worked out how these remotes send their microphone's sound.

## License

[MIT](LICENSE). The Opus decoder has its own license, in [THIRD_PARTY.txt](THIRD_PARTY.txt).
