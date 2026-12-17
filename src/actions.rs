use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::null;

use windows_sys::Win32::Foundation::{
    GetLastError, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, ERROR_SERVICE_CANNOT_ACCEPT_CTRL,
    ERROR_SERVICE_NOT_ACTIVE, FALSE,
};
use windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows_sys::Win32::System::Services::{
    ControlService, OpenSCManagerW, OpenServiceW, SC_MANAGER_CONNECT, SERVICE_CONTROL_STOP,
    SERVICE_QUERY_STATUS, SERVICE_STATUS, SERVICE_STOP,
};
use windows_sys::Win32::System::Threading::{
    ProcessPowerThrottling, SetPriorityClass, SetProcessInformation, SetProcessWorkingSetSize,
    TerminateProcess, IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS,
    PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    PROCESS_POWER_THROTTLING_STATE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION,
    PROCESS_SET_QUOTA, PROCESS_SUSPEND_RESUME, PROCESS_TERMINATE,
};

use crate::i18n::Lang;
use crate::process::ProcessInfo;
use crate::tags::{is_core_protected, is_core_service, is_hardcoded_core_process};
use crate::win_api::{
    open_process_limited, open_process_with_access, query_process_is_critical, to_wide, NtApi,
    SafeScHandle,
};

/// 底部批量操作枚举（所有操作均内置安全红线与自身 PID 保护）
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchAction {
    /// 开启效率模式：IDLE_PRIORITY_CLASS + EcoQoS 执行速率节流
    EnableEcoMode,
    /// 关闭效率模式：恢复 NORMAL_PRIORITY_CLASS + 取消 EcoQoS 节流
    DisableEcoMode,
    /// 无损释放物理工作集内存
    TrimWorkingSet,
    /// 冻结/挂起目标进程
    Suspend,
    /// 恢复已挂起进程
    Resume,
    /// 安全结束进程（若关联 Windows 服务则优先通过 SCM 停止服务）
    TerminateOrStopService,
}

#[allow(dead_code)]
impl BatchAction {
    pub fn display_name(self, lang: Lang) -> &'static str {
        let s = lang.strings();
        match self {
            Self::EnableEcoMode => s.act_eco_on,
            Self::DisableEcoMode => s.act_eco_off,
            Self::TrimWorkingSet => s.act_trim_mem,
            Self::Suspend => s.act_suspend,
            Self::Resume => s.act_resume,
            Self::TerminateOrStopService => s.act_terminate,
        }
    }
}

/// 单条失败明细
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct ActionError {
    pub pid: u32,
    pub name: String,
    pub reason: String,
}

/// 批量动作结构化执行结果
#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct BatchActionReport {
    pub succeeded: usize,
    pub skipped_protected: usize,
    pub skipped_self: usize,
    pub failed: Vec<ActionError>,
}

#[allow(dead_code)]
impl BatchActionReport {
    /// 生成简明结果摘要（供状态栏或结果弹窗展示）
    pub fn format_summary(&self, action: BatchAction, lang: Lang) -> String {
        let name = action.display_name(lang);
        let mut msg = match lang {
            Lang::ZhCn => format!(
                "{name}完成：成功 {} 项，跳过核心保护 {} 项",
                self.succeeded, self.skipped_protected
            ),
            Lang::EnUs => format!(
                "{name} done: {} succeeded, {} core-protected skipped",
                self.succeeded, self.skipped_protected
            ),
        };
        if self.skipped_self > 0 {
            match lang {
                Lang::ZhCn => msg.push_str(&format!("，跳过自身 {} 项", self.skipped_self)),
                Lang::EnUs => msg.push_str(&format!(", {} self skipped", self.skipped_self)),
            }
        }
        if !self.failed.is_empty() {
            match lang {
                Lang::ZhCn => msg.push_str(&format!("，失败 {} 项", self.failed.len())),
                Lang::EnUs => msg.push_str(&format!(", {} failed", self.failed.len())),
            }
            for err in self.failed.iter().take(5) {
                msg.push_str(&format!("\r\n  • {} (PID {}): {}", err.name, err.pid, err.reason));
            }
            if self.failed.len() > 5 {
                let rem = self.failed.len() - 5;
                match lang {
                    Lang::ZhCn => msg.push_str(&format!("\r\n  … 其余 {rem} 项失败略")),
                    Lang::EnUs => msg.push_str(&format!("\r\n  … {rem} more failed")),
                }
            }
        }
        msg
    }
}

