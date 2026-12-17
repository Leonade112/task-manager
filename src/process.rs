use std::collections::{HashMap, HashSet};
use std::mem::{align_of, size_of};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{
    GetLastError, ERROR_ACCESS_DENIED, ERROR_MORE_DATA, FALSE, HWND, LPARAM, RECT, TRUE,
};
use windows_sys::Win32::System::Services::{
    EnumServicesStatusExW, OpenSCManagerW, ENUM_SERVICE_STATUS_PROCESSW, SC_ENUM_PROCESS_INFO,
    SC_MANAGER_ENUMERATE_SERVICE, SERVICE_ACTIVE, SERVICE_WIN32,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindow, GetWindowLongW, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    GWL_EXSTYLE, GW_OWNER, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

use crate::actions::set_eco_mode;
use crate::hardware::HardwareMonitor;
use crate::pawnio::PawnIoStatus;
use crate::rules::is_windows_dir_path;
use crate::startup::{StartupIndex, StartupMatch};
use crate::tags::{apply_tags_all, is_core_protected};
use crate::win_api::{
    compute_uptime_secs, current_local_hms, current_system_filetime_u64, from_wide_ptr,
    get_logical_cpu_count, get_system_uptime_secs, is_terminate_access_denied, is_window_cloaked,
    open_process_limited, open_process_with_access, query_file_description, query_performance_info,
    query_process_eco_qos, query_process_image_path, query_process_is_critical,
    query_process_session_id, query_system_cpu_times, query_system_memory,
    unicode_string_to_string, NtApi, SafeScHandle, SystemProcessInformation,
};
use windows_sys::Win32::System::Threading::PROCESS_QUERY_LIMITED_INFORMATION;

/// 进程唯一实例标识（PID + 内核创建时间，彻底规避 PID 复用导致的缓存或勾选污染）
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ProcessKey {
    pub pid: u32,
    pub create_time: i64,
}

/// 关联到某个进程的 Windows 服务项（部分字段将在第 3/4 步用于规则匹配与列表展示）
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct ServiceEntry {
    pub service_name: String,
    pub display_name: String,
}

/// 性能监控页总览与详情下钻完整遥测快照
#[derive(Clone, Debug, Default)]
pub struct SystemPerfStats {
    pub timestamp_hms: String,
    pub cpu_name: String,
    pub cpu_percent: f32,
    pub per_core_cpu: Vec<f32>,
    pub logical_cpus: u32,
    pub physical_cores: u32,
    pub cpu_sockets: u32,
    pub p_cores: u32,
    pub e_cores: u32,
    pub cpu_l1_bytes: u64,
    pub cpu_l2_bytes: u64,
    pub cpu_l3_bytes: u64,
    pub virtualization_enabled: bool,
    pub system_uptime_secs: u64,
    pub cpu_base_ghz: Option<f32>,
    pub cpu_freq_ghz: Option<f32>,
    pub cpu_temp_c: Option<f32>,
    pub cpu_power_w: Option<f32>,
    pub pawnio_status: PawnIoStatus,
    pub mem_used_bytes: u64,
    pub mem_total_bytes: u64,
    pub mem_load_percent: u32,
    pub commit_used_bytes: u64,
    pub commit_limit_bytes: u64,
    pub mem_cache_bytes: u64,
    pub mem_paged_pool_bytes: u64,
    pub mem_non_paged_pool_bytes: u64,
    pub total_threads: u32,
    pub total_handles: u32,
    pub disk_total_bytes_per_sec: f64,
    pub total_processes: usize,
    pub gpu_name: String,
    pub gpu_util_percent: Option<f32>,
    pub gpu_vram_used_bytes: u64,
    pub gpu_vram_total_bytes: u64,
    pub gpu_temp_c: Option<f32>,
    pub gpu_power_w: Option<f32>,
    pub gpu_fan_percent: Option<u32>,
    pub gpu_clock_mhz: Option<u32>,
    pub gpu_mem_clock_mhz: Option<u32>,
    /// 该采样时刻最耗资源的 Top 1 进程快照（供曲线图悬停波峰溯源气泡显示）
    pub top_cpu_proc: (String, f32),
    pub top_mem_proc: (String, f64),
    pub top_disk_proc: (String, f64),
    pub top_gpu_proc: String,
}

/// 一次完整后台采集结果（系统性能概览 + 全量进程列表 + 网络连接快照）
#[derive(Clone, Debug)]
pub struct CollectResult {
    pub perf: SystemPerfStats,
    pub processes: Vec<ProcessInfo>,
    pub raw_connections: Vec<crate::connections::RawConnection>,
}

/// 单个进程的完整深度采集信息（部分字段将在后续用于排序、筛选与批量操作）
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct ProcessInfo {
    pub pid: u32,
    pub parent_pid: u32,
    pub create_time: i64,
    pub name: String,
    pub session_id: u32,
    pub image_path: String,
    pub file_description: String,
    pub command_line: String,
    pub cpu_percent: f32,
    pub gpu_percent: f32,
    pub gpu_vram_bytes: u64,
    pub disk_bytes_per_sec: f64,
    pub working_set_bytes: u64,
    pub working_set_mb: f64,
    pub private_working_set_bytes: u64,
    pub services: Vec<ServiceEntry>,
    pub has_visible_window: bool,
    pub is_foreground: bool,
    pub window_title: String,
    /// 最后一次处于前台焦点（或拥有可见窗口）的时间点
    pub last_active_instant: Option<Instant>,
    /// 距离最后一次活跃已过去多少秒（当前在前台则为 0；从未拥有可见窗口则为 None）
    pub idle_secs: Option<u64>,
    /// IsProcessCritical 判定结果（系统关键进程，终止会蓝屏）
    pub is_critical: bool,
    /// 内核 PPL/受保护进程（ProcessProtectionInformation 或提权后仍无控制权限）
    pub is_protected_ppl: bool,
    /// 当前是否处于 EcoQoS 效率模式（每次刷新实时查询）
    pub is_eco_qos: bool,
    /// 智能标签 u32 位掩码（零堆分配开销）
    pub tags: u32,
    /// 已运行时长（秒，由当前系统时间减去内核 CreateTime 换算）
    pub uptime_secs: u64,
    /// 后台偷跑雷达标记（无主界面且持续占用 CPU >= 1.5% 或磁盘 >= 500 KB/s）
    pub is_bg_leech: bool,
    /// 命中持久化自动效率规则 (.cfg)
    pub is_auto_rule: bool,
    /// 开机自启溯源记录（注册表 Run/RunOnce、启动文件夹或自启服务）
    pub startup_match: Option<StartupMatch>,
    /// [按软件聚合] 视图的软件家族分组键与友好显示名
    pub group_key: String,
    pub group_label: String,
    /// 命中的规则/浏览器角色中文说明（供列表摘要列展示）
    pub rule_hint: String,
    /// 浏览器精细分类结果（供双语动态渲染）
    pub browser_info: Option<crate::rules::BrowserClassification>,
    /// 父进程名（如 WeChat.exe / Widgets.exe）
    pub parent_name: String,
    /// 父进程友好名称（优先中文文件描述或常见软件名，如“微信 / Steam / Widgets”）
    pub parent_friendly: String,
    /// 同路径或父进程树中正在运行的可见主窗口应用名称（非空表示属于活跃软件子进程）
    pub family_window_owner: String,
}

impl ProcessInfo {
    #[inline]
    pub fn key(&self) -> ProcessKey {
        ProcessKey {
            pid: self.pid,
            create_time: self.create_time,
        }
    }
}

/// 生命周期内不变的进程元数据缓存（大幅降低周期刷新时的磁盘与内核开销）
struct StaticMeta {
    image_path: String,
    file_description: String,
    command_line: String,
    is_critical: bool,
    is_protected_ppl: bool,
}

/// 顶层窗口枚举结果
struct WindowSummary {
    has_visible_window: bool,
    title: String,
}

struct EnumWindowsState {
    by_pid: HashMap<u32, WindowSummary>,
}

/// 进程深度采集器（有状态：维护 CPU/I/O 差值、硬件遥测、开机自启索引、后台偷跑连续计数及自动效率规则）
pub struct ProcessCollector {
    debug_priv_enabled: bool,
    logical_cpus: u32,
    nt_scratch: Vec<u64>,
    prev_sample_at: Option<Instant>,
    prev_sys_times: Option<(u64, u64, u64)>,
    prev_core_times: Vec<(u64, u64, u64)>,
    prev_cpu_100ns: HashMap<ProcessKey, u64>,
    prev_io_bytes: HashMap<ProcessKey, u64>,
    static_meta: HashMap<ProcessKey, StaticMeta>,
    file_desc_cache: HashMap<String, String>,
    last_active_by_pid: HashMap<u32, (Option<i64>, Instant)>,
    current_foreground_pid: u32,
    hw: HardwareMonitor,
    startup_idx: StartupIndex,
    last_startup_scan: Instant,
    startup_dirty: bool,
    bg_leech_streak: HashMap<ProcessKey, u8>,
    auto_rules: HashSet<String>,
    auto_rule_applied: HashSet<ProcessKey>,
}

impl ProcessCollector {
    pub fn new(debug_priv_enabled: bool, initial_auto_rules: HashSet<String>) -> Self {
        let logical_cpus = get_logical_cpu_count();

        Self {
            debug_priv_enabled,
            logical_cpus,
            nt_scratch: Vec::new(),
            prev_sample_at: None,
            prev_sys_times: None,
            prev_core_times: Vec::new(),
            prev_cpu_100ns: HashMap::with_capacity(256),
            prev_io_bytes: HashMap::with_capacity(256),
            static_meta: HashMap::with_capacity(256),
            file_desc_cache: HashMap::with_capacity(128),
            last_active_by_pid: HashMap::with_capacity(64),
            current_foreground_pid: 0,
            hw: HardwareMonitor::new(),
            startup_idx: StartupIndex::scan(),
            last_startup_scan: Instant::now(),
            startup_dirty: false,
            bg_leech_streak: HashMap::with_capacity(64),
            auto_rules: initial_auto_rules,
            auto_rule_applied: HashSet::with_capacity(32),
        }
    }

    pub fn update_auto_rules(&mut self, rules: HashSet<String>) {
        self.auto_rules = rules;
        self.auto_rule_applied.clear();
    }

    pub fn mark_startup_dirty(&mut self) {
        self.startup_dirty = true;
    }

    pub fn retry_pawnio(&mut self) {
        self.hw.retry_pawnio();
    }

    /// 轻量轮询当前前台焦点窗口并刷新其活跃时间戳（即使暂停全量刷新也可单独调用）
    pub fn poll_foreground(&mut self) -> u32 {
        let fg_pid = get_foreground_pid();
        self.current_foreground_pid = fg_pid;
        if fg_pid != 0 {
            let now = Instant::now();
            self.last_active_by_pid
                .entry(fg_pid)
                .and_modify(|(_, ts)| *ts = now)
                .or_insert((None, now));
        }
        fg_pid
    }

    /// 执行一次全量系统性能与进程深度采集
    pub fn collect(&mut self) -> CollectResult {
        let fg_pid = self.poll_foreground();

        // 1. 枚举活动 Windows 服务映射（PID -> 服务名/显示名列表）
        let service_map = collect_active_services();

        // 2. 枚举真实可见且未被 DWM Cloaked 的顶层窗口（PID -> 窗口摘要）
        let window_map = collect_visible_windows();

        // 3. 在同一时刻采集系统 CPU 时间、物理内存、Commit 性能信息、硬件遥测与全量进程内核快照
        let nt = NtApi::get();
        let snap_now = Instant::now();
        let now_ft_u64 = current_system_filetime_u64();
        let timestamp_hms = current_local_hms();
        let cur_sys_times = query_system_cpu_times();
        let cur_core_times = nt.query_processor_performance(self.logical_cpus as usize);
        let (mem_used_bytes, mem_total_bytes, mem_load_percent) = query_system_memory();
        let perf_mem = query_performance_info();
        let system_uptime_secs = get_system_uptime_secs();
        let hw_reading = self.hw.sample();

        // 计算每个逻辑核心的实时利用率（KernelTime 已包含 IdleTime，单核忙碌 = (Kernel - Idle) + User）
        let mut per_core_cpu: Vec<f32> = vec![0.0; self.logical_cpus as usize];
        if let Some(cur_cores) = cur_core_times {
            if self.prev_core_times.len() == cur_cores.len() {
                per_core_cpu.resize(cur_cores.len(), 0.0);
                for (idx, (&(pi, pk, pu), &(ci, ck, cu))) in
                    self.prev_core_times.iter().zip(cur_cores.iter()).enumerate()
                {
                    let di = ci.saturating_sub(pi);
                    let dk = ck.saturating_sub(pk);
                    let du = cu.saturating_sub(pu);
                    let d_total = dk.saturating_add(du);
                    let d_busy = dk.saturating_sub(di).saturating_add(du);
                    per_core_cpu[idx] = if d_total > 0 {
                        (d_busy as f64 / d_total as f64 * 100.0).clamp(0.0, 100.0) as f32
                    } else {
                        0.0
                    };
                }
            }
            self.prev_core_times = cur_cores;
        }

        if self.startup_dirty || snap_now.duration_since(self.last_startup_scan) >= Duration::from_secs(15)
        {
            self.startup_idx = StartupIndex::scan();
            self.last_startup_scan = snap_now;
            self.startup_dirty = false;
        }

        let valid_bytes = match nt.query_system_processes(&mut self.nt_scratch) {
            Ok(len) => len,
            Err(_) => {
                return CollectResult {
                    perf: SystemPerfStats {
                        timestamp_hms,
                        cpu_name: hw_reading.cpu_name,
                        per_core_cpu,
                        logical_cpus: self.logical_cpus,
                        physical_cores: hw_reading.physical_cores,
                        cpu_sockets: hw_reading.cpu_sockets,
                        p_cores: hw_reading.p_cores,
                        e_cores: hw_reading.e_cores,
                        cpu_l1_bytes: hw_reading.cpu_l1_bytes,
                        cpu_l2_bytes: hw_reading.cpu_l2_bytes,
                        cpu_l3_bytes: hw_reading.cpu_l3_bytes,
                        virtualization_enabled: hw_reading.virtualization_enabled,
                        system_uptime_secs,
                        cpu_base_ghz: hw_reading.cpu_base_ghz,
                        cpu_freq_ghz: hw_reading.cpu_freq_ghz,
                        cpu_temp_c: hw_reading.cpu_temp_c,
                        cpu_power_w: hw_reading.cpu_power_w,
                        pawnio_status: hw_reading.pawnio_status,
                        mem_used_bytes,
                        mem_total_bytes,
                        mem_load_percent,
                        commit_used_bytes: perf_mem.commit_used_bytes,
                        commit_limit_bytes: perf_mem.commit_limit_bytes,
                        mem_cache_bytes: perf_mem.system_cache_bytes,
                        mem_paged_pool_bytes: perf_mem.paged_pool_bytes,
                        mem_non_paged_pool_bytes: perf_mem.non_paged_pool_bytes,
                        total_threads: perf_mem.thread_count,
                        total_handles: perf_mem.handle_count,
                        gpu_name: hw_reading.gpu_name,
                        gpu_util_percent: hw_reading.gpu_util_percent,
                        gpu_vram_used_bytes: hw_reading.gpu_vram_used_bytes,
                        gpu_vram_total_bytes: hw_reading.gpu_vram_total_bytes,
                        gpu_temp_c: hw_reading.gpu_temp_c,
                        gpu_power_w: hw_reading.gpu_power_w,
                        gpu_fan_percent: hw_reading.gpu_fan_percent,
                        gpu_clock_mhz: hw_reading.gpu_clock_mhz,
                        gpu_mem_clock_mhz: hw_reading.gpu_mem_clock_mhz,
                        ..Default::default()
                    },
                    processes: Vec::new(),
                    raw_connections: Vec::new(),
                };
            }
        };

        let elapsed_secs = self
            .prev_sample_at
            .map(|prev| snap_now.duration_since(prev).as_secs_f64())
            .unwrap_or(0.0);
        let elapsed_100ns = elapsed_secs * 10_000_000.0;

        // 依据 GetSystemTimes 精确计算系统总 CPU% 与总核时间分母（与 Windows 任务管理器同源）
        let (system_cpu_percent, sys_total_delta_100ns) =
            match (self.prev_sys_times, cur_sys_times) {
                (Some((p_idle, p_kern, p_user)), Some((c_idle, c_kern, c_user))) => {
                    let d_idle = c_idle.saturating_sub(p_idle);
                    let d_kern = c_kern.saturating_sub(p_kern); // kernel 包含 idle
                    let d_user = c_user.saturating_sub(p_user);
                    let d_total = d_kern.saturating_add(d_user);
                    let d_busy = d_total.saturating_sub(d_idle);
                    let pct = if d_total > 0 {
                        (d_busy as f64 / d_total as f64 * 100.0).clamp(0.0, 100.0) as f32
                    } else {
                        0.0
                    };
                    (pct, d_total as f64)
                }
                _ => (0.0, 0.0),
            };

        // 优先采用 GetSystemTimes 的系统总核时间作为分母，回退采用 elapsed_100ns * logical_cpus
        let cpu_denom_100ns = if sys_total_delta_100ns > 1000.0 {
            sys_total_delta_100ns
        } else {
            elapsed_100ns * (self.logical_cpus as f64)
        };

        let mut results = Vec::with_capacity(256);
        let mut next_cpu_100ns = HashMap::with_capacity(self.prev_cpu_100ns.len().max(256));
        let mut next_io_bytes = HashMap::with_capacity(self.prev_io_bytes.len().max(256));
        let mut alive_keys = HashSet::with_capacity(256);
        let mut alive_pids = HashSet::with_capacity(256);
        let mut system_disk_bytes_per_sec = 0.0f64;

        let base_ptr = self.nt_scratch.as_ptr() as *const u8;
        let mut offset = 0usize;

        while offset + size_of::<SystemProcessInformation>() <= valid_bytes {
            if (offset % align_of::<SystemProcessInformation>()) != 0 {
                break;
            }

            let entry = unsafe { &*(base_ptr.add(offset) as *const SystemProcessInformation) };
            let pid = entry.unique_process_id as usize as u32;
            let parent_pid = entry.inherited_from_unique_process_id as usize as u32;
            let create_time = entry.create_time;
            let key = ProcessKey { pid, create_time };

            alive_keys.insert(key);
            alive_pids.insert(pid);

            let name = if pid == 0 {
                "System Idle Process".to_owned()
            } else {
                let decoded = unsafe { unicode_string_to_string(&entry.image_name) };
                if decoded.is_empty() && pid == 4 {
                    "System".to_owned()
                } else {
                    decoded
                }
            };

            // 会话 ID：优先采用快照内字段，并保留 ProcessIdToSessionId 校验兜底
            let session_id = if pid == 0 || pid == 4 {
                0
            } else {
                query_process_session_id(pid).unwrap_or(entry.session_id)
            };

            // 单进程 CPU 时间（100ns 单位）：内核态 + 用户态（PID 0 空闲进程固定 0.0% 防止干扰排序）
            let total_100ns = (entry.kernel_time.max(0) as u64)
                .saturating_add(entry.user_time.max(0) as u64);
            next_cpu_100ns.insert(key, total_100ns);

            let cpu_percent = if pid != 0 && cpu_denom_100ns > 1000.0 {
                if let Some(&prev_total) = self.prev_cpu_100ns.get(&key) {
                    let delta = total_100ns.saturating_sub(prev_total) as f64;
                    ((delta / cpu_denom_100ns) * 100.0).clamp(0.0, 100.0) as f32
                } else {
                    0.0
                }
            } else {
                0.0
            };

            // 单进程磁盘 I/O（复用 SYSTEM_PROCESS_INFORMATION 的 ReadTransferCount + WriteTransferCount）
            let total_io = (entry.read_transfer_count.max(0) as u64)
                .saturating_add(entry.write_transfer_count.max(0) as u64);
            next_io_bytes.insert(key, total_io);

            let disk_bytes_per_sec = if pid != 0 && elapsed_secs > 0.05 {
                if let Some(&prev_io) = self.prev_io_bytes.get(&key) {
                    let delta_bytes = total_io.saturating_sub(prev_io) as f64;
                    let rate = delta_bytes / elapsed_secs;
                    system_disk_bytes_per_sec += rate;
                    rate
                } else {
                    0.0
                }
            } else {
                0.0
            };

            let working_set_bytes = entry.working_set_size as u64;
            let working_set_mb = working_set_bytes as f64 / (1024.0 * 1024.0);
            let private_working_set_bytes = entry.working_set_private_size.max(0) as u64;

            // 静态元数据缓存（完整路径、PE FileDescription、命令行参数、关键/PPL 状态）
            if !self.static_meta.contains_key(&key) {
                let meta = query_static_meta(
                    pid,
                    self.debug_priv_enabled,
                    nt,
                    &mut self.file_desc_cache,
                );
                self.static_meta.insert(key, meta);
            }
            let meta = &self.static_meta[&key];

            // 实时检测 EcoQoS 效率模式（可能被用户或系统动态切换，故不缓存）
            let is_eco_qos = if pid > 4 {
                open_process_limited(pid)
                    .map(|h| query_process_eco_qos(h.as_raw()))
                    .unwrap_or(false)
            } else {
                false
            };

            // 窗口可见性 & 前台活跃/闲置时长追踪
            let win_summary = window_map.get(&pid);
            let has_visible_window = win_summary.map(|w| w.has_visible_window).unwrap_or(false);
            let window_title = win_summary.map(|w| w.title.clone()).unwrap_or_default();
            let is_foreground = pid != 0 && pid == fg_pid;

            let last_active_instant = if is_foreground {
                self.last_active_by_pid
                    .insert(pid, (Some(create_time), snap_now));
                Some(snap_now)
            } else if let Some(entry_ts) = self.last_active_by_pid.get_mut(&pid) {
                match entry_ts.0 {
                    Some(ct) if ct != create_time => {
                        if has_visible_window {
                            *entry_ts = (Some(create_time), snap_now);
                            Some(snap_now)
                        } else {
                            self.last_active_by_pid.remove(&pid);
                            None
                        }
                    }
                    None => {
                        entry_ts.0 = Some(create_time);
                        Some(entry_ts.1)
                    }
                    Some(_) => Some(entry_ts.1),
                }
            } else if has_visible_window {
                self.last_active_by_pid
                    .insert(pid, (Some(create_time), snap_now));
                Some(snap_now)
            } else {
                None
            };

            let idle_secs = if is_foreground {
                Some(0)
            } else {
                last_active_instant.map(|ts| snap_now.saturating_duration_since(ts).as_secs())
            };

            let services = service_map.get(&pid).cloned().unwrap_or_default();
            let svc_names: Vec<String> = services.iter().map(|s| s.service_name.clone()).collect();
            let startup_match = if pid > 4 {
                self.startup_idx
                    .match_process(&name, &meta.image_path, &svc_names)
            } else {
                None
            };
            let uptime_secs = compute_uptime_secs(now_ft_u64, create_time);
            let is_auto_rule = pid > 4 && self.auto_rules.contains(&name.to_ascii_lowercase());
            let gpu_percent = hw_reading
                .per_pid_gpu_util
                .get(&pid)
                .copied()
                .unwrap_or(0.0);
            let gpu_vram_bytes = hw_reading
                .per_pid_gpu_vram
                .get(&pid)
                .copied()
                .unwrap_or(0);

            results.push(ProcessInfo {
                pid,
                parent_pid,
                create_time,
                name,
                session_id,
                image_path: meta.image_path.clone(),
                file_description: meta.file_description.clone(),
                command_line: meta.command_line.clone(),
                cpu_percent,
                gpu_percent,
                gpu_vram_bytes,
                disk_bytes_per_sec,
                working_set_bytes,
                working_set_mb,
                private_working_set_bytes,
                services,
                has_visible_window,
                is_foreground,
                window_title,
                last_active_instant,
                idle_secs,
                is_critical: meta.is_critical,
                is_protected_ppl: meta.is_protected_ppl,
                is_eco_qos,
                tags: 0,
                uptime_secs,
                is_bg_leech: false,
                is_auto_rule,
                startup_match,
                group_key: String::new(),
                group_label: String::new(),
                rule_hint: String::new(),
                browser_info: None,
                parent_name: String::new(),
                parent_friendly: String::new(),
                family_window_owner: String::new(),
            });

            if entry.next_entry_offset == 0 {
                break;
            }
            let next = offset.saturating_add(entry.next_entry_offset as usize);
            if next <= offset {
                break;
            }
            offset = next;
        }

        // 清理已退出进程的历史缓存
        self.prev_sample_at = Some(snap_now);
        self.prev_sys_times = cur_sys_times;
        self.prev_cpu_100ns = next_cpu_100ns;
        self.prev_io_bytes = next_io_bytes;
        self.static_meta.retain(|k, _| alive_keys.contains(k));
        self.bg_leech_streak.retain(|k, _| alive_keys.contains(k));
        self.auto_rule_applied.retain(|k| alive_keys.contains(k));
        self.last_active_by_pid
            .retain(|pid, _| alive_pids.contains(pid));
        if self.file_desc_cache.len() > 2048 {
            self.file_desc_cache.clear();
        }

        // 4. 父进程映射、同族主窗口关联与软件家族分组
        enrich_process_family(&mut results);

        // 5. [后台偷跑] 雷达连续检测（无可见主界面、非活跃同族子进程、持续 CPU >= 1.5% 或 磁盘 >= 500 KB/s）
        let self_pid = std::process::id();
        for p in results.iter_mut() {
            let key = p.key();
            let candidate = p.pid > 4
                && p.pid != self_pid
                && !p.is_critical
                && !p.is_protected_ppl
                && !p.has_visible_window
                && p.family_window_owner.is_empty();
            let active_burn = p.cpu_percent >= 1.5 || p.disk_bytes_per_sec >= 500.0 * 1024.0;
            let heavy_burn = p.cpu_percent >= 4.0 || p.disk_bytes_per_sec >= 2.0 * 1024.0 * 1024.0;
            if candidate && active_burn {
                let streak = self.bg_leech_streak.entry(key).or_insert(0);
                *streak = streak.saturating_add(1);
                if *streak >= 2 || heavy_burn {
                    p.is_bg_leech = true;
                }
            } else {
                self.bg_leech_streak.remove(&key);
            }
        }

        // 6. 统一计算 u32 位掩码智能标签
        apply_tags_all(&mut results);

        // 7. 持久化自动效率模式规则执行（后台及托盘常驻期间持续生效，跳过核心保护与自身）
        for p in results.iter_mut() {
            if p.is_auto_rule
                && p.pid != self_pid
                && !is_core_protected(p.tags)
                && !p.is_eco_qos
            {
                let key = p.key();
                if self.auto_rule_applied.insert(key) && set_eco_mode(p.pid, true).is_ok() {
                    p.is_eco_qos = true;
                    p.tags |= crate::tags::TAG_ECO_QOS;
                }
            }
        }

        // 8. 计算该时刻 Top 1 资源最忙进程（用于曲线图鼠标悬停波峰溯源气泡）
        let top_cpu_proc = results
            .iter()
            .filter(|p| p.pid != 0)
            .max_by(|a, b| a.cpu_percent.total_cmp(&b.cpu_percent))
            .map(|p| (p.name.clone(), p.cpu_percent))
            .unwrap_or_else(|| ("-".to_owned(), 0.0));
        let top_mem_proc = results
            .iter()
            .filter(|p| p.pid != 0)
            .max_by(|a, b| a.working_set_bytes.cmp(&b.working_set_bytes))
            .map(|p| (p.name.clone(), p.working_set_mb))
            .unwrap_or_else(|| ("-".to_owned(), 0.0));
        let top_disk_proc = results
            .iter()
            .filter(|p| p.pid != 0)
            .max_by(|a, b| a.disk_bytes_per_sec.total_cmp(&b.disk_bytes_per_sec))
            .map(|p| (p.name.clone(), p.disk_bytes_per_sec))
            .unwrap_or_else(|| ("-".to_owned(), 0.0));
        let has_real_gpu_util = results.iter().any(|p| p.pid > 4 && p.gpu_percent >= 0.5);
        let has_real_gpu_vram = results.iter().any(|p| p.pid > 4 && p.gpu_vram_bytes > 0);
        let top_gpu_proc = if has_real_gpu_util {
            results
                .iter()
                .filter(|p| p.pid > 4 && p.gpu_percent > 0.0)
                .max_by(|a, b| {
                    a.gpu_percent
                        .total_cmp(&b.gpu_percent)
                        .then_with(|| a.gpu_vram_bytes.cmp(&b.gpu_vram_bytes))
                })
                .map(|p| {
                    if p.gpu_vram_bytes > 0 {
                        format!(
                            "{} ({:.1}% · {:.0}MB显存)",
                            p.name,
                            p.gpu_percent,
                            p.gpu_vram_bytes as f64 / (1024.0 * 1024.0)
                        )
                    } else {
                        format!("{} ({:.1}%)", p.name, p.gpu_percent)
                    }
                })
                .unwrap_or_else(|| "-".to_owned())
        } else if has_real_gpu_vram {
            results
                .iter()
                .filter(|p| p.pid > 4 && p.gpu_vram_bytes > 0)
                .max_by(|a, b| a.gpu_vram_bytes.cmp(&b.gpu_vram_bytes))
                .map(|p| {
                    format!(
                        "{} ({:.0} MB 显存)",
                        p.name,
                        p.gpu_vram_bytes as f64 / (1024.0 * 1024.0)
                    )
                })
                .unwrap_or_else(|| "-".to_owned())
        } else {
            results
                .iter()
                .filter(|p| {
                    p.pid > 4
                        && (p.command_line.to_ascii_lowercase().contains("gpu-process")
                            || p.name.eq_ignore_ascii_case("dwm.exe")
                            || p.has_visible_window)
                })
                .max_by(|a, b| a.working_set_bytes.cmp(&b.working_set_bytes))
                .map(|p| format!("{} ({:.0} MB)", p.name, p.working_set_mb))
                .unwrap_or_else(|| "-".to_owned())
        };

        let perf = SystemPerfStats {
            timestamp_hms,
            cpu_name: hw_reading.cpu_name,
            cpu_percent: system_cpu_percent,
            per_core_cpu,
            logical_cpus: self.logical_cpus,
            physical_cores: hw_reading.physical_cores,
            cpu_sockets: hw_reading.cpu_sockets,
            p_cores: hw_reading.p_cores,
            e_cores: hw_reading.e_cores,
            cpu_l1_bytes: hw_reading.cpu_l1_bytes,
            cpu_l2_bytes: hw_reading.cpu_l2_bytes,
            cpu_l3_bytes: hw_reading.cpu_l3_bytes,
            virtualization_enabled: hw_reading.virtualization_enabled,
            system_uptime_secs,
            cpu_base_ghz: hw_reading.cpu_base_ghz,
            cpu_freq_ghz: hw_reading.cpu_freq_ghz,
            cpu_temp_c: hw_reading.cpu_temp_c,
            cpu_power_w: hw_reading.cpu_power_w,
            pawnio_status: hw_reading.pawnio_status,
            mem_used_bytes,
            mem_total_bytes,
            mem_load_percent,
            commit_used_bytes: perf_mem.commit_used_bytes,
            commit_limit_bytes: perf_mem.commit_limit_bytes,
            mem_cache_bytes: perf_mem.system_cache_bytes,
            mem_paged_pool_bytes: perf_mem.paged_pool_bytes,
            mem_non_paged_pool_bytes: perf_mem.non_paged_pool_bytes,
            total_threads: perf_mem.thread_count,
            total_handles: perf_mem.handle_count,
            disk_total_bytes_per_sec: system_disk_bytes_per_sec,
            total_processes: results.len(),
            gpu_name: hw_reading.gpu_name,
            gpu_util_percent: hw_reading.gpu_util_percent,
            gpu_vram_used_bytes: hw_reading.gpu_vram_used_bytes,
            gpu_vram_total_bytes: hw_reading.gpu_vram_total_bytes,
            gpu_temp_c: hw_reading.gpu_temp_c,
            gpu_power_w: hw_reading.gpu_power_w,
            gpu_fan_percent: hw_reading.gpu_fan_percent,
            gpu_clock_mhz: hw_reading.gpu_clock_mhz,
            gpu_mem_clock_mhz: hw_reading.gpu_mem_clock_mhz,
            top_cpu_proc,
            top_mem_proc,
            top_disk_proc,
            top_gpu_proc,
        };

        let raw_connections = crate::connections::collect_raw_connections();

        CollectResult {
            perf,
            processes: results,
            raw_connections,
        }
    }
}

/// 常见通用系统/桌面启动器进程：遍历父进程树时遇到它们立即停止，避免将所有桌面软件误判为 explorer 子进程
fn is_shell_or_generic_host(name: &str) -> bool {
    const BARRIERS: &[&str] = &[
        "explorer.exe",
        "services.exe",
        "svchost.exe",
        "wininit.exe",
        "winlogon.exe",
        "userinit.exe",
        "sihost.exe",
        "taskhostw.exe",
        "smss.exe",
        "csrss.exe",
        "lsass.exe",
        "cmd.exe",
        "powershell.exe",
        "pwsh.exe",
        "conhost.exe",
        "wt.exe",
        "WindowsTerminal.exe",
        "RuntimeBroker.exe",
        "ApplicationFrameHost.exe",
        "SearchHost.exe",
        "StartMenuExperienceHost.exe",
        "Taskmgr.exe",
        "dllhost.exe",
        "rundll32.exe",
        "msiexec.exe",
        "WmiPrvSE.exe",
        "System",
        "System Idle Process",
    ];
    BARRIERS.iter().any(|b| b.eq_ignore_ascii_case(name))
}

/// 将常见软件进程名/目录名映射为更易读的中文/简洁应用名
fn known_brand_label(token_lower: &str) -> Option<&'static str> {
    match token_lower {
        "wechat" | "wechat.exe" | "weixin" | "weixin.exe" | "wechatappex.exe" => Some("微信"),
        "qq" | "qq.exe" | "qqnt" => Some("QQ"),
        "douyin" | "douyin.exe" | "douyinhelper.exe" => Some("抖音"),
        "msedge" | "msedge.exe" => Some("Microsoft Edge"),
        "msedgewebview2.exe" => Some("Edge WebView2"),
        "chrome" | "chrome.exe" => Some("Google Chrome"),
        "widgets.exe" | "widgetservice.exe" => Some("Win11 小组件"),
        "steam" | "steam.exe" | "steamwebhelper.exe" | "steamservice.exe" => Some("Steam"),
        "code" | "code.exe" => Some("VS Code"),
        "antigravity" | "antigravity.exe" => Some("Antigravity"),
        "uu" | "uu.exe" | "uu_launcher.exe" | "uu_helper.exe" => Some("UU加速器"),
        "dingtalk" | "dingtalk.exe" => Some("钉钉"),
        "feishu" | "feishu.exe" | "lark" | "lark.exe" => Some("飞书"),
        "cloudmusic" | "cloudmusic.exe" => Some("网易云音乐"),
        "qqmusic" | "qqmusic.exe" | "qmbrowser.exe" => Some("QQ音乐"),
        "wps" | "wps.exe" | "et.exe" | "wpp.exe" => Some("WPS Office"),
        "bilibili" | "bilibili.exe" => Some("哔哩哔哩"),
        "youtu" | "youtu.exe" | "youtucore.exe" => Some("YouTu"),
        "searchhost.exe" => Some("Windows 搜索"),
        "phoneexperiencehost.exe" => Some("手机连接"),
        _ => None,
    }
}

