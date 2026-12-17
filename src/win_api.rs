use std::ffi::c_void;
use std::mem::{align_of, offset_of, size_of, transmute};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use windows_sys::core::{s, w, BOOL, PCSTR, PCWSTR};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_INSUFFICIENT_BUFFER, ERROR_MORE_DATA,
    ERROR_SUCCESS, FALSE, FILETIME, HANDLE, HINSTANCE, HMODULE, HWND, INVALID_HANDLE_VALUE, LUID,
    NTSTATUS, SYSTEMTIME, UNICODE_STRING,
};
use windows_sys::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_CLOAKED, DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows_sys::Win32::Graphics::Gdi::{
    CreateDIBSection, DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, SelectObject, BITMAP,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HFONT,
};
use windows_sys::Win32::Security::{
    AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_DEBUG_NAME,
    SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::ProcessStatus::{
    K32EmptyWorkingSet, K32GetPerformanceInfo, PERFORMANCE_INFORMATION,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Services::{CloseServiceHandle, SC_HANDLE};
use windows_sys::Win32::System::SystemInformation::{
    GetLocalTime, GetSystemInfo, GetSystemTimeAsFileTime, GetTickCount64, GlobalMemoryStatusEx,
    MEMORYSTATUSEX, SYSTEM_INFO,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetProcessInformation, GetSystemTimes, IsProcessCritical,
    IsProcessorFeaturePresent, OpenProcess, OpenProcessToken, ProcessPowerThrottling,
    QueryFullProcessImageNameW, PF_VIRT_FIRMWARE_ENABLED, PROCESS_NAME_WIN32,
    PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    PROCESS_POWER_THROTTLING_STATE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetIconInfo, HICON, ICONINFO, SW_SHOWNORMAL};

use crate::i18n::Lang;

// ===== NTSTATUS 常用状态码 =====
pub const STATUS_INFO_LENGTH_MISMATCH: NTSTATUS = 0xC000_0004_u32 as NTSTATUS;
pub const STATUS_BUFFER_TOO_SMALL: NTSTATUS = 0xC000_0023_u32 as NTSTATUS;
pub const STATUS_BUFFER_OVERFLOW: NTSTATUS = 0x8000_0005_u32 as NTSTATUS;
pub const STATUS_PROCEDURE_NOT_FOUND: NTSTATUS = 0xC000_007A_u32 as NTSTATUS;

// ===== NTAPI 信息类常量 =====
pub const SYSTEM_PROCESS_INFORMATION_CLASS: u32 = 5;
pub const SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION_CLASS: u32 = 8;
pub const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
pub const PROCESS_PROTECTION_INFORMATION: u32 = 61;

/// 严格对齐 Windows 内核 ABI 的 SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION（每逻辑处理器 48 字节）
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SystemProcessorPerformanceInformation {
    pub idle_time: i64,
    pub kernel_time: i64, // 注意：Windows 内核返回的 KernelTime 已包含 IdleTime
    pub user_time: i64,
    pub dpc_time: i64,
    pub interrupt_time: i64,
    pub interrupt_count: u32,
    pub _pad: u32,
}

#[cfg(target_arch = "x86_64")]
const _: () = {
    assert!(size_of::<SystemProcessorPerformanceInformation>() == 48);
};

/// 严格对齐 Windows 10/11 (x64/x86) 内核 ABI 的 SYSTEM_PROCESS_INFORMATION 头部布局
#[repr(C)]
pub struct SystemProcessInformation {
    pub next_entry_offset: u32,
    pub number_of_threads: u32,
    pub working_set_private_size: i64,
    pub hard_fault_count: u32,
    pub number_of_threads_high_watermark: u32,
    pub cycle_time: u64,
    pub create_time: i64,
    pub user_time: i64,
    pub kernel_time: i64,
    pub image_name: UNICODE_STRING,
    pub base_priority: i32,
    pub unique_process_id: HANDLE,
    pub inherited_from_unique_process_id: HANDLE,
    pub handle_count: u32,
    pub session_id: u32,
    pub unique_process_key: usize,
    pub peak_virtual_size: usize,
    pub virtual_size: usize,
    pub page_fault_count: u32,
    pub peak_working_set_size: usize,
    pub working_set_size: usize,
    pub quota_peak_paged_pool_usage: usize,
    pub quota_paged_pool_usage: usize,
    pub quota_peak_non_paged_pool_usage: usize,
    pub quota_non_paged_pool_usage: usize,
    pub pagefile_usage: usize,
    pub peak_pagefile_usage: usize,
    pub private_page_count: usize,
    pub read_operation_count: i64,
    pub write_operation_count: i64,
    pub other_operation_count: i64,
    pub read_transfer_count: i64,
    pub write_transfer_count: i64,
    pub other_transfer_count: i64,
}

#[cfg(target_arch = "x86_64")]
const _: () = {
    assert!(offset_of!(SystemProcessInformation, working_set_private_size) == 0x08);
    assert!(offset_of!(SystemProcessInformation, create_time) == 0x20);
    assert!(offset_of!(SystemProcessInformation, user_time) == 0x28);
    assert!(offset_of!(SystemProcessInformation, kernel_time) == 0x30);
    assert!(offset_of!(SystemProcessInformation, image_name) == 0x38);
    assert!(offset_of!(SystemProcessInformation, unique_process_id) == 0x50);
    assert!(offset_of!(SystemProcessInformation, inherited_from_unique_process_id) == 0x58);
    assert!(offset_of!(SystemProcessInformation, session_id) == 0x64);
    assert!(offset_of!(SystemProcessInformation, working_set_size) == 0x90);
    assert!(offset_of!(SystemProcessInformation, read_transfer_count) == 0xE8);
    assert!(offset_of!(SystemProcessInformation, write_transfer_count) == 0xF0);
    assert!(size_of::<SystemProcessInformation>() == 0x100);
};

/// Win32 HANDLE RAII 安全封装：离开作用域自动 CloseHandle，杜绝周期性刷新泄漏
pub struct SafeHandle(HANDLE);

impl SafeHandle {
    #[inline]
    pub fn new(raw: HANDLE) -> Option<Self> {
        if raw.is_null() || raw == INVALID_HANDLE_VALUE {
            None
        } else {
            Some(Self(raw))
        }
    }

    #[inline]
    pub fn as_raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for SafeHandle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
            self.0 = null_mut();
        }
    }
}

/// Win32 SC_HANDLE RAII 安全封装：离开作用域自动 CloseServiceHandle
pub struct SafeScHandle(SC_HANDLE);

impl SafeScHandle {
    #[inline]
    pub fn new(raw: SC_HANDLE) -> Option<Self> {
        if raw.is_null() {
            None
        } else {
            Some(Self(raw))
        }
    }

    #[inline]
    pub fn as_raw(&self) -> SC_HANDLE {
        self.0
    }
}

impl Drop for SafeScHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CloseServiceHandle(self.0);
            }
            self.0 = null_mut();
        }
    }
}

// ===== ntdll.dll 动态加载函数指针类型 =====
type NtQuerySystemInformationFn = unsafe extern "system" fn(
    system_information_class: u32,
    system_information: *mut c_void,
    system_information_length: u32,
    return_length: *mut u32,
) -> NTSTATUS;

type NtQueryInformationProcessFn = unsafe extern "system" fn(
    process_handle: HANDLE,
    process_information_class: u32,
    process_information: *mut c_void,
    process_information_length: u32,
    return_length: *mut u32,
) -> NTSTATUS;

type NtSuspendProcessFn = unsafe extern "system" fn(process_handle: HANDLE) -> NTSTATUS;
type NtResumeProcessFn = unsafe extern "system" fn(process_handle: HANDLE) -> NTSTATUS;

/// 通过 GetModuleHandleW + GetProcAddress 动态绑定的 ntdll.dll 函数表
pub struct NtApi {
    nt_query_system_information: Option<NtQuerySystemInformationFn>,
    nt_query_information_process: Option<NtQueryInformationProcessFn>,
    nt_suspend_process: Option<NtSuspendProcessFn>,
    nt_resume_process: Option<NtResumeProcessFn>,
}

static NT_API: OnceLock<NtApi> = OnceLock::new();

impl NtApi {
    /// 获取全局单例 ntdll.dll 函数表（首次调用时完成一次动态解析）
    pub fn get() -> &'static Self {
        NT_API.get_or_init(|| unsafe {
            let ntdll = GetModuleHandleW(w!("ntdll.dll"));
            if ntdll.is_null() {
                return NtApi {
                    nt_query_system_information: None,
                    nt_query_information_process: None,
                    nt_suspend_process: None,
                    nt_resume_process: None,
                };
            }

            let resolve = |name: *const u8| -> Option<*const c_void> {
                GetProcAddress(ntdll, name).map(|f| f as *const c_void)
            };

            NtApi {
                nt_query_system_information: resolve(s!("NtQuerySystemInformation"))
                    .map(|p| transmute(p)),
                nt_query_information_process: resolve(s!("NtQueryInformationProcess"))
                    .map(|p| transmute(p)),
                nt_suspend_process: resolve(s!("NtSuspendProcess")).map(|p| transmute(p)),
                nt_resume_process: resolve(s!("NtResumeProcess")).map(|p| transmute(p)),
            }
        })
    }

    /// 单次快照调用 NtQuerySystemInformation(SystemProcessInformation = 5)
    /// 复用调用方 8 字节对齐缓冲区（Vec<u64>），自动处理 STATUS_INFO_LENGTH_MISMATCH 动态扩容
    pub fn query_system_processes(&self, buf: &mut Vec<u64>) -> Result<usize, NTSTATUS> {
        let Some(func) = self.nt_query_system_information else {
            return Err(STATUS_PROCEDURE_NOT_FOUND);
        };

        // 初始预分配 512 KB（足够绝大多数 Windows 会话一次命中）
        const INITIAL_U64S: usize = (512 * 1024) / size_of::<u64>();
        const MAX_BYTES: usize = 64 * 1024 * 1024;

        if buf.len() < INITIAL_U64S {
            buf.resize(INITIAL_U64S, 0);
        }

        for _ in 0..12 {
            let byte_len = buf.len() * size_of::<u64>();
            let mut return_length: u32 = 0;

            let status = unsafe {
                func(
                    SYSTEM_PROCESS_INFORMATION_CLASS,
                    buf.as_mut_ptr() as *mut c_void,
                    byte_len as u32,
                    &mut return_length,
                )
            };

            if status >= 0 {
                let valid = if return_length > 0 && (return_length as usize) <= byte_len {
                    return_length as usize
                } else {
                    byte_len
                };
                return Ok(valid);
            }

            if status == STATUS_INFO_LENGTH_MISMATCH || status == STATUS_BUFFER_TOO_SMALL {
                // 在系统返回的需求长度上多预留 64 KB，防止并发新建进程导致再次溢出
                let needed = (return_length as usize).saturating_add(64 * 1024);
                let next_bytes = needed.max(byte_len.saturating_mul(2)).min(MAX_BYTES);
                if next_bytes <= byte_len {
                    return Err(status);
                }
                let next_u64s = next_bytes.div_ceil(size_of::<u64>());
                buf.resize(next_u64s, 0);
                continue;
            }

            return Err(status);
        }

        Err(STATUS_INFO_LENGTH_MISMATCH)
    }

    /// 调用 NtQuerySystemInformation(SystemProcessorPerformanceInformation = 8) 读取每个逻辑核心累计时间（100ns）
    /// 返回 Vec<(idle_u64, kernel_u64, user_u64)>，供计算分核心实时利用率（KernelTime 已包含 IdleTime）
    pub fn query_processor_performance(&self, logical_cpus: usize) -> Option<Vec<(u64, u64, u64)>> {
        let func = self.nt_query_system_information?;
        let count = logical_cpus.clamp(1, 256);
        let mut buf = vec![SystemProcessorPerformanceInformation::default(); count];
        let byte_len = (buf.len() * size_of::<SystemProcessorPerformanceInformation>()) as u32;
        let mut ret_len: u32 = 0;
        let status = unsafe {
            func(
                SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION_CLASS,
                buf.as_mut_ptr() as *mut c_void,
                byte_len,
                &mut ret_len,
            )
        };
        if status < 0 {
            return None;
        }
        let valid_n = if ret_len > 0 {
            ((ret_len as usize) / size_of::<SystemProcessorPerformanceInformation>()).min(buf.len())
        } else {
            buf.len()
        };
        if valid_n == 0 {
            return None;
        }
        Some(
            buf[..valid_n]
                .iter()
                .map(|e| {
                    (
                        e.idle_time.max(0) as u64,
                        e.kernel_time.max(0) as u64,
                        e.user_time.max(0) as u64,
                    )
                })
                .collect(),
        )
    }

    /// 调用 NtQueryInformationProcess(ProcessCommandLineInformation = 60) 读取命令行参数
    /// 仅需 PROCESS_QUERY_LIMITED_INFORMATION 权限，遇到 PPL/ACCESS_DENIED 优雅返回 None
    pub fn query_process_command_line(&self, handle: HANDLE) -> Option<String> {
        let func = self.nt_query_information_process?;
        if handle.is_null() {
            return None;
        }

        // 初始 1024 字节（8 字节对齐），覆盖绝大多数进程命令行，避免重复系统调用
        const MAX_BYTES: usize = 256 * 1024;
        let mut buf: Vec<u64> = vec![0u64; 1024 / size_of::<u64>()];

        for _ in 0..6 {
            let byte_len = buf.len() * size_of::<u64>();
            let mut return_length: u32 = 0;

            let status = unsafe {
                func(
                    handle,
                    PROCESS_COMMAND_LINE_INFORMATION,
                    buf.as_mut_ptr() as *mut c_void,
                    byte_len as u32,
                    &mut return_length,
                )
            };

            if status >= 0 {
                if byte_len < size_of::<UNICODE_STRING>() {
                    return None;
                }
                let us = unsafe { &*(buf.as_ptr() as *const UNICODE_STRING) };
                if us.Length == 0 || us.Buffer.is_null() {
                    return None;
                }

                // 严格校验返回的 Buffer 指针落在当前分配缓冲区范围内，防止异常内核数据越界
                let base_addr = buf.as_ptr() as usize;
                let end_addr = base_addr + byte_len;
                let str_addr = us.Buffer as usize;
                let str_bytes = us.Length as usize;
                if str_addr < base_addr
                    || str_addr.saturating_add(str_bytes) > end_addr
                    || (str_addr % align_of::<u16>()) != 0
                {
                    return None;
                }

                let slice = unsafe { std::slice::from_raw_parts(us.Buffer, str_bytes / 2) };
                let text = String::from_utf16_lossy(slice);
                let trimmed = text.trim_matches('\0').trim();
                return if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_owned())
                };
            }

            if status == STATUS_INFO_LENGTH_MISMATCH
                || status == STATUS_BUFFER_TOO_SMALL
                || status == STATUS_BUFFER_OVERFLOW
            {
                let needed = (return_length as usize).saturating_add(64);
                let next_bytes = needed.max(byte_len.saturating_mul(2)).min(MAX_BYTES);
                if next_bytes <= byte_len {
                    return None;
                }
                buf.resize(next_bytes.div_ceil(size_of::<u64>()), 0);
                continue;
            }

            // ACCESS_DENIED / PPL / 进程已退出等场景均优雅降级返回 None
            return None;
        }

        None
    }

    /// 调用 NtQueryInformationProcess(ProcessProtectionInformation = 61) 检测是否为内核受保护进程 (PP / PPL)
    /// 仅需 PROCESS_QUERY_LIMITED_INFORMATION；失败时返回 false
    pub fn query_process_is_protected(&self, handle: HANDLE) -> bool {
        let Some(func) = self.nt_query_information_process else {
            return false;
        };
        if handle.is_null() {
            return false;
        }
        // PS_PROTECTION 为 1 字节位域：低 3 位 Type != 0 即为 Protected / ProtectedLight (PPL)
        let mut protection: u8 = 0;
        let mut ret_len: u32 = 0;
        let status = unsafe {
            func(
                handle,
                PROCESS_PROTECTION_INFORMATION,
                &mut protection as *mut u8 as *mut c_void,
                size_of::<u8>() as u32,
                &mut ret_len,
            )
        };
        status >= 0 && (protection & 0x07) != 0
    }

    /// 调用 NtSuspendProcess 挂起目标进程
    pub fn suspend_process(&self, handle: HANDLE) -> NTSTATUS {
        match self.nt_suspend_process {
            Some(func) => unsafe { func(handle) },
            None => STATUS_PROCEDURE_NOT_FOUND,
        }
    }

    /// 调用 NtResumeProcess 恢复目标进程
    pub fn resume_process(&self, handle: HANDLE) -> NTSTATUS {
        match self.nt_resume_process {
            Some(func) => unsafe { func(handle) },
            None => STATUS_PROCEDURE_NOT_FOUND,
        }
    }
}

