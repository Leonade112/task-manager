use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::{size_of, transmute};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::ptr::null_mut;
use std::sync::OnceLock;

use windows_sys::core::{s, w, PCSTR};
use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

use crate::i18n::Lang;
use crate::process::ProcessInfo;
use crate::tags::{is_core_protected, TAG_SYSTEM};

const AF_INET: u32 = 2;
const AF_INET6: u32 = 23;
const TCP_TABLE_OWNER_PID_ALL: u32 = 5;
const UDP_TABLE_OWNER_PID: u32 = 1;
const MIB_TCP_STATE_LISTEN: u32 = 2;
const MIB_TCP_STATE_ESTAB: u32 = 5;

#[repr(C)]
#[derive(Clone, Copy)]
struct MibTcpRowOwnerPid {
    dw_state: u32,
    dw_local_addr: u32,
    dw_local_port: u32,
    dw_remote_addr: u32,
    dw_remote_port: u32,
    dw_owning_pid: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MibTcp6RowOwnerPid {
    uc_local_addr: [u8; 16],
    dw_local_scope_id: u32,
    dw_local_port: u32,
    uc_remote_addr: [u8; 16],
    dw_remote_scope_id: u32,
    dw_remote_port: u32,
    dw_state: u32,
    dw_owning_pid: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MibUdpRowOwnerPid {
    dw_local_addr: u32,
    dw_local_port: u32,
    dw_owning_pid: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MibUdp6RowOwnerPid {
    uc_local_addr: [u8; 16],
    dw_local_scope_id: u32,
    dw_local_port: u32,
    dw_owning_pid: u32,
}

type GetExtendedTcpTableFn =
    unsafe extern "system" fn(*mut c_void, *mut u32, i32, u32, u32, u32) -> u32;
type GetExtendedUdpTableFn =
    unsafe extern "system" fn(*mut c_void, *mut u32, i32, u32, u32, u32) -> u32;

struct IpHlpApi {
    get_tcp: GetExtendedTcpTableFn,
    get_udp: GetExtendedUdpTableFn,
}

static IPHLPAPI: OnceLock<Option<IpHlpApi>> = OnceLock::new();

fn api() -> Option<&'static IpHlpApi> {
    IPHLPAPI
        .get_or_init(|| unsafe {
            let hmod =
                LoadLibraryExW(w!("iphlpapi.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if hmod.is_null() {
                return None;
            }
            let get = |name: PCSTR| GetProcAddress(hmod, name).map(|f| f as *const c_void);
            Some(IpHlpApi {
                get_tcp: transmute(get(s!("GetExtendedTcpTable"))?),
                get_udp: transmute(get(s!("GetExtendedUdpTable"))?),
            })
        })
        .as_ref()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConnProtocol {
    Tcp4,
    Tcp6,
    Udp4,
    Udp6,
}

impl ConnProtocol {
    #[inline]
    pub fn label(self) -> &'static str {
        match self {
            Self::Tcp4 => "TCP",
            Self::Tcp6 => "TCPv6",
            Self::Udp4 => "UDP",
            Self::Udp6 => "UDPv6",
        }
    }

    #[inline]
    pub fn is_tcp(self) -> bool {
        matches!(self, Self::Tcp4 | Self::Tcp6)
    }

    #[inline]
    pub fn is_udp(self) -> bool {
        matches!(self, Self::Udp4 | Self::Udp6)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConnState {
    Listen,
    Established,
    Wait,
    UdpBound,
}

impl ConnState {
    #[inline]
    pub fn label(self, lang: Lang) -> &'static str {
        let s = lang.strings();
        match self {
            Self::Listen => s.conn_state_listen,
            Self::Established => s.conn_state_established,
            Self::Wait => s.conn_state_wait,
            Self::UdpBound => s.conn_state_udp,
        }
    }

    /// 对应 ThemePalette.dot_colors 索引：0=绿(监听), 1=琥珀(等待), 2=蓝(已建立), 3=灰(UDP)
    #[inline]
    pub fn dot_index(self) -> usize {
        match self {
            Self::Listen => 0,
            Self::Wait => 1,
            Self::Established => 2,
            Self::UdpBound => 3,
        }
    }
}

/// 稳定行标识（用于定时刷新后自动恢复勾选与高亮行）
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ConnKey {
    pub proto: ConnProtocol,
    pub pid: u32,
    pub local_addr: String,
    pub remote_addr: String,
}

#[derive(Clone, Debug)]
pub struct ConnectionEntry {
    pub protocol: ConnProtocol,
    pub state: ConnState,
    pub tcp_state_raw: u32,
    pub local_addr: String,
    pub remote_addr: String,
    pub local_port: u16,
    pub remote_port: u16,
    pub pid: u32,
    pub proc_name: String,
    pub image_path: String,
    pub cpu_percent: f32,
    pub working_set_mb: f64,
    pub disk_bytes_per_sec: f64,
    pub is_protected: bool,
    pub is_system: bool,
    pub is_restricted: bool,
}

impl ConnectionEntry {
    #[inline]
    pub fn key(&self) -> ConnKey {
        ConnKey {
            proto: self.protocol,
            pid: self.pid,
            local_addr: self.local_addr.clone(),
            remote_addr: self.remote_addr.clone(),
        }
    }

    pub fn raw_state_name(&self) -> &'static str {
        if self.protocol.is_udp() {
            return "UDP";
        }
        match self.tcp_state_raw {
            1 => "CLOSED",
            2 => "LISTEN",
            3 => "SYN_SENT",
            4 => "SYN_RCVD",
            5 => "ESTABLISHED",
            6 => "FIN_WAIT1",
            7 => "FIN_WAIT2",
            8 => "CLOSE_WAIT",
            9 => "CLOSING",
            10 => "LAST_ACK",
            11 => "TIME_WAIT",
            12 => "DELETE_TCB",
            _ => "OTHER",
        }
    }
}

/// 轻量未关联进程表的原始套接字快照（供后台线程采集，零锁开销）
#[derive(Clone, Debug)]
pub struct RawConnection {
    pub protocol: ConnProtocol,
    pub state: ConnState,
    pub tcp_state_raw: u32,
    pub local_addr: String,
    pub remote_addr: String,
    pub local_port: u16,
    pub remote_port: u16,
    pub pid: u32,
}

/// 动态调用 `iphlpapi.dll` 采集全量 TCP/UDP (IPv4 & IPv6) 连接与监听端口
pub fn collect_raw_connections() -> Vec<RawConnection> {
    let Some(a) = api() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(256);
    let mut buf = vec![0u8; 64 * 1024];

    // 1. TCP IPv4
    if query_table(&mut buf, |ptr, sz| unsafe {
        (a.get_tcp)(ptr, sz, 0, AF_INET, TCP_TABLE_OWNER_PID_ALL, 0)
    }) {
        for row in read_rows::<MibTcpRowOwnerPid>(&buf) {
            let local_port = net_port_to_host(row.dw_local_port);
            let state = map_tcp_state(row.dw_state);
            let remote_port = if row.dw_state == MIB_TCP_STATE_LISTEN {
                0
            } else {
                net_port_to_host(row.dw_remote_port)
            };
            let local_ip = Ipv4Addr::from(row.dw_local_addr.to_ne_bytes());
            let remote_ip = Ipv4Addr::from(row.dw_remote_addr.to_ne_bytes());
            out.push(RawConnection {
                protocol: ConnProtocol::Tcp4,
                state,
                tcp_state_raw: row.dw_state,
                local_addr: format!("{local_ip}:{local_port}"),
                remote_addr: if row.dw_state == MIB_TCP_STATE_LISTEN
                    || (row.dw_remote_addr == 0 && remote_port == 0)
                {
                    "*:*".to_owned()
                } else {
                    format!("{remote_ip}:{remote_port}")
                },
                local_port,
                remote_port,
                pid: row.dw_owning_pid,
            });
        }
    }

    // 2. TCP IPv6
    if query_table(&mut buf, |ptr, sz| unsafe {
        (a.get_tcp)(ptr, sz, 0, AF_INET6, TCP_TABLE_OWNER_PID_ALL, 0)
    }) {
        for row in read_rows::<MibTcp6RowOwnerPid>(&buf) {
            let local_port = net_port_to_host(row.dw_local_port);
            let state = map_tcp_state(row.dw_state);
            let remote_port = if row.dw_state == MIB_TCP_STATE_LISTEN {
                0
            } else {
                net_port_to_host(row.dw_remote_port)
            };
            let local_ip = Ipv6Addr::from(row.uc_local_addr);
            let remote_ip = Ipv6Addr::from(row.uc_remote_addr);
            out.push(RawConnection {
                protocol: ConnProtocol::Tcp6,
                state,
                tcp_state_raw: row.dw_state,
                local_addr: format!("[{local_ip}]:{local_port}"),
                remote_addr: if row.dw_state == MIB_TCP_STATE_LISTEN
                    || (remote_ip.is_unspecified() && remote_port == 0)
                {
                    "*:*".to_owned()
                } else {
                    format!("[{remote_ip}]:{remote_port}")
                },
                local_port,
                remote_port,
                pid: row.dw_owning_pid,
            });
        }
    }

    // 3. UDP IPv4
    if query_table(&mut buf, |ptr, sz| unsafe {
        (a.get_udp)(ptr, sz, 0, AF_INET, UDP_TABLE_OWNER_PID, 0)
    }) {
        for row in read_rows::<MibUdpRowOwnerPid>(&buf) {
            let local_port = net_port_to_host(row.dw_local_port);
            let local_ip = Ipv4Addr::from(row.dw_local_addr.to_ne_bytes());
            out.push(RawConnection {
                protocol: ConnProtocol::Udp4,
                state: ConnState::UdpBound,
                tcp_state_raw: 0,
                local_addr: format!("{local_ip}:{local_port}"),
                remote_addr: "*:*".to_owned(),
                local_port,
                remote_port: 0,
                pid: row.dw_owning_pid,
            });
        }
    }

    // 4. UDP IPv6
    if query_table(&mut buf, |ptr, sz| unsafe {
        (a.get_udp)(ptr, sz, 0, AF_INET6, UDP_TABLE_OWNER_PID, 0)
    }) {
        for row in read_rows::<MibUdp6RowOwnerPid>(&buf) {
            let local_port = net_port_to_host(row.dw_local_port);
            let local_ip = Ipv6Addr::from(row.uc_local_addr);
            out.push(RawConnection {
                protocol: ConnProtocol::Udp6,
                state: ConnState::UdpBound,
                tcp_state_raw: 0,
                local_addr: format!("[{local_ip}]:{local_port}"),
                remote_addr: "*:*".to_owned(),
                local_port,
                remote_port: 0,
                pid: row.dw_owning_pid,
            });
        }
    }

    out
}

/// 将原始连接表关联到已采集的进程快照（附带图标索引所需路径、CPU/内存占用与核心保护红线）
pub fn enrich_connections(raw: Vec<RawConnection>, processes: &[ProcessInfo]) -> Vec<ConnectionEntry> {
    let mut pid_map: HashMap<u32, usize> = HashMap::with_capacity(processes.len());
    for (idx, p) in processes.iter().enumerate() {
        pid_map.insert(p.pid, idx);
    }

    let mut out = Vec::with_capacity(raw.len());
    for r in raw {
        if let Some(&idx) = pid_map.get(&r.pid) {
            let p = &processes[idx];
            let sys = r.pid <= 4
                || (p.tags & TAG_SYSTEM) != 0
                || p.name.eq_ignore_ascii_case("svchost.exe")
                || p.name.eq_ignore_ascii_case("services.exe")
                || p.name.eq_ignore_ascii_case("lsass.exe");
            let restricted =
                r.pid > 4 && p.is_protected_ppl && p.image_path.is_empty() && p.working_set_bytes == 0;
            out.push(ConnectionEntry {
                protocol: r.protocol,
                state: r.state,
                tcp_state_raw: r.tcp_state_raw,
                local_addr: r.local_addr,
                remote_addr: r.remote_addr,
                local_port: r.local_port,
                remote_port: r.remote_port,
                pid: r.pid,
                proc_name: p.name.clone(),
                image_path: p.image_path.clone(),
                cpu_percent: p.cpu_percent,
                working_set_mb: p.working_set_mb,
                disk_bytes_per_sec: p.disk_bytes_per_sec,
                is_protected: is_core_protected(p.tags) || r.pid == std::process::id(),
                is_system: sys,
                is_restricted: restricted,
            });
        } else {
            let (fallback_name, protected, sys, restricted) = match r.pid {
                0 => ("System Idle".to_owned(), true, true, false),
                4 => ("System".to_owned(), true, true, false),
                pid => (format!("PID {pid}"), false, false, true),
            };
            out.push(ConnectionEntry {
                protocol: r.protocol,
                state: r.state,
                tcp_state_raw: r.tcp_state_raw,
                local_addr: r.local_addr,
                remote_addr: r.remote_addr,
                local_port: r.local_port,
                remote_port: r.remote_port,
                pid: r.pid,
                proc_name: fallback_name,
                image_path: String::new(),
                cpu_percent: 0.0,
                working_set_mb: 0.0,
                disk_bytes_per_sec: 0.0,
                is_protected: protected,
                is_system: sys,
                is_restricted: restricted,
            });
        }
    }
    out
}

#[inline]
fn net_port_to_host(raw: u32) -> u16 {
    u16::from_be((raw & 0xFFFF) as u16)
}

#[inline]
fn map_tcp_state(st: u32) -> ConnState {
    match st {
        MIB_TCP_STATE_LISTEN => ConnState::Listen,
        MIB_TCP_STATE_ESTAB => ConnState::Established,
        _ => ConnState::Wait,
    }
}

fn query_table<F>(buf: &mut Vec<u8>, mut call: F) -> bool
where
    F: FnMut(*mut c_void, *mut u32) -> u32,
{
    for _ in 0..4 {
        let mut sz = buf.len() as u32;
        let ret = call(buf.as_mut_ptr() as *mut c_void, &mut sz);
        if ret == NO_ERROR {
            return true;
        }
        if ret == ERROR_INSUFFICIENT_BUFFER && sz > 0 && sz <= 16 * 1024 * 1024 {
            let target = (sz as usize) + 4096;
            if buf.len() < target {
                buf.resize(target, 0);
            }
            continue;
        }
        return false;
    }
    false
}

fn read_rows<T: Copy>(buf: &[u8]) -> &[T] {
    if buf.len() < size_of::<u32>() {
        return &[];
    }
    let count = u32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
    let header = size_of::<u32>();
    let row_sz = size_of::<T>();
    let avail_rows = buf.len().saturating_sub(header) / row_sz;
    let safe_count = count.min(avail_rows);
    if safe_count == 0 {
        return &[];
    }
    unsafe {
        std::slice::from_raw_parts(buf.as_ptr().add(header) as *const T, safe_count)
    }
}
