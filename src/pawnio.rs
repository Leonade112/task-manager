use std::ffi::c_void;
use std::fs;
use std::mem::transmute;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::Instant;

use windows_sys::core::{s, w, PCSTR};
use windows_sys::Win32::Foundation::{FreeLibrary, ERROR_SUCCESS, HANDLE, HMODULE, HWND};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
    REG_EXPAND_SZ, REG_SZ,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::i18n::Lang;
use crate::win_api::to_wide;

/// 当前 CPU 架构对应的 PawnIO 官方签名模块类型
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CpuTempKind {
    AmdFamily17,
    IntelMsr,
    Unsupported,
}

impl CpuTempKind {
    pub fn module_filename(self) -> &'static str {
        match self {
            Self::AmdFamily17 => "AMDFamily17.bin",
            Self::IntelMsr => "IntelMSR.bin",
            Self::Unsupported => "AMDFamily17.bin / IntelMSR.bin",
        }
    }

    pub fn cpu_label(self, lang: Lang) -> &'static str {
        match self {
            Self::AmdFamily17 => "AMD Ryzen (Family 17h–1Ah)",
            Self::IntelMsr => "Intel Core",
            Self::Unsupported => match lang {
                Lang::ZhCn => "未识别/暂不支持的 CPU 架构",
                Lang::EnUs => "Unsupported / unrecognized CPU architecture",
            },
        }
    }
}

/// PawnIO 温度传感状态（供前端性能卡片与引导弹窗精确反馈）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PawnIoStatus {
    Active,
    DriverNotInstalled,
    ModuleMissing,
    OpenFailed,
    UnsupportedCpu,
}

impl Default for PawnIoStatus {
    fn default() -> Self {
        Self::DriverNotInstalled
    }
}

type PawnIoOpenFn = unsafe extern "C" fn(*mut HANDLE) -> i32;
type PawnIoLoadFn = unsafe extern "C" fn(HANDLE, *const u8, usize) -> i32;
type PawnIoExecuteFn = unsafe extern "C" fn(
    HANDLE,
    *const u8,
    *const u64,
    usize,
    *mut u64,
    usize,
    *mut usize,
) -> i32;
type PawnIoCloseFn = unsafe extern "C" fn(HANDLE) -> i32;

/// 通过 CPUID 指令零依赖识别 AMD Ryzen (Family 17h..1Ah) 或 Intel Core
pub fn detect_cpu_temp_kind() -> CpuTempKind {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::__cpuid;
        let leaf0 = __cpuid(0);
        let mut vendor = [0u8; 12];
        vendor[0..4].copy_from_slice(&leaf0.ebx.to_le_bytes());
        vendor[4..8].copy_from_slice(&leaf0.edx.to_le_bytes());
        vendor[8..12].copy_from_slice(&leaf0.ecx.to_le_bytes());

        if &vendor == b"AuthenticAMD" {
            let leaf1 = __cpuid(1);
            let base_family = (leaf1.eax >> 8) & 0x0F;
            let ext_family = (leaf1.eax >> 20) & 0xFF;
            let family = if base_family == 0x0F {
                base_family + ext_family
            } else {
                base_family
            };
            if (0x17..=0x1A).contains(&family) {
                return CpuTempKind::AmdFamily17;
            }
            return CpuTempKind::Unsupported;
        }

        if &vendor == b"GenuineIntel" {
            return CpuTempKind::IntelMsr;
        }
    }
    CpuTempKind::Unsupported
}

/// 可选外置 PawnIO CPU 封装温度与 RAPL 功耗读取器（全动态加载 PawnIOLib.dll，绝不强制捆绑驱动）
pub struct PawnIoReader {
    cpu_kind: CpuTempKind,
    status: PawnIoStatus,
    handle: HANDLE,
    execute: Option<PawnIoExecuteFn>,
    close: Option<PawnIoCloseFn>,
    intel_tj_max: f32,
    // RAPL 封装能量单位（焦耳/刻度，0.5^u）与上次采样状态
    rapl_energy_unit_j: Option<f64>,
    rapl_prev_raw: Option<(u32, Instant)>,
    last_power_w: Option<f32>,
}

unsafe impl Send for PawnIoReader {}

