<div align="center">

<img src="docs/images/icon.png" width="96" alt="Expand icon">

# Expand

![Windows 10 | 11](https://img.shields.io/badge/Windows-10%20%7C%2011-4A66D6)
![macOS 14+](https://img.shields.io/badge/macOS-14%2B-2B2B33)
![Release](https://img.shields.io/github/v/release/argaman123/expand?color=4A66D6&label=release)
![Rust](https://img.shields.io/badge/Rust-Tauri%202-2B2B33)
![License](https://img.shields.io/badge/license-GPL--3.0-2B2B33)

**Expand your MacBook onto your Windows PC's monitors. One mouse, one keyboard, all your screens.**

<a href="../../releases/latest"><img src="https://img.shields.io/badge/Download-4A66D6?style=for-the-badge" alt="Download"></a>

<img src="docs/images/1.3.2/expand.jpg" width="760" alt="Expand on the Windows PC: two monitors and a MacBook on one desk, the Mac's extended display on monitor 2">

</div>

## Features

- **One mouse, one keyboard.** Slide off your monitor onto the Mac and back, right where it sits on your desk.
- **Extended display.** Your Mac gets a new screen on any of your monitors, in a window or full screen.
- **Mirror.** The Mac's own screen, on your monitor.
- **One clipboard.** Copy on one, paste on the other. Text, images, files.
- **Drag and drop.** Drop files on the Mac's screen and they land on the Mac.
- **One set of speakers.** The Mac plays through your PC.
- **Your shortcuts.** Ctrl works as ⌘, and your keyboard language comes with you.
- **No cables.** Same network, and they find each other.

## Two apps, one desk

| | Windows PC | Mac |
| --- | --- | --- |
| **Its part** | The desk: your monitors, mouse and keyboard | The laptop that joins it |
| **Download** | `Expand_<version>_x64-setup.exe` | `Expand_<version>_aarch64.dmg` |
| **Where it lives** | A window where you control everything | Quietly in the menu bar |

Both are on the [latest release](../../releases/latest).

## Get started

### 1. Install on the Windows PC

On the PC your monitors are connected to, run the `.exe`. It also installs [Moonlight](https://moonlight-stream.org) for the display, and keeps Expand up to date by itself.

### 2. Install on the Mac

Open the `.dmg`, drag Expand into Applications and open it. A short setup asks for three things, once:

- **Screen Recording**, so your PC can show the Mac's display.
- **Accessibility**, so your PC's mouse and keyboard can control the Mac.
- **Streaming engine.** Click **Install** to set up [Sunshine](https://app.lizardbyte.dev/Sunshine).

Expand then waits in the menu bar. If macOS says it can't check the developer the first time, open **System Settings › Privacy & Security** and click **Open Anyway**.

### 3. Pair them

With both on the same network, click Expand in the Mac's menu bar and choose **Add device** to get a 6-digit code. On the PC, choose **Find devices**, pick your Mac and type the code. From then on they connect by themselves.

### 4. Set up your desk

Drag the MacBook in the picture to where it really sits: left, right, or under a monitor. That's the edge your mouse crosses.

## Use it

Three tiles at the bottom of the window. Each one works on its own.

- **Mouse and keyboard** shares one mouse and keyboard. Push the pointer past the edge toward the Mac and you're on it. <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>Alt</kbd> <kbd>Win</kbd> brings it straight back.
- **Extended display** creates a new display for the Mac on one of your monitors. Set its resolution, frame rate and quality from the bar at the top.
- **Mirror** shows the Mac's current screen on one of your monitors.

<details>
<summary><b>Build from source</b></summary>

You need Rust and Node.js, and on macOS Xcode's command line tools.

```powershell
cd app; npm install; cd ..
./scripts/build-windows.ps1      # Windows installer
```

```bash
cd app && npm install && cd ..
bash scripts/make-dmg.sh         # macOS app and DMG
```

Tests: `cargo test --workspace`, and `npm test` in `app/`.

</details>

<details>
<summary><b>How it works</b></summary>

Both apps are [Tauri](https://tauri.app) and Rust, with [Fluent UI](https://react.fluentui.dev) on Windows and SwiftUI on macOS.

- **The display** is a virtual display on the Mac, streamed with [Sunshine](https://github.com/LizardByte/Sunshine) and [Moonlight](https://github.com/moonlight-stream/moonlight-qt).
- **Mouse and keyboard** capture and replay come from [Lan Mouse](https://github.com/feschber/lan-mouse).
- **Pairing** uses a 6-digit code, and everything between the computers is encrypted.

</details>

## License

Free software under the [GNU General Public License v3.0](LICENSE). See [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) for the projects it builds on.