/// 批量执行入口：强制校验并跳过 [核心保护] 进程与当前任务管理器自身 PID
#[allow(dead_code)]
pub fn execute_batch(
    action: BatchAction,
    targets: &[&ProcessInfo],
    lang: Lang,
) -> BatchActionReport {
    let mut report = BatchActionReport::default();
    let self_pid = std::process::id();

    for &proc_info in targets {
        // 1. 绝不对任务管理器自身执行任何控制操作
        if proc_info.pid == self_pid {
            report.skipped_self += 1;
            continue;
        }

        // 2. 强制红线校验（静态标签 + PID 0/4 + 硬编码名单 + 实时 IsProcessCritical 二次复核）
        if is_hard_redline(proc_info) {
            report.skipped_protected += 1;
            continue;
        }

        let res = match action {
            BatchAction::EnableEcoMode => set_eco_mode_lang(proc_info.pid, true, lang),
            BatchAction::DisableEcoMode => set_eco_mode_lang(proc_info.pid, false, lang),
            BatchAction::TrimWorkingSet => trim_working_set_lang(proc_info.pid, lang),
            BatchAction::Suspend => suspend_process(proc_info.pid, lang),
            BatchAction::Resume => resume_process(proc_info.pid, lang),
            BatchAction::TerminateOrStopService => terminate_or_stop_service(proc_info, lang),
        };

        match res {
            Ok(()) => report.succeeded += 1,
            Err(reason) => report.failed.push(ActionError {
                pid: proc_info.pid,
                name: proc_info.name.clone(),
                reason,
            }),
        }
    }

    report
}

/// 执行前实时安全红线复核，防止刷新间隙状态变更导致误伤系统关键进程
#[allow(dead_code)]
fn is_hard_redline(proc_info: &ProcessInfo) -> bool {
    if proc_info.pid == 0
        || proc_info.pid == 4
        || is_core_protected(proc_info.tags)
        || is_hardcoded_core_process(&proc_info.name)
        || proc_info
            .services
            .iter()
            .any(|s| is_core_service(&s.service_name))
    {
        return true;
    }

    if let Some(h) = open_process_limited(proc_info.pid) {
        if query_process_is_critical(h.as_raw()) || NtApi::get().query_process_is_protected(h.as_raw())
        {
            return true;
        }
    }

    false
}

/// 动作 1：开启 / 关闭效率模式（IDLE_PRIORITY_CLASS + ProcessPowerThrottling EcoQoS）
#[allow(dead_code)]
pub fn set_eco_mode(pid: u32, enable: bool) -> Result<(), String> {
    set_eco_mode_lang(pid, enable, Lang::ZhCn)
}

#[allow(dead_code)]
pub fn set_eco_mode_lang(pid: u32, enable: bool, lang: Lang) -> Result<(), String> {
    let handle = open_process_with_access(
        pid,
        PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION,
    )
    .map_err(|e| format_win32_error(e, lang))?;

    let priority = if enable {
        IDLE_PRIORITY_CLASS
    } else {
        NORMAL_PRIORITY_CLASS
    };
    let prio_ok = unsafe { SetPriorityClass(handle.as_raw(), priority) } != FALSE;
    let prio_err = if prio_ok { 0 } else { unsafe { GetLastError() } };

    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: if enable {
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED
        } else {
            0
        },
    };

    let eco_ok = unsafe {
        SetProcessInformation(
            handle.as_raw(),
            ProcessPowerThrottling,
            &state as *const PROCESS_POWER_THROTTLING_STATE as *const c_void,
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
    } != FALSE;

    if eco_ok && prio_ok {
        return Ok(());
    }

    let eco_err = if eco_ok { 0 } else { unsafe { GetLastError() } };
    // 若旧版 Win10 不支持某进程的 EcoQoS 参数但优先级切换已成功，仍视为降级生效
    if prio_ok && eco_err == ERROR_INVALID_PARAMETER {
        return Ok(());
    }

    let code = if !eco_ok { eco_err } else { prio_err };
    Err(format_win32_error(code, lang))
}

