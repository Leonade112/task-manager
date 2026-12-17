use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::ptr::{null, null_mut};

use windows_sys::core::w;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, FALSE};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegEnumValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE,
    KEY_WOW64_32KEY, REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows_sys::Win32::System::Services::{
    ChangeServiceConfigW, OpenSCManagerW, OpenServiceW, SC_MANAGER_CONNECT, SERVICE_CHANGE_CONFIG,
    SERVICE_DEMAND_START, SERVICE_NO_CHANGE,
};

use crate::i18n::Lang;
use crate::tags::is_core_service;
use crate::theme::{ThemePreference, UiPerfMode};
use crate::win_api::{current_system_filetime_u64, to_wide, SafeScHandle};

/// 自启项来源类型（支持写入 StartupApproved 或服务改为手动，100% 安全可逆）
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartupKind {
    HkcuRun,
    HklmRun,
    HklmRunWow6432,
    HkcuStartupFolder,
    CommonStartupFolder,
    AutoService(String),
}

/// 匹配到运行中进程的开机自启溯源记录
#[derive(Clone, Debug)]
pub struct StartupMatch {
    pub kind: StartupKind,
    pub entry_name: String,
    pub source_label: String,
}

impl StartupMatch {
    pub fn localized_source(&self, lang: Lang) -> String {
        match lang {
            Lang::ZhCn => self.source_label.clone(),
            Lang::EnUs => match &self.kind {
                StartupKind::HkcuRun => format!("HKCU\\Run ({})", self.entry_name),
                StartupKind::HklmRun => format!("HKLM\\Run ({})", self.entry_name),
                StartupKind::HklmRunWow6432 => format!("HKLM\\Run32 ({})", self.entry_name),
                StartupKind::HkcuStartupFolder => {
                    format!("User Startup Folder ({})", self.entry_name)
                }
                StartupKind::CommonStartupFolder => {
                    format!("Common Startup Folder ({})", self.entry_name)
                }
                StartupKind::AutoService(svc) => format!("Windows Auto Service ({svc})"),
            },
        }
    }
}

struct RawStartupEntry {
    kind: StartupKind,
    entry_name: String,
    source_label: String,
    exe_name_lower: String,
    exe_path_lower: String,
}

/// 已启用开机自启索引（按路径与可执行文件名快速匹配，周期低频刷新）
pub struct StartupIndex {
    by_path: HashMap<String, StartupMatch>,
    by_exe_name: HashMap<String, StartupMatch>,
    auto_services: HashSet<String>,
}

impl StartupIndex {
    pub fn scan() -> Self {
        let mut by_path = HashMap::with_capacity(64);
        let mut by_exe_name = HashMap::with_capacity(64);

        let mut entries = Vec::with_capacity(64);
        scan_run_key(
            HKEY_CURRENT_USER,
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run",
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run",
            0,
            StartupKind::HkcuRun,
            "HKCU\\Run",
            &mut entries,
        );
        scan_run_key(
            HKEY_CURRENT_USER,
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\RunOnce",
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run",
            0,
            StartupKind::HkcuRun,
            "HKCU\\RunOnce",
            &mut entries,
        );
        scan_run_key(
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run",
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run",
            0,
            StartupKind::HklmRun,
            "HKLM\\Run",
            &mut entries,
        );
        scan_run_key(
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run",
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run32",
            KEY_WOW64_32KEY,
            StartupKind::HklmRunWow6432,
            "HKLM\\Run (32位)",
            &mut entries,
        );

        scan_startup_folder(
            std::env::var("APPDATA")
                .ok()
                .map(|p| PathBuf::from(p).join("Microsoft\\Windows\\Start Menu\\Programs\\Startup")),
            HKEY_CURRENT_USER,
            StartupKind::HkcuStartupFolder,
            "用户启动文件夹",
            &mut entries,
        );
        scan_startup_folder(
            std::env::var("PROGRAMDATA")
                .ok()
                .map(|p| PathBuf::from(p).join("Microsoft\\Windows\\Start Menu\\Programs\\Startup")),
            HKEY_LOCAL_MACHINE,
            StartupKind::CommonStartupFolder,
            "公用启动文件夹",
            &mut entries,
        );

        for e in entries {
            let m = StartupMatch {
                kind: e.kind,
                entry_name: e.entry_name,
                source_label: e.source_label,
            };
            if !e.exe_path_lower.is_empty() {
                by_path.entry(e.exe_path_lower).or_insert_with(|| m.clone());
            }
            if !e.exe_name_lower.is_empty() {
                by_exe_name.entry(e.exe_name_lower).or_insert(m);
            }
        }

        Self {
            by_path,
            by_exe_name,
            auto_services: HashSet::new(),
        }
    }

