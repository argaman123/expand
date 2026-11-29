<div align="center">

<img src="docs/images/icon.png" width="96" alt="Expand icon">

# Expand

![Windows 10 | 11](https://img.shields.io/badge/Windows-10%20%7C%2011-4A66D6)
![macOS 14+](https://img.shields.io/badge/macOS-14%2B-2B2B33)
![Release](https://img.shields.io/github/v/release/argaman123/expand?color=4A66D6&label=release)
![Rust](https://img.shields.io/badge/Rust-Tauri%202-2B2B33)
![License](https://img.shields.io/badge/license-GPL--3.0-2B2B33)

**Expand your laptop onto your desktop's monitors. One mouse, one keyboard, all your screens.**

<a href="../../releases/latest"><img src="https://img.shields.io/badge/Download-4A66D6?style=for-the-badge" alt="Download"></a>

<img src="docs/images/1.3.2/expand.jpg" width="760" alt="Expand on the desktop: two monitors and a laptop on one desk, the laptop's extended display on monitor 2">

</div>

## Features

- **One mouse, one keyboard.** Slide off your monitor onto the laptop and back, right where it sits on your desk.
- **Extended display.** Your laptop gets another screen on any of your monitors, in a window or full screen.
- **Mirror.** The laptop's own screen, on your monitor.
- **One clipboard.** Copy on one device, paste on the other. Text, images, files.
- **Drag and drop.** Drop files on the laptop's screen and they land on the laptop.
- **One set of speakers.** The laptop plays through your desktop.
- **Your shortcuts.** Ctrl works as ⌘, and your keyboard language comes with you.
- **No cables.** Same network, and your devices find each other.

## Get started

1. Install Expand on both devices.
2. On the laptop, click **Add device**.
3. On the desktop, type the code. Done.

Desktop on Windows 10 or 11, laptop on macOS 14 or later with Apple Silicon.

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

- **The display** is a virtual display on the laptop, streamed with [Sunshine](https://github.com/LizardByte/Sunshine) and [Moonlight](https://github.com/moonlight-stream/moonlight-qt). The installers set both up.
- **Mouse and keyboard** capture and replay come from [Lan Mouse](https://github.com/feschber/lan-mouse).
- **Pairing** uses a 6-digit code, and everything between the devices is encrypted.

</details>

## License

Free software under the [GNU General Public License v3.0](LICENSE). See [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) for the projects it builds on.
