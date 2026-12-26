# Status

Version 1.0.1.

## Checked on a real PC (2026-12-25)
- Without the helper: every screen, small window size, force quit / suspend / restart / open again, refusing csrss and Vigil itself, access denied leading to the helper offer, history recording and gaps, closing to the tray. Idle in the tray: about 2% of one core.
- With the helper: account names and Protected status, real disk and network per app, startup impact, suspend and force quit of a program owned by SYSTEM, Defender refused with the reason, CPU temperature and power through PawnIO (7800X3D), Clear cache.
- Task Manager replacement: opens Vigil when it is running and when it is closed (about 0.3 s). The real one opens from inside Vigil, when Vigil hangs, and when the replacement is switched off. Defender had no complaints.
- Processes view: Apps / Background / Windows sections, helpers under their app, real icons.

- Restarting a service (Print Spooler), alert banner showing on screen.
- Uninstalling removes the service, files, autostart and the replacement, and Task Manager works again. Settings and history stay. After reinstalling, the replacement, CPU temperature and start with Windows are off until turned on again.

## Not checked, needs something this PC does not have
- VirusTotal with a real key.
- The Intel CPU sensor path.

## How it is split
- `crates/vigil-core`: everything that reads or changes Windows.
- `crates/vigil-helper`: the admin service. Runs as SYSTEM, only installs from Program Files, only talks to `vigil-app.exe` in its own folder started by an administrator account.
- `crates/vigil-launcher`: what Windows starts instead of Task Manager. Opens the real one if Vigil does not answer.
- `apps/vigil-app`: window, tray, settings, VirusTotal. The program is `vigil-app.exe`, not `vigil.exe`: Discord knows a game that runs as `vigil/vigil.exe` and showed people as playing it.
- `vendor/pawnio`: signed modules for the CPU sensors.
- `build-installer.ps1` makes `target/release/bundle/nsis/Vigil_<version>_x64-setup.exe`.
- Settings and history: `%LOCALAPPDATA%\dk.rasmushk.vigil`.

## Startup
From launch to numbers on screen: 0.52 to 0.65 s with the processor at 100% (2.3 to 2.6 s before 2026-12-25).
- The first reading runs beside the window opening. GPU, disk and clock speed counters take about 0.8 s to open, so they open on their own thread; until then `Totals.starting` is true and the UI shows them as unknown.
- `priority.rs` runs Vigil and its WebView2 processes at high priority, like Task Manager. Without it the window could take 10 s or more to open on an overloaded PC. About 1 start in 10 still took around 3 s in tests at 100% load; WebView2 is what is slow then.
- `priority.rs` repeats its own priority during startup (one launch in 10 was seen at normal).

## How it measures
- One sample a second on its own thread; the last 120 are kept. No events are sent while the window is hidden or minimized, the UI refills from `bootstrap` when it sees a gap.
- Processes: `NtQuerySystemInformation`. Memory is the private working set, CPU is time used across all logical CPUs.
- Processes are grouped with their parent when both run the same exe, or when the parent ships them (same maker, inside its folder). A group without a window then joins the nearest parent app that has one. `LAUNCHERS` in `processes.rs` lists programs that start other apps and never adopt them.
- Real app windows only: tool windows, owned windows and hidden Store windows do not make something an app.
- RAM type, speed, slots and the core count come from the SMBIOS tables (`firmware.rs`).
- Performance shows what Task Manager shows per part, plus hot spot, memory temperature, power and fan (`lib/details.ts`). A value Windows does not give is left out.
- GPU engines of the same kind are one graph with the busiest one's value. Timer, Security and similar only show up once used.
- GPU driver version and date come from the driver's registry key, the DirectX level from `SOFTWARE\Microsoft\DirectX`.
- "Reserved by hardware" on a GPU is worked out: Windows only reports usable memory, so it is rounded up to whole GB (cards with 2 GB or more). Gives the same 193 MB as Task Manager on the RX 9070 XT.
- IP addresses, Wi-Fi name and signal are read again every 10 seconds or when an adapter comes or goes. Free disk space every 10 seconds.
- The launcher never starts Vigil with admin rights. If it cannot drop them, it opens the real Task Manager.
- Icons come from the Windows shell once per file path and are cached.
- The real Task Manager restarts itself as admin, which lands in the launcher again. `open_real` holds a named event so the launcher lets that one through.
- Every physical disk, hardware GPU and connected physical network adapter is tracked separately. Disk and network totals are sums; the GPU total is the busiest card.
- Virtual displays (Meta, Honor) show up in DXGI as copies of the real card with the same name. They are filtered by the D3DKMT adapter type, not by name, so two identical cards still count as two.

## Limits without the admin helper
- Network per app: not available, shown as a dash.
- Disk per app: Windows only gives file I/O without admin, which includes cached reads and can be far above real disk traffic.
- Account name and the Protected status are unknown for processes owned by other accounts.

## Known limits
- CPU limits from rules stay on a program if Vigil itself crashes, until that program restarts.
- Force quit gives a window 4 seconds to answer, then ends it. Unsaved work in it is lost.

## Not tested
- Wi-Fi name and signal on the Performance page (this PC only has Ethernet).
- Plugging in or removing a disk, network adapter or GPU while running.
- More than one real GPU or network adapter (only unit tests and mock data).