/// 将聚合软件家族显示名按界面语言本地化
pub fn localize_family_label(label: &str, lang: crate::i18n::Lang) -> String {
    match lang {
        crate::i18n::Lang::ZhCn => label.to_owned(),
        crate::i18n::Lang::EnUs => match label {
            "微信" => "WeChat".to_owned(),
            "抖音" => "Douyin".to_owned(),
            "Win11 小组件" => "Win11 Widgets".to_owned(),
            "UU加速器" => "UU Booster".to_owned(),
            "钉钉" => "DingTalk".to_owned(),
            "飞书" => "Feishu".to_owned(),
            "网易云音乐" => "NetEase Cloud Music".to_owned(),
            "QQ音乐" => "QQ Music".to_owned(),
            "哔哩哔哩" => "Bilibili".to_owned(),
            "Windows 搜索" => "Windows Search".to_owned(),
            "手机连接" => "Phone Link".to_owned(),
            "Windows 服务宿主 (svchost)" => "Windows Service Host (svchost)".to_owned(),
            other => other.to_owned(),
        },
    }
}

fn friendly_app_label(p: &ProcessInfo) -> String {
    let lower = p.name.to_ascii_lowercase();
    if let Some(cn) = known_brand_label(&lower) {
        return cn.to_owned();
    }
    if !p.file_description.is_empty() && p.file_description.chars().count() <= 22 {
        return p.file_description.clone();
    }
    p.name
        .strip_suffix(".exe")
        .or_else(|| p.name.strip_suffix(".EXE"))
        .unwrap_or(&p.name)
        .to_owned()
}