    /// 检查给定进程是否命中注册表/启动文件夹/自启服务
    pub fn match_process(
        &mut self,
        proc_name: &str,
        image_path: &str,
        services: &[String],
    ) -> Option<StartupMatch> {
        if !image_path.is_empty() {
            let p_low = image_path.to_ascii_lowercase();
            if let Some(m) = self.by_path.get(&p_low) {
                return Some(m.clone());
            }
        }
        let name_low = proc_name.to_ascii_lowercase();
        if let Some(m) = self.by_exe_name.get(&name_low) {
            return Some(m.clone());
        }
        for svc in services {
            if is_core_service(svc) {
                continue;
            }
            let svc_low = svc.to_ascii_lowercase();
            if self.auto_services.contains(&svc_low) || is_service_auto_start(svc) {
                self.auto_services.insert(svc_low);
                return Some(StartupMatch {
                    kind: StartupKind::AutoService(svc.clone()),
                    entry_name: svc.clone(),
                    source_label: format!("Windows 自启服务 ({svc})"),
                });
            }
        }
        None
    }
}

/// 安全可逆地禁用指定开机自启项：
/// - 注册表 Run / 启动文件夹：向 StartupApproved 写入 [0x03,0,0,0] + 8 字节当前 FILETIME（可在系统任务管理器一键恢复）
/// - 自启服务：通过 ChangeServiceConfigW 改为 SERVICE_DEMAND_START（手动启动）
pub fn disable_startup_entry(m: &StartupMatch, lang: Lang) -> Result<String, String> {
    match &m.kind {
        StartupKind::HkcuRun => {
            write_startup_approved(
                HKEY_CURRENT_USER,
                "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run",
                &m.entry_name,
                lang,
            )?;
            Ok(match lang {
                Lang::ZhCn => format!("已可逆禁用自启项 [{}]（写入 HKCU StartupApproved\\Run）", m.entry_name),
                Lang::EnUs => format!("Disabled startup item [{}] (HKCU StartupApproved\\Run)", m.entry_name),
            })
        }
        StartupKind::HklmRun => {
            write_startup_approved(
                HKEY_LOCAL_MACHINE,
                "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run",
                &m.entry_name,
                lang,
            )?;
            Ok(match lang {
                Lang::ZhCn => format!("已可逆禁用自启项 [{}]（写入 HKLM StartupApproved\\Run）", m.entry_name),
                Lang::EnUs => format!("Disabled startup item [{}] (HKLM StartupApproved\\Run)", m.entry_name),
            })
        }
        StartupKind::HklmRunWow6432 => {
            write_startup_approved(
                HKEY_LOCAL_MACHINE,
                "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run32",
                &m.entry_name,
                lang,
            )?;
            Ok(match lang {
                Lang::ZhCn => format!("已可逆禁用 32 位自启项 [{}]（写入 HKLM StartupApproved\\Run32）", m.entry_name),
                Lang::EnUs => format!("Disabled 32-bit startup item [{}] (HKLM StartupApproved\\Run32)", m.entry_name),
            })
        }
        StartupKind::HkcuStartupFolder => {
            write_startup_approved(
                HKEY_CURRENT_USER,
                "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\StartupFolder",
                &m.entry_name,
                lang,
            )?;
            Ok(match lang {
                Lang::ZhCn => format!("已可逆禁用启动文件夹项 [{}]", m.entry_name),
                Lang::EnUs => format!("Disabled startup folder item [{}]", m.entry_name),
            })
        }
        StartupKind::CommonStartupFolder => {
            write_startup_approved(
                HKEY_LOCAL_MACHINE,
                "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\StartupFolder",
                &m.entry_name,
                lang,
            )?;
            Ok(match lang {
                Lang::ZhCn => format!("已可逆禁用公用启动文件夹项 [{}]", m.entry_name),
                Lang::EnUs => format!("Disabled common startup folder item [{}]", m.entry_name),
            })
        }
        StartupKind::AutoService(svc_name) => {
            if is_core_service(svc_name) {
                return Err(match lang {
                    Lang::ZhCn => "系统核心服务禁止修改启动类型".to_owned(),
                    Lang::EnUs => "Cannot change startup type of a core system service".to_owned(),
                });
            }
            set_service_manual_start(svc_name, lang)?;
            Ok(match lang {
                Lang::ZhCn => format!("已将服务 [{}] 启动类型改为“手动”（可随时恢复）", svc_name),
                Lang::EnUs => format!("Set service [{}] startup type to Manual", svc_name),
            })
        }
    }
}