impl PawnIoReader {
    pub fn probe() -> Self {
        let cpu_kind = detect_cpu_temp_kind();
        let mut reader = Self {
            cpu_kind,
            status: PawnIoStatus::DriverNotInstalled,
            handle: null_mut(),
            execute: None,
            close: None,
            intel_tj_max: 100.0,
            rapl_energy_unit_j: None,
            rapl_prev_raw: None,
            last_power_w: None,
        };
        reader.try_connect();
        reader
    }

    pub fn status(&self) -> PawnIoStatus {
        self.status
    }

    /// 若尚未激活，支持点击刷新时热重新探测 PawnIOLib.dll 与 .bin 模块（免重启生效）
    pub fn retry_if_inactive(&mut self) {
        if self.status != PawnIoStatus::Active {
            self.close_handle();
            self.try_connect();
        }
    }

    fn try_connect(&mut self) {
        if self.cpu_kind == CpuTempKind::Unsupported {
            self.status = PawnIoStatus::UnsupportedCpu;
            return;
        }

        let install_dir = query_pawnio_install_dir();
        let Some(hmod) = load_pawnio_dll(install_dir.as_deref()) else {
            self.status = PawnIoStatus::DriverNotInstalled;
            return;
        };

        let (open_fn, load_fn, exec_fn, close_fn) = unsafe {
            let get = |name: PCSTR| GetProcAddress(hmod, name).map(|f| f as *const c_void);
            let (Some(p_open), Some(p_load), Some(p_exec), Some(p_close)) = (
                get(s!("pawnio_open")),
                get(s!("pawnio_load")),
                get(s!("pawnio_execute")),
                get(s!("pawnio_close")),
            ) else {
                self.status = PawnIoStatus::OpenFailed;
                return;
            };
            (
                transmute::<*const c_void, PawnIoOpenFn>(p_open),
                transmute::<*const c_void, PawnIoLoadFn>(p_load),
                transmute::<*const c_void, PawnIoExecuteFn>(p_exec),
                transmute::<*const c_void, PawnIoCloseFn>(p_close),
            )
        };

        let Some(blob_path) = find_module_bin(self.cpu_kind.module_filename(), install_dir.as_deref())
        else {
            self.status = PawnIoStatus::ModuleMissing;
            return;
        };

        let Ok(blob) = fs::read(&blob_path) else {
            self.status = PawnIoStatus::ModuleMissing;
            return;
        };
        if blob.is_empty() {
            self.status = PawnIoStatus::ModuleMissing;
            return;
        }

        let mut handle: HANDLE = null_mut();
        if unsafe { open_fn(&mut handle) } < 0 || handle.is_null() {
            self.status = PawnIoStatus::OpenFailed;
            return;
        }

        if unsafe { load_fn(handle, blob.as_ptr(), blob.len()) } < 0 {
            unsafe {
                close_fn(handle);
            }
            self.status = PawnIoStatus::OpenFailed;
            return;
        }

        self.handle = handle;
        self.execute = Some(exec_fn);
        self.close = Some(close_fn);

        // Intel 架构首次连接即读取 0x1A2 (MSR_TEMPERATURE_TARGET) 获取 TjMax，失败回退 100°C
        if self.cpu_kind == CpuTempKind::IntelMsr {
            if let Some(msr_val) = self.exec_read_u64(b"ioctl_read_msr\0", 0x1A2) {
                let raw_tj = ((msr_val >> 16) & 0xFF) as u32;
                if (60..=125).contains(&raw_tj) {
                    self.intel_tj_max = raw_tj as f32;
                }
            }
        }

        // 初始化 RAPL 封装功耗单位（AMD: 0xC0010299 / 0xC001029B；Intel: 0x606 / 0x611）
        self.init_rapl();

        // 校验能否立即读出合理温度；若读出异常则视为打开失败
        if self.read_cpu_temp_c().is_some() {
            self.status = PawnIoStatus::Active;
        } else {
            self.close_handle();
            self.status = PawnIoStatus::OpenFailed;
        }
    }

    fn init_rapl(&mut self) {
        self.rapl_energy_unit_j = None;
        self.rapl_prev_raw = None;
        self.last_power_w = None;

        let (unit_msr, energy_msr) = match self.cpu_kind {
            CpuTempKind::AmdFamily17 => (0xC001_0299u64, 0xC001_029Bu64),
            CpuTempKind::IntelMsr => (0x0606u64, 0x0611u64),
            CpuTempKind::Unsupported => return,
        };

        if let Some(unit_raw) = self.exec_read_u64(b"ioctl_read_msr\0", unit_msr) {
            let esu = ((unit_raw >> 8) & 0x1F) as u32;
            if (1..=24).contains(&esu) {
                self.rapl_energy_unit_j = Some(0.5_f64.powi(esu as i32));
                if let Some(e_raw) = self.exec_read_u64(b"ioctl_read_msr\0", energy_msr) {
                    self.rapl_prev_raw = Some((e_raw as u32, Instant::now()));
                }
            }
        }
    }

