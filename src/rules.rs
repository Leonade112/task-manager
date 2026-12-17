use crate::i18n::Lang;

/// 服务与组件停用安全分级（区分无副作用“放心停用”与影响特性的“按需停用”）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopSafety {
    /// 🟢 放心停用：无日常功能副作用（遥测、崩溃上报、离线地图、传真、零售演示、静默更新器等）
    SafeToDisable,
    /// 🟡 按需停用：停用可省资源，但会停用对应的系统特性（如本地搜索索引、打印、超级预读等）
    OnDemand,
}

/// 内置静态 Windows 服务停用规则（强类型双语文案，零外部 JSON）
#[derive(Clone, Copy, Debug)]
pub struct ServiceRule {
    pub service_name: &'static str,
    pub cn_name: &'static str,
    pub en_name: &'static str,
    pub safety: StopSafety,
    pub impact: &'static str,
    pub en_impact: &'static str,
}

impl ServiceRule {
    #[inline]
    pub fn display_name(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::ZhCn => self.cn_name,
            Lang::EnUs => self.en_name,
        }
    }

    #[inline]
    pub fn impact_desc(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::ZhCn => self.impact,
            Lang::EnUs => self.en_impact,
        }
    }
}

/// 内置静态独立进程停用规则（强类型双语文案）
#[derive(Clone, Copy, Debug)]
pub struct ProcessRule {
    pub process_name: &'static str,
    pub cn_name: &'static str,
    pub en_name: &'static str,
    pub safety: StopSafety,
    pub impact: &'static str,
    pub en_impact: &'static str,
}

impl ProcessRule {
    #[inline]
    pub fn display_name(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::ZhCn => self.cn_name,
            Lang::EnUs => self.en_name,
        }
    }

    #[inline]
    pub fn impact_desc(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::ZhCn => self.impact,
            Lang::EnUs => self.en_impact,
        }
    }
}

/// 浏览器厂商分类
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserKind {
    Edge,
    EdgeWebView2,
    Chrome,
}

impl BrowserKind {
    #[inline]
    pub fn brand_name(self) -> &'static str {
        match self {
            Self::Edge => "Edge",
            Self::EdgeWebView2 => "Edge WebView2",
            Self::Chrome => "Chrome",
        }
    }
}

/// 浏览器子进程红绿灯分级角色
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserRole {
    /// 主进程（无 --type= 且无 --no-startup-window）-> [勿杀·主控]
    MainProcess,
    /// 核心引擎（gpu-process / NetworkService / AudioService）-> [勿杀·核心]
    CoreEngine,
    /// 网页标签页（--type=renderer 非扩展）-> 结合 EcoQoS + CPU 区分休眠页/活跃页
    WebTab,
    /// 浏览器扩展（--type=renderer + --extension-process）-> [扩展插件]
    Extension,
    /// 其他浏览器内部服务子进程（存储/解码/代理等）
    UtilityProcess,
    /// 后台偷跑组件（--no-startup-window / crashpad-handler / MicrosoftEdgeUpdate.exe）-> [放心结束]
    BackgroundLeech,
    /// WebView2 内嵌网页进程（结合父进程显示宿主应用来源）
    WebView2,
}

/// 浏览器拆解结果
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BrowserClassification {
    pub kind: BrowserKind,
    pub role: BrowserRole,
    pub description: &'static str,
    pub en_description: &'static str,
}

impl BrowserClassification {
    #[inline]
    pub fn desc(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::ZhCn => self.description,
            Lang::EnUs => self.en_description,
        }
    }
}

