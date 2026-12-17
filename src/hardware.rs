use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::mem::{size_of, transmute};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use windows_sys::core::{s, w, PCSTR, PCWSTR};
use windows_sys::Win32::Foundation::{
    GetLastError, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, FALSE, HMODULE, LUID, NTSTATUS,
};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
    REG_EXPAND_SZ, REG_SZ,
};
use windows_sys::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, GlobalMemoryStatusEx, RelationAll, RelationCache,
    RelationProcessorCore, RelationProcessorPackage, CACHE_RELATIONSHIP, MEMORYSTATUSEX,
    PROCESSOR_RELATIONSHIP, SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
};

use crate::pawnio::{PawnIoReader, PawnIoStatus};
use crate::win_api::{get_logical_cpu_count, query_virtualization_enabled, to_wide};

/// 硬件遥测单帧读数（所有不支持/无硬件接口项均为 None，前端诚实显示，绝不伪造）
#[derive(Clone, Debug, Default)]
pub struct HardwareReading {
    pub cpu_name: String,
    pub cpu_sockets: u32,
    pub cpu_base_ghz: Option<f32>,
    pub cpu_freq_ghz: Option<f32>,
    pub physical_cores: u32,
    pub p_cores: u32,
    pub e_cores: u32,
    pub cpu_l1_bytes: u64,
    pub cpu_l2_bytes: u64,
    pub cpu_l3_bytes: u64,
    pub virtualization_enabled: bool,
    pub cpu_temp_c: Option<f32>,
    pub cpu_power_w: Option<f32>,
    pub pawnio_status: PawnIoStatus,
    pub gpu_name: String,
    pub gpu_util_percent: Option<f32>,
    pub gpu_vram_used_bytes: u64,
    pub gpu_vram_total_bytes: u64,
    pub gpu_temp_c: Option<f32>,
    pub gpu_power_w: Option<f32>,
    pub gpu_fan_percent: Option<u32>,
    pub gpu_clock_mhz: Option<u32>,
    pub gpu_mem_clock_mhz: Option<u32>,
    /// 单进程真实 GPU 引擎占用 %（来自 PDH \GPU Engine(*)\Utilization Percentage）
    pub per_pid_gpu_util: HashMap<u32, f32>,
    /// 单进程真实专用显存占用字节（来自 PDH \GPU Process Memory(*)\Dedicated Usage）
    pub per_pid_gpu_vram: HashMap<u32, u64>,
}

/// CPU 一次性静态硬件规格（名称、插槽、物理核/大小核、去重 L1/L2/L3 缓存、虚拟化状态）
struct CpuStaticSpecs {
    name: String,
    sockets: u32,
    physical_cores: u32,
    p_cores: u32,
    e_cores: u32,
    l1_bytes: u64,
    l2_bytes: u64,
    l3_bytes: u64,
    virtualization_enabled: bool,
}

/// 硬件遥测采集器（全动态加载 powrprof/pdh/nvml/dxgi/gdi32-D3DKMT，零外部驱动、零静态链接依赖）
pub struct HardwareMonitor {
    base_mhz: u32,
    total_phys_bytes: u64,
    cpu_specs: CpuStaticSpecs,
    pdh: Option<PdhMonitor>,
    nvml: Option<NvmlMonitor>,
    dxgi_gpu: Option<DxgiGpuAdapter>,
    d3dkmt: Option<D3dkmtApi>,
    pawnio: PawnIoReader,
    // ACPI 伪静态传感器过滤器（过滤 <=25°C 假室温及长期纹丝不动的 BIOS 虚拟常量）
    acpi_first_c: Option<f32>,
    acpi_static_streak: u32,
    acpi_ever_changed: bool,
}

impl HardwareMonitor {
    pub fn new() -> Self {
        let cpu_specs = query_cpu_static_specs();
        let base_mhz = query_cpu_base_mhz();
        let pdh = PdhMonitor::open();
        let nvml = NvmlMonitor::open();
        let dxgi_gpu = query_primary_dxgi_adapter();
        let d3dkmt = D3dkmtApi::load();
        let pawnio = PawnIoReader::probe();

        let mut mem_st: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        mem_st.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        let total_phys_bytes = if unsafe { GlobalMemoryStatusEx(&mut mem_st) } != 0 {
            mem_st.ullTotalPhys
        } else {
            0
        };

        Self {
            base_mhz,
            total_phys_bytes,
            cpu_specs,
            pdh,
            nvml,
            dxgi_gpu,
            d3dkmt,
            pawnio,
            acpi_first_c: None,
            acpi_static_streak: 0,
            acpi_ever_changed: false,
        }
    }

    pub fn retry_pawnio(&mut self) {
        self.pawnio.retry_if_inactive();
    }

    fn filter_acpi_temp(&mut self, raw: Option<f32>) -> Option<f32> {
        let c = raw?;
        // 真实运行中 CPU/主板热区几乎不可能 <= 25°C（如 16.85°C/17°C 为经典 BIOS 290K 假常量）
        if !c.is_finite() || c <= 25.0 || c >= 125.0 {
            return None;
        }
        match self.acpi_first_c {
            None => {
                self.acpi_first_c = Some(c);
                self.acpi_static_streak = 1;
            }
            Some(first) => {
                if (c - first).abs() >= 0.5 {
                    self.acpi_ever_changed = true;
                } else {
                    self.acpi_static_streak = self.acpi_static_streak.saturating_add(1);
                }
            }
        }
        // 常见 27.85°C (301K) 静态假常量必须观测到真实波动才信任
        if c < 30.0 && !self.acpi_ever_changed {
            return None;
        }
        // 连续 6 次采样（约 12 秒）纹丝不动且从未变化，视为静态伪传感器
        if !self.acpi_ever_changed && self.acpi_static_streak >= 6 {
            return None;
        }
        Some(c)
    }