/// 识别通用软件安装容器目录（不应作为最终应用名）
fn is_install_container_dir(seg_lower: &str) -> bool {
    matches!(
        seg_lower,
        "program files"
            | "program files (x86)"
            | "programs"
            | "programdata"
            | "applications"
            | "apps"
            | "app"
            | "software"
            | "soft"
            | "tools"
            | "games"
            | "local"
            | "roaming"
            | "locallow"
            | "appdata"
            | "users"
            | "desktop"
            | "downloads"
            | "documents"
            | "windowsapps"
    )
}

/// 识别多产品厂商外层目录（其下一级子目录才是具体软件根目录，避免将同厂商不同软件合并）
fn is_publisher_vendor_dir(seg_lower: &str) -> bool {
    matches!(
        seg_lower,
        "tencent"
            | "netease"
            | "microsoft"
            | "google"
            | "adobe"
            | "jetbrains"
            | "bytedance"
            | "kingsoft"
            | "alibaba"
            | "baidu"
            | "huawei"
            | "xiaomi"
            | "mihoyo"
            | "riot games"
            | "epic games"
            | "blizzard"
            | "ea"
            | "ubisoft"
            | "nvidia corporation"
            | "intel"
            | "amd"
            | "realtek"
            | "logitech"
            | "razer"
            | "360"
            | "sogou"
            | "perfect world"
            | "perfectworld"
    )
}

