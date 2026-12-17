use crate::i18n::{Lang, EN, ZH};
use crate::process::{localize_family_label, ProcessInfo};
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
    pub en_label: &'static str,
    pub muted_text: bool,
    pub sort_rank: u8,
}

impl StatusConclusion {
    #[inline]
    pub fn text(self, lang: Lang) -> &'static str {
        match lang {
            Lang::ZhCn => self.label,
            Lang::EnUs => self.en_label,
        }
    }
}

/// 为单个进程计算唯一核心“状态与建议”结论（消除冗余彩框噪音）
pub fn resolve_process_conclusion(p: &ProcessInfo) -> StatusConclusion {
    let t = p.tags;
    if (t & TAG_CORE_PROTECTED) != 0 {
        return StatusConclusion {
            dot: StatusDotKind::Gray,
            label: ZH.status_protected,
            en_label: EN.status_protected,
            muted_text: true,
            sort_rank: 0,
        };
    }
    if (t & TAG_BG_LEECH) != 0 {
        return StatusConclusion {
            dot: StatusDotKind::Green,
            label: ZH.status_bg_leech,
            en_label: EN.status_bg_leech,
            muted_text: false,
            sort_rank: 7,
        };
    }
    if (t & (TAG_SAFE_KILL | TAG_SAFE_DISABLE)) != 0 {
        return StatusConclusion {
            dot: StatusDotKind::Green,
            label: ZH.status_cleanable,
            en_label: EN.status_cleanable,
            muted_text: false,
            sort_rank: 6,
        };
    }
    if (t & TAG_PURE_BACKGROUND) != 0 {
        return StatusConclusion {
            dot: StatusDotKind::Green,
            label: ZH.status_cleanable,
            en_label: EN.status_cleanable,
            muted_text: false,
            sort_rank: 5,
        };
    }
    if (t & TAG_ON_DEMAND_STOP) != 0 {
        return StatusConclusion {
            dot: StatusDotKind::Amber,
            label: ZH.status_on_demand,
            en_label: EN.status_on_demand,
            muted_text: false,
            sort_rank: 4,
        };
    }
    if (t & TAG_BROWSER_DORMANT_TAB) != 0 {
        return StatusConclusion {
            dot: StatusDotKind::Amber,
            label: ZH.status_dormant_tab,
            en_label: EN.status_dormant_tab,
            muted_text: false,
            sort_rank: 4,
        };
    }
    if (t & TAG_APP_CHILD) != 0 {
        return StatusConclusion {
            dot: StatusDotKind::Amber,
            label: ZH.status_app_child,
            en_label: EN.status_app_child,
            muted_text: false,
            sort_rank: 3,
        };
    }
    if (t & (TAG_LONG_IDLE | TAG_BROWSER_BG | TAG_BROWSER_EXT)) != 0 {
        return StatusConclusion {
            dot: StatusDotKind::Amber,
            label: ZH.status_on_demand,
            en_label: EN.status_on_demand,
            muted_text: false,
            sort_rank: 3,
        };
    }
    if p.has_visible_window
        || (t & (TAG_BROWSER_MAIN | TAG_BROWSER_ENGINE | TAG_BROWSER_TAB | TAG_APP)) != 0
    {
        return StatusConclusion {
            dot: StatusDotKind::Blue,
            label: ZH.status_running,
            en_label: EN.status_running,
            muted_text: false,
            sort_rank: 2,
        };
    }
    if (t & TAG_SYSTEM) != 0 {
        return StatusConclusion {
            dot: StatusDotKind::Gray,
            label: ZH.status_system_svc,
            en_label: EN.status_system_svc,
            muted_text: true,
            sort_rank: 1,
        };
    }
    StatusConclusion {
        dot: StatusDotKind::Gray,
        label: ZH.status_bg_component,
        en_label: EN.status_bg_component,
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
            label: ZH.status_protected,
            en_label: EN.status_protected,
            muted_text: true,
            sort_rank: 0,
        };
    }
    if is_mixed_system_host {
        return StatusConclusion {
            dot: StatusDotKind::Gray,
            label: ZH.status_system_host,
            en_label: EN.status_system_host,
            muted_text: true,
            sort_rank: 1,
        };
    }
    if has_running_main {
        if cleanable_count > 0 || dormant_tab_count > 0 {
            return StatusConclusion {
                dot: StatusDotKind::Blue,
                label: ZH.status_running,
                en_label: EN.status_running,
                muted_text: false,
                sort_rank: 3,
            };
        }
        return StatusConclusion {
            dot: StatusDotKind::Blue,
            label: ZH.status_running,
            en_label: EN.status_running,
            muted_text: false,
            sort_rank: 2,
        };
    }
    if has_bg_leech {
        return StatusConclusion {
            dot: StatusDotKind::Green,
            label: ZH.status_bg_leech,
            en_label: EN.status_bg_leech,
            muted_text: false,
            sort_rank: 7,
        };
    }
    if cleanable_count > 0 {
        return StatusConclusion {
            dot: StatusDotKind::Green,
            label: ZH.status_cleanable,
            en_label: EN.status_cleanable,
            muted_text: false,
            sort_rank: 6,
        };
    }
    if on_demand_count > 0 {
        return StatusConclusion {
            dot: StatusDotKind::Amber,
            label: ZH.status_on_demand,
            en_label: EN.status_on_demand,
            muted_text: false,
            sort_rank: 4,
        };
    }
    StatusConclusion {
        dot: StatusDotKind::Gray,
        label: ZH.status_bg_component,
        en_label: EN.status_bg_component,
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
            BrowserRole::MainProcess => tags |= TAG_BROWSER_MAIN,
            BrowserRole::CoreEngine => tags |= TAG_BROWSER_ENGINE,
            BrowserRole::WebTab => {
                tags |= TAG_BROWSER_TAB;
                if p.is_eco_qos && p.cpu_percent < 0.5 {
                    tags |= TAG_BROWSER_DORMANT_TAB;
                }
            }
            BrowserRole::Extension => tags |= TAG_BROWSER_EXT,
            BrowserRole::UtilityProcess => tags |= TAG_BROWSER_BG,
            BrowserRole::BackgroundLeech => {
                tags |= TAG_BROWSER_BG;
                if !is_core {
                    tags |= TAG_SAFE_KILL | TAG_PURE_BACKGROUND;
                }
            }
            BrowserRole::WebView2 => {
                tags |= TAG_BROWSER_BG;
                if !p.family_window_owner.is_empty() {
                    tags |= TAG_APP_CHILD;
                } else if !is_core {
                    tags |= TAG_PURE_BACKGROUND;
                }
            }
        }
    }

    // 4. 多进程软件子进程 vs 纯后台无界面
    if !is_core && !p.has_visible_window && browser_info.is_none() {
        if !p.family_window_owner.is_empty() {
            tags |= TAG_APP_CHILD;
        } else if (tags & TAG_APP) != 0 {
            tags |= TAG_PURE_BACKGROUND;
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
                let has_on_demand = matched_rules
                    .iter()
                    .any(|r| r.safety == StopSafety::OnDemand);
                tags |= if has_on_demand {
                    TAG_ON_DEMAND_STOP
                } else {
                    TAG_SAFE_DISABLE
                };
            }
        } else if let Some(rule) = find_safe_process_rule(&p.name) {
            tags |= match rule.safety {
                StopSafety::SafeToDisable => TAG_SAFE_DISABLE,
                StopSafety::OnDemand => TAG_ON_DEMAND_STOP,
            };
        } else if !p.has_visible_window && (tags & TAG_APP_CHILD) == 0 && browser_info.is_none() {
            if match_background_residue(&p.name, &p.image_path).is_some() {
                tags |= TAG_SAFE_KILL | TAG_PURE_BACKGROUND;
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
    }

    // 10. [自动规则] 与 [开机自启]
    if p.is_auto_rule {
        tags |= TAG_AUTO_RULE;
    }
    if p.startup_match.is_some() {
        tags |= TAG_STARTUP;
    }

    p.browser_info = browser_info;
    p.tags = tags;
    p.rule_hint = build_process_rule_hint(p, Lang::ZhCn);
}