fn write_startup_approved(root: HKEY, subkey: &str, value_name: &str, lang: Lang) -> Result<(), String> {
    let wide_sub = to_wide(subkey);
    let mut hkey: HKEY = null_mut();
    let status = unsafe {
        RegCreateKeyExW(
            root,
            wide_sub.as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            null(),
            &mut hkey,
            null_mut(),
        )
    };
    if status != ERROR_SUCCESS || hkey.is_null() {
        return Err(match lang {
            Lang::ZhCn => format!("打开 StartupApproved 键失败（错误码 {status}）"),
            Lang::EnUs => format!("Failed to open StartupApproved key (error {status})"),
        });
    }

    let ft = current_system_filetime_u64();
    let mut payload = [0u8; 12];
    payload[0] = 0x03; // Windows 标准禁用标记（奇数首字节 = Disabled）
    payload[4..12].copy_from_slice(&ft.to_le_bytes());

    let wide_val = to_wide(value_name);
    let set_res = unsafe {
        RegSetValueExW(
            hkey,
            wide_val.as_ptr(),
            0,
            REG_BINARY,
            payload.as_ptr(),
            payload.len() as u32,
        )
    };
    unsafe { RegCloseKey(hkey) };

    if set_res == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(match lang {
            Lang::ZhCn => format!("写入 StartupApproved 禁用标记失败（错误码 {set_res}）"),
            Lang::EnUs => format!("Failed to write StartupApproved flag (error {set_res})"),
        })
    }
}

fn set_service_manual_start(service_name: &str, lang: Lang) -> Result<(), String> {
    let scm = SafeScHandle::new(unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT) })
        .ok_or_else(|| match lang {
            Lang::ZhCn => format!("打开服务管理器失败（错误码 {}）", unsafe { GetLastError() }),
            Lang::EnUs => format!("Failed to open SCM (error {})", unsafe { GetLastError() }),
        })?;
    let wide_svc = to_wide(service_name);
    let svc = SafeScHandle::new(unsafe {
        OpenServiceW(scm.as_raw(), wide_svc.as_ptr(), SERVICE_CHANGE_CONFIG)
    })
    .ok_or_else(|| match lang {
        Lang::ZhCn => format!("打开服务 {} 失败（错误码 {}）", service_name, unsafe { GetLastError() }),
        Lang::EnUs => format!("Failed to open service {} (error {})", service_name, unsafe { GetLastError() }),
    })?;

    let ok = unsafe {
        ChangeServiceConfigW(
            svc.as_raw(),
            SERVICE_NO_CHANGE,
            SERVICE_DEMAND_START,
            SERVICE_NO_CHANGE,
            null(),
            null(),
            null_mut(),
            null(),
            null(),
            null(),
            null(),
        )
    };
    if ok != FALSE {
        Ok(())
    } else {
        Err(match lang {
            Lang::ZhCn => format!("修改服务启动类型失败（错误码 {}）", unsafe { GetLastError() }),
            Lang::EnUs => format!("Failed to update service startup type (error {})", unsafe { GetLastError() }),
        })
    }
}