/// 动作 2：无损释放物理内存（EmptyWorkingSet + SetProcessWorkingSetSizeEx 兜底）
#[allow(dead_code)]
pub fn trim_working_set_lang(pid: u32, lang: Lang) -> Result<(), String> {
    let handle = open_process_with_access(
        pid,
        PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION,
    )
    .map_err(|e| format_win32_error(e, lang))?;

    if unsafe { K32EmptyWorkingSet(handle.as_raw()) } != FALSE {
        return Ok(());
    }

    if unsafe { SetProcessWorkingSetSize(handle.as_raw(), usize::MAX, usize::MAX) } != FALSE {
        return Ok(());
    }

    Err(format_win32_error(unsafe { GetLastError() }, lang))
}

/// 动作 3a：调用 NtSuspendProcess 挂起目标进程
#[allow(dead_code)]
pub fn suspend_process(pid: u32, lang: Lang) -> Result<(), String> {
    let handle = open_process_with_access(pid, PROCESS_SUSPEND_RESUME)
        .map_err(|e| format_win32_error(e, lang))?;
    let status = NtApi::get().suspend_process(handle.as_raw());
    if status >= 0 {
        Ok(())
    } else {
        Err(match lang {
            Lang::ZhCn => format!("挂起失败 (NTSTATUS 0x{:08X})", status as u32),
            Lang::EnUs => format!("Suspend failed (NTSTATUS 0x{:08X})", status as u32),
        })
    }
}

/// 动作 3b：调用 NtResumeProcess 恢复目标进程
#[allow(dead_code)]
pub fn resume_process(pid: u32, lang: Lang) -> Result<(), String> {
    let handle = open_process_with_access(pid, PROCESS_SUSPEND_RESUME)
        .map_err(|e| format_win32_error(e, lang))?;
    let status = NtApi::get().resume_process(handle.as_raw());
    if status >= 0 {
        Ok(())
    } else {
        Err(match lang {
            Lang::ZhCn => format!("恢复失败 (NTSTATUS 0x{:08X})", status as u32),
            Lang::EnUs => format!("Resume failed (NTSTATUS 0x{:08X})", status as u32),
        })
    }
}

/// 动作 4：安全结束进程 / 停止关联的 Windows 服务
/// 若进程关联了运行中服务，优先通过 SCM 发送 SERVICE_CONTROL_STOP，避免 SCM 自动重启
#[allow(dead_code)]
pub fn terminate_or_stop_service(proc_info: &ProcessInfo, lang: Lang) -> Result<(), String> {
    let s = lang.strings();
    if !proc_info.services.is_empty() {
        let scm = SafeScHandle::new(unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT) })
            .ok_or_else(|| {
                format!(
                    "{}: {}",
                    s.err_open_scm,
                    format_win32_error(unsafe { GetLastError() }, lang)
                )
            })?;

        let mut errors = Vec::new();
        for svc in &proc_info.services {
            if is_core_service(&svc.service_name) {
                errors.push(format!("{} {}", svc.service_name, s.err_core_svc_refused));
                continue;
            }
            let wide_name = to_wide(&svc.service_name);
            let Some(svc_handle) = SafeScHandle::new(unsafe {
                OpenServiceW(
                    scm.as_raw(),
                    wide_name.as_ptr(),
                    SERVICE_STOP | SERVICE_QUERY_STATUS,
                )
            }) else {
                errors.push(match lang {
                    Lang::ZhCn => format!(
                        "打开服务 {} 失败: {}",
                        svc.service_name,
                        format_win32_error(unsafe { GetLastError() }, lang)
                    ),
                    Lang::EnUs => format!(
                        "Open service {} failed: {}",
                        svc.service_name,
                        format_win32_error(unsafe { GetLastError() }, lang)
                    ),
                });
                continue;
            };

            let mut status: SERVICE_STATUS = unsafe { std::mem::zeroed() };
            let ok = unsafe { ControlService(svc_handle.as_raw(), SERVICE_CONTROL_STOP, &mut status) };
            if ok == FALSE {
                let err = unsafe { GetLastError() };
                if err != ERROR_SERVICE_NOT_ACTIVE {
                    errors.push(match lang {
                        Lang::ZhCn => format!(
                            "停止服务 {} 失败: {}",
                            svc.service_name,
                            format_win32_error(err, lang)
                        ),
                        Lang::EnUs => format!(
                            "Stop service {} failed: {}",
                            svc.service_name,
                            format_win32_error(err, lang)
                        ),
                    });
                }
            }
        }

        if errors.is_empty() {
            Ok(())
        } else {
            let sep = match lang {
                Lang::ZhCn => "；",
                Lang::EnUs => "; ",
            };
            Err(errors.join(sep))
        }
    } else {
        let handle = open_process_with_access(proc_info.pid, PROCESS_TERMINATE)
            .map_err(|e| format_win32_error(e, lang))?;
        if unsafe { TerminateProcess(handle.as_raw(), 1) } != FALSE {
            Ok(())
        } else {
            Err(format_win32_error(unsafe { GetLastError() }, lang))
        }
    }
}