    pub fn sample(&mut self) -> HardwareReading {
        let mut out = HardwareReading {
            cpu_name: self.cpu_specs.name.clone(),
            cpu_sockets: self.cpu_specs.sockets,
            cpu_base_ghz: if self.base_mhz > 0 {
                Some(self.base_mhz as f32 / 1000.0)
            } else {
                None
            },
            physical_cores: self.cpu_specs.physical_cores,
            p_cores: self.cpu_specs.p_cores,
            e_cores: self.cpu_specs.e_cores,
            cpu_l1_bytes: self.cpu_specs.l1_bytes,
            cpu_l2_bytes: self.cpu_specs.l2_bytes,
            cpu_l3_bytes: self.cpu_specs.l3_bytes,
            virtualization_enabled: self.cpu_specs.virtualization_enabled,
            ..Default::default()
        };

        // 1. PDH 采样（动态 CPU 性能百分比 -> 频率、ACPI 热区温度、通用 GPU 利用率/显存及单进程 GPU 明细）
        let mut pdh_gpu_util: Option<f32> = None;
        let mut pdh_vram_used: u64 = 0;
        let mut raw_acpi_temp: Option<f32> = None;

        let primary_luid = self
            .dxgi_gpu
            .as_ref()
            .map(|d| (d.luid.HighPart, d.luid.LowPart));
        let pre_vram_cap = self
            .dxgi_gpu
            .as_ref()
            .map(|d| d.dedicated_vram_bytes)
            .filter(|&v| v > 0)
            .or_else(|| (self.total_phys_bytes > 0).then_some(self.total_phys_bytes))
            .unwrap_or(64 * 1024 * 1024 * 1024);

        if let Some(pdh) = self.pdh.as_mut() {
            let snap = pdh.sample(primary_luid, pre_vram_cap);
            if let Some(perf_pct) = snap.cpu_perf_pct {
                if self.base_mhz > 0 && perf_pct > 1.0 && perf_pct < 500.0 {
                    out.cpu_freq_ghz = Some(((self.base_mhz as f64 * perf_pct) / 100_000.0) as f32);
                }
            }
            raw_acpi_temp = snap.acpi_temp_c;
            pdh_gpu_util = snap.gpu_util_pct;
            pdh_vram_used = snap.gpu_vram_used_bytes;
            out.per_pid_gpu_util = snap.per_pid_gpu_util;
            out.per_pid_gpu_vram = snap.per_pid_gpu_vram;
        }
        // 优先使用 PawnIO 真实 CPU 封装温度与 RAPL 功耗，未启用时温度回退到通过严苛校验的 ACPI 温度
        out.pawnio_status = self.pawnio.status();
        let pawnio_temp = self.pawnio.read_cpu_temp_c();
        out.cpu_temp_c = pawnio_temp.or_else(|| self.filter_acpi_temp(raw_acpi_temp));
        out.cpu_power_w = self.pawnio.read_cpu_power_w();

        // 若 PDH CPU 频率尚未产出，尝试用 CallNtPowerInformation 当前频率兜底
        if out.cpu_freq_ghz.is_none() {
            if let Some(cur_mhz) = query_cpu_current_mhz() {
                out.cpu_freq_ghz = Some(cur_mhz as f32 / 1000.0);
            }
        }

        // 2. GPU 优先级：NVML（NVIDIA 最精准：温度/功耗/风扇/核心与显存频率/显存/利用率）-> DXGI + PDH + D3DKMT
        if let Some(nvml) = self.nvml.as_ref() {
            let nv = nvml.sample();
            if !nv.name.is_empty() {
                out.gpu_name = nv.name;
            }
            out.gpu_util_percent = nv.util_pct.or(pdh_gpu_util);
            out.gpu_vram_used_bytes = if nv.vram_used > 0 {
                nv.vram_used
            } else {
                pdh_vram_used
            };
            out.gpu_vram_total_bytes = nv.vram_total;
            out.gpu_temp_c = nv.temp_c;
            out.gpu_power_w = nv.power_w;
            out.gpu_fan_percent = nv.fan_pct;
            out.gpu_clock_mhz = nv.clock_mhz;
            out.gpu_mem_clock_mhz = nv.mem_clock_mhz;
        }

        if let Some(dx) = self.dxgi_gpu.as_ref() {
            if out.gpu_name.is_empty() {
                out.gpu_name = dx.description.clone();
            }
            if out.gpu_vram_total_bytes == 0 {
                out.gpu_vram_total_bytes = dx.dedicated_vram_bytes;
            }
            if out.gpu_vram_used_bytes == 0 {
                out.gpu_vram_used_bytes = pdh_vram_used;
            }
            if out.gpu_util_percent.is_none() {
                out.gpu_util_percent = pdh_gpu_util;
            }
            // D3DKMTQueryAdapterInfo(KMTQAITYPE_ADAPTERPERFDATA = 62) 补充非 N 卡温度与显存频率
            if out.gpu_temp_c.is_none() {
                if let Some(d3d) = self.d3dkmt.as_ref() {
                    if let Some((temp_c, mem_mhz)) = d3d.query_perf_data(dx.luid) {
                        out.gpu_temp_c = temp_c;
                        if out.gpu_clock_mhz.is_none() {
                            out.gpu_clock_mhz = mem_mhz;
                        }
                    }
                }
            }
        } else if out.gpu_util_percent.is_none() {
            out.gpu_util_percent = pdh_gpu_util;
            if out.gpu_vram_used_bytes == 0 {
                out.gpu_vram_used_bytes = pdh_vram_used;
            }
        }

        // 对单进程专用显存施加合理物理上限校验（杜绝 dwm.exe 等 WDDM 提交值虚高超出总显存/物理内存）
        let final_vram_cap = if out.gpu_vram_total_bytes > 0 {
            out.gpu_vram_total_bytes
        } else if self.total_phys_bytes > 0 {
            self.total_phys_bytes
        } else {
            64 * 1024 * 1024 * 1024
        };
        out.per_pid_gpu_vram.retain(|_, v| {
            if *v > final_vram_cap {
                false
            } else {
                *v > 0
            }
        });

        if out.gpu_name.is_empty() {
            out.gpu_name = "未检测到独立/集成显卡".to_owned();
        }

        out
    }
}