fn is_service_auto_start(service_name: &str) -> bool {
    let path = to_wide(&format!(
        "SYSTEM\\CurrentControlSet\\Services\\{service_name}"
    ));
    let mut hkey: HKEY = null_mut();
    if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, path.as_ptr(), 0, KEY_READ, &mut hkey) }
        != ERROR_SUCCESS
        || hkey.is_null()
    {
        return false;
    }
    let mut val: u32 = 0;
    let mut val_len = std::mem::size_of::<u32>() as u32;
    let mut val_type: u32 = 0;
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            w!("Start"),
            null(),
            &mut val_type,
            &mut val as *mut u32 as *mut u8,
            &mut val_len,
        )
    };
    unsafe { RegCloseKey(hkey) };
    // SERVICE_AUTO_START == 2
    ok == ERROR_SUCCESS && val_type == REG_DWORD && val == 2
}

/// 读取 StartupApproved 键判断某个自启项是否已被禁用（首字节为奇数即已禁用，如 0x03/0x07）
fn is_disabled_in_approved(root: HKEY, approved_subkey: &str, entry_name: &str) -> bool {
    let wide_sub = to_wide(approved_subkey);
    let mut hkey: HKEY = null_mut();
    if unsafe { RegOpenKeyExW(root, wide_sub.as_ptr(), 0, KEY_READ, &mut hkey) } != ERROR_SUCCESS
        || hkey.is_null()
    {
        return false;
    }
    let wide_name = to_wide(entry_name);
    let mut buf = [0u8; 32];
    let mut len = buf.len() as u32;
    let mut ty: u32 = 0;
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            wide_name.as_ptr(),
            null(),
            &mut ty,
            buf.as_mut_ptr(),
            &mut len,
        )
    };
    unsafe { RegCloseKey(hkey) };
    ok == ERROR_SUCCESS && ty == REG_BINARY && len >= 1 && (buf[0] & 1) == 1
}

fn scan_run_key(
    root: HKEY,
    run_subkey: &str,
    approved_subkey: &str,
    extra_access: u32,
    kind: StartupKind,
    label_prefix: &str,
    out: &mut Vec<RawStartupEntry>,
) {
    let wide_sub = to_wide(run_subkey);
    let mut hkey: HKEY = null_mut();
    if unsafe { RegOpenKeyExW(root, wide_sub.as_ptr(), 0, KEY_READ | extra_access, &mut hkey) }
        != ERROR_SUCCESS
        || hkey.is_null()
    {
        return;
    }

    let mut name_buf = vec![0u16; 256];
    let mut data_buf = vec![0u8; 2048];

    for idx in 0..512u32 {
        let mut name_len = name_buf.len() as u32;
        let mut data_len = data_buf.len() as u32;
        let mut val_type: u32 = 0;

        let status = unsafe {
            RegEnumValueW(
                hkey,
                idx,
                name_buf.as_mut_ptr(),
                &mut name_len,
                null(),
                &mut val_type,
                data_buf.as_mut_ptr(),
                &mut data_len,
            )
        };
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        if status != ERROR_SUCCESS || (val_type != REG_SZ && val_type != REG_EXPAND_SZ) {
            continue;
        }

        let entry_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        if entry_name.is_empty() || is_disabled_in_approved(root, approved_subkey, &entry_name) {
            continue;
        }

        let u16_len = (data_len as usize) / 2;
        let wide_cmd: Vec<u16> = data_buf[..u16_len * 2]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let nul = wide_cmd.iter().position(|&c| c == 0).unwrap_or(wide_cmd.len());
        let cmd_str = String::from_utf16_lossy(&wide_cmd[..nul]);

        let (exe_path_lower, exe_name_lower) = extract_exe_from_command(&cmd_str);
        if exe_name_lower.is_empty() {
            continue;
        }

        out.push(RawStartupEntry {
            kind: kind.clone(),
            entry_name: entry_name.clone(),
            source_label: format!("{label_prefix} ({entry_name})"),
            exe_name_lower,
            exe_path_lower,
        });
    }

    unsafe { RegCloseKey(hkey) };
}

