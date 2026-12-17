<div align="center">

[English](README.md) | [简体中文](README.zh-CN.md)

# 清脉 (ClearPulse)

**专为 Windows 10 / 11 打造的极简、超轻量化智能任务管理器、端口连接排查器与硬件性能监控工具。**  
基于纯 Rust + 原生 Win32 API / NTAPI / GDI+ 构建，单文件仅 ~753.5 KB，零外部运行库依赖。

[![Rust](https://img.shields.io/badge/Rust-Edition%202021-orange?logo=rust)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(x64)-0078D6?logo=windows)](https://www.microsoft.com/windows)
[![GUI](https://img.shields.io/badge/GUI-纯%20Win32%20%2B%20GDI%2B-4A90E2)](https://learn.microsoft.com/en-us/windows/win32/)
[![Binary Size](https://img.shields.io/badge/单文件体积-~753.5%20KB-34C759)](#快速开始与编译构建)
[![Runtime Deps](https://img.shields.io/badge/运行库依赖-零外部%20DLL-brightgreen)](#为什么做这个项目核心优势亮点)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

</div>

---

## 为什么做这个项目（核心优势亮点）

系统自带任务管理器只能列出冰冷的进程名，却很难回答**“这个后台进程能不能放心关？”**、**“哪个进程占用了 8080 端口？”**、**“刚才 CPU 突然飙升是哪个程序干的？”**；而常见第三方桌面系统工具往往依赖 Electron/WebView，动辄占用上百 MB 磁盘与内存。

**清脉 (ClearPulse)** 从底层重构，在约 753 KB 的纯原生单文件二进制中解决这些痛点：

### 1. 极致轻量与零依赖
- **纯正技术栈**：仅使用 Rust 标准库 + 微软官方最小化 features 的 `windows-sys (0.61)`，严禁 Electron、Tauri、egui、iced、slint、sysinfo、serde 等任何重型第三方框架。
- **单文件仅 753.50 KB（771,584 字节）**：启用 `opt-level = "z"`、`lto = true`、`codegen-units = 1`、`panic = "abort"`、`strip = true`，并采用微软官方 Hybrid CRT 链接（静态链接 `libcmt` + `libvcruntime` 并复用系统 Universal CRT），彻底消除 `VCRUNTIME140.dll` 外部依赖。
- **全可选 DLL 纯动态加载**：`ntdll.dll`、`gdiplus.dll`、`uxtheme.dll`、`iphlpapi.dll`、`pdh.dll`、`nvml.dll`、`dxgi.dll`、`powrprof.dll`、`rstrtmgr.dll`、`comdlg32.dll` 以及可选 `PawnIOLib.dll` 均通过 `GetModuleHandleW` / `LoadLibraryExW` + `GetProcAddress` 动态安全加载，无硬件接口时优雅显示 `--`。
- **绿色免安装 + 托盘自我瘦身**：无需安装，最小化到系统托盘（或开启关闭窗口缩入托盘）时自动调用 `EmptyWorkingSet` 释放自身工作集内存，同时保持低频后台采样与“自动效率模式规则”持续生效。

### 2. 真正懂后台清理（直击日常痛点）
- **按软件家族智能聚合**：结合可执行文件安装根目录回溯与父子进程树，自动将同一款软件的主程序、启动器、CEF/Helper 衍生子进程归入同一可展开分组；独立单进程保持平铺，绝不强行套组。
- **同族可见窗口 + DWM 遮蔽检测**：调用 `EnumWindows` + `IsWindowVisible` + `DwmGetWindowAttribute(DWMWA_CLOAKED)` 过滤掉 UWP 挂起/系统遮蔽的假可见窗口，精确区分**“正在使用软件的子进程”**（建议仅清内存/开效率模式）与**“纯后台无主界面残留”**（可放心清理）。
- **Edge / Chrome / WebView2 命令行拆解**：通过 `NtQueryInformationProcess(ProcessCommandLineInformation = 60)` 免注入读取命令行参数，做红绿灯精细分级：
  - **主控与核心引擎**：`[勿杀·主控]`、`[勿杀·核心]`（`gpu-process`、`NetworkService`、`AudioService`）
  - **网页标签页**：结合 `EcoQoS` 与 `CPU < 0.5%` 区分`[疑似休眠页]`与`[活跃网页]`
  - **扩展与后台组件**：`[扩展插件]`、`--no-startup-window` / `crashpad-handler` / 更新器直标`[放心结束]`
  - **WebView2 内嵌网页**：自动反查父进程并注明宿主应用来源（如微信/桌面组件内嵌网页）
- **严谨两级静态服务/组件规则（零外部 JSON，原生中英文双语）**：
  - 🟢 **放心停用**：无日常功能副作用（如 `DiagTrack`、`WerSvc`、`MapsBroker`、`Fax`、`RetailDemo`、`Xbox*`、`edgeupdate`、各类崩溃上报与静默更新器）。
  - 🟡 **按需停用（附副作用提示）**：明确提示影响特性（如 `WSearch` 影响本地全文搜索、`Spooler` 影响打印机、`SysMain` 影响冷启动预读）；混合了核心/常规服务的 `svchost.exe` 聚合组绝不误标为绿色可清理。
- **多重安全红线绝对锁定**：PID `0`/`4`、`IsProcessCritical`、受保护 PPL/Defender 安全进程、系统核心可执行文件名单（`System`、`csrss.exe`、`lsass.exe`、`dwm.exe`、`MsMpEng.exe` 等）、系统核心服务名单（`RpcSs`、`WinDefend`、`Dhcp` 等）以及清脉自身 PID 全部禁止结束、挂起与节流操作，彻底防止误操作蓝屏。

### 3. 苹果风极简视觉、双语双模式热切换与 Win11 级深度硬件监控
- **统一 `ThemeTokens` + 视觉性能模式**：支持**白天 / 午夜 / 跟随系统**（监听 `WM_SETTINGCHANGE` 自动切换）、**简体中文 / English** 秒级实时切换，以及**精致动效 / 极简轻量化**模式（关闭投影/渐变/动画，纯 1px 清晰边框，适合游戏与低配常驻）。
- **Win11 级硬件遥测**：
  - **CPU**：调用 `NtQuerySystemInformation(8)` 采集全逻辑核心实时占比、`powrprof.dll` + `pdh.dll` 实时动态频率、`GetLogicalProcessorInformationEx` P/E 大小核与去重后的 **L1/L2/L3 缓存**、虚拟化状态与系统正常运行时间；支持可选外置 **PawnIO** 读取 CPU 真实封装温度（`°C`）与 RAPL 封装功耗（`W`）。
  - **内存与磁盘**：物理内存、已提交内存、系统缓存、分页/非分页缓冲池（`GetPerformanceInfo`）及全进程实时读写吞吐（`MB/s`）。
  - **GPU 显卡**：型号、引擎占用、专用显存，以及温度、`W` 功耗、风扇 `%`、核心/显存频率（通过 `nvml.dll` / `pdh.dll` / `dxgi.dll` / `D3DKMTQueryAdapterInfo` 多路互补采集）。
- **150 点历史回溯与按住拖动擦洗**：曲线默认保留 150 点（约 5 分钟历史）。**点击或按住鼠标左键在曲线上左右拖动即可丝滑擦洗并钉住时刻**，支持方向键 `←`/`→`/`Esc` 逐帧回溯那一秒的完整硬件指标与**分列对齐的当时 Top 5 进程快照（CPU / 内存 / 磁盘 / GPU）**，双击在运行进程可直接跳转回“进程管理”页定位。

---

## 功能全景与操作指南

<details>
<summary><strong>1. 进程管理核心能力</strong></summary>

| 功能模块 | 详细说明 |
| :--- | :--- |
| **三视角自由切换** | `[按软件聚合]`（自动识别软件安装根目录与进程树并支持 `▶/▼` 展开折叠）、`[进程树]`（按 `parent_pid` 缩进）、`[平铺]` |
| **多维度快捷筛选** | `全部`、`建议清理`、`应用`、`浏览器`、`后台子项`、`高内存 (≥200 MB)`、`省电中`，以及一键 `[隐藏系统]` 开关 |
| **精致对齐与降噪展示** | 统一预留 `14px` 箭头槽位保证全部 20px 图标严格对齐；GDI+ 抗锯齿 `13px` 绿色小叶子替代 `Eco` 文字；`0.0%` 与 `0.0 MB/s` 自动弱化降噪 |
| **实时关键词过滤** | 支持按进程名、文件描述、`svchost` 关联服务名、命令行实时筛选，搜索框内置一键清除按钮 |
| **开机自启溯源与禁用** | 扫描 `HKCU`/`HKLM` 的 `Run`/`RunOnce`、启动文件夹、`StartupApproved\Run` 与自启服务；支持 100% 可逆禁用 |
| **持久化自动效率规则** | 右键菜单一键将进程加入同目录 `smart-task-manager.cfg`（纯文本），后续每次启动自动开启效率模式并标记 |
| **查文件占用 (File Lock)** | 顶部锁形图标调用系统 `rstrtmgr.dll`（Restart Manager），排查锁定目标文件的进程并一键定位勾选 |
| **系统托盘常驻** | 最小化到托盘后实时在 Tooltip 展示 `CPU% \| 内存%`，右键支持显示主窗口、立即释放自身内存或退出 |

</details>

<details>
<summary><strong>2. 批量操作与快捷键 / 鼠标手势</strong></summary>

| 操作方式 | 效果说明 |
| :--- | :--- |
| **单击行** | 高亮选中该行，并在底部无框信息条查看完整路径、命令行、自启来源或服务停用影响说明 |
| **双击行** | 直接切换该行的 `☑` 勾选状态（自动跳过核心保护进程） |
| **按住左键上下拖动** | 绘制苹果风淡蓝半透明框选矩形并支持边缘自动滚动，松开后**叠加批量勾选**经过的非保护行（保留已有勾选） |
| **左侧方框列拖动** | 像刷子一样连续快速打勾或取消勾选多行 |
| **单击 `▶`/`▼` 或 `←`/`→`** | 在聚合模式下展开或折叠软件分组 |
| **`Space` / `Ctrl+A` / `F5`** | 批量切换高亮行勾选 / 全选当前列表 / 立即强制刷新 |
| **底部悬浮操作坞与右键菜单** | 有勾选按勾选执行，未勾选按高亮多选执行：`开启效率模式`（`IDLE_PRIORITY_CLASS` + `EcoQoS`）、`释放内存 (N)`（`EmptyWorkingSet`）、`更多 ▾`（恢复常规模式、挂起/恢复 `NtSuspendProcess`/`NtResumeProcess`、自动效率规则、禁用开机自启、结束整个进程树）、`结束 / 停用`（弹窗二次确认，关联服务优先通过 `ControlService` 优雅停止） |

</details>

<details>
<summary><strong>3. 性能监控与历史擦洗回溯</strong></summary>

| 操作方式 | 效果说明 |
| :--- | :--- |
| **2×2 总览 ↔ Win11 详情下钻** | `总览`（内存/磁盘 Top 3 按软件家族聚合，GPU 卡片含 `Top 3 显存占用`）↔ `CPU` / `内存` / `磁盘` / `GPU` 详情下钻，左侧配实时迷你波形缩略栏，详情右上角保留克制的「● 实时采集中」胶囊 |
| **CPU 总体 / 逻辑核心切换** | 一键在 150 点总体曲线与全逻辑核心自适应网格（如 16 线程 4×4）间切换，支持单核悬停高亮读数 |
| **丝滑曲线悬停预览** | 双层位图缓存架构（底层缓存 + 顶层零分配叠加），移动准星即可查看时间、完整传感器读数与当时最忙进程 |
| **点击与拖动擦洗曲线** | 点击或按住左键在曲线上左右拖动即可连续定位波峰，顶部显示唯一回溯控制条 `● 历史快照 HH:MM:SS \| ‹ 上一帧 \| 下一帧 › \| 回到实时 ✕`，左上角参数卡与底部 Top 5 表格同步切换快照蓝卡片样式 |
| **`←` / `→` / `ESC`（锁定态）** | 键盘左右方向键逐帧前后回溯波峰，按 `ESC` 一键回到实时监控 |
| **双击 Top 5 进程** | 无论在实时或历史回溯模式，双击 Top 5 中的任意在运行进程，自动切回“进程管理”页清除遮挡筛选并滚动高亮定位 |

</details>

<details>
<summary><strong>4. 网络连接与端口管理</strong></summary>

| 功能模块 | 详细说明 |
| :--- | :--- |
| **TCP / UDP IPv4 & IPv6 全采集** | 动态调用 `iphlpapi.dll`（`GetExtendedTcpTable` / `GetExtendedUdpTable`）关联所属进程图标、CPU%、内存与核心保护红线 |
| **多维度筛选与端口直查** | 支持 `全部`、`监听 LISTEN`、`已建立 ESTABLISHED`、`TCP`、`UDP`、`[隐藏系统]` 开关，以及输入端口号（如 `8080`）、进程名、IP 或 PID 实时过滤 |
| **等宽地址分色与受限 PID 提示** | 本地/远程地址与 PID 采用 `Cascadia Mono`（回退 `Consolas`）等宽对齐，IP 浅灰 + `:端口` 主黑分色；无权限进程以斜体弱化显示 |
| **按端口操作与 Toast 通知** | 支持双击/框选勾选、`按端口结束进程`（二次确认 + 红线保护）、`结束进程树`、`定位进程`与`复制地址`（附右下角 2.5 秒自动消散 Toast 提示） |

</details>

<details>
<summary><strong>5. 偏好设置与行为自定义</strong></summary>

| 设置卡片 | 支持配置项 |
| :--- | :--- |
| **外观与语言** | 界面主题（`白天` / `午夜` / `跟随系统`）、界面语言（`简体中文` / `English`）、自动刷新频率（`1 秒` / `2 秒` / `5 秒`） |
| **视觉与性能模式** | `精致动效`（Toast 淡入淡出、柔和微投影、曲线渐变；静默时 0% CPU）与 `极简轻量化`（零动画与渐变、1px 清晰边框）即时切换 |
| **性能历史回溯策略** | 保留范围策略（`仅本次` / `近 1 天` / `近 7 天` / `近 30 天`）、环形内存缓存查看与一键清空 |
| **窗口与启动行为** | `开机自动启动` 开关（写入 `HKCU\...\Run\ClearPulse`）、`关闭主窗口时最小化到托盘` 开关、只读权限状态徽章（`SeDebugPrivilege`） |
| **内核硬件传感器（PawnIO）** | CPU/驱动/模块状态实时探测、一键引导安装驱动与部署 `.bin` 模块、`打开目录`、`重新检测传感器`，运行态自动折叠维护按钮 |
| **快捷配置文件定位** | 设置页副标题内置可点击蓝色链接 `smart-task-manager.cfg`，一键在资源管理器中选中配置文件 |

</details>

---

## 快速开始与编译构建

### 环境要求
- **操作系统**：Windows 10 / Windows 11（64 位）
- **编译工具链**：Rust（`x86_64-pc-windows-msvc`）及 Visual Studio Build Tools（勾选“使用 C++ 的桌面开发”提供 `link.exe`）

### 编译与运行

```powershell
git clone https://github.com/Leonade112/task-manager.git
cd task-manager
cargo build --release
.\target\release\smart-task-manager.exe
```

### 开启 CPU 真实温度与功耗（可选 PawnIO 配置）

本程序**零捆绑任何内核驱动**，所有常规功能开箱即用。如果您希望在性能监控页与左下角状态卡查看**实时 CPU 封装温度（`°C`）**与 **RAPL 封装功耗（`W`）**，仅需两步即可启用：

1. 安装微软 WHQL 官方签名的 [PawnIO](https://github.com/namazso/PawnIO) 驱动：
   ```powershell
   winget install namazso.PawnIO
   ```
2. 前往 [namazso/PawnIO.Modules](https://github.com/namazso/PawnIO.Modules) 下载对应您 CPU 架构的官方签名模块：
   - **AMD Ryzen（Family 17h–1Ah）**：`AMDFamily17.bin`
   - **Intel Core 系列**：`IntelMSR.bin`
   将 `.bin` 文件放入 `C:\Program Files\PawnIO\modules\`（或 `smart-task-manager.exe` 同级 `modules\` 目录；也可直接在**偏好设置 → 内核硬件传感器**中一键打开目录与排查），随后点击**重新检测传感器**或**刷新图标**即可生效。

> **反作弊兼容提示**：部分强内核反作弊游戏可能与运行中的硬件底层遥测驱动存在冲突。由于 PawnIO 为完全可选的外置组件，如遇冲突可随时通过 Windows 服务管理或应用列表停用/卸载 PawnIO，不会影响清脉的任何其他功能。

---

## 项目模块架构

```text
.
├── app.manifest        # UAC 管理员权限声明、PerMonitorV2 高 DPI、ComCtl32 v6 现代控件样式
├── build.rs            # 原生嵌入 app.manifest，配置 Hybrid CRT 消除 VCRUNTIME140.dll 依赖
├── Cargo.toml          # 最小化 windows-sys (0.61) features 与极限体积 Release 编译配置
├── LICENSE             # MIT 开源协议
├── README.md           # 英文主文档
├── README.zh-CN.md     # 简体中文详细文档
└── src/
    ├── main.rs         # SeDebugPrivilege 提权初始化、ComCtl32/GDI+ 启动与主窗口入口
    ├── win_api.rs      # RAII 句柄封装，动态加载 ntdll/uxtheme/rstrtmgr/comdlg32/gdiplus
    ├── theme.rs        # 统一 ThemeTokens（白天/午夜/跟随系统）与精致/轻量化性能模式状态
    ├── i18n.rs         # 编译期静态零开销双语词库（简体中文 / English）
    ├── process.rs      # NtQuerySystemInformation 进程采集、CPU/磁盘/服务映射与 DWM 窗口检测
    ├── connections.rs  # 动态加载 iphlpapi.dll 采集 TCP/UDP IPv4/IPv6 连接并关联进程
    ├── hardware.rs     # CPU 拓扑/去重 L1-L3 缓存，powrprof/PDH/NVML/DXGI/D3DKMT 硬件遥测
    ├── pawnio.rs       # 可选动态加载 PawnIOLib.dll，SMN/MSR 温度与 RAPL 功耗读取
    ├── startup.rs      # 注册表 Run/StartupApproved/服务自启扫描，及 .cfg 偏好与规则读写
    ├── rules.rs        # 静态双语安全/按需停用服务规则字典，Edge/Chrome/WebView2 命令行拆解
    ├── tags.rs         # 零堆分配 u32 位掩码智能标签引擎、四重安全红线与极简圆点结论
    ├── actions.rs      # 批量动作执行引擎（EcoQoS、释放内存、挂起/恢复、SCM 停用服务与安全结束）
    ├── perf_ui.rs      # 双层位图缓存性能监控（2×2 总览、Win11 详情下钻、按住拖动擦洗回溯）
    ├── settings_ui.rs  # 可滚动 macOS 风格偏好设置页（外观/双语/渲染模式/自启/PawnIO 一键向导）
    └── ui.rs           # Win32 主窗口、四页签导航、ListView 自绘、顺滑框选叠加勾选与 Toast 浮层
```

---

## 开源协议与安全说明

- **为什么需要 UAC 管理员权限？**  
  程序通过 [`app.manifest`](app.manifest) 声明 `requireAdministrator`，用于在启动时开启 `SeDebugPrivilege` 调试权限，从而能够完整读取高权限进程命令行、清理工作集内存、跨进程设置 EcoQoS 效率模式，并通过服务控制管理器（`OpenSCManagerW` + `ControlService`）优雅停止非必要系统服务。
- **关于杀毒软件误报说明**：  
  自行编译的 Release `.exe` 未购买商用代码签名证书，且包含 `NtQueryInformationProcess`、`NtSuspendProcess`、`TerminateProcess` 等系统级管理 API 调用，部分安全软件可能出现无签名启发式误报。本项目全部源码透明公开，欢迎直接审查或自行从源码编译。

---

## 致谢

- [windows-rs / windows-sys](https://github.com/microsoft/windows-rs) — 微软官方 Rust Windows API 绑定库。
- [namazso/PawnIO](https://github.com/namazso/PawnIO) 与 [PawnIO.Modules](https://github.com/namazso/PawnIO.Modules) — 可选支持的官方签名沙盒化硬件遥测驱动。
- 界面与交互设计灵感参考自优秀开源项目 [Ray-lea/Argus](https://github.com/Ray-lea/Argus)、Windows 11 原生任务管理器及 macOS 活动监视器。

---

## 开源协议

本项目基于 [MIT License](LICENSE) 开源。