/// 常见非核心 Windows 服务静态分级字典（严格区分 🟢放心停用 vs 🟡按需停用）
pub const SAFE_SERVICE_RULES: &[ServiceRule] = &[
    // ===== 🟢 放心停用（无日常功能副作用） =====
    ServiceRule {
        service_name: "DiagTrack",
        cn_name: "诊断跟踪/遥测服务",
        en_name: "Connected User Experiences & Telemetry",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：不影响任何日常功能，可减少后台数据上报与磁盘唤醒",
        en_impact: "Safe to stop: telemetry upload only, no daily-use impact",
    },
    ServiceRule {
        service_name: "dmwappushservice",
        cn_name: "设备管理 WAP 推送路由",
        en_name: "WAP Push Message Routing",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：遥测辅助路由服务，个人电脑完全无副作用",
        en_impact: "Safe to stop: telemetry routing helper, no side effects on PC",
    },
    ServiceRule {
        service_name: "WerSvc",
        cn_name: "Windows 错误报告服务",
        en_name: "Windows Error Reporting",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：程序崩溃时不再后台收集上报日志，不影响使用",
        en_impact: "Safe to stop: disables background crash report collection",
    },
    ServiceRule {
        service_name: "MapsBroker",
        cn_name: "离线地图管理器",
        en_name: "Downloaded Maps Manager",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：仅用于系统内置离线地图后台下载更新",
        en_impact: "Safe to stop: only updates built-in Windows offline maps",
    },
    ServiceRule {
        service_name: "Fax",
        cn_name: "Windows 传真服务",
        en_name: "Windows Fax Service",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：无传真硬件设备时完全无用",
        en_impact: "Safe to stop: unused unless a fax modem is connected",
    },
    ServiceRule {
        service_name: "RetailDemo",
        cn_name: "零售演示服务",
        en_name: "Retail Demo Service",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：卖场样机展示专用，个人电脑完全无用",
        en_impact: "Safe to stop: store demo mode only",
    },
    ServiceRule {
        service_name: "XblAuthManager",
        cn_name: "Xbox Live 身份验证",
        en_name: "Xbox Live Auth Manager",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：不玩微软商店/Xbox 联机游戏时无影响",
        en_impact: "Safe to stop: safe unless playing Xbox Live / MS Store games",
    },
    ServiceRule {
        service_name: "XblGameSave",
        cn_name: "Xbox Live 游戏云存档",
        en_name: "Xbox Live Game Save",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：不用 Xbox 云存档同步时无影响",
        en_impact: "Safe to stop: safe if Xbox cloud save sync is not needed",
    },
    ServiceRule {
        service_name: "XboxNetApiSvc",
        cn_name: "Xbox Live 网络服务",
        en_name: "Xbox Live Networking",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：不玩 Xbox 联机游戏时无影响",
        en_impact: "Safe to stop: safe unless playing Xbox online multiplayer",
    },
    ServiceRule {
        service_name: "XboxGipSvc",
        cn_name: "Xbox 配件管理服务",
        en_name: "Xbox Accessory Management",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：未使用 Xbox 无线手柄适配器时无影响",
        en_impact: "Safe to stop: safe if no Xbox wireless adapter is used",
    },
    ServiceRule {
        service_name: "edgeupdate",
        cn_name: "Edge 自动更新服务",
        en_name: "Edge Update Service",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：仅暂停后台静默检查更新，不影响 Edge 正常浏览",
        en_impact: "Safe to stop: pauses silent Edge updates without affecting browsing",
    },
    ServiceRule {
        service_name: "edgeupdatem",
        cn_name: "Edge 手动更新服务",
        en_name: "Edge Manual Update Service",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：仅暂停更新助手服务，不影响 Edge 正常浏览",
        en_impact: "Safe to stop: pauses Edge update helper, browsing unaffected",
    },
    ServiceRule {
        service_name: "MicrosoftEdgeElevationService",
        cn_name: "Edge 提权更新辅助",
        en_name: "Edge Elevation Service",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：非浏览器更新期间完全可安全停用",
        en_impact: "Safe to stop: only needed during browser elevation updates",
    },
    ServiceRule {
        service_name: "gupdate",
        cn_name: "Chrome 自动更新服务",
        en_name: "Google Update Service",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：仅暂停 Chrome 后台静默更新检查",
        en_impact: "Safe to stop: pauses silent Chrome update checks",
    },
    ServiceRule {
        service_name: "gupdatem",
        cn_name: "Chrome 手动更新服务",
        en_name: "Google Manual Update Service",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：仅暂停 Chrome 更新助手服务",
        en_impact: "Safe to stop: pauses Chrome update helper service",
    },
    ServiceRule {
        service_name: "RemoteRegistry",
        cn_name: "远程注册表服务",
        en_name: "Remote Registry",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：个人电脑建议关闭以减少远程风险",
        en_impact: "Safe to stop: recommended off on personal PCs",
    },
    ServiceRule {
        service_name: "PcaSvc",
        cn_name: "程序兼容性助手",
        en_name: "Program Compatibility Assistant",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：仅在旧程序异常退出时弹兼容提示，不影响现代软件",
        en_impact: "Safe to stop: legacy crash compatibility prompt only",
    },
    ServiceRule {
        service_name: "DusmSvc",
        cn_name: "数据使用量统计",
        en_name: "Data Usage Service",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：仅统计网络流量报表，停用不影响正常上网",
        en_impact: "Safe to stop: tracks network usage stats only, Internet unaffected",
    },
    // ===== 🟡 按需停用（关闭省资源，但会停用对应系统特性） =====
    ServiceRule {
        service_name: "WSearch",
        cn_name: "Windows 搜索索引",
        en_name: "Windows Search Indexer",
        safety: StopSafety::OnDemand,
        impact: "按需停用：不影响搜软件与网页，但任务栏/文件夹搜本地文件与全文内容会变慢或搜不全；常用本地搜索请勿停",
        en_impact: "On-demand: local file/content search in Explorer becomes slower; keep if used often",
    },
    ServiceRule {
        service_name: "Spooler",
        cn_name: "打印后台处理程序",
        en_name: "Print Spooler",
        safety: StopSafety::OnDemand,
        impact: "按需停用：停用后无法使用实体或虚拟打印机；无打印机可停",
        en_impact: "On-demand: disables physical/virtual printers; safe if no printer is used",
    },
    ServiceRule {
        service_name: "PrintNotify",
        cn_name: "打印机扩展与通知",
        en_name: "Printer Extensions & Notifications",
        safety: StopSafety::OnDemand,
        impact: "按需停用：停用后不显示打印机状态弹窗；无打印机可停",
        en_impact: "On-demand: disables printer status popups; safe without a printer",
    },
    ServiceRule {
        service_name: "SysMain",
        cn_name: "Superfetch 超级预读",
        en_name: "SysMain (Superfetch)",
        safety: StopSafety::OnDemand,
        impact: "按需停用：停用可降后台磁盘占用，但常用软件冷启动可能略变慢",
        en_impact: "On-demand: lowers background disk I/O, but cold app launches may slow slightly",
    },
    ServiceRule {
        service_name: "PhoneSvc",
        cn_name: "电话服务",
        en_name: "Phone Service",
        safety: StopSafety::OnDemand,
        impact: "按需停用：停用后无法使用电脑拨号/手机通话集成，不用该功能可停",
        en_impact: "On-demand: disables PC telephony / phone call integration",
    },
    ServiceRule {
        service_name: "WMPNetworkSvc",
        cn_name: "媒体播放器网络共享",
        en_name: "WMP Network Sharing",
        safety: StopSafety::OnDemand,
        impact: "按需停用：停用后局域网 DLNA 媒体共享不可用，不用可停",
        en_impact: "On-demand: disables LAN DLNA media sharing",
    },
    ServiceRule {
        service_name: "SEMgrSvc",
        cn_name: "支付与 NFC 管理器",
        en_name: "Payments and NFC/SE Manager",
        safety: StopSafety::OnDemand,
        impact: "按需停用：停用后 NFC 功能不可用；无 NFC 硬件的电脑可停",
        en_impact: "On-demand: disables NFC features; safe without NFC hardware",
    },
    ServiceRule {
        service_name: "icssvc",
        cn_name: "Windows 移动热点",
        en_name: "Windows Mobile Hotspot",
        safety: StopSafety::OnDemand,
        impact: "按需停用：停用后无法开启电脑 Wi-Fi 共享热点，不开热点可停",
        en_impact: "On-demand: disables PC Wi-Fi mobile hotspot sharing",
    },
    ServiceRule {
        service_name: "lfsvc",
        cn_name: "地理位置服务",
        en_name: "Geolocation Service",
        safety: StopSafety::OnDemand,
        impact: "按需停用：停用后天气/地图等应用无法自动定位，不需要定位可停",
        en_impact: "On-demand: disables automatic location for Weather/Maps apps",
    },
    ServiceRule {
        service_name: "TabletInputService",
        cn_name: "触摸键盘与手写服务",
        en_name: "Touch Keyboard & Handwriting",
        safety: StopSafety::OnDemand,
        impact: "按需停用：停用后触控屏幕键盘与手写面板不可用；非触屏台式机可停",
        en_impact: "On-demand: disables touch keyboard/handwriting; safe on non-touch PCs",
    },
];

