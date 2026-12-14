use crate::process::ProcessInfo;
use crate::rules::{
    classify_browser, find_safe_process_rule, find_safe_service_rule, is_windows_defender_group,
    is_windows_defender_path, is_windows_dir_path, match_background_residue, BrowserRole,
    StopSafety,
};

/// 将标准 RGB 转换为 Win32 COLORREF (0x00BBGGRR)
#[inline]
pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

// ===== 智能标签 u32 位掩码定义（零堆分配开销） =====
pub const TAG_CORE_PROTECTED: u32 = 1 << 0; // [核心保护] 红线绝对禁止操作
pub const TAG_SAFE_KILL: u32 = 1 << 1; // 🟢 [放心结束] 浏览器偷跑组件/确认无害后台残留
pub const TAG_SAFE_DISABLE: u32 = 1 << 2; // 🟢 [放心停用] 无日常功能副作用的系统服务/组件
pub const TAG_ON_DEMAND_STOP: u32 = 1 << 3; // 🟡 [按需停用] 可省资源但会停用特定系统特性（如 WSearch/Spooler/SysMain）
pub const TAG_BROWSER_MAIN: u32 = 1 << 4; // [勿杀·主控] 浏览器主进程
pub const TAG_BROWSER_ENGINE: u32 = 1 << 5; // [勿杀·核心] GPU/网络/音频核心引擎
pub const TAG_BROWSER_DORMANT_TAB: u32 = 1 << 6; // [疑似休眠页] EcoQoS 且低 CPU 网页标签
pub const TAG_BROWSER_TAB: u32 = 1 << 7; // [网页标签] 网页标签渲染进程
pub const TAG_BROWSER_EXT: u32 = 1 << 8; // [扩展插件] 浏览器扩展进程
pub const TAG_BROWSER_BG: u32 = 1 << 9; // [浏览器后台] WebView2 / 后台组件
pub const TAG_APP_CHILD: u32 = 1 << 10; // [软件子进程] 同族存在可见主窗口的子进程
pub const TAG_PURE_BACKGROUND: u32 = 1 << 11; // [纯后台无界面] 同族无任何可见主窗口
pub const TAG_LONG_IDLE: u32 = 1 << 12; // [长期闲置] 有窗口但前台闲置 >= 10 分钟
pub const TAG_HIGH_MEMORY: u32 = 1 << 13; // [高内存] 工作集 >= 200 MB
pub const TAG_ECO_QOS: u32 = 1 << 14; // [效率模式] 当前已开启 EcoQoS
pub const TAG_APP: u32 = 1 << 15; // [应用进程]
pub const TAG_SYSTEM: u32 = 1 << 16; // [系统进程]
pub const TAG_BG_LEECH: u32 = 1 << 17; // [后台偷跑] 无主窗口但持续消耗 CPU/磁盘
pub const TAG_AUTO_RULE: u32 = 1 << 18; // [自动规则] 命中持久化自动效率模式配置
pub const TAG_STARTUP: u32 = 1 << 19; // [开机自启] 命中注册表/启动文件夹/自启服务

/// 浏览器专项合集掩码
pub const TAG_BROWSER_ANY: u32 = TAG_BROWSER_MAIN
    | TAG_BROWSER_ENGINE
    | TAG_BROWSER_DORMANT_TAB
    | TAG_BROWSER_TAB
    | TAG_BROWSER_EXT
    | TAG_BROWSER_BG;

/// “建议清理”优先清理掩码（后台偷跑 + 绿色放心项 + 纯后台无界面）
pub const TAG_CLEAN_PRIORITY: u32 =
    TAG_BG_LEECH | TAG_SAFE_KILL | TAG_SAFE_DISABLE | TAG_PURE_BACKGROUND;

/// “建议清理”总合集掩码（优先展示绿色放心项，按需停用附带醒目黄色标签排在后方）
pub const TAG_RECOMMEND_CLEAN: u32 = TAG_CLEAN_PRIORITY | TAG_ON_DEMAND_STOP;

/// 高内存阈值（MB）
pub const HIGH_MEMORY_THRESHOLD_MB: f64 = 200.0;

/// 长期闲置阈值（秒）：10 分钟
pub const LONG_IDLE_THRESHOLD_SECS: u64 = 600;