/// 识别软件内部常见技术子目录或版本号子目录（归组时自动上溯到软件主目录）
fn is_app_internal_subdir(seg_lower: &str) -> bool {
    if matches!(
        seg_lower,
        "bin"
            | "bin64"
            | "bin32"
            | "x64"
            | "x86"
            | "win64"
            | "win32"
            | "amd64"
            | "cef"
            | "chromium"
            | "electron"
            | "browser"
            | "qmbrowser"
            | "webview"
            | "webview2"
            | "resources"
            | "resource"
            | "res"
            | "app"
            | "apps"
            | "application"
            | "core"
            | "client"
            | "server"
            | "service"
            | "services"
            | "daemon"
            | "helper"
            | "helpers"
            | "launcher"
            | "updater"
            | "update"
            | "crashpad"
            | "plugins"
            | "plugin"
            | "extensions"
            | "extension"
            | "xplugin"
            | "runtime"
            | "redist"
            | "lib"
            | "libs"
            | "modules"
            | "native"
            | "tools"
            | "utils"
            | "support"
            | "common"
            | "shared"
            | "data"
            | "engine"
            | "gpu"
            | "render"
            | "renderer"
            | "subprocess"
            | "worker"
            | "workers"
            | "current"
            | "latest"
            | "release"
            | "debug"
            | "dist"
            | "build"
            | "out"
            | "target"
            | "program"
            | "main"
            | "binaries"
            | "win"
    ) {
        return true;
    }

    // 版本号样式子目录：如 `131.0.2903.86`、`app-1.0.9012`、`v2.4.1`、`QQMusic2120.08.15.20`
    let dot_count = seg_lower.bytes().filter(|&b| b == b'.').count();
    let digit_count = seg_lower.bytes().filter(|b| b.is_ascii_digit()).count();
    if dot_count >= 2 && digit_count >= 3 {
        return true;
    }
    if (seg_lower.starts_with("app-") || seg_lower.starts_with("ver") || seg_lower.starts_with('v'))
        && seg_lower
            .as_bytes()
            .iter()
            .any(|b| b.is_ascii_digit())
        && (dot_count >= 1 || seg_lower.starts_with("app-"))
    {
        return true;
    }
    if !seg_lower.is_empty() && digit_count * 10 >= seg_lower.len() * 6 {
        return true;
    }
    false
}

