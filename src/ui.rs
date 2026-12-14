use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::c_void;
use std::mem::{size_of, transmute};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};

use windows_sys::core::w;
use windows_sys::Win32::Foundation::{
    FALSE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, TRUE, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateBitmap, CreateCompatibleBitmap, CreateCompatibleDC,
    CreateDIBSection, CreateFontW, CreatePen, CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW,
    EndPaint, ExtTextOutW, FillRect, GetDC, GetTextExtentPoint32W, GetTextFaceW, InvalidateRect,
    LineTo, MoveToEx, PatBlt, Polyline, ReleaseDC, RoundRect, ScreenToClient, SelectObject,
    SetBkColor, SetBkMode, SetTextColor, UpdateWindow, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS,
    DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER,
    ETO_OPAQUE, FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD, HBRUSH, HDC, HFONT, HPEN,
    OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT, WHITENESS,
};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    ImageList_Add, ImageList_Create, ImageList_Destroy, ImageList_Draw, InitCommonControlsEx,
    CDDS_ITEMPREPAINT, CDDS_POSTPAINT, CDDS_PREPAINT, CDDS_SUBITEM, CDRF_DODEFAULT,
    CDRF_NOTIFYITEMDRAW, CDRF_NOTIFYPOSTPAINT, CDRF_NOTIFYSUBITEMDRAW, CDRF_SKIPDEFAULT,
    DRAWITEMSTRUCT, EM_SETCUEBANNER, EM_SETMARGINS, HDI_WIDTH, HDN_ENDTRACKW, HDN_ITEMCHANGEDW,
    HDN_ITEMCHANGINGW,
    HDN_TRACKW, HIMAGELIST, ICC_BAR_CLASSES, ICC_LISTVIEW_CLASSES, ICC_STANDARD_CLASSES,
    ILC_COLOR32, ILC_MASK, ILD_TRANSPARENT, INITCOMMONCONTROLSEX, LVCFMT_LEFT, LVCFMT_RIGHT,
    LVCF_FMT, LVCF_SUBITEM, LVCF_TEXT, LVCF_WIDTH, LVCOLUMNW, LVHITTESTINFO, LVIF_IMAGE,
    LVIF_PARAM, LVIF_TEXT, LVIR_BOUNDS, LVIR_ICON, LVIR_LABEL, LVIS_FOCUSED, LVIS_SELECTED,
    LVIS_STATEIMAGEMASK, LVITEMW, LVM_DELETEITEM, LVM_ENSUREVISIBLE, LVM_GETCOLUMNWIDTH,
    LVM_GETCOUNTPERPAGE, LVM_GETHEADER, LVM_GETITEMRECT, LVM_GETSUBITEMRECT, LVM_GETTOPINDEX,
    LVM_HITTEST, LVM_INSERTCOLUMNW, LVM_INSERTITEMW, LVM_SCROLL, LVM_SETBKCOLOR,
    LVM_SETCOLUMNWIDTH, LVM_SETEXTENDEDLISTVIEWSTYLE, LVM_SETIMAGELIST, LVM_SETITEMSTATE,
    LVM_SETITEMTEXTW, LVM_SETITEMW, LVM_SETTEXTBKCOLOR, LVM_SETTEXTCOLOR, LVN_COLUMNCLICK,
    LVN_ITEMCHANGED, LVSIL_SMALL, LVSIL_STATE, LVS_EX_CHECKBOXES, LVS_EX_DOUBLEBUFFER,
    LVS_EX_FULLROWSELECT, LVS_EX_LABELTIP, LVS_REPORT, LVS_SHAREIMAGELISTS, LVS_SHOWSELALWAYS,
    NMCUSTOMDRAW, NMHDR, NMHEADERW, NMITEMACTIVATE, NMLISTVIEW, NMLVCUSTOMDRAW, NM_CUSTOMDRAW,
    NM_DBLCLK, ODS_SELECTED, TOOLTIPS_CLASSW, TTDT_INITIAL, TTF_IDISHWND, TTF_SUBCLASS,
    TTM_ADDTOOLW, TTM_SETDELAYTIME, TTM_UPDATETIPTEXTW, TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW,
    WC_LISTVIEWW, WM_MOUSELEAVE,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_CONTROL, VK_ESCAPE, VK_F5, VK_LEFT, VK_RIGHT, VK_SHIFT, VK_SPACE,
};
use windows_sys::Win32::UI::Shell::{
    SHGetFileInfoW, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
    SHGFI_USEFILEATTRIBUTES,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, BeginDeferWindowPos, CallWindowProcW, CreateIconIndirect, CreatePopupMenu,
    CreateWindowExW, DefWindowProcW, DeferWindowPos, DestroyIcon, DestroyMenu, DestroyWindow,
    DispatchMessageW, DrawIconEx, EndDeferWindowPos, GetClientRect, GetCursorPos, GetDlgCtrlID,
    GetMessageW, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, IsWindowVisible, KillTimer, LoadCursorW, MessageBoxW, PostMessageW,
    PostQuitMessage, RegisterClassExW, SendMessageW, SetCursor, SetForegroundWindow, SetTimer,
    SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, TrackPopupMenuEx,
    TranslateMessage, BN_CLICKED, BS_OWNERDRAW, CREATESTRUCTW, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW,
    CW_USEDEFAULT, DI_MASK, DI_NORMAL, EC_RIGHTMARGIN, EN_CHANGE, ES_AUTOHSCROLL,
    GWLP_USERDATA, GWLP_WNDPROC, HICON, HMENU, HWND_TOP, ICONINFO, IDC_ARROW, IDC_HAND, IDYES,
    MB_DEFBUTTON2, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_YESNO, MF_CHECKED,
    MF_GRAYED, MF_SEPARATOR, MF_STRING, MINMAXINFO, MSG, SM_CXVSCROLL, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_RESTORE, SW_SHOW, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_CAPTURECHANGED, WM_COMMAND,
    WM_CONTEXTMENU, WM_CREATE, WM_CTLCOLOREDIT, WM_DESTROY, WM_DPICHANGED, WM_DRAWITEM,
    WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_NCDESTROY, WM_NOTIFY, WM_NULL, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR,
    WM_SETFONT, WM_SETREDRAW, WM_SIZE, WM_TIMER, WNDCLASSEXW, WNDPROC, WS_CHILD, WS_CLIPCHILDREN,
    WS_CLIPSIBLINGS, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_TABSTOP, WS_VISIBLE,
};

use crate::actions::{collect_process_tree_targets, execute_batch, BatchAction};
use crate::pawnio::{format_pawnio_setup_guide, preferred_module_directory};
use crate::perf_ui::{
    cpu_load_level, gpu_load_level, load_level_surface, mem_load_level, thermal_pill_colors,
    thermal_text_color, LoadLevel, PerfCardAction, PerfHistoryPoint, PerfPageRenderer,
    PerfPaintCtx, HISTORY_CAP,
};
use crate::process::{CollectResult, ProcessCollector, ProcessInfo, ProcessKey, SystemPerfStats};
use crate::startup::{disable_startup_entry, AutoEcoRules};
use crate::tags::{
    is_core_protected, resolve_group_conclusion, resolve_process_conclusion, rgb, StatusConclusion,
    STATUS_DOT_COLORS, TAG_APP, TAG_APP_CHILD, TAG_AUTO_RULE, TAG_BG_LEECH, TAG_BROWSER_ANY,
    TAG_BROWSER_DORMANT_TAB, TAG_BROWSER_ENGINE, TAG_BROWSER_MAIN, TAG_ECO_QOS, TAG_HIGH_MEMORY,
    TAG_ON_DEMAND_STOP, TAG_PURE_BACKGROUND, TAG_RECOMMEND_CLEAN, TAG_SAFE_DISABLE, TAG_SAFE_KILL,
    TAG_STARTUP, TAG_SYSTEM,
};
use crate::win_api::gdiplus::{
    colorref_to_argb, draw_checkbox, draw_elevated_card, draw_icon_file_lock, draw_icon_help,
    draw_icon_nav_activity, draw_icon_nav_list, draw_icon_pause_play, draw_icon_refresh,
    draw_round_rect, draw_round_rect_cached, draw_search_clear_button, draw_search_magnifier,
    draw_segment_thumb, fill_circle_cached, render_checkbox_argb_bitmap,
    resample_hicon_to_argb_bitmap, GpBrush, GpPen,
};
use crate::win_api::{
    copy_text_to_clipboard, enable_light_title_bar, extract_hires_exe_icon, find_file_lockers,
    open_directory_in_explorer, pick_file_dialog, set_window_theme, to_wide, trim_self_working_set,
};

// ===== Apple Swift / macOS 三级纵深浅色配色体系（COLORREF） =====
const COL_BG: u32 = rgb(0xEC, 0xEF, 0xF4); // Level 1：沉稳苹果冷灰蓝画布 #ECEFF4
const COL_SIDEBAR_BG: u32 = rgb(0xEC, 0xEF, 0xF4); // 侧边栏统一冷灰蓝 #ECEFF4
const COL_CARD: u32 = rgb(0xFF, 0xFF, 0xFF); // Level 2：微投影悬浮纯白卡片 #FFFFFF
const COL_HEADER_BG: u32 = rgb(0xF8, 0xFA, 0xFC); // 列表表头微灰白 #F8FAFC
const COL_HEADER_TEXT: u32 = rgb(0x4B, 0x55, 0x63); // 表头清晰柔灰 #4B5563
const COL_BORDER: u32 = rgb(0xE2, 0xE8, 0xF0); // 1px 细腻冷灰描边 #E2E8F0
const COL_ROW_LINE: u32 = rgb(0xF1, 0xF5, 0xF9); // 极柔和行分隔线
const COL_ROW_HOVER: u32 = rgb(0xF7, 0xFA, 0xFD); // 悬停柔和微灰蓝
const COL_ROW_SEL: u32 = rgb(0xEA, 0xF3, 0xFF); // Apple 浅蓝选中 #EAF3FF
const COL_SEARCH_BG: u32 = rgb(0xE4, 0xE7, 0xED); // macOS 圆角搜索栏冷灰填充 #E4E7ED
const COL_SEARCH_CLEAR_BG: u32 = rgb(0xD1, 0xD5, 0xDB); // 搜索一键清空按钮常态浅灰圆底 #D1D5DB
const COL_SEARCH_CLEAR_HOVER: u32 = rgb(0x9C, 0xA3, 0xAF); // 清空按钮悬停深灰 #9CA3AF
const COL_SEARCH_CLEAR_PRESS: u32 = rgb(0x6B, 0x72, 0x80); // 清空按钮按下 #6B7280
const COL_SEG_TRACK: u32 = rgb(0xE4, 0xE7, 0xED); // Apple 连体分段控制器灰槽 #E4E7ED

const COL_TEXT_PRIMARY: u32 = rgb(0x11, 0x18, 0x27); // 清晰深黑主焦点（进程名/标题）#111827
const COL_TEXT_NUM: u32 = rgb(0x33, 0x41, 0x55);
const COL_TEXT_DESC: u32 = rgb(0x47, 0x55, 0x69);
const COL_TEXT_DIAG: u32 = rgb(0x6B, 0x72, 0x80); // 诊断说明柔和次要灰 #6B7280
const COL_TEXT_MUTED: u32 = rgb(0x7C, 0x87, 0x99); // 冷灰次要文字
const COL_TEXT_PROTECTED: u32 = rgb(0x94, 0xA3, 0xB8);
const COL_TEXT_ECO: u32 = rgb(0x0F, 0x76, 0x6E); // 深青文字版
const COL_NUM_WARN: u32 = rgb(0xD9, 0x77, 0x06); // 高对比暖琥珀 #D97706（不加粗仅色彩区分）
const COL_NUM_HIGH: u32 = rgb(0xDC, 0x26, 0x26); // 清晰警示红 #DC2626（不加粗仅色彩区分）

// Apple System 交互按钮色（全场克制仅保留 1 枚主视觉蓝按钮）
const COL_BLUE: u32 = rgb(0x00, 0x7A, 0xFF); // Apple Blue #007AFF
const COL_BLUE_HOVER: u32 = rgb(0x00, 0x62, 0xCC);
const COL_BLUE_PRESS: u32 = rgb(0x00, 0x51, 0xA8);
const COL_BLUE_TINT_BG: u32 = rgb(0xE5, 0xF0, 0xFF); // 侧边栏/切换态浅蓝药丸
const COL_BLUE_TINT_BD: u32 = rgb(0xBF, 0xDB, 0xFE);

// 效率模式：精致柔和浅青底 + 深青文字（避免与主蓝按钮视觉打架）
const COL_TEAL_BG: u32 = rgb(0xE6, 0xF7, 0xF4);
const COL_TEAL_HOVER_BG: u32 = rgb(0xD2, 0xF2, 0xEC);
const COL_TEAL_PRESS_BG: u32 = rgb(0xBA, 0xEB, 0xE2);
const COL_TEAL_BD: u32 = rgb(0x99, 0xE2, 0xD8);
const COL_TEAL_FG: u32 = rgb(0x0F, 0x76, 0x6E);

// 高危操作：柔和浅红胶囊（#FFF1F2 底 + #E11D48 字）
const COL_DANGER_BG: u32 = rgb(0xFF, 0xF1, 0xF2);
const COL_DANGER_BORDER: u32 = rgb(0xFE, 0xCD, 0xD3);
const COL_DANGER_TEXT: u32 = rgb(0xE1, 0x1D, 0x48);
const COL_DANGER_SOLID: u32 = rgb(0xE1, 0x1D, 0x48);
const COL_DANGER_PRESS: u32 = rgb(0xBE, 0x12, 0x3C);

// 操作坞禁用低对比度灰态（未选中任何进程时呈现）
const COL_DIS_BG: u32 = rgb(0xF3, 0xF5, 0xF8);
const COL_DIS_BORDER: u32 = rgb(0xE5, 0xE9, 0xF0);
const COL_DIS_TEXT: u32 = rgb(0xA0, 0xAA, 0xB8);

// 左侧辅助浅灰微胶囊按钮（全选 / 清空）
const COL_DOCK_PILL_BG: u32 = rgb(0xF1, 0xF5, 0xF9);
const COL_DOCK_PILL_HOVER: u32 = rgb(0xE2, 0xE8, 0xF0);
const COL_DOCK_PILL_PRESS: u32 = rgb(0xD6, 0xDF, 0xEA);

const COL_BTN_BORDER: u32 = rgb(0xD5, 0xDC, 0xE6);
const COL_BTN_HOVER_BG: u32 = rgb(0xF4, 0xF6, 0xFA);
const COL_BTN_PRESS_BG: u32 = rgb(0xE9, 0xEE, 0xF5);

// 侧栏迷你摘要 Apple 主题色
const COL_CPU_LINE: u32 = rgb(0x00, 0x7A, 0xFF); // #007AFF
const COL_MEM_LINE: u32 = rgb(0xAF, 0x52, 0xDE); // #AF52DE
const COL_DISK_LINE: u32 = rgb(0x34, 0xC7, 0x59); // #34C759
const COL_GPU_LINE: u32 = rgb(0xFF, 0x95, 0x00); // #FF9500

// ===== 消息与定时器 ID =====
const WM_APP_SNAPSHOT_READY: u32 = WM_APP + 1;
const WM_APP_TRAY: u32 = WM_APP + 2;
const TRAY_ICON_ID: u32 = 1;

const TIMER_AUTO_REFRESH: usize = 1;
const TIMER_INITIAL_CPU: usize = 2;
const TIMER_DRAG_SCROLL: usize = 3;
const AUTO_REFRESH_INTERVAL_MS: u32 = 2000;
const TRAY_REFRESH_INTERVAL_MS: u32 = 4000;
const DRAG_SCROLL_INTERVAL_MS: u32 = 65;

// ===== 控件 ID =====
const ID_NAV_PROCESSES: i32 = 901;
const ID_NAV_PERFORMANCE: i32 = 902;
const ID_BTN_MIN_TRAY: i32 = 903;

const ID_VIEW_GROUPED: i32 = 951;
const ID_VIEW_TREE: i32 = 952;
const ID_VIEW_FLAT: i32 = 953;
const ID_BTN_HIDE_SYS: i32 = 954;
const ID_BTN_FILE_LOCK: i32 = 955;

const ID_FILTER_BASE: i32 = 1001; // 1001..=1007
const ID_SEARCH_EDIT: i32 = 1101;
const ID_BTN_REFRESH: i32 = 1102;
const ID_BTN_PAUSE: i32 = 1103;
const ID_BTN_HELP: i32 = 1104;
const ID_BTN_SEARCH_CLEAR: i32 = 1105;
const ID_LISTVIEW: i32 = 1201;
const ID_BTN_SELECT_ALL: i32 = 1401;
const ID_BTN_CLEAR_SEL: i32 = 1402;
const ID_BTN_ECO_ON: i32 = 1403;
const ID_BTN_TRIM_MEM: i32 = 1405;
const ID_BTN_MORE: i32 = 1406;
const ID_BTN_TERMINATE: i32 = 1408;

// 列表右键菜单命令 ID
const ID_CTX_ECO_ON: u32 = 2001;
const ID_CTX_ECO_OFF: u32 = 2002;
const ID_CTX_TRIM_MEM: u32 = 2003;
const ID_CTX_SUSPEND: u32 = 2004;
const ID_CTX_RESUME: u32 = 2005;
const ID_CTX_TERMINATE: u32 = 2006;
const ID_CTX_TERMINATE_TREE: u32 = 2007;
const ID_CTX_TOGGLE_AUTO_ECO: u32 = 2008;
const ID_CTX_DISABLE_STARTUP: u32 = 2009;
const ID_CTX_TOGGLE_CHECK: u32 = 2010;

// 托盘右键菜单命令 ID
const ID_TRAY_SHOW: u32 = 3001;
const ID_TRAY_TRIM_SELF: u32 = 3002;
const ID_TRAY_EXIT: u32 = 3003;

// ===== 精简 7 列定义（PID 归入底部详情卡片，释放充足横向空间给软件名与诊断说明） =====
const COL_NAME: i32 = 0;
const COL_STATUS: i32 = 1;
const COL_DESC: i32 = 2;
const COL_CPU: i32 = 3;
const COL_MEM: i32 = 4;
const COL_DISK: i32 = 5;
const COL_UPTIME: i32 = 6;
const COL_COUNT: usize = 7;

const COL_TITLES: [&str; COL_COUNT] = [
    "进程名称",
    "状态与建议",
    "诊断说明",
    "CPU %",
    "内存",
    "磁盘 I/O",
    "已运行",
];

/// 各列在 96 DPI 下的严格最小宽度下限（拦截表头拖动缩窄，彻底杜绝 CPU%/内存等列变成 `...`）
const COL_MIN_WIDTHS_96: [i32; COL_COUNT] = [150, 108, 150, 68, 86, 82, 68];

const FILTER_COUNT: usize = 7;