/// 递归收集指定根 PID 列表及其全部存活后代子进程（后序输出：子进程优先于父进程，防父进程重生）
/// 严格校验 create_time 防止已退出父 PID 复用误杀无关进程
pub fn collect_process_tree_targets<'a>(
    root_pids: &[u32],
    all_procs: &'a [ProcessInfo],
) -> Vec<&'a ProcessInfo> {
    let mut pid_to_idx: HashMap<u32, usize> = HashMap::with_capacity(all_procs.len());
    for (idx, p) in all_procs.iter().enumerate() {
        pid_to_idx.insert(p.pid, idx);
    }

    let mut children: HashMap<u32, Vec<usize>> = HashMap::new();
    for (idx, p) in all_procs.iter().enumerate() {
        if p.parent_pid != 0 && p.parent_pid != p.pid {
            if let Some(&pidx) = pid_to_idx.get(&p.parent_pid) {
                let parent = &all_procs[pidx];
                if parent.create_time == 0 || p.create_time == 0 || parent.create_time <= p.create_time
                {
                    children.entry(p.parent_pid).or_default().push(idx);
                }
            }
        }
    }

    fn dfs<'a>(
        idx: usize,
        all: &'a [ProcessInfo],
        children: &HashMap<u32, Vec<usize>>,
        visited: &mut HashSet<usize>,
        out: &mut Vec<&'a ProcessInfo>,
    ) {
        if !visited.insert(idx) {
            return;
        }
        let pid = all[idx].pid;
        if let Some(kids) = children.get(&pid) {
            for &kid_idx in kids {
                dfs(kid_idx, all, children, visited, out);
            }
        }
        out.push(&all[idx]);
    }

    let mut visited = HashSet::new();
    let mut out = Vec::new();
    for &rpid in root_pids {
        if let Some(&ridx) = pid_to_idx.get(&rpid) {
            dfs(ridx, all_procs, &children, &mut visited, &mut out);
        }
    }
    out
}

#[allow(dead_code)]
fn format_win32_error(code: u32, lang: Lang) -> String {
    let s = lang.strings();
    match code {
        ERROR_ACCESS_DENIED => s.err_access_denied.to_owned(),
        ERROR_INVALID_PARAMETER => s.err_invalid_param.to_owned(),
        ERROR_SERVICE_CANNOT_ACCEPT_CTRL => s.err_svc_no_ctrl.to_owned(),
        ERROR_SERVICE_NOT_ACTIVE => s.err_svc_inactive.to_owned(),
        _ => match lang {
            Lang::ZhCn => format!("系统错误码 {code}"),
            Lang::EnUs => format!("Win32 error {code}"),
        },
    }
}