/// 从非 `C:\Windows\` 第三方可执行文件路径中智能提取软件安装根目录
/// 返回 `(归一化根目录键 root:..., 目录显示名)`，确保主程序与 `*launcher`/`*Core`/子浏览器自动归入同一软件组
fn extract_software_root(image_path: &str) -> Option<(String, String)> {
    if image_path.is_empty() || is_windows_dir_path(image_path) {
        return None;
    }
    let normalized = image_path.replace('/', "\\");
    let parts: Vec<&str> = normalized.split('\\').filter(|s| !s.is_empty()).collect();
    // 至少要有 盘符 + 1 层目录 + exe 文件名（3 段）
    if parts.len() < 3 {
        return None;
    }
    let dirs = &parts[..parts.len() - 1];
    let dirs_lower: Vec<String> = dirs.iter().map(|s| s.to_ascii_lowercase()).collect();

    // 规则 A：命中标准安装容器路径，直接定位容器下的应用根层（兼容厂商二级目录，如 Program Files (x86)\Tencent\QQMusic）
    let mut container_end: Option<usize> = None;
    if dirs_lower.len() >= 6
        && dirs_lower[1] == "users"
        && dirs_lower[3] == "appdata"
        && dirs_lower[4] == "local"
        && dirs_lower[5] == "programs"
    {
        container_end = Some(5);
    } else if dirs_lower.len() >= 5
        && dirs_lower[1] == "users"
        && dirs_lower[3] == "appdata"
        && matches!(dirs_lower[4].as_str(), "local" | "roaming" | "locallow")
    {
        container_end = Some(4);
    } else if dirs_lower.len() >= 2
        && matches!(
            dirs_lower[1].as_str(),
            "program files"
                | "program files (x86)"
                | "programdata"
                | "applications"
                | "apps"
                | "software"
                | "soft"
                | "games"
        )
    {
        container_end = Some(1);
    }

    let root_idx = if let Some(c_end) = container_end {
        if c_end + 1 < dirs.len() {
            let mut idx = c_end + 1;
            // 若命中 Temp/Packages 等临时容器则回退常规目录上溯，避免误把无关临时 exe 混为一组
            if matches!(dirs_lower[idx].as_str(), "temp" | "tmp") {
                return None;
            }
            // 若命中 WindowsApps / Common Files / Packages 二级公共容器，向下步进到具体包/软件目录
            if matches!(
                dirs_lower[idx].as_str(),
                "windowsapps" | "common files" | "packages"
            ) {
                if idx + 1 < dirs.len() {
                    idx += 1;
                } else {
                    return None;
                }
            }
            // 若下一层是多产品厂商目录且还有产品子目录，则向下取到产品根目录
            if is_publisher_vendor_dir(&dirs_lower[idx])
                && idx + 1 < dirs.len()
                && !is_app_internal_subdir(&dirs_lower[idx + 1])
            {
                idx += 1;
            }
            idx
        } else {
            return None;
        }
    } else {
        // 规则 B：任意自定义安装目录（如 E:\MyApp\bin\helper.exe），自底向上跳过 bin/cef/resources/版本号 子目录
        let mut idx = dirs.len() - 1;
        while idx > 1 {
            if is_app_internal_subdir(&dirs_lower[idx])
                && !is_install_container_dir(&dirs_lower[idx - 1])
            {
                idx -= 1;
            } else {
                break;
            }
        }
        // 处理双层同名目录（如 D:\MyFolder\YouTu\YouTu\YouTuCore.exe -> 上溯至外层 YouTu）
        if idx > 1
            && dirs_lower[idx] == dirs_lower[idx - 1]
            && !is_install_container_dir(&dirs_lower[idx - 1])
        {
            idx -= 1;
        }
        idx
    };

    if root_idx == 0 || is_install_container_dir(&dirs_lower[root_idx]) {
        return None;
    }

    let root_path_lower = dirs_lower[..=root_idx].join("\\");
    let raw_folder = dirs[root_idx];
    let pretty_label = known_brand_label(&dirs_lower[root_idx])
        .map(str::to_owned)
        .unwrap_or_else(|| raw_folder.to_owned());

    Some((format!("root:{root_path_lower}"), pretty_label))
}