    /// 读取实时 CPU 封装功耗（瓦特 W），基于 RAPL 32 位能量计数器无符号回绕差值
    pub fn read_cpu_power_w(&mut self) -> Option<f32> {
        let unit_j = self.rapl_energy_unit_j?;
        let energy_msr = match self.cpu_kind {
            CpuTempKind::AmdFamily17 => 0xC001_029Bu64,
            CpuTempKind::IntelMsr => 0x0611u64,
            CpuTempKind::Unsupported => return None,
        };

        let cur_raw = self.exec_read_u64(b"ioctl_read_msr\0", energy_msr)? as u32;
        let now = Instant::now();

        if let Some((prev_raw, prev_at)) = self.rapl_prev_raw {
            let dt = now.duration_since(prev_at).as_secs_f64();
            if dt >= 0.25 {
                let delta_ticks = cur_raw.wrapping_sub(prev_raw) as f64;
                let watts = (delta_ticks * unit_j / dt) as f32;
                self.rapl_prev_raw = Some((cur_raw, now));
                if watts.is_finite() && (0.5..=600.0).contains(&watts) {
                    self.last_power_w = Some(watts);
                }
            }
        } else {
            self.rapl_prev_raw = Some((cur_raw, now));
        }

        self.last_power_w
    }

    fn exec_read_u64(&self, ioctl_cstr: &[u8], addr: u64) -> Option<u64> {
        let exec = self.execute?;
        if self.handle.is_null() {
            return None;
        }
        let in_buf = [addr];
        let mut out_buf = [0u64; 1];
        let mut ret_len: usize = 0;
        let hr = unsafe {
            exec(
                self.handle,
                ioctl_cstr.as_ptr(),
                in_buf.as_ptr(),
                in_buf.len(),
                out_buf.as_mut_ptr(),
                out_buf.len(),
                &mut ret_len,
            )
        };
        if hr >= 0 && ret_len >= 1 {
            Some(out_buf[0])
        } else {
            None
        }
    }

    /// 读取真实 CPU 封装温度（°C），按 AMD SMN 0x00059800 / Intel MSR 0x1B1 官方规范精确解码
    pub fn read_cpu_temp_c(&self) -> Option<f32> {
        match self.cpu_kind {
            CpuTempKind::AmdFamily17 => {
                // AMD Ryzen Family 17h–1Ah: SMN 寄存器 0x00059800 (THM_TCON_CUR_TMP)
                let raw = self.exec_read_u64(b"ioctl_read_smn\0", 0x0005_9800)? as u32;
                let mut temp = ((raw >> 21) & 0x7FF) as f32 * 0.125;
                if (raw & 0x0008_0000) != 0 {
                    temp -= 49.0;
                }
                if temp.is_finite() && (15.0..=115.0).contains(&temp) {
                    Some(temp)
                } else {
                    None
                }
            }
            CpuTempKind::IntelMsr => {
                // Intel Core: 优先读取 IA32_PACKAGE_THERM_STATUS (0x1B1)，不支持封装传感的老芯片回退 IA32_THERM_STATUS (0x19C)
                for msr in [0x1B1u64, 0x19Cu64] {
                    if let Some(raw) = self.exec_read_u64(b"ioctl_read_msr\0", msr) {
                        let valid = (raw & (1u64 << 31)) != 0;
                        if !valid {
                            continue;
                        }
                        let offset = ((raw >> 16) & 0x7F) as f32;
                        let temp = self.intel_tj_max - offset;
                        if temp.is_finite() && (15.0..=115.0).contains(&temp) {
                            return Some(temp);
                        }
                    }
                }
                None
            }
            CpuTempKind::Unsupported => None,
        }
    }