/// 常见非核心独立进程静态分级字典
pub const SAFE_PROCESS_RULES: &[ProcessRule] = &[
    // ===== 🟢 放心停用 =====
    ProcessRule {
        process_name: "MicrosoftEdgeUpdate.exe",
        cn_name: "Edge 自动更新守护",
        en_name: "Edge Auto Updater",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：无界面后台更新程序，随时可安全结束，不影响 Edge 浏览",
        en_impact: "Safe to stop: headless background updater; Edge browsing unaffected",
    },
    ProcessRule {
        process_name: "GoogleUpdate.exe",
        cn_name: "Chrome 自动更新守护",
        en_name: "Chrome Auto Updater",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：无界面后台更新程序，随时可安全结束，不影响 Chrome 使用",
        en_impact: "Safe to stop: headless background updater; Chrome unaffected",
    },
    ProcessRule {
        process_name: "GoogleCrashHandler.exe",
        cn_name: "Google 崩溃上报器",
        en_name: "Google Crash Handler",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：后台崩溃诊断上报进程，可放心结束",
        en_impact: "Safe to stop: background crash diagnostic uploader",
    },
    ProcessRule {
        process_name: "GoogleCrashHandler64.exe",
        cn_name: "Google 崩溃上报器 (64位)",
        en_name: "Google Crash Handler (64-bit)",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：后台崩溃诊断上报进程，可放心结束",
        en_impact: "Safe to stop: 64-bit background crash uploader",
    },
    ProcessRule {
        process_name: "CompatTelRunner.exe",
        cn_name: "Windows 兼容性遥测扫描",
        en_name: "Windows Telemetry Runner",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：周期性高磁盘占用遥测扫描任务，可放心结束",
        en_impact: "Safe to stop: periodic disk-heavy telemetry scanner",
    },
    ProcessRule {
        process_name: "GameBarPresenceWriter.exe",
        cn_name: "Xbox 游戏状态上报",
        en_name: "Xbox Presence Writer",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：游戏状态检测后台组件，可放心结束",
        en_impact: "Safe to stop: Xbox game status background helper",
    },
    ProcessRule {
        process_name: "OneDriveStandaloneUpdater.exe",
        cn_name: "OneDrive 自动更新器",
        en_name: "OneDrive Standalone Updater",
        safety: StopSafety::SafeToDisable,
        impact: "放心停用：后台更新检查进程，可放心结束",
        en_impact: "Safe to stop: background update checker",
    },
    // ===== 🟡 按需停用 =====
    ProcessRule {
        process_name: "SearchIndexer.exe",
        cn_name: "Windows 搜索索引器",
        en_name: "Windows Search Indexer",
        safety: StopSafety::OnDemand,
        impact: "按需停用：不影响搜软件与网页，但任务栏/文件夹搜本地文件与全文内容会变慢或搜不全；常用本地搜索请勿停",
        en_impact: "On-demand: slows local file/content search in Explorer; keep if used often",
    },
    ProcessRule {
        process_name: "SearchProtocolHost.exe",
        cn_name: "Windows 搜索协议宿主",
        en_name: "Windows Search Protocol Host",
        safety: StopSafety::OnDemand,
        impact: "按需停用：本地文件搜索索引子进程，常用本地搜索请勿停",
        en_impact: "On-demand: local search indexing worker; keep if using Windows Search",
    },
    ProcessRule {
        process_name: "SearchFilterHost.exe",
        cn_name: "Windows 搜索过滤宿主",
        en_name: "Windows Search Filter Host",
        safety: StopSafety::OnDemand,
        impact: "按需停用：本地文件内容提取子进程，常用本地搜索请勿停",
        en_impact: "On-demand: local search content filter worker",
    },
    ProcessRule {
        process_name: "spoolsv.exe",
        cn_name: "打印后台处理程序",
        en_name: "Print Spooler",
        safety: StopSafety::OnDemand,
        impact: "按需停用：停用后无法使用打印机，无打印机可停",
        en_impact: "On-demand: disables printers; safe if no printer is used",
    },
    ProcessRule {
        process_name: "GameBar.exe",
        cn_name: "Xbox Game Bar 覆盖层",
        en_name: "Xbox Game Bar Overlay",
        safety: StopSafety::OnDemand,
        impact: "按需停用：停用后 Win+G 录屏/性能悬浮层暂不可用，不用可停",
        en_impact: "On-demand: disables Win+G overlay/recording until relaunched",
    },
    ProcessRule {
        process_name: "PhoneExperienceHost.exe",
        cn_name: "手机连接后台宿主",
        en_name: "Phone Link Background Host",
        safety: StopSafety::OnDemand,
        impact: "按需停用：停用后 Windows 手机互联通知/照片同步暂停，不用可停",
        en_impact: "On-demand: pauses Phone Link notifications & photo sync",
    },
    ProcessRule {
        process_name: "Widgets.exe",
        cn_name: "Win11 资讯小组件",
        en_name: "Windows 11 Widgets",
        safety: StopSafety::OnDemand,
        impact: "按需停用：停用后任务栏天气/资讯小组件暂不可用，不用可停",
        en_impact: "On-demand: disables taskbar Widgets board until reopened",
    },
    ProcessRule {
        process_name: "WidgetService.exe",
        cn_name: "Win11 小组件服务宿主",
        en_name: "Windows Widgets Service",
        safety: StopSafety::OnDemand,
        impact: "按需停用：停用后可释放小组件及其 WebView2 内存，不用小组件可停",
        en_impact: "On-demand: frees Widgets + WebView2 RAM if Widgets aren't used",
    },
];