/// 跨目录已知强家族分组（覆盖把子进程分散在 AppData / Program Files 不同目录的常见软件）
fn known_cross_path_family(name_lower: &str) -> Option<(&'static str, &'static str)> {
    match name_lower {
        "msedge.exe" | "microsoftedgeupdate.exe" | "elevation_service.exe" => {
            Some(("family:msedge", "Microsoft Edge"))
        }
        "msedgewebview2.exe" => Some(("family:webview2", "Microsoft Edge WebView2")),
        "chrome.exe"
        | "googleupdate.exe"
        | "googlecrashhandler.exe"
        | "googlecrashhandler64.exe" => Some(("family:chrome", "Google Chrome")),
        "steam.exe" | "steamwebhelper.exe" | "steamservice.exe" => Some(("family:steam", "Steam")),
        "wechat.exe" | "weixin.exe" | "wechatappex.exe" | "wechatplayer.exe" => {
            Some(("family:wechat", "微信"))
        }
        "qq.exe" | "qqprotect.exe" | "txplatform.exe" => Some(("family:qq", "QQ")),
        "qqmusic.exe" | "qmbrowser.exe" => Some(("family:qqmusic", "QQ音乐")),
        "uu.exe" | "uu_launcher.exe" | "uu_helper.exe" => Some(("family:uu", "UU加速器")),
        "douyin.exe" | "douyinhelper.exe" => Some(("family:douyin", "抖音")),
        "code.exe" => Some(("family:vscode", "Visual Studio Code")),
        "svchost.exe" => Some(("family:svchost", "Windows 服务宿主 (svchost)")),
        _ => None,
    }
}

