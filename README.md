<div align="center">

[English](README.md) | [简体中文](README.zh-CN.md)

# ClearPulse (清脉)

**An ultra-lightweight, intelligent Windows 10/11 task manager, network port inspector & hardware monitor built in pure Rust + native Win32 / NTAPI / GDI+.**

[![Rust](https://img.shields.io/badge/Rust-Edition%202021-orange?logo=rust)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(x64)-0078D6?logo=windows)](https://www.microsoft.com/windows)
[![GUI](https://img.shields.io/badge/GUI-Pure%20Win32%20%2B%20GDI%2B-4A90E2)](https://learn.microsoft.com/en-us/windows/win32/)
[![Binary Size](https://img.shields.io/badge/Single%20Binary-~753.5%20KB-34C759)](#build-from-source)
[![Runtime Deps](https://img.shields.io/badge/Runtime%20DLLs-Zero%20External%20Deps-brightgreen)](#why-clearpulse)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

</div>

---

## Why ClearPulse?

Windows Task Manager shows raw processes, but rarely answers *"Can I safely kill this?"*, *"Which process is holding port 8080?"*, or *"Which background task spiked my CPU 2 minutes ago?"*. Meanwhile, modern Electron/WebView-based system utilities consume tens of megabytes of disk and hundreds of megabytes of RAM.

**ClearPulse** solves these problems in a single native Windows executable with zero bloat:

### 1. Ultra-Lightweight Footprint & Zero Runtime Dependencies
- **Pure Rust + `windows-sys` (`0.61`) only**: Zero `serde`, `sysinfo`, `egui`, `iced`, `slint`, `tauri`, or Electron bloat.
- **~753.50 KB (`771,584 bytes`) single `.exe`**: Compiled with `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`, and MSVC Hybrid CRT (`libcmt` + `libvcruntime` + system UCRT API-sets) — **zero `VCRUNTIME140.dll` dependency**.
- **Pure Dynamic Optional Loading**: `ntdll.dll`, `gdiplus.dll`, `uxtheme.dll`, `iphlpapi.dll`, `pdh.dll`, `nvml.dll`, `dxgi.dll`, `powrprof.dll`, `rstrtmgr.dll`, `comdlg32.dll`, and optional `PawnIOLib.dll` are all resolved dynamically at runtime (`GetModuleHandleW` / `LoadLibraryExW` + `GetProcAddress`), so missing hardware interfaces degrade gracefully to `--`.
- **Green & Tray-Resident Self-Trim**: No installer required. Minimizing to the system tray (or enabling close-to-tray) automatically invokes `EmptyWorkingSet` on itself while maintaining background history sampling and auto-EcoQoS rules.

### 2. Intelligent Cleanup That Actually Understands Background Processes
- **Smart Software-Family Grouping**: Automatically groups multi-process apps by executable installation root directory and parent-child process tree (e.g., main app + launchers + helper/CEF workers), while keeping standalone apps clean.
- **Sibling Window & DWM Cloaking Detection**: Combines `EnumWindows` + `IsWindowVisible` + `DwmGetWindowAttribute(DWMWA_CLOAKED)` to filter out suspended UWP/cloaked windows and accurately distinguish **"App Subprocess"** (belongs to an app with an open window) from **"Pure Background / Headless Residue"**.
- **Edge / Chrome / WebView2 Command-Line Dissection**: Reads `ProcessCommandLineInformation (60)` via `NtQueryInformationProcess` to classify browser processes with clear guidance:
  - **Main Process** (`Do Not Kill · Main`)
  - **Core Engines** (`gpu-process`, `NetworkService`, `AudioService` → `Do Not Kill · Core`)
  - **Web Tabs** (Active vs. Dormant Tab detected via `EcoQoS` + `CPU < 0.5%`)
  - **Extensions** & **Background Leech** (`--no-startup-window`, `crashpad-handler`, updaters → `Safe to Kill`)
  - **WebView2 Hosts** (traces parent process, e.g., embedded WebView launched by desktop apps)
- **Two-Tier Service & Component Rules (Zero JSON / Built-in Static Slices)**:
  - 🟢 **Safe to Disable**: Zero daily-use side effects (`DiagTrack`, `WerSvc`, `MapsBroker`, `Fax`, `RetailDemo`, `Xbox*`, `edgeupdate`, crash handlers, etc.).
  - 🟡 **On-Demand**: Saves resources with explicit impact notes (`WSearch`, `Spooler`, `SysMain`, `PhoneSvc`, etc.). Mixed `svchost.exe` hosts containing core or non-safe services are never blindly marked green.
- **Multi-Layer Core Protection Redline**: Locks PID `0`/`4`, `IsProcessCritical`, PPL / inaccessible Defender processes, core OS executables (`System`, `smss.exe`, `csrss.exe`, `wininit.exe`, `winlogon.exe`, `services.exe`, `lsass.exe`, `dwm.exe`, `MsMpEng.exe`, etc.), core Windows services (`RpcSs`, `WinDefend`, `Dhcp`, `Dnscache`, etc.), and ClearPulse's own PID. All destructive actions skip protected targets automatically.

### 3. Apple-Inspired Minimalist UI, Bilingual Themes & Win11-Grade Hardware Telemetry
- **Theme Tokens & Rendering Performance Mode**: Live hot-switching between **Light**, **Midnight**, and **Follow Windows System** (`WM_SETTINGCHANGE`), **Simplified Chinese / English** bilingual UI, plus **Rich Motion** vs. **Lightweight** mode (flat 1px borders, zero shadows/animations/gradients for gaming or low-spec machines).
- **Complete Hardware Monitoring**:
  - **CPU**: Per-logical-core utilization (`SystemProcessorPerformanceInformation`), dynamic frequency (`powrprof.dll` + `pdh.dll`), P-core/E-core & deduplicated L1/L2/L3 cache (`GetLogicalProcessorInformationEx`), virtualization status, system uptime, plus optional **PawnIO** package temperature & RAPL power (`W`).
  - **Memory & Disk**: Physical/committed memory, system cache, paged/non-paged kernel pools (`GetPerformanceInfo`), and real-time process read+write disk throughput.
  - **GPU**: Adapter name, engine utilization, dedicated VRAM, plus temperature, power (`W`), fan (`%`), and core/memory clocks via `nvml.dll` / `pdh.dll` / `dxgi.dll` / `D3DKMTQueryAdapterInfo`.
- **Interactive Chart Scrubbing & Click-to-Pin History (150 Points / ~5 Minutes)**: Click or press-and-drag horizontally across any chart to scrub and pin a timestamp (`HH:MM:SS`), step frame-by-frame (`←`/`→`/`Esc`), and inspect the exact **Top 5 processes** (CPU, Memory, Disk, GPU) captured at that moment.

---

## Feature Panorama & Controls

<details>
<summary><strong>1. Process Management Capabilities</strong></summary>

| Feature | Details |
| :--- | :--- |
| **Three View Modes** | `Grouped` (by software family with `▶/▼` expand/collapse), `Tree` (by `parent_pid`), and `Flat` |
| **Quick Filters** | `All`, `Recommend Clean`, `Apps`, `Browser`, `App Child`, `High Memory (≥200 MB)`, `Eco Mode`, plus one-click `Hide System` |
| **Visual Clarity** | Fixed 14px chevron slot keeps all 20px icons vertically aligned; GDI+ anti-aliased Eco green leaf icon; muted `0.0%`/`0.0 MB/s` noise reduction |
| **Real-Time Search** | Instant filtering across process name, `FileDescription`, associated Windows services, and command line (with clear button) |
| **Startup Attribution & Disabling** | Scans `HKCU`/`HKLM` `Run`/`RunOnce`, `StartupApproved\Run`, Startup folders, and auto-start services; supports reversible disabling |
| **Persistent Auto-Eco Rules** | Right-click any app to save it to `smart-task-manager.cfg` (plain text, zero `serde`) — automatically applies EcoQoS whenever it launches |
| **File Lock Finder** | Toolbar lock icon uses `rstrtmgr.dll` (`RmStartSession` / `RmGetList`) to find which processes lock a selected file and locate/check them |
| **Tray Resident Mode** | Minimizes to system tray (`Shell_NotifyIconW`) with live `CPU% \| Mem%` tooltip, right-click menu (`Show / Trim Self / Exit`), and self-trimming |

</details>

<details>
<summary><strong>2. Batch Actions, Mouse Gestures & Keyboard Shortcuts</strong></summary>

| Interaction / Action | Behavior |
| :--- | :--- |
| **Single-Click Row** | Highlights row and shows full path, command line, startup source, or service impact in the bottom summary bar |
| **Double-Click Row** | Directly toggles the row's `☑` checkbox (skips Core Protected items) |
| **Hold Left-Click & Drag** | Draws translucent selection marquee with edge auto-scroll; releasing **additively checks** all covered non-protected rows |
| **Drag on Checkbox Column** | Rapidly paints check / uncheck state across consecutive rows |
| **Click `▶` / `▼` or `←` / `→`** | Expands or collapses a software group in `Grouped` mode |
| **`Space` / `Ctrl+A` / `F5`** | Batch-toggle check for highlighted rows / Select all rows / Immediate refresh |
| **Floating Action Dock** | Applies to checked rows (or highlighted rows if none checked): `Enable Eco Mode` (`IDLE_PRIORITY_CLASS` + `EcoQoS`), `Trim Memory (N)` (`EmptyWorkingSet`), `More ⋯` (`Normal Mode`, `Suspend` / `Resume` via `NtSuspendProcess`/`NtResumeProcess`, `Auto-Eco Rule`, `Disable Startup`, `End Process Tree`), and `End / Stop` (with confirmation dialog; stops SCM services cleanly via `ControlService` before `TerminateProcess`) |

</details>

<details>
<summary><strong>3. Performance Monitor & History Scrubbing</strong></summary>

| Interaction / Mode | Behavior |
| :--- | :--- |
| **Overview ↔ Win11 Detail Drill-Down** | `Overview` (2×2 elevated cards with family-aggregated Memory/Disk Top 3 & GPU VRAM Top 3) ↔ `CPU` / `Memory` / `Disk` / `GPU` detail view with left sparkline rail and clean `Live Telemetry` pill |
| **CPU View Modes** | Switch between `Overall` 150-point area chart and `Logical Cores` adaptive grid (e.g., `4×4` for 16 threads) with per-core hover inspection |
| **Hover Inspection** | Dual-layer bitmap caching ensures zero-lag crosshair + 3-line auto-sized tooltip showing timestamp, metrics, and busiest process |
| **Click & Drag Chart Scrubbing** | Click or drag horizontally across charts to scrub & pin `tick_id`; top bar reveals `● Snapshot HH:MM:SS \| ‹ Prev \| Next › \| Live ✕`, snapshot blue sub-cards, and multi-column Top 5 process table |
| **`←` / `→` / `ESC` (When Pinned)** | Step backward/forward one sample frame (`←` / `→`) or return to live mode (`ESC`) |
| **Double-Click Top 5 Row** | Jumps from any Detail view directly to the target process in Process Manager (clearing blocking filters and auto-expanding its group) |

</details>

<details>
<summary><strong>4. Network Connections & Port Management</strong></summary>

| Feature | Details |
| :--- | :--- |
| **TCP / UDP IPv4 & IPv6 Tables** | Dynamically calls `iphlpapi.dll` (`GetExtendedTcpTable` / `GetExtendedUdpTable`) and correlates every socket with process icon, CPU%, memory, and protection redline |
| **Filters & Instant Port Search** | `All`, `Listen`, `Established`, `TCP`, `UDP`, `Hide System` toggle, plus live search by port number (e.g. `8080`), process name, IP, or PID |
| **Monospace Split & Restricted PIDs** | Uses `Cascadia Mono` / `Consolas` on addresses & PIDs with IP (`muted`) + `:port` (`primary`) color split; inaccessible PIDs render in italic muted text |
| **Port Actions & Toast** | Supports double-click/marquee check, `End Process by Port` (with safety confirmation), `End Process Tree`, `Jump to Process`, and `Copy Address` (with bottom-right auto-dismiss Toast) |

</details>

<details>
<summary><strong>5. Preferences, Themes, Bilingual & Startup</strong></summary>

| Setting Card | Options |
| :--- | :--- |
| **Appearance & Language** | Theme (`Light` / `Midnight` / `System`), Language (`简体中文` / `English`), Auto-Refresh Interval (`1s` / `2s` / `5s`) |
| **Visual & Performance Mode** | `Rich Motion` (150ms Toast fade, card shadows, curve gradients; 0% idle CPU) vs. `Lightweight` (flat 1px borders, instant switch) |
| **Performance History Retention** | `Session only` / `1 Day` / `7 Days` / `30 Days` policy + memory ring usage & one-click `Clear History` |
| **Window & Startup Behavior** | `Launch at Windows Startup` (`HKCU\...\Run\ClearPulse`), `Close main window to tray` toggle, and read-only privilege badge (`SeDebugPrivilege`) |
| **Kernel Hardware Sensors (PawnIO)** | Live CPU/driver/module diagnostics, one-click `winget` install & `.bin` module download guide, `Open Dir`, `Re-detect`, and collapsible driver maintenance when active |
| **Quick Config Access** | Clickable `smart-task-manager.cfg` link in the Settings header opens Explorer directly with the config file selected |

</details>

---

## Build From Source

### Prerequisites
- **OS**: Windows 10 or Windows 11 (`x64`)
- **Toolchain**: Rust (`x86_64-pc-windows-msvc`) + Visual Studio Build Tools (Desktop development with C++ / `link.exe`)

### Build & Run

```powershell
git clone https://github.com/Leonade112/task-manager.git
cd task-manager
cargo build --release
.\target\release\smart-task-manager.exe
```

### Optional: Enable Real CPU Package Temperature & Power (PawnIO)

ClearPulse **does not bundle any kernel driver**. If you want real CPU package temperature (`°C`) and RAPL package power (`W`) on the CPU card and sidebar:

1. Install the official WHQL-signed [PawnIO](https://github.com/namazso/PawnIO) driver:
   ```powershell
   winget install namazso.PawnIO
   ```
2. Download the signed module matching your CPU from [namazso/PawnIO.Modules](https://github.com/namazso/PawnIO.Modules):
   - **AMD Ryzen (Family 17h–1Ah)**: `AMDFamily17.bin`
   - **Intel Core**: `IntelMSR.bin`
   Place the `.bin` file into `C:\Program Files\PawnIO\modules\` (or a `modules\` folder next to `smart-task-manager.exe` — you can also configure or open the directory directly from **Settings → Kernel Hardware Sensors**), then click **Re-detect Sensors** or **Refresh**.

> **Anti-Cheat Notice**: Certain kernel-level game anti-cheat systems may conflict with active hardware telemetry drivers. Because PawnIO is completely optional, you can stop or uninstall the PawnIO service at any time without affecting any other feature of ClearPulse.

---

## Project Architecture

```text
.
├── app.manifest        # UAC requireAdministrator, PerMonitorV2 DPI, ComCtl32 v6
├── build.rs            # Embeds app.manifest & configures Hybrid CRT (zero VCRUNTIME140.dll)
├── Cargo.toml          # Minimal windows-sys (0.61) features & size-optimized release profile
├── LICENSE             # MIT License
├── README.md           # English documentation
├── README.zh-CN.md     # Simplified Chinese documentation
└── src/
    ├── main.rs         # SeDebugPrivilege init, ComCtl32/GDI+ startup, main window entry
    ├── win_api.rs      # RAII handles, dynamic ntdll/uxtheme/rstrtmgr/comdlg32/gdiplus wrappers
    ├── theme.rs        # Unified ThemeTokens (Light/Midnight/System) & Rich/Lightweight mode
    ├── i18n.rs         # Compile-time static ZH-CN / EN-US string tables
    ├── process.rs      # NtQuerySystemInformation collector, CPU/Disk/Service/DWM Cloaked tracking
    ├── connections.rs  # Dynamic iphlpapi.dll TCP/UDP IPv4/IPv6 table & process correlation
    ├── hardware.rs     # CPU topology/L1-L3 cache, powrprof/PDH/NVML/DXGI/D3DKMT GPU telemetry
    ├── pawnio.rs       # Optional dynamic PawnIOLib.dll loader & SMN/MSR temp + RAPL power reader
    ├── startup.rs      # Registry Run/StartupApproved/Service startup scan & smart-task-manager.cfg
    ├── rules.rs        # Static bilingual Safe/On-Demand service rules & Edge/Chrome/WebView2 parser
    ├── tags.rs         # Zero-alloc u32 bitmask tagging, 4-layer protection redline & dot conclusions
    ├── actions.rs      # Safe batch actions (EcoQoS, EmptyWorkingSet, Suspend/Resume, SCM Stop/Kill)
    ├── perf_ui.rs      # Dual-bitmap-cached 2×2 Overview, Win11 Detail Drill-Down & chart scrubbing
    ├── settings_ui.rs  # Scrollable macOS-style Settings page (Theme/Lang/Mode/Startup/PawnIO)
    └── ui.rs           # Main Win32 window, custom-drawn lists, marquee selection, dock & Toast overlay
```

---

## Security & UAC Notice

- **Why Administrator Privileges (`requireAdministrator`)?**  
  Embedded in [`app.manifest`](app.manifest) so ClearPulse can enable `SeDebugPrivilege`, read command lines and paths of elevated processes, trim working sets, apply EcoQoS across processes, and stop non-essential Windows services via SCM (`OpenSCManagerW` / `ControlService`).
- **False Positives on Unsigned Binaries**:  
  Because release builds are not Authenticode-signed with a paid EV certificate and use direct NTAPI calls (`NtQueryInformationProcess`, `NtSuspendProcess`, etc.), Windows Defender or third-party AVs may occasionally flag self-compiled binaries. Building directly from this source repository allows full auditability.

---

## Acknowledgements

- [windows-rs / windows-sys](https://github.com/microsoft/windows-rs) — Official Rust Windows metadata bindings.
- [namazso/PawnIO](https://github.com/namazso/PawnIO) & [PawnIO.Modules](https://github.com/namazso/PawnIO.Modules) — Signed sandboxed hardware telemetry driver optionally supported for CPU temperature and RAPL power.
- UI & interaction design inspired by [Ray-lea/Argus](https://github.com/Ray-lea/Argus), Windows 11 Task Manager, and macOS Activity Monitor.

---

## License

Licensed under the [MIT License](LICENSE).