/// 为当前进程开启 SeDebugPrivilege（调试权限）
pub fn enable_debug_privilege() -> bool {
    unsafe {
        let mut raw_token: HANDLE = null_mut();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut raw_token,
        ) == FALSE
        {
            return false;
        }
        let Some(token) = SafeHandle::new(raw_token) else {
            return false;
        };

        let mut luid = LUID {
            LowPart: 0,
            HighPart: 0,
        };
        if LookupPrivilegeValueW(null(), SE_DEBUG_NAME, &mut luid) == FALSE {
            return false;
        }

        let tp = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES {
                Luid: luid,
                Attributes: SE_PRIVILEGE_ENABLED,
            }],
        };

        if AdjustTokenPrivileges(
            token.as_raw(),
            FALSE,
            &tp,
            size_of::<TOKEN_PRIVILEGES>() as u32,
            null_mut(),
            null_mut(),
        ) == FALSE
        {
            return false;
        }

        GetLastError() == ERROR_SUCCESS
    }
}

/// 以指定权限打开目标进程并封装为 SafeHandle
#[inline]
pub fn open_process_with_access(pid: u32, desired_access: u32) -> Result<SafeHandle, u32> {
    if pid == 0 || pid == 4 {
        return Err(ERROR_ACCESS_DENIED);
    }
    let raw = unsafe { OpenProcess(desired_access, FALSE, pid) };
    match SafeHandle::new(raw) {
        Some(h) => Ok(h),
        None => Err(unsafe { GetLastError() }),
    }
}

/// 以最小查询权限（PROCESS_QUERY_LIMITED_INFORMATION）打开进程，尽量兼容高权限/受保护进程
#[inline]
pub fn open_process_limited(pid: u32) -> Option<SafeHandle> {
    open_process_with_access(pid, PROCESS_QUERY_LIMITED_INFORMATION).ok()
}

/// 调用 IsProcessCritical 检测是否为系统关键进程（终止会触发蓝屏）
#[inline]
pub fn query_process_is_critical(handle: HANDLE) -> bool {
    if handle.is_null() {
        return false;
    }
    let mut critical: windows_sys::core::BOOL = FALSE;
    let ok = unsafe { IsProcessCritical(handle, &mut critical) };
    ok != FALSE && critical != FALSE
}

/// 在已开启 SeDebugPrivilege 时探测能否取得控制权限；若返回 ERROR_ACCESS_DENIED，则属于受保护 PPL/内核进程
#[inline]
pub fn is_terminate_access_denied(pid: u32) -> bool {
    match open_process_with_access(pid, PROCESS_TERMINATE) {
        Ok(_) => false,
        Err(err) => err == ERROR_ACCESS_DENIED,
    }
}

/// 调用 GetProcessInformation(ProcessPowerThrottling) 检测目标进程当前是否处于 EcoQoS 效率模式
pub fn query_process_eco_qos(handle: HANDLE) -> bool {
    if handle.is_null() {
        return false;
    }
    let mut state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: 0,
        StateMask: 0,
    };
    let ok = unsafe {
        GetProcessInformation(
            handle,
            ProcessPowerThrottling,
            &mut state as *mut PROCESS_POWER_THROTTLING_STATE as *mut c_void,
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
    };
    if ok == FALSE {
        return false;
    }
    (state.ControlMask & PROCESS_POWER_THROTTLING_EXECUTION_SPEED) != 0
        && (state.StateMask & PROCESS_POWER_THROTTLING_EXECUTION_SPEED) != 0
}

/// 通过 QueryFullProcessImageNameW 获取进程完整 Win32 路径，自动扩容支持超长路径
pub fn query_process_image_path(handle: HANDLE) -> Option<String> {
    if handle.is_null() {
        return None;
    }

    let mut buf: Vec<u16> = vec![0u16; 512];
    for _ in 0..4 {
        let mut len = buf.len() as u32;
        let ok = unsafe {
            QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len)
        };
        if ok != FALSE {
            let s = String::from_utf16_lossy(&buf[..len as usize]);
            let trimmed = s.trim_matches('\0');
            return if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            };
        }

        if unsafe { GetLastError() } == ERROR_INSUFFICIENT_BUFFER && buf.len() < 32768 {
            buf.resize(buf.len() * 2, 0);
            continue;
        }
        return None;
    }

    None
}

/// 通过 ProcessIdToSessionId 查询进程所属会话 ID（作为系统快照的补充校验）
#[inline]
pub fn query_process_session_id(pid: u32) -> Option<u32> {
    let mut sid: u32 = 0;
    if unsafe { ProcessIdToSessionId(pid, &mut sid) } != FALSE {
        Some(sid)
    } else {
        None
    }
}

/// 通过 GetFileVersionInfoW + VerQueryValueW 提取可执行文件的 FileDescription 描述信息
pub fn query_file_description(image_path: &str) -> Option<String> {
    if image_path.is_empty() {
        return None;
    }
    let wide_path = to_wide(image_path);

    let mut dummy: u32 = 0;
    let info_size = unsafe { GetFileVersionInfoSizeW(wide_path.as_ptr(), &mut dummy) };
    if info_size == 0 || info_size > 8 * 1024 * 1024 {
        return None;
    }

    let mut data: Vec<u32> = vec![0u32; (info_size as usize).div_ceil(size_of::<u32>())];
    let ok = unsafe {
        GetFileVersionInfoW(
            wide_path.as_ptr(),
            0,
            info_size,
            data.as_mut_ptr() as *mut c_void,
        )
    };
    if ok == FALSE {
        return None;
    }

    let data_ptr = data.as_ptr() as *const c_void;

    // 优先读取 PE 版本资源自带的语言/代码页表（\VarFileInfo\Translation）
    let mut trans_ptr: *mut c_void = null_mut();
    let mut trans_bytes: u32 = 0;
    if unsafe {
        VerQueryValueW(
            data_ptr,
            w!("\\VarFileInfo\\Translation"),
            &mut trans_ptr,
            &mut trans_bytes,
        )
    } != FALSE
        && !trans_ptr.is_null()
        && trans_bytes >= 4
    {
        let pair_count = (trans_bytes as usize) / 4;
        let pairs = unsafe { std::slice::from_raw_parts(trans_ptr as *const [u16; 2], pair_count) };
        for &[lang, code_page] in pairs {
            if let Some(desc) = query_ver_string(data_ptr, lang, code_page) {
                return Some(desc);
            }
        }
    }

    // 回退尝试最常见的中文/英文 Unicode 及 ANSI 代码页
    const FALLBACKS: &[(u16, u16)] = &[
        (0x0409, 0x04B0), // en-US Unicode
        (0x0804, 0x04B0), // zh-CN Unicode
        (0x0409, 0x04E4), // en-US Multilingual
        (0x0409, 0x0000), // Neutral
    ];
    for &(lang, code_page) in FALLBACKS {
        if let Some(desc) = query_ver_string(data_ptr, lang, code_page) {
            return Some(desc);
        }
    }

    None
}

fn query_ver_string(data_ptr: *const c_void, lang: u16, code_page: u16) -> Option<String> {
    let sub_block = to_wide(&format!(
        "\\StringFileInfo\\{lang:04x}{code_page:04x}\\FileDescription"
    ));
    let mut val_ptr: *mut c_void = null_mut();
    let mut val_chars: u32 = 0;

    if unsafe { VerQueryValueW(data_ptr, sub_block.as_ptr(), &mut val_ptr, &mut val_chars) }
        == FALSE
        || val_ptr.is_null()
        || val_chars == 0
    {
        return None;
    }

    let slice = unsafe { std::slice::from_raw_parts(val_ptr as *const u16, val_chars as usize) };
    let nul_pos = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    let text = String::from_utf16_lossy(&slice[..nul_pos]);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

/// 调用 DwmGetWindowAttribute(DWMWA_CLOAKED) 检测 Win10/11 窗口是否被系统/UWP 挂起遮蔽
#[inline]
pub fn is_window_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            &mut cloaked as *mut u32 as *mut c_void,
            size_of::<u32>() as u32,
        )
    };
    hr == 0 && cloaked != 0
}

/// 将 Rust 字符串转换为带空终止符的 UTF-16 向量
#[inline]
pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 安全解码以 NUL 结尾的 Win32 PCWSTR 指针
pub unsafe fn from_wide_ptr(ptr: PCWSTR) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *ptr.add(len) != 0 && len < 32768 {
        len += 1;
    }
    let slice = std::slice::from_raw_parts(ptr, len);
    String::from_utf16_lossy(slice)
}

/// 安全解码内核 UNICODE_STRING 字段（检查指针非空且长度有效）
pub unsafe fn unicode_string_to_string(us: &UNICODE_STRING) -> String {
    if us.Length == 0 || us.Buffer.is_null() {
        return String::new();
    }
    let slice = std::slice::from_raw_parts(us.Buffer, (us.Length / 2) as usize);
    String::from_utf16_lossy(slice)
}

// ===== Win10/11 原生深浅色主题动态封装（uxtheme.dll 序号 + DWM，零静态链接依赖） =====
type SetWindowThemeFn =
    unsafe extern "system" fn(hwnd: HWND, sub_app_name: PCWSTR, sub_id_list: PCWSTR) -> i32;
type AllowDarkModeForWindowFn = unsafe extern "system" fn(hwnd: HWND, allow: BOOL) -> BOOL;
type SetPreferredAppModeFn = unsafe extern "system" fn(app_mode: i32) -> i32;
type FlushMenuThemesFn = unsafe extern "system" fn();

struct UxThemeApi {
    set_window_theme: Option<SetWindowThemeFn>,
    allow_dark_mode_for_window: Option<AllowDarkModeForWindowFn>,
    set_preferred_app_mode: Option<SetPreferredAppModeFn>,
    flush_menu_themes: Option<FlushMenuThemesFn>,
}

static UXTHEME_API: OnceLock<UxThemeApi> = OnceLock::new();