static ORIG_BUTTON_PROC: AtomicUsize = AtomicUsize::new(0);
static ORIG_LISTVIEW_PROC: AtomicUsize = AtomicUsize::new(0);
static HOVERED_BTN_HWND: AtomicUsize = AtomicUsize::new(0);
static SUPPRESS_SEARCH_CHANGE: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActivePage {
    Processes,
    Performance,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewMode {
    Grouped,
    Tree,
    Flat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FilterMode {
    All = 0,
    RecommendClean = 1,
    Apps = 2,
    Browser = 3,
    AppChild = 4,
    HighMemory = 5,
    EcoMode = 6,
}

impl FilterMode {
    const ALL_MODES: [FilterMode; FILTER_COUNT] = [
        Self::All,
        Self::RecommendClean,
        Self::Apps,
        Self::Browser,
        Self::AppChild,
        Self::HighMemory,
        Self::EcoMode,
    ];

    fn from_index(idx: usize) -> Self {
        Self::ALL_MODES.get(idx).copied().unwrap_or(Self::All)
    }

    fn base_label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::RecommendClean => "建议清理",
            Self::Apps => "应用",
            Self::Browser => "浏览器",
            Self::AppChild => "后台子项",
            Self::HighMemory => "高内存",
            Self::EcoMode => "省电中",
        }
    }

    fn matches(self, p: &ProcessInfo) -> bool {
        match self {
            Self::All => true,
            Self::RecommendClean => {
                !is_core_protected(p.tags) && (p.tags & TAG_RECOMMEND_CLEAN) != 0
            }
            Self::Apps => (p.tags & TAG_APP) != 0,
            Self::Browser => (p.tags & TAG_BROWSER_ANY) != 0,
            Self::AppChild => (p.tags & TAG_APP_CHILD) != 0,
            Self::HighMemory => (p.tags & TAG_HIGH_MEMORY) != 0,
            Self::EcoMode => (p.tags & TAG_ECO_QOS) != 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SortColumn {
    Name,
    Status,
    Summary,
    Cpu,
    Memory,
    Disk,
    Uptime,
}

/// 列表行唯一稳定标识（兼容平铺/进程树/软件聚合组头）
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum RowId {
    Process(ProcessKey),
    Group(String),
}

/// 三视角统一渲染行模型
#[derive(Clone, Debug)]
enum DisplayRow {
    GroupHeader {
        group_key: String,
        label: String,
        icon_path: String,
        member_indices: Vec<usize>,
        total_cpu: f32,
        total_mem_mb: f64,
        total_disk_bps: f64,
        max_uptime_secs: u64,
        conclusion: StatusConclusion,
        status_text: String,
        diagnosis: String,
        all_protected: bool,
        has_eco: bool,
        has_auto_rule: bool,
        has_startup: bool,
        expanded: bool,
    },
    ProcessItem {
        proc_idx: usize,
        prefix: String,
        in_group_child: bool,
    },
}

impl DisplayRow {
    fn row_id(&self, all_procs: &[ProcessInfo]) -> RowId {
        match self {
            Self::GroupHeader { group_key, .. } => RowId::Group(group_key.clone()),
            Self::ProcessItem { proc_idx, .. } => RowId::Process(all_procs[*proc_idx].key()),
        }
    }
}

/// 鼠标可视化框选叠加勾选 / 左侧方框刷子状态机
enum DragState {
    None,
    Pending {
        anchor_row: i32,
        start_pt: POINT,
        in_checkbox_col: bool,
        target_check_state: bool,
        base_selected: HashSet<RowId>,
    },
    CheckBrush {
        last_row: i32,
        target_check_state: bool,
    },
    MarqueeSelect {
        anchor_row: i32,
        last_row: i32,
        start_x: i32,
        start_content_y: i32,
        cur_pt: POINT,
        base_selected: HashSet<RowId>,
    },
}

/// 后台异步采集线程通道（支持动态同步自动效率规则、开机自启脏标记与 PawnIO 热重连）
struct CollectorChannel {
    refresh_requested: bool,
    shutdown: bool,
    pending_auto_rules: Option<HashSet<String>>,
    startup_dirty: bool,
    retry_pawnio: bool,
    latest_result: Option<CollectResult>,
}

struct BackgroundCollector {
    shared: Arc<(Mutex<CollectorChannel>, Condvar)>,
    worker: Option<JoinHandle<()>>,
}

impl BackgroundCollector {
    fn start(hwnd: HWND, debug_priv_enabled: bool, initial_rules: HashSet<String>) -> Self {
        let shared = Arc::new((
            Mutex::new(CollectorChannel {
                refresh_requested: true,
                shutdown: false,
                pending_auto_rules: None,
                startup_dirty: false,
                retry_pawnio: false,
                latest_result: None,
            }),
            Condvar::new(),
        ));
        let shared_bg = Arc::clone(&shared);
        let hwnd_raw = hwnd as usize;

        let worker = thread::spawn(move || {
            let mut collector = ProcessCollector::new(debug_priv_enabled, initial_rules);
            loop {
                let (should_run, new_rules, dirty_startup, do_retry_pawnio) = {
                    let (lock, cv) = &*shared_bg;
                    let mut guard = match lock.lock() {
                        Ok(g) => g,
                        Err(_) => break,
                    };
                    while !guard.refresh_requested && !guard.shutdown {
                        guard = match cv.wait(guard) {
                            Ok(g) => g,
                            Err(_) => return,
                        };
                    }
                    if guard.shutdown {
                        break;
                    }
                    guard.refresh_requested = false;
                    let rules = guard.pending_auto_rules.take();
                    let s_dirty = guard.startup_dirty;
                    guard.startup_dirty = false;
                    let r_pawnio = guard.retry_pawnio;
                    guard.retry_pawnio = false;
                    (true, rules, s_dirty, r_pawnio)
                };

                if !should_run {
                    break;
                }
                if let Some(rules) = new_rules {
                    collector.update_auto_rules(rules);
                }
                if dirty_startup {
                    collector.mark_startup_dirty();
                }
                if do_retry_pawnio {
                    collector.retry_pawnio();
                }

                let result = collector.collect();

                let notify_ui = {
                    let (lock, _) = &*shared_bg;
                    let mut guard = match lock.lock() {
                        Ok(g) => g,
                        Err(_) => break,
                    };
                    if guard.shutdown {
                        false
                    } else {
                        guard.latest_result = Some(result);
                        true
                    }
                };

                if notify_ui {
                    unsafe {
                        PostMessageW(hwnd_raw as HWND, WM_APP_SNAPSHOT_READY, 0, 0);
                    }
                }
            }
        });

        Self {
            shared,
            worker: Some(worker),
        }
    }

    fn request_refresh(&self) {
        let (lock, cv) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            if !guard.shutdown {
                guard.refresh_requested = true;
                cv.notify_one();
            }
        }
    }

    fn update_auto_rules(&self, rules: HashSet<String>) {
        let (lock, cv) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            if !guard.shutdown {
                guard.pending_auto_rules = Some(rules);
                guard.refresh_requested = true;
                cv.notify_one();
            }
        }
    }

    fn mark_startup_dirty(&self) {
        let (lock, cv) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            if !guard.shutdown {
                guard.startup_dirty = true;
                guard.refresh_requested = true;
                cv.notify_one();
            }
        }
    }

    fn retry_pawnio_and_refresh(&self) {
        let (lock, cv) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            if !guard.shutdown {
                guard.retry_pawnio = true;
                guard.refresh_requested = true;
                cv.notify_one();
            }
        }
    }

    fn take_latest(&self) -> Option<CollectResult> {
        let (lock, _) = &*self.shared;
        lock.lock().ok().and_then(|mut g| g.latest_result.take())
    }

    fn stop(&mut self) {
        {
            let (lock, cv) = &*self.shared;
            if let Ok(mut guard) = lock.lock() {
                guard.shutdown = true;
                cv.notify_all();
            }
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for BackgroundCollector {
    fn drop(&mut self) {
        self.stop();
    }
}

/// 高精度抗锯齿软件图标缓存（48/32px 高清源图 -> GDI+ HighQualityBicubic 缩小为 32 位 ARGB）
struct IconCache {
    himl: HIMAGELIST,
    state_himl: HIMAGELIST,
    icon_sz: i32,
    row_h: i32,
    default_idx: i32,
    by_path: HashMap<String, i32>,
}

impl IconCache {
    fn new(dpi: u32) -> Self {
        let icon_sz = scale_dpi(20, dpi);
        let row_h = scale_dpi(34, dpi);
        let check_sz = scale_dpi(16, dpi);
        let himl = unsafe { ImageList_Create(icon_sz, row_h, ILC_COLOR32, 64, 32) };
        let state_himl = build_light_checkbox_imagelist(check_sz);

        let mut cache = Self {
            himl,
            state_himl,
            icon_sz,
            row_h,
            default_idx: 0,
            by_path: HashMap::with_capacity(128),
        };

        if let Some(hicon) = extract_default_exe_icon() {
            let idx = add_padded_icon(cache.himl, hicon, icon_sz, row_h);
            unsafe { DestroyIcon(hicon) };
            if idx >= 0 {
                cache.default_idx = idx;
            }
        }
        cache
    }

    fn icon_index(&mut self, image_path: &str) -> i32 {
        if self.himl == 0 || image_path.is_empty() {
            return self.default_idx;
        }
        let key = image_path.to_ascii_lowercase();
        if let Some(&cached) = self.by_path.get(&key) {
            return cached;
        }

        let resolved = if let Some(hicon) = extract_file_icon(image_path) {
            let idx = add_padded_icon(self.himl, hicon, self.icon_sz, self.row_h);
            unsafe { DestroyIcon(hicon) };
            if idx >= 0 {
                idx
            } else {
                self.default_idx
            }
        } else {
            self.default_idx
        };

        self.by_path.insert(key, resolved);
        resolved
    }

    fn rebuild_for_dpi(&mut self, dpi: u32) {
        let old_himl = self.himl;
        let old_state = self.state_himl;
        *self = Self::new(dpi);
        if old_himl != 0 {
            unsafe { ImageList_Destroy(old_himl) };
        }
        if old_state != 0 {
            unsafe { ImageList_Destroy(old_state) };
        }
    }
}

impl Drop for IconCache {
    fn drop(&mut self) {
        if self.himl != 0 {
            unsafe { ImageList_Destroy(self.himl) };
            self.himl = 0;
        }
        if self.state_himl != 0 {
            unsafe { ImageList_Destroy(self.state_himl) };
            self.state_himl = 0;
        }
    }
}

fn build_light_checkbox_imagelist(sz: i32) -> HIMAGELIST {
    let sz = sz.max(14);
    unsafe {
        // 优先创建纯 32 位 ARGB ImageList，使用 GDI+ 直接渲染 8-bit 抗锯齿圆角复选框（彻底告别 1-bit 掩码毛边）
        if let (Some(hbm_off), Some(hbm_on)) = (
            render_checkbox_argb_bitmap(sz, false, COL_BLUE, rgb(0xC7, 0xC7, 0xCC)),
            render_checkbox_argb_bitmap(sz, true, COL_BLUE, rgb(0xC7, 0xC7, 0xCC)),
        ) {
            let himl = ImageList_Create(sz, sz, ILC_COLOR32, 2, 0);
            if himl != 0 {
                ImageList_Add(himl, hbm_off, null_mut());
                ImageList_Add(himl, hbm_on, null_mut());
                DeleteObject(hbm_off as *mut c_void);
                DeleteObject(hbm_on as *mut c_void);
                return himl;
            }
            DeleteObject(hbm_off as *mut c_void);
            DeleteObject(hbm_on as *mut c_void);
        }

        // GDI+ 不可用时的安全兜底
        let himl = ImageList_Create(sz, sz, ILC_COLOR32 | ILC_MASK, 2, 0);
        if himl == 0 {
            return 0;
        }

        for checked in [false, true] {
            let hdc_c = CreateCompatibleDC(null_mut());
            let hdc_m = CreateCompatibleDC(null_mut());
            if hdc_c.is_null() || hdc_m.is_null() {
                if !hdc_c.is_null() {
                    DeleteDC(hdc_c);
                }
                if !hdc_m.is_null() {
                    DeleteDC(hdc_m);
                }
                continue;
            }

            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = sz;
            bmi.bmiHeader.biHeight = -sz;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;

            let mut bits: *mut c_void = null_mut();
            let hbm_c = CreateDIBSection(hdc_c, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let hbm_m = CreateBitmap(sz, sz, 1, 1, null());

            if !hbm_c.is_null() && !hbm_m.is_null() {
                if !bits.is_null() {
                    std::ptr::write_bytes(bits as *mut u8, 0, (sz * sz * 4) as usize);
                }
                let old_c = SelectObject(hdc_c, hbm_c as *mut c_void);
                let old_m = SelectObject(hdc_m, hbm_m as *mut c_void);

                PatBlt(hdc_m, 0, 0, sz, sz, WHITENESS);
                let blk_b = CreateSolidBrush(0);
                let blk_p = CreatePen(PS_SOLID as i32, 1, 0);
                let om_b = SelectObject(hdc_m, blk_b as *mut c_void);
                let om_p = SelectObject(hdc_m, blk_p as *mut c_void);
                let r = (sz / 4).max(3);
                RoundRect(hdc_m, 1, 1, sz - 1, sz - 1, r, r);
                SelectObject(hdc_m, om_b);
                SelectObject(hdc_m, om_p);
                DeleteObject(blk_b as *mut c_void);
                DeleteObject(blk_p as *mut c_void);

                draw_light_checkbox_glyph_gdi(hdc_c, 1, 1, sz - 2, checked);

                SelectObject(hdc_c, old_c);
                SelectObject(hdc_m, old_m);
                ImageList_Add(himl, hbm_c, hbm_m);
            }

            if !hbm_c.is_null() {
                DeleteObject(hbm_c as *mut c_void);
            }
            if !hbm_m.is_null() {
                DeleteObject(hbm_m as *mut c_void);
            }
            DeleteDC(hdc_c);
            DeleteDC(hdc_m);
        }

        himl
    }
}

unsafe fn draw_light_checkbox_glyph(hdc: HDC, x: i32, y: i32, size: i32, checked: bool) {
    if draw_checkbox(
        hdc,
        x as f32 + 0.5,
        y as f32 + 0.5,
        size as f32 - 1.0,
        checked,
        COL_BLUE,
        rgb(0xC7, 0xC7, 0xCC),
    ) {
        return;
    }
    draw_light_checkbox_glyph_gdi(hdc, x, y, size, checked);
}

unsafe fn draw_light_checkbox_glyph_gdi(hdc: HDC, x: i32, y: i32, size: i32, checked: bool) {

    let radius = (size / 3).max(4);
    let (fill_col, border_col) = if checked {
        (COL_BLUE, COL_BLUE)
    } else {
        (COL_CARD, rgb(0xC7, 0xC7, 0xCC))
    };

    let brush = CreateSolidBrush(fill_col);
    let pen = CreatePen(PS_SOLID as i32, 1, border_col);
    let old_b = SelectObject(hdc, brush as *mut c_void);
    let old_p = SelectObject(hdc, pen as *mut c_void);
    RoundRect(hdc, x, y, x + size, y + size, radius, radius);
    SelectObject(hdc, old_b);
    SelectObject(hdc, old_p);
    DeleteObject(brush as *mut c_void);
    DeleteObject(pen as *mut c_void);

    if checked {
        let chk_pen = CreatePen(PS_SOLID as i32, 2, rgb(0xFF, 0xFF, 0xFF));
        let op = SelectObject(hdc, chk_pen as *mut c_void);
        let pts = [
            POINT {
                x: x + (size * 24) / 100,
                y: y + (size * 52) / 100,
            },
            POINT {
                x: x + (size * 44) / 100,
                y: y + (size * 72) / 100,
            },
            POINT {
                x: x + (size * 78) / 100,
                y: y + (size * 30) / 100,
            },
        ];
        Polyline(hdc, pts.as_ptr(), pts.len() as i32);
        SelectObject(hdc, op);
        DeleteObject(chk_pen as *mut c_void);
    }
}

/// 动态矢量生成极简蓝底波形托盘与窗口图标（零外部 .ico 文件依赖）
fn create_app_tray_icon() -> HICON {
    let sz = 32i32;
    unsafe {
        let hdc_c = CreateCompatibleDC(null_mut());
        let hdc_m = CreateCompatibleDC(null_mut());
        if hdc_c.is_null() || hdc_m.is_null() {
            if !hdc_c.is_null() {
                DeleteDC(hdc_c);
            }
            if !hdc_m.is_null() {
                DeleteDC(hdc_m);
            }
            return null_mut();
        }

        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = sz;
        bmi.bmiHeader.biHeight = -sz;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits: *mut c_void = null_mut();
        let hbm_c = CreateDIBSection(hdc_c, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let hbm_m = CreateBitmap(sz, sz, 1, 1, null());
        let mut hicon: HICON = null_mut();

        if !hbm_c.is_null() && !hbm_m.is_null() {
            if !bits.is_null() {
                std::ptr::write_bytes(bits as *mut u8, 0, (sz * sz * 4) as usize);
            }
            let oc = SelectObject(hdc_c, hbm_c as *mut c_void);
            let om = SelectObject(hdc_m, hbm_m as *mut c_void);

            PatBlt(hdc_m, 0, 0, sz, sz, WHITENESS);
            let blk_b = CreateSolidBrush(0);
            let blk_p = CreatePen(PS_SOLID as i32, 1, 0);
            let omb = SelectObject(hdc_m, blk_b as *mut c_void);
            let omp = SelectObject(hdc_m, blk_p as *mut c_void);
            RoundRect(hdc_m, 2, 2, sz - 2, sz - 2, 9, 9);
            SelectObject(hdc_m, omb);
            SelectObject(hdc_m, omp);
            DeleteObject(blk_b as *mut c_void);
            DeleteObject(blk_p as *mut c_void);

            let blue_b = CreateSolidBrush(COL_BLUE);
            let blue_p = CreatePen(PS_SOLID as i32, 1, COL_BLUE_HOVER);
            let ocb = SelectObject(hdc_c, blue_b as *mut c_void);
            let ocp = SelectObject(hdc_c, blue_p as *mut c_void);
            RoundRect(hdc_c, 2, 2, sz - 2, sz - 2, 9, 9);
            SelectObject(hdc_c, ocb);
            SelectObject(hdc_c, ocp);
            DeleteObject(blue_b as *mut c_void);
            DeleteObject(blue_p as *mut c_void);

            // 白色脉冲波形
            let wp = CreatePen(PS_SOLID as i32, 3, rgb(0xFF, 0xFF, 0xFF));
            let owp = SelectObject(hdc_c, wp as *mut c_void);
            let pts = [
                POINT { x: 6, y: 18 },
                POINT { x: 11, y: 18 },
                POINT { x: 14, y: 10 },
                POINT { x: 18, y: 22 },
                POINT { x: 21, y: 14 },
                POINT { x: 26, y: 14 },
            ];
            Polyline(hdc_c, pts.as_ptr(), pts.len() as i32);
            SelectObject(hdc_c, owp);
            DeleteObject(wp as *mut c_void);

            SelectObject(hdc_c, oc);
            SelectObject(hdc_m, om);

            let ii = ICONINFO {
                fIcon: TRUE,
                xHotspot: 0,
                yHotspot: 0,
                hbmMask: hbm_m,
                hbmColor: hbm_c,
            };
            hicon = CreateIconIndirect(&ii);
        }

        if !hbm_c.is_null() {
            DeleteObject(hbm_c as *mut c_void);
        }
        if !hbm_m.is_null() {
            DeleteObject(hbm_m as *mut c_void);
        }
        DeleteDC(hdc_c);
        DeleteDC(hdc_m);
        hicon
    }
}

fn extract_default_exe_icon() -> Option<HICON> {
    let mut shfi: SHFILEINFOW = unsafe { std::mem::zeroed() };
    // 强制请求 SHGFI_LARGEICON (32x32) 高分辨率源图标，杜绝 16x16 放大锯齿
    let ok = unsafe {
        SHGetFileInfoW(
            w!(".exe"),
            FILE_ATTRIBUTE_NORMAL,
            &mut shfi,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES,
        )
    };
    if ok != 0 && !shfi.hIcon.is_null() {
        Some(shfi.hIcon)
    } else {
        None
    }
}

fn extract_file_icon(path: &str) -> Option<HICON> {
    // 优先通过 PrivateExtractIconsW 提取 48x48 高清源图；回退 SHGFI_LARGEICON (32x32)
    if let Some(hi) = extract_hires_exe_icon(path, 48) {
        return Some(hi);
    }
    let wide = to_wide(path);
    let mut shfi: SHFILEINFOW = unsafe { std::mem::zeroed() };
    let ok = unsafe {
        SHGetFileInfoW(
            wide.as_ptr(),
            0,
            &mut shfi,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    if ok != 0 && !shfi.hIcon.is_null() {
        Some(shfi.hIcon)
    } else {
        None
    }
}

fn add_padded_icon(himl: HIMAGELIST, hicon: HICON, icon_sz: i32, row_h: i32) -> i32 {
    if himl == 0 || hicon.is_null() || icon_sz <= 0 || row_h <= 0 {
        return -1;
    }

    // 优先使用 GDI+ InterpolationModeHighQualityBicubic (7) 生成 32 位 ARGB 抗锯齿图标加入 ImageList
    unsafe {
        if let Some(hbm_argb) = resample_hicon_to_argb_bitmap(hicon, icon_sz, row_h) {
            let idx = ImageList_Add(himl, hbm_argb, null_mut());
            DeleteObject(hbm_argb as *mut c_void);
            if idx >= 0 {
                return idx;
            }
        }
    }

    // 安全兜底（当系统异常禁用 GDI+ 时回退 DrawIconEx）
    unsafe {
        let hdc_color = CreateCompatibleDC(null_mut());
        let hdc_mask = CreateCompatibleDC(null_mut());
        if hdc_color.is_null() || hdc_mask.is_null() {
            if !hdc_color.is_null() {
                DeleteDC(hdc_color);
            }
            if !hdc_mask.is_null() {
                DeleteDC(hdc_mask);
            }
            return -1;
        }

        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = icon_sz;
        bmi.bmiHeader.biHeight = -row_h;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits_ptr: *mut c_void = null_mut();
        let hbm_color = CreateDIBSection(
            hdc_color,
            &bmi,
            DIB_RGB_COLORS,
            &mut bits_ptr,
            null_mut(),
            0,
        );
        let hbm_mask = CreateBitmap(icon_sz, row_h, 1, 1, null());

        let mut result_idx = -1;
        if !hbm_color.is_null() && !hbm_mask.is_null() {
            if !bits_ptr.is_null() {
                std::ptr::write_bytes(bits_ptr as *mut u8, 0, (icon_sz * row_h * 4) as usize);
            }

            let old_color = SelectObject(hdc_color, hbm_color as *mut c_void);
            let old_mask = SelectObject(hdc_mask, hbm_mask as *mut c_void);
            PatBlt(hdc_mask, 0, 0, icon_sz, row_h, WHITENESS);

            let dy = (row_h - icon_sz) / 2;
            DrawIconEx(
                hdc_color,
                0,
                dy,
                hicon,
                icon_sz,
                icon_sz,
                0,
                null_mut(),
                DI_NORMAL,
            );
            DrawIconEx(
                hdc_mask,
                0,
                dy,
                hicon,
                icon_sz,
                icon_sz,
                0,
                null_mut(),
                DI_MASK,
            );

            SelectObject(hdc_color, old_color);
            SelectObject(hdc_mask, old_mask);
            result_idx = ImageList_Add(himl, hbm_color, hbm_mask);
        }

        if !hbm_color.is_null() {
            DeleteObject(hbm_color as *mut c_void);
        }
        if !hbm_mask.is_null() {
            DeleteObject(hbm_mask as *mut c_void);
        }
        DeleteDC(hdc_color);
        DeleteDC(hdc_mask);
        result_idx
    }
}

/// 统一托管 Apple Sonoma 浅色主题全部 GDI / GDI+ 常驻字体、画刷与抗锯齿微标资源
/// 全应用 100% 统一 Microsoft YaHei UI，收敛为严格 3 级标准字号阶梯（L1=15pt / L2=9.5pt / L3=8pt）+ 9pt 迷你卡主行/表头
struct GdiResources {
    font_l1: HFONT,   // L1（15pt / 20px）：性能页大标题与核心百分比主数字
    font_l2: HFONT,   // L2（9.5pt / 13px）：全部 UI 正文、导航、搜索、筛选、进程表格全部 7 列、操作坞与 Top 排行
    font_mini: HFONT, // 9pt / 12px：表头与左下角迷你硬件卡片主指标行（CPU 3% / 4.31 GHz）
    font_l3: HFONT,   // L3（8pt / 11px）：Eco 微标、图表刻度、底部摘要与左下角迷你卡片次要参数行
    bg_brush: HBRUSH,
    sidebar_brush: HBRUSH,
    card_brush: HBRUSH,
    search_brush: HBRUSH,
    seg_track_brush: HBRUSH,
    border_pen: HPEN,
    row_line_pen: HPEN,
    grid_pen: HPEN,
    gp_dot_brushes: [GpBrush; 4],
    gp_marquee_fill: GpBrush,
    gp_marquee_border: GpPen,
}

impl GdiResources {
    fn new(dpi: u32) -> Self {
        let font_l1 = create_app_font_pt10(dpi, 150, FW_SEMIBOLD as i32);
        let font_l2 = create_app_font_pt10(dpi, 95, FW_NORMAL as i32);
        let font_mini = create_app_font_pt10(dpi, 90, FW_NORMAL as i32);
        let font_l3 = create_app_font_pt10(dpi, 80, FW_NORMAL as i32);
        let bg_brush = unsafe { CreateSolidBrush(COL_BG) };
        let sidebar_brush = unsafe { CreateSolidBrush(COL_SIDEBAR_BG) };
        let card_brush = unsafe { CreateSolidBrush(COL_CARD) };
        let search_brush = unsafe { CreateSolidBrush(COL_SEARCH_BG) };
        let seg_track_brush = unsafe { CreateSolidBrush(COL_SEG_TRACK) };
        let border_pen = unsafe { CreatePen(PS_SOLID as i32, 1, COL_BORDER) };
        let row_line_pen = unsafe { CreatePen(PS_SOLID as i32, 1, COL_ROW_LINE) };
        let grid_pen = unsafe { CreatePen(PS_SOLID as i32, 1, rgb(0xE8, 0xEC, 0xF2)) };
        let gp_dot_brushes = [
            GpBrush::solid(colorref_to_argb(0xFF, STATUS_DOT_COLORS[0])),
            GpBrush::solid(colorref_to_argb(0xFF, STATUS_DOT_COLORS[1])),
            GpBrush::solid(colorref_to_argb(0xFF, STATUS_DOT_COLORS[2])),
            GpBrush::solid(colorref_to_argb(0xFF, STATUS_DOT_COLORS[3])),
        ];
        // 苹果风格半透明框选矩形（0x1E007AFF 淡蓝填充 + 1px 0x99007AFF 描边）
        let gp_marquee_fill = GpBrush::solid(0x1E00_7AFF);
        let gp_marquee_border = GpPen::solid(0x9900_7AFF, 1.0);

        Self {
            font_l1,
            font_l2,
            font_mini,
            font_l3,
            bg_brush,
            sidebar_brush,
            card_brush,
            search_brush,
            seg_track_brush,
            border_pen,
            row_line_pen,
            grid_pen,
            gp_dot_brushes,
            gp_marquee_fill,
            gp_marquee_border,
        }
    }

    fn recreate_fonts(&mut self, dpi: u32) {
        let replace = |slot: &mut HFONT, pt10: i32, weight: i32| {
            let new_f = create_app_font_pt10(dpi, pt10, weight);
            if !new_f.is_null() {
                if !slot.is_null() {
                    unsafe { DeleteObject(*slot as *mut c_void) };
                }
                *slot = new_f;
            }
        };
        replace(&mut self.font_l1, 150, FW_SEMIBOLD as i32);
        replace(&mut self.font_l2, 95, FW_NORMAL as i32);
        replace(&mut self.font_mini, 90, FW_NORMAL as i32);
        replace(&mut self.font_l3, 80, FW_NORMAL as i32);
    }
}

impl Drop for GdiResources {
    fn drop(&mut self) {
        unsafe {
            for h in [
                self.font_l1 as *mut c_void,
                self.font_l2 as *mut c_void,
                self.font_mini as *mut c_void,
                self.font_l3 as *mut c_void,
                self.bg_brush as *mut c_void,
                self.sidebar_brush as *mut c_void,
                self.card_brush as *mut c_void,
                self.search_brush as *mut c_void,
                self.seg_track_brush as *mut c_void,
                self.border_pen as *mut c_void,
                self.row_line_pen as *mut c_void,
                self.grid_pen as *mut c_void,
            ] {
                if !h.is_null() {
                    DeleteObject(h);
                }
            }
        }
    }
}

struct PendingTrimFeedback {
    keys: HashSet<ProcessKey>,
    before_mb: f64,
    succeeded: usize,
    skipped_protected: usize,
}

#[derive(Clone, Copy, Default)]
struct LayoutRects {
    sidebar_x_sep: i32,
    sidebar_mini_card: RECT,
    content_area: RECT,
    view_segment_track: RECT,
    search_card: RECT,
    list_card: RECT,
    detail_card: RECT,
    action_dock_card: RECT,
    dock_badge_rect: RECT,
}

/// 主窗口完整运行时状态
struct AppState {
    hwnd: HWND,
    dpi: u32,
    gdi: GdiResources,
    icons: IconCache,
    tray_icon: HICON,
    in_tray: bool,
    rects: LayoutRects,

    // 左侧导航与托盘常驻按钮
    active_page: ActivePage,
    nav_btn_processes: HWND,
    nav_btn_performance: HWND,
    btn_min_tray: HWND,

    // 第 1 页（进程管理）顶栏：三视角 + 隐藏系统 + 搜索 + 4 枚矢量图标按钮（查占用/刷新/暂停/帮助）
    btn_view_grouped: HWND,
    btn_view_tree: HWND,
    btn_view_flat: HWND,
    btn_hide_sys: HWND,
    btn_file_lock: HWND,
    filter_btns: [HWND; FILTER_COUNT],
    search_edit: HWND,
    btn_search_clear: HWND,
    btn_refresh: HWND,
    btn_pause: HWND,
    btn_help: HWND,
    tooltip_hwnd: HWND,
    listview: HWND,
    lv_header: HWND,
    btn_select_all: HWND,
    btn_clear_sel: HWND,
    btn_eco_on: HWND,
    btn_trim_mem: HWND,
    btn_more: HWND,
    btn_terminate: HWND,
    last_dock_target_count: Cell<usize>,

    // 持久化自动效率规则与后台异步采集
    auto_rules: AutoEcoRules,
    collector: BackgroundCollector,
    initial_cpu_scheduled: bool,
    next_tick_id: u64,
    perf: SystemPerfStats,
    perf_history: VecDeque<PerfHistoryPoint>,
    perf_renderer: PerfPageRenderer,
    perf_tracking_mouse: bool,

    // 进程与三视角渲染状态
    all_processes: Vec<ProcessInfo>,
    display_rows: Vec<DisplayRow>,
    display_icons: Vec<i32>,
    view_mode: ViewMode,
    hide_system_procs: bool,
    expanded_groups: HashSet<String>,
    filter_mode: FilterMode,
    filter_counts: [usize; FILTER_COUNT],
    search_query: String,
    sort_col: SortColumn,
    sort_desc: bool,
    auto_refresh_paused: bool,
    is_rebuilding: bool,
    hover_row: Option<i32>,
    drag_state: DragState,
    drag_scroll_active: bool,
    deferred_result: Option<CollectResult>,
    checked_keys: HashSet<ProcessKey>,
    selected_rows: HashSet<RowId>,
    focused_row: Option<RowId>,
    last_feedback: String,
    pending_trim: Option<PendingTrimFeedback>,
}

impl Drop for AppState {
    fn drop(&mut self) {
        self.remove_tray_icon();
        if !self.tray_icon.is_null() {
            unsafe { DestroyIcon(self.tray_icon) };
            self.tray_icon = null_mut();
        }
    }
}

struct InitParams {
    debug_priv_enabled: bool,
}

pub fn init_common_controls() -> bool {
    let icc = INITCOMMONCONTROLSEX {
        dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_LISTVIEW_CLASSES | ICC_STANDARD_CLASSES | ICC_BAR_CLASSES,
    };
    unsafe { InitCommonControlsEx(&icc) != FALSE }
}

fn create_tooltip_ctrl(owner: HWND, hinstance: HINSTANCE) -> HWND {
    unsafe {
        let tt = CreateWindowExW(
            WS_EX_TOPMOST,
            TOOLTIPS_CLASSW,
            null(),
            WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            owner,
            null_mut(),
            hinstance,
            null(),
        );
        if !tt.is_null() {
            // 鼠标悬停 0.3 秒后弹出清晰中文提示
            SendMessageW(tt, TTM_SETDELAYTIME, TTDT_INITIAL as WPARAM, 300);
        }
        tt
    }
}

fn bind_tooltip(tt: HWND, owner: HWND, target: HWND, text: *const u16) {
    if tt.is_null() || target.is_null() {
        return;
    }
    unsafe {
        let mut ti: TTTOOLINFOW = std::mem::zeroed();
        ti.cbSize = size_of::<TTTOOLINFOW>() as u32;
        ti.uFlags = TTF_IDISHWND | TTF_SUBCLASS;
        ti.hwnd = owner;
        ti.uId = target as usize;
        ti.lpszText = text as *mut u16;
        SendMessageW(tt, TTM_ADDTOOLW, 0, (&mut ti as *mut TTTOOLINFOW) as LPARAM);
    }
}

fn update_tooltip(tt: HWND, owner: HWND, target: HWND, text: *const u16) {
    if tt.is_null() || target.is_null() {
        return;
    }
    unsafe {
        let mut ti: TTTOOLINFOW = std::mem::zeroed();
        ti.cbSize = size_of::<TTTOOLINFOW>() as u32;
        ti.uFlags = TTF_IDISHWND | TTF_SUBCLASS;
        ti.hwnd = owner;
        ti.uId = target as usize;
        ti.lpszText = text as *mut u16;
        SendMessageW(
            tt,
            TTM_UPDATETIPTEXTW,
            0,
            (&mut ti as *mut TTTOOLINFOW) as LPARAM,
        );
    }
}

pub fn run_main_window(debug_priv_enabled: bool) {
    unsafe {
        let hinstance: HINSTANCE = GetModuleHandleW(null());
        let class_name = w!("SmartTaskManagerMainWnd");
        let app_icon = create_app_tray_icon();

        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: app_icon,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: class_name,
            hIconSm: app_icon,
        };

        if RegisterClassExW(&wc) == 0 {
            if !app_icon.is_null() {
                DestroyIcon(app_icon);
            }
            MessageBoxW(
                null_mut(),
                w!("注册主窗口类失败。"),
                w!("极简智能任务管理器"),
                MB_OK | MB_ICONERROR,
            );
            return;
        }

        let mut init_params = Some(InitParams { debug_priv_enabled });

        let hwnd = CreateWindowExW(
            0,
            class_name,
            w!("极简智能任务管理器"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1340,
            830,
            null_mut(),
            null_mut(),
            hinstance,
            (&mut init_params as *mut Option<InitParams>) as *const c_void,
        );

        if hwnd.is_null() {
            if !app_icon.is_null() {
                DestroyIcon(app_icon);
            }
            MessageBoxW(
                null_mut(),
                w!("创建主窗口失败。"),
                w!("极简智能任务管理器"),
                MB_OK | MB_ICONERROR,
            );
            return;
        }

        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN && msg.wParam == VK_F5 as WPARAM {
                PostMessageW(hwnd, WM_COMMAND, ID_BTN_REFRESH as WPARAM, 0);
                continue;
            }
            if msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE as WPARAM {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let (is_search_esc, has_text, search_edit) = {
                        let state = &*ptr;
                        (
                            state.active_page == ActivePage::Processes
                                && msg.hwnd == state.search_edit,
                            !state.search_query.is_empty(),
                            state.search_edit,
                        )
                    };
                    if is_search_esc {
                        if has_text || GetWindowTextLengthW(search_edit) > 0 {
                            SetWindowTextW(search_edit, w!(""));
                            SetFocus(search_edit);
                            (&*ptr).sync_search_clear_visibility();
                        }
                        continue;
                    }
                    let state = &mut *ptr;
                    if state.active_page == ActivePage::Performance && state.perf_renderer.unpin() {
                        InvalidateRect(hwnd, &state.rects.content_area, FALSE);
                        continue;
                    }
                }
            }
            if msg.message == WM_KEYDOWN
                && (msg.wParam == VK_LEFT as WPARAM || msg.wParam == VK_RIGHT as WPARAM)
            {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !ptr.is_null() {
                    let state = &mut *ptr;
                    if state.active_page == ActivePage::Performance {
                        let delta = if msg.wParam == VK_LEFT as WPARAM { -1 } else { 1 };
                        if state.perf_renderer.step_pin(delta, &state.perf_history) {
                            InvalidateRect(hwnd, &state.rects.content_area, FALSE);
                            continue;
                        }
                    }
                }
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if !app_icon.is_null() {
            DestroyIcon(app_icon);
        }
    }
}

#[inline]
fn scale_dpi(px: i32, dpi: u32) -> i32 {
    let effective = if dpi == 0 { 96 } else { dpi } as i32;
    (px * effective + 48) / 96
}

#[inline]
fn lparam_pt(lparam: LPARAM) -> POINT {
    POINT {
        x: (lparam as u32 & 0xFFFF) as i16 as i32,
        y: ((lparam as u32 >> 16) & 0xFFFF) as i16 as i32,
    }
}

/// 探测系统是否安装 `Microsoft YaHei UI`（缓存一次），缺失时安全回退 `Segoe UI`
fn has_microsoft_yahei_ui() -> bool {
    static HAS_YAHEI_UI: OnceLock<bool> = OnceLock::new();
    *HAS_YAHEI_UI.get_or_init(|| unsafe {
        let hdc = GetDC(null_mut());
        if hdc.is_null() {
            return false;
        }
        let hf = CreateFontW(
            -13,
            0,
            0,
            0,
            FW_NORMAL as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            (DEFAULT_PITCH | FF_DONTCARE) as u32,
            w!("Microsoft YaHei UI"),
        );
        let mut matched = false;
        if !hf.is_null() {
            let old = SelectObject(hdc, hf as *mut c_void);
            let mut face = [0u16; 64];
            let n = GetTextFaceW(hdc, face.len() as i32, face.as_mut_ptr());
            if n > 0 {
                let s = String::from_utf16_lossy(&face[..n as usize]);
                matched = s.to_ascii_lowercase().contains("yahei");
            }
            SelectObject(hdc, old);
            DeleteObject(hf as *mut c_void);
        }
        ReleaseDC(null_mut(), hdc);
        matched
    })
}

#[inline]
fn preferred_app_font_face() -> *const u16 {
    if has_microsoft_yahei_ui() {
        w!("Microsoft YaHei UI")
    } else {
        w!("Segoe UI")
    }
}

/// 全局统一字体族创建入口：100% 统一 `Microsoft YaHei UI`（中英文与等宽数字基线/x-height 严格一致）
fn create_app_font_pt10(dpi: u32, pt_x10: i32, weight: i32) -> HFONT {
    let effective = if dpi == 0 { 96 } else { dpi } as i32;
    let height = -((pt_x10 * effective + 360) / 720);
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            (DEFAULT_PITCH | FF_DONTCARE) as u32,
            preferred_app_font_face(),
        )
    }
}

/// 为搜索框 `EDIT` 控件设置右侧安全内边距（`EM_SETMARGINS` + `EC_RIGHTMARGIN`），避免长关键词跑入 `×` 按钮下方
fn apply_search_edit_right_margin(edit: HWND, dpi: u32) {
    if edit.is_null() {
        return;
    }
    let right_margin = scale_dpi(24, dpi).clamp(16, 0xFFFF) as u32;
    unsafe {
        SendMessageW(
            edit,
            EM_SETMARGINS,
            EC_RIGHTMARGIN as WPARAM,
            (right_margin << 16) as LPARAM,
        );
    }
}

fn create_child(
    class_name: *const u16,
    text: *const u16,
    style: u32,
    parent: HWND,
    id: i32,
    hinstance: HINSTANCE,
    font: HFONT,
) -> HWND {
    unsafe {
        let hwnd = CreateWindowExW(
            0,
            class_name,
            text,
            WS_CHILD | WS_VISIBLE | style,
            0,
            0,
            10,
            10,
            parent,
            id as isize as HMENU,
            hinstance,
            null(),
        );
        if !hwnd.is_null() && !font.is_null() {
            SendMessageW(hwnd, WM_SETFONT, font as WPARAM, FALSE as LPARAM);
        }
        hwnd
    }
}

fn create_owner_draw_btn(
    text: *const u16,
    parent: HWND,
    id: i32,
    hinstance: HINSTANCE,
    font: HFONT,
) -> HWND {
    let btn = create_child(
        w!("BUTTON"),
        text,
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        parent,
        id,
        hinstance,
        font,
    );
    attach_button_hover(btn);
    btn
}

fn attach_button_hover(btn: HWND) {
    if btn.is_null() {
        return;
    }
    unsafe {
        let prev = SetWindowLongPtrW(btn, GWLP_WNDPROC, button_hover_proc as *const () as isize);
        if prev != 0 {
            let _ = ORIG_BUTTON_PROC.compare_exchange(
                0,
                prev as usize,
                Ordering::Relaxed,
                Ordering::Relaxed,
            );
        }
    }
}

unsafe extern "system" fn button_hover_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            if HOVERED_BTN_HWND.load(Ordering::Relaxed) != hwnd as usize {
                HOVERED_BTN_HWND.store(hwnd as usize, Ordering::Relaxed);
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut tme);
                InvalidateRect(hwnd, null(), FALSE);
            }
        }
        WM_MOUSELEAVE => {
            if HOVERED_BTN_HWND.load(Ordering::Relaxed) == hwnd as usize {
                HOVERED_BTN_HWND.store(0, Ordering::Relaxed);
                InvalidateRect(hwnd, null(), FALSE);
            }
        }
        WM_SETCURSOR => {
            if GetDlgCtrlID(hwnd) == ID_BTN_SEARCH_CLEAR {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                return TRUE as LRESULT;
            }
        }
        WM_ERASEBKGND => return 1,
        _ => {}
    }

    let orig_addr = ORIG_BUTTON_PROC.load(Ordering::Relaxed);
    if orig_addr != 0 {
        let orig: WNDPROC = transmute(orig_addr);
        CallWindowProcW(orig, hwnd, msg, wparam, lparam)
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

/// ListView 轻量子类化：表头浅色自绘、下滑连选与勾选刷、聚合组头点击/双击展开、右键菜单
fn attach_listview_subclass(listview: HWND, main_hwnd: HWND) {
    if listview.is_null() {
        return;
    }
    unsafe {
        SetWindowLongPtrW(listview, GWLP_USERDATA, main_hwnd as isize);
        let prev =
            SetWindowLongPtrW(listview, GWLP_WNDPROC, listview_subclass_proc as *const () as isize);
        if prev != 0 {
            let _ = ORIG_LISTVIEW_PROC.compare_exchange(
                0,
                prev as usize,
                Ordering::Relaxed,
                Ordering::Relaxed,
            );
        }
    }
}

unsafe extern "system" fn listview_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let main_hwnd = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as HWND;
    let state_ptr = if !main_hwnd.is_null() {
        GetWindowLongPtrW(main_hwnd, GWLP_USERDATA) as *mut AppState
    } else {
        null_mut()
    };

    if !state_ptr.is_null() {
        let state = &mut *state_ptr;
        match msg {
            WM_NOTIFY => {
                let nmhdr = lparam as *const NMHDR;
                if !nmhdr.is_null() && (*nmhdr).hwndFrom == state.lv_header {
                    match (*nmhdr).code {
                        NM_CUSTOMDRAW => {
                            let nmcd = lparam as *const NMCUSTOMDRAW;
                            return state.on_header_custom_draw(&*nmcd);
                        }
                        HDN_ITEMCHANGINGW | HDN_TRACKW | HDN_ENDTRACKW | HDN_ITEMCHANGEDW => {
                            let nmh = lparam as *mut NMHEADERW;
                            if !nmh.is_null() && !(*nmh).pitem.is_null() {
                                let col = (*nmh).iItem;
                                if let Some(&min_96) = COL_MIN_WIDTHS_96.get(col as usize) {
                                    let min_w = scale_dpi(min_96, state.dpi);
                                    let item = &mut *(*nmh).pitem;
                                    if (item.mask & HDI_WIDTH) != 0 && item.cxy < min_w {
                                        item.cxy = min_w;
                                        if (*nmhdr).code == HDN_ITEMCHANGINGW {
                                            return TRUE as LRESULT;
                                        }
                                        if matches!(
                                            (*nmhdr).code,
                                            HDN_ENDTRACKW | HDN_ITEMCHANGEDW
                                        ) {
                                            SendMessageW(
                                                hwnd,
                                                LVM_SETCOLUMNWIDTH,
                                                col as WPARAM,
                                                min_w as LPARAM,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            WM_LBUTTONDOWN => {
                let pt = lparam_pt(lparam);
                if state.on_lv_lbutton_down(pt) {
                    return 0;
                }
            }
            WM_LBUTTONDBLCLK => {
                let pt = lparam_pt(lparam);
                if state.on_lv_lbutton_dblclk(pt) {
                    return 0;
                }
            }
            WM_MOUSEMOVE => {
                let pt = lparam_pt(lparam);
                if state.on_lv_mouse_move(pt) {
                    return 0;
                }
            }
            WM_LBUTTONUP => {
                if state.is_dragging() {
                    state.end_drag(true);
                    return 0;
                }
            }
            WM_CAPTURECHANGED => {
                if state.is_dragging() {
                    state.end_drag(false);
                }
            }
            WM_MOUSELEAVE => {
                state.clear_hover_row();
            }
            WM_TIMER if wparam == TIMER_DRAG_SCROLL => {
                state.on_drag_auto_scroll_tick();
                return 0;
            }
            WM_KEYDOWN => {
                if wparam == VK_SPACE as WPARAM {
                    state.toggle_check_for_selected_rows();
                    return 0;
                }
                if wparam == VK_LEFT as WPARAM {
                    if state.on_lv_key_expand_collapse(false) {
                        return 0;
                    }
                }
                if wparam == VK_RIGHT as WPARAM {
                    if state.on_lv_key_expand_collapse(true) {
                        return 0;
                    }
                }
                if wparam == b'A' as WPARAM && (GetKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0
                {
                    state.select_all_rows_highlight();
                    return 0;
                }
            }
            WM_CONTEXTMENU => {
                let mut pt = lparam_pt(lparam);
                if pt.x == -1 && pt.y == -1 {
                    GetCursorPos(&mut pt);
                }
                state.show_context_menu(pt);
                return 0;
            }
            _ => {}
        }
    }

    let orig_addr = ORIG_LISTVIEW_PROC.load(Ordering::Relaxed);
    if orig_addr != 0 {
        let orig: WNDPROC = transmute(orig_addr);
        CallWindowProcW(orig, hwnd, msg, wparam, lparam)
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

impl AppState {
    fn create(hwnd: HWND, debug_priv_enabled: bool) -> Box<Self> {
        let raw_dpi = unsafe { GetDpiForWindow(hwnd) };
        let dpi = if raw_dpi == 0 { 96 } else { raw_dpi };

        enable_light_title_bar(hwnd, COL_BG, COL_BORDER);

        let gdi = GdiResources::new(dpi);
        let icons = IconCache::new(dpi);
        let tray_icon = create_app_tray_icon();
        let auto_rules = AutoEcoRules::load();
        let hinstance = unsafe { GetModuleHandleW(null()) };
        let font = gdi.font_l2;

        // 0. 左侧导航栏按钮 + 托盘常驻入口
        let nav_btn_processes =
            create_owner_draw_btn(w!("进程管理"), hwnd, ID_NAV_PROCESSES, hinstance, font);
        let nav_btn_performance =
            create_owner_draw_btn(w!("性能监控"), hwnd, ID_NAV_PERFORMANCE, hinstance, font);
        let btn_min_tray =
            create_owner_draw_btn(w!("隐藏到托盘"), hwnd, ID_BTN_MIN_TRAY, hinstance, font);

        // 1. 进程页顶部第 1 行：三视角切换 + 隐藏系统 + 弹性搜索栏 + 3 枚 32x32 矢量图标按钮
        let btn_view_grouped =
            create_owner_draw_btn(w!("按软件聚合"), hwnd, ID_VIEW_GROUPED, hinstance, font);
        let btn_view_tree =
            create_owner_draw_btn(w!("进程树"), hwnd, ID_VIEW_TREE, hinstance, font);
        let btn_view_flat =
            create_owner_draw_btn(w!("平铺"), hwnd, ID_VIEW_FLAT, hinstance, font);
        let btn_hide_sys =
            create_owner_draw_btn(w!("隐藏系统"), hwnd, ID_BTN_HIDE_SYS, hinstance, font);
        let btn_file_lock =
            create_owner_draw_btn(w!(""), hwnd, ID_BTN_FILE_LOCK, hinstance, font);

        // 搜索框右侧紧凑圆形一键清空 `×` 按钮（初始隐藏，置顶于 search_edit 之上避免重绘遮挡）
        let btn_search_clear = unsafe {
            let b = CreateWindowExW(
                0,
                w!("BUTTON"),
                w!(""),
                WS_CHILD | WS_CLIPSIBLINGS | BS_OWNERDRAW as u32,
                0,
                0,
                10,
                10,
                hwnd,
                ID_BTN_SEARCH_CLEAR as isize as HMENU,
                hinstance,
                null(),
            );
            if !b.is_null() {
                SendMessageW(b, WM_SETFONT, font as WPARAM, FALSE as LPARAM);
                SetWindowPos(
                    b,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            b
        };
        attach_button_hover(btn_search_clear);

        let search_edit = create_child(
            w!("EDIT"),
            w!(""),
            WS_TABSTOP | WS_CLIPSIBLINGS | ES_AUTOHSCROLL as u32,
            hwnd,
            ID_SEARCH_EDIT,
            hinstance,
            font,
        );
        unsafe {
            let cue = w!("搜索进程名 / 宿主 / 服务名 / 命令行...");
            SendMessageW(search_edit, EM_SETCUEBANNER, 1, cue as LPARAM);
        }
        apply_search_edit_right_margin(search_edit, dpi);

        let btn_refresh = create_owner_draw_btn(w!(""), hwnd, ID_BTN_REFRESH, hinstance, font);
        let btn_pause = create_owner_draw_btn(w!(""), hwnd, ID_BTN_PAUSE, hinstance, font);
        let btn_help = create_owner_draw_btn(w!(""), hwnd, ID_BTN_HELP, hinstance, font);

        // 为极简矢量图标按钮及搜索清空按钮绑定原生 Windows Tooltips（0.3s 悬停弹出中文提示）
        let tooltip_hwnd = create_tooltip_ctrl(hwnd, hinstance);
        bind_tooltip(tooltip_hwnd, hwnd, btn_search_clear, w!("清空搜索 (Esc)"));
        bind_tooltip(tooltip_hwnd, hwnd, btn_file_lock, w!("排查文件被谁占用"));
        bind_tooltip(tooltip_hwnd, hwnd, btn_refresh, w!("立即刷新进程与传感器"));
        bind_tooltip(tooltip_hwnd, hwnd, btn_pause, w!("暂停自动刷新"));
        bind_tooltip(tooltip_hwnd, hwnd, btn_help, w!("快捷操作与框选使用说明"));

        // 2. 进程页第 2 行：7 枚筛选胶囊
        let mut filter_btns = [null_mut(); FILTER_COUNT];
        for (i, mode) in FilterMode::ALL_MODES.iter().enumerate() {
            let label = to_wide(mode.base_label());
            filter_btns[i] = create_owner_draw_btn(
                label.as_ptr(),
                hwnd,
                ID_FILTER_BASE + i as i32,
                hinstance,
                font,
            );
        }

        // 3. 纯白 Fluent 浅色多选 SysListView32
        let listview = create_child(
            WC_LISTVIEWW,
            w!(""),
            WS_TABSTOP | LVS_REPORT | LVS_SHOWSELALWAYS | LVS_SHAREIMAGELISTS,
            hwnd,
            ID_LISTVIEW,
            hinstance,
            font,
        );
        set_window_theme(listview, w!("Explorer"));

        let lv_header = unsafe { SendMessageW(listview, LVM_GETHEADER, 0, 0) as HWND };

        unsafe {
            let ex_style =
                LVS_EX_CHECKBOXES | LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER | LVS_EX_LABELTIP;
            SendMessageW(
                listview,
                LVM_SETEXTENDEDLISTVIEWSTYLE,
                ex_style as WPARAM,
                ex_style as LPARAM,
            );
            SendMessageW(listview, LVM_SETBKCOLOR, 0, COL_CARD as LPARAM);
            SendMessageW(listview, LVM_SETTEXTBKCOLOR, 0, COL_CARD as LPARAM);
            SendMessageW(listview, LVM_SETTEXTCOLOR, 0, COL_TEXT_PRIMARY as LPARAM);
            SendMessageW(
                listview,
                LVM_SETIMAGELIST,
                LVSIL_SMALL as WPARAM,
                icons.himl as LPARAM,
            );
            if icons.state_himl != 0 {
                SendMessageW(
                    listview,
                    LVM_SETIMAGELIST,
                    LVSIL_STATE as WPARAM,
                    icons.state_himl as LPARAM,
                );
            }
        }
        init_listview_columns(listview, dpi);
        attach_listview_subclass(listview, hwnd);

        // 4. 底部悬浮操作坞按钮（左侧浅灰微胶囊 全选/清空；右侧 4 枚协调 Apple 动作按钮）
        let btn_select_all =
            create_owner_draw_btn(w!("全选"), hwnd, ID_BTN_SELECT_ALL, hinstance, font);
        let btn_clear_sel =
            create_owner_draw_btn(w!("清空"), hwnd, ID_BTN_CLEAR_SEL, hinstance, font);
        let btn_eco_on =
            create_owner_draw_btn(w!("开启效率模式"), hwnd, ID_BTN_ECO_ON, hinstance, font);
        let btn_trim_mem =
            create_owner_draw_btn(w!("释放内存"), hwnd, ID_BTN_TRIM_MEM, hinstance, font);
        let btn_more = create_owner_draw_btn(w!("更多 ▾"), hwnd, ID_BTN_MORE, hinstance, font);
        let btn_terminate =
            create_owner_draw_btn(w!("结束 / 停用"), hwnd, ID_BTN_TERMINATE, hinstance, font);

        let collector =
            BackgroundCollector::start(hwnd, debug_priv_enabled, auto_rules.snapshot_set());
        unsafe {
            SetTimer(hwnd, TIMER_AUTO_REFRESH, AUTO_REFRESH_INTERVAL_MS, None);
        }

        let initial_feedback = if debug_priv_enabled {
            String::new()
        } else {
            "提示：未开启 SeDebugPrivilege，部分系统进程受限".to_owned()
        };

        let mut state = Box::new(Self {
            hwnd,
            dpi,
            gdi,
            icons,
            tray_icon,
            in_tray: false,
            rects: LayoutRects::default(),
            active_page: ActivePage::Processes,
            nav_btn_processes,
            nav_btn_performance,
            btn_min_tray,
            btn_view_grouped,
            btn_view_tree,
            btn_view_flat,
            btn_hide_sys,
            btn_file_lock,
            filter_btns,
            search_edit,
            btn_search_clear,
            btn_refresh,
            btn_pause,
            btn_help,
            tooltip_hwnd,
            listview,
            lv_header,
            btn_select_all,
            btn_clear_sel,
            btn_eco_on,
            btn_trim_mem,
            btn_more,
            btn_terminate,
            last_dock_target_count: Cell::new(usize::MAX),
            auto_rules,
            collector,
            initial_cpu_scheduled: false,
            next_tick_id: 0,
            perf: SystemPerfStats::default(),
            perf_history: VecDeque::with_capacity(HISTORY_CAP + 1),
            perf_renderer: PerfPageRenderer::new(),
            perf_tracking_mouse: false,
            all_processes: Vec::new(),
            display_rows: Vec::new(),
            display_icons: Vec::new(),
            view_mode: ViewMode::Flat,
            hide_system_procs: false,
            expanded_groups: HashSet::new(),
            filter_mode: FilterMode::All,
            filter_counts: [usize::MAX; FILTER_COUNT],
            search_query: String::new(),
            sort_col: SortColumn::Memory,
            sort_desc: true,
            auto_refresh_paused: false,
            is_rebuilding: false,
            hover_row: None,
            drag_state: DragState::None,
            drag_scroll_active: false,
            deferred_result: None,
            checked_keys: HashSet::new(),
            selected_rows: HashSet::new(),
            focused_row: None,
            last_feedback: initial_feedback,
            pending_trim: None,
        });

        state.layout();
        state
    }

    fn process_page_controls(&self) -> Vec<HWND> {
        let mut list = Vec::with_capacity(FILTER_COUNT + 16);
        list.extend_from_slice(&self.filter_btns);
        list.extend_from_slice(&[
            self.btn_view_grouped,
            self.btn_view_tree,
            self.btn_view_flat,
            self.btn_hide_sys,
            self.btn_file_lock,
            self.search_edit,
            self.btn_refresh,
            self.btn_pause,
            self.btn_help,
            self.listview,
            self.btn_select_all,
            self.btn_clear_sel,
            self.btn_eco_on,
            self.btn_trim_mem,
            self.btn_more,
            self.btn_terminate,
        ]);
        list
    }

    fn all_child_controls(&self) -> Vec<HWND> {
        let mut list = self.process_page_controls();
        list.push(self.btn_search_clear);
        list.push(self.nav_btn_processes);
        list.push(self.nav_btn_performance);
        list.push(self.btn_min_tray);
        list
    }

    /// 仅当位于进程管理页且搜索框非空时显示右侧圆形 `×` 清空按钮，空文本时自动隐藏保持极简
    fn sync_search_clear_visibility(&self) {
        if self.btn_search_clear.is_null() {
            return;
        }
        let should_show =
            self.active_page == ActivePage::Processes && !self.search_query.is_empty();
        unsafe {
            let is_vis = IsWindowVisible(self.btn_search_clear) != 0;
            if should_show != is_vis {
                if !should_show
                    && HOVERED_BTN_HWND.load(Ordering::Relaxed) == self.btn_search_clear as usize
                {
                    HOVERED_BTN_HWND.store(0, Ordering::Relaxed);
                }
                ShowWindow(
                    self.btn_search_clear,
                    if should_show { SW_SHOW } else { SW_HIDE },
                );
                if should_show {
                    InvalidateRect(self.btn_search_clear, null(), FALSE);
                } else {
                    InvalidateRect(self.search_edit, null(), TRUE);
                }
            }
        }
    }

    fn switch_page(&mut self, target: ActivePage) {
        if self.active_page == target {
            return;
        }
        if self.is_dragging() {
            self.end_drag(false);
        }
        self.perf_renderer.clear_hover();
        if target == ActivePage::Performance {
            self.perf_renderer.mark_dirty();
        }
        self.active_page = target;
        let show_cmd = if target == ActivePage::Processes {
            SW_SHOW
        } else {
            SW_HIDE
        };
        for child in self.process_page_controls() {
            if !child.is_null() {
                unsafe { ShowWindow(child, show_cmd) };
            }
        }
        self.sync_search_clear_visibility();
        unsafe {
            InvalidateRect(self.nav_btn_processes, null(), FALSE);
            InvalidateRect(self.nav_btn_performance, null(), FALSE);
            InvalidateRect(self.hwnd, null(), FALSE);
        }
    }

    fn switch_view_mode(&mut self, mode: ViewMode) {
        if self.view_mode == mode {
            return;
        }
        self.view_mode = mode;
        unsafe {
            InvalidateRect(self.btn_view_grouped, null(), FALSE);
            InvalidateRect(self.btn_view_tree, null(), FALSE);
            InvalidateRect(self.btn_view_flat, null(), FALSE);
        }
        self.rebuild_visible_and_sync();
    }

    fn toggle_hide_system(&mut self) {
        self.hide_system_procs = !self.hide_system_procs;
        let text = if self.hide_system_procs {
            w!("✓ 隐藏系统")
        } else {
            w!("隐藏系统")
        };
        unsafe {
            SetWindowTextW(self.btn_hide_sys, text);
            InvalidateRect(self.btn_hide_sys, null(), FALSE);
        }
        self.update_filter_button_counts();
        self.rebuild_visible_and_sync();
    }

    fn on_dpi_changed(&mut self, new_dpi: u32, suggested_rect: Option<RECT>) {
        let old_dpi = if self.dpi == 0 { 96 } else { self.dpi };
        self.dpi = if new_dpi == 0 { 96 } else { new_dpi };
        self.gdi.recreate_fonts(self.dpi);
        self.icons.rebuild_for_dpi(self.dpi);

        unsafe {
            SendMessageW(
                self.listview,
                LVM_SETIMAGELIST,
                LVSIL_SMALL as WPARAM,
                self.icons.himl as LPARAM,
            );
            if self.icons.state_himl != 0 {
                SendMessageW(
                    self.listview,
                    LVM_SETIMAGELIST,
                    LVSIL_STATE as WPARAM,
                    self.icons.state_himl as LPARAM,
                );
            }
        }

        for child in self.all_child_controls() {
            if !child.is_null() {
                unsafe {
                    SendMessageW(child, WM_SETFONT, self.gdi.font_l2 as WPARAM, TRUE as LPARAM);
                }
            }
        }

        for col in 0..COL_COUNT as i32 {
            unsafe {
                let cur_w = SendMessageW(self.listview, LVM_GETCOLUMNWIDTH, col as WPARAM, 0) as i32;
                if cur_w > 0 {
                    let scaled_w = ((cur_w as i64 * self.dpi as i64) / old_dpi as i64) as i32;
                    SendMessageW(
                        self.listview,
                        LVM_SETCOLUMNWIDTH,
                        col as WPARAM,
                        scaled_w.max(48) as LPARAM,
                    );
                }
            }
        }

        if let Some(r) = suggested_rect {
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
        self.layout();
        self.perf_renderer.mark_dirty();
        self.rebuild_visible_and_sync();
        unsafe { InvalidateRect(self.hwnd, null(), TRUE) };
    }

    /// Apple Sonoma 双页布局：左侧 164px 导航与常驻硬件卡片 + 右侧极简宽敞主区域
    fn layout(&mut self) {
        let mut rc: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetClientRect(self.hwnd, &mut rc) };
        let w = (rc.right - rc.left).max(520);
        let h = (rc.bottom - rc.top).max(380);

        let d = self.dpi;
        let nav_w = scale_dpi(164, d);
        let nav_pad = scale_dpi(10, d);
        let nav_btn_h = scale_dpi(34, d);
        let tray_btn_h = scale_dpi(28, d);
        let mini_h = scale_dpi(186, d);

        let pad = scale_dpi(14, d);
        let btn_gap = scale_dpi(6, d);

        let content_x = nav_w + pad;
        let content_w = (w - content_x - pad).max(200);

        let row1_h = scale_dpi(32, d);
        let row2_h = scale_dpi(26, d);
        let detail_h = scale_dpi(22, d);
        let dock_h = scale_dpi(46, d);
        let dock_pad_x = scale_dpi(10, d);
        let action_h = scale_dpi(30, d);

        let y_row1 = pad;
        let y_row2 = y_row1 + row1_h + scale_dpi(8, d);
        let y_list_card = y_row2 + row2_h + scale_dpi(8, d);

        let y_dock = h - pad - dock_h;
        let y_actions = y_dock + (dock_h - action_h) / 2;
        let y_detail_card = y_dock - scale_dpi(6, d) - detail_h;
        let list_card_h = (y_detail_card - scale_dpi(6, d) - y_list_card).max(scale_dpi(180, d));

        // 底部悬浮操作坞左右分区计算
        let w_sel_all = scale_dpi(50, d);
        let w_clr_sel = scale_dpi(50, d);
        let w_eco_on = scale_dpi(106, d);
        let w_trim_mem = scale_dpi(106, d);
        let w_more = scale_dpi(84, d);
        let w_term = scale_dpi(96, d);
        let dock_left_end = content_x + dock_pad_x + w_sel_all + scale_dpi(6, d) + w_clr_sel;
        let right_total = w_eco_on + w_trim_mem + w_more + w_term + btn_gap * 3;
        let rx_start = (content_x + content_w - dock_pad_x - right_total)
            .max(dock_left_end + scale_dpi(96, d));
        let badge_rect = RECT {
            left: dock_left_end + scale_dpi(10, d),
            top: y_dock + scale_dpi(4, d),
            right: (rx_start - scale_dpi(8, d)).max(dock_left_end + scale_dpi(70, d)),
            bottom: y_dock + dock_h - scale_dpi(4, d),
        };

        // 第 1 行：macOS 连体分段控制器 + 隐藏系统 + 弹性搜索栏 + 4 枚 32x32 矢量图标按钮（锁/刷新/暂停/帮助）
        let seg_pad = scale_dpi(2, d);
        let w_v_grp = scale_dpi(84, d);
        let w_v_tree = scale_dpi(58, d);
        let w_v_flat = scale_dpi(46, d);
        let seg_total_w = w_v_grp + w_v_tree + w_v_flat + seg_pad * 2;
        let w_hide_sys = scale_dpi(82, d);
        let icon_btn_sz = row1_h; // 严格统一 32×32（按 DPI 缩放）
        let icon_gap = scale_dpi(8, d); // 4 枚图标按钮间保持舒适 8px 呼吸间距
        let search_right_gap = scale_dpi(12, d); // 搜索框右侧预留充足呼吸留白
        let w_lock = icon_btn_sz;
        let w_refresh = icon_btn_sz;
        let w_pause = icon_btn_sz;
        let w_help = icon_btn_sz;

        let left_tools_w = seg_total_w + btn_gap + w_hide_sys + btn_gap;
        let right_tools_w = search_right_gap + w_lock + w_refresh + w_pause + w_help + icon_gap * 3;
        let search_x = content_x + left_tools_w;
        let search_card_w = (content_w - left_tools_w - right_tools_w).max(scale_dpi(110, d));

        let mini_top = (h - mini_h - pad).max(pad + nav_btn_h * 2 + tray_btn_h + scale_dpi(28, d));
        let tray_btn_y = mini_top - tray_btn_h - scale_dpi(8, d);

        self.rects = LayoutRects {
            sidebar_x_sep: nav_w,
            sidebar_mini_card: RECT {
                left: nav_pad,
                top: mini_top,
                right: nav_w - nav_pad,
                bottom: h - pad,
            },
            content_area: RECT {
                left: nav_w + 1,
                top: 0,
                right: w,
                bottom: h,
            },
            view_segment_track: RECT {
                left: content_x,
                top: y_row1,
                right: content_x + seg_total_w,
                bottom: y_row1 + row1_h,
            },
            search_card: RECT {
                left: search_x,
                top: y_row1,
                right: search_x + search_card_w,
                bottom: y_row1 + row1_h,
            },
            list_card: RECT {
                left: content_x,
                top: y_list_card,
                right: content_x + content_w,
                bottom: y_list_card + list_card_h,
            },
            detail_card: RECT {
                left: content_x,
                top: y_detail_card,
                right: content_x + content_w,
                bottom: y_detail_card + detail_h,
            },
            action_dock_card: RECT {
                left: content_x,
                top: y_dock,
                right: content_x + content_w,
                bottom: y_dock + dock_h,
            },
            dock_badge_rect: badge_rect,
        };

        let mut hdwp = unsafe { BeginDeferWindowPos(34) };
        let mut place = |hwnd: HWND, x: i32, y: i32, cx: i32, cy: i32| {
            if !hwnd.is_null() && !hdwp.is_null() {
                hdwp = unsafe {
                    DeferWindowPos(
                        hdwp,
                        hwnd,
                        null_mut(),
                        x,
                        y,
                        cx.max(10),
                        cy.max(10),
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    )
                };
            }
        };

        // 左侧 macOS 导航栏
        let nav_btn_w = nav_w - nav_pad * 2;
        place(self.nav_btn_processes, nav_pad, pad, nav_btn_w, nav_btn_h);
        place(
            self.nav_btn_performance,
            nav_pad,
            pad + nav_btn_h + scale_dpi(5, d),
            nav_btn_w,
            nav_btn_h,
        );
        place(self.btn_min_tray, nav_pad, tray_btn_y, nav_btn_w, tray_btn_h);

        // 第 1 行左侧：连体分段控制器 + 隐藏系统
        let seg_inner_h = (row1_h - seg_pad * 2).max(16);
        let seg_inner_y = y_row1 + seg_pad;
        let mut sx = content_x + seg_pad;
        place(self.btn_view_grouped, sx, seg_inner_y, w_v_grp, seg_inner_h);
        sx += w_v_grp;
        place(self.btn_view_tree, sx, seg_inner_y, w_v_tree, seg_inner_h);
        sx += w_v_tree;
        place(self.btn_view_flat, sx, seg_inner_y, w_v_flat, seg_inner_h);
        place(
            self.btn_hide_sys,
            content_x + seg_total_w + btn_gap,
            y_row1,
            w_hide_sys,
            row1_h,
        );

        // 第 1 行中间：macOS 浅灰圆角搜索框（左侧预留矢量放大镜图标，右侧预留 18×18 圆形一键清空 `×` 按钮）
        let search_pad_l = scale_dpi(28, d);
        let search_pad_r = scale_dpi(7, d);
        let clear_sz = scale_dpi(18, d);
        let search_inner_h = scale_dpi(20, d);
        let search_inner_y = y_row1 + (row1_h - search_inner_h) / 2;
        let clear_x =
            (search_x + search_card_w - search_pad_r - clear_sz).max(search_x + search_pad_l);
        let clear_y = y_row1 + (row1_h - clear_sz) / 2;
        place(
            self.search_edit,
            search_x + search_pad_l,
            search_inner_y,
            (search_card_w - search_pad_l - search_pad_r).max(40),
            search_inner_h,
        );
        place(self.btn_search_clear, clear_x, clear_y, clear_sz, clear_sz);

        // 第 1 行右侧：查占用 + 刷新 + 暂停 + 帮助(?)（严格统一 32px 方阵与 8px 舒适间距）
        let mut rtx = search_x + search_card_w + search_right_gap;
        place(self.btn_file_lock, rtx, y_row1, w_lock, row1_h);
        rtx += w_lock + icon_gap;
        place(self.btn_refresh, rtx, y_row1, w_refresh, row1_h);
        rtx += w_refresh + icon_gap;
        place(self.btn_pause, rtx, y_row1, w_pause, row1_h);
        rtx += w_pause + icon_gap;
        place(self.btn_help, rtx, y_row1, w_help, row1_h);

        // 第 2 行：7 枚无边框 Apple Tab 筛选标签（精简短文案）
        const FILTER_WEIGHTS: [i32; FILTER_COUNT] = [10, 14, 10, 12, 13, 11, 11];
        let total_weight: i32 = FILTER_WEIGHTS.iter().sum();
        let avail_filter_w = content_w - btn_gap * (FILTER_COUNT as i32 - 1);
        let mut fx = content_x;
        for (i, &btn) in self.filter_btns.iter().enumerate() {
            let bw = if i + 1 == FILTER_COUNT {
                (content_x + content_w) - fx
            } else {
                (avail_filter_w * FILTER_WEIGHTS[i]) / total_weight
            };
            place(btn, fx, y_row2, bw, row2_h);
            fx += bw + btn_gap;
        }

        // 中间列表区
        place(
            self.listview,
            content_x + 1,
            y_list_card + 1,
            content_w - 2,
            list_card_h - 2,
        );

        // 底部悬浮操作坞：左侧浅灰微胶囊 全选 / 清空 + 蓝底计数徽章；右侧 4 枚协调 Apple 操作按钮
        let left_specs = [(self.btn_select_all, w_sel_all), (self.btn_clear_sel, w_clr_sel)];
        let right_specs = [
            (self.btn_eco_on, w_eco_on),
            (self.btn_trim_mem, w_trim_mem),
            (self.btn_more, w_more),
            (self.btn_terminate, w_term),
        ];

        let mut lx = content_x + dock_pad_x;
        for (btn, bw) in left_specs {
            place(btn, lx, y_actions, bw, action_h);
            lx += bw + scale_dpi(6, d);
        }

        let mut rx = rx_start;
        for (btn, bw) in right_specs {
            place(btn, rx, y_actions, bw, action_h);
            rx += bw + btn_gap;
        }

        if !hdwp.is_null() {
            unsafe { EndDeferWindowPos(hdwp) };
        }
        apply_search_edit_right_margin(self.search_edit, d);
        // 根据列表客户区精确减去垂直滚动条宽度自适应分配全部 7 列，彻底根治最右侧“已运行”列裁切！
        self.fit_listview_columns();
        self.perf_renderer.mark_dirty();
        unsafe { InvalidateRect(self.hwnd, null(), FALSE) };
    }

    fn fit_listview_columns(&self) {
        if self.listview.is_null() {
            return;
        }
        let d = self.dpi;
        let vscroll_w = unsafe { GetSystemMetrics(SM_CXVSCROLL) }.max(scale_dpi(17, d));
        let inner_w = self.rects.list_card.right - self.rects.list_card.left - 2;

        // 优先锁定右侧 4 枚数值列与状态列的舒适宽度，彻底杜绝 CPU % 变成 `C...` / `0....`
        let w_cpu = scale_dpi(76, d).max(scale_dpi(COL_MIN_WIDTHS_96[COL_CPU as usize], d));
        let w_mem = scale_dpi(98, d).max(scale_dpi(COL_MIN_WIDTHS_96[COL_MEM as usize], d));
        let w_disk = scale_dpi(92, d).max(scale_dpi(COL_MIN_WIDTHS_96[COL_DISK as usize], d));
        let w_uptime = scale_dpi(74, d).max(scale_dpi(COL_MIN_WIDTHS_96[COL_UPTIME as usize], d));
        let w_status = scale_dpi(138, d).max(scale_dpi(COL_MIN_WIDTHS_96[COL_STATUS as usize], d));
        let fixed_sum = w_status + w_cpu + w_mem + w_disk + w_uptime;

        let min_name = scale_dpi(COL_MIN_WIDTHS_96[COL_NAME as usize], d);
        let min_desc = scale_dpi(COL_MIN_WIDTHS_96[COL_DESC as usize], d);
        let avail = (inner_w - vscroll_w - 4).max(fixed_sum + min_name + min_desc);

        let flex = (avail - fixed_sum).max(min_name + min_desc);
        let max_name = (flex - min_desc).max(min_name);
        let w_name = ((flex * 40) / 100).clamp(min_name, scale_dpi(310, d).min(max_name));
        let w_desc = (avail - fixed_sum - w_name).max(min_desc);

        let widths = [w_name, w_status, w_desc, w_cpu, w_mem, w_disk, w_uptime];
        for (col, &cw) in widths.iter().enumerate() {
            unsafe {
                SendMessageW(self.listview, LVM_SETCOLUMNWIDTH, col as WPARAM, cw as LPARAM);
            }
        }
    }

    fn show_help_dialog(&self) {
        let guide = "【快捷操作与多选指南】\r\n\r\n\
            • 单击行：高亮选中并在底部查看路径/命令行/规则摘要\r\n\
            • 双击行：直接切换该行的 ☑ 勾选状态（自动跳过核心保护）\r\n\
            • 按住左键拖动：淡蓝框选矩形，松开后叠加批量勾选（保留已有勾选）\r\n\
            • 左侧方框列拖动：快速连续打勾或取消勾选\r\n\
            • 单击 ▶/▼ 或按 ← / →：展开/折叠软件聚合组\r\n\
            • Space / Ctrl+A / F5：批量切换勾选 / 全选列表 / 立即刷新\r\n\
            • 右键菜单 / 底部「更多 ⋯」：恢复常规模式、挂起/恢复、自动效率规则、禁用自启、结束进程树";
        let wide = to_wide(guide);
        unsafe {
            MessageBoxW(
                self.hwnd,
                wide.as_ptr(),
                w!("操作指南"),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }

    fn show_more_actions_menu(&mut self) {
        let mut rc: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetWindowRect(self.btn_more, &mut rc) };
        let primary_proc = self.focused_single_process().cloned();
        let auto_rule_active = primary_proc
            .as_ref()
            .map(|p| self.auto_rules.contains(&p.name))
            .unwrap_or(false);
        let auto_rule_label = match &primary_proc {
            Some(p) if auto_rule_active => format!("取消自动效率规则 ({})", p.name),
            Some(p) => format!("每次启动自动开启效率模式 ({})", p.name),
            None => "每次启动自动开启效率模式".to_owned(),
        };
        let startup_info = primary_proc
            .as_ref()
            .and_then(|p| p.startup_match.clone());
        let startup_label = match &startup_info {
            Some(m) => format!("禁用开机自启 (可逆) — {}", m.source_label),
            None => "禁用开机自启 (当前项无自启记录)".to_owned(),
        };

        unsafe {
            let hmenu = CreatePopupMenu();
            if hmenu.is_null() {
                return;
            }
            AppendMenuW(hmenu, MF_STRING, ID_CTX_ECO_OFF as usize, w!("恢复常规模式"));
            AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
            AppendMenuW(hmenu, MF_STRING, ID_CTX_SUSPEND as usize, w!("挂起进程"));
            AppendMenuW(hmenu, MF_STRING, ID_CTX_RESUME as usize, w!("恢复进程"));
            AppendMenuW(hmenu, MF_SEPARATOR, 0, null());

            let auto_w = to_wide(&auto_rule_label);
            let auto_flags = MF_STRING
                | if auto_rule_active { MF_CHECKED } else { 0 }
                | if primary_proc.is_none() { MF_GRAYED } else { 0 };
            AppendMenuW(hmenu, auto_flags, ID_CTX_TOGGLE_AUTO_ECO as usize, auto_w.as_ptr());

            let start_w = to_wide(&startup_label);
            let start_flags = MF_STRING | if startup_info.is_none() { MF_GRAYED } else { 0 };
            AppendMenuW(hmenu, start_flags, ID_CTX_DISABLE_STARTUP as usize, start_w.as_ptr());

            AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
            AppendMenuW(
                hmenu,
                MF_STRING,
                ID_CTX_TERMINATE_TREE as usize,
                w!("结束整个进程树..."),
            );

            let cmd = TrackPopupMenuEx(
                hmenu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD | TPM_NONOTIFY,
                rc.left,
                rc.top - scale_dpi(4, self.dpi),
                self.hwnd,
                null(),
            ) as u32;
            DestroyMenu(hmenu);

            match cmd {
                ID_CTX_ECO_OFF => self.run_batch_action(BatchAction::DisableEcoMode),
                ID_CTX_SUSPEND => self.run_batch_action(BatchAction::Suspend),
                ID_CTX_RESUME => self.run_batch_action(BatchAction::Resume),
                ID_CTX_TOGGLE_AUTO_ECO => {
                    if let Some(p) = primary_proc {
                        self.toggle_auto_eco_rule(&p);
                    }
                }
                ID_CTX_DISABLE_STARTUP => {
                    if let Some(m) = startup_info {
                        self.run_disable_startup(&m);
                    }
                }
                ID_CTX_TERMINATE_TREE => self.run_terminate_process_tree(),
                _ => {}
            }
        }
    }

    fn show_pawnio_setup_dialog(&mut self) {
        let guide = format_pawnio_setup_guide(self.perf.pawnio_status);
        let wide = to_wide(&guide);
        let choice = unsafe {
            MessageBoxW(
                self.hwnd,
                wide.as_ptr(),
                w!("配置 PawnIO 启用 CPU 封装温度"),
                MB_YESNO | MB_ICONINFORMATION,
            )
        };
        if choice == IDYES {
            if copy_text_to_clipboard(self.hwnd, "winget install namazso.PawnIO") {
                self.last_feedback =
                    "已复制 `winget install namazso.PawnIO` 到剪贴板，安装并放入 .bin 模块后点击刷新即可".to_owned();
                self.update_status_bar();
            }
        }
        self.collector.retry_pawnio_and_refresh();
    }

    fn open_pawnio_module_dir(&mut self) {
        let dir = preferred_module_directory();
        if open_directory_in_explorer(&dir) {
            self.last_feedback = format!(
                "已打开 PawnIO 模块目录：{}（拖入 .bin 后点顶部刷新图标即可生效）",
                dir.display()
            );
        } else {
            self.last_feedback = format!("无法打开目录：{}", dir.display());
        }
        self.update_status_bar();
    }

    /// 计算左下角常驻硬件卡片内“配置温度”微标按钮的窗口客户区矩形（当未检测到 CPU 温度时可点击）
    fn sidebar_pawnio_pill_client_rect(&self) -> Option<RECT> {
        if self.perf.cpu_temp_c.is_some() {
            return None;
        }
        let card = self.rects.sidebar_mini_card;
        let cw = card.right - card.left;
        let ch = card.bottom - card.top;
        if cw <= 60 || ch <= 80 {
            return None;
        }
        let d = self.dpi;
        let px = scale_dpi(12, d);
        let py = scale_dpi(11, d);
        let row2_y = py + scale_dpi(20, d);
        let pill_w = scale_dpi(54, d).min((cw - px * 2) / 2 + scale_dpi(12, d));
        let pill_h = scale_dpi(17, d);
        Some(RECT {
            left: card.right - px - pill_w,
            top: card.top + row2_y,
            right: card.right - px,
            bottom: card.top + row2_y + pill_h,
        })
    }

    // ===== 托盘最小化常驻与自我瘦身 =====
    fn build_tray_nid(&self) -> NOTIFYICONDATAW {
        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.hwnd;
        nid.uID = TRAY_ICON_ID;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_APP_TRAY;
        nid.hIcon = self.tray_icon;

        let tip = format!(
            "极简智能任务管理器 | CPU {:.1}% | 内存 {}%",
            self.perf.cpu_percent, self.perf.mem_load_percent
        );
        let max_chars = nid.szTip.len().saturating_sub(1);
        for (dst, src) in nid
            .szTip
            .iter_mut()
            .zip(tip.encode_utf16().take(max_chars))
        {
            *dst = src;
        }
        nid
    }

    fn hide_to_tray(&mut self) {
        if self.in_tray {
            return;
        }
        let nid = self.build_tray_nid();
        if unsafe { Shell_NotifyIconW(NIM_ADD, &nid) } == FALSE {
            self.last_feedback = "创建系统托盘图标失败".to_owned();
            self.update_status_bar();
            return;
        }
        self.in_tray = true;
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
            SetTimer(self.hwnd, TIMER_AUTO_REFRESH, TRAY_REFRESH_INTERVAL_MS, None);
        }
        // 隐藏到托盘期间压低自身工作集内存
        trim_self_working_set();
    }

    fn update_tray_tooltip(&self) {
        if !self.in_tray {
            return;
        }
        let mut nid = self.build_tray_nid();
        nid.uFlags = NIF_TIP;
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    fn remove_tray_icon(&mut self) {
        if !self.in_tray {
            return;
        }
        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.hwnd;
        nid.uID = TRAY_ICON_ID;
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &nid);
        }
        self.in_tray = false;
    }

    fn restore_from_tray(&mut self) {
        self.remove_tray_icon();
        unsafe {
            SetTimer(self.hwnd, TIMER_AUTO_REFRESH, AUTO_REFRESH_INTERVAL_MS, None);
            ShowWindow(self.hwnd, SW_SHOW);
            ShowWindow(self.hwnd, SW_RESTORE);
            SetForegroundWindow(self.hwnd);
        }
        self.perf_renderer.mark_dirty();
        self.update_filter_button_counts();
        self.rebuild_visible_and_sync();
        self.collector.request_refresh();
        unsafe { InvalidateRect(self.hwnd, null(), FALSE) };
    }

    fn on_tray_notify(&mut self, lparam: LPARAM) {
        let ev = (lparam as u32) & 0xFFFF;
        match ev {
            WM_LBUTTONUP | WM_LBUTTONDBLCLK => self.restore_from_tray(),
            WM_RBUTTONUP | WM_CONTEXTMENU => unsafe {
                let hmenu = CreatePopupMenu();
                if hmenu.is_null() {
                    return;
                }
                AppendMenuW(hmenu, MF_STRING, ID_TRAY_SHOW as usize, w!("显示主窗口"));
                AppendMenuW(
                    hmenu,
                    MF_STRING,
                    ID_TRAY_TRIM_SELF as usize,
                    w!("立即压缩自身内存"),
                );
                AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
                AppendMenuW(hmenu, MF_STRING, ID_TRAY_EXIT as usize, w!("退出程序"));

                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                SetForegroundWindow(self.hwnd);
                let cmd = TrackPopupMenuEx(
                    hmenu,
                    TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
                    pt.x,
                    pt.y,
                    self.hwnd,
                    null(),
                ) as u32;
                PostMessageW(self.hwnd, WM_NULL, 0, 0);
                DestroyMenu(hmenu);

                match cmd {
                    ID_TRAY_SHOW => self.restore_from_tray(),
                    ID_TRAY_TRIM_SELF => trim_self_working_set(),
                    ID_TRAY_EXIT => {
                        self.remove_tray_icon();
                        DestroyWindow(self.hwnd);
                    }
                    _ => {}
                }
            },
            _ => {}
        }
    }

    // ===== 查文件占用（File Lock，动态 rstrtmgr.dll + comdlg32.dll） =====
    fn on_check_file_lock(&mut self) {
        let Some(file_path) = pick_file_dialog(self.hwnd) else {
            return;
        };

        match find_file_lockers(&file_path) {
            Err(err) => {
                let msg = to_wide(&format!("排查文件占用失败：\r\n{err}"));
                unsafe {
                    MessageBoxW(
                        self.hwnd,
                        msg.as_ptr(),
                        w!("查文件占用"),
                        MB_OK | MB_ICONWARNING,
                    );
                }
            }
            Ok(lockers) if lockers.is_empty() => {
                let msg = to_wide(&format!(
                    "未检测到常规用户态进程正在锁定此文件：\r\n{file_path}\r\n\r\n（提示：若仍无法删除，可能是内核/驱动或目录句柄占用）"
                ));
                unsafe {
                    MessageBoxW(
                        self.hwnd,
                        msg.as_ptr(),
                        w!("查文件占用"),
                        MB_OK | MB_ICONINFORMATION,
                    );
                }
            }
            Ok(lockers) => {
                let mut detail = format!(
                    "检测到 {} 个进程正在占用文件：\r\n{}\r\n\r\n",
                    lockers.len(),
                    file_path
                );
                let mut locker_pids: HashSet<u32> = HashSet::new();
                for lk in &lockers {
                    locker_pids.insert(lk.pid);
                    let extra = self
                        .all_processes
                        .iter()
                        .find(|p| p.pid == lk.pid)
                        .map(|p| format!(" [{} · {:.1} MB]", p.name, p.working_set_mb))
                        .unwrap_or_default();
                    let svc = if lk.service_name.is_empty() {
                        String::new()
                    } else {
                        format!(" (服务: {})", lk.service_name)
                    };
                    detail.push_str(&format!(
                        "  • {} (PID {}){}{}\r\n",
                        lk.app_name, lk.pid, extra, svc
                    ));
                }
                detail.push_str("\r\n是否立即在进程列表中定位并勾选这些进程？");

                let wide = to_wide(&detail);
                let choice = unsafe {
                    MessageBoxW(
                        self.hwnd,
                        wide.as_ptr(),
                        w!("发现占用进程"),
                        MB_YESNO | MB_ICONINFORMATION,
                    )
                };
                if choice == IDYES {
                    self.locate_and_check_pids(&locker_pids);
                }
            }
        }
    }

    fn locate_and_check_pids(&mut self, pids: &HashSet<u32>) {
        // 切换至平铺全量视图并清空筛选/搜索，确保占用进程立即可见
        self.view_mode = ViewMode::Flat;
        self.hide_system_procs = false;
        self.filter_mode = FilterMode::All;
        self.search_query.clear();
        self.sync_search_clear_visibility();
        unsafe {
            SUPPRESS_SEARCH_CHANGE.store(true, Ordering::Relaxed);
            SetWindowTextW(self.search_edit, w!(""));
            SUPPRESS_SEARCH_CHANGE.store(false, Ordering::Relaxed);
            SetWindowTextW(self.btn_hide_sys, w!("隐藏系统"));
            InvalidateRect(self.btn_view_grouped, null(), FALSE);
            InvalidateRect(self.btn_view_tree, null(), FALSE);
            InvalidateRect(self.btn_view_flat, null(), FALSE);
            InvalidateRect(self.btn_hide_sys, null(), FALSE);
            for &b in &self.filter_btns {
                InvalidateRect(b, null(), FALSE);
            }
        }

        self.checked_keys.clear();
        self.selected_rows.clear();
        self.focused_row = None;

        let self_pid = std::process::id();
        let mut matched = 0usize;
        for p in &self.all_processes {
            if pids.contains(&p.pid) {
                matched += 1;
                let key = p.key();
                if p.pid != self_pid && !is_core_protected(p.tags) {
                    self.checked_keys.insert(key);
                }
                self.selected_rows.insert(RowId::Process(key));
                if self.focused_row.is_none() {
                    self.focused_row = Some(RowId::Process(key));
                }
            }
        }

        self.update_filter_button_counts();
        self.rebuild_visible_and_sync();

        if let Some(ref target_id) = self.focused_row {
            if let Some(row_idx) = self
                .display_rows
                .iter()
                .position(|r| &r.row_id(&self.all_processes) == target_id)
            {
                unsafe {
                    SendMessageW(
                        self.listview,
                        LVM_ENSUREVISIBLE,
                        row_idx as WPARAM,
                        FALSE as LPARAM,
                    );
                }
            }
        }

        self.last_feedback = format!(
            "已定位占用文件的 {} 个进程（已自动勾选非保护项，可直接点击下方按钮安全结束）",
            matched
        );
        self.update_status_bar();
        unsafe { InvalidateRect(self.hwnd, &self.rects.detail_card, FALSE) };
    }

    /// 从性能详情页 Top 5 榜单双击直接跳转到“进程管理”页并高亮滚动定位目标进程
    fn jump_to_process(&mut self, pid: u32, name: &str) {
        self.switch_page(ActivePage::Processes);

        let mut ui_filter_changed = false;
        if self.filter_mode != FilterMode::All {
            self.filter_mode = FilterMode::All;
            ui_filter_changed = true;
        }
        if !self.search_query.is_empty() {
            self.search_query.clear();
            self.sync_search_clear_visibility();
            SUPPRESS_SEARCH_CHANGE.store(true, Ordering::Relaxed);
            unsafe { SetWindowTextW(self.search_edit, w!("")) };
            SUPPRESS_SEARCH_CHANGE.store(false, Ordering::Relaxed);
        }

        let target_idx = self.all_processes.iter().position(|p| p.pid == pid);
        if let Some(idx) = target_idx {
            let target_proc = &self.all_processes[idx];
            if self.hide_system_procs && is_system_hidden_proc(target_proc) {
                self.hide_system_procs = false;
                unsafe {
                    SetWindowTextW(self.btn_hide_sys, w!("隐藏系统"));
                    InvalidateRect(self.btn_hide_sys, null(), FALSE);
                }
            }

            let key = target_proc.key();
            let target_row_id = RowId::Process(key);
            self.selected_rows.clear();
            self.selected_rows.insert(target_row_id.clone());
            self.focused_row = Some(target_row_id.clone());

            if ui_filter_changed {
                unsafe {
                    for &b in &self.filter_btns {
                        InvalidateRect(b, null(), FALSE);
                    }
                }
            }

            self.update_filter_button_counts();
            self.rebuild_visible_and_sync();

            // 若当前处于“按软件聚合”且所属分组折叠，自动展开该分组使目标子进程立即可见
            let mut row_pos = self
                .display_rows
                .iter()
                .position(|r| r.row_id(&self.all_processes) == target_row_id);
            if row_pos.is_none() && self.view_mode == ViewMode::Grouped {
                let parent_group_key = self.display_rows.iter().find_map(|r| match r {
                    DisplayRow::GroupHeader {
                        group_key,
                        member_indices,
                        ..
                    } if member_indices.contains(&idx) => Some(group_key.clone()),
                    _ => None,
                });
                if let Some(gk) = parent_group_key {
                    self.expanded_groups.insert(gk);
                    self.rebuild_visible_and_sync();
                    row_pos = self
                        .display_rows
                        .iter()
                        .position(|r| r.row_id(&self.all_processes) == target_row_id);
                }
            }

            if let Some(row_idx) = row_pos {
                unsafe {
                    SendMessageW(
                        self.listview,
                        LVM_ENSUREVISIBLE,
                        row_idx as WPARAM,
                        FALSE as LPARAM,
                    );
                    SetFocus(self.listview);
                }
            }

            self.last_feedback = format!("已从性能页定位到 {} (PID {})", name, pid);
        } else {
            self.last_feedback = format!("进程 {} (PID {}) 已退出或暂不可见", name, pid);
        }

        self.update_status_bar();
        unsafe { InvalidateRect(self.hwnd, &self.rects.detail_card, FALSE) };
    }

    // ===== 行/组勾选辅助 =====
    fn row_actionable_keys(&self, row: &DisplayRow) -> Vec<ProcessKey> {
        let self_pid = std::process::id();
        match row {
            DisplayRow::ProcessItem { proc_idx, .. } => {
                let p = &self.all_processes[*proc_idx];
                if p.pid != self_pid && !is_core_protected(p.tags) {
                    vec![p.key()]
                } else {
                    Vec::new()
                }
            }
            DisplayRow::GroupHeader { member_indices, .. } => member_indices
                .iter()
                .map(|&idx| &self.all_processes[idx])
                .filter(|p| p.pid != self_pid && !is_core_protected(p.tags))
                .map(ProcessInfo::key)
                .collect(),
        }
    }

    fn is_row_checked(&self, row: &DisplayRow) -> bool {
        let keys = self.row_actionable_keys(row);
        !keys.is_empty() && keys.iter().all(|k| self.checked_keys.contains(k))
    }

    fn set_row_checked(&mut self, row_idx: usize, checked: bool) {
        let Some(row) = self.display_rows.get(row_idx) else {
            return;
        };
        let keys = self.row_actionable_keys(row);
        for k in keys {
            if checked {
                self.checked_keys.insert(k);
            } else {
                self.checked_keys.remove(&k);
            }
        }
    }

    fn toggle_group_expand(&mut self, group_key: &str) {
        if !self.expanded_groups.remove(group_key) {
            self.expanded_groups.insert(group_key.to_owned());
        }
        self.rebuild_visible_and_sync();
    }

    // ===== 鼠标下滑连选 / 勾选刷多选引擎 =====
    #[inline]
    fn is_dragging(&self) -> bool {
        !matches!(self.drag_state, DragState::None)
    }

    fn header_height(&self) -> i32 {
        if self.lv_header.is_null() {
            return scale_dpi(26, self.dpi);
        }
        let mut rc: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetClientRect(self.lv_header, &mut rc) };
        (rc.bottom - rc.top).max(scale_dpi(22, self.dpi))
    }

    fn hit_test_row(&self, pt: POINT) -> i32 {
        let mut hti: LVHITTESTINFO = unsafe { std::mem::zeroed() };
        hti.pt = pt;
        unsafe {
            SendMessageW(
                self.listview,
                LVM_HITTEST,
                0,
                (&mut hti as *mut LVHITTESTINFO) as LPARAM,
            ) as i32
        }
    }

    fn row_under_y_clamped(&self, y: i32) -> Option<i32> {
        let count = self.display_rows.len() as i32;
        if count <= 0 {
            return None;
        }
        let hdr_h = self.header_height();
        let top_idx = unsafe { SendMessageW(self.listview, LVM_GETTOPINDEX, 0, 0) as i32 };
        if y < hdr_h {
            return Some(top_idx.clamp(0, count - 1));
        }

        let mut lv_rc: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetClientRect(self.listview, &mut lv_rc) };
        if y >= lv_rc.bottom {
            let per_page =
                unsafe { SendMessageW(self.listview, LVM_GETCOUNTPERPAGE, 0, 0) as i32 }.max(1);
            return Some((top_idx + per_page - 1).clamp(0, count - 1));
        }

        let hit = self.hit_test_row(POINT {
            x: scale_dpi(40, self.dpi),
            y,
        });
        if hit >= 0 && hit < count {
            Some(hit)
        } else {
            let row_h = self.icons.row_h.max(20);
            let approx = top_idx + (y - hdr_h) / row_h;
            Some(approx.clamp(0, count - 1))
        }
    }

    fn row_checkbox_right_x(&self, row: i32) -> i32 {
        let mut icon_rc: RECT = unsafe { std::mem::zeroed() };
        icon_rc.left = LVIR_ICON as i32;
        unsafe {
            if SendMessageW(
                self.listview,
                LVM_GETITEMRECT,
                row as WPARAM,
                (&mut icon_rc as *mut RECT) as LPARAM,
            ) != 0
            {
                icon_rc.left
            } else {
                scale_dpi(28, self.dpi)
            }
        }
    }

    fn current_scroll_y(&self) -> i32 {
        let top_idx = unsafe { SendMessageW(self.listview, LVM_GETTOPINDEX, 0, 0) as i32 }.max(0);
        top_idx * self.icons.row_h.max(20)
    }

    fn current_marquee_rect(&self) -> Option<RECT> {
        let DragState::MarqueeSelect {
            start_x,
            start_content_y,
            cur_pt,
            ..
        } = &self.drag_state
        else {
            return None;
        };
        let hdr_h = self.header_height();
        let mut lv_rc: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetClientRect(self.listview, &mut lv_rc) };
        if lv_rc.right <= lv_rc.left || lv_rc.bottom <= hdr_h {
            return None;
        }
        let start_y = (*start_content_y - self.current_scroll_y()).clamp(hdr_h, lv_rc.bottom);
        let cur_y = cur_pt.y.clamp(hdr_h, lv_rc.bottom);
        let cur_x = cur_pt.x.clamp(lv_rc.left, lv_rc.right);
        let sx = (*start_x).clamp(lv_rc.left, lv_rc.right);

        let mut left = sx.min(cur_x);
        let mut right = sx.max(cur_x);
        let top = start_y.min(cur_y);
        let mut bottom = start_y.max(cur_y);

        // 纯垂直下滑拖动时仍保证至少 8px 柔和可视化选框宽度，反馈清晰直观
        if right - left < 8 {
            left = (left - 4).max(lv_rc.left);
            right = (left + 8).min(lv_rc.right);
        }
        if bottom - top < 4 {
            bottom = (top + 4).min(lv_rc.bottom);
        }
        Some(RECT {
            left,
            top,
            right,
            bottom,
        })
    }

    fn invalidate_marquee_union(&self, old_rc: Option<RECT>, new_rc: Option<RECT>) {
        let dirty = match (old_rc, new_rc) {
            (Some(a), Some(b)) => Some(RECT {
                left: a.left.min(b.left) - 3,
                top: a.top.min(b.top) - 3,
                right: a.right.max(b.right) + 3,
                bottom: a.bottom.max(b.bottom) + 3,
            }),
            (Some(a), None) | (None, Some(a)) => Some(RECT {
                left: a.left - 3,
                top: a.top - 3,
                right: a.right + 3,
                bottom: a.bottom + 3,
            }),
            (None, None) => None,
        };
        if let Some(rc) = dirty {
            unsafe { InvalidateRect(self.listview, &rc, FALSE) };
        }
    }

    /// 键盘 ←/→ 折叠或展开当前聚焦的软件聚合组（子进程按 ← 自动回到所属组头）
    fn on_lv_key_expand_collapse(&mut self, expand: bool) -> bool {
        let Some(fid) = self.focused_row.clone() else {
            return false;
        };
        let Some(pos) = self
            .display_rows
            .iter()
            .position(|r| r.row_id(&self.all_processes) == fid)
        else {
            return false;
        };
        match &self.display_rows[pos] {
            DisplayRow::GroupHeader {
                group_key,
                expanded,
                ..
            } => {
                if *expanded != expand {
                    let gk = group_key.clone();
                    self.toggle_group_expand(&gk);
                }
                true
            }
            DisplayRow::ProcessItem {
                in_group_child: true,
                ..
            } if !expand => {
                for i in (0..pos).rev() {
                    if let DisplayRow::GroupHeader { group_key, .. } = &self.display_rows[i] {
                        let gid = RowId::Group(group_key.clone());
                        self.selected_rows.clear();
                        self.selected_rows.insert(gid.clone());
                        self.focused_row = Some(gid);
                        self.sync_selection_and_checks_visual();
                        unsafe {
                            SendMessageW(self.listview, LVM_ENSUREVISIBLE, i as WPARAM, FALSE as LPARAM);
                            InvalidateRect(self.hwnd, &self.rects.detail_card, FALSE);
                        }
                        self.update_status_bar();
                        return true;
                    }
                }
                false
            }
            _ => false,
        }
    }

    /// 整行双击直接切换勾选状态（跳过组头左侧 ▶/▼ 箭头热区，核心保护行拒绝勾选并提示）
    fn on_lv_lbutton_dblclk(&mut self, pt: POINT) -> bool {
        if pt.y < self.header_height() {
            return false;
        }
        let hit_row = self.hit_test_row(pt);
        if hit_row < 0 || (hit_row as usize) >= self.display_rows.len() {
            return false;
        }
        let row_usize = hit_row as usize;
        let chk_right = self.row_checkbox_right_x(hit_row);

        // 双击组头左侧 ▶/▼ 箭头热区（22px 宽）：仅折叠/展开组，不误勾选
        if let DisplayRow::GroupHeader { group_key, .. } = &self.display_rows[row_usize] {
            let chev_right = chk_right + scale_dpi(22, self.dpi);
            if pt.x >= chk_right && pt.x <= chev_right {
                let gk = group_key.clone();
                self.toggle_group_expand(&gk);
                return true;
            }
        }

        let row_id = self.display_rows[row_usize].row_id(&self.all_processes);
        let actionable = self.row_actionable_keys(&self.display_rows[row_usize]);
        if actionable.is_empty() {
            self.last_feedback = "该行为 [核心保护] 或任务管理器自身，已被安全红线锁定禁止勾选".to_owned();
            self.update_status_bar();
            return true;
        }

        let target_state = !self.is_row_checked(&self.display_rows[row_usize]);
        self.set_row_checked(row_usize, target_state);
        self.focused_row = Some(row_id);
        self.sync_selection_and_checks_visual();
        self.last_feedback = if target_state {
            format!("已双击勾选 {} 个进程", actionable.len())
        } else {
            format!("已取消勾选 {} 个进程", actionable.len())
        };
        self.update_status_bar();
        unsafe { InvalidateRect(self.hwnd, &self.rects.detail_card, FALSE) };
        true
    }

    fn on_lv_lbutton_down(&mut self, pt: POINT) -> bool {
        if pt.y < self.header_height() {
            return false;
        }
        unsafe { SetFocus(self.listview) };

        let hit_row = self.hit_test_row(pt);
        if hit_row < 0 || (hit_row as usize) >= self.display_rows.len() {
            self.selected_rows.clear();
            self.focused_row = None;
            self.sync_selection_and_checks_visual();
            if !self.display_rows.is_empty() {
                self.drag_state = DragState::Pending {
                    anchor_row: (self.display_rows.len() as i32 - 1).max(0),
                    start_pt: pt,
                    in_checkbox_col: false,
                    target_check_state: false,
                    base_selected: HashSet::new(),
                };
                unsafe { SetCapture(self.listview) };
            }
            self.update_status_bar();
            unsafe { InvalidateRect(self.hwnd, &self.rects.detail_card, FALSE) };
            return true;
        }

        let row_usize = hit_row as usize;
        let row_id = self.display_rows[row_usize].row_id(&self.all_processes);
        let chk_right = self.row_checkbox_right_x(hit_row);

        // 聚合组头左侧 ▶/▼ 折叠三角热区（扩大至 22px 宽）：单击立即展开/收起
        if let DisplayRow::GroupHeader { group_key, .. } = &self.display_rows[row_usize] {
            let chev_right = chk_right + scale_dpi(22, self.dpi);
            if pt.x >= chk_right && pt.x <= chev_right {
                let gk = group_key.clone();
                self.focused_row = Some(row_id);
                self.toggle_group_expand(&gk);
                return true;
            }
        }

        let in_checkbox_col = pt.x < chk_right;
        let ctrl_held = unsafe { (GetKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0 };
        let shift_held = unsafe { (GetKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0 };

        if in_checkbox_col {
            let actionable = self.row_actionable_keys(&self.display_rows[row_usize]);
            if actionable.is_empty() {
                self.focused_row = Some(row_id);
                self.last_feedback =
                    "该行为 [核心保护] 或任务管理器自身，已被安全红线锁定禁止勾选".to_owned();
                self.update_status_bar();
                unsafe { InvalidateRect(self.hwnd, &self.rects.detail_card, FALSE) };
                return true;
            }
            let target_state = !self.is_row_checked(&self.display_rows[row_usize]);
            self.set_row_checked(row_usize, target_state);
            self.focused_row = Some(row_id);
            self.sync_selection_and_checks_visual();
            self.last_feedback = if target_state {
                format!("已勾选 {} 个进程", actionable.len())
            } else {
                format!("已取消勾选 {} 个进程", actionable.len())
            };
            self.drag_state = DragState::Pending {
                anchor_row: hit_row,
                start_pt: pt,
                in_checkbox_col: true,
                target_check_state: target_state,
                base_selected: HashSet::new(),
            };
            unsafe { SetCapture(self.listview) };
            self.update_status_bar();
            unsafe { InvalidateRect(self.hwnd, &self.rects.detail_card, FALSE) };
            return true;
        }

        // 单击普通文字区域：仅高亮查看底部单行摘要（清空瞬态操作提示，不误勾选）
        self.last_feedback.clear();
        let mut anchor_row = hit_row;
        let base_selected = if shift_held {
            let prev_anchor = self
                .focused_row
                .as_ref()
                .and_then(|fid| {
                    self.display_rows
                        .iter()
                        .position(|r| &r.row_id(&self.all_processes) == fid)
                })
                .map(|i| i as i32)
                .unwrap_or(hit_row);
            anchor_row = prev_anchor;
            let base = if ctrl_held {
                self.selected_rows.clone()
            } else {
                HashSet::new()
            };
            self.apply_range_selection(prev_anchor, hit_row, &base);
            base
        } else if ctrl_held {
            if self.selected_rows.contains(&row_id) {
                self.selected_rows.remove(&row_id);
            } else {
                self.selected_rows.insert(row_id.clone());
            }
            self.focused_row = Some(row_id);
            self.sync_row_visual(hit_row);
            self.selected_rows.clone()
        } else {
            self.selected_rows.clear();
            self.selected_rows.insert(row_id.clone());
            self.focused_row = Some(row_id);
            self.sync_selection_and_checks_visual();
            HashSet::new()
        };

        self.drag_state = DragState::Pending {
            anchor_row,
            start_pt: pt,
            in_checkbox_col: false,
            target_check_state: false,
            base_selected,
        };
        unsafe { SetCapture(self.listview) };
        self.update_status_bar();
        unsafe { InvalidateRect(self.hwnd, &self.rects.detail_card, FALSE) };
        true
    }

    fn on_lv_mouse_move(&mut self, pt: POINT) -> bool {
        if !self.is_dragging() {
            let new_hover = if pt.y >= self.header_height() {
                let h = self.hit_test_row(pt);
                if h >= 0 && (h as usize) < self.display_rows.len() {
                    Some(h)
                } else {
                    None
                }
            } else {
                None
            };
            if self.hover_row != new_hover {
                let old_hover = self.hover_row;
                self.hover_row = new_hover;
                if let Some(r) = old_hover {
                    self.invalidate_row_rect(r);
                }
                if let Some(r) = new_hover {
                    self.invalidate_row_rect(r);
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.listview,
                        dwHoverTime: 0,
                    };
                    unsafe { TrackMouseEvent(&mut tme) };
                }
            }
            return false;
        }

        let Some(cur_row) = self.row_under_y_clamped(pt.y) else {
            return true;
        };

        let old_marquee = self.current_marquee_rect();
        let scroll_y = self.current_scroll_y();

        let transition = match &self.drag_state {
            DragState::Pending {
                anchor_row,
                start_pt,
                in_checkbox_col,
                target_check_state,
                base_selected,
            } => {
                if (pt.x - start_pt.x).abs() >= 4
                    || (pt.y - start_pt.y).abs() >= 4
                    || cur_row != *anchor_row
                {
                    if *in_checkbox_col {
                        Some(DragState::CheckBrush {
                            last_row: *anchor_row,
                            target_check_state: *target_check_state,
                        })
                    } else {
                        Some(DragState::MarqueeSelect {
                            anchor_row: *anchor_row,
                            last_row: *anchor_row,
                            start_x: start_pt.x,
                            start_content_y: start_pt.y + scroll_y,
                            cur_pt: pt,
                            base_selected: base_selected.clone(),
                        })
                    }
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some(next_state) = transition {
            self.drag_state = next_state;
        }

        if let DragState::MarqueeSelect { cur_pt, .. } = &mut self.drag_state {
            *cur_pt = pt;
        }

        self.apply_active_drag_at_row(cur_row);
        let new_marquee = self.current_marquee_rect();
        if !opt_rect_eq(old_marquee, new_marquee) {
            self.invalidate_marquee_union(old_marquee, new_marquee);
        }
        self.update_edge_scroll_timer(pt.y);
        true
    }

    fn apply_active_drag_at_row(&mut self, cur_row: i32) {
        match &mut self.drag_state {
            DragState::CheckBrush {
                last_row,
                target_check_state,
            } => {
                let prev = *last_row;
                let target = *target_check_state;
                if cur_row != prev {
                    let lo = prev.min(cur_row).max(0) as usize;
                    let hi = prev.max(cur_row).min(self.display_rows.len() as i32 - 1) as usize;
                    *last_row = cur_row;
                    for r in lo..=hi {
                        self.set_row_checked(r, target);
                    }
                    self.last_feedback = if target {
                        "已滑动批量勾选经过行".to_owned()
                    } else {
                        "已滑动批量取消勾选经过行".to_owned()
                    };
                    self.sync_selection_and_checks_visual();
                    self.update_status_bar();
                }
            }
            DragState::MarqueeSelect {
                anchor_row,
                last_row,
                base_selected,
                ..
            } => {
                if cur_row != *last_row {
                    let anchor = *anchor_row;
                    let base = base_selected.clone();
                    *last_row = cur_row;
                    self.apply_range_selection(anchor, cur_row, &base);
                    self.update_status_bar();
                    unsafe { InvalidateRect(self.hwnd, &self.rects.detail_card, FALSE) };
                }
            }
            _ => {}
        }
    }

    fn apply_range_selection(&mut self, anchor: i32, cur: i32, base: &HashSet<RowId>) {
        let count = self.display_rows.len() as i32;
        if count <= 0 {
            return;
        }
        let lo = anchor.min(cur).clamp(0, count - 1) as usize;
        let hi = anchor.max(cur).clamp(0, count - 1) as usize;

        let mut next_selected = base.clone();
        for r in lo..=hi {
            next_selected.insert(self.display_rows[r].row_id(&self.all_processes));
        }
        self.focused_row = Some(
            self.display_rows[cur.clamp(0, count - 1) as usize].row_id(&self.all_processes),
        );

        let prev_selected = std::mem::replace(&mut self.selected_rows, next_selected);
        self.is_rebuilding = true;
        for r in 0..self.display_rows.len() {
            let rid = self.display_rows[r].row_id(&self.all_processes);
            let was = prev_selected.contains(&rid);
            let now = self.selected_rows.contains(&rid);
            if was != now || self.focused_row.as_ref() == Some(&rid) {
                self.apply_row_lv_state(r as i32, &rid);
            }
        }
        self.is_rebuilding = false;
    }

    fn update_edge_scroll_timer(&mut self, y: i32) {
        let hdr_h = self.header_height();
        let mut lv_rc: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetClientRect(self.listview, &mut lv_rc) };
        let need_scroll = y < hdr_h || y >= lv_rc.bottom;
        if need_scroll && !self.drag_scroll_active {
            self.drag_scroll_active = true;
            unsafe { SetTimer(self.listview, TIMER_DRAG_SCROLL, DRAG_SCROLL_INTERVAL_MS, None) };
        } else if !need_scroll && self.drag_scroll_active {
            self.drag_scroll_active = false;
            unsafe { KillTimer(self.listview, TIMER_DRAG_SCROLL) };
        }
    }

    fn on_drag_auto_scroll_tick(&mut self) {
        if !self.is_dragging() {
            if self.drag_scroll_active {
                self.drag_scroll_active = false;
                unsafe { KillTimer(self.listview, TIMER_DRAG_SCROLL) };
            }
            return;
        }

        let mut pt = POINT { x: 0, y: 0 };
        unsafe {
            GetCursorPos(&mut pt);
            ScreenToClient(self.listview, &mut pt);
        }

        let hdr_h = self.header_height();
        let mut lv_rc: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetClientRect(self.listview, &mut lv_rc) };
        let row_h = self.icons.row_h.max(24);

        let delta_rows = if pt.y < hdr_h {
            let dist = (hdr_h - pt.y).max(1);
            -((dist / row_h).clamp(1, 3))
        } else if pt.y >= lv_rc.bottom {
            let dist = (pt.y - lv_rc.bottom + 1).max(1);
            (dist / row_h).clamp(1, 3)
        } else {
            self.drag_scroll_active = false;
            unsafe { KillTimer(self.listview, TIMER_DRAG_SCROLL) };
            return;
        };

        unsafe {
            SendMessageW(self.listview, LVM_SCROLL, 0, (delta_rows * row_h) as LPARAM);
        }

        if let DragState::MarqueeSelect { cur_pt, .. } = &mut self.drag_state {
            *cur_pt = pt;
        }
        if let Some(cur_row) = self.row_under_y_clamped(pt.y) {
            self.apply_active_drag_at_row(cur_row);
        }
        if matches!(self.drag_state, DragState::MarqueeSelect { .. }) {
            unsafe { InvalidateRect(self.listview, null(), FALSE) };
        }
    }

    fn end_drag(&mut self, commit_marquee: bool) {
        if self.drag_scroll_active {
            self.drag_scroll_active = false;
            unsafe { KillTimer(self.listview, TIMER_DRAG_SCROLL) };
        }
        let old_marquee = self.current_marquee_rect();
        let finished = std::mem::replace(&mut self.drag_state, DragState::None);
        unsafe { ReleaseCapture() };

        // 框选松开后：先更新 checked_keys（并处理挂起快照裁剪），再统一刷新状态栏，确保左右勾选数字 100% 一致
        let mut marquee_summary: Option<(usize, usize)> = None;
        if let DragState::MarqueeSelect {
            anchor_row,
            last_row,
            ..
        } = finished
        {
            if commit_marquee && !self.display_rows.is_empty() {
                let max_idx = (self.display_rows.len() as i32 - 1).max(0);
                let lo = anchor_row.min(last_row).clamp(0, max_idx) as usize;
                let hi = anchor_row.max(last_row).clamp(0, max_idx) as usize;
                let before = self.checked_keys.len();
                for r in lo..=hi {
                    self.set_row_checked(r, true);
                }
                let added = self.checked_keys.len().saturating_sub(before);
                marquee_summary = Some((added, hi - lo + 1));
                self.sync_selection_and_checks_visual();
            }
            self.invalidate_marquee_union(old_marquee, None);
        }

        if let Some(deferred) = self.deferred_result.take() {
            self.apply_snapshot_result(deferred);
        }

        if let Some((added, rows_cnt)) = marquee_summary {
            self.last_feedback = if added > 0 {
                format!("框选叠加勾选 +{} 个进程", added)
            } else {
                format!("已框选 {} 行（范围内可操作进程均已勾选）", rows_cnt)
            };
        }
        self.update_status_bar();
        unsafe { InvalidateRect(self.hwnd, &self.rects.detail_card, FALSE) };
    }

    fn clear_hover_row(&mut self) {
        if let Some(r) = self.hover_row.take() {
            self.invalidate_row_rect(r);
        }
    }

    fn invalidate_row_rect(&self, row: i32) {
        if row < 0 || (row as usize) >= self.display_rows.len() {
            return;
        }
        let mut rc: RECT = unsafe { std::mem::zeroed() };
        rc.left = LVIR_BOUNDS as i32;
        unsafe {
            if SendMessageW(
                self.listview,
                LVM_GETITEMRECT,
                row as WPARAM,
                (&mut rc as *mut RECT) as LPARAM,
            ) != 0
            {
                InvalidateRect(self.listview, &rc, FALSE);
            }
        }
    }

    fn apply_row_lv_state(&self, row: i32, row_id: &RowId) {
        let checked = self
            .display_rows
            .get(row as usize)
            .map(|r| self.is_row_checked(r))
            .unwrap_or(false);
        let selected = self.selected_rows.contains(row_id);
        let focused = self.focused_row.as_ref() == Some(row_id);
        let state_bits = ((if checked { 2u32 } else { 1u32 }) << 12)
            | if selected { LVIS_SELECTED } else { 0 }
            | if focused { LVIS_FOCUSED } else { 0 };
        unsafe {
            let mut item: LVITEMW = std::mem::zeroed();
            item.stateMask = LVIS_STATEIMAGEMASK | LVIS_SELECTED | LVIS_FOCUSED;
            item.state = state_bits;
            SendMessageW(
                self.listview,
                LVM_SETITEMSTATE,
                row as WPARAM,
                (&mut item as *mut LVITEMW) as LPARAM,
            );
        }
        self.invalidate_row_rect(row);
    }

    fn sync_row_visual(&mut self, row: i32) {
        if row < 0 || (row as usize) >= self.display_rows.len() {
            return;
        }
        let rid = self.display_rows[row as usize].row_id(&self.all_processes);
        self.is_rebuilding = true;
        self.apply_row_lv_state(row, &rid);
        self.is_rebuilding = false;
    }

    fn sync_selection_and_checks_visual(&mut self) {
        self.is_rebuilding = true;
        unsafe {
            SendMessageW(self.listview, WM_SETREDRAW, FALSE as WPARAM, 0);
            for row in 0..self.display_rows.len() {
                let rid = self.display_rows[row].row_id(&self.all_processes);
                self.apply_row_lv_state(row as i32, &rid);
            }
            SendMessageW(self.listview, WM_SETREDRAW, TRUE as WPARAM, 0);
            InvalidateRect(self.listview, null(), FALSE);
        }
        self.is_rebuilding = false;
    }

    // ===== 主窗口绘制：左侧导航 + 迷你卡片 + 进程页卡片 / 性能页双层缓存 2×2 大卡片 =====
    unsafe fn on_paint(&mut self) {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let hdc = BeginPaint(self.hwnd, &mut ps);
        if hdc.is_null() {
            return;
        }

        let mut client: RECT = std::mem::zeroed();
        GetClientRect(self.hwnd, &mut client);

        // 仅在重绘脏区覆盖左侧导航栏时才绘制侧栏（macOS 浅灰 #F2F2F7）
        if ps.rcPaint.left <= self.rects.sidebar_x_sep {
            let side_paint = RECT {
                left: ps.rcPaint.left,
                top: ps.rcPaint.top,
                right: ps.rcPaint.right.min(self.rects.sidebar_x_sep + 1),
                bottom: ps.rcPaint.bottom,
            };
            FillRect(hdc, &side_paint, self.gdi.sidebar_brush);
            let old_pen = SelectObject(hdc, self.gdi.border_pen as *mut c_void);
            MoveToEx(hdc, self.rects.sidebar_x_sep, 0, null_mut());
            LineTo(hdc, self.rects.sidebar_x_sep, client.bottom);
            SelectObject(hdc, old_pen);

            let mc = self.rects.sidebar_mini_card;
            if ps.rcPaint.left < mc.right + 4
                && ps.rcPaint.right > mc.left - 3
                && ps.rcPaint.top < mc.bottom + 5
                && ps.rcPaint.bottom > mc.top - 2
            {
                self.paint_sidebar_mini_stats(hdc, mc);
            }
        }

        match self.active_page {
            ActivePage::Processes => {
                if ps.rcPaint.right > self.rects.sidebar_x_sep {
                    let content_paint = RECT {
                        left: ps.rcPaint.left.max(self.rects.sidebar_x_sep + 1),
                        top: ps.rcPaint.top,
                        right: ps.rcPaint.right,
                        bottom: ps.rcPaint.bottom,
                    };
                    FillRect(hdc, &content_paint, self.gdi.bg_brush);
                }

                // 1. Apple 连体分段控制器冷灰底座 (#E4E7ED)
                let seg = self.rects.view_segment_track;
                draw_round_rect(
                    hdc,
                    seg.left as f32 + 0.5,
                    seg.top as f32 + 0.5,
                    (seg.right - seg.left) as f32 - 1.0,
                    (seg.bottom - seg.top) as f32 - 1.0,
                    scale_dpi(9, self.dpi) as f32,
                    Some(colorref_to_argb(0xFF, COL_SEG_TRACK)),
                    Some((colorref_to_argb(0xFF, rgb(0xD8, 0xDD, 0xE6)), 1.0)),
                );

                // 2. macOS 冷灰圆角搜索框 + 抗锯齿矢量放大镜小图标
                let sc = self.rects.search_card;
                draw_round_rect(
                    hdc,
                    sc.left as f32 + 0.5,
                    sc.top as f32 + 0.5,
                    (sc.right - sc.left) as f32 - 1.0,
                    (sc.bottom - sc.top) as f32 - 1.0,
                    scale_dpi(9, self.dpi) as f32,
                    Some(colorref_to_argb(0xFF, COL_SEARCH_BG)),
                    Some((colorref_to_argb(0xFF, rgb(0xD8, 0xDD, 0xE6)), 1.0)),
                );
                draw_search_magnifier(
                    hdc,
                    sc.left as f32 + scale_dpi(14, self.dpi) as f32,
                    ((sc.top + sc.bottom) as f32) * 0.5,
                    scale_dpi(11, self.dpi) as f32,
                    COL_TEXT_MUTED,
                );

                // 3. Level 2：主进程列表悬浮白卡（3 层柔和微投影 + #E2E8F0 细边）
                let lc = self.rects.list_card;
                draw_elevated_card(
                    hdc,
                    lc.left as f32 + 0.5,
                    lc.top as f32 + 0.5,
                    (lc.right - lc.left) as f32 - 1.0,
                    (lc.bottom - lc.top) as f32 - 1.0,
                    scale_dpi(10, self.dpi) as f32,
                    colorref_to_argb(0xFF, COL_CARD),
                    Some((colorref_to_argb(0xFF, COL_BORDER), 1.0)),
                );

                // 4. 柔和无框单行选中详情微信息条
                self.paint_compact_detail_card(hdc, self.rects.detail_card);

                // 5. Level 2：底部悬浮操作坞（Action Dock）+ 实时淡蓝选中计数徽章
                let dock = self.rects.action_dock_card;
                draw_elevated_card(
                    hdc,
                    dock.left as f32 + 0.5,
                    dock.top as f32 + 0.5,
                    (dock.right - dock.left) as f32 - 1.0,
                    (dock.bottom - dock.top) as f32 - 1.0,
                    scale_dpi(12, self.dpi) as f32,
                    colorref_to_argb(0xFF, COL_CARD),
                    Some((colorref_to_argb(0xFF, COL_BORDER), 1.0)),
                );
                self.paint_action_dock_badge(hdc, self.rects.dock_badge_rect);
            }
            ActivePage::Performance => {
                let ctx = PerfPaintCtx {
                    dpi: self.dpi,
                    font_l1: self.gdi.font_l1,
                    font_l2: self.gdi.font_l2,
                    font_l3: self.gdi.font_l3,
                    grid_pen: self.gdi.grid_pen,
                };
                self.perf_renderer.paint(
                    hdc,
                    self.rects.content_area,
                    ps.rcPaint,
                    &ctx,
                    &self.perf,
                    &self.perf_history,
                    &self.all_processes,
                );
            }
        }

        EndPaint(self.hwnd, &ps);
    }

    unsafe fn paint_sidebar_mini_stats(&self, target_hdc: HDC, card: RECT) {
        let cw = card.right - card.left;
        let ch = card.bottom - card.top;
        if cw <= 40 || ch <= 60 {
            return;
        }

        // 外扩 2px/1px/4px 留白容纳 3 层柔和底部投影，零裁切零闪烁
        let ox = 2;
        let oy = 1;
        let bw = cw + 4;
        let bh = ch + 5;

        let mem_dc = CreateCompatibleDC(target_hdc);
        let mem_bm = CreateCompatibleBitmap(target_hdc, bw, bh);
        if mem_dc.is_null() || mem_bm.is_null() {
            if !mem_bm.is_null() {
                DeleteObject(mem_bm as *mut c_void);
            }
            if !mem_dc.is_null() {
                DeleteDC(mem_dc);
            }
            return;
        }
        let old_bm = SelectObject(mem_dc, mem_bm as *mut c_void);

        let local = RECT {
            left: 0,
            top: 0,
            right: bw,
            bottom: bh,
        };
        FillRect(mem_dc, &local, self.gdi.sidebar_brush);

        let d = self.dpi;
        let cpu_lvl = cpu_load_level(self.perf.cpu_percent, self.perf.cpu_temp_c);
        let mem_lvl = mem_load_level(self.perf.mem_load_percent);
        let gpu_lvl = gpu_load_level(self.perf.gpu_util_percent, self.perf.gpu_temp_c);
        let overall_lvl = if cpu_lvl == LoadLevel::Critical
            || mem_lvl == LoadLevel::Critical
            || gpu_lvl == LoadLevel::Critical
        {
            LoadLevel::Critical
        } else if cpu_lvl == LoadLevel::Elevated
            || mem_lvl == LoadLevel::Elevated
            || gpu_lvl == LoadLevel::Elevated
        {
            LoadLevel::Elevated
        } else {
            LoadLevel::Normal
        };
        let (card_bg, card_bd, _, _) = load_level_surface(overall_lvl, COL_CARD);
        let (_, _, cpu_accent, _) = load_level_surface(cpu_lvl, COL_CPU_LINE);
        let (_, _, mem_accent, _) = load_level_surface(mem_lvl, COL_MEM_LINE);
        let (_, _, gpu_accent, _) = load_level_surface(gpu_lvl, COL_GPU_LINE);

        draw_elevated_card(
            mem_dc,
            ox as f32 + 0.5,
            oy as f32 + 0.5,
            cw as f32 - 1.0,
            ch as f32 - 1.0,
            scale_dpi(10, d) as f32,
            colorref_to_argb(0xFF, card_bg),
            Some((colorref_to_argb(0xFF, card_bd), 1.0)),
        );

        let old_bk = SetBkMode(mem_dc, TRANSPARENT as i32);
        let px = ox + scale_dpi(12, d);
        let py = oy + scale_dpi(11, d);
        let card_r = ox + cw - scale_dpi(12, d);
        let inner_w = (card_r - px).max(20);
        let row_h1 = scale_dpi(18, d);
        let row_h2 = scale_dpi(17, d);
        let row2_gap = scale_dpi(2, d);
        let bar_gap = scale_dpi(4, d);
        let bar_h = scale_dpi(4, d);
        let sep_gap = scale_dpi(7, d);
        let block_gap = scale_dpi(8, d);
        let lbl_w = scale_dpi(32, d);

        let draw_sep = |y: i32| {
            let op = SelectObject(mem_dc, self.gdi.row_line_pen as *mut c_void);
            MoveToEx(mem_dc, px, y, null_mut());
            LineTo(mem_dc, card_r, y);
            SelectObject(mem_dc, op);
        };

        // ===== 1. CPU 硬件块：规整 9pt 主指标行（CPU + % + GHz）+ 8pt 次要行（W / °C） =====
        let cpu_y = py;
        let cpu_pct = self.perf.cpu_percent;
        draw_single_line(
            mem_dc,
            self.gdi.font_mini,
            COL_TEXT_MUTED,
            "CPU",
            RECT {
                left: px,
                top: cpu_y,
                right: px + lbl_w,
                bottom: cpu_y + row_h1,
            },
            DT_LEFT,
        );
        draw_single_line(
            mem_dc,
            self.gdi.font_mini,
            cpu_accent,
            &format!("{:.0}%", cpu_pct),
            RECT {
                left: px + lbl_w,
                top: cpu_y,
                right: px + lbl_w + scale_dpi(38, d),
                bottom: cpu_y + row_h1,
            },
            DT_LEFT,
        );
        if let Some(ghz) = self.perf.cpu_freq_ghz.or(self.perf.cpu_base_ghz) {
            draw_single_line(
                mem_dc,
                self.gdi.font_mini,
                COL_TEXT_PRIMARY,
                &format!("{:.2} GHz", ghz),
                RECT {
                    left: px + lbl_w + scale_dpi(30, d),
                    top: cpu_y,
                    right: card_r,
                    bottom: cpu_y + row_h1,
                },
                DT_RIGHT,
            );
        }

        let cpu_row2_y = cpu_y + row_h1 + row2_gap;
        let cpu_left_sub = match self.perf.cpu_power_w {
            Some(w) => format!("{:.0} W", w),
            None => {
                if self.perf.cpu_temp_c.is_some() {
                    "封装温度".to_owned()
                } else {
                    "温度".to_owned()
                }
            }
        };
        let cpu_left_col = if self.perf.cpu_power_w.is_some() {
            COL_TEXT_DESC
        } else {
            COL_TEXT_MUTED
        };
        if let Some(t) = self.perf.cpu_temp_c {
            let (bg, bd, fg) = thermal_pill_colors(t);
            draw_single_line(
                mem_dc,
                self.gdi.font_l3,
                cpu_left_col,
                &cpu_left_sub,
                RECT {
                    left: px,
                    top: cpu_row2_y,
                    right: px + inner_w / 2 + scale_dpi(8, d),
                    bottom: cpu_row2_y + row_h2,
                },
                DT_LEFT,
            );
            let t_str = format!("{:.0}°C", t);
            let pill_w = (measure_str_w(mem_dc, self.gdi.font_l3, &t_str) + scale_dpi(10, d))
                .max(scale_dpi(36, d));
            let pill_rc = RECT {
                left: card_r - pill_w,
                top: cpu_row2_y,
                right: card_r,
                bottom: cpu_row2_y + row_h2,
            };
            draw_round_rect(
                mem_dc,
                pill_rc.left as f32 + 0.5,
                pill_rc.top as f32 + 0.5,
                (pill_rc.right - pill_rc.left) as f32 - 1.0,
                (pill_rc.bottom - pill_rc.top) as f32 - 1.0,
                scale_dpi(5, d) as f32,
                Some(colorref_to_argb(0xFF, bg)),
                Some((colorref_to_argb(0xFF, bd), 1.0)),
            );
            draw_single_line(mem_dc, self.gdi.font_l3, fg, &t_str, pill_rc, DT_CENTER);
        } else {
            draw_single_line(
                mem_dc,
                self.gdi.font_l3,
                cpu_left_col,
                &cpu_left_sub,
                RECT {
                    left: px,
                    top: cpu_row2_y,
                    right: px + scale_dpi(48, d),
                    bottom: cpu_row2_y + row_h2,
                },
                DT_LEFT,
            );
            let pill_w = scale_dpi(54, d).min(inner_w / 2 + scale_dpi(12, d));
            let pill_rc = RECT {
                left: card_r - pill_w,
                top: cpu_row2_y,
                right: card_r,
                bottom: cpu_row2_y + row_h2,
            };
            draw_round_rect(
                mem_dc,
                pill_rc.left as f32 + 0.5,
                pill_rc.top as f32 + 0.5,
                (pill_rc.right - pill_rc.left) as f32 - 1.0,
                (pill_rc.bottom - pill_rc.top) as f32 - 1.0,
                scale_dpi(5, d) as f32,
                Some(colorref_to_argb(0xFF, COL_SIDEBAR_BG)),
                Some((colorref_to_argb(0xFF, rgb(0xD8, 0xD8, 0xE0)), 1.0)),
            );
            draw_single_line(mem_dc, self.gdi.font_l3, COL_TEXT_MUTED, "配置温度", pill_rc, DT_CENTER);
        }

        let cpu_bar_y = cpu_row2_y + row_h2 + bar_gap;
        draw_mini_progress_bar(
            mem_dc,
            RECT {
                left: px,
                top: cpu_bar_y,
                right: card_r,
                bottom: cpu_bar_y + bar_h,
            },
            (cpu_pct as f64 / 100.0).clamp(0.0, 1.0),
            cpu_accent,
        );
        let cpu_sep_y = cpu_bar_y + bar_h + sep_gap;
        draw_sep(cpu_sep_y);

        // ===== 2. 内存硬件块：规整 9pt 主指标行（内存 + %）+ 8pt 次要行（已用 / 总计 GB） =====
        let mem_y = cpu_sep_y + block_gap;
        let mem_pct = self.perf.mem_load_percent.min(100);
        let used_gb = self.perf.mem_used_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let total_gb = self.perf.mem_total_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        draw_single_line(
            mem_dc,
            self.gdi.font_mini,
            COL_TEXT_MUTED,
            "内存",
            RECT {
                left: px,
                top: mem_y,
                right: px + lbl_w,
                bottom: mem_y + row_h1,
            },
            DT_LEFT,
        );
        draw_single_line(
            mem_dc,
            self.gdi.font_mini,
            mem_accent,
            &format!("{}%", mem_pct),
            RECT {
                left: px + lbl_w,
                top: mem_y,
                right: card_r,
                bottom: mem_y + row_h1,
            },
            DT_RIGHT,
        );
        let mem_row2_y = mem_y + row_h1 + row2_gap;
        draw_single_line(
            mem_dc,
            self.gdi.font_l3,
            COL_TEXT_DESC,
            &format!("{:.1} / {:.1} GB", used_gb, total_gb),
            RECT {
                left: px,
                top: mem_row2_y,
                right: card_r,
                bottom: mem_row2_y + row_h2,
            },
            DT_LEFT,
        );
        let mem_bar_y = mem_row2_y + row_h2 + bar_gap;
        draw_mini_progress_bar(
            mem_dc,
            RECT {
                left: px,
                top: mem_bar_y,
                right: card_r,
                bottom: mem_bar_y + bar_h,
            },
            mem_pct as f64 / 100.0,
            mem_accent,
        );
        let mem_sep_y = mem_bar_y + bar_h + sep_gap;
        draw_sep(mem_sep_y);

        // ===== 3. GPU 硬件块：规整 9pt 主指标行（GPU + % + °C）+ 8pt 次要行（W / MHz / 显存） =====
        let gpu_y = mem_sep_y + block_gap;
        if self.perf.gpu_util_percent.is_some()
            || self.perf.gpu_temp_c.is_some()
            || self.perf.gpu_clock_mhz.is_some()
            || self.perf.gpu_power_w.is_some()
        {
            let gpu_u = self.perf.gpu_util_percent.unwrap_or(0.0);
            draw_single_line(
                mem_dc,
                self.gdi.font_mini,
                COL_TEXT_MUTED,
                "GPU",
                RECT {
                    left: px,
                    top: gpu_y,
                    right: px + lbl_w,
                    bottom: gpu_y + row_h1,
                },
                DT_LEFT,
            );
            let gpu_pct_txt = match self.perf.gpu_util_percent {
                Some(u) => format!("{:.0}%", u),
                None => "--".to_owned(),
            };
            draw_single_line(
                mem_dc,
                self.gdi.font_mini,
                gpu_accent,
                &gpu_pct_txt,
                RECT {
                    left: px + lbl_w,
                    top: gpu_y,
                    right: px + lbl_w + scale_dpi(38, d),
                    bottom: gpu_y + row_h1,
                },
                DT_LEFT,
            );
            if let Some(gt) = self.perf.gpu_temp_c {
                draw_single_line(
                    mem_dc,
                    self.gdi.font_mini,
                    thermal_text_color(gt),
                    &format!("{:.0}°C", gt),
                    RECT {
                        left: px + lbl_w + scale_dpi(30, d),
                        top: gpu_y,
                        right: card_r,
                        bottom: gpu_y + row_h1,
                    },
                    DT_RIGHT,
                );
            }

            let gpu_row2_y = gpu_y + row_h1 + row2_gap;
            let vram_u = self.perf.gpu_vram_used_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
            let vram_t = self.perf.gpu_vram_total_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
            let gpu_sub = match (self.perf.gpu_power_w, self.perf.gpu_clock_mhz) {
                (Some(w), Some(clk)) => format!("{:.0} W · {} MHz", w, clk),
                (Some(w), None) if vram_t > 0.05 => format!("{:.0} W · {:.1}/{:.0}G", w, vram_u, vram_t),
                (Some(w), None) => format!("{:.0} W", w),
                (None, Some(clk)) if vram_t > 0.05 => {
                    format!("{} MHz · {:.1}/{:.0}G", clk, vram_u, vram_t)
                }
                (None, Some(clk)) => format!("{} MHz", clk),
                (None, None) if vram_t > 0.05 => format!("显存 {:.1} / {:.1} GB", vram_u, vram_t),
                (None, None) if vram_u > 0.01 => format!("显存 {:.1} GB", vram_u),
                _ => "显卡空闲".to_owned(),
            };
            draw_single_line(
                mem_dc,
                self.gdi.font_l3,
                COL_TEXT_DESC,
                &gpu_sub,
                RECT {
                    left: px,
                    top: gpu_row2_y,
                    right: card_r,
                    bottom: gpu_row2_y + row_h2,
                },
                DT_LEFT,
            );
            let gpu_bar_y = gpu_row2_y + row_h2 + bar_gap;
            draw_mini_progress_bar(
                mem_dc,
                RECT {
                    left: px,
                    top: gpu_bar_y,
                    right: card_r,
                    bottom: gpu_bar_y + bar_h,
                },
                (gpu_u as f64 / 100.0).clamp(0.0, 1.0),
                gpu_accent,
            );
        } else {
            draw_single_line(
                mem_dc,
                self.gdi.font_mini,
                COL_TEXT_MUTED,
                "磁盘 I/O",
                RECT {
                    left: px,
                    top: gpu_y,
                    right: px + scale_dpi(54, d),
                    bottom: gpu_y + row_h1,
                },
                DT_LEFT,
            );
            draw_single_line(
                mem_dc,
                self.gdi.font_mini,
                COL_DISK_LINE,
                &format_disk_short(self.perf.disk_total_bytes_per_sec),
                RECT {
                    left: px + scale_dpi(50, d),
                    top: gpu_y,
                    right: card_r,
                    bottom: gpu_y + row_h1,
                },
                DT_RIGHT,
            );
            let disk_row2_y = gpu_y + row_h1 + row2_gap;
            draw_single_line(
                mem_dc,
                self.gdi.font_l3,
                COL_TEXT_DESC,
                "实时读写总吞吐",
                RECT {
                    left: px,
                    top: disk_row2_y,
                    right: card_r,
                    bottom: disk_row2_y + row_h2,
                },
                DT_LEFT,
            );
            let disk_bar_y = disk_row2_y + row_h2 + bar_gap;
            let disk_ratio =
                (self.perf.disk_total_bytes_per_sec / (50.0 * 1024.0 * 1024.0)).clamp(0.0, 1.0);
            draw_mini_progress_bar(
                mem_dc,
                RECT {
                    left: px,
                    top: disk_bar_y,
                    right: card_r,
                    bottom: disk_bar_y + bar_h,
                },
                disk_ratio,
                COL_DISK_LINE,
            );
        }

        SetBkMode(mem_dc, old_bk);

        BitBlt(
            target_hdc,
            card.left - ox,
            card.top - oy,
            bw,
            bh,
            mem_dc,
            0,
            0,
            SRCCOPY,
        );
        SelectObject(mem_dc, old_bm);
        DeleteObject(mem_bm as *mut c_void);
        DeleteDC(mem_dc);
    }

    unsafe fn paint_compact_detail_card(&self, target_hdc: HDC, card: RECT) {
        let cw = card.right - card.left;
        let ch = card.bottom - card.top;
        if cw <= 20 || ch <= 16 {
            return;
        }

        let mem_dc = CreateCompatibleDC(target_hdc);
        let mem_bm = CreateCompatibleBitmap(target_hdc, cw, ch);
        if mem_dc.is_null() || mem_bm.is_null() {
            if !mem_bm.is_null() {
                DeleteObject(mem_bm as *mut c_void);
            }
            if !mem_dc.is_null() {
                DeleteDC(mem_dc);
            }
            return;
        }
        let old_bm = SelectObject(mem_dc, mem_bm as *mut c_void);

        let local = RECT {
            left: 0,
            top: 0,
            right: cw,
            bottom: ch,
        };
        FillRect(mem_dc, &local, self.gdi.bg_brush);

        let d = self.dpi;
        // 柔和无框微信息条：直接融入 #ECEFF4 冷灰画布，彻底告别笨重矩形白框
        let old_bk = SetBkMode(mem_dc, TRANSPARENT as i32);
        let dot_d = scale_dpi(5, d) as f32;
        let dot_x = scale_dpi(6, d) as f32;
        let dot_y = (ch as f32) * 0.5;
        let dot_brush = if !self.last_feedback.is_empty() {
            &self.gdi.gp_dot_brushes[2]
        } else {
            &self.gdi.gp_dot_brushes[3]
        };
        fill_circle_cached(mem_dc, dot_x, dot_y, dot_d, dot_brush, None);

        let px = scale_dpi(15, d);
        let trc = RECT {
            left: px,
            top: 0,
            right: (cw - scale_dpi(6, d)).max(px),
            bottom: ch,
        };

        let (summary_text, text_col) = if !self.last_feedback.is_empty() {
            (self.last_feedback.clone(), COL_TEXT_PRIMARY)
        } else {
            match &self.focused_row {
                Some(RowId::Group(gk)) => {
                    if let Some(DisplayRow::GroupHeader {
                        label,
                        member_indices,
                        icon_path,
                        diagnosis,
                        has_auto_rule,
                        ..
                    }) = self.display_rows.iter().find(|r| {
                        matches!(r, DisplayRow::GroupHeader { group_key, .. } if group_key == gk)
                    }) {
                        let auto_tag = if *has_auto_rule { " · 已设自动效率规则" } else { "" };
                        let path_part = if !icon_path.is_empty() {
                            format!(" · {icon_path}")
                        } else {
                            String::new()
                        };
                        (
                            format!(
                                "{} ({} 进程) · {}{}{}",
                                label,
                                member_indices.len(),
                                diagnosis,
                                auto_tag,
                                path_part
                            ),
                            COL_TEXT_DESC,
                        )
                    } else {
                        (
                            format!(
                                "共 {} 个进程 · 内存占用 {}%",
                                self.all_processes.len(),
                                self.perf.mem_load_percent
                            ),
                            COL_TEXT_MUTED,
                        )
                    }
                }
                Some(RowId::Process(key)) => {
                    if let Some(p) = self.all_processes.iter().find(|x| x.key() == *key) {
                        let auto_tag = if (p.tags & TAG_AUTO_RULE) != 0 {
                            " · 自动效率规则"
                        } else {
                            ""
                        };
                        let startup_tag = p
                            .startup_match
                            .as_ref()
                            .map(|m| format!(" · 开机自启: {}", m.source_label))
                            .unwrap_or_default();
                        let path_or_cmd = if !p.command_line.is_empty() {
                            p.command_line.as_str()
                        } else if !p.image_path.is_empty() {
                            p.image_path.as_str()
                        } else {
                            "受系统保护或无路径"
                        };
                        (
                            format!(
                                "{} (PID {}){}{} · {}",
                                p.name, p.pid, auto_tag, startup_tag, path_or_cmd
                            ),
                            COL_TEXT_DESC,
                        )
                    } else {
                        (
                            format!(
                                "共 {} 个进程 · 内存占用 {}%",
                                self.all_processes.len(),
                                self.perf.mem_load_percent
                            ),
                            COL_TEXT_MUTED,
                        )
                    }
                }
                None => (
                    format!(
                        "共 {} 个进程 · 内存占用 {}% · 点击右上角 ? 查看快捷键与框选说明",
                        self.all_processes.len(),
                        self.perf.mem_load_percent
                    ),
                    COL_TEXT_MUTED,
                ),
            }
        };

        draw_single_line(mem_dc, self.gdi.font_l3, text_col, &summary_text, trc, DT_LEFT);

        SetBkMode(mem_dc, old_bk);

        BitBlt(target_hdc, card.left, card.top, cw, ch, mem_dc, 0, 0, SRCCOPY);
        SelectObject(mem_dc, old_bm);
        DeleteObject(mem_bm as *mut c_void);
        DeleteDC(mem_dc);
    }

    /// 悬浮操作坞左侧：实时选中数量徽章（N > 0 显示淡蓝数字小徽章；N == 0 显示柔和次要计数）
    unsafe fn paint_action_dock_badge(&self, target_hdc: HDC, rect: RECT) {
        let rw = rect.right - rect.left;
        let rh = rect.bottom - rect.top;
        if rw <= 24 || rh <= 16 {
            return;
        }

        let mem_dc = CreateCompatibleDC(target_hdc);
        let mem_bm = CreateCompatibleBitmap(target_hdc, rw, rh);
        if mem_dc.is_null() || mem_bm.is_null() {
            if !mem_bm.is_null() {
                DeleteObject(mem_bm as *mut c_void);
            }
            if !mem_dc.is_null() {
                DeleteDC(mem_dc);
            }
            return;
        }
        let old_bm = SelectObject(mem_dc, mem_bm as *mut c_void);

        let local = RECT {
            left: 0,
            top: 0,
            right: rw,
            bottom: rh,
        };
        FillRect(mem_dc, &local, self.gdi.card_brush);

        let d = self.dpi;
        let old_bk = SetBkMode(mem_dc, TRANSPARENT as i32);
        let count = self.action_target_count();
        let pill_h = scale_dpi(24, d).min(rh);
        let pill_y = (rh - pill_h) / 2;
        let cursor_x = if count > 0 {
            let label = if !self.checked_keys.is_empty() {
                format!("已选 {} 项", count)
            } else {
                format!("高亮 {} 项", count)
            };
            let tw = measure_str_w(mem_dc, self.gdi.font_l2, &label);
            let pw = (tw + scale_dpi(18, d)).min(rw);
            let prc = RECT {
                left: 0,
                top: pill_y,
                right: pw,
                bottom: pill_y + pill_h,
            };
            draw_round_rect(
                mem_dc,
                prc.left as f32 + 0.5,
                prc.top as f32 + 0.5,
                (prc.right - prc.left) as f32 - 1.0,
                (prc.bottom - prc.top) as f32 - 1.0,
                (pill_h as f32) * 0.5,
                Some(colorref_to_argb(0xFF, COL_BLUE_TINT_BG)),
                Some((colorref_to_argb(0xFF, COL_BLUE_TINT_BD), 1.0)),
            );
            draw_single_line(mem_dc, self.gdi.font_l2, COL_BLUE, &label, prc, DT_CENTER);
            pw + scale_dpi(8, d)
        } else {
            let label = "已选 0 项";
            let tw = measure_str_w(mem_dc, self.gdi.font_l3, label) + scale_dpi(4, d);
            draw_single_line(
                mem_dc,
                self.gdi.font_l3,
                COL_TEXT_MUTED,
                label,
                RECT {
                    left: 0,
                    top: 0,
                    right: tw.min(rw),
                    bottom: rh,
                },
                DT_LEFT,
            );
            tw + scale_dpi(6, d)
        };

        if self.auto_refresh_paused && cursor_x + scale_dpi(44, d) <= rw {
            let p_txt = "已暂停";
            let pw = (measure_str_w(mem_dc, self.gdi.font_l3, p_txt) + scale_dpi(14, d))
                .min(rw - cursor_x);
            let prc = RECT {
                left: cursor_x,
                top: pill_y,
                right: cursor_x + pw,
                bottom: pill_y + pill_h,
            };
            draw_round_rect(
                mem_dc,
                prc.left as f32 + 0.5,
                prc.top as f32 + 0.5,
                (prc.right - prc.left) as f32 - 1.0,
                (prc.bottom - prc.top) as f32 - 1.0,
                (pill_h as f32) * 0.5,
                Some(colorref_to_argb(0xFF, rgb(0xFF, 0xF4, 0xE5))),
                Some((colorref_to_argb(0xFF, rgb(0xFF, 0xD6, 0xA5)), 1.0)),
            );
            draw_single_line(mem_dc, self.gdi.font_l3, COL_NUM_WARN, p_txt, prc, DT_CENTER);
        }

        SetBkMode(mem_dc, old_bk);
        BitBlt(target_hdc, rect.left, rect.top, rw, rh, mem_dc, 0, 0, SRCCOPY);
        SelectObject(mem_dc, old_bm);
        DeleteObject(mem_bm as *mut c_void);
        DeleteDC(mem_dc);
    }

    /// 自绘 Apple Sonoma 侧边栏药丸、macOS 连体分段控制器、筛选胶囊及 SwiftUI 按钮（全 GDI+ 抗锯齿）
    unsafe fn on_draw_item(&self, dis: &DRAWITEMSTRUCT) {
        let hdc = dis.hDC;
        let rc = dis.rcItem;
        let id = dis.CtlID as i32;
        let pressed = (dis.itemState & ODS_SELECTED) != 0;
        let hovered = HOVERED_BTN_HWND.load(Ordering::Relaxed) == dis.hwndItem as usize;
        let w_f = (rc.right - rc.left) as f32;
        let h_f = (rc.bottom - rc.top) as f32;

        // ===== 1. macOS 系统设置风格侧边栏药丸（无生硬左竖条） =====
        if id == ID_NAV_PROCESSES || id == ID_NAV_PERFORMANCE {
            FillRect(hdc, &rc, self.gdi.sidebar_brush);
            let active = (id == ID_NAV_PROCESSES && self.active_page == ActivePage::Processes)
                || (id == ID_NAV_PERFORMANCE && self.active_page == ActivePage::Performance);

            let (fill_opt, text_col) = if active {
                (Some(colorref_to_argb(0xFF, COL_BLUE_TINT_BG)), COL_BLUE)
            } else if hovered {
                (Some(colorref_to_argb(0xFF, rgb(0xE6, 0xE6, 0xEC))), COL_TEXT_PRIMARY)
            } else {
                (None, COL_TEXT_DESC)
            };

            if fill_opt.is_some() {
                draw_round_rect(
                    hdc,
                    rc.left as f32 + 0.5,
                    rc.top as f32 + 0.5,
                    w_f - 1.0,
                    h_f - 1.0,
                    scale_dpi(8, self.dpi) as f32,
                    fill_opt,
                    None,
                );
            }

            // SF Symbols 风格侧边栏细线条单色矢量图标
            let icon_sz = scale_dpi(14, self.dpi) as f32;
            let icon_cx = rc.left as f32 + scale_dpi(17, self.dpi) as f32;
            let icon_cy = rc.top as f32 + h_f * 0.5;
            let stroke_w = (1.5 * self.dpi as f32 / 96.0).max(1.35);
            if id == ID_NAV_PROCESSES {
                draw_icon_nav_list(hdc, icon_cx, icon_cy, icon_sz, stroke_w, text_col);
            } else {
                draw_icon_nav_activity(hdc, icon_cx, icon_cy, icon_sz, stroke_w, text_col);
            }

            let mut text_buf = [0u16; 32];
            let len = GetWindowTextW(dis.hwndItem, text_buf.as_mut_ptr(), text_buf.len() as i32);
            if len > 0 {
                let old_font = SelectObject(hdc, self.gdi.font_l2 as *mut c_void);
                let old_bk = SetBkMode(hdc, TRANSPARENT as i32);
                SetTextColor(hdc, text_col);
                let mut trc = RECT {
                    left: rc.left + scale_dpi(32, self.dpi),
                    top: rc.top,
                    right: rc.right - scale_dpi(8, self.dpi),
                    bottom: rc.bottom,
                };
                DrawTextW(
                    hdc,
                    text_buf.as_ptr(),
                    len,
                    &mut trc,
                    DT_SINGLELINE | DT_LEFT | DT_VCENTER | DT_NOPREFIX,
                );
                SetBkMode(hdc, old_bk);
                SelectObject(hdc, old_font);
            }
            return;
        }

        // ===== 2. macOS 连体分段控制器滑块（[按软件聚合 | 进程树 | 平铺]） =====
        let is_view_btn = matches!(id, ID_VIEW_GROUPED | ID_VIEW_TREE | ID_VIEW_FLAT);
        if is_view_btn {
            FillRect(hdc, &rc, self.gdi.seg_track_brush);
            let active = (id == ID_VIEW_GROUPED && self.view_mode == ViewMode::Grouped)
                || (id == ID_VIEW_TREE && self.view_mode == ViewMode::Tree)
                || (id == ID_VIEW_FLAT && self.view_mode == ViewMode::Flat);

            if active {
                draw_segment_thumb(
                    hdc,
                    rc.left as f32 + 0.5,
                    rc.top as f32 + 0.5,
                    w_f - 1.0,
                    h_f - 1.0,
                    scale_dpi(6, self.dpi) as f32,
                );
            } else if hovered {
                draw_round_rect(
                    hdc,
                    rc.left as f32 + 0.5,
                    rc.top as f32 + 0.5,
                    w_f - 1.0,
                    h_f - 1.0,
                    scale_dpi(6, self.dpi) as f32,
                    Some(colorref_to_argb(0xFF, rgb(0xED, 0xED, 0xF2))),
                    None,
                );
            }

            let mut text_buf = [0u16; 32];
            let len = GetWindowTextW(dis.hwndItem, text_buf.as_mut_ptr(), text_buf.len() as i32);
            if len > 0 {
                let old_font = SelectObject(hdc, self.gdi.font_l2 as *mut c_void);
                let old_bk = SetBkMode(hdc, TRANSPARENT as i32);
                SetTextColor(hdc, if active { COL_TEXT_PRIMARY } else { COL_TEXT_DESC });
                let mut trc = rc;
                DrawTextW(
                    hdc,
                    text_buf.as_ptr(),
                    len,
                    &mut trc,
                    DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_NOPREFIX,
                );
                SetBkMode(hdc, old_bk);
                SelectObject(hdc, old_font);
            }
            return;
        }

        // ===== 2.2 搜索框右侧紧凑圆形一键清空 `×` 按钮（#D1D5DB 常态 / #9CA3AF 悬停 + 纯白细线 ×） =====
        if id == ID_BTN_SEARCH_CLEAR {
            FillRect(hdc, &rc, self.gdi.search_brush);
            let bg_col = if pressed {
                COL_SEARCH_CLEAR_PRESS
            } else if hovered {
                COL_SEARCH_CLEAR_HOVER
            } else {
                COL_SEARCH_CLEAR_BG
            };
            let cx = rc.left as f32 + w_f * 0.5;
            let cy = rc.top as f32 + h_f * 0.5 + if pressed { 0.4 } else { 0.0 };
            let diameter = (w_f.min(h_f) - 2.0).max(12.0);
            draw_search_clear_button(hdc, cx, cy, diameter, bg_col, rgb(0xFF, 0xFF, 0xFF));
            return;
        }

        // ===== 2.5 顶部 4 枚 Apple 极简 32×32 纯白圆角矢量图标按钮（查占用 / 刷新 / 暂停播放 / 帮助） =====
        if matches!(
            id,
            ID_BTN_FILE_LOCK | ID_BTN_REFRESH | ID_BTN_PAUSE | ID_BTN_HELP
        ) {
            FillRect(hdc, &rc, self.gdi.bg_brush);
            let is_paused_accent = id == ID_BTN_PAUSE && self.auto_refresh_paused;
            let (fill_col, border_col, icon_col) = if is_paused_accent {
                let bg = if pressed {
                    rgb(0xFF, 0xE2, 0xBF)
                } else if hovered {
                    rgb(0xFF, 0xEC, 0xD2)
                } else {
                    rgb(0xFF, 0xF4, 0xE5)
                };
                (bg, rgb(0xFF, 0xD4, 0xA3), rgb(0xFF, 0x95, 0x00))
            } else {
                let bg = if pressed {
                    COL_BTN_PRESS_BG
                } else if hovered {
                    COL_BTN_HOVER_BG
                } else {
                    COL_CARD
                };
                let bd = if hovered {
                    rgb(0xC7, 0xC7, 0xCC)
                } else {
                    COL_BORDER
                };
                let ic = if hovered {
                    COL_TEXT_PRIMARY
                } else {
                    COL_TEXT_DESC
                };
                (bg, bd, ic)
            };

            draw_round_rect(
                hdc,
                rc.left as f32 + 0.5,
                rc.top as f32 + 0.5,
                w_f - 1.0,
                h_f - 1.0,
                scale_dpi(8, self.dpi) as f32,
                Some(colorref_to_argb(0xFF, fill_col)),
                Some((colorref_to_argb(0xFF, border_col), 1.0)),
            );

            let cx = rc.left as f32 + w_f * 0.5;
            let cy = rc.top as f32 + h_f * 0.5 + if pressed { 0.8 } else { 0.0 };
            let icon_sz = scale_dpi(14, self.dpi) as f32;
            let stroke_w = (1.5 * self.dpi as f32 / 96.0).max(1.35);

            match id {
                ID_BTN_FILE_LOCK => {
                    draw_icon_file_lock(hdc, cx, cy, icon_sz, stroke_w, icon_col);
                }
                ID_BTN_REFRESH => {
                    draw_icon_refresh(hdc, cx, cy, icon_sz, stroke_w, icon_col);
                }
                ID_BTN_PAUSE => {
                    draw_icon_pause_play(
                        hdc,
                        cx,
                        cy,
                        icon_sz,
                        self.auto_refresh_paused,
                        stroke_w,
                        icon_col,
                    );
                }
                ID_BTN_HELP => {
                    draw_icon_help(hdc, cx, cy, icon_sz, stroke_w, icon_col);
                }
                _ => {}
            }
            return;
        }

        // ===== 3. 无框 Apple Tab 筛选栏与悬浮操作坞按钮（含禁用灰态质感） =====
        let is_dock_btn = matches!(
            id,
            ID_BTN_SELECT_ALL
                | ID_BTN_CLEAR_SEL
                | ID_BTN_ECO_ON
                | ID_BTN_TRIM_MEM
                | ID_BTN_MORE
                | ID_BTN_TERMINATE
        );
        if id == ID_BTN_MIN_TRAY {
            FillRect(hdc, &rc, self.gdi.sidebar_brush);
        } else if is_dock_btn {
            FillRect(hdc, &rc, self.gdi.card_brush);
        } else {
            FillRect(hdc, &rc, self.gdi.bg_brush);
        }

        let is_filter_tab = (ID_FILTER_BASE..ID_FILTER_BASE + FILTER_COUNT as i32).contains(&id);
        let is_active_tab =
            is_filter_tab && (id - ID_FILTER_BASE) as usize == self.filter_mode as usize;
        let is_dock_micro = matches!(id, ID_BTN_SELECT_ALL | ID_BTN_CLEAR_SEL);
        let has_targets = self.action_target_count() > 0;

        let (fill_opt, border_opt, text_col) = if is_filter_tab {
            if is_active_tab {
                let bg = if pressed {
                    COL_BLUE_PRESS
                } else if hovered {
                    COL_BLUE_HOVER
                } else {
                    COL_BLUE
                };
                (Some(bg), None, rgb(0xFF, 0xFF, 0xFF))
            } else if pressed {
                (Some(rgb(0xDC, 0xE2, 0xEC)), None, COL_TEXT_PRIMARY)
            } else if hovered {
                (Some(rgb(0xE4, 0xE9, 0xF1)), None, COL_TEXT_PRIMARY)
            } else {
                (None, None, COL_TEXT_DESC)
            }
        } else if is_dock_micro {
            // 左侧规整浅灰微胶囊按钮（全选 / 清空）
            let bg = if pressed {
                COL_DOCK_PILL_PRESS
            } else if hovered {
                COL_DOCK_PILL_HOVER
            } else {
                COL_DOCK_PILL_BG
            };
            (Some(bg), Some(COL_BORDER), COL_TEXT_DESC)
        } else if id == ID_BTN_HIDE_SYS && self.hide_system_procs {
            (Some(COL_BLUE_TINT_BG), Some(COL_BLUE_TINT_BD), COL_BLUE)
        } else {
            match id {
                ID_BTN_ECO_ON => {
                    if !has_targets {
                        (Some(COL_DIS_BG), Some(COL_DIS_BORDER), COL_DIS_TEXT)
                    } else {
                        let bg = if pressed {
                            COL_TEAL_PRESS_BG
                        } else if hovered {
                            COL_TEAL_HOVER_BG
                        } else {
                            COL_TEAL_BG
                        };
                        (Some(bg), Some(COL_TEAL_BD), COL_TEAL_FG)
                    }
                }
                ID_BTN_TRIM_MEM => {
                    if !has_targets {
                        (Some(COL_DIS_BG), Some(COL_DIS_BORDER), COL_DIS_TEXT)
                    } else {
                        let bg = if pressed {
                            COL_BLUE_PRESS
                        } else if hovered {
                            COL_BLUE_HOVER
                        } else {
                            COL_BLUE
                        };
                        (Some(bg), None, rgb(0xFF, 0xFF, 0xFF))
                    }
                }
                ID_BTN_MORE => {
                    if !has_targets {
                        (Some(COL_DIS_BG), Some(COL_DIS_BORDER), COL_DIS_TEXT)
                    } else {
                        let bg = if pressed {
                            COL_BTN_PRESS_BG
                        } else if hovered {
                            COL_BTN_HOVER_BG
                        } else {
                            COL_CARD
                        };
                        let bd = if hovered {
                            rgb(0xBD, 0xC8, 0xD8)
                        } else {
                            COL_BTN_BORDER
                        };
                        (Some(bg), Some(bd), COL_TEXT_PRIMARY)
                    }
                }
                ID_BTN_TERMINATE => {
                    if !has_targets {
                        (Some(COL_DIS_BG), Some(COL_DIS_BORDER), COL_DIS_TEXT)
                    } else if pressed {
                        (Some(COL_DANGER_PRESS), None, rgb(0xFF, 0xFF, 0xFF))
                    } else if hovered {
                        (Some(COL_DANGER_SOLID), None, rgb(0xFF, 0xFF, 0xFF))
                    } else {
                        (Some(COL_DANGER_BG), Some(COL_DANGER_BORDER), COL_DANGER_TEXT)
                    }
                }
                _ => {
                    let bg = if pressed {
                        COL_BTN_PRESS_BG
                    } else if hovered {
                        COL_BTN_HOVER_BG
                    } else {
                        COL_CARD
                    };
                    let bd = if hovered {
                        rgb(0xBD, 0xC8, 0xD8)
                    } else {
                        COL_BTN_BORDER
                    };
                    (Some(bg), Some(bd), COL_TEXT_PRIMARY)
                }
            }
        };

        let radius = if is_filter_tab || is_dock_micro {
            (h_f * 0.5).min(scale_dpi(14, self.dpi) as f32)
        } else {
            scale_dpi(8, self.dpi) as f32
        };

        if fill_opt.is_some() || border_opt.is_some() {
            draw_round_rect(
                hdc,
                rc.left as f32 + 0.5,
                rc.top as f32 + 0.5,
                w_f - 1.0,
                h_f - 1.0,
                radius,
                fill_opt.map(|fc| colorref_to_argb(0xFF, fc)),
                border_opt.map(|bc| (colorref_to_argb(0xFF, bc), 1.0)),
            );
        }

        let mut text_buf = [0u16; 96];
        let len = GetWindowTextW(dis.hwndItem, text_buf.as_mut_ptr(), text_buf.len() as i32);
        if len > 0 {
            let old_font = SelectObject(hdc, self.gdi.font_l2 as *mut c_void);
            let old_bk = SetBkMode(hdc, TRANSPARENT as i32);
            SetTextColor(hdc, text_col);

            let mut trc = rc;
            if pressed {
                trc.top += 1;
                trc.bottom += 1;
            }
            DrawTextW(
                hdc,
                text_buf.as_ptr(),
                len,
                &mut trc,
                DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            );

            SetBkMode(hdc, old_bk);
            SelectObject(hdc, old_font);
        }
    }

    /// 浅色表头自绘
    unsafe fn on_header_custom_draw(&self, nmcd: &NMCUSTOMDRAW) -> LRESULT {
        match nmcd.dwDrawStage {
            CDDS_PREPAINT => {
                let hdc = nmcd.hdc;
                let rc = nmcd.rc;
                SetBkColor(hdc, COL_HEADER_BG);
                ExtTextOutW(hdc, 0, 0, ETO_OPAQUE, &rc, null(), 0, null());
                let old_pen = SelectObject(hdc, self.gdi.border_pen as *mut c_void);
                MoveToEx(hdc, rc.left, rc.bottom - 1, null_mut());
                LineTo(hdc, rc.right, rc.bottom - 1);
                SelectObject(hdc, old_pen);
                CDRF_NOTIFYITEMDRAW as LRESULT
            }
            CDDS_ITEMPREPAINT => {
                let col = nmcd.dwItemSpec as i32;
                let hdc = nmcd.hdc;
                let rc = nmcd.rc;

                SetBkColor(hdc, COL_HEADER_BG);
                ExtTextOutW(hdc, 0, 0, ETO_OPAQUE, &rc, null(), 0, null());

                // macOS 无竖线清爽表头：仅保留极淡底边分割线，缩小左右内边距确保 CPU % 永不截断
                let old_pen = SelectObject(hdc, self.gdi.border_pen as *mut c_void);
                MoveToEx(hdc, rc.left, rc.bottom - 1, null_mut());
                LineTo(hdc, rc.right, rc.bottom - 1);
                SelectObject(hdc, old_pen);

                if let Some(&base_title) = COL_TITLES.get(col as usize) {
                    let active_col = match self.sort_col {
                        SortColumn::Name => COL_NAME,
                        SortColumn::Status => COL_STATUS,
                        SortColumn::Summary => COL_DESC,
                        SortColumn::Cpu => COL_CPU,
                        SortColumn::Memory => COL_MEM,
                        SortColumn::Disk => COL_DISK,
                        SortColumn::Uptime => COL_UPTIME,
                    };
                    let title = if col == active_col {
                        if self.sort_desc {
                            format!("{base_title} ▼")
                        } else {
                            format!("{base_title} ▲")
                        }
                    } else {
                        base_title.to_owned()
                    };

                    let pad = scale_dpi(5, self.dpi);
                    let trc = RECT {
                        left: rc.left + pad,
                        top: rc.top,
                        right: rc.right - pad,
                        bottom: rc.bottom - 1,
                    };
                    let align = if col >= COL_CPU { DT_RIGHT } else { DT_LEFT };
                    let text_col = if col == active_col {
                        COL_BLUE
                    } else {
                        COL_HEADER_TEXT
                    };
                    let old_bk = SetBkMode(hdc, TRANSPARENT as i32);
                    draw_single_line(hdc, self.gdi.font_mini, text_col, &title, trc, align);
                    SetBkMode(hdc, old_bk);
                }

                CDRF_SKIPDEFAULT as LRESULT
            }
            _ => CDRF_DODEFAULT as LRESULT,
        }
    }

    fn on_snapshot_ready(&mut self) {
        let Some(result) = self.collector.take_latest() else {
            return;
        };

        if self.is_dragging() {
            self.deferred_result = Some(result);
            return;
        }
        self.apply_snapshot_result(result);
    }

    fn apply_snapshot_result(&mut self, result: CollectResult) {
        if !self.initial_cpu_scheduled {
            self.initial_cpu_scheduled = true;
            unsafe { SetTimer(self.hwnd, TIMER_INITIAL_CPU, 500, None) };
        } else {
            self.next_tick_id = self.next_tick_id.wrapping_add(1).max(1);
            push_bounded(
                &mut self.perf_history,
                PerfHistoryPoint::from_snapshot(
                    self.next_tick_id,
                    &result.perf,
                    &result.processes,
                ),
                HISTORY_CAP,
            );
        }

        self.perf = result.perf;
        let new_procs = result.processes;

        if let Some(trim) = self.pending_trim.take() {
            let after_mb: f64 = new_procs
                .iter()
                .filter(|p| trim.keys.contains(&p.key()))
                .map(|p| p.working_set_mb)
                .sum();
            let freed_mb = (trim.before_mb - after_mb).max(0.0);
            self.last_feedback = format!(
                "释放物理内存完成：成功 {} 项，跳过核心保护 {} 项（约释放 {:.1} MB 物理内存）",
                trim.succeeded, trim.skipped_protected, freed_mb
            );
        }

        let alive: HashSet<ProcessKey> = new_procs.iter().map(ProcessInfo::key).collect();
        let alive_groups: HashSet<String> = new_procs.iter().map(|p| p.group_key.clone()).collect();
        self.checked_keys.retain(|k| alive.contains(k));
        self.selected_rows.retain(|rid| match rid {
            RowId::Process(k) => alive.contains(k),
            RowId::Group(g) => alive_groups.contains(g),
        });
        if let Some(ref fid) = self.focused_row {
            let still_alive = match fid {
                RowId::Process(k) => alive.contains(k),
                RowId::Group(g) => alive_groups.contains(g),
            };
            if !still_alive {
                self.focused_row = None;
            }
        }

        self.all_processes = new_procs;
        self.perf_renderer.mark_dirty();

        // 最小化到托盘期间仅更新托盘提示、跳过隐藏列表重绘以极致省电省内存
        if self.in_tray {
            self.update_tray_tooltip();
            return;
        }

        self.update_filter_button_counts();
        self.rebuild_visible_and_sync();

        unsafe {
            InvalidateRect(self.hwnd, &self.rects.sidebar_mini_card, FALSE);
            match self.active_page {
                ActivePage::Processes => {
                    InvalidateRect(self.hwnd, &self.rects.detail_card, FALSE);
                }
                ActivePage::Performance => {
                    InvalidateRect(self.hwnd, &self.rects.content_area, FALSE);
                }
            }
        }
    }

    fn base_process_visible(&self, p: &ProcessInfo) -> bool {
        if self.hide_system_procs && is_system_hidden_proc(p) {
            return false;
        }
        true
    }

    fn update_filter_button_counts(&mut self) {
        for (i, mode) in FilterMode::ALL_MODES.iter().enumerate() {
            let count = self
                .all_processes
                .iter()
                .filter(|p| self.base_process_visible(p) && mode.matches(p))
                .count();
            if self.filter_counts[i] != count {
                self.filter_counts[i] = count;
                let text = to_wide(&format!("{} ({count})", mode.base_label()));
                unsafe {
                    SetWindowTextW(self.filter_btns[i], text.as_ptr());
                    InvalidateRect(self.filter_btns[i], null(), FALSE);
                }
            }
        }
    }

    /// 构建三视角渲染行（平铺 / 软件聚合 / 进程树）并增量同步 ListView
    fn rebuild_visible_and_sync(&mut self) {
        let query_lower = self.search_query.trim().to_ascii_lowercase();
        let mut filtered: Vec<usize> = self
            .all_processes
            .iter()
            .enumerate()
            .filter(|(_, p)| self.base_process_visible(p) && self.filter_mode.matches(p))
            .filter(|(_, p)| {
                if query_lower.is_empty() {
                    true
                } else {
                    matches_search(p, &query_lower)
                }
            })
            .map(|(idx, _)| idx)
            .collect();

        let sort_col = self.sort_col;
        let sort_desc = self.sort_desc;
        let in_clean_tab = self.filter_mode == FilterMode::RecommendClean;

        let cmp_proc = |ia: usize, ib: usize| -> std::cmp::Ordering {
            let a = &self.all_processes[ia];
            let b = &self.all_processes[ib];

            if in_clean_tab && matches!(sort_col, SortColumn::Memory | SortColumn::Status) {
                let tier_a = clean_tab_tier(a.tags);
                let tier_b = clean_tab_tier(b.tags);
                if tier_a != tier_b {
                    return tier_b.cmp(&tier_a);
                }
            }

            let ord = match sort_col {
                SortColumn::Name => a
                    .name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
                    .then_with(|| a.pid.cmp(&b.pid)),
                SortColumn::Status => resolve_process_conclusion(a)
                    .sort_rank
                    .cmp(&resolve_process_conclusion(b).sort_rank)
                    .then_with(|| a.working_set_bytes.cmp(&b.working_set_bytes)),
                SortColumn::Summary => build_summary_cell(a)
                    .cmp(&build_summary_cell(b))
                    .then_with(|| a.pid.cmp(&b.pid)),
                SortColumn::Cpu => a
                    .cpu_percent
                    .total_cmp(&b.cpu_percent)
                    .then_with(|| a.working_set_bytes.cmp(&b.working_set_bytes)),
                SortColumn::Memory => a
                    .working_set_bytes
                    .cmp(&b.working_set_bytes)
                    .then_with(|| a.pid.cmp(&b.pid)),
                SortColumn::Disk => a
                    .disk_bytes_per_sec
                    .total_cmp(&b.disk_bytes_per_sec)
                    .then_with(|| a.working_set_bytes.cmp(&b.working_set_bytes)),
                SortColumn::Uptime => a
                    .uptime_secs
                    .cmp(&b.uptime_secs)
                    .then_with(|| a.pid.cmp(&b.pid)),
            };
            if sort_desc {
                ord.reverse()
            } else {
                ord
            }
        };

        let new_rows: Vec<DisplayRow> = match self.view_mode {
            ViewMode::Flat => {
                filtered.sort_by(|&a, &b| cmp_proc(a, b));
                filtered
                    .into_iter()
                    .map(|proc_idx| DisplayRow::ProcessItem {
                        proc_idx,
                        prefix: String::new(),
                        in_group_child: false,
                    })
                    .collect()
            }
            ViewMode::Grouped => self.build_grouped_rows(&filtered, &cmp_proc),
            ViewMode::Tree => self.build_tree_rows(&filtered, &cmp_proc),
        };

        let old_count = self.display_rows.len();
        self.display_rows = new_rows;
        let new_count = self.display_rows.len();
        if let Some(hr) = self.hover_row {
            if (hr as usize) >= new_count {
                self.hover_row = None;
            }
        }

        let mut row_icons: Vec<i32> = Vec::with_capacity(new_count);
        for row in &self.display_rows {
            let icon_path = match row {
                DisplayRow::GroupHeader { icon_path, .. } => icon_path.as_str(),
                DisplayRow::ProcessItem { proc_idx, .. } => {
                    self.all_processes[*proc_idx].image_path.as_str()
                }
            };
            row_icons.push(self.icons.icon_index(icon_path));
        }
        self.display_icons = row_icons;

        self.is_rebuilding = true;
        unsafe {
            let top_index = SendMessageW(self.listview, LVM_GETTOPINDEX, 0, 0) as i32;
            SendMessageW(self.listview, WM_SETREDRAW, FALSE as WPARAM, 0);

            if old_count > new_count {
                for row in (new_count..old_count).rev() {
                    SendMessageW(self.listview, LVM_DELETEITEM, row as WPARAM, 0);
                }
            }

            for row in 0..new_count {
                let icon_idx = self.display_icons[row];
                let dr = &self.display_rows[row];
                let rid = dr.row_id(&self.all_processes);
                let checked = self.is_row_checked(dr);
                let selected = self.selected_rows.contains(&rid);
                let focused = self.focused_row.as_ref() == Some(&rid);

                let (name_s, status_s, desc_s, cpu_s, mem_s, disk_s, up_s) = match dr {
                    DisplayRow::GroupHeader {
                        label,
                        member_indices,
                        total_cpu,
                        total_mem_mb,
                        total_disk_bps,
                        max_uptime_secs,
                        conclusion,
                        diagnosis,
                        expanded,
                        ..
                    } => {
                        let arrow = if *expanded { "▼" } else { "▶" };
                        let n = format!("{} {} ({})", arrow, label, member_indices.len());
                        (
                            n,
                            conclusion.label.to_owned(),
                            diagnosis.clone(),
                            format!("{:.1}%", total_cpu),
                            format!("{:.1} MB", total_mem_mb),
                            format_disk_rate(*total_disk_bps),
                            format_uptime(*max_uptime_secs),
                        )
                    }
                    DisplayRow::ProcessItem {
                        proc_idx, prefix, ..
                    } => {
                        let p = &self.all_processes[*proc_idx];
                        let n = if prefix.is_empty() {
                            p.name.clone()
                        } else {
                            format!("{prefix}{}", p.name)
                        };
                        (
                            n,
                            resolve_process_conclusion(p).label.to_owned(),
                            build_summary_cell(p),
                            format!("{:.1}%", p.cpu_percent),
                            format!("{:.1} MB", p.working_set_mb),
                            format_disk_rate(p.disk_bytes_per_sec),
                            format_uptime(p.uptime_secs),
                        )
                    }
                };

                let name_w = to_wide(&name_s);
                let status_w = to_wide(&status_s);
                let desc_w = to_wide(&desc_s);
                let cpu_w = to_wide(&cpu_s);
                let mem_w = to_wide(&mem_s);
                let disk_w = to_wide(&disk_s);
                let up_w = to_wide(&up_s);

                let mut item: LVITEMW = std::mem::zeroed();
                item.mask = LVIF_TEXT | LVIF_PARAM | LVIF_IMAGE;
                item.iItem = row as i32;
                item.iSubItem = COL_NAME;
                item.pszText = name_w.as_ptr() as *mut u16;
                item.lParam = row as LPARAM;
                item.iImage = icon_idx;

                if row < old_count {
                    SendMessageW(
                        self.listview,
                        LVM_SETITEMW,
                        0,
                        (&mut item as *mut LVITEMW) as LPARAM,
                    );
                } else {
                    SendMessageW(
                        self.listview,
                        LVM_INSERTITEMW,
                        0,
                        (&mut item as *mut LVITEMW) as LPARAM,
                    );
                }

                set_subitem_text(self.listview, row as i32, COL_STATUS, status_w.as_ptr());
                set_subitem_text(self.listview, row as i32, COL_DESC, desc_w.as_ptr());
                set_subitem_text(self.listview, row as i32, COL_CPU, cpu_w.as_ptr());
                set_subitem_text(self.listview, row as i32, COL_MEM, mem_w.as_ptr());
                set_subitem_text(self.listview, row as i32, COL_DISK, disk_w.as_ptr());
                set_subitem_text(self.listview, row as i32, COL_UPTIME, up_w.as_ptr());

                let state_bits = ((if checked { 2u32 } else { 1u32 }) << 12)
                    | if selected { LVIS_SELECTED } else { 0 }
                    | if focused { LVIS_FOCUSED } else { 0 };
                let mut state_item: LVITEMW = std::mem::zeroed();
                state_item.stateMask = LVIS_STATEIMAGEMASK | LVIS_SELECTED | LVIS_FOCUSED;
                state_item.state = state_bits;
                SendMessageW(
                    self.listview,
                    LVM_SETITEMSTATE,
                    row as WPARAM,
                    (&mut state_item as *mut LVITEMW) as LPARAM,
                );
            }

            if new_count > 0 && top_index > 0 {
                let target_top = top_index.min((new_count - 1) as i32);
                let cur_top = SendMessageW(self.listview, LVM_GETTOPINDEX, 0, 0) as i32;
                let delta = target_top - cur_top;
                if delta != 0 {
                    let mut item_rc: RECT = std::mem::zeroed();
                    item_rc.left = LVIR_BOUNDS as i32;
                    if SendMessageW(
                        self.listview,
                        LVM_GETITEMRECT,
                        0,
                        (&mut item_rc as *mut RECT) as LPARAM,
                    ) != 0
                    {
                        let row_h = (item_rc.bottom - item_rc.top).max(20);
                        SendMessageW(self.listview, LVM_SCROLL, 0, (delta * row_h) as LPARAM);
                    }
                }
            }

            SendMessageW(self.listview, WM_SETREDRAW, TRUE as WPARAM, 0);
            InvalidateRect(self.listview, null(), FALSE);
        }
        self.is_rebuilding = false;

        self.update_status_bar();
    }

    fn build_grouped_rows<F>(&self, filtered: &[usize], cmp_proc: &F) -> Vec<DisplayRow>
    where
        F: Fn(usize, usize) -> std::cmp::Ordering,
    {
        let mut buckets: HashMap<String, Vec<usize>> = HashMap::new();
        for &idx in filtered {
            let gk = self.all_processes[idx].group_key.clone();
            buckets.entry(gk).or_default().push(idx);
        }

        let mut groups: Vec<DisplayRow> = Vec::with_capacity(buckets.len());
        for (group_key, mut members) in buckets {
            // 组内排序：带可见主窗口的主进程置顶，其余子进程按当前排序列（默认内存降序）排列
            members.sort_by(|&a, &b| {
                let va = self.all_processes[a].has_visible_window;
                let vb = self.all_processes[b].has_visible_window;
                vb.cmp(&va).then_with(|| cmp_proc(a, b))
            });
            if members.len() == 1 {
                groups.push(DisplayRow::ProcessItem {
                    proc_idx: members[0],
                    prefix: String::new(),
                    in_group_child: false,
                });
                continue;
            }

            let mut total_cpu = 0.0f32;
            let mut total_mem_mb = 0.0f64;
            let mut total_disk_bps = 0.0f64;
            let mut max_uptime_secs = 0u64;
            let mut all_protected = true;
            let mut has_any_protected = false;
            let mut has_non_cleanable_system = false;
            let mut has_running_main = false;
            let mut has_bg_leech = false;
            let mut cleanable_count = 0usize;
            let mut dormant_tab_count = 0usize;
            let mut on_demand_count = 0usize;
            let mut has_eco = false;
            let mut has_auto_rule = false;
            let mut has_startup = false;
            let mut icon_path = String::new();
            let mut icon_from_visible = false;
            let mut icon_mem_best = 0u64;
            let mut main_window_title = String::new();
            let mut title_from_fg = false;
            let mut title_mem_best = 0u64;
            let mut label = String::new();

            for &m in &members {
                let p = &self.all_processes[m];
                total_cpu += p.cpu_percent;
                total_mem_mb += p.working_set_mb;
                total_disk_bps += p.disk_bytes_per_sec;
                max_uptime_secs = max_uptime_secs.max(p.uptime_secs);
                let prot = is_core_protected(p.tags);
                if prot {
                    has_any_protected = true;
                } else {
                    all_protected = false;
                }
                if (p.tags & TAG_SYSTEM) != 0
                    && (p.tags & (TAG_SAFE_DISABLE | TAG_ON_DEMAND_STOP | TAG_SAFE_KILL)) == 0
                {
                    has_non_cleanable_system = true;
                }
                if p.has_visible_window
                    || (p.tags & (TAG_BROWSER_MAIN | TAG_BROWSER_ENGINE)) != 0
                    || !p.family_window_owner.is_empty()
                {
                    has_running_main = true;
                }
                if !prot {
                    if (p.tags & TAG_BG_LEECH) != 0 {
                        has_bg_leech = true;
                    }
                    if (p.tags
                        & (TAG_BG_LEECH | TAG_SAFE_KILL | TAG_SAFE_DISABLE | TAG_PURE_BACKGROUND))
                        != 0
                    {
                        cleanable_count += 1;
                    }
                    if (p.tags & TAG_BROWSER_DORMANT_TAB) != 0 {
                        dormant_tab_count += 1;
                    }
                    if (p.tags & TAG_ON_DEMAND_STOP) != 0 {
                        on_demand_count += 1;
                    }
                }
                if (p.tags & TAG_ECO_QOS) != 0 {
                    has_eco = true;
                }
                if (p.tags & TAG_AUTO_RULE) != 0 {
                    has_auto_rule = true;
                }
                if (p.tags & TAG_STARTUP) != 0 {
                    has_startup = true;
                }
                if label.is_empty() && !p.group_label.is_empty() {
                    label = p.group_label.clone();
                }
                // 组头图标严格优先采用带可见窗口的主进程图标（绝不被后台子进程覆盖）
                if !p.image_path.is_empty() {
                    let take_icon = if icon_path.is_empty() {
                        true
                    } else if p.has_visible_window && !icon_from_visible {
                        true
                    } else if p.has_visible_window == icon_from_visible
                        && p.working_set_bytes > icon_mem_best
                    {
                        true
                    } else {
                        false
                    };
                    if take_icon {
                        icon_path = p.image_path.clone();
                        icon_from_visible = p.has_visible_window;
                        icon_mem_best = p.working_set_bytes;
                    }
                }
                // 采集主窗口标题摘要（优先前台焦点窗口，其次最大内存可见窗口）
                if p.has_visible_window && !p.window_title.is_empty() {
                    let take_title = main_window_title.is_empty()
                        || (p.is_foreground && !title_from_fg)
                        || (p.is_foreground == title_from_fg
                            && p.working_set_bytes > title_mem_best);
                    if take_title {
                        main_window_title = p.window_title.clone();
                        title_from_fg = p.is_foreground;
                        title_mem_best = p.working_set_bytes;
                    }
                }
            }
            if label.is_empty() {
                label = self.all_processes[members[0]].name.clone();
            }

            // 安全硬规则：混合了系统服务或受保护成员的宿主组（如 78 个混合 svchost），绝不标为绿色“建议清理”！
            // 仅当组内 100% 全为明确可停安全项（例如在“建议清理”筛选页下）时才标为建议清理。
            let is_mixed_system_host = !all_protected
                && !has_running_main
                && ((group_key == "family:svchost" && cleanable_count < members.len())
                    || has_any_protected
                    || has_non_cleanable_system);

            let conclusion = resolve_group_conclusion(
                all_protected,
                is_mixed_system_host,
                has_running_main,
                has_bg_leech,
                cleanable_count,
                dormant_tab_count,
                on_demand_count,
            );
            let cleanable_sub = cleanable_count + dormant_tab_count;
            let status_text = if !all_protected && !is_mixed_system_host && has_running_main && cleanable_sub > 0 {
                format!("运行中 (含 {cleanable_sub} 项)")
            } else {
                conclusion.label.to_owned()
            };
            let diagnosis = build_group_diagnosis(
                all_protected,
                is_mixed_system_host,
                has_running_main,
                &main_window_title,
                has_bg_leech,
                cleanable_count,
                dormant_tab_count,
                on_demand_count,
                max_uptime_secs,
            );

            let expanded = self.expanded_groups.contains(&group_key);
            groups.push(DisplayRow::GroupHeader {
                group_key,
                label,
                icon_path,
                member_indices: members,
                total_cpu,
                total_mem_mb,
                total_disk_bps,
                max_uptime_secs,
                conclusion,
                status_text,
                diagnosis,
                all_protected,
                has_eco,
                has_auto_rule,
                has_startup,
                expanded,
            });
        }

        let sort_col = self.sort_col;
        let sort_desc = self.sort_desc;
        groups.sort_by(|a, b| {
            let (na, ra, ca, ma, da, ua) = row_sort_metrics(a, &self.all_processes);
            let (nb, rb, cb, mb, db, ub) = row_sort_metrics(b, &self.all_processes);
            let ord = match sort_col {
                SortColumn::Name | SortColumn::Summary => na.cmp(&nb),
                SortColumn::Status => ra.cmp(&rb).then_with(|| ma.total_cmp(&mb)),
                SortColumn::Cpu => ca.total_cmp(&cb).then_with(|| ma.total_cmp(&mb)),
                SortColumn::Memory => ma.total_cmp(&mb).then_with(|| ca.total_cmp(&cb)),
                SortColumn::Disk => da.total_cmp(&db).then_with(|| ma.total_cmp(&mb)),
                SortColumn::Uptime => ua.cmp(&ub).then_with(|| ma.total_cmp(&mb)),
            };
            if sort_desc {
                ord.reverse()
            } else {
                ord
            }
        });

        let mut out = Vec::with_capacity(filtered.len() + groups.len());
        for g in groups {
            match g {
                DisplayRow::GroupHeader {
                    expanded,
                    ref member_indices,
                    ..
                } if expanded => {
                    let members = member_indices.clone();
                    let mlen = members.len();
                    out.push(g);
                    for (i, pidx) in members.into_iter().enumerate() {
                        let prefix = if i + 1 == mlen {
                            "└─ ".to_owned()
                        } else {
                            "├─ ".to_owned()
                        };
                        out.push(DisplayRow::ProcessItem {
                            proc_idx: pidx,
                            prefix,
                            in_group_child: true,
                        });
                    }
                }
                other => out.push(other),
            }
        }
        out
    }

    fn build_tree_rows<F>(&self, filtered: &[usize], cmp_proc: &F) -> Vec<DisplayRow>
    where
        F: Fn(usize, usize) -> std::cmp::Ordering,
    {
        let mut pid_to_idx: HashMap<u32, usize> = HashMap::with_capacity(filtered.len());
        for &idx in filtered {
            pid_to_idx.insert(self.all_processes[idx].pid, idx);
        }

        let mut children: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut roots: Vec<usize> = Vec::new();

        for &idx in filtered {
            let p = &self.all_processes[idx];
            let valid_parent = if p.parent_pid != 0 && p.parent_pid != p.pid {
                pid_to_idx.get(&p.parent_pid).copied().filter(|&pidx| {
                    let par = &self.all_processes[pidx];
                    par.create_time == 0 || p.create_time == 0 || par.create_time <= p.create_time
                })
            } else {
                None
            };

            if let Some(pidx) = valid_parent {
                children.entry(pidx).or_default().push(idx);
            } else {
                roots.push(idx);
            }
        }

        roots.sort_by(|&a, &b| cmp_proc(a, b));
        for kids in children.values_mut() {
            kids.sort_by(|&a, &b| cmp_proc(a, b));
        }

        fn dfs(
            idx: usize,
            depth: usize,
            ancestor_more: &mut Vec<bool>,
            is_last: bool,
            children: &HashMap<usize, Vec<usize>>,
            visited: &mut HashSet<usize>,
            out: &mut Vec<DisplayRow>,
        ) {
            if !visited.insert(idx) {
                return;
            }
            let prefix = if depth == 0 {
                String::new()
            } else {
                let mut s = String::new();
                for &has_more in ancestor_more.iter().take(6) {
                    s.push_str(if has_more { "│  " } else { "   " });
                }
                s.push_str(if is_last { "└─ " } else { "├─ " });
                s
            };
            out.push(DisplayRow::ProcessItem {
                proc_idx: idx,
                prefix,
                in_group_child: false,
            });

            if let Some(kids) = children.get(&idx) {
                let len = kids.len();
                for (i, &kidx) in kids.iter().enumerate() {
                    if depth > 0 {
                        ancestor_more.push(!is_last);
                    }
                    dfs(kidx, depth + 1, ancestor_more, i + 1 == len, children, visited, out);
                    if depth > 0 {
                        ancestor_more.pop();
                    }
                }
            }
        }

        let mut visited = HashSet::with_capacity(filtered.len());
        let mut out = Vec::with_capacity(filtered.len());
        let mut ancestor_more = Vec::new();
        for (i, &ridx) in roots.iter().enumerate() {
            dfs(
                ridx,
                0,
                &mut ancestor_more,
                i + 1 == roots.len(),
                &children,
                &mut visited,
                &mut out,
            );
        }
        // 兜底：若存在任何孤立环，确保不丢行
        for &idx in filtered {
            if visited.insert(idx) {
                out.push(DisplayRow::ProcessItem {
                    proc_idx: idx,
                    prefix: String::new(),
                    in_group_child: false,
                });
            }
        }
        out
    }

    /// 当前勾选或高亮多选的目标进程数量（驱动操作坞启用/禁用态与「释放内存 (N)」角标）
    fn action_target_count(&self) -> usize {
        if !self.checked_keys.is_empty() {
            return self.checked_keys.len();
        }
        let (targets, _) = self.resolve_action_targets();
        targets.len()
    }

    fn update_status_bar(&self) {
        let count = self.action_target_count();
        let prev = self.last_dock_target_count.get();
        if prev != count {
            self.last_dock_target_count.set(count);
            let trim_label = if count > 0 {
                format!("释放内存 ({count})")
            } else {
                "释放内存".to_owned()
            };
            let wide = to_wide(&trim_label);
            unsafe {
                SetWindowTextW(self.btn_trim_mem, wide.as_ptr());
                for b in [
                    self.btn_eco_on,
                    self.btn_trim_mem,
                    self.btn_more,
                    self.btn_terminate,
                ] {
                    if !b.is_null() {
                        InvalidateRect(b, null(), FALSE);
                    }
                }
            }
        }
        unsafe {
            InvalidateRect(self.hwnd, &self.rects.dock_badge_rect, FALSE);
            InvalidateRect(self.hwnd, &self.rects.detail_card, FALSE);
        }
    }

    fn resolve_action_targets(&self) -> (Vec<&ProcessInfo>, bool) {
        if !self.checked_keys.is_empty() {
            let list = self
                .all_processes
                .iter()
                .filter(|p| self.checked_keys.contains(&p.key()))
                .collect();
            return (list, true);
        }

        if self.selected_rows.is_empty() {
            return (Vec::new(), false);
        }

        let mut seen: HashSet<ProcessKey> = HashSet::new();
        let mut out: Vec<&ProcessInfo> = Vec::new();

        for rid in &self.selected_rows {
            match rid {
                RowId::Process(key) => {
                    if seen.insert(*key) {
                        if let Some(p) = self.all_processes.iter().find(|x| x.key() == *key) {
                            out.push(p);
                        }
                    }
                }
                RowId::Group(gk) => {
                    for row in &self.display_rows {
                        if let DisplayRow::GroupHeader {
                            group_key,
                            member_indices,
                            ..
                        } = row
                        {
                            if group_key == gk {
                                for &idx in member_indices {
                                    let p = &self.all_processes[idx];
                                    if seen.insert(p.key()) {
                                        out.push(p);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        (out, false)
    }

    fn focused_single_process(&self) -> Option<&ProcessInfo> {
        match &self.focused_row {
            Some(RowId::Process(k)) => self.all_processes.iter().find(|p| p.key() == *k),
            Some(RowId::Group(gk)) => self.display_rows.iter().find_map(|r| match r {
                DisplayRow::GroupHeader {
                    group_key,
                    member_indices,
                    ..
                } if group_key == gk => member_indices.first().map(|&idx| &self.all_processes[idx]),
                _ => None,
            }),
            None => None,
        }
    }

    fn toggle_check_for_selected_rows(&mut self) {
        let mut keys: Vec<ProcessKey> = Vec::new();
        for row in &self.display_rows {
            let rid = row.row_id(&self.all_processes);
            if self.selected_rows.contains(&rid) {
                keys.extend(self.row_actionable_keys(row));
            }
        }
        if keys.is_empty() {
            if let Some(ref fid) = self.focused_row {
                if let Some(row) = self
                    .display_rows
                    .iter()
                    .find(|r| &r.row_id(&self.all_processes) == fid)
                {
                    keys.extend(self.row_actionable_keys(row));
                }
            }
        }
        if keys.is_empty() {
            return;
        }

        let any_unchecked = keys.iter().any(|k| !self.checked_keys.contains(k));
        for k in &keys {
            if any_unchecked {
                self.checked_keys.insert(*k);
            } else {
                self.checked_keys.remove(k);
            }
        }
        self.last_feedback = if any_unchecked {
            format!("已批量勾选 {} 个进程", keys.len())
        } else {
            format!("已取消勾选 {} 个进程", keys.len())
        };

        self.sync_selection_and_checks_visual();
        self.update_status_bar();
    }

    fn select_all_rows_highlight(&mut self) {
        self.selected_rows.clear();
        for row in &self.display_rows {
            self.selected_rows.insert(row.row_id(&self.all_processes));
        }
        self.sync_selection_and_checks_visual();
        self.last_feedback = format!(
            "已高亮全选 {} 行（按 Space 可批量打勾）",
            self.selected_rows.len()
        );
        self.update_status_bar();
    }

    fn show_context_menu(&mut self, pt: POINT) {
        let primary_proc = self.focused_single_process().cloned();
        let auto_rule_active = primary_proc
            .as_ref()
            .map(|p| self.auto_rules.contains(&p.name))
            .unwrap_or(false);
        let auto_rule_label = match &primary_proc {
            Some(p) if auto_rule_active => {
                format!("取消自动效率模式规则 ({})", p.name)
            }
            Some(p) => format!("每次启动自动开启效率模式 ({})", p.name),
            None => "每次启动自动开启效率模式".to_owned(),
        };
        let startup_info = primary_proc
            .as_ref()
            .and_then(|p| p.startup_match.clone());
        let startup_label = match &startup_info {
            Some(m) => format!("禁用开机自启 (可逆) — {}", m.source_label),
            None => "禁用开机自启 (当前项无自启记录)".to_owned(),
        };

        unsafe {
            let hmenu = CreatePopupMenu();
            if hmenu.is_null() {
                return;
            }
            AppendMenuW(hmenu, MF_STRING, ID_CTX_ECO_ON as usize, w!("开启效率模式 (EcoQoS)"));
            AppendMenuW(hmenu, MF_STRING, ID_CTX_ECO_OFF as usize, w!("恢复常规模式"));
            AppendMenuW(hmenu, MF_STRING, ID_CTX_TRIM_MEM as usize, w!("释放物理内存"));
            AppendMenuW(hmenu, MF_SEPARATOR, 0, null());

            let auto_w = to_wide(&auto_rule_label);
            let auto_flags = MF_STRING
                | if auto_rule_active { MF_CHECKED } else { 0 }
                | if primary_proc.is_none() { MF_GRAYED } else { 0 };
            AppendMenuW(hmenu, auto_flags, ID_CTX_TOGGLE_AUTO_ECO as usize, auto_w.as_ptr());

            let start_w = to_wide(&startup_label);
            let start_flags = MF_STRING | if startup_info.is_none() { MF_GRAYED } else { 0 };
            AppendMenuW(hmenu, start_flags, ID_CTX_DISABLE_STARTUP as usize, start_w.as_ptr());

            AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
            AppendMenuW(hmenu, MF_STRING, ID_CTX_SUSPEND as usize, w!("挂起进程"));
            AppendMenuW(hmenu, MF_STRING, ID_CTX_RESUME as usize, w!("恢复进程"));
            AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
            AppendMenuW(
                hmenu,
                MF_STRING,
                ID_CTX_TERMINATE as usize,
                w!("安全结束 / 停用服务..."),
            );
            AppendMenuW(
                hmenu,
                MF_STRING,
                ID_CTX_TERMINATE_TREE as usize,
                w!("结束整个进程树..."),
            );
            AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
            AppendMenuW(
                hmenu,
                MF_STRING,
                ID_CTX_TOGGLE_CHECK as usize,
                w!("勾选 / 取消勾选所选行 (Space)"),
            );

            let cmd = TrackPopupMenuEx(
                hmenu,
                TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
                pt.x,
                pt.y,
                self.hwnd,
                null(),
            ) as u32;
            DestroyMenu(hmenu);

            match cmd {
                ID_CTX_ECO_ON => self.run_batch_action(BatchAction::EnableEcoMode),
                ID_CTX_ECO_OFF => self.run_batch_action(BatchAction::DisableEcoMode),
                ID_CTX_TRIM_MEM => self.run_batch_action(BatchAction::TrimWorkingSet),
                ID_CTX_SUSPEND => self.run_batch_action(BatchAction::Suspend),
                ID_CTX_RESUME => self.run_batch_action(BatchAction::Resume),
                ID_CTX_TERMINATE => self.run_batch_action(BatchAction::TerminateOrStopService),
                ID_CTX_TERMINATE_TREE => self.run_terminate_process_tree(),
                ID_CTX_TOGGLE_AUTO_ECO => {
                    if let Some(p) = primary_proc {
                        self.toggle_auto_eco_rule(&p);
                    }
                }
                ID_CTX_DISABLE_STARTUP => {
                    if let Some(m) = startup_info {
                        self.run_disable_startup(&m);
                    }
                }
                ID_CTX_TOGGLE_CHECK => self.toggle_check_for_selected_rows(),
                _ => {}
            }
        }
    }

    fn toggle_auto_eco_rule(&mut self, proc_info: &ProcessInfo) {
        if is_core_protected(proc_info.tags) || proc_info.pid == std::process::id() {
            unsafe {
                MessageBoxW(
                    self.hwnd,
                    w!("系统核心保护进程或任务管理器自身不能添加到自动效率模式规则。"),
                    w!("安全红线保护"),
                    MB_OK | MB_ICONINFORMATION,
                );
            }
            return;
        }
        match self.auto_rules.toggle(&proc_info.name) {
            Ok(added) => {
                self.collector.update_auto_rules(self.auto_rules.snapshot_set());
                self.last_feedback = if added {
                    format!(
                        "已保存持久化规则：{} 每次启动将自动开启效率模式 (smart-task-manager.cfg)",
                        proc_info.name
                    )
                } else {
                    format!("已从自动效率规则中移除 {}", proc_info.name)
                };
                self.update_status_bar();
            }
            Err(err) => {
                let msg = to_wide(&err);
                unsafe {
                    MessageBoxW(
                        self.hwnd,
                        msg.as_ptr(),
                        w!("保存自动规则失败"),
                        MB_OK | MB_ICONWARNING,
                    );
                }
            }
        }
    }

    fn run_disable_startup(&mut self, m: &crate::startup::StartupMatch) {
        let prompt = format!(
            "确定要禁用以下开机自启项吗？\r\n\r\n  • 名称：{}\r\n  • 来源：{}\r\n\r\n本操作采用 Windows 标准 StartupApproved 标记（或将服务改为手动启动），完全可逆，不会删除原始注册表项或文件。",
            m.entry_name, m.source_label
        );
        let wide = to_wide(&prompt);
        let choice = unsafe {
            MessageBoxW(
                self.hwnd,
                wide.as_ptr(),
                w!("确认禁用开机自启"),
                MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
            )
        };
        if choice != IDYES {
            return;
        }
        match disable_startup_entry(m) {
            Ok(msg) => {
                self.last_feedback = msg;
                self.update_status_bar();
                self.collector.mark_startup_dirty();
            }
            Err(err) => {
                let werr = to_wide(&err);
                unsafe {
                    MessageBoxW(
                        self.hwnd,
                        werr.as_ptr(),
                        w!("禁用开机自启失败"),
                        MB_OK | MB_ICONWARNING,
                    );
                }
            }
        }
    }

    fn run_terminate_process_tree(&mut self) {
        let (targets, _) = self.resolve_action_targets();
        if targets.is_empty() {
            unsafe {
                MessageBoxW(
                    self.hwnd,
                    w!("请先选中或勾选至少一个目标进程。"),
                    w!("结束进程树"),
                    MB_OK | MB_ICONINFORMATION,
                );
            }
            return;
        }

        let root_pids: Vec<u32> = targets.iter().map(|p| p.pid).collect();
        let tree_targets = collect_process_tree_targets(&root_pids, &self.all_processes);
        let self_pid = std::process::id();
        let actionable: Vec<&ProcessInfo> = tree_targets
            .iter()
            .copied()
            .filter(|p| p.pid != self_pid && !is_core_protected(p.tags))
            .collect();

        if actionable.is_empty() {
            unsafe {
                MessageBoxW(
                    self.hwnd,
                    w!("该进程树内所有进程均受 [核心保护] 或为任务管理器自身，已被安全红线拦截。"),
                    w!("安全红线保护"),
                    MB_OK | MB_ICONINFORMATION,
                );
            }
            return;
        }

        let mut prompt = format!(
            "确定要结束整个进程树吗？（含全部子孙进程，共 {} 个非保护进程，将按子进程优先顺序结束）\r\n\r\n目标预览：\r\n",
            actionable.len()
        );
        for p in actionable.iter().take(10) {
            prompt.push_str(&format!(
                "  • {} (PID {}, {:.1} MB)\r\n",
                p.name, p.pid, p.working_set_mb
            ));
        }
        if actionable.len() > 10 {
            prompt.push_str(&format!("  … 其余 {} 个子进程\r\n", actionable.len() - 10));
        }

        let wide = to_wide(&prompt);
        let choice = unsafe {
            MessageBoxW(
                self.hwnd,
                wide.as_ptr(),
                w!("确认结束整个进程树"),
                MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
            )
        };
        if choice != IDYES {
            return;
        }

        let report = execute_batch(BatchAction::TerminateOrStopService, &tree_targets);
        let summary = report.format_summary(BatchAction::TerminateOrStopService);
        self.last_feedback = format!(
            "进程树{}",
            summary.lines().next().unwrap_or(&summary)
        );
        self.update_status_bar();
        if !report.failed.is_empty() {
            let wm = to_wide(&summary);
            unsafe {
                MessageBoxW(
                    self.hwnd,
                    wm.as_ptr(),
                    w!("结束进程树结果（部分失败）"),
                    MB_OK | MB_ICONWARNING,
                );
            }
        }
        self.collector.request_refresh();
    }

    fn select_all_visible(&mut self) {
        let self_pid = std::process::id();
        let mut added = 0usize;
        let mut skipped = 0usize;

        let mut all_visible_indices = HashSet::new();
        for row in &self.display_rows {
            match row {
                DisplayRow::GroupHeader { member_indices, .. } => {
                    for &idx in member_indices {
                        all_visible_indices.insert(idx);
                    }
                }
                DisplayRow::ProcessItem { proc_idx, .. } => {
                    all_visible_indices.insert(*proc_idx);
                }
            }
        }

        for idx in all_visible_indices {
            let p = &self.all_processes[idx];
            if p.pid == self_pid || is_core_protected(p.tags) {
                skipped += 1;
                continue;
            }
            if self.checked_keys.insert(p.key()) {
                added += 1;
            }
        }

        self.last_feedback = format!(
            "已全选当前筛选：新增勾选 {} 个进程，跳过核心保护/自身 {} 项",
            added, skipped
        );
        self.sync_selection_and_checks_visual();
        self.update_status_bar();
    }

    fn clear_all_checks(&mut self) {
        self.checked_keys.clear();
        self.selected_rows.clear();
        self.last_feedback = "已清空全部勾选与选中".to_owned();
        self.sync_selection_and_checks_visual();
        self.update_status_bar();
    }

    fn toggle_auto_refresh(&mut self) {
        self.auto_refresh_paused = !self.auto_refresh_paused;
        let tip = if self.auto_refresh_paused {
            w!("恢复自动刷新")
        } else {
            w!("暂停自动刷新")
        };
        update_tooltip(self.tooltip_hwnd, self.hwnd, self.btn_pause, tip);
        unsafe {
            InvalidateRect(self.btn_pause, null(), FALSE);
        }
        self.last_feedback = if self.auto_refresh_paused {
            "已暂停自动刷新（按 F5 或点刷新图标手动更新）".to_owned()
        } else {
            self.collector.request_refresh();
            "已恢复自动刷新（每 2 秒）".to_owned()
        };
        self.update_status_bar();
    }

    fn run_batch_action(&mut self, action: BatchAction) {
        let (targets, from_checks) = self.resolve_action_targets();
        if targets.is_empty() {
            unsafe {
                MessageBoxW(
                    self.hwnd,
                    w!("请先勾选左侧复选框，或按住鼠标下滑 / Ctrl / Shift 选中至少一个目标进程或聚合组。"),
                    w!("极简智能任务管理器"),
                    MB_OK | MB_ICONINFORMATION,
                );
            }
            return;
        }

        if action == BatchAction::TerminateOrStopService {
            let self_pid = std::process::id();
            let actionable: Vec<&ProcessInfo> = targets
                .iter()
                .copied()
                .filter(|p| p.pid != self_pid && !is_core_protected(p.tags))
                .collect();
            let protected_cnt = targets.len() - actionable.len();

            if actionable.is_empty() {
                unsafe {
                    MessageBoxW(
                        self.hwnd,
                        w!("当前目标均为 [核心保护] 或任务管理器自身，已被安全红线拦截。"),
                        w!("安全红线保护"),
                        MB_OK | MB_ICONINFORMATION,
                    );
                }
                return;
            }

            let source_label = if from_checks { "已勾选" } else { "划选高亮" };
            let service_hosts: Vec<&ProcessInfo> = actionable
                .iter()
                .copied()
                .filter(|p| !p.services.is_empty())
                .collect();
            let on_demand_cnt = actionable
                .iter()
                .filter(|p| (p.tags & TAG_ON_DEMAND_STOP) != 0)
                .count();
            let caution_cnt = actionable
                .iter()
                .filter(|p| {
                    (p.tags & (TAG_BROWSER_MAIN | TAG_BROWSER_ENGINE | TAG_APP_CHILD)) != 0
                })
                .count();

            let mut prompt = format!(
                "确定要对{}的 {} 个进程执行【安全结束 / 停用服务】吗？\r\n",
                source_label,
                actionable.len()
            );
            if protected_cnt > 0 {
                prompt.push_str(&format!(
                    "（另外 {} 个 [核心保护]/自身进程将自动跳过）\r\n",
                    protected_cnt
                ));
            }
            if on_demand_cnt > 0 {
                prompt.push_str(&format!(
                    "\r\n注意：包含 {} 个 [按需停用] 系统特性组件（如本地搜索/打印/预读），停用会影响对应功能。\r\n",
                    on_demand_cnt
                ));
            }
            if caution_cnt > 0 {
                prompt.push_str(&format!(
                    "\r\n提醒：包含 {} 个 [勿杀·主控 / 勿杀·核心 / 软件子进程]，直接结束可能关闭正在使用的软件或网页！\r\n",
                    caution_cnt
                ));
            }
            if !service_hosts.is_empty() {
                let mut svc_names: Vec<&str> = Vec::new();
                for p in &service_hosts {
                    for s in &p.services {
                        svc_names.push(&s.service_name);
                    }
                }
                let preview: Vec<&str> = svc_names.iter().copied().take(6).collect();
                prompt.push_str(&format!(
                    "\r\n包含 {} 个 Windows 服务宿主，将优先经由服务管理器停止服务（{}）。\r\n",
                    service_hosts.len(),
                    preview.join(", ")
                ));
            }

            prompt.push_str("\r\n待操作目标预览：\r\n");
            for p in actionable.iter().take(8) {
                prompt.push_str(&format!(
                    "  • {} (PID {}, {:.1} MB)\r\n",
                    p.name, p.pid, p.working_set_mb
                ));
            }
            if actionable.len() > 8 {
                prompt.push_str(&format!("  … 其余 {} 个进程\r\n", actionable.len() - 8));
            }

            let wide_prompt = to_wide(&prompt);
            let choice = unsafe {
                MessageBoxW(
                    self.hwnd,
                    wide_prompt.as_ptr(),
                    w!("确认安全结束 / 停用服务"),
                    MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                )
            };
            if choice != IDYES {
                self.last_feedback = "已取消安全结束 / 停用服务操作".to_owned();
                self.update_status_bar();
                return;
            }
        }

        let trim_snapshot = if action == BatchAction::TrimWorkingSet {
            let self_pid = std::process::id();
            let mut keys = HashSet::new();
            let mut before_mb = 0.0;
            for &p in &targets {
                if p.pid != self_pid && !is_core_protected(p.tags) {
                    keys.insert(p.key());
                    before_mb += p.working_set_mb;
                }
            }
            Some((keys, before_mb))
        } else {
            None
        };

        let report = execute_batch(action, &targets);
        let summary = report.format_summary(action);

        if let Some((keys, before_mb)) = trim_snapshot {
            if report.succeeded > 0 && report.failed.is_empty() {
                self.pending_trim = Some(PendingTrimFeedback {
                    keys,
                    before_mb,
                    succeeded: report.succeeded,
                    skipped_protected: report.skipped_protected,
                });
            }
        }

        self.last_feedback = summary.lines().next().unwrap_or(&summary).to_owned();
        self.update_status_bar();

        if !report.failed.is_empty() {
            let wide_msg = to_wide(&summary);
            unsafe {
                MessageBoxW(
                    self.hwnd,
                    wide_msg.as_ptr(),
                    w!("批量操作结果（部分失败）"),
                    MB_OK | MB_ICONWARNING,
                );
            }
        }

        self.collector.request_refresh();
    }

    fn on_search_changed(&mut self) {
        let len = unsafe { GetWindowTextLengthW(self.search_edit) };
        let new_query = if len <= 0 {
            String::new()
        } else {
            let mut buf = vec![0u16; len as usize + 1];
            let copied =
                unsafe { GetWindowTextW(self.search_edit, buf.as_mut_ptr(), buf.len() as i32) };
            if copied > 0 {
                String::from_utf16_lossy(&buf[..copied as usize])
            } else {
                String::new()
            }
        };
        let changed = new_query != self.search_query;
        self.search_query = new_query;
        self.sync_search_clear_visibility();
        if changed {
            self.rebuild_visible_and_sync();
        }
    }

    fn on_column_click(&mut self, col: i32) {
        let target_col = match col {
            COL_NAME => SortColumn::Name,
            COL_STATUS => SortColumn::Status,
            COL_DESC => SortColumn::Summary,
            COL_CPU => SortColumn::Cpu,
            COL_MEM => SortColumn::Memory,
            COL_DISK => SortColumn::Disk,
            COL_UPTIME => SortColumn::Uptime,
            _ => return,
        };
        if self.sort_col == target_col {
            self.sort_desc = !self.sort_desc;
        } else {
            self.sort_col = target_col;
            self.sort_desc = matches!(
                target_col,
                SortColumn::Cpu
                    | SortColumn::Memory
                    | SortColumn::Disk
                    | SortColumn::Uptime
                    | SortColumn::Status
            );
        }
        if !self.lv_header.is_null() {
            unsafe { InvalidateRect(self.lv_header, null(), FALSE) };
        }
        self.rebuild_visible_and_sync();
    }

    fn on_listview_item_changed(&mut self, nm: &NMLISTVIEW) {
        if self.is_rebuilding || self.is_dragging() || nm.iItem < 0 {
            return;
        }
        let row = nm.iItem as usize;
        let Some(dr) = self.display_rows.get(row) else {
            return;
        };
        let rid = dr.row_id(&self.all_processes);

        let mut need_status = false;
        let mut need_detail = false;

        let old_check = (nm.uOldState & LVIS_STATEIMAGEMASK) >> 12;
        let new_check = (nm.uNewState & LVIS_STATEIMAGEMASK) >> 12;
        if old_check != new_check && old_check != 0 && new_check != 0 {
            self.set_row_checked(row, new_check == 2);
            need_status = true;
        }

        let was_sel = (nm.uOldState & LVIS_SELECTED) != 0;
        let now_sel = (nm.uNewState & LVIS_SELECTED) != 0;
        if now_sel != was_sel {
            if now_sel {
                self.selected_rows.insert(rid.clone());
                self.focused_row = Some(rid.clone());
                need_detail = true;
            } else {
                self.selected_rows.remove(&rid);
            }
            need_status = true;
        }

        let now_focus = (nm.uNewState & LVIS_FOCUSED) != 0;
        if now_focus && self.focused_row.as_ref() != Some(&rid) {
            self.focused_row = Some(rid);
            need_detail = true;
        }

        if need_status {
            self.update_status_bar();
        }
        if need_detail {
            unsafe { InvalidateRect(self.hwnd, &self.rects.detail_card, FALSE) };
        }
    }

    /// 极简去噪纯白列表自绘（macOS 活动监视器 / Linear 风格）：
    /// 纯白底色 + 左侧圆角勾选 + 名称旁轻巧 Eco 微标 + 单圆点状态结论 + 白话诊断与淡灰自启尾标 + 纯文字高负载温和强调
    unsafe fn on_listview_custom_draw(&self, nmlv: &mut NMLVCUSTOMDRAW) -> LRESULT {
        let stage = nmlv.nmcd.dwDrawStage;

        if stage == CDDS_PREPAINT {
            return (CDRF_NOTIFYITEMDRAW | CDRF_NOTIFYPOSTPAINT) as LRESULT;
        }
        if stage == CDDS_POSTPAINT {
            if let Some(mrc) = self.current_marquee_rect() {
                draw_round_rect_cached(
                    nmlv.nmcd.hdc,
                    mrc.left as f32 + 0.5,
                    mrc.top as f32 + 0.5,
                    (mrc.right - mrc.left) as f32 - 1.0,
                    (mrc.bottom - mrc.top) as f32 - 1.0,
                    3.0,
                    Some(&self.gdi.gp_marquee_fill),
                    Some(&self.gdi.gp_marquee_border),
                );
            }
            return CDRF_DODEFAULT as LRESULT;
        }
        if stage == CDDS_ITEMPREPAINT {
            return CDRF_NOTIFYSUBITEMDRAW as LRESULT;
        }

        if stage == (CDDS_ITEMPREPAINT | CDDS_SUBITEM) {
            let row = nmlv.nmcd.dwItemSpec;
            let Some(dr) = self.display_rows.get(row) else {
                return CDRF_DODEFAULT as LRESULT;
            };
            let rid = dr.row_id(&self.all_processes);
            let hdc = nmlv.nmcd.hdc;

            let selected = self.selected_rows.contains(&rid);
            let checked = self.is_row_checked(dr);
            let hovered = self.hover_row == Some(row as i32);

            let (
                is_group,
                protected,
                conclusion,
                has_eco,
                has_startup,
                cpu_val,
                mem_val,
                disk_val,
                uptime_val,
            ) = match dr {
                DisplayRow::GroupHeader {
                    all_protected,
                    conclusion,
                    has_eco,
                    has_startup,
                    total_cpu,
                    total_mem_mb,
                    total_disk_bps,
                    max_uptime_secs,
                    ..
                } => (
                    true,
                    *all_protected,
                    *conclusion,
                    *has_eco,
                    *has_startup,
                    *total_cpu,
                    *total_mem_mb,
                    *total_disk_bps,
                    *max_uptime_secs,
                ),
                DisplayRow::ProcessItem { proc_idx, .. } => {
                    let p = &self.all_processes[*proc_idx];
                    (
                        false,
                        is_core_protected(p.tags),
                        resolve_process_conclusion(p),
                        (p.tags & TAG_ECO_QOS) != 0,
                        (p.tags & TAG_STARTUP) != 0,
                        p.cpu_percent,
                        p.working_set_mb,
                        p.disk_bytes_per_sec,
                        p.uptime_secs,
                    )
                }
            };

            // 恢复纯白留白呼吸感：所有普通行纯白 #FFFFFF，仅悬停极淡灰 #F8FAFC、选中柔和浅蓝 #EFF6FF
            let bg_color = if selected {
                COL_ROW_SEL
            } else if hovered {
                COL_ROW_HOVER
            } else {
                COL_CARD
            };

            let sub = nmlv.iSubItem;

            // ===== 列 0：圆角勾选框 + 折叠三角（组头）+ 真实图标 + 名称 + 轻巧 Eco/自动 淡文字微标 =====
            if sub == COL_NAME {
                let mut bounds_rc: RECT = std::mem::zeroed();
                bounds_rc.left = LVIR_BOUNDS as i32;
                SendMessageW(
                    self.listview,
                    LVM_GETITEMRECT,
                    row as WPARAM,
                    (&mut bounds_rc as *mut RECT) as LPARAM,
                );
                let col0_w = SendMessageW(self.listview, LVM_GETCOLUMNWIDTH, 0, 0) as i32;
                let cell_rc = RECT {
                    left: bounds_rc.left,
                    top: bounds_rc.top,
                    right: bounds_rc.left + col0_w,
                    bottom: bounds_rc.bottom,
                };

                SetBkColor(hdc, bg_color);
                ExtTextOutW(hdc, 0, 0, ETO_OPAQUE, &cell_rc, null(), 0, null());
                draw_row_bottom_hairline(hdc, self.gdi.row_line_pen, cell_rc);

                let mut icon_rc: RECT = std::mem::zeroed();
                icon_rc.left = LVIR_ICON as i32;
                SendMessageW(
                    self.listview,
                    LVM_GETITEMRECT,
                    row as WPARAM,
                    (&mut icon_rc as *mut RECT) as LPARAM,
                );
                let mut label_rc: RECT = std::mem::zeroed();
                label_rc.left = LVIR_LABEL as i32;
                SendMessageW(
                    self.listview,
                    LVM_GETITEMRECT,
                    row as WPARAM,
                    (&mut label_rc as *mut RECT) as LPARAM,
                );

                // 1) 圆角复选框
                let chk_sz = scale_dpi(16, self.dpi);
                let chk_area_w = (icon_rc.left - cell_rc.left).max(chk_sz + 4);
                let chk_x = cell_rc.left + (chk_area_w - chk_sz) / 2;
                let chk_y = cell_rc.top + ((cell_rc.bottom - cell_rc.top) - chk_sz) / 2;
                draw_light_checkbox_glyph(hdc, chk_x, chk_y, chk_sz, checked);

                let old_bk = SetBkMode(hdc, TRANSPARENT as i32);
                let (tx, primary_name, count_suffix) = match dr {
                    DisplayRow::GroupHeader {
                        label,
                        member_indices,
                        expanded,
                        ..
                    } => {
                        let chev_w = scale_dpi(20, self.dpi);
                        let chev_txt = if *expanded { "▼" } else { "▶" };
                        draw_single_line(
                            hdc,
                            self.gdi.font_l3,
                            COL_TEXT_MUTED,
                            chev_txt,
                            RECT {
                                left: icon_rc.left,
                                top: cell_rc.top,
                                right: icon_rc.left + chev_w,
                                bottom: cell_rc.bottom - 1,
                            },
                            DT_CENTER,
                        );
                        let ix = icon_rc.left + chev_w;
                        if let Some(&icon_idx) = self.display_icons.get(row) {
                            if self.icons.himl != 0 && ix + self.icons.icon_sz <= cell_rc.right {
                                ImageList_Draw(
                                    self.icons.himl,
                                    icon_idx,
                                    hdc,
                                    ix,
                                    icon_rc.top,
                                    ILD_TRANSPARENT,
                                );
                            }
                        }
                        let tx = ix + self.icons.icon_sz + scale_dpi(5, self.dpi);
                        // 组头与普通进程完全统一 L2（9.5pt Regular）字号与字重，仅通过深墨黑组名 + 柔灰括号计数区分层级
                        (tx, label.clone(), Some(format!(" ({})", member_indices.len())))
                    }
                    DisplayRow::ProcessItem {
                        proc_idx,
                        prefix,
                        in_group_child,
                    } => {
                        let p = &self.all_processes[*proc_idx];
                        let indent = if *in_group_child {
                            scale_dpi(14, self.dpi)
                        } else {
                            0
                        };
                        let ix = icon_rc.left + indent;
                        if let Some(&icon_idx) = self.display_icons.get(row) {
                            if self.icons.himl != 0 && ix + self.icons.icon_sz <= cell_rc.right {
                                ImageList_Draw(
                                    self.icons.himl,
                                    icon_idx,
                                    hdc,
                                    ix,
                                    icon_rc.top,
                                    ILD_TRANSPARENT,
                                );
                            }
                        }
                        let tx = if indent > 0 {
                            ix + self.icons.icon_sz + scale_dpi(4, self.dpi)
                        } else {
                            label_rc.left + scale_dpi(2, self.dpi)
                        };
                        let name = if prefix.is_empty() {
                            p.name.clone()
                        } else {
                            format!("{prefix}{}", p.name)
                        };
                        (tx, name, None)
                    }
                };

                let right_lim = (cell_rc.right - scale_dpi(6, self.dpi)).max(tx);
                let name_col = if protected {
                    COL_TEXT_PROTECTED
                } else {
                    COL_TEXT_PRIMARY
                };
                let count_col = if protected {
                    COL_TEXT_PROTECTED
                } else {
                    COL_TEXT_DIAG
                };
                let body_font = self.gdi.font_l2;

                // 进程名右侧极简淡青微标 `Eco`（L3 8pt）
                let micro_opt: Option<(&str, u32)> = if !protected && has_eco {
                    Some(("Eco", COL_TEXT_ECO))
                } else {
                    None
                };

                let gap_m = scale_dpi(6, self.dpi);
                let mut draw_eco: Option<(i32, &str, u32)> = None;
                let mut text_lim = right_lim;

                let primary_w = measure_str_w(hdc, body_font, &primary_name);
                let count_w = count_suffix
                    .as_deref()
                    .map(|s| measure_str_w(hdc, body_font, s))
                    .unwrap_or(0);
                let full_name_w = primary_w + count_w;

                if let Some((micro_lbl, micro_col)) = micro_opt {
                    let micro_w = measure_str_w(hdc, self.gdi.font_l3, micro_lbl);
                    if right_lim - tx > micro_w + gap_m + scale_dpi(28, self.dpi) {
                        let micro_x = (tx + full_name_w + gap_m).min(right_lim - micro_w);
                        text_lim = (micro_x - scale_dpi(4, self.dpi)).max(tx);
                        draw_eco = Some((micro_x, micro_lbl, micro_col));
                    }
                }

                if let Some(ref cnt_str) = count_suffix {
                    let avail = (text_lim - tx).max(0);
                    if primary_w + count_w <= avail {
                        draw_single_line(
                            hdc,
                            body_font,
                            name_col,
                            &primary_name,
                            RECT {
                                left: tx,
                                top: cell_rc.top,
                                right: (tx + primary_w + 1).min(text_lim),
                                bottom: cell_rc.bottom - 1,
                            },
                            DT_LEFT,
                        );
                        draw_single_line(
                            hdc,
                            body_font,
                            count_col,
                            cnt_str,
                            RECT {
                                left: tx + primary_w,
                                top: cell_rc.top,
                                right: text_lim,
                                bottom: cell_rc.bottom - 1,
                            },
                            DT_LEFT,
                        );
                    } else if avail > count_w + scale_dpi(24, self.dpi) {
                        let name_r = (text_lim - count_w).max(tx);
                        draw_single_line(
                            hdc,
                            body_font,
                            name_col,
                            &primary_name,
                            RECT {
                                left: tx,
                                top: cell_rc.top,
                                right: name_r,
                                bottom: cell_rc.bottom - 1,
                            },
                            DT_LEFT,
                        );
                        draw_single_line(
                            hdc,
                            body_font,
                            count_col,
                            cnt_str,
                            RECT {
                                left: name_r,
                                top: cell_rc.top,
                                right: text_lim,
                                bottom: cell_rc.bottom - 1,
                            },
                            DT_LEFT,
                        );
                    } else {
                        let combined = format!("{primary_name}{cnt_str}");
                        draw_single_line(
                            hdc,
                            body_font,
                            name_col,
                            &combined,
                            RECT {
                                left: tx,
                                top: cell_rc.top,
                                right: text_lim,
                                bottom: cell_rc.bottom - 1,
                            },
                            DT_LEFT,
                        );
                    }
                } else {
                    draw_single_line(
                        hdc,
                        body_font,
                        name_col,
                        &primary_name,
                        RECT {
                            left: tx,
                            top: cell_rc.top,
                            right: text_lim,
                            bottom: cell_rc.bottom - 1,
                        },
                        DT_LEFT,
                    );
                }

                if let Some((micro_x, micro_lbl, micro_col)) = draw_eco {
                    draw_single_line(
                        hdc,
                        self.gdi.font_l3,
                        micro_col,
                        micro_lbl,
                        RECT {
                            left: micro_x,
                            top: cell_rc.top,
                            right: right_lim,
                            bottom: cell_rc.bottom - 1,
                        },
                        DT_LEFT,
                    );
                }

                SetBkMode(hdc, old_bk);
                return CDRF_SKIPDEFAULT as LRESULT;
            }

            let mut cell_rc: RECT = std::mem::zeroed();
            cell_rc.top = sub;
            cell_rc.left = LVIR_BOUNDS as i32;
            if SendMessageW(
                self.listview,
                LVM_GETSUBITEMRECT,
                row as WPARAM,
                (&mut cell_rc as *mut RECT) as LPARAM,
            ) == 0
            {
                cell_rc = nmlv.nmcd.rc;
            }

            // 纯净无热力底色填充，保持高级留白呼吸感
            SetBkColor(hdc, bg_color);
            ExtTextOutW(hdc, 0, 0, ETO_OPAQUE, &cell_rc, null(), 0, null());
            draw_row_bottom_hairline(hdc, self.gdi.row_line_pen, cell_rc);

            // ===== 列 1：GDI+ 抗锯齿单核心圆点结论（8px 光滑圆点 + Apple 干净文字） =====
            if sub == COL_STATUS {
                let dot_sz = scale_dpi(8, self.dpi).max(6) as f32;
                let pad_l = scale_dpi(10, self.dpi) as f32;
                let cx = cell_rc.left as f32 + pad_l + dot_sz * 0.5;
                let cy = cell_rc.top as f32 + (cell_rc.bottom - cell_rc.top - 1) as f32 * 0.5;

                fill_circle_cached(
                    hdc,
                    cx,
                    cy,
                    dot_sz,
                    &self.gdi.gp_dot_brushes[conclusion.dot as usize],
                    None,
                );

                let text_x = cell_rc.left + scale_dpi(10, self.dpi) + dot_sz as i32 + scale_dpi(7, self.dpi);
                let text_col = if conclusion.muted_text || protected {
                    COL_TEXT_PROTECTED
                } else {
                    COL_TEXT_PRIMARY
                };
                let status_label: &str = match dr {
                    DisplayRow::GroupHeader { status_text, .. } => status_text.as_str(),
                    DisplayRow::ProcessItem { .. } => conclusion.label,
                };
                let old_bk = SetBkMode(hdc, TRANSPARENT as i32);
                draw_single_line(
                    hdc,
                    self.gdi.font_l2,
                    text_col,
                    status_label,
                    RECT {
                        left: text_x,
                        top: cell_rc.top,
                        right: (cell_rc.right - scale_dpi(6, self.dpi)).max(text_x),
                        bottom: cell_rc.bottom - 1,
                    },
                    DT_LEFT,
                );
                SetBkMode(hdc, old_bk);
                return CDRF_SKIPDEFAULT as LRESULT;
            }

            // ===== 列 2：极简诊断说明（去框化，开机自启以极淡纯文字尾缀展示） =====
            if sub == COL_DESC {
                let mut desc_text = match dr {
                    DisplayRow::GroupHeader { diagnosis, .. } => diagnosis.clone(),
                    DisplayRow::ProcessItem { proc_idx, .. } => {
                        build_summary_cell(&self.all_processes[*proc_idx])
                    }
                };
                if has_startup && !protected && !desc_text.contains("开机自启") {
                    desc_text.push_str(" · 开机自启");
                }
                let pad_x = scale_dpi(8, self.dpi);
                let text_right = (cell_rc.right - pad_x).max(cell_rc.left + pad_x);
                let old_bk = SetBkMode(hdc, TRANSPARENT as i32);

                let text_col = if protected {
                    COL_TEXT_PROTECTED
                } else {
                    COL_TEXT_DIAG
                };
                draw_single_line(
                    hdc,
                    self.gdi.font_l2,
                    text_col,
                    &desc_text,
                    RECT {
                        left: cell_rc.left + pad_x,
                        top: cell_rc.top,
                        right: text_right,
                        bottom: cell_rc.bottom - 1,
                    },
                    DT_LEFT,
                );
                SetBkMode(hdc, old_bk);
                return CDRF_SKIPDEFAULT as LRESULT;
            }

            // ===== 列 3~6：全表统一 L2（Microsoft YaHei UI 9.5pt Regular）+ 纯色彩对比度区分 =====
            let (text, text_col) = match sub {
                COL_CPU => {
                    let col = if protected {
                        COL_TEXT_PROTECTED
                    } else if cpu_val >= 25.0 {
                        COL_NUM_HIGH
                    } else if cpu_val >= 10.0 {
                        COL_NUM_WARN
                    } else if cpu_val >= 0.05 {
                        if is_group {
                            COL_TEXT_PRIMARY
                        } else {
                            COL_TEXT_NUM
                        }
                    } else {
                        COL_TEXT_PROTECTED
                    };
                    (format!("{:.1}%", cpu_val), col)
                }
                COL_MEM => {
                    let col = if protected {
                        COL_TEXT_PROTECTED
                    } else if mem_val >= 2048.0 {
                        COL_NUM_HIGH
                    } else if mem_val >= 1024.0 {
                        COL_NUM_WARN
                    } else if is_group {
                        COL_TEXT_PRIMARY
                    } else {
                        COL_TEXT_NUM
                    };
                    (format!("{:.1} MB", mem_val), col)
                }
                COL_DISK => {
                    let col = if protected {
                        COL_TEXT_PROTECTED
                    } else if disk_val >= 20.0 * 1024.0 * 1024.0 {
                        COL_NUM_HIGH
                    } else if disk_val >= 5.0 * 1024.0 * 1024.0 {
                        COL_NUM_WARN
                    } else if disk_val >= 1024.0 {
                        if is_group {
                            COL_TEXT_PRIMARY
                        } else {
                            COL_TEXT_NUM
                        }
                    } else {
                        COL_TEXT_PROTECTED
                    };
                    (format_disk_rate(disk_val), col)
                }
                COL_UPTIME => (
                    format_uptime(uptime_val),
                    if protected {
                        COL_TEXT_PROTECTED
                    } else {
                        COL_TEXT_DIAG
                    },
                ),
                _ => return CDRF_DODEFAULT as LRESULT,
            };

            let pad_x = scale_dpi(8, self.dpi);
            let trc = RECT {
                left: cell_rc.left + pad_x,
                top: cell_rc.top,
                right: (cell_rc.right - pad_x).max(cell_rc.left + pad_x),
                bottom: cell_rc.bottom - 1,
            };
            let old_bk = SetBkMode(hdc, TRANSPARENT as i32);
            draw_single_line(hdc, self.gdi.font_l2, text_col, &text, trc, DT_RIGHT);
            SetBkMode(hdc, old_bk);

            return CDRF_SKIPDEFAULT as LRESULT;
        }

        CDRF_DODEFAULT as LRESULT
    }
}

#[inline]
fn opt_rect_eq(a: Option<RECT>, b: Option<RECT>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => {
            x.left == y.left && x.top == y.top && x.right == y.right && x.bottom == y.bottom
        }
        (None, None) => true,
        _ => false,
    }
}

fn is_system_hidden_proc(p: &ProcessInfo) -> bool {
    p.pid == 0
        || p.pid == 4
        || (p.session_id == 0 && (p.tags & TAG_SYSTEM) != 0)
        || ((p.tags & TAG_SYSTEM) != 0
            && (p.tags & TAG_APP) == 0
            && (p.tags & TAG_BROWSER_ANY) == 0
            && !p.has_visible_window)
}

fn row_sort_metrics(row: &DisplayRow, all: &[ProcessInfo]) -> (String, u8, f32, f64, f64, u64) {
    match row {
        DisplayRow::GroupHeader {
            label,
            conclusion,
            total_cpu,
            total_mem_mb,
            total_disk_bps,
            max_uptime_secs,
            ..
        } => (
            label.to_ascii_lowercase(),
            conclusion.sort_rank,
            *total_cpu,
            *total_mem_mb,
            *total_disk_bps,
            *max_uptime_secs,
        ),
        DisplayRow::ProcessItem { proc_idx, .. } => {
            let p = &all[*proc_idx];
            (
                p.name.to_ascii_lowercase(),
                resolve_process_conclusion(p).sort_rank,
                p.cpu_percent,
                p.working_set_mb,
                p.disk_bytes_per_sec,
                p.uptime_secs,
            )
        }
    }
}

/// 生成 [按软件聚合] 组头的极简核心事实诊断（彻底去掉重复套话）
#[allow(clippy::too_many_arguments)]
fn build_group_diagnosis(
    all_protected: bool,
    is_mixed_system_host: bool,
    has_running_main: bool,
    main_window_title: &str,
    has_bg_leech: bool,
    cleanable_count: usize,
    dormant_tab_count: usize,
    on_demand_count: usize,
    max_uptime_secs: u64,
) -> String {
    if all_protected {
        return "Windows 核心组件".to_owned();
    }
    if is_mixed_system_host {
        let total_opt = cleanable_count + on_demand_count;
        if total_opt > 0 {
            return format!("系统服务宿主 · 含 {total_opt} 项可停服务（展开查看单项）");
        }
        return "系统服务宿主 · 展开查看单项".to_owned();
    }
    if has_running_main {
        let win_part = if !main_window_title.is_empty() {
            format!("窗口「{main_window_title}」")
        } else {
            String::new()
        };
        let sub_part = if dormant_tab_count > 0 && cleanable_count > 0 {
            format!("含 {dormant_tab_count} 个休眠页 · {cleanable_count} 个后台项")
        } else if dormant_tab_count > 0 {
            format!("含 {dormant_tab_count} 个休眠网页")
        } else if cleanable_count > 0 {
            format!("含 {cleanable_count} 个后台可清理项")
        } else {
            String::new()
        };
        return match (win_part.is_empty(), sub_part.is_empty()) {
            (false, false) => format!("{win_part} · {sub_part}"),
            (false, true) => win_part,
            (true, false) => sub_part,
            (true, true) => "前台/桌面运行中".to_owned(),
        };
    }
    let up = format_uptime(max_uptime_secs);
    if has_bg_leech {
        return format!("无窗口持续占用资源 · 驻留 {up}");
    }
    if cleanable_count > 0 {
        return format!("无窗口 · 驻留 {up}");
    }
    if on_demand_count > 0 {
        return "按需停用系统组件 · 展开查看".to_owned();
    }
    format!("无窗口 · 驻留 {up}")
}

unsafe fn measure_str_w(hdc: HDC, font: HFONT, text: &str) -> i32 {
    let old = SelectObject(hdc, font as *mut c_void);
    let wide = to_wide(text);
    let mut sz = SIZE { cx: 0, cy: 0 };
    GetTextExtentPoint32W(hdc, wide.as_ptr(), (wide.len() - 1) as i32, &mut sz);
    SelectObject(hdc, old);
    sz.cx
}

fn format_uptime(secs: u64) -> String {
    if secs == 0 {
        "-".to_owned()
    } else if secs >= 86_400 {
        format!("{}d{}h", secs / 86_400, (secs % 86_400) / 3_600)
    } else if secs >= 3_600 {
        format!("{}h{:02}m", secs / 3_600, (secs % 3_600) / 60)
    } else if secs >= 60 {
        format!("{}m", secs / 60)
    } else {
        format!("{}s", secs)
    }
}

unsafe fn draw_row_bottom_hairline(hdc: HDC, pen: HPEN, rc: RECT) {
    let op = SelectObject(hdc, pen as *mut c_void);
    MoveToEx(hdc, rc.left, rc.bottom - 1, null_mut());
    LineTo(hdc, rc.right, rc.bottom - 1);
    SelectObject(hdc, op);
}

unsafe fn draw_mini_progress_bar(hdc: HDC, rc: RECT, ratio: f64, fill_col: u32) {
    let w = (rc.right - rc.left) as f32;
    let h = (rc.bottom - rc.top) as f32;
    if w <= 4.0 || h <= 2.0 {
        return;
    }
    let rad = h * 0.5;
    draw_round_rect(
        hdc,
        rc.left as f32,
        rc.top as f32,
        w,
        h,
        rad,
        Some(colorref_to_argb(0xFF, COL_BORDER)),
        None,
    );
    let fw = (w * ratio.clamp(0.0, 1.0) as f32).min(w);
    if fw > 1.5 {
        draw_round_rect(
            hdc,
            rc.left as f32,
            rc.top as f32,
            fw.max(h.min(w)),
            h,
            rad,
            Some(colorref_to_argb(0xFF, fill_col)),
            None,
        );
    }
}

unsafe fn draw_single_line(
    hdc: HDC,
    font: HFONT,
    color: u32,
    text: &str,
    mut rc: RECT,
    align: u32,
) {
    let old_font = SelectObject(hdc, font as *mut c_void);
    SetTextColor(hdc, color);
    let wide = to_wide(text);
    DrawTextW(
        hdc,
        wide.as_ptr(),
        (wide.len() - 1) as i32,
        &mut rc,
        DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX | align,
    );
    SelectObject(hdc, old_font);
}

fn push_bounded<T>(q: &mut VecDeque<T>, val: T, cap: usize) {
    if q.len() >= cap {
        q.pop_front();
    }
    q.push_back(val);
}

fn format_disk_rate(bytes_per_sec: f64) -> String {
    if bytes_per_sec >= 1024.0 * 1024.0 {
        format!("{:.1} MB/s", bytes_per_sec / (1024.0 * 1024.0))
    } else if bytes_per_sec >= 1024.0 {
        format!("{:.0} KB/s", bytes_per_sec / 1024.0)
    } else if bytes_per_sec >= 1.0 {
        "<1 KB/s".to_owned()
    } else {
        "0.0 MB/s".to_owned()
    }
}

fn format_disk_short(bytes_per_sec: f64) -> String {
    if bytes_per_sec >= 1024.0 * 1024.0 {
        format!("{:.1}MB/s", bytes_per_sec / (1024.0 * 1024.0))
    } else if bytes_per_sec >= 1024.0 {
        format!("{:.0}KB/s", bytes_per_sec / 1024.0)
    } else {
        "0MB/s".to_owned()
    }
}

fn init_listview_columns(listview: HWND, dpi: u32) {
    let specs: [(i32, i32); COL_COUNT] = [
        (240, LVCFMT_LEFT),
        (136, LVCFMT_LEFT),
        (360, LVCFMT_LEFT),
        (74, LVCFMT_RIGHT),
        (94, LVCFMT_RIGHT),
        (88, LVCFMT_RIGHT),
        (72, LVCFMT_RIGHT),
    ];

    for (idx, ((width_96, fmt), title)) in specs.iter().zip(COL_TITLES.iter()).enumerate() {
        let wide = to_wide(title);
        let mut col: LVCOLUMNW = unsafe { std::mem::zeroed() };
        col.mask = LVCF_FMT | LVCF_WIDTH | LVCF_TEXT | LVCF_SUBITEM;
        col.fmt = *fmt;
        col.cx = scale_dpi(*width_96, dpi);
        col.pszText = wide.as_ptr() as *mut u16;
        col.iSubItem = idx as i32;
        unsafe {
            SendMessageW(
                listview,
                LVM_INSERTCOLUMNW,
                idx as WPARAM,
                (&mut col as *mut LVCOLUMNW) as LPARAM,
            );
        }
    }
}

unsafe fn set_subitem_text(listview: HWND, row: i32, subitem: i32, text: *const u16) {
    let mut item: LVITEMW = std::mem::zeroed();
    item.iSubItem = subitem;
    item.pszText = text as *mut u16;
    SendMessageW(
        listview,
        LVM_SETITEMTEXTW,
        row as WPARAM,
        (&mut item as *mut LVITEMW) as LPARAM,
    );
}

fn build_summary_cell(p: &ProcessInfo) -> String {
    if (p.tags & TAG_BG_LEECH) != 0 {
        return format!("无窗口持续占用资源 · 驻留 {}", format_uptime(p.uptime_secs));
    }

    if !p.rule_hint.is_empty() {
        if !p.services.is_empty() {
            let names: Vec<&str> = p
                .services
                .iter()
                .take(2)
                .map(|s| s.service_name.as_str())
                .collect();
            return format!("[{}] {}", names.join(", "), p.rule_hint);
        }
        return p.rule_hint.clone();
    }

    if !p.services.is_empty() {
        let items: Vec<String> = p
            .services
            .iter()
            .take(2)
            .map(|s| {
                if s.display_name.is_empty() {
                    s.service_name.clone()
                } else {
                    format!("{} ({})", s.service_name, s.display_name)
                }
            })
            .collect();
        let more = if p.services.len() > 2 {
            format!(" 等{}项", p.services.len())
        } else {
            String::new()
        };
        return format!("系统服务: {}{}", items.join("; "), more);
    }

    if !p.window_title.is_empty() {
        if let Some(secs) = p.idle_secs {
            if !p.is_foreground && secs >= 600 {
                return format!("窗口「{}」· 闲置 {} 分钟", p.window_title, secs / 60);
            }
        }
        return format!("窗口「{}」", p.window_title);
    }

    if !p.file_description.is_empty() {
        if (p.tags & TAG_PURE_BACKGROUND) != 0 && p.uptime_secs >= 600 {
            return format!(
                "{} · 无窗口驻留 {}",
                p.file_description,
                format_uptime(p.uptime_secs)
            );
        }
        return p.file_description.clone();
    }

    if let Some(ref sm) = p.startup_match {
        return format!("开机自启：{}", sm.source_label);
    }

    if !p.command_line.is_empty() {
        return p.command_line.clone();
    }

    "后台进程".to_owned()
}

fn matches_search(p: &ProcessInfo, q_lower: &str) -> bool {
    if p.name.to_ascii_lowercase().contains(q_lower)
        || p.file_description.to_ascii_lowercase().contains(q_lower)
        || p.rule_hint.to_ascii_lowercase().contains(q_lower)
        || p.command_line.to_ascii_lowercase().contains(q_lower)
        || p.window_title.to_ascii_lowercase().contains(q_lower)
        || p.parent_name.to_ascii_lowercase().contains(q_lower)
        || p.parent_friendly.to_ascii_lowercase().contains(q_lower)
        || p.family_window_owner.to_ascii_lowercase().contains(q_lower)
        || p.group_label.to_ascii_lowercase().contains(q_lower)
        || p.pid.to_string().contains(q_lower)
    {
        return true;
    }
    if let Some(ref sm) = p.startup_match {
        if sm.source_label.to_ascii_lowercase().contains(q_lower) {
            return true;
        }
    }
    p.services.iter().any(|s| {
        s.service_name.to_ascii_lowercase().contains(q_lower)
            || s.display_name.to_ascii_lowercase().contains(q_lower)
    })
}

fn clean_tab_tier(tags: u32) -> u8 {
    if (tags & TAG_BG_LEECH) != 0 {
        3
    } else if (tags & (TAG_SAFE_KILL | TAG_SAFE_DISABLE)) != 0 {
        2
    } else if (tags & TAG_PURE_BACKGROUND) != 0 {
        1
    } else {
        0
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            let cs = lparam as *const CREATESTRUCTW;
            let debug_priv = if !cs.is_null() {
                let slot = (*cs).lpCreateParams as *mut Option<InitParams>;
                slot.as_mut()
                    .and_then(Option::take)
                    .map(|p| p.debug_priv_enabled)
                    .unwrap_or(false)
            } else {
                false
            };

            let state = AppState::create(hwnd, debug_priv);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
            0
        }

        WM_GETMINMAXINFO => {
            let mmi = lparam as *mut MINMAXINFO;
            if !mmi.is_null() {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const AppState;
                let dpi = if !ptr.is_null() { (*ptr).dpi } else { 96 };
                (*mmi).ptMinTrackSize.x = scale_dpi(980, dpi);
                (*mmi).ptMinTrackSize.y = scale_dpi(580, dpi);
            }
            0
        }

        WM_SIZE => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
            if !ptr.is_null() {
                (*ptr).layout();
            }
            0
        }

        WM_DPICHANGED => {
            let new_dpi = (wparam & 0xFFFF) as u32;
            let suggested = (lparam as *const RECT).as_ref().copied();
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
            if !ptr.is_null() {
                (*ptr).on_dpi_changed(new_dpi, suggested);
            }
            0
        }

        WM_ERASEBKGND => 1,

        WM_SETCURSOR => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const AppState;
            if !ptr.is_null() && (lparam & 0xFFFF) == 1 {
                let state = &*ptr;
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                ScreenToClient(hwnd, &mut pt);

                let over_sidebar_pill = state
                    .sidebar_pawnio_pill_client_rect()
                    .map(|r| pt.x >= r.left && pt.x <= r.right && pt.y >= r.top && pt.y <= r.bottom)
                    .unwrap_or(false);
                let over_perf_btn = state.active_page == ActivePage::Performance
                    && state
                        .perf_renderer
                        .hit_test_interactive(pt, state.rects.content_area);

                if over_sidebar_pill || over_perf_btn {
                    SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                    return TRUE as LRESULT;
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_LBUTTONDOWN => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
            if !ptr.is_null() {
                let state = &mut *ptr;
                let pt = lparam_pt(lparam);

                if let Some(r) = state.sidebar_pawnio_pill_client_rect() {
                    if pt.x >= r.left && pt.x <= r.right && pt.y >= r.top && pt.y <= r.bottom {
                        state.show_pawnio_setup_dialog();
                        return 0;
                    }
                }

                if state.active_page == ActivePage::Processes {
                    let sc = state.rects.search_card;
                    if pt.x >= sc.left && pt.x <= sc.right && pt.y >= sc.top && pt.y <= sc.bottom {
                        SetFocus(state.search_edit);
                        return 0;
                    }
                }

                if state.active_page == ActivePage::Performance {
                    if let Some(action) = state
                        .perf_renderer
                        .hit_test_click(pt, state.rects.content_area)
                    {
                        match action {
                            PerfCardAction::OpenPawnIoSetup => state.show_pawnio_setup_dialog(),
                            PerfCardAction::OpenPawnIoDir => state.open_pawnio_module_dir(),
                            PerfCardAction::SwitchView(mode) => {
                                state.perf_renderer.set_view_mode(mode);
                                InvalidateRect(hwnd, &state.rects.content_area, FALSE);
                            }
                            PerfCardAction::SwitchCpuChartMode(cmode) => {
                                state.perf_renderer.set_cpu_chart_mode(cmode);
                                InvalidateRect(hwnd, &state.rects.content_area, FALSE);
                            }
                            PerfCardAction::PinSample { slot, tick_id } => {
                                state.perf_renderer.pin_sample(slot, tick_id);
                                InvalidateRect(hwnd, &state.rects.content_area, FALSE);
                            }
                            PerfCardAction::StepPin(delta) => {
                                if state.perf_renderer.step_pin(delta, &state.perf_history) {
                                    InvalidateRect(hwnd, &state.rects.content_area, FALSE);
                                }
                            }
                            PerfCardAction::Unpin => {
                                if state.perf_renderer.unpin() {
                                    InvalidateRect(hwnd, &state.rects.content_area, FALSE);
                                }
                            }
                            PerfCardAction::OpenPinnedDetail(tab) => {
                                state.perf_renderer.open_pinned_detail(tab);
                                InvalidateRect(hwnd, &state.rects.content_area, FALSE);
                            }
                            PerfCardAction::JumpToProcess(pid, name) => {
                                state.jump_to_process(pid, &name);
                            }
                        }
                        return 0;
                    }
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_LBUTTONDBLCLK => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
            if !ptr.is_null() {
                let state = &mut *ptr;
                if state.active_page == ActivePage::Performance {
                    let pt = lparam_pt(lparam);
                    if let Some(PerfCardAction::JumpToProcess(pid, name)) = state
                        .perf_renderer
                        .hit_test_dblclick(pt, state.rects.content_area)
                    {
                        state.jump_to_process(pid, &name);
                        return 0;
                    }
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_MOUSEMOVE => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
            if !ptr.is_null() {
                let state = &mut *ptr;
                if state.active_page == ActivePage::Performance {
                    let pt = lparam_pt(lparam);
                    if !state.perf_tracking_mouse {
                        state.perf_tracking_mouse = true;
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        TrackMouseEvent(&mut tme);
                    }
                    // O(1) 判定悬停 (card_idx, sample_idx) 是否变化；未变化则直接返回，绝不触发重绘！
                    let (dirty_rects, count) = state.perf_renderer.on_mouse_move(
                        pt,
                        state.rects.content_area,
                        state.perf_history.len(),
                    );
                    for dirty in dirty_rects.iter().take(count) {
                        InvalidateRect(hwnd, dirty, FALSE);
                    }
                }
            }
            0
        }

        WM_MOUSELEAVE => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
            if !ptr.is_null() {
                let state = &mut *ptr;
                state.perf_tracking_mouse = false;
                if state.active_page == ActivePage::Performance {
                    if let Some(dirty) = state.perf_renderer.on_mouse_leave(state.rects.content_area)
                    {
                        InvalidateRect(hwnd, &dirty, FALSE);
                    }
                }
            }
            0
        }

        WM_PAINT => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
            if !ptr.is_null() {
                (*ptr).on_paint();
            }
            0
        }

        WM_DRAWITEM => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const AppState;
            let dis = lparam as *const DRAWITEMSTRUCT;
            if !ptr.is_null() && !dis.is_null() {
                (*ptr).on_draw_item(&*dis);
                return TRUE as LRESULT;
            }
            0
        }

        WM_CTLCOLOREDIT => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const AppState;
            if !ptr.is_null() {
                let state = &*ptr;
                let hdc = wparam as HDC;
                SetTextColor(hdc, COL_TEXT_PRIMARY);
                SetBkColor(hdc, COL_SEARCH_BG);
                return state.gdi.search_brush as LRESULT;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_TIMER => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
            if !ptr.is_null() {
                let state = &mut *ptr;
                if wparam == TIMER_INITIAL_CPU {
                    KillTimer(hwnd, TIMER_INITIAL_CPU);
                    state.collector.request_refresh();
                } else if wparam == TIMER_AUTO_REFRESH && (!state.auto_refresh_paused || state.in_tray)
                {
                    state.collector.request_refresh();
                }
            }
            0
        }

        WM_APP_SNAPSHOT_READY => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
            if !ptr.is_null() {
                (*ptr).on_snapshot_ready();
            }
            0
        }

        WM_APP_TRAY => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
            if !ptr.is_null() {
                (*ptr).on_tray_notify(lparam);
            }
            0
        }

        WM_COMMAND => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
            if ptr.is_null() {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            let ctrl_id = (wparam & 0xFFFF) as i32;
            let notify_code = ((wparam >> 16) & 0xFFFF) as u32;

            if ctrl_id == ID_SEARCH_EDIT
                && notify_code == EN_CHANGE
                && SUPPRESS_SEARCH_CHANGE.load(Ordering::Relaxed)
            {
                return 0;
            }

            if ctrl_id == ID_BTN_SEARCH_CLEAR && notify_code == BN_CLICKED {
                let edit = (&*ptr).search_edit;
                // SetWindowTextW 会同步派发 EN_CHANGE -> on_search_changed()，先不持有 &mut AppState 避免重入可变借用
                SetWindowTextW(edit, w!(""));
                SetFocus(edit);
                (&*ptr).sync_search_clear_visibility();
                return 0;
            }

            let state = &mut *ptr;

            if ctrl_id == ID_SEARCH_EDIT && notify_code == EN_CHANGE {
                state.on_search_changed();
                return 0;
            }

            if notify_code == BN_CLICKED {
                if ctrl_id == ID_NAV_PROCESSES {
                    state.switch_page(ActivePage::Processes);
                    return 0;
                }
                if ctrl_id == ID_NAV_PERFORMANCE {
                    state.switch_page(ActivePage::Performance);
                    return 0;
                }
                if ctrl_id == ID_BTN_MIN_TRAY {
                    state.hide_to_tray();
                    return 0;
                }

                if (ID_FILTER_BASE..ID_FILTER_BASE + FILTER_COUNT as i32).contains(&ctrl_id) {
                    let idx = (ctrl_id - ID_FILTER_BASE) as usize;
                    let new_mode = FilterMode::from_index(idx);
                    if state.filter_mode != new_mode {
                        let old_idx = state.filter_mode as usize;
                        state.filter_mode = new_mode;
                        InvalidateRect(state.filter_btns[old_idx], null(), FALSE);
                        InvalidateRect(state.filter_btns[idx], null(), FALSE);
                        state.rebuild_visible_and_sync();
                    }
                    return 0;
                }

                match ctrl_id {
                    ID_VIEW_GROUPED => {
                        state.switch_view_mode(ViewMode::Grouped);
                        return 0;
                    }
                    ID_VIEW_TREE => {
                        state.switch_view_mode(ViewMode::Tree);
                        return 0;
                    }
                    ID_VIEW_FLAT => {
                        state.switch_view_mode(ViewMode::Flat);
                        return 0;
                    }
                    ID_BTN_HIDE_SYS => {
                        state.toggle_hide_system();
                        return 0;
                    }
                    ID_BTN_FILE_LOCK => {
                        state.on_check_file_lock();
                        return 0;
                    }
                    ID_BTN_REFRESH => {
                        state.last_feedback = "正在手动刷新系统性能、硬件传感与进程列表...".to_owned();
                        state.update_status_bar();
                        state.collector.retry_pawnio_and_refresh();
                        return 0;
                    }
                    ID_BTN_PAUSE => {
                        state.toggle_auto_refresh();
                        return 0;
                    }
                    ID_BTN_HELP => {
                        state.show_help_dialog();
                        return 0;
                    }
                    ID_BTN_SELECT_ALL => {
                        state.select_all_visible();
                        return 0;
                    }
                    ID_BTN_CLEAR_SEL => {
                        state.clear_all_checks();
                        return 0;
                    }
                    ID_BTN_ECO_ON => {
                        state.run_batch_action(BatchAction::EnableEcoMode);
                        return 0;
                    }
                    ID_BTN_TRIM_MEM => {
                        state.run_batch_action(BatchAction::TrimWorkingSet);
                        return 0;
                    }
                    ID_BTN_MORE => {
                        state.show_more_actions_menu();
                        return 0;
                    }
                    ID_BTN_TERMINATE => {
                        state.run_batch_action(BatchAction::TerminateOrStopService);
                        return 0;
                    }
                    _ => {}
                }
            }

            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_NOTIFY => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
            let nmhdr = lparam as *const NMHDR;
            if !ptr.is_null() && !nmhdr.is_null() {
                let state = &mut *ptr;
                if (*nmhdr).hwndFrom == state.listview {
                    match (*nmhdr).code {
                        NM_CUSTOMDRAW => {
                            let nmlv = lparam as *mut NMLVCUSTOMDRAW;
                            return state.on_listview_custom_draw(&mut *nmlv);
                        }
                        LVN_COLUMNCLICK => {
                            let nmlv = lparam as *const NMLISTVIEW;
                            state.on_column_click((*nmlv).iSubItem);
                            return 0;
                        }
                        LVN_ITEMCHANGED => {
                            let nmlv = lparam as *const NMLISTVIEW;
                            state.on_listview_item_changed(&*nmlv);
                            return 0;
                        }
                        NM_DBLCLK => {
                            let nmia = lparam as *const NMITEMACTIVATE;
                            if !nmia.is_null() {
                                state.on_lv_lbutton_dblclk((*nmia).ptAction);
                            }
                            return 0;
                        }
                        _ => {}
                    }
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_DESTROY => {
            HOVERED_BTN_HWND.store(0, Ordering::Relaxed);
            KillTimer(hwnd, TIMER_INITIAL_CPU);
            KillTimer(hwnd, TIMER_AUTO_REFRESH);
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
            if !ptr.is_null() {
                let state = &mut *ptr;
                state.remove_tray_icon();
                if state.drag_scroll_active {
                    KillTimer(state.listview, TIMER_DRAG_SCROLL);
                }
                state.collector.stop();
            }
            PostQuitMessage(0);
            0
        }

        WM_NCDESTROY => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
            if !ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