fn scan_startup_folder(
    dir: Option<PathBuf>,
    approved_root: HKEY,
    kind: StartupKind,
    label_prefix: &str,
    out: &mut Vec<RawStartupEntry>,
) {
    let Some(path) = dir else {
        return;
    };
    let Ok(read_dir) = fs::read_dir(path) else {
        return;
    };

    const APPROVED_FOLDER: &str =
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\StartupFolder";

    for entry in read_dir.flatten() {
        let fname = entry.file_name().to_string_lossy().into_owned();
        let lower = fname.to_ascii_lowercase();
        if lower == "desktop.ini" || is_disabled_in_approved(approved_root, APPROVED_FOLDER, &fname)
        {
            continue;
        }
        let stem = lower
            .strip_suffix(".lnk")
            .or_else(|| lower.strip_suffix(".exe"))
            .unwrap_or(&lower);
        let exe_guess = if stem.ends_with(".exe") {
            stem.to_owned()
        } else {
            format!("{stem}.exe")
        };
        let full_lower = entry.path().to_string_lossy().to_ascii_lowercase();
        out.push(RawStartupEntry {
            kind: kind.clone(),
            entry_name: fname.clone(),
            source_label: format!("{label_prefix} ({fname})"),
            exe_name_lower: exe_guess,
            exe_path_lower: if lower.ends_with(".exe") {
                full_lower
            } else {
                String::new()
            },
        });
    }
}

/// 从注册表 Run 命令行提取规范化的可执行文件路径与文件名（支持引号路径与带参命令行）
fn extract_exe_from_command(cmd: &str) -> (String, String) {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return (String::new(), String::new());
    }

    let raw_path = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next().unwrap_or("")
    } else if let Some(idx) = trimmed.to_ascii_lowercase().find(".exe") {
        &trimmed[..idx + 4]
    } else {
        trimmed.split_whitespace().next().unwrap_or("")
    };

    let clean = raw_path.trim().trim_matches('"');
    let path_lower = clean.to_ascii_lowercase();
    let exe_name = clean
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();

    (path_lower, exe_name)
}

// ============================================================================
// 轻量纯文本持久化自动效率规则（smart-task-manager.cfg，手写逐行解析，零 serde）
// ============================================================================

/// 性能历史回溯保留策略（持久化保存为 history_retention=session|1d|7d|30d）
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HistoryRetention {
    #[default]
    Session,
    Days1,
    Days7,
    Days30,
}

impl HistoryRetention {
    pub fn from_cfg_str(s: &str) -> Self {
        let t = s.trim();
        if t.eq_ignore_ascii_case("1d") {
            Self::Days1
        } else if t.eq_ignore_ascii_case("7d") {
            Self::Days7
        } else if t.eq_ignore_ascii_case("30d") {
            Self::Days30
        } else {
            Self::Session
        }
    }

    #[inline]
    pub fn as_cfg_str(self) -> &'static str {
        match self {
            Self::Session => "session",
            Self::Days1 => "1d",
            Self::Days7 => "7d",
            Self::Days30 => "30d",
        }
    }
}

pub struct AutoEcoRules {
    path: PathBuf,
    names: HashSet<String>,
    lang: Lang,
    theme_pref: ThemePreference,
    ui_mode: UiPerfMode,
    close_to_tray: bool,
    refresh_ms: u32,
    history_retention: HistoryRetention,
}