fn uxtheme() -> &'static UxThemeApi {
    UXTHEME_API.get_or_init(|| unsafe {
        let mut hmod: HMODULE = GetModuleHandleW(w!("uxtheme.dll"));
        if hmod.is_null() {
            hmod = LoadLibraryExW(w!("uxtheme.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        }
        if hmod.is_null() {
            return UxThemeApi {
                set_window_theme: None,
                allow_dark_mode_for_window: None,
                set_preferred_app_mode: None,
                flush_menu_themes: None,
            };
        }

        let resolve_name = |name: PCSTR| -> Option<*const c_void> {
            GetProcAddress(hmod, name).map(|f| f as *const c_void)
        };
        let resolve_ord = |ord: usize| -> Option<*const c_void> {
            GetProcAddress(hmod, ord as PCSTR).map(|f| f as *const c_void)
        };

        UxThemeApi {
            set_window_theme: resolve_name(s!("SetWindowTheme")).map(|p| transmute(p)),
            allow_dark_mode_for_window: resolve_ord(133).map(|p| transmute(p)),
            set_preferred_app_mode: resolve_ord(135).map(|p| transmute(p)),
            flush_menu_themes: resolve_ord(136).map(|p| transmute(p)),
        }
    })
}

/// 实时切换 Win10/11 原生菜单与滚动条暗黑/浅色模式（无白边穿帮）
pub fn apply_uxtheme_dark_mode(hwnd: HWND, dark: bool) {
    let api = uxtheme();
    unsafe {
        if let Some(f) = api.set_preferred_app_mode {
            // 2 = ForceDark, 3 = ForceLight
            let _ = f(if dark { 2 } else { 3 });
        }
        if !hwnd.is_null() {
            if let Some(f) = api.allow_dark_mode_for_window {
                let _ = f(hwnd, if dark { 1 } else { 0 });
            }
        }
        if let Some(f) = api.flush_menu_themes {
            f();
        }
    }
}

/// 读取逻辑核心数（GetSystemInfo）
pub fn get_logical_cpu_count() -> u32 {
    let mut si: SYSTEM_INFO = unsafe { std::mem::zeroed() };
    unsafe { GetSystemInfo(&mut si) };
    si.dwNumberOfProcessors.max(1)
}

#[inline]
fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

/// 调用 GetSystemTimes 读取系统累计空闲/内核/用户时间（单位 100ns，注意 kernel 包含 idle）
pub fn query_system_cpu_times() -> Option<(u64, u64, u64)> {
    let mut idle: FILETIME = unsafe { std::mem::zeroed() };
    let mut kernel: FILETIME = unsafe { std::mem::zeroed() };
    let mut user: FILETIME = unsafe { std::mem::zeroed() };
    if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } != FALSE {
        Some((
            filetime_to_u64(idle),
            filetime_to_u64(kernel),
            filetime_to_u64(user),
        ))
    } else {
        None
    }
}

/// 调用 GlobalMemoryStatusEx 读取物理内存总量、已用字节与占用百分比
pub fn query_system_memory() -> (u64, u64, u32) {
    let mut ms: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    ms.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut ms) } != FALSE {
        let total = ms.ullTotalPhys;
        let used = total.saturating_sub(ms.ullAvailPhys);
        (used, total, ms.dwMemoryLoad)
    } else {
        (0, 0, 0)
    }
}

/// K32GetPerformanceInfo 完整内存与系统计数读数（对标 Win11 任务管理器内存详情）
#[derive(Clone, Copy, Debug, Default)]
pub struct PerformanceMemInfo {
    pub commit_used_bytes: u64,
    pub commit_limit_bytes: u64,
    pub system_cache_bytes: u64,
    pub paged_pool_bytes: u64,
    pub non_paged_pool_bytes: u64,
    pub thread_count: u32,
    pub handle_count: u32,
}

/// 调用 K32GetPerformanceInfo 读取已提交内存（Commit）、系统缓存、分页/非分页池、线程与句柄数
pub fn query_performance_info() -> PerformanceMemInfo {
    let mut pi: PERFORMANCE_INFORMATION = unsafe { std::mem::zeroed() };
    pi.cb = size_of::<PERFORMANCE_INFORMATION>() as u32;
    if unsafe { K32GetPerformanceInfo(&mut pi, pi.cb) } != FALSE {
        let page = pi.PageSize as u64;
        PerformanceMemInfo {
            commit_used_bytes: (pi.CommitTotal as u64).saturating_mul(page),
            commit_limit_bytes: (pi.CommitLimit as u64).saturating_mul(page),
            system_cache_bytes: (pi.SystemCache as u64).saturating_mul(page),
            paged_pool_bytes: (pi.KernelPaged as u64).saturating_mul(page),
            non_paged_pool_bytes: (pi.KernelNonpaged as u64).saturating_mul(page),
            thread_count: pi.ThreadCount,
            handle_count: pi.HandleCount,
        }
    } else {
        PerformanceMemInfo::default()
    }
}

/// 获取系统自启动以来的正常运行秒数（GetTickCount64）
#[inline]
pub fn get_system_uptime_secs() -> u64 {
    unsafe { GetTickCount64() / 1000 }
}

/// 综合检测固件虚拟化启用状态（IsProcessorFeaturePresent(21) + CPUID Leaf 1 ECX bit 31 Hypervisor 标志）
pub fn query_virtualization_enabled() -> bool {
    if unsafe { IsProcessorFeaturePresent(PF_VIRT_FIRMWARE_ENABLED) } != FALSE {
        return true;
    }
    #[cfg(target_arch = "x86_64")]
    {
        let leaf1 = std::arch::x86_64::__cpuid(1);
        if (leaf1.ecx & (1u32 << 31)) != 0 {
            return true;
        }
    }
    false
}

/// 动态调用 uxtheme.dll 的 SetWindowTheme（如 "Explorer" 适配 Win10/11 原生浅色滚动条）
pub fn set_window_theme(hwnd: HWND, sub_app: PCWSTR) {
    if hwnd.is_null() {
        return;
    }
    if let Some(f) = uxtheme().set_window_theme {
        unsafe {
            f(hwnd, sub_app, null());
        }
    }
}

/// 调用 K32EmptyWorkingSet 压低当前任务管理器自身物理内存占用（最小化到托盘时调用）
pub fn trim_self_working_set() {
    unsafe {
        let _ = K32EmptyWorkingSet(GetCurrentProcess());
    }
}

/// 获取当前系统 UTC FILETIME（100ns 单位，用于计算进程已运行时长与 StartupApproved 时间戳）
#[inline]
pub fn current_system_filetime_u64() -> u64 {
    let mut ft: FILETIME = unsafe { std::mem::zeroed() };
    unsafe { GetSystemTimeAsFileTime(&mut ft) };
    filetime_to_u64(ft)
}

/// 获取当前本地时间 HH:MM:SS 字符串（用于曲线图悬停时间戳显示）
pub fn current_local_hms() -> String {
    let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut st) };
    format!("{:02}:{:02}:{:02}", st.wHour, st.wMinute, st.wSecond)
}

/// 将单进程内核 create_time 换算为已运行秒数
#[inline]
pub fn compute_uptime_secs(now_filetime_100ns: u64, create_time: i64) -> u64 {
    if create_time <= 0 {
        return 0;
    }
    let ct = create_time as u64;
    now_filetime_100ns.saturating_sub(ct) / 10_000_000
}

// ===== 动态加载 rstrtmgr.dll：零额外依赖查文件占用（File Lock） =====
#[derive(Clone, Debug)]
pub struct FileLockerInfo {
    pub pid: u32,
    pub app_name: String,
    pub service_name: String,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RmUniqueProcess {
    dw_process_id: u32,
    process_start_time: FILETIME,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RmProcessInfo {
    process: RmUniqueProcess,
    str_app_name: [u16; 256],
    str_service_short_name: [u16; 64],
    application_type: u32,
    app_status: u32,
    ts_session_id: u32,
    b_restartable: BOOL,
}

type RmStartSessionFn =
    unsafe extern "system" fn(session_handle: *mut u32, flags: u32, session_key: *mut u16) -> u32;
type RmRegisterResourcesFn = unsafe extern "system" fn(
    session_handle: u32,
    n_files: u32,
    rgs_file_names: *const PCWSTR,
    n_apps: u32,
    rg_apps: *const c_void,
    n_services: u32,
    rgs_service_names: *const PCWSTR,
) -> u32;
type RmGetListFn = unsafe extern "system" fn(
    session_handle: u32,
    pn_proc_info_needed: *mut u32,
    pn_proc_info: *mut u32,
    rg_affected_apps: *mut RmProcessInfo,
    lpdw_reboot_reasons: *mut u32,
) -> u32;
type RmEndSessionFn = unsafe extern "system" fn(session_handle: u32) -> u32;

struct RestartManagerApi {
    start: Option<RmStartSessionFn>,
    register: Option<RmRegisterResourcesFn>,
    get_list: Option<RmGetListFn>,
    end: Option<RmEndSessionFn>,
}

static RM_API: OnceLock<RestartManagerApi> = OnceLock::new();

fn rm_api() -> &'static RestartManagerApi {
    RM_API.get_or_init(|| unsafe {
        let hmod = LoadLibraryExW(w!("rstrtmgr.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if hmod.is_null() {
            return RestartManagerApi {
                start: None,
                register: None,
                get_list: None,
                end: None,
            };
        }
        let get = |name: PCSTR| GetProcAddress(hmod, name).map(|f| f as *const c_void);
        RestartManagerApi {
            start: get(s!("RmStartSession")).map(|p| transmute(p)),
            register: get(s!("RmRegisterResources")).map(|p| transmute(p)),
            get_list: get(s!("RmGetList")).map(|p| transmute(p)),
            end: get(s!("RmEndSession")).map(|p| transmute(p)),
        }
    })
}

/// 动态调用 Restart Manager 查询正在锁定目标文件的全部进程（兼容管理员窗口，零驱动零静态依赖）
pub fn find_file_lockers(file_path: &str, lang: Lang) -> Result<Vec<FileLockerInfo>, String> {
    let api = rm_api();
    let (Some(start), Some(register), Some(get_list), Some(end)) =
        (api.start, api.register, api.get_list, api.end)
    else {
        return Err(match lang {
            Lang::ZhCn => "系统未提供 rstrtmgr.dll，无法查询文件占用".to_owned(),
            Lang::EnUs => "rstrtmgr.dll is unavailable on this system".to_owned(),
        });
    };

    let mut session: u32 = 0;
    let mut key_buf = [0u16; 64];
    let err = unsafe { start(&mut session, 0, key_buf.as_mut_ptr()) };
    if err != ERROR_SUCCESS {
        return Err(match lang {
            Lang::ZhCn => format!("启动 Restart Manager 会话失败（错误码 {err}）"),
            Lang::EnUs => format!("Failed to start Restart Manager session (error {err})"),
        });
    }

    struct SessionGuard(u32, RmEndSessionFn);
    impl Drop for SessionGuard {
        fn drop(&mut self) {
            unsafe {
                (self.1)(self.0);
            }
        }
    }
    let _guard = SessionGuard(session, end);

    let wide_path = to_wide(file_path);
    let files = [wide_path.as_ptr()];
    let err = unsafe {
        register(
            session,
            1,
            files.as_ptr(),
            0,
            null(),
            0,
            null(),
        )
    };
    if err != ERROR_SUCCESS {
        return Err(match lang {
            Lang::ZhCn => format!("注册文件路径失败（错误码 {err}）"),
            Lang::EnUs => format!("Failed to register file path (error {err})"),
        });
    }

    let mut needed: u32 = 0;
    let mut count: u32 = 0;
    let mut reboot_reasons: u32 = 0;
    let first = unsafe { get_list(session, &mut needed, &mut count, null_mut(), &mut reboot_reasons) };
    if first == ERROR_SUCCESS && needed == 0 {
        return Ok(Vec::new());
    }
    if first != ERROR_MORE_DATA && first != ERROR_SUCCESS {
        return Err(match lang {
            Lang::ZhCn => format!("查询文件占用列表失败（错误码 {first}）"),
            Lang::EnUs => format!("Failed to query file lockers (error {first})"),
        });
    }

    let mut infos: Vec<RmProcessInfo> =
        vec![unsafe { std::mem::zeroed() }; (needed as usize).saturating_add(4)];
    for _ in 0..3 {
        count = infos.len() as u32;
        let status = unsafe {
            get_list(
                session,
                &mut needed,
                &mut count,
                infos.as_mut_ptr(),
                &mut reboot_reasons,
            )
        };
        if status == ERROR_SUCCESS {
            let mut out = Vec::with_capacity(count as usize);
            for info in infos.iter().take(count as usize) {
                let app_nul = info
                    .str_app_name
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(info.str_app_name.len());
                let svc_nul = info
                    .str_service_short_name
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(info.str_service_short_name.len());
                out.push(FileLockerInfo {
                    pid: info.process.dw_process_id,
                    app_name: String::from_utf16_lossy(&info.str_app_name[..app_nul]),
                    service_name: String::from_utf16_lossy(&info.str_service_short_name[..svc_nul]),
                });
            }
            return Ok(out);
        }
        if status == ERROR_MORE_DATA && needed > 0 {
            infos.resize(
                (needed as usize).saturating_add(4),
                unsafe { std::mem::zeroed() },
            );
            continue;
        }
        return Err(match lang {
            Lang::ZhCn => format!("获取文件占用列表失败（错误码 {status}）"),
            Lang::EnUs => format!("Failed to read file locker list (error {status})"),
        });
    }

    Ok(Vec::new())
}

// ===== 动态加载 comdlg32.dll：原生文件选择框（规避管理员窗口 UIPI 拖拽限制） =====
#[repr(C)]
struct OpenFileNameW {
    l_struct_size: u32,
    hwnd_owner: HWND,
    h_instance: HINSTANCE,
    lpstr_filter: PCWSTR,
    lpstr_custom_filter: *mut u16,
    n_max_cust_filter: u32,
    n_filter_index: u32,
    lpstr_file: *mut u16,
    n_max_file: u32,
    lpstr_file_title: *mut u16,
    n_max_file_title: u32,
    lpstr_initial_dir: PCWSTR,
    lpstr_title: PCWSTR,
    flags: u32,
    n_file_offset: u16,
    n_file_extension: u16,
    lpstr_def_ext: PCWSTR,
    l_cust_data: isize,
    lpfn_hook: *const c_void,
    lp_template_name: PCWSTR,
    pv_reserved: *mut c_void,
    dw_reserved: u32,
    flags_ex: u32,
}

type GetOpenFileNameWFn = unsafe extern "system" fn(*mut OpenFileNameW) -> BOOL;

static GET_OPEN_FILE_NAME: OnceLock<Option<GetOpenFileNameWFn>> = OnceLock::new();

/// 弹出 Windows 原生文件选择对话框，用于选择待排查占用的目标文件
pub fn pick_file_dialog(owner: HWND, lang: Lang) -> Option<String> {
    let func = (*GET_OPEN_FILE_NAME.get_or_init(|| unsafe {
        let hmod = LoadLibraryExW(w!("comdlg32.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if hmod.is_null() {
            return None;
        }
        GetProcAddress(hmod, s!("GetOpenFileNameW")).map(|f| transmute(f as *const c_void))
    }))?;

    let mut file_buf = vec![0u16; 4096];
    let filter: Vec<u16> = match lang {
        Lang::ZhCn => "所有文件 (*.*)\0*.*\0\0",
        Lang::EnUs => "All Files (*.*)\0*.*\0\0",
    }
    .encode_utf16()
    .collect();
    let title = to_wide(lang.strings().dlg_file_lock_picker);

    let mut ofn: OpenFileNameW = unsafe { std::mem::zeroed() };
    ofn.l_struct_size = size_of::<OpenFileNameW>() as u32;
    ofn.hwnd_owner = owner;
    ofn.lpstr_filter = filter.as_ptr();
    ofn.n_filter_index = 1;
    ofn.lpstr_file = file_buf.as_mut_ptr();
    ofn.n_max_file = file_buf.len() as u32;
    ofn.lpstr_title = title.as_ptr();
    // OFN_PATHMUSTEXIST (0x0800) | OFN_FILEMUSTEXIST (0x1000) | OFN_NOCHANGEDIR (0x0008)
    ofn.flags = 0x0000_1808;

    if unsafe { func(&mut ofn) } != FALSE {
        let nul = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
        let path = String::from_utf16_lossy(&file_buf[..nul]);
        if path.is_empty() {
            None
        } else {
            Some(path)
        }
    } else {
        None
    }
}

/// 实时切换 Win10/11 标题栏深浅色模式（DWMWA_USE_IMMERSIVE_DARK_MODE = 20 / 19）及标题栏/边框配色
pub fn apply_title_bar_theme(
    hwnd: HWND,
    dark: bool,
    caption_colorref: u32,
    border_colorref: u32,
) {
    if hwnd.is_null() {
        return;
    }
    unsafe {
        let dark_val: u32 = if dark { 1 } else { 0 };
        if DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            &dark_val as *const u32 as *const c_void,
            size_of::<u32>() as u32,
        ) != 0
        {
            const DWMWA_USE_IMMERSIVE_DARK_MODE_OLD: u32 = 19;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE_OLD,
                &dark_val as *const u32 as *const c_void,
                size_of::<u32>() as u32,
            );
        }

        const DWMWA_BORDER_COLOR_ATTR: u32 = 34;
        const DWMWA_CAPTION_COLOR_ATTR: u32 = 35;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR_ATTR,
            &caption_colorref as *const u32 as *const c_void,
            size_of::<u32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR_ATTR,
            &border_colorref as *const u32 as *const c_void,
            size_of::<u32>() as u32,
        );
    }
}