/// 极简圆点状态类别（macOS 活动监视器 / Linear 风格：每行仅保留 1 枚 8px 实心圆点 + 简明结论）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusDotKind {
    Green = 0, // 🟢 建议清理（放心结束/放心停用/后台偷跑）
    Amber = 1, // 🟡 可优化 / 按需（软件子进程/休眠页/按需停用服务/长期闲置）
    Blue = 2,  // 🔵 运行中（有主界面的活跃软件）
    Gray = 3,  // ⚪ 系统保护 / 常规系统组件
}

/// 单行“状态与建议”列核心结论（零彩框，零堆分配）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatusConclusion {
    pub dot: StatusDotKind,
    pub label: &'static str,
    pub muted_text: bool,
    pub sort_rank: u8,
}

/// 4 枚 Apple System Palette 预定义实心圆点配色（COLORREF）
pub const STATUS_DOT_COLORS: [u32; 4] = [
    rgb(0x34, 0xC7, 0x59), // Apple Green  #34C759
    rgb(0xFF, 0x95, 0x00), // Apple Orange #FF9500
    rgb(0x00, 0x7A, 0xFF), // Apple Blue   #007AFF
    rgb(0xC7, 0xC7, 0xCC), // Apple Gray   #C7C7CC
];

/// 为单个进程计算唯一核心“状态与建议”结论（消除冗余彩框噪音）
pub fn resolve_process_conclusion(p: &ProcessInfo) -> StatusConclusion {
    let t = p.tags;
    if (t & TAG_CORE_PROTECTED) != 0 {
        return StatusConclusion {
            dot: StatusDotKind::Gray,
            label: "系统保护",
            muted_text: true,
            sort_rank: 0,
        };
    }
    if (t & TAG_BG_LEECH) != 0 {
        return StatusConclusion {
            dot: StatusDotKind::Green,
            label: "建议清理 · 偷跑",
            muted_text: false,
            sort_rank: 7,
        };
    }
    if (t & (TAG_SAFE_KILL | TAG_SAFE_DISABLE)) != 0 {
        return StatusConclusion {
            dot: StatusDotKind::Green,
            label: "建议清理",
            muted_text: false,
            sort_rank: 6,
        };
    }
    if (t & TAG_PURE_BACKGROUND) != 0 {
        return StatusConclusion {
            dot: StatusDotKind::Green,
            label: "建议清理",
            muted_text: false,
            sort_rank: 5,
        };
    }
    if (t & TAG_ON_DEMAND_STOP) != 0 {
        return StatusConclusion {
            dot: StatusDotKind::Amber,
            label: "可优化 / 按需",
            muted_text: false,
            sort_rank: 4,
        };
    }
    if (t & TAG_BROWSER_DORMANT_TAB) != 0 {
        return StatusConclusion {
            dot: StatusDotKind::Amber,
            label: "可优化 · 休眠页",
            muted_text: false,
            sort_rank: 4,
        };
    }
    if (t & TAG_APP_CHILD) != 0 {
        return StatusConclusion {
            dot: StatusDotKind::Amber,
            label: "可优化 · 子进程",
            muted_text: false,
            sort_rank: 3,
        };
    }
    if (t & (TAG_LONG_IDLE | TAG_BROWSER_BG | TAG_BROWSER_EXT)) != 0 {
        return StatusConclusion {
            dot: StatusDotKind::Amber,
            label: "可优化 / 按需",
            muted_text: false,
            sort_rank: 3,
        };
    }
    if p.has_visible_window
        || (t & (TAG_BROWSER_MAIN | TAG_BROWSER_ENGINE | TAG_BROWSER_TAB | TAG_APP)) != 0
    {
        return StatusConclusion {
            dot: StatusDotKind::Blue,
            label: "运行中",
            muted_text: false,
            sort_rank: 2,
        };
    }
    if (t & TAG_SYSTEM) != 0 {
        return StatusConclusion {
            dot: StatusDotKind::Gray,
            label: "系统组件",
            muted_text: true,
            sort_rank: 1,
        };
    }
    StatusConclusion {
        dot: StatusDotKind::Gray,
        label: "后台组件",
        muted_text: true,
        sort_rank: 1,
    }
}