pub fn find_safe_service_rule(service_name: &str) -> Option<&'static ServiceRule> {
    SAFE_SERVICE_RULES
        .iter()
        .find(|r| r.service_name.eq_ignore_ascii_case(service_name))
}

pub fn find_safe_process_rule(process_name: &str) -> Option<&'static ProcessRule> {
    SAFE_PROCESS_RULES
        .iter()
        .find(|r| r.process_name.eq_ignore_ascii_case(process_name))
}

/// 识别第三方软件常见后台残留进程特征，返回 `(中文说明, 英文说明)`
pub fn match_background_residue(
    process_name: &str,
    image_path: &str,
) -> Option<(&'static str, &'static str)> {
    if is_windows_dir_path(image_path) {
        return None;
    }

    let lower = process_name.to_ascii_lowercase();
    if lower.contains("updater") || lower.ends_with("update.exe") || lower.contains("autoupdate") {
        return Some(("第三方后台更新器", "3rd-party background updater"));
    }
    if lower.contains("crashhandler")
        || lower.contains("crashreporter")
        || lower.contains("crashpad")
        || lower.contains("bugreport")
    {
        return Some(("第三方崩溃上报进程", "3rd-party crash reporter"));
    }
    if lower.contains("telemetry") || lower.contains("feedback") {
        return Some(("第三方遥测后台进程", "3rd-party telemetry worker"));
    }
    if lower.contains("helper")
        || lower.contains("assistant")
        || lower.contains("tray")
        || lower.contains("daemon")
    {
        return Some(("第三方常驻辅助进程", "3rd-party resident helper"));
    }

    None
}