/// 进程树父名反查 + 双维度智能归组（软件安装根目录 + 非通用宿主进程树合并）+ 同族可见主窗口关联
fn enrich_process_family(procs: &mut [ProcessInfo]) {
    let n = procs.len();
    let mut pid_to_idx: HashMap<u32, usize> = HashMap::with_capacity(n);
    for (idx, p) in procs.iter().enumerate() {
        pid_to_idx.insert(p.pid, idx);
    }

    // 1. 为每个进程计算初始基础软件归组键（跨目录家族 -> 第三方软件安装根目录 -> Windows/路径兜底）
    let mut base_keys: Vec<String> = Vec::with_capacity(n);
    let mut base_labels: Vec<String> = Vec::with_capacity(n);
    let mut root_keys: Vec<Option<String>> = Vec::with_capacity(n);

    for p in procs.iter() {
        let lower = p.name.to_ascii_lowercase();
        let root_opt = extract_software_root(&p.image_path);
        root_keys.push(root_opt.as_ref().map(|(k, _)| k.clone()));

        if let Some((fk, fl)) = known_cross_path_family(&lower) {
            base_keys.push(fk.to_owned());
            base_labels.push(fl.to_owned());
        } else if let Some((rk, rl)) = root_opt {
            base_keys.push(rk);
            base_labels.push(rl);
        } else if !p.image_path.is_empty() {
            base_keys.push(format!("win:{}", p.image_path.to_ascii_lowercase()));
            base_labels.push(friendly_app_label(p));
        } else {
            base_keys.push(format!("name:{lower}"));
            base_labels.push(friendly_app_label(p));
        }
    }

    // 2. 进程树辅助合并：从属于非通用系统宿主父进程的衍生子进程（含 WebView2 / 语言服务 / 崩溃上报 / 内嵌浏览器）一并归入父软件组
    let mut final_keys = base_keys.clone();
    let mut final_labels = base_labels.clone();

    for i in 0..n {
        let p = &procs[i];
        if p.pid <= 4 || is_shell_or_generic_host(&p.name) {
            continue;
        }
        let lower = p.name.to_ascii_lowercase();
        let is_webview2 = lower == "msedgewebview2.exe";

        // 若是已知顶级独立家族（非 WebView2），保持自身家族键不被外部启动器吞并
        if !is_webview2 && base_keys[i].starts_with("family:") {
            continue;
        }

        // 沿父进程树向上追踪最多 8 层，遇通用系统宿主立即止步
        let mut cur_ppid = p.parent_pid;
        let mut child_ct = p.create_time;
        let mut best_anc: Option<usize> = None;
        for _ in 0..8 {
            let Some(&anc_idx) = pid_to_idx.get(&cur_ppid) else {
                break;
            };
            let anc = &procs[anc_idx];
            if anc.pid == p.pid
                || anc.pid <= 4
                || is_shell_or_generic_host(&anc.name)
            {
                break;
            }
            if anc.create_time != 0 && child_ct != 0 && anc.create_time > child_ct {
                break;
            }
            let anc_key = &base_keys[anc_idx];
            if anc_key.starts_with("root:")
                || (anc_key.starts_with("family:")
                    && anc_key != "family:svchost"
                    && anc_key != "family:webview2")
            {
                best_anc = Some(anc_idx);
            }
            if anc.parent_pid == cur_ppid {
                break;
            }
            child_ct = anc.create_time;
            cur_ppid = anc.parent_pid;
        }

        if let Some(anc_idx) = best_anc {
            let anc_key = &base_keys[anc_idx];
            // 保护规则：若子进程自身有可见独立主窗口且位于完全不同的第三方安装根目录（例如 Steam 启动的独立游戏），不强行吞并进启动器
            let independent_visible_app = p.has_visible_window
                && base_keys[i].starts_with("root:")
                && &base_keys[i] != anc_key;
            if !independent_visible_app {
                final_keys[i] = anc_key.clone();
                final_labels[i] = base_labels[anc_idx].clone();
            }
        }
    }

    // 3. 建立同组/同路径/同安装根目录可见主窗口映射，精准识别“软件子进程”与“组主名称”
    let mut visible_by_group: HashMap<String, String> = HashMap::with_capacity(64);
    let mut visible_by_path: HashMap<String, String> = HashMap::with_capacity(64);
    let mut visible_by_name: HashMap<String, String> = HashMap::with_capacity(64);
    let mut group_best_label: HashMap<String, (u8, u64, String)> = HashMap::with_capacity(64);

    for (idx, p) in procs.iter().enumerate() {
        let gk = &final_keys[idx];
        let flabel = friendly_app_label(p);

        if p.has_visible_window && !is_shell_or_generic_host(&p.name) {
            visible_by_group
                .entry(gk.clone())
                .or_insert_with(|| flabel.clone());
            if !p.image_path.is_empty() {
                visible_by_path
                    .entry(p.image_path.to_ascii_lowercase())
                    .or_insert_with(|| flabel.clone());
            }
            visible_by_name
                .entry(p.name.to_ascii_lowercase())
                .or_insert_with(|| flabel.clone());
        }

        // 组名优先级：3 = 已知跨目录家族名；2 = 组内可见主窗口进程名；1 = 安装根目录/普通进程名
        let (prio, candidate) = if gk.starts_with("family:") {
            (3u8, final_labels[idx].clone())
        } else if p.has_visible_window && !is_shell_or_generic_host(&p.name) {
            (2u8, flabel)
        } else {
            (1u8, final_labels[idx].clone())
        };
        let entry = group_best_label
            .entry(gk.clone())
            .or_insert_with(|| (0, 0, String::new()));
        if prio > entry.0 || (prio == entry.0 && p.working_set_bytes > entry.1) {
            *entry = (prio, p.working_set_bytes, candidate);
        }
    }

    // 4. 计算直接父名与同族可见主窗口归属（同一软件组/同一安装根目录内只要有可见主窗口，所有无窗口核心/子进程自动识别为软件子进程）
    let mut resolved: Vec<(String, String, String)> = Vec::with_capacity(n);
    for (idx, p) in procs.iter().enumerate() {
        let (parent_name, parent_friendly) = pid_to_idx
            .get(&p.parent_pid)
            .map(|&pidx| &procs[pidx])
            .filter(|parent| {
                parent.pid != p.pid
                    && (parent.create_time == 0
                        || p.create_time == 0
                        || parent.create_time <= p.create_time)
            })
            .map(|parent| (parent.name.clone(), friendly_app_label(parent)))
            .unwrap_or_default();

        let mut family_owner = String::new();
        if !p.has_visible_window && p.pid > 4 && !is_shell_or_generic_host(&p.name) {
            if let Some(label) = visible_by_group.get(&final_keys[idx]) {
                family_owner = label.clone();
            }
            if family_owner.is_empty() {
                if let Some(ref rk) = root_keys[idx] {
                    if let Some(label) = visible_by_group.get(rk) {
                        family_owner = label.clone();
                    }
                }
            }
            if family_owner.is_empty() && !p.image_path.is_empty() {
                if let Some(label) = visible_by_path.get(&p.image_path.to_ascii_lowercase()) {
                    family_owner = label.clone();
                }
            }
            if family_owner.is_empty() {
                if let Some(label) = visible_by_name.get(&p.name.to_ascii_lowercase()) {
                    family_owner = label.clone();
                }
            }
        }

        resolved.push((parent_name, parent_friendly, family_owner));
    }

    for (idx, ((p, (pname, pfriendly, fowner)), gkey)) in
        procs.iter_mut().zip(resolved).zip(final_keys).enumerate()
    {
        p.parent_name = pname;
        p.parent_friendly = pfriendly;
        p.family_window_owner = fowner;
        let glabel = group_best_label
            .get(&gkey)
            .map(|(_, _, l)| l.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| final_labels[idx].clone());
        p.group_key = gkey;
        p.group_label = glabel;
    }
}