/// 为 [按软件聚合] 组头计算无矛盾安全结论：
/// 1. 含系统服务/受保护成员的混合宿主组（如 78 个混合 svchost），绝对禁止标为绿色“建议清理”，统一标为“系统服务宿主”；
/// 2. 含正在运行的主窗口 / 浏览器主控 / 核心引擎的组，严禁标为“建议清理”，归为“运行中”。
pub fn resolve_group_conclusion(
    all_protected: bool,
    is_mixed_system_host: bool,
    has_running_main: bool,
    has_bg_leech: bool,
    cleanable_count: usize,
    dormant_tab_count: usize,
    on_demand_count: usize,
) -> StatusConclusion {
    if all_protected {
        return StatusConclusion {
            dot: StatusDotKind::Gray,
            label: "系统保护",
            muted_text: true,
            sort_rank: 0,
        };
    }
    if is_mixed_system_host {
        return StatusConclusion {
            dot: StatusDotKind::Gray,
            label: "系统服务宿主",
            muted_text: true,
            sort_rank: 1,
        };
    }
    if has_running_main {
        if cleanable_count > 0 || dormant_tab_count > 0 {
            return StatusConclusion {
                dot: StatusDotKind::Blue,
                label: "运行中",
                muted_text: false,
                sort_rank: 3,
            };
        }
        return StatusConclusion {
            dot: StatusDotKind::Blue,
            label: "运行中",
            muted_text: false,
            sort_rank: 2,
        };
    }
    if has_bg_leech {
        return StatusConclusion {
            dot: StatusDotKind::Green,
            label: "建议清理 · 偷跑",
            muted_text: false,
            sort_rank: 7,
        };
    }
    if cleanable_count > 0 {
        return StatusConclusion {
            dot: StatusDotKind::Green,
            label: "建议清理",
            muted_text: false,
            sort_rank: 6,
        };
    }
    if on_demand_count > 0 {
        return StatusConclusion {
            dot: StatusDotKind::Amber,
            label: "可优化 / 按需",
            muted_text: false,
            sort_rank: 4,
        };
    }
    StatusConclusion {
        dot: StatusDotKind::Gray,
        label: "后台组件",
        muted_text: true,
        sort_rank: 1,
    }
}

/// 系统核心及受保护进程静态名单
const CORE_PROTECTED_PROCESS_NAMES: &[&str] = &[
    "System",
    "System Idle Process",
    "Registry",
    "Memory Compression",
    "Secure System",
    "ntoskrnl.exe",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "winlogon.exe",
    "services.exe",
    "lsass.exe",
    "lsaiso.exe",
    "dwm.exe",
    "fontdrvhost.exe",
    "MsMpEng.exe",
    "MpDefenderCoreService.exe",
    "NisSrv.exe",
    "MpCmdRun.exe",
    "MpCopyAccelerator.exe",
    "MpDlpCmd.exe",
    "MpDlpService.exe",
    "MsSense.exe",
    "SenseIR.exe",
    "SenseCncProxy.exe",
    "SenseNdr.exe",
    "SenseSampleUploader.exe",
    "SenseTVM.exe",
    "SecurityHealthService.exe",
    "SecurityHealthSystray.exe",
    "SecurityHealthHost.exe",
    "SgrmBroker.exe",
];

/// 系统关键服务静态名单
const CORE_PROTECTED_SERVICES: &[&str] = &[
    "RpcSs",
    "DcomLaunch",
    "LSM",
    "Power",
    "PlugPlay",
    "BrokerInfrastructure",
    "SystemEventsBroker",
    "SamSs",
    "EventLog",
    "BFE",
    "mpssvc",
    "WinDefend",
    "WdNisSvc",
    "MDCoreSvc",
    "Sense",
    "SecurityHealthService",
    "wscsvc",
    "webthreatdefsvc",
    "SgrmBroker",
    "CryptSvc",
    "ProfSvc",
    "Winmgmt",
    "Dhcp",
    "Dnscache",
    "nsi",
    "CoreMessagingRegistrar",
    "StateRepository",
    "Appinfo",
    "Schedule",
    "UserManager",
];