pub fn is_windows_dir_path(image_path: &str) -> bool {
    if image_path.len() < 11 {
        return false;
    }
    let bytes = image_path.as_bytes();
    if bytes.len() >= 11 && bytes[1] == b':' && bytes[2] == b'\\' {
        let rest = &image_path[3..];
        return rest
            .get(..8)
            .is_some_and(|p| p.eq_ignore_ascii_case("windows\\"));
    }
    image_path
        .get(..12)
        .is_some_and(|p| p.eq_ignore_ascii_case("\\systemroot\\"))
}

/// 判断路径是否位于系统内置 Windows Defender / Security Health 核心安全防线目录
pub fn is_windows_defender_path(image_path: &str) -> bool {
    let bytes = image_path.as_bytes();
    if bytes.len() < 16 || bytes[1] != b':' || bytes[2] != b'\\' {
        return false;
    }
    let rest = &image_path[3..];
    const PREFIXES: &[&str] = &[
        "programdata\\microsoft\\windows defender\\",
        "program files\\windows defender\\",
        "program files (x86)\\windows defender\\",
        "program files\\windows defender advanced threat protection\\",
        "programdata\\microsoft\\windows security health\\",
    ];
    PREFIXES.iter().any(|prefix| {
        rest.len() >= prefix.len()
            && rest.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
    })
}