impl AutoEcoRules {
    pub fn load() -> Self {
        let path = resolve_cfg_path();
        let mut names = HashSet::new();
        let mut lang = Lang::ZhCn;
        let mut theme_pref = ThemePreference::System;
        let mut ui_mode = UiPerfMode::Rich;
        let mut close_to_tray = false;
        let mut refresh_ms: u32 = 2000;
        let mut history_retention = HistoryRetention::Session;
        if let Ok(content) = fs::read_to_string(&path) {
            for line in content.lines() {
                let t = line.trim();
                if t.is_empty() || t.starts_with('#') || t.starts_with(';') {
                    continue;
                }
                if let Some((k, v)) = t.split_once('=') {
                    let key = k.trim();
                    let val = v.trim();
                    if key.eq_ignore_ascii_case("lang") {
                        lang = Lang::from_cfg_str(val);
                    } else if key.eq_ignore_ascii_case("theme") {
                        theme_pref = ThemePreference::from_cfg_str(val);
                    } else if key.eq_ignore_ascii_case("ui_mode") {
                        ui_mode = UiPerfMode::from_cfg_str(val);
                    } else if key.eq_ignore_ascii_case("close_to_tray") {
                        close_to_tray = val.eq_ignore_ascii_case("true") || val == "1";
                    } else if key.eq_ignore_ascii_case("refresh_ms") {
                        if let Ok(ms) = val.parse::<u32>() {
                            if matches!(ms, 1000 | 2000 | 5000) {
                                refresh_ms = ms;
                            }
                        }
                    } else if key.eq_ignore_ascii_case("history_retention") {
                        history_retention = HistoryRetention::from_cfg_str(val);
                    }
                    continue;
                }
                names.insert(t.to_ascii_lowercase());
            }
        }
        Self {
            path,
            names,
            lang,
            theme_pref,
            ui_mode,
            close_to_tray,
            refresh_ms,
            history_retention,
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let mut sorted: Vec<&str> = self.names.iter().map(String::as_str).collect();
        sorted.sort_unstable();
        let mut buf = String::from(
            "# ClearPulse config (lang=zh|en, theme=light|midnight|system, ui_mode=rich|lightweight, close_to_tray=true|false, refresh_ms=1000|2000|5000, history_retention=session|1d|7d|30d, and auto-eco exe names)\r\n",
        );
        buf.push_str(&format!("lang={}\r\n", self.lang.as_cfg_str()));
        buf.push_str(&format!("theme={}\r\n", self.theme_pref.as_cfg_str()));
        buf.push_str(&format!("ui_mode={}\r\n", self.ui_mode.as_cfg_str()));
        buf.push_str(&format!("close_to_tray={}\r\n", self.close_to_tray));
        buf.push_str(&format!("refresh_ms={}\r\n", self.refresh_ms));
        buf.push_str(&format!(
            "history_retention={}\r\n",
            self.history_retention.as_cfg_str()
        ));
        for name in sorted {
            buf.push_str(name);
            buf.push_str("\r\n");
        }
        fs::write(&self.path, buf).map_err(|e| match self.lang {
            Lang::ZhCn => format!("保存配置文件失败: {e}"),
            Lang::EnUs => format!("Failed to save config file: {e}"),
        })
    }

    #[inline]
    pub fn cfg_path(&self) -> &std::path::Path {
        &self.path
    }

    #[inline]
    pub fn lang(&self) -> Lang {
        self.lang
    }

    #[inline]
    pub fn theme_pref(&self) -> ThemePreference {
        self.theme_pref
    }

    #[inline]
    pub fn ui_mode(&self) -> UiPerfMode {
        self.ui_mode
    }

    #[inline]
    pub fn close_to_tray(&self) -> bool {
        self.close_to_tray
    }

    #[inline]
    pub fn refresh_ms(&self) -> u32 {
        self.refresh_ms
    }

    #[inline]
    pub fn history_retention(&self) -> HistoryRetention {
        self.history_retention
    }

    pub fn set_lang(&mut self, lang: Lang) -> Result<(), String> {
        if self.lang != lang {
            self.lang = lang;
            self.save()?;
        }
        Ok(())
    }

    pub fn set_theme_pref(&mut self, pref: ThemePreference) -> Result<(), String> {
        if self.theme_pref != pref {
            self.theme_pref = pref;
            self.save()?;
        }
        Ok(())
    }

    pub fn set_ui_mode(&mut self, mode: UiPerfMode) -> Result<(), String> {
        if self.ui_mode != mode {
            self.ui_mode = mode;
            self.save()?;
        }
        Ok(())
    }

    pub fn set_close_to_tray(&mut self, enabled: bool) -> Result<(), String> {
        if self.close_to_tray != enabled {
            self.close_to_tray = enabled;
            self.save()?;
        }
        Ok(())
    }

    pub fn set_refresh_ms(&mut self, ms: u32) -> Result<(), String> {
        let clamped = match ms {
            1000 | 2000 | 5000 => ms,
            _ => 2000,
        };
        if self.refresh_ms != clamped {
            self.refresh_ms = clamped;
            self.save()?;
        }
        Ok(())
    }

    pub fn set_history_retention(&mut self, r: HistoryRetention) -> Result<(), String> {
        if self.history_retention != r {
            self.history_retention = r;
            self.save()?;
        }
        Ok(())
    }

    #[inline]
    pub fn contains(&self, proc_name: &str) -> bool {
        self.names.contains(&proc_name.to_ascii_lowercase())
    }

    /// 切换指定进程名的自动效率规则，返回切换后的启用状态（true=已加入，false=已移除）
    pub fn toggle(&mut self, proc_name: &str) -> Result<bool, String> {
        let key = proc_name.trim().to_ascii_lowercase();
        if key.is_empty() {
            return Err(match self.lang {
                Lang::ZhCn => "无效进程名".to_owned(),
                Lang::EnUs => "Invalid process name".to_owned(),
            });
        }
        let added = if self.names.contains(&key) {
            self.names.remove(&key);
            false
        } else {
            self.names.insert(key);
            true
        };
        self.save()?;
        Ok(added)
    }

    pub fn snapshot_set(&self) -> HashSet<String> {
        self.names.clone()
    }
}

fn resolve_cfg_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.join("smart-task-manager.cfg");
        }
    }
    PathBuf::from("smart-task-manager.cfg")
}