pub fn is_hardcoded_core_process(name: &str) -> bool {
    CORE_PROTECTED_PROCESS_NAMES
        .iter()
        .any(|p| p.eq_ignore_ascii_case(name))
}

pub fn is_core_service(service_name: &str) -> bool {
    CORE_PROTECTED_SERVICES
        .iter()
        .any(|s| s.eq_ignore_ascii_case(service_name))
        || service_name
            .get(..19)
            .is_some_and(|p| p.eq_ignore_ascii_case("webthreatdefusersvc"))
}

pub fn apply_tags_all(procs: &mut [ProcessInfo]) {
    for p in procs.iter_mut() {
        apply_tags(p);
    }
}

pub fn apply_tags(p: &mut ProcessInfo) {
    let mut tags: u32 = 0;
    let mut hint = String::new();

    // 1. 安全红线：[核心保护]
    let hosts_core_service = p
        .services
        .iter()
        .any(|svc| is_core_service(&svc.service_name));

    let is_core = p.pid == 0
        || p.pid == 4
        || p.is_critical
        || p.is_protected_ppl
        || is_hardcoded_core_process(&p.name)
        || is_windows_defender_path(&p.image_path)
        || is_windows_defender_group(&p.group_key)
        || hosts_core_service;

    if is_core {
        tags |= TAG_CORE_PROTECTED;
    }

    // 2. 基础分类：[系统进程] vs [应用进程]
    // 严格校验路径：位于非 C:\Windows\ 目录的第三方可执行文件（即使以 Session 0 或 Windows 服务形式运行，如 YouTuCore.exe）
    // 绝不误标为 [系统进程 / 系统组件]，一律归入 [应用进程]，再按同目录主窗口归类为“软件子进程”或“后台组件”
    let is_win_dir = is_windows_dir_path(&p.image_path);
    let is_third_party_path = !p.image_path.is_empty() && !is_win_dir;
    let is_system = p.pid == 0
        || p.pid == 4
        || is_core
        || (!is_third_party_path
            && (p.session_id == 0
                || !p.services.is_empty()
                || (is_win_dir && !p.has_visible_window && p.family_window_owner.is_empty())
                || (p.image_path.is_empty() && !p.has_visible_window)));

    if is_system {
        tags |= TAG_SYSTEM;
    } else {
        tags |= TAG_APP;
    }

    // 3. Edge / Chrome / WebView2 红绿灯精细分级
    let browser_info = classify_browser(&p.name, &p.command_line, p.has_visible_window);
    if let Some(b) = browser_info {
        match b.role {
            BrowserRole::MainProcess => {
                tags |= TAG_BROWSER_MAIN;
                hint = b.description.to_owned();
            }
            BrowserRole::CoreEngine => {
                tags |= TAG_BROWSER_ENGINE;
                hint = format!("{} {}", b.kind.brand_name(), b.description);
            }
            BrowserRole::WebTab => {
                tags |= TAG_BROWSER_TAB;
                if p.is_eco_qos && p.cpu_percent < 0.5 {
                    tags |= TAG_BROWSER_DORMANT_TAB;
                    hint = "疑似休眠网页".to_owned();
                } else {
                    hint = "活跃网页".to_owned();
                }
            }
            BrowserRole::Extension => {
                tags |= TAG_BROWSER_EXT;
                hint = b.description.to_owned();
            }
            BrowserRole::UtilityProcess => {
                tags |= TAG_BROWSER_BG;
                hint = format!("{} {}", b.kind.brand_name(), b.description);
            }
            BrowserRole::BackgroundLeech => {
                tags |= TAG_BROWSER_BG;
                if !is_core {
                    tags |= TAG_SAFE_KILL | TAG_PURE_BACKGROUND;
                }
                hint = b.description.to_owned();
            }
            BrowserRole::WebView2 => {
                tags |= TAG_BROWSER_BG;
                let host_label = if !p.parent_friendly.is_empty() {
                    p.parent_friendly.as_str()
                } else if !p.parent_name.is_empty() {
                    p.parent_name.as_str()
                } else {
                    "系统宿主"
                };

                if !p.family_window_owner.is_empty() {
                    tags |= TAG_APP_CHILD;
                    hint = format!("由 [{}] 启动的{}", host_label, b.description);
                } else {
                    if !is_core {
                        tags |= TAG_PURE_BACKGROUND;
                    }
                    hint = format!("由 [{}] 启动的{}（宿主无窗口）", host_label, b.description);
                }
            }
        }
    }

    // 4. 多进程软件子进程 vs 纯后台无界面
    if !is_core && !p.has_visible_window && browser_info.is_none() {
        if !p.family_window_owner.is_empty() {
            tags |= TAG_APP_CHILD;
            if hint.is_empty() {
                hint = format!("所属 [{}] 的软件子进程", p.family_window_owner);
            }
        } else if (tags & TAG_APP) != 0 {
            tags |= TAG_PURE_BACKGROUND;
            if !p.parent_friendly.is_empty() && hint.is_empty() && p.file_description.is_empty() {
                hint = format!("由 [{}] 启动的后台进程", p.parent_friendly);
            }
        }
    }

    // 5. [长期闲置]
    if p.has_visible_window
        && !p.is_foreground
        && p.idle_secs.unwrap_or(0) >= LONG_IDLE_THRESHOLD_SECS
    {
        tags |= TAG_LONG_IDLE;
    }

    // 6. 严谨两级系统服务/进程分级：🟢 [放心停用] vs 🟡 [按需停用]
    if !is_core {
        if !p.services.is_empty() {
            let matched_rules: Vec<_> = p
                .services
                .iter()
                .filter_map(|svc| find_safe_service_rule(&svc.service_name))
                .collect();
            if matched_rules.len() == p.services.len() && !matched_rules.is_empty() {
                // 若同一宿主内包含任意一个按需停用服务，则整体降级为 🟡 [按需停用]，绝不误导用户
                let has_on_demand = matched_rules
                    .iter()
                    .any(|r| r.safety == StopSafety::OnDemand);
                tags |= if has_on_demand {
                    TAG_ON_DEMAND_STOP
                } else {
                    TAG_SAFE_DISABLE
                };
                let first = matched_rules
                    .iter()
                    .find(|r| r.safety == StopSafety::OnDemand)
                    .copied()
                    .unwrap_or(matched_rules[0]);
                hint = if matched_rules.len() == 1 {
                    format!("{} — {}", first.cn_name, first.impact)
                } else {
                    let names: Vec<&str> = matched_rules.iter().map(|r| r.cn_name).collect();
                    format!("{}（{}）", names.join(" / "), first.impact)
                };
            }
        } else if let Some(rule) = find_safe_process_rule(&p.name) {
            tags |= match rule.safety {
                StopSafety::SafeToDisable => TAG_SAFE_DISABLE,
                StopSafety::OnDemand => TAG_ON_DEMAND_STOP,
            };
            if browser_info.is_none() {
                hint = format!("{} — {}", rule.cn_name, rule.impact);
            }
        } else if !p.has_visible_window && (tags & TAG_APP_CHILD) == 0 && browser_info.is_none() {
            if let Some(residue_hint) = match_background_residue(&p.name, &p.image_path) {
                tags |= TAG_SAFE_KILL | TAG_PURE_BACKGROUND;
                hint = residue_hint.to_owned();
            }
        }
    }

    // 7. [高内存]
    if p.working_set_mb >= HIGH_MEMORY_THRESHOLD_MB {
        tags |= TAG_HIGH_MEMORY;
    }

    // 8. [效率模式]
    if p.is_eco_qos {
        tags |= TAG_ECO_QOS;
    }

    // 9. [后台偷跑] 雷达
    if !is_core && p.is_bg_leech {
        tags |= TAG_BG_LEECH;
        if hint.is_empty() {
            hint = "无窗口后台持续占用 CPU/磁盘".to_owned();
        }
    }

    // 10. [自动规则] 与 [开机自启]
    if p.is_auto_rule {
        tags |= TAG_AUTO_RULE;
    }
    if let Some(ref st) = p.startup_match {
        tags |= TAG_STARTUP;
        if hint.is_empty() {
            hint = format!("开机自启：{}", st.source_label);
        }
    }

    p.tags = tags;
    p.rule_hint = hint;
}

#[inline]
pub fn is_core_protected(tags: u32) -> bool {
    (tags & TAG_CORE_PROTECTED) != 0
}