/// 将指定文本复制到 Windows 剪贴板（用于一键复制 winget 安装指令）
pub fn copy_text_to_clipboard(owner: HWND, text: &str) -> bool {
    const CF_UNICODETEXT: u32 = 13;
    let wide = to_wide(text);
    let byte_len = wide.len() * size_of::<u16>();
    unsafe {
        if OpenClipboard(owner) == FALSE {
            return false;
        }
        EmptyClipboard();
        let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
        if hmem.is_null() {
            CloseClipboard();
            return false;
        }
        let ptr = GlobalLock(hmem) as *mut u16;
        if ptr.is_null() {
            CloseClipboard();
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        GlobalUnlock(hmem);
        let ok = !SetClipboardData(CF_UNICODETEXT, hmem).is_null();
        CloseClipboard();
        ok
    }
}

/// 查询 Windows 当前系统“应用主题模式”是否为浅色（AppsUseLightTheme = 1 为白天，0 为午夜）
pub fn query_system_apps_use_light_theme() -> bool {
    let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let value_name = to_wide("AppsUseLightTheme");
    let mut hkey: HKEY = null_mut();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) }
        != ERROR_SUCCESS
        || hkey.is_null()
    {
        return true;
    }
    let mut val: u32 = 1;
    let mut len: u32 = size_of::<u32>() as u32;
    let mut val_type: u32 = 0;
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            value_name.as_ptr(),
            null(),
            &mut val_type,
            (&mut val as *mut u32) as *mut u8,
            &mut len,
        )
    };
    unsafe { RegCloseKey(hkey) };
    if ok == ERROR_SUCCESS && val_type == REG_DWORD {
        val != 0
    } else {
        true
    }
}