    fn close_handle(&mut self) {
        if !self.handle.is_null() {
            if let Some(close_fn) = self.close {
                unsafe {
                    close_fn(self.handle);
                }
            }
            self.handle = null_mut();
        }
        self.execute = None;
        self.close = None;
        self.rapl_energy_unit_j = None;
        self.rapl_prev_raw = None;
        self.last_power_w = None;
    }
}

impl Drop for PawnIoReader {
    fn drop(&mut self) {
        self.close_handle();
    }
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
}

fn load_pawnio_dll(install_dir: Option<&Path>) -> Option<HMODULE> {
    let mut candidates: Vec<PathBuf> = Vec::with_capacity(4);
    if let Some(dir) = exe_dir() {
        candidates.push(dir.join("PawnIOLib.dll"));
    }
    candidates.push(PathBuf::from(r"C:\Program Files\PawnIO\PawnIOLib.dll"));
    if let Some(idir) = install_dir {
        candidates.push(idir.join("PawnIOLib.dll"));
    }

    for path in candidates {
        if path.is_file() {
            let wide = to_wide(&path.to_string_lossy());
            let hmod = unsafe { LoadLibraryW(wide.as_ptr()) };
            if !hmod.is_null() {
                return Some(hmod);
            }
        }
    }

    let fallback = unsafe { LoadLibraryW(w!("PawnIOLib.dll")) };
    if !fallback.is_null() {
        Some(fallback)
    } else {
        None
    }
}

fn find_module_bin(filename: &str, install_dir: Option<&Path>) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::with_capacity(8);
    if let Some(dir) = exe_dir() {
        candidates.push(dir.join(filename));
        candidates.push(dir.join("modules").join(filename));
    }
    if let Some(idir) = install_dir {
        candidates.push(idir.join(filename));
        candidates.push(idir.join("modules").join(filename));
    }
    let default_dir = PathBuf::from(r"C:\Program Files\PawnIO");
    candidates.push(default_dir.join(filename));
    candidates.push(default_dir.join("modules").join(filename));

    candidates.into_iter().find(|p| p.is_file())
}