/// 判断聚合分组键是否属于系统内置 Windows Defender / Security Health 核心安全防线组
pub fn is_windows_defender_group(group_key: &str) -> bool {
    let Some(path_part) = group_key.strip_prefix("root:") else {
        return false;
    };
    let bytes = path_part.as_bytes();
    if bytes.len() < 15 || bytes[1] != b':' || bytes[2] != b'\\' {
        return false;
    }
    let rest = &path_part[3..];
    const ROOTS: &[&str] = &[
        "programdata\\microsoft\\windows defender",
        "program files\\windows defender",
        "program files (x86)\\windows defender",
        "program files\\windows defender advanced threat protection",
        "programdata\\microsoft\\windows security health",
    ];
    ROOTS.iter().any(|r| {
        rest.eq_ignore_ascii_case(r)
            || (rest.len() > r.len()
                && rest.as_bytes()[r.len()] == b'\\'
                && rest.as_bytes()[..r.len()].eq_ignore_ascii_case(r.as_bytes()))
    })
}

fn contains_ascii_ignore_case(haystack: &str, needle: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() || h.len() < n.len() {
        return false;
    }
    h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
}

/// Edge / Chrome / WebView2 命令行红绿灯精细拆解
pub fn classify_browser(
    process_name: &str,
    command_line: &str,
    has_visible_window: bool,
) -> Option<BrowserClassification> {
    if process_name.eq_ignore_ascii_case("MicrosoftEdgeUpdate.exe")
        || process_name.eq_ignore_ascii_case("elevation_service.exe")
    {
        return Some(BrowserClassification {
            kind: BrowserKind::Edge,
            role: BrowserRole::BackgroundLeech,
            description: "后台更新组件",
            en_description: "Background updater component",
        });
    }

    if process_name.eq_ignore_ascii_case("msedgewebview2.exe") {
        let (description, en_description) =
            if contains_ascii_ignore_case(command_line, "--type=gpu-process") {
                ("内嵌网页 GPU 渲染", "WebView2 GPU renderer")
            } else if contains_ascii_ignore_case(command_line, "--type=renderer") {
                ("内嵌网页渲染页", "WebView2 page renderer")
            } else if contains_ascii_ignore_case(command_line, "network.mojom.NetworkService") {
                ("内嵌网页网络服务", "WebView2 network service")
            } else {
                ("内嵌网页宿主组件", "WebView2 host component")
            };
        return Some(BrowserClassification {
            kind: BrowserKind::EdgeWebView2,
            role: BrowserRole::WebView2,
            description,
            en_description,
        });
    }

    let kind = if process_name.eq_ignore_ascii_case("msedge.exe") {
        BrowserKind::Edge
    } else if process_name.eq_ignore_ascii_case("chrome.exe") {
        BrowserKind::Chrome
    } else {
        return None;
    };

    if contains_ascii_ignore_case(command_line, "--no-startup-window")
        || contains_ascii_ignore_case(command_line, "--type=crashpad-handler")
    {
        return Some(BrowserClassification {
            kind,
            role: BrowserRole::BackgroundLeech,
            description: "后台启动加速 / 崩溃上报组件",
            en_description: "Startup boost / crashpad background process",
        });
    }

    if contains_ascii_ignore_case(command_line, "--type=renderer") {
        if contains_ascii_ignore_case(command_line, "--extension-process") {
            return Some(BrowserClassification {
                kind,
                role: BrowserRole::Extension,
                description: match kind {
                    BrowserKind::Edge => "Edge 扩展插件",
                    _ => "Chrome 扩展插件",
                },
                en_description: match kind {
                    BrowserKind::Edge => "Edge Extension",
                    _ => "Chrome Extension",
                },
            });
        }
        return Some(BrowserClassification {
            kind,
            role: BrowserRole::WebTab,
            description: "网页标签页",
            en_description: "Browser tab",
        });
    }

    if contains_ascii_ignore_case(command_line, "--type=gpu-process") {
        return Some(BrowserClassification {
            kind,
            role: BrowserRole::CoreEngine,
            description: "GPU 渲染引擎",
            en_description: "GPU rendering engine",
        });
    }

    if contains_ascii_ignore_case(command_line, "--type=utility") {
        if contains_ascii_ignore_case(command_line, "network.mojom.NetworkService") {
            return Some(BrowserClassification {
                kind,
                role: BrowserRole::CoreEngine,
                description: "网络核心引擎",
                en_description: "Network core engine",
            });
        }
        if contains_ascii_ignore_case(command_line, "audio.mojom.AudioService") {
            return Some(BrowserClassification {
                kind,
                role: BrowserRole::CoreEngine,
                description: "音频核心引擎",
                en_description: "Audio core engine",
            });
        }
        if contains_ascii_ignore_case(command_line, "storage.mojom.StorageService") {
            return Some(BrowserClassification {
                kind,
                role: BrowserRole::UtilityProcess,
                description: "本地存储子进程",
                en_description: "Storage utility subprocess",
            });
        }
        return Some(BrowserClassification {
            kind,
            role: BrowserRole::UtilityProcess,
            description: "辅助工具子进程",
            en_description: "Browser utility subprocess",
        });
    }

    if contains_ascii_ignore_case(command_line, "--type=") {
        return Some(BrowserClassification {
            kind,
            role: BrowserRole::UtilityProcess,
            description: "内部辅助子进程",
            en_description: "Internal utility subprocess",
        });
    }

    if !command_line.is_empty() || has_visible_window {
        Some(BrowserClassification {
            kind,
            role: BrowserRole::MainProcess,
            description: match kind {
                BrowserKind::Edge => "Edge 浏览器主控（关闭将退出全部网页）",
                _ => "Chrome 浏览器主控（关闭将退出全部网页）",
            },
            en_description: match kind {
                BrowserKind::Edge => "Edge main browser (closing exits all tabs)",
                _ => "Chrome main browser (closing exits all tabs)",
            },
        })
    } else {
        Some(BrowserClassification {
            kind,
            role: BrowserRole::UtilityProcess,
            description: "浏览器受限子进程",
            en_description: "Restricted browser subprocess",
        })
    }
}
