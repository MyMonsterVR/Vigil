# Vigil

A task manager for Windows 10 and 11. It shows what your PC is doing, explains it in plain words, and closes apps that won't close.

![Overview](docs/images/overview.png)

## What it does
- **Processes** grouped into apps, background and Windows, with icons and helpers under the app they belong to.
- **Force quit** that asks the app first, then ends it, then uses the admin helper if Windows says no. Windows' own critical processes are refused.
- **Performance** for the CPU, memory and every disk, network adapter and graphics card on its own.
- **Sensors**: temperatures, power and fan speeds.
- **History**: go back and see what was using the PC earlier.
- **Rules**: get an alert, or limit an app's CPU use.
- **Startup**: turn startup apps on or off and see what they cost.
- **Task Manager replacement** (off by default): Ctrl+Shift+Esc opens Vigil. If Vigil can't start, the real one opens.

![Processes](docs/images/processes.png)
![Performance](docs/images/performance.png)

The screenshots use demo data.

## Install
Download the installer from [Releases](https://github.com/MyMonsterVR/Vigil/releases). Windows asks for admin rights once.

The installer puts Vigil in Program Files and starts `VigilHelper`, a Windows service that runs with full rights. Vigil uses it to close apps that need admin rights and to read details Windows only shows to administrators. It only accepts `vigil-app.exe` from its own folder, started by an administrator account.

The installer is not signed yet. SmartScreen will warn about it, and PCs with Smart App Control turned on may block it.

### What the helper means for security
Force quit works without a prompt because the helper trusts the installed Vigil when an administrator account runs it. The cost: malware already running under your account could misuse Vigil to close other programs, including ones running as admin, or to switch startup apps on or off. The helper has no command to run programs or write files, and it refuses processes Windows protects, such as Defender. If you don't want this trade, remove the helper with `vigil-helper.exe uninstall` from an admin terminal. Vigil works without it, with fewer details.

### CPU temperature
Windows can't read this on its own. Vigil can use [PawnIO](https://pawnio.eu/), a separate signed driver. This is off until you install PawnIO and turn it on under Sensors.

### Uninstall
Windows Settings > Apps > Vigil. This also removes the service and gives Task Manager back if Vigil replaced it. Settings and history stay in `%LOCALAPPDATA%\dk.rasmushk.vigil` until you delete that folder.

## Privacy
Vigil has no accounts, ads or usage tracking. History and settings stay on your PC.

This program will not transfer any information to other networked systems unless specifically requested by the user. What you can request:
- **VirusTotal check**: sends the file's SHA-256 fingerprint, never the file itself. With your own key saved in Settings, Vigil asks VirusTotal directly. Without one, the report opens in your browser. [VirusTotal's privacy policy](https://docs.virustotal.com/docs/privacy-policy) applies.
- **Links** to PawnIO and VirusTotal open in your browser.

Vigil's window is drawn by Microsoft Edge WebView2, a part of Windows. If it is missing, the installer downloads it from Microsoft. [Microsoft's privacy statement](https://privacy.microsoft.com/privacystatement) covers it.

## Code signing policy
Releases are not signed yet. When they are:
- Only installers built by [GitHub Actions](.github/workflows/release.yml) from this repository get signed.
- Every release is approved by hand before signing.
- Changes from others are reviewed before they are merged.

Committer, reviewer and approver: [MyMonsterVR](https://github.com/MyMonsterVR)

## Build it yourself
You need Rust, Node 24 and the Visual Studio C++ build tools.

```powershell
cd apps/vigil-app
npm ci
cd ../..
./build-installer.ps1
```

The installer ends up in `target/release/bundle/nsis`. `npm run dev` in `apps/vigil-app` shows the UI in a browser with demo data. How Vigil measures things, and its known limits, are in [docs/STATUS.md](docs/STATUS.md).

After changing dependencies, run `node scripts/third-party.mjs`.

## License
[GPL-3.0](LICENSE). The CPU sensor modules in `vendor/pawnio` come from [PawnIO.Modules](https://github.com/namazso/PawnIO.Modules) (LGPL-2.1). Other included software is listed in [THIRD-PARTY.txt](THIRD-PARTY.txt).