// ============================================================================
// 1. CPU 完整硬件规格（处理器名称、插槽/核心/大小核、去重 L1/L2/L3 缓存、虚拟化）与 powrprof.dll
// ============================================================================

fn read_cpu_name_from_registry() -> String {
    let subkey = to_wide(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0");
    let mut hkey: HKEY = null_mut();
    if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, subkey.as_ptr(), 0, KEY_READ, &mut hkey) }
        != ERROR_SUCCESS
        || hkey.is_null()
    {
        return String::new();
    }
    let val_name = to_wide("ProcessorNameString");
    let mut buf = vec![0u8; 512];
    let mut len = buf.len() as u32;
    let mut val_type: u32 = 0;
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            null(),
            &mut val_type,
            buf.as_mut_ptr(),
            &mut len,
        )
    };
    unsafe { RegCloseKey(hkey) };

    if ok != ERROR_SUCCESS || (val_type != REG_SZ && val_type != REG_EXPAND_SZ) || len < 2 {
        return String::new();
    }
    let wide: Vec<u16> = buf[..(len as usize / 2) * 2]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let nul = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    let raw = String::from_utf16_lossy(&wide[..nul]);
    // 合并注册表中常见的连续空格（如 Intel 处理器名称）
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 单次调用 GetLogicalProcessorInformationEx(RelationAll) 精确统计插槽数、物理核/大小核及去重 L1/L2/L3 缓存
fn query_cpu_static_specs() -> CpuStaticSpecs {
    let name = read_cpu_name_from_registry();
    let virtualization_enabled = query_virtualization_enabled();

    let mut bytes_needed: u32 = 0;
    unsafe {
        let _ = GetLogicalProcessorInformationEx(RelationAll, null_mut(), &mut bytes_needed);
    }
    if bytes_needed == 0 || unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER {
        return CpuStaticSpecs {
            name,
            sockets: 1,
            physical_cores: get_logical_cpu_count(),
            p_cores: 0,
            e_cores: 0,
            l1_bytes: 0,
            l2_bytes: 0,
            l3_bytes: 0,
            virtualization_enabled,
        };
    }

    let mut buf: Vec<u64> = vec![0u64; (bytes_needed as usize + 128).div_ceil(size_of::<u64>())];
    let mut len = (buf.len() * size_of::<u64>()) as u32;
    let ok = unsafe {
        GetLogicalProcessorInformationEx(
            RelationAll,
            buf.as_mut_ptr() as *mut SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
            &mut len,
        )
    };
    if ok == FALSE {
        return CpuStaticSpecs {
            name,
            sockets: 1,
            physical_cores: get_logical_cpu_count(),
            p_cores: 0,
            e_cores: 0,
            l1_bytes: 0,
            l2_bytes: 0,
            l3_bytes: 0,
            virtualization_enabled,
        };
    }

    let base = buf.as_ptr() as *const u8;
    let total = (len as usize).min(buf.len() * size_of::<u64>());
    let mut offset = 0usize;
    let mut sockets: u32 = 0;
    let mut classes: Vec<u8> = Vec::with_capacity(32);
    // 关键去重：按 (Level, CacheType, Group, Mask) 去重共享缓存，避免 L3 被多核重复累加
    let mut seen_caches: HashSet<(u8, i32, u16, usize)> = HashSet::with_capacity(64);
    let mut l1_bytes: u64 = 0;
    let mut l2_bytes: u64 = 0;
    let mut l3_bytes: u64 = 0;

    while offset + 8 <= total {
        let relationship = unsafe { *(base.add(offset) as *const i32) };
        let entry_size = unsafe { *(base.add(offset + 4) as *const u32) } as usize;
        if entry_size < 8 || offset + entry_size > total {
            break;
        }
        if relationship == RelationProcessorPackage {
            sockets = sockets.saturating_add(1);
        } else if relationship == RelationProcessorCore
            && entry_size >= 8 + size_of::<PROCESSOR_RELATIONSHIP>()
        {
            let proc_rel =
                unsafe { &*(base.add(offset + 8) as *const PROCESSOR_RELATIONSHIP) };
            classes.push(proc_rel.EfficiencyClass);
        } else if relationship == RelationCache
            && entry_size >= 8 + size_of::<CACHE_RELATIONSHIP>()
        {
            let cache = unsafe { &*(base.add(offset + 8) as *const CACHE_RELATIONSHIP) };
            let gm = unsafe { cache.Anonymous.GroupMask };
            let key = (cache.Level, cache.Type, gm.Group, gm.Mask);
            if seen_caches.insert(key) {
                let sz = cache.CacheSize as u64;
                match cache.Level {
                    1 => l1_bytes = l1_bytes.saturating_add(sz),
                    2 => l2_bytes = l2_bytes.saturating_add(sz),
                    3 => l3_bytes = l3_bytes.saturating_add(sz),
                    _ => {}
                }
            }
        }
        offset = offset.saturating_add(entry_size);
    }

    let phys = if classes.is_empty() {
        get_logical_cpu_count()
    } else {
        classes.len() as u32
    };
    let min_eff = classes.iter().copied().min().unwrap_or(0);
    let max_eff = classes.iter().copied().max().unwrap_or(0);
    let (p_cores, e_cores) = if max_eff > min_eff {
        let p = classes.iter().filter(|&&c| c == max_eff).count() as u32;
        (p, phys.saturating_sub(p))
    } else {
        (0, 0)
    };

    CpuStaticSpecs {
        name,
        sockets: sockets.max(1),
        physical_cores: phys,
        p_cores,
        e_cores,
        l1_bytes,
        l2_bytes,
        l3_bytes,
        virtualization_enabled,
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessorPowerInfo {
    number: u32,
    max_mhz: u32,
    current_mhz: u32,
    mhz_limit: u32,
    max_idle_state: u32,
    current_idle_state: u32,
}

type CallNtPowerInformationFn = unsafe extern "system" fn(
    information_level: i32,
    input_buffer: *const c_void,
    input_buffer_length: u32,
    output_buffer: *mut c_void,
    output_buffer_length: u32,
) -> NTSTATUS;

static CALL_NT_POWER_INFO: OnceLock<Option<CallNtPowerInformationFn>> = OnceLock::new();

fn call_nt_power_processor_info() -> Option<Vec<ProcessorPowerInfo>> {
    let func = (*CALL_NT_POWER_INFO.get_or_init(|| unsafe {
        let hmod = LoadLibraryExW(w!("powrprof.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if hmod.is_null() {
            return None;
        }
        GetProcAddress(hmod, s!("CallNtPowerInformation"))
            .map(|ptr| transmute(ptr as *const c_void))
    }))?;

    let n_cpus = get_logical_cpu_count() as usize;
    let mut infos = vec![ProcessorPowerInfo::default(); n_cpus];
    let bytes = (infos.len() * size_of::<ProcessorPowerInfo>()) as u32;
    // ProcessorInformation = 11
    let status = unsafe {
        func(
            11,
            null(),
            0,
            infos.as_mut_ptr() as *mut c_void,
            bytes,
        )
    };
    if status == 0 && !infos.is_empty() {
        Some(infos)
    } else {
        None
    }
}

fn query_cpu_base_mhz() -> u32 {
    call_nt_power_processor_info()
        .and_then(|v| v.iter().map(|i| i.max_mhz).max())
        .unwrap_or(0)
}

fn query_cpu_current_mhz() -> Option<u32> {
    let infos = call_nt_power_processor_info()?;
    let max_cur = infos.iter().map(|i| i.current_mhz).max().unwrap_or(0);
    if max_cur > 0 {
        Some(max_cur)
    } else {
        None
    }
}

// ============================================================================
// 2. 动态 pdh.dll 性能计数器（动态 CPU 频率%、ACPI 温度、GPU 利用率与显存）
// ============================================================================

const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
const PDH_MORE_DATA: i32 = 0x8000_07D2_u32 as i32;

#[repr(C)]
#[derive(Clone, Copy)]
struct PdhFmtCounterValue {
    c_status: u32,
    double_value: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PdhFmtCounterValueItemW {
    sz_name: *mut u16,
    fmt_value: PdhFmtCounterValue,
}

type PdhOpenQueryWFn = unsafe extern "system" fn(PCWSTR, usize, *mut *mut c_void) -> i32;
type PdhAddEnglishCounterWFn =
    unsafe extern "system" fn(*mut c_void, PCWSTR, usize, *mut *mut c_void) -> i32;
type PdhCollectQueryDataFn = unsafe extern "system" fn(*mut c_void) -> i32;
type PdhGetFormattedCounterValueFn =
    unsafe extern "system" fn(*mut c_void, u32, *mut u32, *mut PdhFmtCounterValue) -> i32;
type PdhGetFormattedCounterArrayWFn = unsafe extern "system" fn(
    *mut c_void,
    u32,
    *mut u32,
    *mut u32,
    *mut PdhFmtCounterValueItemW,
) -> i32;
type PdhCloseQueryFn = unsafe extern "system" fn(*mut c_void) -> i32;

struct PdhSample {
    cpu_perf_pct: Option<f64>,
    acpi_temp_c: Option<f32>,
    gpu_util_pct: Option<f32>,
    gpu_vram_used_bytes: u64,
    per_pid_gpu_util: HashMap<u32, f32>,
    per_pid_gpu_vram: HashMap<u32, u64>,
}

struct PdhMonitor {
    query: *mut c_void,
    c_cpu_perf: *mut c_void,
    c_thermal: *mut c_void,
    c_gpu_util: *mut c_void,
    c_gpu_vram: *mut c_void,
    c_gpu_proc_mem: *mut c_void,
    collect: PdhCollectQueryDataFn,
    get_val: PdhGetFormattedCounterValueFn,
    get_arr: PdhGetFormattedCounterArrayWFn,
    close: PdhCloseQueryFn,
    primed: bool,
    arr_scratch: Vec<u64>,
}

// PDH 查询句柄仅在后台单线程独占持有并释放
unsafe impl Send for PdhMonitor {}

impl PdhMonitor {
    fn open() -> Option<Self> {
        unsafe {
            let hmod = LoadLibraryExW(w!("pdh.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if hmod.is_null() {
                return None;
            }
            let get = |name: PCSTR| GetProcAddress(hmod, name).map(|f| f as *const c_void);
            let open_q: PdhOpenQueryWFn = transmute(get(s!("PdhOpenQueryW"))?);
            let add_c: PdhAddEnglishCounterWFn = transmute(get(s!("PdhAddEnglishCounterW"))?);
            let collect: PdhCollectQueryDataFn = transmute(get(s!("PdhCollectQueryData"))?);
            let get_val: PdhGetFormattedCounterValueFn =
                transmute(get(s!("PdhGetFormattedCounterValue"))?);
            let get_arr: PdhGetFormattedCounterArrayWFn =
                transmute(get(s!("PdhGetFormattedCounterArrayW"))?);
            let close: PdhCloseQueryFn = transmute(get(s!("PdhCloseQuery"))?);

            let mut query: *mut c_void = null_mut();
            if open_q(null(), 0, &mut query) != 0 || query.is_null() {
                return None;
            }

            let add_opt = |path: &str| -> *mut c_void {
                let wide = to_wide(path);
                let mut h: *mut c_void = null_mut();
                if add_c(query, wide.as_ptr(), 0, &mut h) == 0 {
                    h
                } else {
                    null_mut()
                }
            };

            let c_cpu_perf = add_opt("\\Processor Information(_Total)\\% Processor Performance");
            let c_thermal = add_opt("\\Thermal Zone Information(*)\\Temperature");
            let c_gpu_util = add_opt("\\GPU Engine(*)\\Utilization Percentage");
            let c_gpu_vram = add_opt("\\GPU Adapter Memory(*)\\Dedicated Usage");
            // 仅统计 Local Usage（真实专用显存占用），避免 Dedicated/Total Committed 虚高累加
            let c_gpu_proc_mem = add_opt("\\GPU Process Memory(*)\\Local Usage");

            // 首次预热采样（速率型计数器需要两次采样才能产出有效值）
            let primed = collect(query) == 0;

            Some(Self {
                query,
                c_cpu_perf,
                c_thermal,
                c_gpu_util,
                c_gpu_vram,
                c_gpu_proc_mem,
                collect,
                get_val,
                get_arr,
                close,
                primed,
                arr_scratch: Vec::new(),
            })
        }
    }

    fn sample(&mut self, primary_luid: Option<(i32, u32)>, vram_cap_bytes: u64) -> PdhSample {
        let mut out = PdhSample {
            cpu_perf_pct: None,
            acpi_temp_c: None,
            gpu_util_pct: None,
            gpu_vram_used_bytes: 0,
            per_pid_gpu_util: HashMap::new(),
            per_pid_gpu_vram: HashMap::new(),
        };

        if unsafe { (self.collect)(self.query) } != 0 {
            return out;
        }
        if !self.primed {
            self.primed = true;
            return out;
        }

        // 1. CPU 动态性能百分比（用于乘以基准频率得到精确实时 GHz）
        if !self.c_cpu_perf.is_null() {
            let mut v = PdhFmtCounterValue {
                c_status: 0,
                double_value: 0.0,
            };
            if unsafe { (self.get_val)(self.c_cpu_perf, PDH_FMT_DOUBLE, null_mut(), &mut v) } == 0
                && v.c_status == 0
                && v.double_value.is_finite()
                && v.double_value > 0.0
            {
                out.cpu_perf_pct = Some(v.double_value);
            }
        }

        // 2. ACPI 热区温度（开尔文转摄氏度；仅在主板开放有效传感器时产出，绝不造假）
        if !self.c_thermal.is_null() {
            let mut max_c: Option<f32> = None;
            self.read_counter_array(self.c_thermal, |_, val| {
                if val > 298.15 && val < 398.15 {
                    let c = (val - 273.15) as f32;
                    max_c = Some(max_c.map_or(c, |m| m.max(c)));
                }
            });
            out.acpi_temp_c = max_c;
        }

        // 3. GPU 引擎利用率：汇总总占比并按实例名 pid_<PID>_ 拆解单进程真实 GPU %
        if !self.c_gpu_util.is_null() {
            let mut sum = 0.0f64;
            let mut any = false;
            let mut by_pid: HashMap<u32, f32> = HashMap::new();
            self.read_counter_array(self.c_gpu_util, |name_ptr, val| {
                if val.is_finite() && val >= 0.0 && val <= 100.0 {
                    sum += val;
                    any = true;
                    if val > 0.0 {
                        if let Some(pid) = parse_pdh_pid(name_ptr) {
                            let e = by_pid.entry(pid).or_insert(0.0);
                            *e = (*e + val as f32).min(100.0);
                        }
                    }
                }
            });
            if any {
                out.gpu_util_pct = Some(sum.clamp(0.0, 100.0) as f32);
            }
            out.per_pid_gpu_util = by_pid;
        }

        // 4. GPU 专用显存已用总字节
        if !self.c_gpu_vram.is_null() {
            let mut max_vram = 0u64;
            self.read_counter_array(self.c_gpu_vram, |_, val| {
                if val.is_finite() && val > 0.0 {
                    max_vram = max_vram.max(val as u64);
                }
            });
            out.gpu_vram_used_bytes = max_vram;
        }

        // 5. 单进程真实专用显存占用（仅统计 Local Usage，优先匹配主显卡 LUID 并校验合理上限）
        if !self.c_gpu_proc_mem.is_null() {
            let mut primary_by_pid: HashMap<u32, u64> = HashMap::new();
            let mut fallback_by_pid: HashMap<u32, u64> = HashMap::new();
            let cap_f64 = vram_cap_bytes as f64;
            self.read_counter_array(self.c_gpu_proc_mem, |name_ptr, val| {
                if val.is_finite() && val > 0.0 && val <= cap_f64 {
                    if let Some(pid) = parse_pdh_pid(name_ptr) {
                        let bytes = val as u64;
                        let is_primary = match (primary_luid, parse_pdh_luid(name_ptr)) {
                            (Some((ph, pl)), Some((ih, il))) => ph == ih && pl == il,
                            _ => false,
                        };
                        if is_primary {
                            let e = primary_by_pid.entry(pid).or_insert(0);
                            *e = (*e).max(bytes);
                        } else {
                            let e = fallback_by_pid.entry(pid).or_insert(0);
                            *e = (*e).max(bytes);
                        }
                    }
                }
            });
            out.per_pid_gpu_vram = if !primary_by_pid.is_empty() {
                primary_by_pid
            } else {
                fallback_by_pid
            };
        }

        out
    }

    fn read_counter_array<F: FnMut(*const u16, f64)>(&mut self, counter: *mut c_void, mut cb: F) {
        let mut buf_size: u32 = 0;
        let mut item_count: u32 = 0;
        let first = unsafe {
            (self.get_arr)(
                counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                null_mut(),
            )
        };
        if first != PDH_MORE_DATA || buf_size == 0 || buf_size > 8 * 1024 * 1024 {
            return;
        }

        let need_u64s = (buf_size as usize + 64).div_ceil(size_of::<u64>());
        if self.arr_scratch.len() < need_u64s {
            self.arr_scratch.resize(need_u64s, 0);
        }
        let mut actual_bytes = (self.arr_scratch.len() * size_of::<u64>()) as u32;
        item_count = 0;
        let status = unsafe {
            (self.get_arr)(
                counter,
                PDH_FMT_DOUBLE,
                &mut actual_bytes,
                &mut item_count,
                self.arr_scratch.as_mut_ptr() as *mut PdhFmtCounterValueItemW,
            )
        };
        if status != 0 || item_count == 0 {
            return;
        }

        let max_items = (self.arr_scratch.len() * size_of::<u64>())
            / size_of::<PdhFmtCounterValueItemW>();
        let safe_count = (item_count as usize).min(max_items);
        let items = unsafe {
            std::slice::from_raw_parts(
                self.arr_scratch.as_ptr() as *const PdhFmtCounterValueItemW,
                safe_count,
            )
        };
        for it in items {
            if it.fmt_value.c_status == 0 {
                cb(it.sz_name as *const u16, it.fmt_value.double_value);
            }
        }
    }
}

/// 零分配解析 PDH GPU 实例名中的 PID（格式如 `pid_12345_luid_0x...`）
fn parse_pdh_pid(name_ptr: *const u16) -> Option<u32> {
    if name_ptr.is_null() {
        return None;
    }
    unsafe {
        // 检查前缀 "pid_"
        if *name_ptr != b'p' as u16
            || *name_ptr.add(1) != b'i' as u16
            || *name_ptr.add(2) != b'd' as u16
            || *name_ptr.add(3) != b'_' as u16
        {
            return None;
        }
        let mut idx = 4usize;
        let mut pid: u32 = 0;
        let mut digits = 0usize;
        while idx < 16 {
            let c = *name_ptr.add(idx);
            if c >= b'0' as u16 && c <= b'9' as u16 {
                pid = pid.saturating_mul(10).saturating_add((c - b'0' as u16) as u32);
                digits += 1;
                idx += 1;
            } else {
                break;
            }
        }
        if digits > 0 && pid > 0 {
            Some(pid)
        } else {
            None
        }
    }
}

/// 解析 PDH GPU 实例名中的适配器 LUID（格式如 `pid_12345_luid_0x00000000_0x00012345_phys_0`）
fn parse_pdh_luid(name_ptr: *const u16) -> Option<(i32, u32)> {
    if name_ptr.is_null() {
        return None;
    }
    let mut len = 0usize;
    unsafe {
        while len < 160 && *name_ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(name_ptr, len);
        let s = String::from_utf16_lossy(slice);
        let rest = s.split("_luid_").nth(1)?;
        let mut parts = rest.split('_');
        let hi_str = parts.next()?;
        let lo_str = parts.next()?;
        let hi_hex = hi_str.strip_prefix("0x").or_else(|| hi_str.strip_prefix("0X"))?;
        let lo_hex = lo_str.strip_prefix("0x").or_else(|| lo_str.strip_prefix("0X"))?;
        let hi = u32::from_str_radix(hi_hex, 16).ok()? as i32;
        let lo = u32::from_str_radix(lo_hex, 16).ok()?;
        Some((hi, lo))
    }
}

impl Drop for PdhMonitor {
    fn drop(&mut self) {
        if !self.query.is_null() {
            unsafe {
                (self.close)(self.query);
            }
            self.query = null_mut();
        }
    }
}

// ============================================================================
// 3. 动态 nvml.dll（NVIDIA 显卡精准温度、核心频率、显存、利用率）
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlMemory {
    total: u64,
    free: u64,
    used: u64,
}

type NvmlInitFn = unsafe extern "C" fn() -> i32;
type NvmlShutdownFn = unsafe extern "C" fn() -> i32;
type NvmlDeviceGetCountFn = unsafe extern "C" fn(*mut u32) -> i32;
type NvmlDeviceGetHandleByIndexFn = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
type NvmlDeviceGetNameFn = unsafe extern "C" fn(*mut c_void, *mut u8, u32) -> i32;
type NvmlDeviceGetUtilFn = unsafe extern "C" fn(*mut c_void, *mut NvmlUtilization) -> i32;
type NvmlDeviceGetMemFn = unsafe extern "C" fn(*mut c_void, *mut NvmlMemory) -> i32;
type NvmlDeviceGetTempFn = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;
type NvmlDeviceGetClockFn = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;
type NvmlDeviceGetPowerFn = unsafe extern "C" fn(*mut c_void, *mut u32) -> i32;
type NvmlDeviceGetFanFn = unsafe extern "C" fn(*mut c_void, *mut u32) -> i32;

struct NvmlSample {
    name: String,
    util_pct: Option<f32>,
    vram_used: u64,
    vram_total: u64,
    temp_c: Option<f32>,
    power_w: Option<f32>,
    fan_pct: Option<u32>,
    clock_mhz: Option<u32>,
    mem_clock_mhz: Option<u32>,
}

struct NvmlMonitor {
    device: *mut c_void,
    name: String,
    shutdown: NvmlShutdownFn,
    get_util: Option<NvmlDeviceGetUtilFn>,
    get_mem: Option<NvmlDeviceGetMemFn>,
    get_temp: Option<NvmlDeviceGetTempFn>,
    get_clock: Option<NvmlDeviceGetClockFn>,
    get_power: Option<NvmlDeviceGetPowerFn>,
    get_fan: Option<NvmlDeviceGetFanFn>,
}

unsafe impl Send for NvmlMonitor {}

impl NvmlMonitor {
    fn open() -> Option<Self> {
        unsafe {
            let mut hmod: HMODULE =
                LoadLibraryExW(w!("nvml.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if hmod.is_null() {
                hmod = LoadLibraryExW(
                    w!("C:\\Program Files\\NVIDIA Corporation\\NVSMI\\nvml.dll"),
                    null_mut(),
                    0,
                );
            }
            if hmod.is_null() {
                return None;
            }
            let get = |name: PCSTR| GetProcAddress(hmod, name).map(|f| f as *const c_void);
            let init: NvmlInitFn =
                transmute(get(s!("nvmlInit_v2")).or_else(|| get(s!("nvmlInit")))?);
            let shutdown: NvmlShutdownFn = transmute(get(s!("nvmlShutdown"))?);
            let get_count: NvmlDeviceGetCountFn = transmute(
                get(s!("nvmlDeviceGetCount_v2")).or_else(|| get(s!("nvmlDeviceGetCount")))?,
            );
            let get_handle: NvmlDeviceGetHandleByIndexFn = transmute(
                get(s!("nvmlDeviceGetHandleByIndex_v2"))
                    .or_else(|| get(s!("nvmlDeviceGetHandleByIndex")))?,
            );

            if init() != 0 {
                return None;
            }

            let mut count: u32 = 0;
            if get_count(&mut count) != 0 || count == 0 {
                shutdown();
                return None;
            }

            let mut device: *mut c_void = null_mut();
            if get_handle(0, &mut device) != 0 || device.is_null() {
                shutdown();
                return None;
            }

            let name = if let Some(p) = get(s!("nvmlDeviceGetName")) {
                let f: NvmlDeviceGetNameFn = transmute(p);
                let mut buf = [0u8; 96];
                if f(device, buf.as_mut_ptr(), buf.len() as u32) == 0 {
                    let nul = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
                    String::from_utf8_lossy(&buf[..nul]).trim().to_owned()
                } else {
                    String::new()
                }
            } else {
                String::new()
            };

            Some(Self {
                device,
                name,
                shutdown,
                get_util: get(s!("nvmlDeviceGetUtilizationRates")).map(|p| transmute(p)),
                get_mem: get(s!("nvmlDeviceGetMemoryInfo")).map(|p| transmute(p)),
                get_temp: get(s!("nvmlDeviceGetTemperature")).map(|p| transmute(p)),
                get_clock: get(s!("nvmlDeviceGetClockInfo")).map(|p| transmute(p)),
                get_power: get(s!("nvmlDeviceGetPowerUsage")).map(|p| transmute(p)),
                get_fan: get(s!("nvmlDeviceGetFanSpeed")).map(|p| transmute(p)),
            })
        }
    }

    fn sample(&self) -> NvmlSample {
        let mut util_pct = None;
        let mut vram_used = 0u64;
        let mut vram_total = 0u64;
        let mut temp_c = None;
        let mut power_w = None;
        let mut fan_pct = None;
        let mut clock_mhz = None;
        let mut mem_clock_mhz = None;

        unsafe {
            if let Some(f) = self.get_util {
                let mut u = NvmlUtilization::default();
                if f(self.device, &mut u) == 0 {
                    util_pct = Some((u.gpu as f32).clamp(0.0, 100.0));
                }
            }
            if let Some(f) = self.get_mem {
                let mut m = NvmlMemory::default();
                if f(self.device, &mut m) == 0 {
                    vram_used = m.used;
                    vram_total = m.total;
                }
            }
            if let Some(f) = self.get_temp {
                let mut t: u32 = 0;
                // NVML_TEMPERATURE_GPU = 0
                if f(self.device, 0, &mut t) == 0 && t > 0 && t < 130 {
                    temp_c = Some(t as f32);
                }
            }
            if let Some(f) = self.get_power {
                let mut mw: u32 = 0;
                if f(self.device, &mut mw) == 0 && mw > 0 && mw < 1_500_000 {
                    power_w = Some(mw as f32 / 1000.0);
                }
            }
            if let Some(f) = self.get_fan {
                let mut fan: u32 = 0;
                if f(self.device, &mut fan) == 0 && fan <= 100 {
                    fan_pct = Some(fan);
                }
            }
            if let Some(f) = self.get_clock {
                let mut c: u32 = 0;
                // NVML_CLOCK_GRAPHICS = 0
                if f(self.device, 0, &mut c) == 0 && c > 0 {
                    clock_mhz = Some(c);
                }
                let mut mc: u32 = 0;
                // NVML_CLOCK_MEM = 2
                if f(self.device, 2, &mut mc) == 0 && mc > 0 {
                    mem_clock_mhz = Some(mc);
                }
            }
        }

        NvmlSample {
            name: self.name.clone(),
            util_pct,
            vram_used,
            vram_total,
            temp_c,
            power_w,
            fan_pct,
            clock_mhz,
            mem_clock_mhz,
        }
    }
}

impl Drop for NvmlMonitor {
    fn drop(&mut self) {
        unsafe {
            (self.shutdown)();
        }
    }
}

// ============================================================================
// 4. 动态 dxgi.dll + gdi32.dll D3DKMTQueryAdapterInfo（通用显卡型号/总显存/温度互补）
// ============================================================================

#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[repr(C)]
struct DxgiAdapterDesc1 {
    description: [u16; 128],
    vendor_id: u32,
    device_id: u32,
    sub_sys_id: u32,
    revision: u32,
    dedicated_video_memory: usize,
    dedicated_system_memory: usize,
    shared_system_memory: usize,
    adapter_luid: LUID,
    flags: u32,
}

struct DxgiGpuAdapter {
    description: String,
    dedicated_vram_bytes: u64,
    luid: LUID,
}

type CreateDxgiFactory1Fn = unsafe extern "system" fn(*const Guid, *mut *mut c_void) -> i32;
type ComReleaseFn = unsafe extern "system" fn(*mut c_void) -> u32;
type DxgiEnumAdapters1Fn = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32;
type DxgiGetDesc1Fn = unsafe extern "system" fn(*mut c_void, *mut DxgiAdapterDesc1) -> i32;

fn query_primary_dxgi_adapter() -> Option<DxgiGpuAdapter> {
    unsafe {
        let hmod = LoadLibraryExW(w!("dxgi.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if hmod.is_null() {
            return None;
        }
        let create_fn: CreateDxgiFactory1Fn =
            transmute(GetProcAddress(hmod, s!("CreateDXGIFactory1"))? as *const c_void);

        // IID_IDXGIFactory1: {770aae78-f26f-4dba-a829-253c83d1b387}
        let iid = Guid {
            data1: 0x770a_ae78,
            data2: 0xf26f,
            data3: 0x4dba,
            data4: [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
        };

        let mut factory: *mut c_void = null_mut();
        if create_fn(&iid, &mut factory) != 0 || factory.is_null() {
            return None;
        }

        let factory_vtbl = *(factory as *const *const *const c_void);
        let factory_release: ComReleaseFn = transmute(*factory_vtbl.add(2));
        let enum_adapters1: DxgiEnumAdapters1Fn = transmute(*factory_vtbl.add(12));

        let mut best: Option<DxgiGpuAdapter> = None;

        for idx in 0..8u32 {
            let mut adapter: *mut c_void = null_mut();
            if enum_adapters1(factory, idx, &mut adapter) != 0 || adapter.is_null() {
                break;
            }

            let adapter_vtbl = *(adapter as *const *const *const c_void);
            let adapter_release: ComReleaseFn = transmute(*adapter_vtbl.add(2));
            let get_desc1: DxgiGetDesc1Fn = transmute(*adapter_vtbl.add(10));

            let mut desc: DxgiAdapterDesc1 = std::mem::zeroed();
            if get_desc1(adapter, &mut desc) == 0 {
                // 跳过 Microsoft Basic Render Driver (DXGI_ADAPTER_FLAG_SOFTWARE = 2)
                if (desc.flags & 2) == 0 {
                    let nul = desc
                        .description
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(desc.description.len());
                    let name = String::from_utf16_lossy(&desc.description[..nul])
                        .trim()
                        .to_owned();
                    let vram = desc.dedicated_video_memory as u64;
                    let take = match &best {
                        None => true,
                        Some(cur) => vram > cur.dedicated_vram_bytes,
                    };
                    if take {
                        best = Some(DxgiGpuAdapter {
                            description: name,
                            dedicated_vram_bytes: vram,
                            luid: desc.adapter_luid,
                        });
                    }
                }
            }

            adapter_release(adapter);
        }

        factory_release(factory);
        best
    }
}

#[repr(C)]
struct D3dkmtOpenAdapterFromLuid {
    adapter_luid: LUID,
    h_adapter: u32,
}

#[repr(C)]
struct D3dkmtCloseAdapter {
    h_adapter: u32,
}

#[repr(C)]
struct D3dkmtQueryAdapterInfo {
    h_adapter: u32,
    query_type: u32,
    p_private_driver_data: *mut c_void,
    private_driver_data_size: u32,
}

#[repr(C)]
#[derive(Default)]
struct D3dkmtAdapterPerfData {
    physical_adapter_index: u32,
    memory_frequency: u64,
    max_memory_frequency: u64,
    max_memory_frequency_oc: u64,
    memory_bandwidth: u64,
    pcie_bandwidth: u64,
    fan_rpm: u32,
    power: u32,
    temperature: i32, // 0.1 °C 单位
    power_state_override: u8,
}

type D3dkmtOpenAdapterFromLuidFn =
    unsafe extern "system" fn(*mut D3dkmtOpenAdapterFromLuid) -> NTSTATUS;
type D3dkmtQueryAdapterInfoFn = unsafe extern "system" fn(*mut D3dkmtQueryAdapterInfo) -> NTSTATUS;
type D3dkmtCloseAdapterFn = unsafe extern "system" fn(*const D3dkmtCloseAdapter) -> NTSTATUS;

struct D3dkmtApi {
    open_luid: D3dkmtOpenAdapterFromLuidFn,
    query_info: D3dkmtQueryAdapterInfoFn,
    close: D3dkmtCloseAdapterFn,
}

impl D3dkmtApi {
    fn load() -> Option<Self> {
        unsafe {
            let hmod = GetModuleHandleW(w!("gdi32.dll"));
            if hmod.is_null() {
                return None;
            }
            let get = |name: PCSTR| GetProcAddress(hmod, name).map(|f| f as *const c_void);
            Some(Self {
                open_luid: transmute(get(s!("D3DKMTOpenAdapterFromLuid"))?),
                query_info: transmute(get(s!("D3DKMTQueryAdapterInfo"))?),
                close: transmute(get(s!("D3DKMTCloseAdapter"))?),
            })
        }
    }

    fn query_perf_data(&self, luid: LUID) -> Option<(Option<f32>, Option<u32>)> {
        unsafe {
            let mut open = D3dkmtOpenAdapterFromLuid {
                adapter_luid: luid,
                h_adapter: 0,
            };
            if (self.open_luid)(&mut open) != 0 || open.h_adapter == 0 {
                return None;
            }

            let mut perf = D3dkmtAdapterPerfData::default();
            let mut q = D3dkmtQueryAdapterInfo {
                h_adapter: open.h_adapter,
                query_type: 62, // KMTQAITYPE_ADAPTERPERFDATA
                p_private_driver_data: &mut perf as *mut D3dkmtAdapterPerfData as *mut c_void,
                private_driver_data_size: size_of::<D3dkmtAdapterPerfData>() as u32,
            };
            let st = (self.query_info)(&mut q);
            let close_arg = D3dkmtCloseAdapter {
                h_adapter: open.h_adapter,
            };
            (self.close)(&close_arg);

            if st != 0 {
                return None;
            }

            let temp_c = if perf.temperature > 0 && perf.temperature < 1300 {
                Some(perf.temperature as f32 / 10.0)
            } else {
                None
            };
            let mem_mhz = if perf.memory_frequency >= 100_000_000 {
                Some((perf.memory_frequency / 1_000_000) as u32)
            } else {
                None
            };
            Some((temp_c, mem_mhz))
        }
    }
}
