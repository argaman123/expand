<div align="center">

<img src="docs/images/icon.png" width="96" alt="Expand icon">

# Expand

**Your Mac and your Windows PC. One mouse, one keyboard, all your screens.**

<a href="../../releases/latest"><img src="https://img.shields.io/badge/Download_for_Windows-4A66D6?style=for-the-badge&logo=windows&logoColor=white" alt="Download for Windows"></a>
<a href="../../releases/latest"><img src="https://img.shields.io/badge/Download_for_Mac-2B2B33?style=for-the-badge&logo=apple&logoColor=white" alt="Download for Mac"></a>

<img src="docs/images/1.3.2/expand.jpg" width="760" alt="Expand on the PC: two monitors and a MacBook on one desk, the Mac's display on monitor 2">

</div>

- **One mouse, one keyboard.** Slide from your PC to your Mac and back.
- **A big screen for your Mac.** Any monitor, in a window or full screen.
- **Mirror.** The Mac's own screen on yours.
- **One clipboard.** Text, images, files.
- **One set of speakers.** The Mac plays through the PC.
- **No cables.** Same network, and they find each other.

## Get started

1. Install Expand on your PC and your Mac.
2. On the Mac, click **Add device**.
3. On the PC, type the code. Done.

Windows 10 or 11, and a Mac with Apple Silicon on macOS 14 or later.

<details>
<summary><b>Build from source</b></summary>

You need Rust and Node.js, and on the Mac Xcode's command line tools.

```powershell
cd app; npm install; cd ..
./scripts/build-windows.ps1      # Windows installer
```

```bash
cd app && npm install && cd ..
bash scripts/make-dmg.sh         # Mac app and DMG
```

Tests: `cargo test --workspace`, and `npm test` in `app/`.

</details>

<details>
<summary><b>How it works</b></summary>

Both apps are [Tauri](https://tauri.app) and Rust, with [Fluent UI](https://react.fluentui.dev) on Windows and SwiftUI on the Mac.

- **The display** is a virtual display on the Mac, streamed with [Sunshine](https://github.com/LizardByte/Sunshine) and [Moonlight](https://github.com/moonlight-stream/moonlight-qt). The installers set both up.
- **Mouse and keyboard** capture and replay come from [Lan Mouse](https://github.com/feschber/lan-mouse).
- **Pairing** uses a 6-digit code, and everything between the computers is encrypted.

</details>

## License

Free software under the [GNU General Public License v3.0](LICENSE). See [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) for the projects it builds on.