/// 在 Windows 资源管理器中打开并高亮选中指定文件（用于设置页点击 smart-task-manager.cfg 链接）
pub fn open_file_selected_in_explorer(file: &std::path::Path) -> bool {
    if !file.exists() {
        if let Some(dir) = file.parent() {
            return open_directory_in_explorer(dir);
        }
    }
    let args = to_wide(&format!("/select,\"{}\"", file.display()));
    let res = unsafe {
        ShellExecuteW(
            null_mut(),
            w!("open"),
            w!("explorer.exe"),
            args.as_ptr(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    (res as usize) > 32
}

/// 在 Windows 资源管理器中打开指定文件夹（用于一键打开 PawnIO 模块放置目录）
pub fn open_directory_in_explorer(dir: &std::path::Path) -> bool {
    let wide = to_wide(&dir.to_string_lossy());
    let res = unsafe {
        ShellExecuteW(
            null_mut(),
            w!("open"),
            wide.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    (res as usize) > 32
}

type PrivateExtractIconsWFn = unsafe extern "system" fn(
    sz_file_name: PCWSTR,
    n_icon_index: i32,
    cx_icon: i32,
    cy_icon: i32,
    phicon: *mut HICON,
    piconid: *mut u32,
    n_icons: u32,
    flags: u32,
) -> u32;

static PRIVATE_EXTRACT_ICONS: OnceLock<Option<PrivateExtractIconsWFn>> = OnceLock::new();

/// 通过 user32.dll 动态加载 PrivateExtractIconsW 提取高分辨率源图标（48×48 / 32×32），供 GDI+ 高质量双三次抗锯齿缩小
pub fn extract_hires_exe_icon(path: &str, desired_px: i32) -> Option<HICON> {
    let func = (*PRIVATE_EXTRACT_ICONS.get_or_init(|| unsafe {
        let hmod = GetModuleHandleW(w!("user32.dll"));
        if hmod.is_null() {
            return None;
        }
        GetProcAddress(hmod, s!("PrivateExtractIconsW")).map(|f| transmute(f as *const c_void))
    }))?;
    let wide = to_wide(path);
    let mut hicon: HICON = null_mut();
    let mut icon_id: u32 = 0;
    let extracted = unsafe {
        func(
            wide.as_ptr(),
            0,
            desired_px,
            desired_px,
            &mut hicon,
            &mut icon_id,
            1,
            0,
        )
    };
    if extracted > 0 && !hicon.is_null() && hicon as usize != usize::MAX {
        Some(hicon)
    } else {
        None
    }
}

// ============================================================================
// 动态加载系统原生 gdiplus.dll（Flat API 抗锯齿绘图 + 高质量 Bicubic 图标重采样，零静态依赖）
// ============================================================================
pub mod gdiplus {
    use super::*;

    const SMOOTHING_MODE_HIGH_QUALITY: i32 = 4;
    const PIXEL_OFFSET_MODE_HIGH_QUALITY: i32 = 2;
    const INTERPOLATION_MODE_HIGH_QUALITY_BICUBIC: i32 = 7;
    const TEXT_RENDERING_HINT_CLEARTYPE_GRID_FIT: i32 = 5;
    const UNIT_PIXEL: i32 = 2;
    const FILL_MODE_ALTERNATE: i32 = 0;
    const LINEAR_GRADIENT_VERTICAL: i32 = 1;
    const WRAP_MODE_TILE_FLIP_XY: i32 = 3;
    const COMBINE_MODE_REPLACE: i32 = 0;
    const DASH_STYLE_DOT: i32 = 2;
    const LINE_JOIN_ROUND: i32 = 2;
    const LINE_CAP_ROUND: i32 = 2;
    const PIXEL_FORMAT_32BPP_ARGB: i32 = 0x0026_200A;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct GpPointF {
        pub x: f32,
        pub y: f32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct GpRectF {
        pub x: f32,
        pub y: f32,
        pub width: f32,
        pub height: f32,
    }

    #[repr(C)]
    struct GdiplusStartupInput {
        gdiplus_version: u32,
        debug_event_callback: *const c_void,
        suppress_background_thread: i32,
        suppress_external_codecs: i32,
    }

    type StartupFn =
        unsafe extern "system" fn(*mut usize, *const GdiplusStartupInput, *mut c_void) -> i32;
    type ShutdownFn = unsafe extern "system" fn(usize);
    type CreateFromHdcFn = unsafe extern "system" fn(HDC, *mut *mut c_void) -> i32;
    type DeleteGraphicsFn = unsafe extern "system" fn(*mut c_void) -> i32;
    type SetIntModeFn = unsafe extern "system" fn(*mut c_void, i32) -> i32;
    type SetClipRectFn =
        unsafe extern "system" fn(*mut c_void, f32, f32, f32, f32, i32) -> i32;
    type ResetClipFn = unsafe extern "system" fn(*mut c_void) -> i32;

    type CreateSolidFillFn = unsafe extern "system" fn(u32, *mut *mut c_void) -> i32;
    type CreateLineBrushRectFn =
        unsafe extern "system" fn(*const GpRectF, u32, u32, i32, i32, *mut *mut c_void) -> i32;
    type DeleteBrushFn = unsafe extern "system" fn(*mut c_void) -> i32;

    type CreatePen1Fn = unsafe extern "system" fn(u32, f32, i32, *mut *mut c_void) -> i32;
    type SetPenIntFn = unsafe extern "system" fn(*mut c_void, i32) -> i32;
    type DeletePenFn = unsafe extern "system" fn(*mut c_void) -> i32;

    type CreatePathFn = unsafe extern "system" fn(i32, *mut *mut c_void) -> i32;
    type DeletePathFn = unsafe extern "system" fn(*mut c_void) -> i32;
    type AddPathArcFn =
        unsafe extern "system" fn(*mut c_void, f32, f32, f32, f32, f32, f32) -> i32;
    type AddPathCurve2Fn =
        unsafe extern "system" fn(*mut c_void, *const GpPointF, i32, f32) -> i32;
    type AddPathLineFn = unsafe extern "system" fn(*mut c_void, f32, f32, f32, f32) -> i32;
    type ClosePathFigureFn = unsafe extern "system" fn(*mut c_void) -> i32;

    type FillPathFn = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;
    type DrawPathFn = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;
    type FillEllipseFn =
        unsafe extern "system" fn(*mut c_void, *mut c_void, f32, f32, f32, f32) -> i32;
    type DrawEllipseFn =
        unsafe extern "system" fn(*mut c_void, *mut c_void, f32, f32, f32, f32) -> i32;
    type DrawLineFn =
        unsafe extern "system" fn(*mut c_void, *mut c_void, f32, f32, f32, f32) -> i32;
    type DrawLinesFn =
        unsafe extern "system" fn(*mut c_void, *mut c_void, *const GpPointF, i32) -> i32;
    type DrawCurve2Fn =
        unsafe extern "system" fn(*mut c_void, *mut c_void, *const GpPointF, i32, f32) -> i32;

    type CreateBitmapFromHiconFn = unsafe extern "system" fn(HICON, *mut *mut c_void) -> i32;
    type CreateBitmapFromScan0Fn =
        unsafe extern "system" fn(i32, i32, i32, i32, *mut u8, *mut *mut c_void) -> i32;
    type GetImageGraphicsFn = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32;
    type DrawImageRectIFn =
        unsafe extern "system" fn(*mut c_void, *mut c_void, i32, i32, i32, i32) -> i32;
    type DisposeImageFn = unsafe extern "system" fn(*mut c_void) -> i32;
    type CreateFontFromDcFn = unsafe extern "system" fn(HDC, *mut *mut c_void) -> i32;
    type DeleteFontFn = unsafe extern "system" fn(*mut c_void) -> i32;
    type MeasureStringFn = unsafe extern "system" fn(
        *mut c_void,
        *const u16,
        i32,
        *mut c_void,
        *const GpRectF,
        *mut c_void,
        *mut GpRectF,
        *mut i32,
        *mut i32,
    ) -> i32;

    struct GdipApi {
        startup: StartupFn,
        shutdown: ShutdownFn,
        create_from_hdc: CreateFromHdcFn,
        delete_graphics: DeleteGraphicsFn,
        set_smoothing: SetIntModeFn,
        set_pixel_offset: SetIntModeFn,
        set_interpolation: SetIntModeFn,
        set_text_rendering_hint: SetIntModeFn,
        set_clip_rect: SetClipRectFn,
        reset_clip: ResetClipFn,
        create_solid_fill: CreateSolidFillFn,
        create_line_brush: CreateLineBrushRectFn,
        delete_brush: DeleteBrushFn,
        create_pen: CreatePen1Fn,
        set_pen_dash: SetPenIntFn,
        set_pen_join: SetPenIntFn,
        set_pen_start_cap: SetPenIntFn,
        set_pen_end_cap: SetPenIntFn,
        delete_pen: DeletePenFn,
        create_path: CreatePathFn,
        delete_path: DeletePathFn,
        add_path_arc: AddPathArcFn,
        add_path_curve2: AddPathCurve2Fn,
        add_path_line: AddPathLineFn,
        close_path_figure: ClosePathFigureFn,
        fill_path: FillPathFn,
        draw_path: DrawPathFn,
        fill_ellipse: FillEllipseFn,
        draw_ellipse: DrawEllipseFn,
        draw_line: DrawLineFn,
        draw_lines: DrawLinesFn,
        draw_curve2: DrawCurve2Fn,
        create_bmp_from_hicon: CreateBitmapFromHiconFn,
        create_bmp_from_scan0: CreateBitmapFromScan0Fn,
        get_image_graphics: GetImageGraphicsFn,
        draw_image_rect_i: DrawImageRectIFn,
        dispose_image: DisposeImageFn,
        create_font_from_dc: CreateFontFromDcFn,
        delete_font: DeleteFontFn,
        measure_string: MeasureStringFn,
    }

    static GDIP: OnceLock<Option<GdipApi>> = OnceLock::new();

    fn api() -> Option<&'static GdipApi> {
        GDIP.get_or_init(|| unsafe {
            let hmod =
                LoadLibraryExW(w!("gdiplus.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if hmod.is_null() {
                return None;
            }
            let get = |name: PCSTR| GetProcAddress(hmod, name).map(|f| f as *const c_void);
            Some(GdipApi {
                startup: transmute(get(s!("GdiplusStartup"))?),
                shutdown: transmute(get(s!("GdiplusShutdown"))?),
                create_from_hdc: transmute(get(s!("GdipCreateFromHDC"))?),
                delete_graphics: transmute(get(s!("GdipDeleteGraphics"))?),
                set_smoothing: transmute(get(s!("GdipSetSmoothingMode"))?),
                set_pixel_offset: transmute(get(s!("GdipSetPixelOffsetMode"))?),
                set_interpolation: transmute(get(s!("GdipSetInterpolationMode"))?),
                set_text_rendering_hint: transmute(get(s!("GdipSetTextRenderingHint"))?),
                set_clip_rect: transmute(get(s!("GdipSetClipRect"))?),
                reset_clip: transmute(get(s!("GdipResetClip"))?),
                create_solid_fill: transmute(get(s!("GdipCreateSolidFill"))?),
                create_line_brush: transmute(get(s!("GdipCreateLineBrushFromRect"))?),
                delete_brush: transmute(get(s!("GdipDeleteBrush"))?),
                create_pen: transmute(get(s!("GdipCreatePen1"))?),
                set_pen_dash: transmute(get(s!("GdipSetPenDashStyle"))?),
                set_pen_join: transmute(get(s!("GdipSetPenLineJoin"))?),
                set_pen_start_cap: transmute(get(s!("GdipSetPenStartCap"))?),
                set_pen_end_cap: transmute(get(s!("GdipSetPenEndCap"))?),
                delete_pen: transmute(get(s!("GdipDeletePen"))?),
                create_path: transmute(get(s!("GdipCreatePath"))?),
                delete_path: transmute(get(s!("GdipDeletePath"))?),
                add_path_arc: transmute(get(s!("GdipAddPathArc"))?),
                add_path_curve2: transmute(get(s!("GdipAddPathCurve2"))?),
                add_path_line: transmute(get(s!("GdipAddPathLine"))?),
                close_path_figure: transmute(get(s!("GdipClosePathFigure"))?),
                fill_path: transmute(get(s!("GdipFillPath"))?),
                draw_path: transmute(get(s!("GdipDrawPath"))?),
                fill_ellipse: transmute(get(s!("GdipFillEllipse"))?),
                draw_ellipse: transmute(get(s!("GdipDrawEllipse"))?),
                draw_line: transmute(get(s!("GdipDrawLine"))?),
                draw_lines: transmute(get(s!("GdipDrawLines"))?),
                draw_curve2: transmute(get(s!("GdipDrawCurve2"))?),
                create_bmp_from_hicon: transmute(get(s!("GdipCreateBitmapFromHICON"))?),
                create_bmp_from_scan0: transmute(get(s!("GdipCreateBitmapFromScan0"))?),
                get_image_graphics: transmute(get(s!("GdipGetImageGraphicsContext"))?),
                draw_image_rect_i: transmute(get(s!("GdipDrawImageRectI"))?),
                dispose_image: transmute(get(s!("GdipDisposeImage"))?),
                create_font_from_dc: transmute(get(s!("GdipCreateFontFromDC"))?),
                delete_font: transmute(get(s!("GdipDeleteFont"))?),
                measure_string: transmute(get(s!("GdipMeasureString"))?),
            })
        })
        .as_ref()
    }

    /// 将 Win32 COLORREF (0x00BBGGRR) 与透明度 alpha 组合为 GDI+ ARGB (0xAARRGGBB)
    #[inline]
    pub const fn colorref_to_argb(alpha: u8, cr: u32) -> u32 {
        let r = (cr & 0xFF) as u8;
        let g = ((cr >> 8) & 0xFF) as u8;
        let b = ((cr >> 16) & 0xFF) as u8;
        ((alpha as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
    }

    /// 进程级 GDI+ 生命周期守卫（在 main 启动并在消息循环结束后自动 GdiplusShutdown）
    pub struct GdiplusGuard {
        token: usize,
    }

    impl GdiplusGuard {
        pub fn startup() -> Self {
            let mut token: usize = 0;
            if let Some(a) = api() {
                let input = GdiplusStartupInput {
                    gdiplus_version: 1,
                    debug_event_callback: null(),
                    suppress_background_thread: 0,
                    suppress_external_codecs: 0,
                };
                if unsafe { (a.startup)(&mut token, &input, null_mut()) } != 0 {
                    token = 0;
                }
            }
            Self { token }
        }
    }

    impl Drop for GdiplusGuard {
        fn drop(&mut self) {
            if self.token != 0 {
                if let Some(a) = api() {
                    unsafe { (a.shutdown)(self.token) };
                }
                self.token = 0;
            }
        }
    }

    /// 预创建的常驻抗锯齿画刷/画笔（用于高频悬停绘制，严禁在 WM_MOUSEMOVE 时创建/销毁）
    pub struct GpBrush {
        raw: *mut c_void,
    }
    impl GpBrush {
        pub fn solid(argb: u32) -> Self {
            let mut raw = null_mut();
            if let Some(a) = api() {
                unsafe { (a.create_solid_fill)(argb, &mut raw) };
            }
            Self { raw }
        }
    }
    impl Drop for GpBrush {
        fn drop(&mut self) {
            if !self.raw.is_null() {
                if let Some(a) = api() {
                    unsafe { (a.delete_brush)(self.raw) };
                }
                self.raw = null_mut();
            }
        }
    }

    pub struct GpPen {
        raw: *mut c_void,
    }
    impl GpPen {
        pub fn solid(argb: u32, width: f32) -> Self {
            let mut raw = null_mut();
            if let Some(a) = api() {
                unsafe {
                    if (a.create_pen)(argb, width, UNIT_PIXEL, &mut raw) == 0 && !raw.is_null() {
                        (a.set_pen_join)(raw, LINE_JOIN_ROUND);
                        (a.set_pen_start_cap)(raw, LINE_CAP_ROUND);
                        (a.set_pen_end_cap)(raw, LINE_CAP_ROUND);
                    }
                }
            }
            Self { raw }
        }
        pub fn dotted(argb: u32, width: f32) -> Self {
            let p = Self::solid(argb, width);
            if !p.raw.is_null() {
                if let Some(a) = api() {
                    unsafe { (a.set_pen_dash)(p.raw, DASH_STYLE_DOT) };
                }
            }
            p
        }
    }
    impl Drop for GpPen {
        fn drop(&mut self) {
            if !self.raw.is_null() {
                if let Some(a) = api() {
                    unsafe { (a.delete_pen)(self.raw) };
                }
                self.raw = null_mut();
            }
        }
    }

    unsafe fn with_graphics<F: FnOnce(&GdipApi, *mut c_void)>(hdc: HDC, f: F) -> bool {
        let Some(a) = api() else {
            return false;
        };
        let mut g = null_mut();
        if (a.create_from_hdc)(hdc, &mut g) != 0 || g.is_null() {
            return false;
        }
        (a.set_smoothing)(g, SMOOTHING_MODE_HIGH_QUALITY);
        (a.set_pixel_offset)(g, PIXEL_OFFSET_MODE_HIGH_QUALITY);
        (a.set_text_rendering_hint)(g, TEXT_RENDERING_HINT_CLEARTYPE_GRID_FIT);
        f(a, g);
        (a.delete_graphics)(g);
        true
    }

    unsafe fn make_round_rect_path(
        a: &GdipApi,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
    ) -> *mut c_void {
        let mut path = null_mut();
        if (a.create_path)(FILL_MODE_ALTERNATE, &mut path) != 0 || path.is_null() {
            return null_mut();
        }
        let r = radius.clamp(0.5, (w * 0.5).min(h * 0.5).max(0.5));
        let d = r * 2.0;
        (a.add_path_arc)(path, x, y, d, d, 180.0, 90.0);
        (a.add_path_arc)(path, x + w - d, y, d, d, 270.0, 90.0);
        (a.add_path_arc)(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        (a.add_path_arc)(path, x, y + h - d, d, d, 90.0, 90.0);
        (a.close_path_figure)(path);
        path
    }

    /// 通过 GDI+ `GdipMeasureString` 精确测量文本真实渲染宽高（`max_width <= 0.0` 表示不换行单行测量）
    pub unsafe fn measure_string_gdiplus(
        hdc: HDC,
        hfont: HFONT,
        text: &str,
        max_width: f32,
    ) -> Option<(f32, f32)> {
        let a = api()?;
        if text.is_empty() {
            return Some((0.0, 0.0));
        }
        let old_font = SelectObject(hdc, hfont as *mut c_void);
        let mut gp_font = null_mut();
        let font_ok = (a.create_font_from_dc)(hdc, &mut gp_font) == 0 && !gp_font.is_null();
        SelectObject(hdc, old_font);
        if !font_ok {
            return None;
        }

        let mut g = null_mut();
        if (a.create_from_hdc)(hdc, &mut g) != 0 || g.is_null() {
            (a.delete_font)(gp_font);
            return None;
        }
        (a.set_text_rendering_hint)(g, TEXT_RENDERING_HINT_CLEARTYPE_GRID_FIT);

        let wide = to_wide(text);
        let len = (wide.len().saturating_sub(1)) as i32;
        let layout = GpRectF {
            x: 0.0,
            y: 0.0,
            width: if max_width > 0.0 { max_width } else { 0.0 },
            height: 0.0,
        };
        let mut bbox = GpRectF {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        };
        let ok = (a.measure_string)(
            g,
            wide.as_ptr(),
            len,
            gp_font,
            &layout,
            null_mut(),
            &mut bbox,
            null_mut(),
            null_mut(),
        ) == 0;

        (a.delete_graphics)(g);
        (a.delete_font)(gp_font);

        if ok {
            Some((bbox.width, bbox.height))
        } else {
            None
        }
    }

    /// 抗锯齿圆角矩形（可选填充 + 可选描边）
    pub unsafe fn draw_round_rect(
        hdc: HDC,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        fill_argb: Option<u32>,
        stroke_argb: Option<(u32, f32)>,
    ) -> bool {
        if w <= 1.0 || h <= 1.0 {
            return false;
        }
        with_graphics(hdc, |a, g| {
            let path = make_round_rect_path(a, x, y, w, h, radius);
            if path.is_null() {
                return;
            }
            if let Some(fc) = fill_argb {
                let mut b = null_mut();
                if (a.create_solid_fill)(fc, &mut b) == 0 && !b.is_null() {
                    (a.fill_path)(g, b, path);
                    (a.delete_brush)(b);
                }
            }
            if let Some((sc, sw)) = stroke_argb {
                let mut p = null_mut();
                if (a.create_pen)(sc, sw, UNIT_PIXEL, &mut p) == 0 && !p.is_null() {
                    (a.draw_path)(g, p, path);
                    (a.delete_pen)(p);
                }
            }
            (a.delete_path)(path);
        })
    }

    /// 柔和微投影圆角卡片（自适应白天/午夜模式：3 层透明黑柔和投影 + 卡片表面 + 细腻描边）
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn draw_elevated_card(
        hdc: HDC,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        fill_argb: u32,
        stroke_argb: Option<(u32, f32)>,
        dark_mode: bool,
    ) -> bool {
        if w <= 2.0 || h <= 2.0 {
            return false;
        }
        with_graphics(hdc, |a, g| {
            if !crate::theme::is_lightweight_ui() {
                let shadows: [(f32, f32, f32, f32, u32); 3] = if dark_mode {
                    [
                        (-1.0, 3.0, 2.0, 1.5, 0x1600_0000),
                        (-0.5, 2.0, 1.0, 0.8, 0x2200_0000),
                        (0.0, 1.0, 0.0, 0.2, 0x3000_0000),
                    ]
                } else {
                    [
                        (-1.0, 3.0, 2.0, 1.5, 0x0300_0000),
                        (-0.5, 2.0, 1.0, 0.8, 0x0600_0000),
                        (0.0, 1.0, 0.0, 0.2, 0x0900_0000),
                    ]
                };
                for (dx, dy, dw, dr, col) in shadows {
                    let sp = make_round_rect_path(a, x + dx, y + dy, w + dw, h, radius + dr);
                    if !sp.is_null() {
                        let mut b = null_mut();
                        if (a.create_solid_fill)(col, &mut b) == 0 && !b.is_null() {
                            (a.fill_path)(g, b, sp);
                            (a.delete_brush)(b);
                        }
                        (a.delete_path)(sp);
                    }
                }
            }

            let path = make_round_rect_path(a, x, y, w, h, radius);
            if path.is_null() {
                return;
            }
            let mut fb = null_mut();
            if (a.create_solid_fill)(fill_argb, &mut fb) == 0 && !fb.is_null() {
                (a.fill_path)(g, fb, path);
                (a.delete_brush)(fb);
            }
            if let Some((sc, sw)) = stroke_argb {
                let mut p = null_mut();
                if (a.create_pen)(sc, sw, UNIT_PIXEL, &mut p) == 0 && !p.is_null() {
                    (a.draw_path)(g, p, path);
                    (a.delete_pen)(p);
                }
            }
            (a.delete_path)(path);
        })
    }

    /// Apple 分段控制器滑块（支持白天纯白滑块 / 午夜深岩灰浮层滑块）
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn draw_segment_thumb(
        hdc: HDC,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        fill_argb: u32,
        border_argb: u32,
        dark_mode: bool,
    ) -> bool {
        if w <= 2.0 || h <= 2.0 {
            return false;
        }
        with_graphics(hdc, |a, g| {
            if !crate::theme::is_lightweight_ui() {
                let shadows = if dark_mode {
                    [(1.8f32, 0x1E00_0000u32), (0.9f32, 0x2C00_0000u32)]
                } else {
                    [(1.8f32, 0x0800_0000u32), (0.9f32, 0x0E00_0000u32)]
                };
                for (dy, col) in shadows {
                    let sp = make_round_rect_path(a, x, y + dy, w, h, radius);
                    if !sp.is_null() {
                        let mut b = null_mut();
                        if (a.create_solid_fill)(col, &mut b) == 0 && !b.is_null() {
                            (a.fill_path)(g, b, sp);
                            (a.delete_brush)(b);
                        }
                        (a.delete_path)(sp);
                    }
                }
            }
            let path = make_round_rect_path(a, x, y, w, h, radius);
            if path.is_null() {
                return;
            }
            let mut fb = null_mut();
            if (a.create_solid_fill)(fill_argb, &mut fb) == 0 && !fb.is_null() {
                (a.fill_path)(g, fb, path);
                (a.delete_brush)(fb);
            }
            let mut p = null_mut();
            if (a.create_pen)(border_argb, 1.0, UNIT_PIXEL, &mut p) == 0 && !p.is_null() {
                (a.draw_path)(g, p, path);
                (a.delete_pen)(p);
            }
            (a.delete_path)(path);
        })
    }

    /// 使用预创建常驻 GpBrush / GpPen 绘制抗锯齿圆角矩形（用于悬停气泡，零 GDI+ 分配）
    pub unsafe fn draw_round_rect_cached(
        hdc: HDC,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        fill: Option<&GpBrush>,
        stroke: Option<&GpPen>,
    ) -> bool {
        if w <= 1.0 || h <= 1.0 {
            return false;
        }
        with_graphics(hdc, |a, g| {
            let path = make_round_rect_path(a, x, y, w, h, radius);
            if path.is_null() {
                return;
            }
            if let Some(b) = fill {
                if !b.raw.is_null() {
                    (a.fill_path)(g, b.raw, path);
                }
            }
            if let Some(p) = stroke {
                if !p.raw.is_null() {
                    (a.draw_path)(g, p.raw, path);
                }
            }
            (a.delete_path)(path);
        })
    }

    /// 抗锯齿实心圆点（使用预创建 GpBrush，零分配）
    pub unsafe fn fill_circle_cached(
        hdc: HDC,
        cx: f32,
        cy: f32,
        diameter: f32,
        brush: &GpBrush,
        border: Option<&GpPen>,
    ) -> bool {
        if brush.raw.is_null() {
            return false;
        }
        let r = diameter * 0.5;
        with_graphics(hdc, |a, g| {
            (a.fill_ellipse)(g, brush.raw, cx - r, cy - r, diameter, diameter);
            if let Some(p) = border {
                if !p.raw.is_null() {
                    (a.draw_ellipse)(g, p.raw, cx - r, cy - r, diameter, diameter);
                }
            }
        })
    }

    /// 抗锯齿直线（使用预创建 GpPen，如虚线准星）
    pub unsafe fn draw_line_cached(
        hdc: HDC,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        pen: &GpPen,
    ) -> bool {
        if pen.raw.is_null() {
            return false;
        }
        with_graphics(hdc, |a, g| {
            (a.draw_line)(g, pen.raw, x1, y1, x2, y2);
        })
    }

    /// 抗锯齿矢量放大镜搜索小图标（macOS 搜索栏左侧）
    pub unsafe fn draw_search_magnifier(hdc: HDC, cx: f32, cy: f32, size: f32, colorref: u32) -> bool {
        let argb = colorref_to_argb(0xFF, colorref);
        with_graphics(hdc, |a, g| {
            let mut pen = null_mut();
            if (a.create_pen)(argb, 1.5, UNIT_PIXEL, &mut pen) != 0 || pen.is_null() {
                return;
            }
            (a.set_pen_start_cap)(pen, LINE_CAP_ROUND);
            (a.set_pen_end_cap)(pen, LINE_CAP_ROUND);
            let lens_d = size * 0.64;
            let lx = cx - size * 0.45;
            let ly = cy - size * 0.45;
            (a.draw_ellipse)(g, pen, lx, ly, lens_d, lens_d);
            let hx1 = lx + lens_d * 0.85;
            let hy1 = ly + lens_d * 0.85;
            let hx2 = cx + size * 0.44;
            let hy2 = cy + size * 0.44;
            (a.draw_line)(g, pen, hx1, hy1, hx2, hy2);
            (a.delete_pen)(pen);
        })
    }

    /// 抗锯齿圆形一键清空 `×` 图标（搜索框右侧：浅灰/悬停深灰圆底 + 纯白细线 `×`）
    pub unsafe fn draw_search_clear_button(
        hdc: HDC,
        cx: f32,
        cy: f32,
        diameter: f32,
        bg_colorref: u32,
        cross_colorref: u32,
    ) -> bool {
        if diameter <= 4.0 {
            return false;
        }
        let bg_argb = colorref_to_argb(0xFF, bg_colorref);
        let cross_argb = colorref_to_argb(0xFF, cross_colorref);
        with_graphics(hdc, |a, g| {
            let r = diameter * 0.5;
            let mut brush = null_mut();
            if (a.create_solid_fill)(bg_argb, &mut brush) == 0 && !brush.is_null() {
                (a.fill_ellipse)(g, brush, cx - r, cy - r, diameter, diameter);
                (a.delete_brush)(brush);
            }

            let stroke_w = (diameter * 0.095).clamp(1.3, 2.2);
            let mut pen = null_mut();
            if (a.create_pen)(cross_argb, stroke_w, UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
                (a.set_pen_start_cap)(pen, LINE_CAP_ROUND);
                (a.set_pen_end_cap)(pen, LINE_CAP_ROUND);
                let arm = diameter * 0.215;
                (a.draw_line)(g, pen, cx - arm, cy - arm, cx + arm, cy + arm);
                (a.draw_line)(g, pen, cx + arm, cy - arm, cx - arm, cy + arm);
                (a.delete_pen)(pen);
            }
        })
    }

    /// Apple SF Symbols 风格 1.5px 抗锯齿“文件占用锁”矢量图标
    pub unsafe fn draw_icon_file_lock(
        hdc: HDC,
        cx: f32,
        cy: f32,
        size: f32,
        stroke_w: f32,
        colorref: u32,
    ) -> bool {
        let argb = colorref_to_argb(0xFF, colorref);
        with_graphics(hdc, |a, g| {
            let mut pen = null_mut();
            if (a.create_pen)(argb, stroke_w, UNIT_PIXEL, &mut pen) != 0 || pen.is_null() {
                return;
            }
            (a.set_pen_join)(pen, LINE_JOIN_ROUND);
            (a.set_pen_start_cap)(pen, LINE_CAP_ROUND);
            (a.set_pen_end_cap)(pen, LINE_CAP_ROUND);

            // 锁体圆角矩形（居中偏下）
            let bw = size * 0.72;
            let bh = size * 0.52;
            let bx = cx - bw * 0.5;
            let by = cy - size * 0.04;
            let body = make_round_rect_path(a, bx, by, bw, bh, (size * 0.16).max(2.0));
            if !body.is_null() {
                (a.draw_path)(g, pen, body);
                (a.delete_path)(body);
            }

            // 锁梁 U 形圆弧 + 两侧竖段
            let sw = size * 0.42;
            let sx = cx - sw * 0.5;
            let sy = cy - size * 0.46;
            let mut shackle = null_mut();
            if (a.create_path)(FILL_MODE_ALTERNATE, &mut shackle) == 0 && !shackle.is_null() {
                (a.add_path_line)(shackle, sx, by, sx, sy + sw * 0.5);
                (a.add_path_arc)(shackle, sx, sy, sw, sw, 180.0, 180.0);
                (a.add_path_line)(shackle, sx + sw, sy + sw * 0.5, sx + sw, by);
                (a.draw_path)(g, pen, shackle);
                (a.delete_path)(shackle);
            }

            // 中心锁孔圆点
            let mut b = null_mut();
            if (a.create_solid_fill)(argb, &mut b) == 0 && !b.is_null() {
                let kd = (size * 0.15).max(2.0);
                let ky = by + bh * 0.5;
                (a.fill_ellipse)(g, b, cx - kd * 0.5, ky - kd * 0.5, kd, kd);
                (a.delete_brush)(b);
            }

            (a.delete_pen)(pen);
        })
    }

    /// Apple SF Symbols 风格 1.5px 抗锯齿“圆形循环刷新箭头”矢量图标
    pub unsafe fn draw_icon_refresh(
        hdc: HDC,
        cx: f32,
        cy: f32,
        size: f32,
        stroke_w: f32,
        colorref: u32,
    ) -> bool {
        let argb = colorref_to_argb(0xFF, colorref);
        with_graphics(hdc, |a, g| {
            let mut pen = null_mut();
            if (a.create_pen)(argb, stroke_w, UNIT_PIXEL, &mut pen) != 0 || pen.is_null() {
                return;
            }
            (a.set_pen_join)(pen, LINE_JOIN_ROUND);
            (a.set_pen_start_cap)(pen, LINE_CAP_ROUND);
            (a.set_pen_end_cap)(pen, LINE_CAP_ROUND);

            // 290° 顺时针圆弧（终点停在右上角 -45° 处）
            let d = size * 0.78;
            let r = d * 0.5;
            let mut arc_path = null_mut();
            if (a.create_path)(FILL_MODE_ALTERNATE, &mut arc_path) == 0 && !arc_path.is_null() {
                (a.add_path_arc)(arc_path, cx - r, cy - r, d, d, 25.0, 290.0);
                (a.draw_path)(g, pen, arc_path);
                (a.delete_path)(arc_path);
            }

            // 右上角圆弧终点 (-45°) 处的精致折线箭头
            let tip_x = cx + r * 0.7071;
            let tip_y = cy - r * 0.7071;
            let arm = size * 0.25;
            let arrow = [
                GpPointF {
                    x: tip_x - arm,
                    y: tip_y + arm * 0.08,
                },
                GpPointF {
                    x: tip_x + arm * 0.05,
                    y: tip_y + arm * 0.05,
                },
                GpPointF {
                    x: tip_x + arm * 0.02,
                    y: tip_y - arm * 0.96,
                },
            ];
            (a.draw_lines)(g, pen, arrow.as_ptr(), arrow.len() as i32);
            (a.delete_pen)(pen);
        })
    }

    /// Apple SF Symbols 风格抗锯齿“暂停双竖线 || / 播放圆角三角 ▶”矢量图标
    pub unsafe fn draw_icon_pause_play(
        hdc: HDC,
        cx: f32,
        cy: f32,
        size: f32,
        paused: bool,
        stroke_w: f32,
        colorref: u32,
    ) -> bool {
        let argb = colorref_to_argb(0xFF, colorref);
        with_graphics(hdc, |a, g| {
            if !paused {
                // 暂停双竖线 ||（精致圆头竖条，视觉干净利落）
                let mut pen = null_mut();
                if (a.create_pen)(argb, (stroke_w * 1.25).max(1.8), UNIT_PIXEL, &mut pen) != 0
                    || pen.is_null()
                {
                    return;
                }
                (a.set_pen_start_cap)(pen, LINE_CAP_ROUND);
                (a.set_pen_end_cap)(pen, LINE_CAP_ROUND);
                let half_h = size * 0.30;
                let gap = size * 0.17;
                (a.draw_line)(g, pen, cx - gap, cy - half_h, cx - gap, cy + half_h);
                (a.draw_line)(g, pen, cx + gap, cy - half_h, cx + gap, cy + half_h);
                (a.delete_pen)(pen);
            } else {
                // 恢复播放三角 ▶（微向右偏移实现视觉居中，填充 + 圆角描边）
                let mut path = null_mut();
                if (a.create_path)(FILL_MODE_ALTERNATE, &mut path) != 0 || path.is_null() {
                    return;
                }
                let x_l = cx - size * 0.22;
                let x_r = cx + size * 0.32;
                let half_h = size * 0.32;
                (a.add_path_line)(path, x_l, cy - half_h, x_r, cy);
                (a.add_path_line)(path, x_r, cy, x_l, cy + half_h);
                (a.close_path_figure)(path);

                let mut b = null_mut();
                if (a.create_solid_fill)(argb, &mut b) == 0 && !b.is_null() {
                    (a.fill_path)(g, b, path);
                    (a.delete_brush)(b);
                }
                let mut pen = null_mut();
                if (a.create_pen)(argb, (stroke_w * 0.85).max(1.1), UNIT_PIXEL, &mut pen) == 0
                    && !pen.is_null()
                {
                    (a.set_pen_join)(pen, LINE_JOIN_ROUND);
                    (a.draw_path)(g, pen, path);
                    (a.delete_pen)(pen);
                }
                (a.delete_path)(path);
            }
        })
    }

    /// Apple SF Symbols 风格 1.5px 抗锯齿“帮助问号圆环 (?)”矢量图标
    pub unsafe fn draw_icon_help(
        hdc: HDC,
        cx: f32,
        cy: f32,
        size: f32,
        stroke_w: f32,
        colorref: u32,
    ) -> bool {
        let argb = colorref_to_argb(0xFF, colorref);
        with_graphics(hdc, |a, g| {
            let mut pen = null_mut();
            if (a.create_pen)(argb, stroke_w, UNIT_PIXEL, &mut pen) != 0 || pen.is_null() {
                return;
            }
            (a.set_pen_join)(pen, LINE_JOIN_ROUND);
            (a.set_pen_start_cap)(pen, LINE_CAP_ROUND);
            (a.set_pen_end_cap)(pen, LINE_CAP_ROUND);

            // 外圈细腻圆环
            let d = size * 0.86;
            (a.draw_ellipse)(g, pen, cx - d * 0.5, cy - d * 0.5, d, d);

            // 问号上半弧 + 居中短竖
            let qw = size * 0.28;
            let qx = cx - qw * 0.5;
            let qy = cy - size * 0.25;
            let mut qpath = null_mut();
            if (a.create_path)(FILL_MODE_ALTERNATE, &mut qpath) == 0 && !qpath.is_null() {
                (a.add_path_arc)(qpath, qx, qy, qw, qw, 185.0, 260.0);
                (a.add_path_line)(qpath, cx, qy + qw * 0.96, cx, cy + size * 0.08);
                (a.draw_path)(g, pen, qpath);
                (a.delete_path)(qpath);
            }

            // 问号底部圆点
            let mut b = null_mut();
            if (a.create_solid_fill)(argb, &mut b) == 0 && !b.is_null() {
                let dd = (size * 0.13).max(1.8);
                let dy = cy + size * 0.22;
                (a.fill_ellipse)(g, b, cx - dd * 0.5, dy - dd * 0.5, dd, dd);
                (a.delete_brush)(b);
            }

            (a.delete_pen)(pen);
        })
    }

    /// Apple SF Symbols 风格侧边栏“进程管理”列表小图标（list.bullet）
    pub unsafe fn draw_icon_nav_list(
        hdc: HDC,
        cx: f32,
        cy: f32,
        size: f32,
        stroke_w: f32,
        colorref: u32,
    ) -> bool {
        let argb = colorref_to_argb(0xFF, colorref);
        with_graphics(hdc, |a, g| {
            let mut pen = null_mut();
            let mut brush = null_mut();
            if (a.create_pen)(argb, stroke_w, UNIT_PIXEL, &mut pen) != 0 || pen.is_null() {
                return;
            }
            (a.set_pen_start_cap)(pen, LINE_CAP_ROUND);
            (a.set_pen_end_cap)(pen, LINE_CAP_ROUND);
            let has_b = (a.create_solid_fill)(argb, &mut brush) == 0 && !brush.is_null();

            let x_dot = cx - size * 0.36;
            let x1 = cx - size * 0.14;
            let x2 = cx + size * 0.42;
            let dot_d = (stroke_w * 1.3).max(1.9);

            for offset in [-0.28f32, 0.0, 0.28] {
                let y = cy + size * offset;
                if has_b {
                    (a.fill_ellipse)(g, brush, x_dot - dot_d * 0.5, y - dot_d * 0.5, dot_d, dot_d);
                }
                (a.draw_line)(g, pen, x1, y, x2, y);
            }

            if has_b {
                (a.delete_brush)(brush);
            }
            (a.delete_pen)(pen);
        })
    }

    /// Apple SF Symbols 风格侧边栏“性能监控”心电折线小图标（waveform.path.ecg）
    pub unsafe fn draw_icon_nav_activity(
        hdc: HDC,
        cx: f32,
        cy: f32,
        size: f32,
        stroke_w: f32,
        colorref: u32,
    ) -> bool {
        let argb = colorref_to_argb(0xFF, colorref);
        with_graphics(hdc, |a, g| {
            let mut pen = null_mut();
            if (a.create_pen)(argb, stroke_w, UNIT_PIXEL, &mut pen) != 0 || pen.is_null() {
                return;
            }
            (a.set_pen_join)(pen, LINE_JOIN_ROUND);
            (a.set_pen_start_cap)(pen, LINE_CAP_ROUND);
            (a.set_pen_end_cap)(pen, LINE_CAP_ROUND);

            let pts = [
                GpPointF { x: cx - size * 0.44, y: cy + size * 0.04 },
                GpPointF { x: cx - size * 0.22, y: cy + size * 0.04 },
                GpPointF { x: cx - size * 0.08, y: cy - size * 0.36 },
                GpPointF { x: cx + size * 0.10, y: cy + size * 0.34 },
                GpPointF { x: cx + size * 0.24, y: cy + size * 0.04 },
                GpPointF { x: cx + size * 0.44, y: cy + size * 0.04 },
            ];
            (a.draw_lines)(g, pen, pts.as_ptr(), pts.len() as i32);
            (a.delete_pen)(pen);
        })
    }

    /// Apple SF Symbols 风格侧边栏“网络连接”节点拓扑小图标（network）
    pub unsafe fn draw_icon_nav_network(
        hdc: HDC,
        cx: f32,
        cy: f32,
        size: f32,
        stroke_w: f32,
        colorref: u32,
    ) -> bool {
        let argb = colorref_to_argb(0xFF, colorref);
        with_graphics(hdc, |a, g| {
            let mut pen = null_mut();
            if (a.create_pen)(argb, stroke_w, UNIT_PIXEL, &mut pen) != 0 || pen.is_null() {
                return;
            }
            (a.set_pen_join)(pen, LINE_JOIN_ROUND);
            (a.set_pen_start_cap)(pen, LINE_CAP_ROUND);
            (a.set_pen_end_cap)(pen, LINE_CAP_ROUND);

            // 精致经纬地球/端口网络轮廓（外圆 + 竖向椭圆子午线 + 横向纬线）
            let d = size * 0.84;
            let r = d * 0.5;
            (a.draw_ellipse)(g, pen, cx - r, cy - r, d, d);
            let mx = d * 0.44;
            (a.draw_ellipse)(g, pen, cx - mx * 0.5, cy - r, mx, d);
            (a.draw_line)(g, pen, cx - r, cy, cx + r, cy);
            (a.delete_pen)(pen);
        })
    }

    /// Apple SF Symbols 风格侧边栏“偏好设置”齿轮小图标（gearshape）
    pub unsafe fn draw_icon_nav_settings(
        hdc: HDC,
        cx: f32,
        cy: f32,
        size: f32,
        stroke_w: f32,
        colorref: u32,
    ) -> bool {
        let argb = colorref_to_argb(0xFF, colorref);
        with_graphics(hdc, |a, g| {
            let mut pen = null_mut();
            if (a.create_pen)(argb, stroke_w, UNIT_PIXEL, &mut pen) != 0 || pen.is_null() {
                return;
            }
            (a.set_pen_join)(pen, LINE_JOIN_ROUND);
            (a.set_pen_start_cap)(pen, LINE_CAP_ROUND);
            (a.set_pen_end_cap)(pen, LINE_CAP_ROUND);

            let inner_d = size * 0.30;
            let mid_d = size * 0.60;
            (a.draw_ellipse)(
                g,
                pen,
                cx - inner_d * 0.5,
                cy - inner_d * 0.5,
                inner_d,
                inner_d,
            );
            (a.draw_ellipse)(g, pen, cx - mid_d * 0.5, cy - mid_d * 0.5, mid_d, mid_d);
            let r1 = mid_d * 0.5;
            let r2 = size * 0.44;
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let (sa, ca) = ang.sin_cos();
                (a.draw_line)(
                    g,
                    pen,
                    cx + ca * r1,
                    cy + sa * r1,
                    cx + ca * r2,
                    cy + sa * r2,
                );
            }
            (a.delete_pen)(pen);
        })
    }

    /// 进程名右侧 13px 抗锯齿绿色效率小叶子图标（EcoQoS）
    pub unsafe fn draw_icon_eco_leaf(
        hdc: HDC,
        cx: f32,
        cy: f32,
        size: f32,
        stroke_w: f32,
        colorref: u32,
    ) -> bool {
        let argb = colorref_to_argb(0xFF, colorref);
        let fill_argb = colorref_to_argb(0x28, colorref);
        with_graphics(hdc, |a, g| {
            let half = size * 0.40;
            let mut path = null_mut();
            if (a.create_path)(FILL_MODE_ALTERNATE, &mut path) == 0 && !path.is_null() {
                let x0 = cx - half;
                let y0 = cy + half * 0.85;
                let x1 = cx + half;
                let y1 = cy - half * 0.85;
                let top_pts = [
                    GpPointF { x: x0, y: y0 },
                    GpPointF { x: cx - half * 0.72, y: cy - half * 0.55 },
                    GpPointF { x: x1, y: y1 },
                    GpPointF { x: cx + half * 0.75, y: cy + half * 0.45 },
                    GpPointF { x: x0, y: y0 },
                ];
                (a.add_path_curve2)(path, top_pts.as_ptr(), top_pts.len() as i32, 0.35);
                (a.close_path_figure)(path);
                let mut fb = null_mut();
                if (a.create_solid_fill)(fill_argb, &mut fb) == 0 && !fb.is_null() {
                    (a.fill_path)(g, fb, path);
                    (a.delete_brush)(fb);
                }
                let mut pen = null_mut();
                if (a.create_pen)(argb, stroke_w, UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
                    (a.set_pen_join)(pen, LINE_JOIN_ROUND);
                    (a.set_pen_start_cap)(pen, LINE_CAP_ROUND);
                    (a.set_pen_end_cap)(pen, LINE_CAP_ROUND);
                    (a.draw_path)(g, pen, path);
                    (a.draw_line)(
                        g,
                        pen,
                        x0 - half * 0.16,
                        y0 + half * 0.16,
                        cx + half * 0.46,
                        cy - half * 0.36,
                    );
                    (a.delete_pen)(pen);
                }
                (a.delete_path)(path);
            }
        })
    }

    /// 侧边栏“隐藏到托盘”Ghost 按钮 14px 迷你托盘下收图标
    pub unsafe fn draw_icon_tray(
        hdc: HDC,
        cx: f32,
        cy: f32,
        size: f32,
        stroke_w: f32,
        colorref: u32,
    ) -> bool {
        let argb = colorref_to_argb(0xFF, colorref);
        with_graphics(hdc, |a, g| {
            let mut pen = null_mut();
            if (a.create_pen)(argb, stroke_w, UNIT_PIXEL, &mut pen) != 0 || pen.is_null() {
                return;
            }
            (a.set_pen_join)(pen, LINE_JOIN_ROUND);
            (a.set_pen_start_cap)(pen, LINE_CAP_ROUND);
            (a.set_pen_end_cap)(pen, LINE_CAP_ROUND);

            let hw = size * 0.42;
            let top_y = cy + size * 0.06;
            let bot_y = cy + size * 0.38;
            let tray_pts = [
                GpPointF { x: cx - hw, y: top_y },
                GpPointF { x: cx - hw, y: bot_y },
                GpPointF { x: cx + hw, y: bot_y },
                GpPointF { x: cx + hw, y: top_y },
            ];
            (a.draw_lines)(g, pen, tray_pts.as_ptr(), tray_pts.len() as i32);

            let arrow_top = cy - size * 0.38;
            let arrow_tip = cy + size * 0.14;
            let arm = size * 0.20;
            (a.draw_line)(g, pen, cx, arrow_top, cx, arrow_tip);
            let tip_pts = [
                GpPointF { x: cx - arm, y: arrow_tip - arm },
                GpPointF { x: cx, y: arrow_tip },
                GpPointF { x: cx + arm, y: arrow_tip - arm },
            ];
            (a.draw_lines)(g, pen, tip_pts.as_ptr(), tip_pts.len() as i32);
            (a.delete_pen)(pen);
        })
    }

    /// macOS 胶囊切换开关（用于设置页“开机自启 / 关闭最小化到托盘”）
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn draw_toggle_switch(
        hdc: HDC,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        on: bool,
        on_bg_cr: u32,
        off_bg_cr: u32,
        thumb_cr: u32,
    ) -> bool {
        if w <= 8.0 || h <= 4.0 {
            return false;
        }
        with_graphics(hdc, |a, g| {
            let track_cr = if on { on_bg_cr } else { off_bg_cr };
            let track_path = make_round_rect_path(a, x, y, w, h, h * 0.5);
            if !track_path.is_null() {
                let mut b = null_mut();
                if (a.create_solid_fill)(colorref_to_argb(0xFF, track_cr), &mut b) == 0
                    && !b.is_null()
                {
                    (a.fill_path)(g, b, track_path);
                    (a.delete_brush)(b);
                }
                (a.delete_path)(track_path);
            }
            let pad = (h * 0.13).max(1.8);
            let td = (h - pad * 2.0).max(6.0);
            let tx = if on { x + w - pad - td } else { x + pad };
            let ty = y + pad;
            let mut tb = null_mut();
            if (a.create_solid_fill)(colorref_to_argb(0xFF, thumb_cr), &mut tb) == 0
                && !tb.is_null()
            {
                (a.fill_ellipse)(g, tb, tx, ty, td, td);
                (a.delete_brush)(tb);
            }
        })
    }

    /// Apple SF Symbols 风格侧边栏主题矢量小图标（太阳 sun.max / 月牙 moon）
    pub unsafe fn draw_icon_sun_moon(
        hdc: HDC,
        cx: f32,
        cy: f32,
        size: f32,
        is_midnight: bool,
        stroke_w: f32,
        colorref: u32,
    ) -> bool {
        let argb = colorref_to_argb(0xFF, colorref);
        with_graphics(hdc, |a, g| {
            let mut pen = null_mut();
            if (a.create_pen)(argb, stroke_w, UNIT_PIXEL, &mut pen) != 0 || pen.is_null() {
                return;
            }
            (a.set_pen_join)(pen, LINE_JOIN_ROUND);
            (a.set_pen_start_cap)(pen, LINE_CAP_ROUND);
            (a.set_pen_end_cap)(pen, LINE_CAP_ROUND);

            if is_midnight {
                // 弯月符号（两段圆弧构成新月轮廓）
                let r = size * 0.37;
                let mut path = null_mut();
                if (a.create_path)(FILL_MODE_ALTERNATE, &mut path) == 0 && !path.is_null() {
                    (a.add_path_arc)(path, cx - r, cy - r, r * 2.0, r * 2.0, -70.0, 240.0);
                    let ir = r * 0.78;
                    (a.add_path_arc)(
                        path,
                        cx - ir + r * 0.42,
                        cy - ir - r * 0.16,
                        ir * 2.0,
                        ir * 2.0,
                        150.0,
                        -165.0,
                    );
                    (a.close_path_figure)(path);
                    (a.draw_path)(g, pen, path);
                    (a.delete_path)(path);
                }
            } else {
                // 太阳符号（中心圆环 + 8 条短射线）
                let cr = size * 0.19;
                (a.draw_ellipse)(g, pen, cx - cr, cy - cr, cr * 2.0, cr * 2.0);
                let r1 = size * 0.31;
                let r2 = size * 0.43;
                for i in 0..8 {
                    let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                    let (sa, ca) = ang.sin_cos();
                    (a.draw_line)(g, pen, cx + ca * r1, cy + sa * r1, cx + ca * r2, cy + sa * r2);
                }
            }
            (a.delete_pen)(pen);
        })
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_checkbox_on_graphics(
        a: &GdipApi,
        g: *mut c_void,
        x: f32,
        y: f32,
        size: f32,
        checked: bool,
        accent_cr: u32,
        border_cr: u32,
        unchecked_fill_cr: u32,
    ) {
        let radius = (size * 0.28).max(3.5);
        let path = make_round_rect_path(a, x, y, size, size, radius);
        if !path.is_null() {
            let (fill_c, stroke_c) = if checked {
                (
                    colorref_to_argb(0xFF, accent_cr),
                    colorref_to_argb(0xFF, accent_cr),
                )
            } else {
                (
                    colorref_to_argb(0xFF, unchecked_fill_cr),
                    colorref_to_argb(0xFF, border_cr),
                )
            };
            let mut b = null_mut();
            if (a.create_solid_fill)(fill_c, &mut b) == 0 && !b.is_null() {
                (a.fill_path)(g, b, path);
                (a.delete_brush)(b);
            }
            let mut p = null_mut();
            if (a.create_pen)(stroke_c, 1.15, UNIT_PIXEL, &mut p) == 0 && !p.is_null() {
                (a.draw_path)(g, p, path);
                (a.delete_pen)(p);
            }
            (a.delete_path)(path);
        }

        if checked {
            let mut cp = null_mut();
            if (a.create_pen)(
                0xFFFF_FFFF,
                (size * 0.135).clamp(1.6, 2.3),
                UNIT_PIXEL,
                &mut cp,
            ) == 0
                && !cp.is_null()
            {
                (a.set_pen_join)(cp, LINE_JOIN_ROUND);
                (a.set_pen_start_cap)(cp, LINE_CAP_ROUND);
                (a.set_pen_end_cap)(cp, LINE_CAP_ROUND);
                let pts = [
                    GpPointF {
                        x: x + size * 0.23,
                        y: y + size * 0.52,
                    },
                    GpPointF {
                        x: x + size * 0.43,
                        y: y + size * 0.72,
                    },
                    GpPointF {
                        x: x + size * 0.77,
                        y: y + size * 0.30,
                    },
                ];
                (a.draw_lines)(g, cp, pts.as_ptr(), pts.len() as i32);
                (a.delete_pen)(cp);
            }
        }
    }

    /// 抗锯齿复选框（直接绘制到目标 HDC，用于 ListView Col 0 自绘）
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn draw_checkbox(
        hdc: HDC,
        x: f32,
        y: f32,
        size: f32,
        checked: bool,
        accent_cr: u32,
        border_cr: u32,
        unchecked_fill_cr: u32,
    ) -> bool {
        with_graphics(hdc, |a, g| {
            draw_checkbox_on_graphics(
                a,
                g,
                x,
                y,
                size,
                checked,
                accent_cr,
                border_cr,
                unchecked_fill_cr,
            );
        })
    }

    /// 渲染纯 32 位 ARGB 抗锯齿复选框位图（直接写入 DIB 8-bit Alpha，零 1-bit Mask 锯齿）
    /// 返回的 HBITMAP 由调用方负责 DeleteObject；可直接传给 ImageList_Add(himl, hbm, null_mut())
    pub unsafe fn render_checkbox_argb_bitmap(
        sz: i32,
        checked: bool,
        accent_cr: u32,
        border_cr: u32,
        unchecked_fill_cr: u32,
    ) -> Option<HBITMAP> {
        let a = api()?;
        if sz <= 4 {
            return None;
        }

        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = sz;
        bmi.bmiHeader.biHeight = -sz;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits: *mut c_void = null_mut();
        let hbm = CreateDIBSection(null_mut(), &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if hbm.is_null() || bits.is_null() {
            if !hbm.is_null() {
                DeleteObject(hbm as *mut c_void);
            }
            return None;
        }
        std::ptr::write_bytes(bits as *mut u8, 0, (sz * sz * 4) as usize);

        let mut dst_bmp = null_mut();
        let ok = if (a.create_bmp_from_scan0)(
            sz,
            sz,
            sz * 4,
            PIXEL_FORMAT_32BPP_ARGB,
            bits as *mut u8,
            &mut dst_bmp,
        ) == 0
            && !dst_bmp.is_null()
        {
            let mut g = null_mut();
            let drawn = if (a.get_image_graphics)(dst_bmp, &mut g) == 0 && !g.is_null() {
                (a.set_smoothing)(g, SMOOTHING_MODE_HIGH_QUALITY);
                (a.set_pixel_offset)(g, PIXEL_OFFSET_MODE_HIGH_QUALITY);
                let pad = 1.0f32;
                let size = (sz as f32 - pad * 2.0).max(4.0);
                draw_checkbox_on_graphics(
                    a,
                    g,
                    pad,
                    pad,
                    size,
                    checked,
                    accent_cr,
                    border_cr,
                    unchecked_fill_cr,
                );
                (a.delete_graphics)(g);
                true
            } else {
                false
            };
            (a.dispose_image)(dst_bmp);
            drawn
        } else {
            false
        };

        if ok {
            Some(hbm)
        } else {
            DeleteObject(hbm as *mut c_void);
            None
        }
    }

    /// Swift Charts 风格抗锯齿平滑曲线 + 顶部 25% 透明向底部 0% 透明垂直线性渐变填充
    pub unsafe fn draw_swift_area_chart(
        hdc: HDC,
        clip_rect: GpRectF,
        pts: &[GpPointF],
        baseline_y: f32,
        theme_colorref: u32,
        stroke_width: f32,
    ) -> bool {
        if pts.len() < 2 {
            return false;
        }
        with_graphics(hdc, |a, g| {
            (a.set_clip_rect)(
                g,
                clip_rect.x,
                clip_rect.y,
                clip_rect.width,
                clip_rect.height,
                COMBINE_MODE_REPLACE,
            );

            let tension = 0.22f32;
            let lightweight = crate::theme::is_lightweight_ui();

            if !lightweight {
                // 1. 构造闭合曲线面积路径并应用 25% -> 0% 垂直线性渐变填充
                let mut path = null_mut();
                if (a.create_path)(FILL_MODE_ALTERNATE, &mut path) == 0 && !path.is_null() {
                    (a.add_path_line)(path, pts[0].x, baseline_y, pts[0].x, pts[0].y);
                    (a.add_path_curve2)(path, pts.as_ptr(), pts.len() as i32, tension);
                    let last = pts[pts.len() - 1];
                    (a.add_path_line)(path, last.x, last.y, last.x, baseline_y);
                    (a.close_path_figure)(path);

                    let grad_rc = GpRectF {
                        x: clip_rect.x,
                        y: clip_rect.y,
                        width: clip_rect.width.max(1.0),
                        height: (baseline_y - clip_rect.y).max(2.0),
                    };
                    let c_top = colorref_to_argb(0x40, theme_colorref); // 25% 透明度
                    let c_bot = colorref_to_argb(0x00, theme_colorref); // 0% 完全透明
                    let mut grad_b = null_mut();
                    if (a.create_line_brush)(
                        &grad_rc,
                        c_top,
                        c_bot,
                        LINEAR_GRADIENT_VERTICAL,
                        WRAP_MODE_TILE_FLIP_XY,
                        &mut grad_b,
                    ) == 0
                        && !grad_b.is_null()
                    {
                        (a.fill_path)(g, grad_b, path);
                        (a.delete_brush)(grad_b);
                    }
                    (a.delete_path)(path);
                }
            }

            // 2. 顶部抗锯齿曲线 / 轻量化纯色折线描边
            let line_argb = colorref_to_argb(0xFF, theme_colorref);
            let mut pen = null_mut();
            if (a.create_pen)(line_argb, stroke_width, UNIT_PIXEL, &mut pen) == 0 && !pen.is_null()
            {
                (a.set_pen_join)(pen, LINE_JOIN_ROUND);
                (a.set_pen_start_cap)(pen, LINE_CAP_ROUND);
                (a.set_pen_end_cap)(pen, LINE_CAP_ROUND);
                if lightweight {
                    (a.draw_lines)(g, pen, pts.as_ptr(), pts.len() as i32);
                } else {
                    (a.draw_curve2)(g, pen, pts.as_ptr(), pts.len() as i32, tension);
                }
                (a.delete_pen)(pen);
            }

            (a.reset_clip)(g);
        })
    }

    /// 将高分辨率 HICON 通过 GDI+ InterpolationModeHighQualityBicubic (7) 重采样为 32 位 ARGB HBITMAP（零锯齿）
    /// 优先通过 GetIconInfo + GetDIBits 直取 32bpp 原始 Alpha 像素（彻底规避 GdipCreateBitmapFromHICON 丢失半透明边缘的已知缺陷）
    /// 返回的 HBITMAP 由调用方负责 DeleteObject；可直接传给 ImageList_Add(himl, hbm, null_mut())
    pub unsafe fn resample_hicon_to_argb_bitmap(
        hicon: HICON,
        icon_sz: i32,
        row_h: i32,
    ) -> Option<HBITMAP> {
        let a = api()?;
        if hicon.is_null() || icon_sz <= 0 || row_h <= 0 {
            return None;
        }

        // 若源 HICON 为现代 32bpp ARGB 图标，直接读取像素保持完整 8-bit 透明通道；旧式掩码图标回退 GdipCreateBitmapFromHICON
        let mut src_pixels_owner: Vec<u8> = Vec::new();
        let mut src_bmp: *mut c_void = null_mut();

        let mut ii: ICONINFO = std::mem::zeroed();
        if GetIconInfo(hicon, &mut ii) != 0 {
            if !ii.hbmColor.is_null() {
                let mut bm: BITMAP = std::mem::zeroed();
                if GetObjectW(
                    ii.hbmColor as *mut c_void,
                    size_of::<BITMAP>() as i32,
                    &mut bm as *mut BITMAP as *mut c_void,
                ) != 0
                    && bm.bmBitsPixel == 32
                    && bm.bmWidth > 0
                    && bm.bmHeight > 0
                {
                    let sw = bm.bmWidth;
                    let sh = bm.bmHeight;
                    let mut src_bmi: BITMAPINFO = std::mem::zeroed();
                    src_bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                    src_bmi.bmiHeader.biWidth = sw;
                    src_bmi.bmiHeader.biHeight = -sh;
                    src_bmi.bmiHeader.biPlanes = 1;
                    src_bmi.bmiHeader.biBitCount = 32;
                    src_bmi.bmiHeader.biCompression = BI_RGB;

                    let mut pixels = vec![0u8; (sw * sh * 4) as usize];
                    let screen_dc = GetDC(null_mut());
                    let got = if !screen_dc.is_null() {
                        let lines = GetDIBits(
                            screen_dc,
                            ii.hbmColor,
                            0,
                            sh as u32,
                            pixels.as_mut_ptr() as *mut c_void,
                            &mut src_bmi,
                            DIB_RGB_COLORS,
                        );
                        ReleaseDC(null_mut(), screen_dc);
                        lines > 0
                    } else {
                        false
                    };
                    if got && pixels.chunks_exact(4).any(|px| px[3] != 0) {
                        src_pixels_owner = pixels;
                        let mut bmp = null_mut();
                        if (a.create_bmp_from_scan0)(
                            sw,
                            sh,
                            sw * 4,
                            PIXEL_FORMAT_32BPP_ARGB,
                            src_pixels_owner.as_mut_ptr(),
                            &mut bmp,
                        ) == 0
                            && !bmp.is_null()
                        {
                            src_bmp = bmp;
                        }
                    }
                }
                DeleteObject(ii.hbmColor as *mut c_void);
            }
            if !ii.hbmMask.is_null() {
                DeleteObject(ii.hbmMask as *mut c_void);
            }
        }

        if src_bmp.is_null()
            && ((a.create_bmp_from_hicon)(hicon, &mut src_bmp) != 0 || src_bmp.is_null())
        {
            return None;
        }

        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = icon_sz;
        bmi.bmiHeader.biHeight = -row_h; // top-down DIB
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits: *mut c_void = null_mut();
        let hbm = CreateDIBSection(null_mut(), &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if hbm.is_null() || bits.is_null() {
            if !hbm.is_null() {
                DeleteObject(hbm as *mut c_void);
            }
            (a.dispose_image)(src_bmp);
            drop(src_pixels_owner);
            return None;
        }
        std::ptr::write_bytes(bits as *mut u8, 0, (icon_sz * row_h * 4) as usize);

        let mut dst_bmp = null_mut();
        let ok = if (a.create_bmp_from_scan0)(
            icon_sz,
            row_h,
            icon_sz * 4,
            PIXEL_FORMAT_32BPP_ARGB,
            bits as *mut u8,
            &mut dst_bmp,
        ) == 0
            && !dst_bmp.is_null()
        {
            let mut g = null_mut();
            let drawn = if (a.get_image_graphics)(dst_bmp, &mut g) == 0 && !g.is_null() {
                (a.set_smoothing)(g, SMOOTHING_MODE_HIGH_QUALITY);
                (a.set_pixel_offset)(g, PIXEL_OFFSET_MODE_HIGH_QUALITY);
                (a.set_interpolation)(g, INTERPOLATION_MODE_HIGH_QUALITY_BICUBIC);
                let dy = (row_h - icon_sz) / 2;
                let res = (a.draw_image_rect_i)(g, src_bmp, 0, dy, icon_sz, icon_sz) == 0;
                (a.delete_graphics)(g);
                res
            } else {
                false
            };
            (a.dispose_image)(dst_bmp);
            drawn
        } else {
            false
        };

        (a.dispose_image)(src_bmp);
        drop(src_pixels_owner);

        if ok {
            Some(hbm)
        } else {
            DeleteObject(hbm as *mut c_void);
            None
        }
    }
}