fn query_pawnio_install_dir() -> Option<PathBuf> {
    const KEYS: &[(&str, &str)] = &[
        (
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO",
            "InstallLocation",
        ),
        (
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO",
            "InstallLocation",
        ),
        (r"SOFTWARE\PawnIO", "InstallDir"),
        (r"SOFTWARE\PawnIO", "InstallPath"),
    ];

    for &(subkey, value_name) in KEYS {
        if let Some(s) = read_hklm_string(subkey, value_name) {
            let trimmed = s.trim().trim_matches('"');
            if !trimmed.is_empty() {
                let p = PathBuf::from(trimmed);
                if p.is_dir() {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn read_hklm_string(subkey: &str, value_name: &str) -> Option<String> {
    let wide_sub = to_wide(subkey);
    let mut hkey: HKEY = null_mut();
    if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide_sub.as_ptr(), 0, KEY_READ, &mut hkey) }
        != ERROR_SUCCESS
        || hkey.is_null()
    {
        return None;
    }

    let wide_val = to_wide(value_name);
    let mut buf = vec![0u8; 1024];
    let mut len = buf.len() as u32;
    let mut val_type: u32 = 0;
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            wide_val.as_ptr(),
            null(),
            &mut val_type,
            buf.as_mut_ptr(),
            &mut len,
        )
    };
    unsafe { RegCloseKey(hkey) };

    if ok != ERROR_SUCCESS || (val_type != REG_SZ && val_type != REG_EXPAND_SZ) || len < 2 {
        return None;
    }
    let u16_len = (len as usize) / 2;
    let wide: Vec<u16> = buf[..u16_len * 2]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let nul = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    Some(String::from_utf16_lossy(&wide[..nul]))
}

/// 返回最适合用户放入 `.bin` 签名模块的目标目录（优先 PawnIO 安装目录，未安装则自动准备程序同级 `modules\` 目录）
pub fn preferred_module_directory() -> PathBuf {
    if let Some(idir) = query_pawnio_install_dir() {
        let mods = idir.join("modules");
        if mods.is_dir() {
            return mods;
        }
        return idir;
    }
    let default_dir = PathBuf::from(r"C:\Program Files\PawnIO");
    if default_dir.is_dir() {
        let mods = default_dir.join("modules");
        if mods.is_dir() {
            return mods;
        }
        return default_dir;
    }
    if let Some(ed) = exe_dir() {
        let mods = ed.join("modules");
        if fs::create_dir_all(&mods).is_ok() {
            return mods;
        }
        return ed;
    }
    PathBuf::from(".")
}

/// 设置页实时检测用的 PawnIO 诊断结果（驱动安装状态 + CPU 签名模块就绪状态）
#[derive(Clone, Debug)]
pub struct PawnIoDiagInfo {
    pub cpu_kind: CpuTempKind,
    pub driver_installed: bool,
    pub module_ready: bool,
    pub module_path: Option<PathBuf>,
    pub target_dir: PathBuf,
}

/// 探测 PawnIO 驱动与当前 CPU 对应 `.bin` 签名模块是否就绪（不长期占用模块句柄）
pub fn probe_pawnio_diag() -> PawnIoDiagInfo {
    let cpu_kind = detect_cpu_temp_kind();
    let install_dir = query_pawnio_install_dir();
    let driver_installed = {
        let mut candidates: Vec<PathBuf> = Vec::with_capacity(4);
        if let Some(dir) = exe_dir() {
            candidates.push(dir.join("PawnIOLib.dll"));
        }
        candidates.push(PathBuf::from(r"C:\Program Files\PawnIO\PawnIOLib.dll"));
        if let Some(ref idir) = install_dir {
            candidates.push(idir.join("PawnIOLib.dll"));
        }
        if candidates.iter().any(|p| p.is_file()) {
            true
        } else {
            let h = unsafe { LoadLibraryW(w!("PawnIOLib.dll")) };
            if !h.is_null() {
                unsafe { FreeLibrary(h) };
                true
            } else {
                false
            }
        }
    };
    let module_path = if cpu_kind == CpuTempKind::Unsupported {
        None
    } else {
        find_module_bin(cpu_kind.module_filename(), install_dir.as_deref())
    };
    let module_ready = module_path.is_some();
    let target_dir = preferred_module_directory();
    PawnIoDiagInfo {
        cpu_kind,
        driver_installed,
        module_ready,
        module_path,
        target_dir,
    }
}

/// 启动终端执行 `winget install namazso.PawnIO` 安装 WHQL 签名驱动（失败时给出官网备选提示）
pub fn launch_winget_install_pawnio(owner: HWND, lang: Lang) -> bool {
    let script = match lang {
        Lang::ZhCn => concat!(
            "Write-Host '=== ClearPulse (清脉) — PawnIO 驱动一键安装助手 ===' -ForegroundColor Cyan;",
            "Write-Host '正在调用 winget 安装微软 WHQL 签名驱动 namazso.PawnIO ...';",
            "winget install --id namazso.PawnIO -e --accept-package-agreements --accept-source-agreements;",
            "if ($LASTEXITCODE -eq 0) {",
            "  Write-Host '[成功] PawnIO 驱动已安装！请返回 ClearPulse 点击“重新检测传感器”。' -ForegroundColor Green",
            "} else {",
            "  Write-Host '[失败] winget 安装未成功，请访问官网手动下载安装：https://pawnio.eu 或 https://github.com/namazso/PawnIO/releases' -ForegroundColor Yellow",
            "}"
        ),
        Lang::EnUs => concat!(
            "Write-Host '=== ClearPulse — PawnIO Driver Installer ===' -ForegroundColor Cyan;",
            "Write-Host 'Running winget install namazso.PawnIO ...';",
            "winget install --id namazso.PawnIO -e --accept-package-agreements --accept-source-agreements;",
            "if ($LASTEXITCODE -eq 0) {",
            "  Write-Host '[Done] PawnIO installed! Return to ClearPulse and click Re-detect Sensors.' -ForegroundColor Green",
            "} else {",
            "  Write-Host '[Failed] winget did not succeed. Manual download: https://pawnio.eu or https://github.com/namazso/PawnIO/releases' -ForegroundColor Yellow",
            "}"
        ),
    };
    launch_powershell_visible(owner, script)
}

/// 启动 PowerShell 自动拉取 GitHub `namazso/PawnIO.Modules` 最新 Release 并部署 AMDFamily17.bin / IntelMSR.bin
pub fn launch_download_pawnio_modules(owner: HWND, lang: Lang) -> bool {
    let exe_mods = exe_dir()
        .map(|d| d.join("modules"))
        .unwrap_or_else(|| PathBuf::from("modules"));
    let exe_mods_escaped = exe_mods.to_string_lossy().replace('\'', "''");
    let prog_mods = query_pawnio_install_dir()
        .map(|d| d.join("modules"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files\PawnIO\modules"));
    let prog_mods_escaped = prog_mods.to_string_lossy().replace('\'', "''");

    let (title_msg, ok_msg, fail_msg) = match lang {
        Lang::ZhCn => (
            "正在查询 GitHub (namazso/PawnIO.Modules) 最新签名模块...",
            "[成功] 已部署 AMDFamily17.bin / IntelMSR.bin！请返回 ClearPulse 点击“重新检测传感器”。",
            "[网络受限或超时] 无法自动下载，正在为你打开浏览器 Releases 页面，请手动下载 .bin 放入目录：",
        ),
        Lang::EnUs => (
            "Querying latest GitHub release (namazso/PawnIO.Modules)...",
            "[Done] Deployed AMDFamily17.bin / IntelMSR.bin! Return to ClearPulse and click Re-detect Sensors.",
            "[Network error / timeout] Could not auto-download. Opening GitHub Releases in your browser:",
        ),
    };

    let script = format!(
        "$ProgressPreference='SilentlyContinue';\
         $ErrorActionPreference='Stop';\
         Write-Host '{title_msg}' -ForegroundColor Cyan;\
         $dst1='{exe_mods_escaped}';\
         $dst2='{prog_mods_escaped}';\
         New-Item -ItemType Directory -Force -Path $dst1 | Out-Null;\
         try {{\
           [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12;\
           $rel = Invoke-RestMethod -Uri 'https://api.github.com/repos/namazso/PawnIO.Modules/releases/latest' -Headers @{{'User-Agent'='ClearPulse'}} -TimeoutSec 15;\
           $zipAsset = $rel.assets | Where-Object {{ $_.name -match '\\.zip$' }} | Select-Object -First 1;\
           if ($zipAsset) {{\
             $zipPath = Join-Path $env:TEMP 'PawnIO.Modules.zip';\
             $extDir = Join-Path $env:TEMP 'PawnIO.Modules.Extract';\
             if (Test-Path $extDir) {{ Remove-Item $extDir -Recurse -Force }};\
             Write-Host ('Downloading ' + $zipAsset.browser_download_url);\
             Invoke-WebRequest -Uri $zipAsset.browser_download_url -OutFile $zipPath -TimeoutSec 30;\
             Expand-Archive -Path $zipPath -DestinationPath $extDir -Force;\
             $bins = Get-ChildItem -Path $extDir -Recurse -File | Where-Object {{ $_.Name -in @('AMDFamily17.bin','IntelMSR.bin') }};\
             foreach ($b in $bins) {{\
               Copy-Item $b.FullName (Join-Path $dst1 $b.Name) -Force;\
               if (Test-Path (Split-Path $dst2 -Parent)) {{ New-Item -ItemType Directory -Force -Path $dst2 | Out-Null; Copy-Item $b.FullName (Join-Path $dst2 $b.Name) -Force }}\
               Write-Host ('Deployed: ' + $b.Name + ' -> ' + $dst1);\
             }}\
           }} else {{\
             $binAssets = $rel.assets | Where-Object {{ $_.name -in @('AMDFamily17.bin','IntelMSR.bin') }};\
             if (-not $binAssets) {{ throw 'No module asset found' }}\
             foreach ($a in $binAssets) {{\
               $out1 = Join-Path $dst1 $a.name;\
               Invoke-WebRequest -Uri $a.browser_download_url -OutFile $out1 -TimeoutSec 25;\
               if (Test-Path (Split-Path $dst2 -Parent)) {{ New-Item -ItemType Directory -Force -Path $dst2 | Out-Null; Copy-Item $out1 (Join-Path $dst2 $a.name) -Force }}\
               Write-Host ('Downloaded: ' + $a.name);\
             }}\
           }}\
           Write-Host '{ok_msg}' -ForegroundColor Green;\
         }} catch {{\
           Write-Host ('{fail_msg} ' + $dst1) -ForegroundColor Yellow;\
           Write-Host $_.Exception.Message -ForegroundColor Red;\
           Start-Process 'https://github.com/namazso/PawnIO.Modules/releases';\
         }}"
    );
    launch_powershell_visible(owner, &script)
}

fn launch_powershell_visible(owner: HWND, command: &str) -> bool {
    let args = format!("-NoExit -ExecutionPolicy Bypass -Command \"{command}\"");
    let wide_verb = to_wide("open");
    let wide_exe = to_wide("powershell.exe");
    let wide_args = to_wide(&args);
    let h = unsafe {
        ShellExecuteW(
            owner,
            wide_verb.as_ptr(),
            wide_exe.as_ptr(),
            wide_args.as_ptr(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    (h as usize) > 32
}

/// 生成面向当前 CPU 架构的清晰 PawnIO 启用指引文案（供用户点击 CPU 卡片温度提示时弹出）
pub fn format_pawnio_setup_guide(status: PawnIoStatus, lang: Lang) -> String {
    let cpu_kind = detect_cpu_temp_kind();
    let module_name = cpu_kind.module_filename();
    let target_dir = preferred_module_directory();
    match lang {
        Lang::ZhCn => {
            let status_line = match status {
                PawnIoStatus::DriverNotInstalled => {
                    "当前状态：未检测到 PawnIO 驱动（PawnIOLib.dll）"
                }
                PawnIoStatus::ModuleMissing => {
                    "当前状态：已检测到 PawnIO 驱动，但缺少当前 CPU 对应的签名模块文件"
                }
                PawnIoStatus::OpenFailed => {
                    "当前状态：PawnIO 驱动会话打开失败（可能服务未启动或被安全软件/反作弊拦截）"
                }
                PawnIoStatus::UnsupportedCpu => {
                    "当前状态：当前 CPU 架构暂不支持标准 SMN/MSR 温度模块"
                }
                PawnIoStatus::Active => "当前状态：PawnIO 温度读取已正常启用",
            };
            format!(
                "【启用真实 CPU 封装温度 — PawnIO 配置指引】\r\n\
                当前识别 CPU：{}\r\n\
                {}\r\n\r\n\
                配置步骤（仅需 2 步，零捆绑驱动）：\r\n\
                1. 在终端执行以下命令安装微软 WHQL 官方签名驱动：\r\n\
                   winget install namazso.PawnIO\r\n\r\n\
                2. 从 GitHub 仓库 namazso/PawnIO.Modules 下载对应官方签名模块：\r\n\
                   → {}\r\n\
                   将其拖入目录：{}\r\n\
                   （可直接在性能页 CPU 卡片点“打开目录”快速定位，放入后点击顶部“刷新”图标即刻生效。）\r\n\r\n\
                温馨提示：如遇部分强内核反作弊游戏冲突，可随时通过服务管理器停用或卸载 PawnIO。\r\n\r\n\
                是否立即将安装命令 `winget install namazso.PawnIO` 复制到剪贴板？",
                cpu_kind.cpu_label(lang),
                status_line,
                module_name,
                target_dir.display()
            )
        }
        Lang::EnUs => {
            let status_line = match status {
                PawnIoStatus::DriverNotInstalled => {
                    "Status: PawnIO driver (PawnIOLib.dll) not detected"
                }
                PawnIoStatus::ModuleMissing => {
                    "Status: PawnIO detected, but the signed CPU module is missing"
                }
                PawnIoStatus::OpenFailed => {
                    "Status: Failed to open PawnIO session (service stopped or blocked by anti-cheat)"
                }
                PawnIoStatus::UnsupportedCpu => {
                    "Status: Current CPU architecture does not support SMN/MSR thermal module"
                }
                PawnIoStatus::Active => "Status: PawnIO thermal telemetry is active",
            };
            format!(
                "[Enable Real CPU Package Temp — PawnIO Setup]\r\n\
                Detected CPU: {}\r\n\
                {}\r\n\r\n\
                2-step optional setup (zero bundled kernel driver):\r\n\
                1. Install the WHQL-signed PawnIO driver via terminal:\r\n\
                   winget install namazso.PawnIO\r\n\r\n\
                2. Download the signed module from namazso/PawnIO.Modules on GitHub:\r\n\
                   → {}\r\n\
                   Place it in: {}\r\n\
                   (Click \"Open Dir\" on the CPU card to locate the folder, then click Refresh.)\r\n\r\n\
                Note: If a kernel-level anti-cheat conflicts with PawnIO, stop or uninstall the PawnIO service anytime.\r\n\r\n\
                Copy `winget install namazso.PawnIO` to the clipboard now?",
                cpu_kind.cpu_label(lang),
                status_line,
                module_name,
                target_dir.display()
            )
        }
    }
}