/// 按当前界面语言动态渲染单进程的规则/状态诊断说明
pub fn build_process_rule_hint(p: &ProcessInfo, lang: Lang) -> String {
    let t = p.tags;
    let is_core = (t & TAG_CORE_PROTECTED) != 0;

    if is_core {
        return if is_windows_defender_group(&p.name) || is_windows_defender_path(&p.image_path) {
            match lang {
                Lang::ZhCn => "Windows Defender 安全引擎（受系统 PPL 保护）",
                Lang::EnUs => "Windows Defender Security Engine (PPL protected)",
            }
            .to_owned()
        } else if p.is_critical {
            match lang {
                Lang::ZhCn => "系统关键进程（强制结束将导致蓝屏）",
                Lang::EnUs => "Critical system process (terminating causes BSOD)",
            }
            .to_owned()
        } else if p.is_protected_ppl {
            match lang {
                Lang::ZhCn => "受系统 PPL 保护（禁止外部干预）",
                Lang::EnUs => "System PPL protected (modification blocked)",
            }
            .to_owned()
        } else {
            match lang {
                Lang::ZhCn => "Windows 核心系统进程",
                Lang::EnUs => "Windows core system process",
            }
            .to_owned()
        };
    }

    if !p.services.is_empty() {
        let matched_rules: Vec<_> = p
            .services
            .iter()
            .filter_map(|svc| find_safe_service_rule(&svc.service_name))
            .collect();
        if matched_rules.len() == p.services.len() && !matched_rules.is_empty() {
            let first = matched_rules
                .iter()
                .find(|r| r.safety == StopSafety::OnDemand)
                .copied()
                .unwrap_or(matched_rules[0]);
            return if matched_rules.len() == 1 {
                format!("{} — {}", first.display_name(lang), first.impact_desc(lang))
            } else {
                let names: Vec<&str> = matched_rules
                    .iter()
                    .map(|r| r.display_name(lang))
                    .collect();
                format!("{} ({})", names.join(" / "), first.impact_desc(lang))
            };
        }
    } else if let Some(rule) = find_safe_process_rule(&p.name) {
        if p.browser_info.is_none() {
            return format!("{} — {}", rule.display_name(lang), rule.impact_desc(lang));
        }
    }

    if let Some(b) = p.browser_info {
        return match b.role {
            BrowserRole::MainProcess | BrowserRole::Extension | BrowserRole::BackgroundLeech => {
                b.desc(lang).to_owned()
            }
            BrowserRole::CoreEngine | BrowserRole::UtilityProcess => {
                format!("{} {}", b.kind.brand_name(), b.desc(lang))
            }
            BrowserRole::WebTab => {
                if (t & TAG_BROWSER_DORMANT_TAB) != 0 {
                    match lang {
                        Lang::ZhCn => "疑似休眠网页",
                        Lang::EnUs => "Likely dormant web tab",
                    }
                    .to_owned()
                } else {
                    match lang {
                        Lang::ZhCn => "活跃网页",
                        Lang::EnUs => "Active web tab",
                    }
                    .to_owned()
                }
            }
            BrowserRole::WebView2 => {
                let raw_host = if !p.parent_friendly.is_empty() {
                    p.parent_friendly.as_str()
                } else if !p.parent_name.is_empty() {
                    p.parent_name.as_str()
                } else {
                    match lang {
                        Lang::ZhCn => "系统宿主",
                        Lang::EnUs => "System Host",
                    }
                };
                let host_label = localize_family_label(raw_host, lang);
                if !p.family_window_owner.is_empty() {
                    match lang {
                        Lang::ZhCn => format!("由 [{}] 启动的{}", host_label, b.desc(lang)),
                        Lang::EnUs => format!("{} hosted by [{}]", b.desc(lang), host_label),
                    }
                } else {
                    match lang {
                        Lang::ZhCn => {
                            format!("由 [{}] 启动的{}（宿主无窗口）", host_label, b.desc(lang))
                        }
                        Lang::EnUs => {
                            format!("{} hosted by [{}] (no window)", b.desc(lang), host_label)
                        }
                    }
                }
            }
        };
    }

    if !p.has_visible_window && (t & TAG_APP_CHILD) == 0 && p.services.is_empty() {
        if let Some((zh_res, en_res)) = match_background_residue(&p.name, &p.image_path) {
            return match lang {
                Lang::ZhCn => zh_res,
                Lang::EnUs => en_res,
            }
            .to_owned();
        }
    }

    if !p.has_visible_window {
        if !p.family_window_owner.is_empty() {
            let owner = localize_family_label(&p.family_window_owner, lang);
            return match lang {
                Lang::ZhCn => format!("所属 [{owner}] 的软件子进程"),
                Lang::EnUs => format!("Subprocess of [{owner}]"),
            };
        } else if (t & TAG_APP) != 0 && !p.parent_friendly.is_empty() && p.file_description.is_empty()
        {
            let parent = localize_family_label(&p.parent_friendly, lang);
            return match lang {
                Lang::ZhCn => format!("由 [{parent}] 启动的后台进程"),
                Lang::EnUs => format!("Background process spawned by [{parent}]"),
            };
        }
    }

    if p.is_bg_leech {
        return match lang {
            Lang::ZhCn => "无窗口后台持续占用 CPU/磁盘",
            Lang::EnUs => "Windowless background process using CPU/Disk",
        }
        .to_owned();
    }

    if let Some(ref st) = p.startup_match {
        return match lang {
            Lang::ZhCn => format!("开机自启：{}", st.localized_source(lang)),
            Lang::EnUs => format!("Startup: {}", st.localized_source(lang)),
        };
    }

    String::new()
}

#[inline]
pub fn is_core_protected(tags: u32) -> bool {
    (tags & TAG_CORE_PROTECTED) != 0
}