/// 采集单进程在生命周期内不变的元数据（完整路径、PE 文件描述、命令行、关键/PPL 状态）
fn query_static_meta(
    pid: u32,
    debug_priv_enabled: bool,
    nt: &NtApi,
    file_desc_cache: &mut HashMap<String, String>,
) -> StaticMeta {
    if pid == 0 || pid == 4 {
        return StaticMeta {
            image_path: String::new(),
            file_description: String::new(),
            command_line: String::new(),
            is_critical: true,
            is_protected_ppl: true,
        };
    }

    let handle = match open_process_with_access(pid, PROCESS_QUERY_LIMITED_INFORMATION) {
        Ok(h) => h,
        Err(err) => {
            return StaticMeta {
                image_path: String::new(),
                file_description: String::new(),
                command_line: String::new(),
                is_critical: false,
                is_protected_ppl: err == ERROR_ACCESS_DENIED,
            };
        }
    };

    let image_path = query_process_image_path(handle.as_raw()).unwrap_or_default();
    let command_line = nt
        .query_process_command_line(handle.as_raw())
        .unwrap_or_default();
    let is_critical = query_process_is_critical(handle.as_raw());
    let mut is_protected_ppl = nt.query_process_is_protected(handle.as_raw());
    if !is_protected_ppl && debug_priv_enabled && is_terminate_access_denied(pid) {
        is_protected_ppl = true;
    }

    let file_description = if image_path.is_empty() {
        String::new()
    } else if let Some(cached) = file_desc_cache.get(&image_path) {
        cached.clone()
    } else {
        let desc = query_file_description(&image_path).unwrap_or_default();
        file_desc_cache.insert(image_path.clone(), desc.clone());
        desc
    };

    StaticMeta {
        image_path,
        file_description,
        command_line,
        is_critical,
        is_protected_ppl,
    }
}

/// 通过 EnumServicesStatusExW 枚举所有正在运行的 Win32 服务并按 PID 分组
fn collect_active_services() -> HashMap<u32, Vec<ServiceEntry>> {
    let mut map: HashMap<u32, Vec<ServiceEntry>> = HashMap::new();

    let Some(scm) = SafeScHandle::new(unsafe {
        OpenSCManagerW(null(), null(), SC_MANAGER_ENUMERATE_SERVICE)
    }) else {
        return map;
    };

    let mut bytes_needed: u32 = 0;
    let mut services_returned: u32 = 0;
    let mut resume_handle: u32 = 0;

    let first_ok = unsafe {
        EnumServicesStatusExW(
            scm.as_raw(),
            SC_ENUM_PROCESS_INFO,
            SERVICE_WIN32,
            SERVICE_ACTIVE,
            null_mut(),
            0,
            &mut bytes_needed,
            &mut services_returned,
            &mut resume_handle,
            null(),
        )
    };

    if first_ok == FALSE && unsafe { GetLastError() } != ERROR_MORE_DATA {
        return map;
    }
    if bytes_needed == 0 {
        return map;
    }

    // 8 字节对齐缓冲区（适配 ENUM_SERVICE_STATUS_PROCESSW 指针字段），额外预留 4 KB 防止并发扩容
    let mut buf: Vec<u64> =
        vec![0u64; (bytes_needed as usize + 4096).div_ceil(size_of::<u64>())];

    for _ in 0..4 {
        let byte_len = buf.len() * size_of::<u64>();
        bytes_needed = 0;
        services_returned = 0;
        resume_handle = 0;

        let ok = unsafe {
            EnumServicesStatusExW(
                scm.as_raw(),
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_ACTIVE,
                buf.as_mut_ptr() as *mut u8,
                byte_len as u32,
                &mut bytes_needed,
                &mut services_returned,
                &mut resume_handle,
                null(),
            )
        };

        if ok != FALSE {
            let count = services_returned as usize;
            if count * size_of::<ENUM_SERVICE_STATUS_PROCESSW>() <= byte_len {
                let entries = unsafe {
                    std::slice::from_raw_parts(
                        buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW,
                        count,
                    )
                };
                for item in entries {
                    let pid = item.ServiceStatusProcess.dwProcessId;
                    if pid == 0 {
                        continue;
                    }
                    let service_name = unsafe { from_wide_ptr(item.lpServiceName) };
                    let display_name = unsafe { from_wide_ptr(item.lpDisplayName) };
                    map.entry(pid).or_default().push(ServiceEntry {
                        service_name,
                        display_name,
                    });
                }
            }
            break;
        }

        if unsafe { GetLastError() } == ERROR_MORE_DATA && bytes_needed > 0 {
            let next_bytes = byte_len
                .saturating_add(bytes_needed as usize)
                .saturating_add(4096)
                .max(byte_len.saturating_mul(2))
                .min(16 * 1024 * 1024);
            if next_bytes <= byte_len {
                break;
            }
            buf.resize(next_bytes.div_ceil(size_of::<u64>()), 0);
            continue;
        }
        break;
    }

    for list in map.values_mut() {
        list.sort_by(|a, b| a.service_name.cmp(&b.service_name));
    }

    map
}

/// 获取当前前台焦点窗口所属的 PID
fn get_foreground_pid() -> u32 {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return 0;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        pid
    }
}

/// 枚举所有真实可见（排除隐藏、工具悬浮窗及 DWMWA_CLOAKED 遮蔽/挂起 UWP 窗口）的顶层窗口
fn collect_visible_windows() -> HashMap<u32, WindowSummary> {
    let mut state = EnumWindowsState {
        by_pid: HashMap::with_capacity(64),
    };

    unsafe {
        EnumWindows(
            Some(enum_windows_proc),
            (&mut state as *mut EnumWindowsState) as LPARAM,
        );
    }

    state.by_pid
}

unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if IsWindowVisible(hwnd) == FALSE {
        return TRUE;
    }

    // 过滤被 Win10/11 系统或 UWP 挂起机制遮蔽（Cloaked）的假可见窗口
    if is_window_cloaked(hwnd) {
        return TRUE;
    }

    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if (ex_style & WS_EX_TOOLWINDOW) != 0 {
        return TRUE;
    }

    // 忽略带父窗口的附属弹窗（除非显式声明 WS_EX_APPWINDOW）
    let owner = GetWindow(hwnd, GW_OWNER);
    if !owner.is_null() && (ex_style & WS_EX_APPWINDOW) == 0 {
        return TRUE;
    }

    // 过滤 0x0 不可见幽灵窗口（最小化到任务栏的真实应用窗口放行）
    let iconic = IsIconic(hwnd) != FALSE;
    if !iconic {
        let mut rc: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut rc) == FALSE || rc.right <= rc.left || rc.bottom <= rc.top {
            return TRUE;
        }
    }

    // 读取窗口标题，排除无标题内部消息/输入法幽灵窗口
    let title_len = GetWindowTextLengthW(hwnd);
    if title_len <= 0 {
        return TRUE;
    }

    let mut title_buf = vec![0u16; (title_len as usize).min(256) + 1];
    let copied = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
    if copied <= 0 {
        return TRUE;
    }
    let title = String::from_utf16_lossy(&title_buf[..copied as usize]);
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return TRUE;
    }

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 {
        return TRUE;
    }

    let state = &mut *(lparam as *mut EnumWindowsState);
    state.by_pid.entry(pid).or_insert_with(|| WindowSummary {
        has_visible_window: true,
        title: trimmed.to_owned(),
    });

    TRUE
}