/// 查询“清脉 ClearPulse”自身是否启用了当前用户开机自启（HKCU\...\Run\ClearPulse）
pub fn is_self_autostart_enabled() -> bool {
    let run_sub = to_wide("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run");
    let mut hkey: HKEY = null_mut();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, run_sub.as_ptr(), 0, KEY_READ, &mut hkey) }
        != ERROR_SUCCESS
        || hkey.is_null()
    {
        return false;
    }
    let mut len: u32 = 0;
    let mut ty: u32 = 0;
    let ok = unsafe {
        RegQueryValueExW(hkey, w!("ClearPulse"), null(), &mut ty, null_mut(), &mut len)
    };
    unsafe { RegCloseKey(hkey) };
    ok == ERROR_SUCCESS && len >= 2 && !is_disabled_in_approved(
        HKEY_CURRENT_USER,
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run",
        "ClearPulse",
    )
}

/// 开启或关闭当前用户开机自启（HKCU\...\Run\ClearPulse，100% 可逆）
pub fn set_self_autostart(enabled: bool, lang: Lang) -> Result<(), String> {
    let run_sub = to_wide("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run");
    let mut hkey: HKEY = null_mut();
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            run_sub.as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE | KEY_READ,
            null(),
            &mut hkey,
            null_mut(),
        )
    };
    if status != ERROR_SUCCESS || hkey.is_null() {
        return Err(match lang {
            Lang::ZhCn => format!("打开自启注册表失败 (错误码 {status})"),
            Lang::EnUs => format!("Failed to open Run key (code {status})"),
        });
    }

    let res = if enabled {
        let exe = std::env::current_exe()
            .map(|p| format!("\"{}\"", p.display()))
            .unwrap_or_default();
        if exe.is_empty() {
            unsafe { RegCloseKey(hkey) };
            return Err("Missing exe path".to_owned());
        }
        let wexe = to_wide(&exe);
        let bytes_len = (wexe.len() * 2) as u32;
        let wr = unsafe {
            RegSetValueExW(
                hkey,
                w!("ClearPulse"),
                0,
                REG_SZ,
                wexe.as_ptr() as *const u8,
                bytes_len,
            )
        };
        if wr == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(match lang {
                Lang::ZhCn => format!("写入自启注册表失败 (错误码 {wr})"),
                Lang::EnUs => format!("Failed to write Run value (code {wr})"),
            })
        }
    } else {
        let dr = unsafe { RegDeleteValueW(hkey, w!("ClearPulse")) };
        if dr == ERROR_SUCCESS || dr == 2 {
            Ok(())
        } else {
            Err(match lang {
                Lang::ZhCn => format!("移除自启注册表失败 (错误码 {dr})"),
                Lang::EnUs => format!("Failed to delete Run value (code {dr})"),
            })
        }
    };
    unsafe { RegCloseKey(hkey) };
    res
}
