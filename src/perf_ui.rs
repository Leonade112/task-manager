use std::collections::VecDeque;
use std::ffi::c_void;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateSolidBrush, DeleteDC, DeleteObject,
    DrawTextW, FillRect, GetTextExtentPoint32W, LineTo, MoveToEx, SelectObject, SetBkMode,
    SetTextColor, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT,
    DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, HBITMAP, HDC, HFONT, HPEN, SRCCOPY, TRANSPARENT,
};

use crate::i18n::Lang;
use crate::pawnio::PawnIoStatus;
use crate::process::{ProcessInfo, SystemPerfStats};
use crate::tags::rgb;
use crate::theme::{ThemeMode, ThemePalette, LIGHT_PALETTE};
use crate::win_api::gdiplus::{
    colorref_to_argb, draw_elevated_card, draw_line_cached, draw_round_rect,
    draw_round_rect_cached, draw_segment_thumb, draw_swift_area_chart, fill_circle_cached,
    measure_string_gdiplus, GpBrush, GpPen, GpPointF, GpRectF,
};
use crate::win_api::to_wide;

/// 150 点环形历史容量（2 秒/点，完整覆盖约 5 分钟资源曲线与 Top 5 进程快照）
pub const HISTORY_CAP: usize = 150;

#[inline]
pub fn card_theme_cols(pal: &ThemePalette) -> [u32; 4] {
    [pal.cpu_line, pal.mem_line, pal.disk_line, pal.gpu_line]
}

/// 三段式功能性负载/温控语义等级（驱动总览卡片、缩略卡片与左下角常驻硬件卡片的柔和自适应微色调）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadLevel {
    Normal,
    Elevated,
    Critical,
}

#[inline]
pub fn cpu_load_level(cpu_pct: f32, temp_c: Option<f32>) -> LoadLevel {
    if cpu_pct > 85.0 || temp_c.map(|t| t > 85.0).unwrap_or(false) {
        LoadLevel::Critical
    } else if cpu_pct >= 60.0 || temp_c.map(|t| t >= 75.0).unwrap_or(false) {
        LoadLevel::Elevated
    } else {
        LoadLevel::Normal
    }
}

#[inline]
pub fn mem_load_level(mem_pct: u32) -> LoadLevel {
    if mem_pct > 88 {
        LoadLevel::Critical
    } else if mem_pct >= 75 {
        LoadLevel::Elevated
    } else {
        LoadLevel::Normal
    }
}

#[inline]
pub fn gpu_load_level(gpu_pct: Option<f32>, temp_c: Option<f32>) -> LoadLevel {
    if gpu_pct.map(|u| u > 85.0).unwrap_or(false) || temp_c.map(|t| t > 85.0).unwrap_or(false) {
        LoadLevel::Critical
    } else if gpu_pct.map(|u| u >= 60.0).unwrap_or(false)
        || temp_c.map(|t| t >= 75.0).unwrap_or(false)
    {
        LoadLevel::Elevated
    } else {
        LoadLevel::Normal
    }
}

#[inline]
pub fn disk_load_level(disk_mb_s: f64) -> LoadLevel {
    if disk_mb_s >= 500.0 {
        LoadLevel::Critical
    } else if disk_mb_s >= 150.0 {
        LoadLevel::Elevated
    } else {
        LoadLevel::Normal
    }
}

/// 返回指定负载等级对应的柔和底色/描边/强调色与提示微标（供 perf_ui 与侧栏硬件卡片统一复用）
#[inline]
pub fn load_level_surface(
    level: LoadLevel,
    normal_accent: u32,
    pal: &ThemePalette,
    lang: Lang,
) -> (u32, u32, u32, Option<&'static str>) {
    let s = lang.strings();
    match level {
        LoadLevel::Normal => (pal.card, pal.border, normal_accent, None),
        LoadLevel::Elevated => (
            pal.elev_card_bg,
            pal.elev_card_bd,
            pal.elev_accent,
            Some(s.load_elevated),
        ),
        LoadLevel::Critical => (
            pal.crit_card_bg,
            pal.crit_card_bd,
            pal.crit_accent,
            Some(s.load_critical),
        ),
    }
}

/// 统一苹果温区配色（<75°C 沉稳深青，75~85°C 暖琥珀，>85°C 珊瑚警示红）
#[inline]
pub fn thermal_pill_colors(temp_c: f32, pal: &ThemePalette) -> (u32, u32, u32) {
    if temp_c > 85.0 {
        (pal.crit_badge_bg, pal.crit_badge_bd, pal.crit_accent)
    } else if temp_c >= 75.0 {
        (pal.elev_badge_bg, pal.elev_badge_bd, pal.elev_accent)
    } else {
        (pal.cool_badge_bg, pal.cool_badge_bd, pal.cool_badge_fg)
    }
}

/// 统一温区纯文字色
#[inline]
pub fn thermal_text_color(temp_c: f32, pal: &ThemePalette) -> u32 {
    thermal_pill_colors(temp_c, pal).2
}

/// 性能监控页视图模式：2×2 总览 ↔ Win11 详情下钻视图
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PerfViewMode {
    Overview,
    Detail(PerfDetailTab),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PerfDetailTab {
    Cpu = 0,
    Memory = 1,
    Disk = 2,
    Gpu = 3,
}

impl PerfDetailTab {
    #[inline]
    pub fn index(self) -> usize {
        self as usize
    }

    pub fn from_index(i: usize) -> Self {
        match i {
            0 => Self::Cpu,
            1 => Self::Memory,
            2 => Self::Disk,
            _ => Self::Gpu,
        }
    }
}

/// CPU 详情页图表切换模式：总体曲线 vs 逻辑核心自适应网格
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CpuChartMode {
    Overall,
    LogicalCores,
}

/// 性能监控页上的可点击 / 双击动作
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PerfCardAction {
    OpenPawnIoSetup,
    OpenPawnIoDir,
    SwitchView(PerfViewMode),
    SwitchCpuChartMode(CpuChartMode),
    PinSample { slot: usize, tick_id: u64 },
    StepPin(i32),
    Unpin,
    OpenPinnedDetail(PerfDetailTab),
    JumpToProcess(u32, String),
}

struct KpiChip {
    text: String,
    bg: u32,
    border: u32,
    text_col: u32,
}

/// 某一历史时刻单个进程的全维度资源快照（供分列微表格精准对齐展示）
#[derive(Clone, Debug)]
pub struct ProcessMomentEntry {
    pub pid: u32,
    pub name: String,
    pub cpu_pct: f32,
    pub mem_mb: f64,
    pub disk_kbps: f64,
    pub gpu_pct: f32,
    pub gpu_vram_mb: f64,
}

impl ProcessMomentEntry {
    fn from_proc(p: &ProcessInfo) -> Self {
        Self {
            pid: p.pid,
            name: p.name.clone(),
            cpu_pct: p.cpu_percent,
            mem_mb: p.working_set_mb,
            disk_kbps: p.disk_bytes_per_sec / 1024.0,
            gpu_pct: p.gpu_percent,
            gpu_vram_mb: p.gpu_vram_bytes as f64 / (1024.0 * 1024.0),
        }
    }

    fn fmt_cpu_col(&self) -> String {
        format!("{:.1}%", self.cpu_pct)
    }

    fn fmt_mem_col(&self) -> String {
        if self.mem_mb >= 1024.0 {
            format!("{:.1} GB", self.mem_mb / 1024.0)
        } else {
            format!("{:.0} MB", self.mem_mb)
        }
    }

    fn fmt_disk_col(&self) -> String {
        if self.disk_kbps >= 1024.0 {
            format!("{:.1} M/s", self.disk_kbps / 1024.0)
        } else if self.disk_kbps >= 1.0 {
            format!("{:.0} K/s", self.disk_kbps)
        } else {
            "--".to_owned()
        }
    }

    fn fmt_gpu_col(&self) -> String {
        if self.gpu_pct >= 0.1 {
            format!("{:.1}%", self.gpu_pct)
        } else if self.gpu_vram_mb >= 1.0 {
            if self.gpu_vram_mb >= 1024.0 {
                format!("{:.1}G", self.gpu_vram_mb / 1024.0)
            } else {
                format!("{:.0}M", self.gpu_vram_mb)
            }
        } else {
            "--".to_owned()
        }
    }

    /// 返回总览锁定快照卡的 (主指标文本, 辅指标文本) 以便分主次双色排版
    fn overview_pair(&self, slot: usize) -> (String, String) {
        match slot {
            0 => (self.fmt_cpu_col(), self.fmt_mem_col()),
            1 => (self.fmt_mem_col(), self.fmt_cpu_col()),
            2 => (self.fmt_disk_col(), self.fmt_cpu_col()),
            _ => (self.fmt_gpu_col(), self.fmt_mem_col()),
        }
    }
}

/// 150 点环形历史快照（唯一递增 tick_id、完整硬件读数、分核历史及该秒四大维度 Top 5 进程快照）
#[derive(Clone, Debug)]
pub struct PerfHistoryPoint {
    pub tick_id: u64,
    pub hms: String,
    pub cpu_pct: f32,
    pub per_core_cpu: Vec<f32>,
    pub cpu_freq_ghz: Option<f32>,
    pub cpu_temp_c: Option<f32>,
    pub cpu_power_w: Option<f32>,
    pub mem_pct: f32,
    pub mem_used_gb: f64,
    pub mem_total_gb: f64,
    pub disk_mb_s: f64,
    pub gpu_pct: f32,
    pub gpu_temp_c: Option<f32>,
    pub gpu_power_w: Option<f32>,
    pub gpu_fan_percent: Option<u32>,
    pub gpu_clock_mhz: Option<u32>,
    pub gpu_vram_used_gb: f64,
    pub top_cpu: (String, f32),
    pub top_mem: (String, f64),
    pub top_disk: (String, f64),
    pub top_gpu: String,
    pub top_cpu_list: Vec<ProcessMomentEntry>,
    pub top_mem_list: Vec<ProcessMomentEntry>,
    pub top_disk_list: Vec<ProcessMomentEntry>,
    pub top_gpu_list: Vec<ProcessMomentEntry>,
}

impl PerfHistoryPoint {
    pub fn from_snapshot(tick_id: u64, s: &SystemPerfStats, procs: &[ProcessInfo]) -> Self {
        Self {
            tick_id,
            hms: s.timestamp_hms.clone(),
            cpu_pct: s.cpu_percent,
            per_core_cpu: s.per_core_cpu.clone(),
            cpu_freq_ghz: s.cpu_freq_ghz,
            cpu_temp_c: s.cpu_temp_c,
            cpu_power_w: s.cpu_power_w,
            mem_pct: s.mem_load_percent as f32,
            mem_used_gb: s.mem_used_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
            mem_total_gb: s.mem_total_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
            disk_mb_s: s.disk_total_bytes_per_sec / (1024.0 * 1024.0),
            gpu_pct: s.gpu_util_percent.unwrap_or(0.0),
            gpu_temp_c: s.gpu_temp_c,
            gpu_power_w: s.gpu_power_w,
            gpu_fan_percent: s.gpu_fan_percent,
            gpu_clock_mhz: s.gpu_clock_mhz,
            gpu_vram_used_gb: s.gpu_vram_used_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
            top_cpu: s.top_cpu_proc.clone(),
            top_mem: s.top_mem_proc.clone(),
            top_disk: s.top_disk_proc.clone(),
            top_gpu: s.top_gpu_proc.clone(),
            top_cpu_list: snapshot_top_cpu(procs, 5),
            top_mem_list: snapshot_top_mem(procs, 5),
            top_disk_list: snapshot_top_disk(procs, 5),
            top_gpu_list: snapshot_top_gpu(procs, 5),
        }
    }

    fn top_list_for_slot(&self, slot: usize) -> &[ProcessMomentEntry] {
        match slot {
            0 => &self.top_cpu_list,
            1 => &self.top_mem_list,
            2 => &self.top_disk_list,
            _ => &self.top_gpu_list,
        }
    }

    /// 紧凑图表锚点值文本（供竖线顶部极小胶囊 `20:46:12 · 6.9%` 使用）
    fn compact_anchor_value(&self, slot: usize) -> String {
        match slot {
            0 => format!("{:.1}%", self.cpu_pct),
            1 => format!("{:.0}%", self.mem_pct),
            2 => {
                if self.disk_mb_s >= 1.0 {
                    format!("{:.1} M/s", self.disk_mb_s)
                } else {
                    format!("{:.0} K/s", self.disk_mb_s * 1024.0)
                }
            }
            _ => format!("{:.0}%", self.gpu_pct),
        }
    }

    fn summary_metric_line(&self, slot: usize, lang: Lang) -> String {
        match slot {
            0 => {
                let mut m = format!("CPU {:.1}%", self.cpu_pct);
                if let Some(g) = self.cpu_freq_ghz {
                    m.push_str(&format!(" · {:.2} GHz", g));
                }
                if let Some(v) = self.cpu_temp_c {
                    m.push_str(&format!(" · {:.0}°C", v));
                }
                if let Some(w) = self.cpu_power_w {
                    m.push_str(&format!(" · {:.0} W", w));
                }
                m
            }
            1 => {
                let mem_lbl = match lang {
                    Lang::ZhCn => "内存",
                    Lang::EnUs => "RAM",
                };
                if self.mem_total_gb > 0.1 {
                    format!(
                        "{mem_lbl} {:.1} / {:.1} GB ({:.0}%)",
                        self.mem_used_gb, self.mem_total_gb, self.mem_pct
                    )
                } else {
                    format!("{mem_lbl} {:.1} GB ({:.0}%)", self.mem_used_gb, self.mem_pct)
                }
            }
            2 => match lang {
                Lang::ZhCn => format!("磁盘读写 {:.1} MB/s", self.disk_mb_s),
                Lang::EnUs => format!("Disk I/O {:.1} MB/s", self.disk_mb_s),
            },
            _ => {
                let mut m = format!("GPU {:.0}%", self.gpu_pct);
                if let Some(v) = self.gpu_temp_c {
                    m.push_str(&format!(" · {:.0}°C", v));
                }
                if let Some(w) = self.gpu_power_w {
                    m.push_str(&format!(" · {:.0} W", w));
                }
                if let Some(c) = self.gpu_clock_mhz {
                    m.push_str(&format!(" · {} MHz", c));
                }
                if self.gpu_vram_used_gb > 0.05 {
                    let vram_lbl = match lang {
                        Lang::ZhCn => "显存",
                        Lang::EnUs => "VRAM",
                    };
                    m.push_str(&format!(" · {vram_lbl} {:.1}G", self.gpu_vram_used_gb));
                }
                m
            }
        }
    }
}

/// 供主窗口传入的 3 级标准字号与双语双主题上下文
pub struct PerfPaintCtx {
    pub dpi: u32,
    pub font_l1: HFONT,
    pub font_l2: HFONT,
    pub font_l3: HFONT,
    pub grid_pen: HPEN,
    pub lang: Lang,
    pub theme: ThemeMode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PerfHover {
    None,
    ChartSample { slot: usize, sample_idx: usize },
    CoreCell(usize),
    OverviewCard(usize),
}

#[inline]
fn scale_dpi(px: i32, dpi: u32) -> i32 {
    let eff = if dpi == 0 { 96 } else { dpi } as i32;
    (px * eff + 48) / 96
}

#[inline]
fn empty_rect() -> RECT {
    RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    }
}

#[inline]
fn rect_contains(r: RECT, x: i32, y: i32) -> bool {
    r.right > r.left && r.bottom > r.top && x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

#[inline]
fn rects_intersect(a: RECT, b: RECT) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}

#[inline]
fn offset_rect(r: RECT, dx: i32, dy: i32) -> RECT {
    RECT {
        left: r.left + dx,
        top: r.top + dy,
        right: r.right + dx,
        bottom: r.bottom + dy,
    }
}

/// Apple Sonoma + Win11 双层位图缓存性能监控渲染器
pub struct PerfPageRenderer {
    view_mode: PerfViewMode,
    cpu_chart_mode: CpuChartMode,
    applied_theme: ThemeMode,

    // 点击钉住（Pin）时间指针状态
    pinned_tick_id: Option<u64>,
    pinned_overview_slot: Option<usize>,

    base_dc: HDC,
    base_bmp: HBITMAP,
    base_old_bmp: *mut c_void,
    cache_w: i32,
    cache_h: i32,
    dirty: bool,

    ov_dc: HDC,
    ov_bmp: HBITMAP,
    ov_old_bmp: *mut c_void,
    ov_w: i32,
    ov_h: i32,

    // 预创建常驻 GDI+ 抗锯齿画刷与画笔（鼠标滑动与网格/峰值渲染零分配）
    gp_dash_pen: GpPen,
    gp_grid_h_pen: GpPen,
    gp_grid_v_pen: GpPen,
    gp_peak_pens: [GpPen; 4],
    gp_tip_bg: GpBrush,
    gp_tip_border: GpPen,
    gp_dot_border: GpPen,
    gp_peak_border: GpPen,
    gp_dot_brushes: [GpBrush; 4],
    gp_pin_lines: [GpPen; 4],
    gp_pin_halos: [GpBrush; 4],
    gp_white_brush: GpBrush,
    gp_core_hover_pen: GpPen,
    gp_card_hover_pen: GpPen,

    // 图表与曲线缓存
    chart_rects: [RECT; 4],
    chart_inner: [RECT; 4],
    curve_pts: [Vec<GpPointF>; 4],
    history_tick_ids: Vec<u64>,
    start_slot: usize,
    cached_history_len: usize,

    // CPU 逻辑核心网格缓存
    core_grid_rect: RECT,
    core_cell_rects: Vec<RECT>,
    core_latest_pcts: Vec<f32>,

    // 交互热区（相对 content_area 局部坐标）
    seg_btns_local: [(RECT, PerfViewMode); 5],
    overview_cards_local: [RECT; 4],
    back_btn_local: Option<RECT>,
    thumb_cards_local: [RECT; 4],
    cpu_mode_btns_local: [(RECT, CpuChartMode); 2],
    pawnio_btn_local: Option<RECT>,
    pawnio_dir_btn_local: Option<RECT>,
    pin_prev_btn_local: Option<RECT>,
    pin_next_btn_local: Option<RECT>,
    unpin_btn_local: Option<RECT>,
    pinned_detail_btn_local: Option<(RECT, PerfDetailTab)>,
    pinned_card_rect_local: Option<RECT>,
    detail_top5_rows: Vec<(RECT, u32, String)>,
    overview_detail_rects: [RECT; 4],
    overview_detail_bgs: [u32; 4],

    hover: PerfHover,
    is_scrubbing: bool,
}

impl PerfPageRenderer {
    pub fn new() -> Self {
        let pal = &LIGHT_PALETTE;
        let tcols = card_theme_cols(pal);
        Self {
            view_mode: PerfViewMode::Overview,
            cpu_chart_mode: CpuChartMode::Overall,
            applied_theme: ThemeMode::Light,
            pinned_tick_id: None,
            pinned_overview_slot: None,
            base_dc: null_mut(),
            base_bmp: null_mut(),
            base_old_bmp: null_mut(),
            cache_w: 0,
            cache_h: 0,
            dirty: true,
            ov_dc: null_mut(),
            ov_bmp: null_mut(),
            ov_old_bmp: null_mut(),
            ov_w: 0,
            ov_h: 0,
            gp_dash_pen: GpPen::dotted(pal.dash_pen_argb, 1.2),
            gp_grid_h_pen: GpPen::dotted(pal.grid_h_argb, 1.0),
            gp_grid_v_pen: GpPen::dotted(pal.grid_v_argb, 1.0),
            gp_peak_pens: [
                GpPen::dotted(colorref_to_argb(0x52, tcols[0]), 1.0),
                GpPen::dotted(colorref_to_argb(0x52, tcols[1]), 1.0),
                GpPen::dotted(colorref_to_argb(0x52, tcols[2]), 1.0),
                GpPen::dotted(colorref_to_argb(0x52, tcols[3]), 1.0),
            ],
            gp_tip_bg: GpBrush::solid(pal.tip_bg_argb),
            gp_tip_border: GpPen::solid(pal.tip_border_argb, 1.0),
            gp_dot_border: GpPen::solid(pal.dot_border_argb, 2.0),
            gp_peak_border: GpPen::solid(pal.dot_border_argb, 1.3),
            gp_dot_brushes: [
                GpBrush::solid(colorref_to_argb(0xFF, tcols[0])),
                GpBrush::solid(colorref_to_argb(0xFF, tcols[1])),
                GpBrush::solid(colorref_to_argb(0xFF, tcols[2])),
                GpBrush::solid(colorref_to_argb(0xFF, tcols[3])),
            ],
            gp_pin_lines: [
                GpPen::solid(colorref_to_argb(0xD8, tcols[0]), 1.5),
                GpPen::solid(colorref_to_argb(0xD8, tcols[1]), 1.5),
                GpPen::solid(colorref_to_argb(0xD8, tcols[2]), 1.5),
                GpPen::solid(colorref_to_argb(0xD8, tcols[3]), 1.5),
            ],
            gp_pin_halos: [
                GpBrush::solid(colorref_to_argb(0x38, tcols[0])),
                GpBrush::solid(colorref_to_argb(0x38, tcols[1])),
                GpBrush::solid(colorref_to_argb(0x38, tcols[2])),
                GpBrush::solid(colorref_to_argb(0x38, tcols[3])),
            ],
            gp_white_brush: GpBrush::solid(colorref_to_argb(0xFF, pal.card)),
            gp_core_hover_pen: GpPen::solid(colorref_to_argb(0xFF, tcols[0]), 1.6),
            gp_card_hover_pen: GpPen::solid(colorref_to_argb(0x88, tcols[0]), 1.5),
            chart_rects: [empty_rect(); 4],
            chart_inner: [empty_rect(); 4],
            curve_pts: [Vec::new(), Vec::new(), Vec::new(), Vec::new()],
            history_tick_ids: Vec::new(),
            start_slot: HISTORY_CAP,
            cached_history_len: 0,
            core_grid_rect: empty_rect(),
            core_cell_rects: Vec::new(),
            core_latest_pcts: Vec::new(),
            seg_btns_local: [
                (empty_rect(), PerfViewMode::Overview),
                (empty_rect(), PerfViewMode::Detail(PerfDetailTab::Cpu)),
                (empty_rect(), PerfViewMode::Detail(PerfDetailTab::Memory)),
                (empty_rect(), PerfViewMode::Detail(PerfDetailTab::Disk)),
                (empty_rect(), PerfViewMode::Detail(PerfDetailTab::Gpu)),
            ],
            overview_cards_local: [empty_rect(); 4],
            back_btn_local: None,
            thumb_cards_local: [empty_rect(); 4],
            cpu_mode_btns_local: [
                (empty_rect(), CpuChartMode::Overall),
                (empty_rect(), CpuChartMode::LogicalCores),
            ],
            pawnio_btn_local: None,
            pawnio_dir_btn_local: None,
            pin_prev_btn_local: None,
            pin_next_btn_local: None,
            unpin_btn_local: None,
            pinned_detail_btn_local: None,
            pinned_card_rect_local: None,
            detail_top5_rows: Vec::new(),
            overview_detail_rects: [empty_rect(); 4],
            overview_detail_bgs: [pal.card; 4],
            hover: PerfHover::None,
            is_scrubbing: false,
        }
    }

    pub fn set_view_mode(&mut self, mode: PerfViewMode) {
        if self.view_mode != mode {
            if let PerfViewMode::Overview = mode {
                if let PerfViewMode::Detail(prev_tab) = self.view_mode {
                    if self.pinned_tick_id.is_some() {
                        self.pinned_overview_slot = Some(prev_tab.index());
                    }
                }
            }
            self.view_mode = mode;
            self.hover = PerfHover::None;
            self.dirty = true;
        }
    }

    pub fn set_cpu_chart_mode(&mut self, mode: CpuChartMode) {
        if self.cpu_chart_mode != mode {
            self.cpu_chart_mode = mode;
            self.hover = PerfHover::None;
            self.dirty = true;
        }
    }

    pub fn is_scrubbing(&self) -> bool {
        self.is_scrubbing
    }

    pub fn is_pinned_at(&self, slot: usize, tick_id: u64) -> bool {
        match self.view_mode {
            PerfViewMode::Overview => {
                self.pinned_tick_id == Some(tick_id) && self.pinned_overview_slot == Some(slot)
            }
            PerfViewMode::Detail(_) => self.pinned_tick_id == Some(tick_id),
        }
    }

    pub fn begin_scrub(&mut self) {
        self.is_scrubbing = true;
    }

    pub fn end_scrub(&mut self) -> bool {
        let was = self.is_scrubbing;
        self.is_scrubbing = false;
        was
    }

    /// 拖动擦洗曲线：直接锁定对应 tick_id（不反选取消）
    pub fn pin_sample_exact(&mut self, slot: usize, tick_id: u64) -> bool {
        let changed =
            self.pinned_tick_id != Some(tick_id) || self.pinned_overview_slot != Some(slot);
        if changed {
            self.pinned_tick_id = Some(tick_id);
            self.pinned_overview_slot = Some(slot);
            self.hover = PerfHover::None;
            self.dirty = true;
        }
        changed
    }

    /// 命中或拖动擦洗坐标映射（支持左右钳位在图表区域内丝滑跟踪）
    pub fn hit_test_chart_scrub(
        &self,
        client_pt: POINT,
        area: RECT,
        history_len: usize,
    ) -> Option<(usize, u64)> {
        if history_len < 2
            || self.cached_history_len != history_len
            || self.history_tick_ids.len() != history_len
        {
            return None;
        }
        let lx = client_pt.x - area.left;
        let ly = client_pt.y - area.top;

        let slot = match self.view_mode {
            PerfViewMode::Detail(tab) => {
                if tab == PerfDetailTab::Cpu && self.cpu_chart_mode == CpuChartMode::LogicalCores {
                    return None;
                }
                let s = tab.index();
                if self.is_scrubbing {
                    s
                } else {
                    let rc = self.chart_rects[s];
                    let inner = self.chart_inner[s];
                    if lx >= inner.left && lx <= inner.right && ly >= rc.top && ly <= rc.bottom {
                        s
                    } else {
                        return None;
                    }
                }
            }
            PerfViewMode::Overview => {
                if self.is_scrubbing {
                    self.pinned_overview_slot.filter(|&s| s < 4)?
                } else {
                    if let Some(rc) = self.pinned_card_rect_local {
                        if rect_contains(rc, lx, ly) {
                            return None;
                        }
                    }
                    let mut matched = None;
                    for s in 0..4 {
                        let rc = self.chart_rects[s];
                        let inner = self.chart_inner[s];
                        if lx >= inner.left
                            && lx <= inner.right
                            && ly >= rc.top
                            && ly <= rc.bottom
                        {
                            matched = Some(s);
                            break;
                        }
                    }
                    matched?
                }
            }
        };

        let inner = self.chart_inner[slot];
        if self.curve_pts[slot].len() != history_len || inner.right <= inner.left {
            return None;
        }
        let clamped_x = lx.clamp(inner.left, inner.right);
        let gw = (inner.right - inner.left).max(1) as f64;
        let ratio = ((clamped_x - inner.left) as f64 / gw).clamp(0.0, 1.0);
        let vis_count = history_len.min(HISTORY_CAP);
        let rel = (ratio * (vis_count.saturating_sub(1)) as f64).round() as usize;
        let sidx = (self.start_slot + rel).min(history_len - 1);
        self.history_tick_ids.get(sidx).map(|&tid| (slot, tid))
    }

    /// 逐帧微调钉住指针（点击 ‹ / › 或按键盘左/右方向键）
    pub fn step_pin(&mut self, delta: i32, history: &VecDeque<PerfHistoryPoint>) -> bool {
        let Some(cur_tid) = self.pinned_tick_id else {
            return false;
        };
        let Some(cur_idx) = history.iter().position(|h| h.tick_id == cur_tid) else {
            return false;
        };
        let target_idx = (cur_idx as isize + delta as isize)
            .clamp(0, history.len().saturating_sub(1) as isize) as usize;
        if target_idx == cur_idx {
            return false;
        }
        self.pinned_tick_id = Some(history[target_idx].tick_id);
        self.hover = PerfHover::None;
        self.dirty = true;
        true
    }

    /// 解除时间指针锁定，恢复实时模式
    pub fn unpin(&mut self) -> bool {
        if self.pinned_tick_id.is_some() || self.pinned_overview_slot.is_some() {
            self.pinned_tick_id = None;
            self.pinned_overview_slot = None;
            self.hover = PerfHover::None;
            self.dirty = true;
            true
        } else {
            false
        }
    }

    /// 从总览锁定快照卡直接下钻对应详情页，同时保持当前钉住的历史时刻
    pub fn open_pinned_detail(&mut self, tab: PerfDetailTab) {
        self.view_mode = PerfViewMode::Detail(tab);
        self.pinned_overview_slot = Some(tab.index());
        self.hover = PerfHover::None;
        self.dirty = true;
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub fn clear_hover(&mut self) {
        self.hover = PerfHover::None;
    }

    /// 单击命中检测
    pub fn hit_test_click(&self, client_pt: POINT, area: RECT) -> Option<PerfCardAction> {
        let lx = client_pt.x - area.left;
        let ly = client_pt.y - area.top;

        // 1. 顶部 [总览 | CPU | 内存 | 磁盘 | GPU] 分段控制器
        for &(rc, mode) in &self.seg_btns_local {
            if rect_contains(rc, lx, ly) {
                return Some(PerfCardAction::SwitchView(mode));
            }
        }

        // 2. 顶部唯一历史回溯控制组：[‹ 上一帧] [下一帧 ›] [回到实时 ✕]
        if let Some(rc) = self.pin_prev_btn_local {
            if rect_contains(rc, lx, ly) {
                return Some(PerfCardAction::StepPin(-1));
            }
        }
        if let Some(rc) = self.pin_next_btn_local {
            if rect_contains(rc, lx, ly) {
                return Some(PerfCardAction::StepPin(1));
            }
        }
        if let Some(rc) = self.unpin_btn_local {
            if rect_contains(rc, lx, ly) {
                return Some(PerfCardAction::Unpin);
            }
        }

        // 3. 总览锁定快照卡内的 [完整详情 ›] 按钮
        if let Some((rc, tab)) = self.pinned_detail_btn_local {
            if rect_contains(rc, lx, ly) {
                return Some(PerfCardAction::OpenPinnedDetail(tab));
            }
        }

        // 4. PawnIO 引导与一键打开目录按钮
        if let Some(rc) = self.pawnio_btn_local {
            if rect_contains(rc, lx, ly) {
                return Some(PerfCardAction::OpenPawnIoSetup);
            }
        }
        if let Some(rc) = self.pawnio_dir_btn_local {
            if rect_contains(rc, lx, ly) {
                return Some(PerfCardAction::OpenPawnIoDir);
            }
        }

        match self.view_mode {
            PerfViewMode::Overview => {
                if let Some(rc) = self.pinned_card_rect_local {
                    if rect_contains(rc, lx, ly) {
                        return None;
                    }
                }
                if self.cached_history_len >= 2
                    && self.history_tick_ids.len() == self.cached_history_len
                {
                    for slot in 0..4 {
                        if let Some(sidx) =
                            self.hit_test_chart_slot(slot, lx, ly, self.cached_history_len)
                        {
                            if let Some(&tid) = self.history_tick_ids.get(sidx) {
                                return Some(PerfCardAction::PinSample { slot, tick_id: tid });
                            }
                        }
                    }
                }
                for (idx, &rc) in self.overview_cards_local.iter().enumerate() {
                    if rect_contains(rc, lx, ly) {
                        return Some(PerfCardAction::SwitchView(PerfViewMode::Detail(
                            PerfDetailTab::from_index(idx),
                        )));
                    }
                }
            }
            PerfViewMode::Detail(tab) => {
                if let Some(rc) = self.back_btn_local {
                    if rect_contains(rc, lx, ly) {
                        return Some(PerfCardAction::SwitchView(PerfViewMode::Overview));
                    }
                }
                for (idx, &rc) in self.thumb_cards_local.iter().enumerate() {
                    if rect_contains(rc, lx, ly) {
                        return Some(PerfCardAction::SwitchView(PerfViewMode::Detail(
                            PerfDetailTab::from_index(idx),
                        )));
                    }
                }
                if tab == PerfDetailTab::Cpu {
                    for &(rc, cmode) in &self.cpu_mode_btns_local {
                        if rect_contains(rc, lx, ly) {
                            return Some(PerfCardAction::SwitchCpuChartMode(cmode));
                        }
                    }
                }
                let is_core_grid =
                    tab == PerfDetailTab::Cpu && self.cpu_chart_mode == CpuChartMode::LogicalCores;
                if !is_core_grid
                    && self.cached_history_len >= 2
                    && self.history_tick_ids.len() == self.cached_history_len
                {
                    let slot = tab.index();
                    if let Some(sidx) =
                        self.hit_test_chart_slot(slot, lx, ly, self.cached_history_len)
                    {
                        if let Some(&tid) = self.history_tick_ids.get(sidx) {
                            return Some(PerfCardAction::PinSample { slot, tick_id: tid });
                        }
                    }
                }
            }
        }
        None
    }

    /// 双击命中检测（详情页 Top 5 进程列表支持双击直接跳转并定位到“进程管理”页）
    pub fn hit_test_dblclick(&self, client_pt: POINT, area: RECT) -> Option<PerfCardAction> {
        if !matches!(self.view_mode, PerfViewMode::Detail(_)) {
            return None;
        }
        let lx = client_pt.x - area.left;
        let ly = client_pt.y - area.top;
        for (rc, pid, name) in &self.detail_top5_rows {
            if rect_contains(*rc, lx, ly) && *pid > 0 {
                return Some(PerfCardAction::JumpToProcess(*pid, name.clone()));
            }
        }
        None
    }

    /// 判断鼠标是否位于可交互元素上（用于切换手型光标）
    pub fn hit_test_interactive(&self, client_pt: POINT, area: RECT) -> bool {
        if self.hit_test_click(client_pt, area).is_some() {
            return true;
        }
        self.hit_test_dblclick(client_pt, area).is_some()
    }

    fn hover_dirty_rect(&self, h: PerfHover, area: RECT) -> Option<RECT> {
        match h {
            PerfHover::None => None,
            PerfHover::ChartSample { slot, .. } => {
                let r = self.chart_rects[slot];
                if r.right > r.left {
                    Some(offset_rect(r, area.left, area.top))
                } else {
                    None
                }
            }
            PerfHover::CoreCell(_) => {
                if self.core_grid_rect.right > self.core_grid_rect.left {
                    Some(offset_rect(self.core_grid_rect, area.left, area.top))
                } else {
                    None
                }
            }
            PerfHover::OverviewCard(idx) => {
                let r = self.overview_cards_local[idx];
                if r.right > r.left {
                    Some(offset_rect(r, area.left, area.top))
                } else {
                    None
                }
            }
        }
    }

    pub fn on_mouse_move(
        &mut self,
        client_pt: POINT,
        area: RECT,
        history_len: usize,
    ) -> ([RECT; 2], usize) {
        let mut dirty_rects = [empty_rect(); 2];
        let mut dirty_count = 0usize;

        let new_hover = self.hit_test_hover(client_pt, area, history_len);
        if new_hover == self.hover {
            return (dirty_rects, 0);
        }

        let old_hover = self.hover;
        self.hover = new_hover;

        if let Some(r1) = self.hover_dirty_rect(old_hover, area) {
            dirty_rects[dirty_count] = r1;
            dirty_count += 1;
        }
        if let Some(r2) = self.hover_dirty_rect(new_hover, area) {
            let same = dirty_count > 0
                && dirty_rects[0].left == r2.left
                && dirty_rects[0].top == r2.top
                && dirty_rects[0].right == r2.right
                && dirty_rects[0].bottom == r2.bottom;
            if !same && dirty_count < 2 {
                dirty_rects[dirty_count] = r2;
                dirty_count += 1;
            }
        }

        (dirty_rects, dirty_count)
    }

    pub fn on_mouse_leave(&mut self, area: RECT) -> Option<RECT> {
        let old = std::mem::replace(&mut self.hover, PerfHover::None);
        self.hover_dirty_rect(old, area)
    }

    fn hit_test_hover(&self, client_pt: POINT, area: RECT, history_len: usize) -> PerfHover {
        let lx = client_pt.x - area.left;
        let ly = client_pt.y - area.top;

        match self.view_mode {
            PerfViewMode::Overview => {
                if let Some(rc) = self.pinned_card_rect_local {
                    if rect_contains(rc, lx, ly) {
                        return PerfHover::None;
                    }
                }
                if history_len >= 2 && self.cached_history_len == history_len {
                    for slot in 0..4 {
                        if let Some(sidx) = self.hit_test_chart_slot(slot, lx, ly, history_len) {
                            return PerfHover::ChartSample {
                                slot,
                                sample_idx: sidx,
                            };
                        }
                    }
                }
                for (idx, &rc) in self.overview_cards_local.iter().enumerate() {
                    if rect_contains(rc, lx, ly) {
                        return PerfHover::OverviewCard(idx);
                    }
                }
                PerfHover::None
            }
            PerfViewMode::Detail(tab) => {
                if tab == PerfDetailTab::Cpu && self.cpu_chart_mode == CpuChartMode::LogicalCores {
                    for (idx, &rc) in self.core_cell_rects.iter().enumerate() {
                        if rect_contains(rc, lx, ly) {
                            return PerfHover::CoreCell(idx);
                        }
                    }
                    return PerfHover::None;
                }
                if history_len >= 2 && self.cached_history_len == history_len {
                    let slot = tab.index();
                    if let Some(sidx) = self.hit_test_chart_slot(slot, lx, ly, history_len) {
                        return PerfHover::ChartSample {
                            slot,
                            sample_idx: sidx,
                        };
                    }
                }
                PerfHover::None
            }
        }
    }

    fn hit_test_chart_slot(&self, slot: usize, lx: i32, ly: i32, history_len: usize) -> Option<usize> {
        let rc = self.chart_rects[slot];
        let inner = self.chart_inner[slot];
        if lx >= inner.left
            && lx <= inner.right
            && ly >= rc.top
            && ly <= rc.bottom
            && self.curve_pts[slot].len() == history_len
        {
            let gw = (inner.right - inner.left).max(1) as f64;
            let ratio = ((lx - inner.left) as f64 / gw).clamp(0.0, 1.0);
            let target_slot = (ratio * (HISTORY_CAP - 1) as f64).round() as usize;
            if target_slot >= self.start_slot {
                return Some((target_slot - self.start_slot).min(history_len - 1));
            }
        }
        None
    }

    fn sync_theme_resources(&mut self, theme: ThemeMode) {
        if self.applied_theme == theme {
            return;
        }
        let pal = theme.palette();
        let tcols = card_theme_cols(pal);
        self.gp_dash_pen = GpPen::dotted(pal.dash_pen_argb, 1.2);
        self.gp_grid_h_pen = GpPen::dotted(pal.grid_h_argb, 1.0);
        self.gp_grid_v_pen = GpPen::dotted(pal.grid_v_argb, 1.0);
        self.gp_peak_pens = [
            GpPen::dotted(colorref_to_argb(0x52, tcols[0]), 1.0),
            GpPen::dotted(colorref_to_argb(0x52, tcols[1]), 1.0),
            GpPen::dotted(colorref_to_argb(0x52, tcols[2]), 1.0),
            GpPen::dotted(colorref_to_argb(0x52, tcols[3]), 1.0),
        ];
        self.gp_tip_bg = GpBrush::solid(pal.tip_bg_argb);
        self.gp_tip_border = GpPen::solid(pal.tip_border_argb, 1.0);
        self.gp_dot_border = GpPen::solid(pal.dot_border_argb, 2.0);
        self.gp_peak_border = GpPen::solid(pal.dot_border_argb, 1.3);
        self.gp_dot_brushes = [
            GpBrush::solid(colorref_to_argb(0xFF, tcols[0])),
            GpBrush::solid(colorref_to_argb(0xFF, tcols[1])),
            GpBrush::solid(colorref_to_argb(0xFF, tcols[2])),
            GpBrush::solid(colorref_to_argb(0xFF, tcols[3])),
        ];
        self.gp_pin_lines = [
            GpPen::solid(colorref_to_argb(0xD8, tcols[0]), 1.5),
            GpPen::solid(colorref_to_argb(0xD8, tcols[1]), 1.5),
            GpPen::solid(colorref_to_argb(0xD8, tcols[2]), 1.5),
            GpPen::solid(colorref_to_argb(0xD8, tcols[3]), 1.5),
        ];
        self.gp_pin_halos = [
            GpBrush::solid(colorref_to_argb(0x38, tcols[0])),
            GpBrush::solid(colorref_to_argb(0x38, tcols[1])),
            GpBrush::solid(colorref_to_argb(0x38, tcols[2])),
            GpBrush::solid(colorref_to_argb(0x38, tcols[3])),
        ];
        self.gp_white_brush = GpBrush::solid(colorref_to_argb(0xFF, pal.card));
        self.gp_core_hover_pen = GpPen::solid(colorref_to_argb(0xFF, tcols[0]), 1.6);
        self.gp_card_hover_pen = GpPen::solid(colorref_to_argb(0x88, tcols[0]), 1.5);
        self.applied_theme = theme;
        self.dirty = true;
    }

    pub unsafe fn paint(
        &mut self,
        target_hdc: HDC,
        area: RECT,
        paint_rc: RECT,
        ctx: &PerfPaintCtx,
        perf: &SystemPerfStats,
        history: &VecDeque<PerfHistoryPoint>,
        procs: &[ProcessInfo],
    ) {
        self.sync_theme_resources(ctx.theme);
        let aw = area.right - area.left;
        let ah = area.bottom - area.top;
        if aw <= 80 || ah <= 80 {
            return;
        }

        let size_changed = self.base_dc.is_null()
            || self.base_bmp.is_null()
            || self.cache_w != aw
            || self.cache_h != ah;
        if size_changed {
            self.recreate_base_surface(target_hdc, aw, ah);
            self.dirty = true;
        }
        if self.base_dc.is_null() || self.base_bmp.is_null() {
            return;
        }

        if self.dirty {
            self.render_base_cache(aw, ah, ctx, perf, history, procs);
            self.dirty = false;
            if let PerfHover::ChartSample { slot, sample_idx } = self.hover {
                if history.is_empty() || sample_idx >= history.len() {
                    self.hover = if history.is_empty() {
                        PerfHover::None
                    } else {
                        PerfHover::ChartSample {
                            slot,
                            sample_idx: history.len() - 1,
                        }
                    };
                }
            }
        }

        let overlay_only = match self.hover {
            PerfHover::ChartSample { slot, sample_idx }
                if sample_idx < history.len() && sample_idx < self.curve_pts[slot].len() =>
            {
                let cc = offset_rect(self.chart_rects[slot], area.left, area.top);
                paint_rc.left >= cc.left
                    && paint_rc.top >= cc.top
                    && paint_rc.right <= cc.right
                    && paint_rc.bottom <= cc.bottom
            }
            PerfHover::CoreCell(idx) if idx < self.core_cell_rects.len() => {
                let cc = offset_rect(self.core_grid_rect, area.left, area.top);
                paint_rc.left >= cc.left
                    && paint_rc.top >= cc.top
                    && paint_rc.right <= cc.right
                    && paint_rc.bottom <= cc.bottom
            }
            _ => false,
        };

        if !overlay_only {
            let clip_l = paint_rc.left.max(area.left);
            let clip_t = paint_rc.top.max(area.top);
            let clip_r = paint_rc.right.min(area.right);
            let clip_b = paint_rc.bottom.min(area.bottom);
            if clip_r > clip_l && clip_b > clip_t {
                BitBlt(
                    target_hdc,
                    clip_l,
                    clip_t,
                    clip_r - clip_l,
                    clip_b - clip_t,
                    self.base_dc,
                    clip_l - area.left,
                    clip_t - area.top,
                    SRCCOPY,
                );
            }
        }

        match self.hover {
            PerfHover::ChartSample { slot, sample_idx } => {
                if sample_idx < history.len() && sample_idx < self.curve_pts[slot].len() {
                    let client_chart = offset_rect(self.chart_rects[slot], area.left, area.top);
                    if rects_intersect(client_chart, paint_rc) {
                        self.paint_hover_overlay_single_chart(
                            target_hdc,
                            area,
                            slot,
                            sample_idx,
                            ctx,
                            &history[sample_idx],
                        );
                    }
                }
            }
            PerfHover::CoreCell(idx) => {
                if idx < self.core_cell_rects.len() {
                    let client_grid = offset_rect(self.core_grid_rect, area.left, area.top);
                    if rects_intersect(client_grid, paint_rc) {
                        self.paint_hover_overlay_core_cell(target_hdc, area, idx, ctx);
                    }
                }
            }
            PerfHover::OverviewCard(idx) => {
                let r = self.overview_cards_local[idx];
                if r.right > r.left {
                    let cr = offset_rect(r, area.left, area.top);
                    if rects_intersect(cr, paint_rc) {
                        let rad = scale_dpi(12, ctx.dpi) as f32;
                        draw_round_rect_cached(
                            target_hdc,
                            cr.left as f32 + 0.75,
                            cr.top as f32 + 0.75,
                            (cr.right - cr.left) as f32 - 1.5,
                            (cr.bottom - cr.top) as f32 - 1.5,
                            rad,
                            None,
                            Some(&self.gp_card_hover_pen),
                        );
                        let cue_local = self.overview_detail_rects[idx];
                        if cue_local.right > cue_local.left {
                            let shift = scale_dpi(2, ctx.dpi);
                            let mut cue_client = offset_rect(cue_local, area.left, area.top);
                            let erase_rc = RECT {
                                left: cue_client.left - scale_dpi(2, ctx.dpi),
                                top: cue_client.top,
                                right: cue_client.right + shift + scale_dpi(4, ctx.dpi),
                                bottom: cue_client.bottom,
                            };
                            let bg_br = CreateSolidBrush(self.overview_detail_bgs[idx]);
                            FillRect(target_hdc, &erase_rc, bg_br);
                            DeleteObject(bg_br as *mut c_void);
                            cue_client.left += shift;
                            cue_client.right += shift;
                            let old_bk = SetBkMode(target_hdc, TRANSPARENT as i32);
                            let pal = ctx.theme.palette();
                            let tcols = card_theme_cols(pal);
                            draw_line(
                                target_hdc,
                                ctx.font_l2,
                                tcols[idx],
                                ctx.lang.strings().perf_detail_btn,
                                cue_client,
                                DT_RIGHT,
                            );
                            SetBkMode(target_hdc, old_bk);
                        }
                    }
                }
            }
            PerfHover::None => {}
        }
    }

    unsafe fn recreate_base_surface(&mut self, ref_hdc: HDC, w: i32, h: i32) {
        self.free_base_surface();
        let dc = CreateCompatibleDC(ref_hdc);
        if dc.is_null() {
            return;
        }
        let bmp = CreateCompatibleBitmap(ref_hdc, w, h);
        if bmp.is_null() {
            DeleteDC(dc);
            return;
        }
        let old = SelectObject(dc, bmp as *mut c_void);
        self.base_dc = dc;
        self.base_bmp = bmp;
        self.base_old_bmp = old;
        self.cache_w = w;
        self.cache_h = h;
    }

    unsafe fn ensure_overlay_surface(&mut self, ref_hdc: HDC, w: i32, h: i32) -> bool {
        if !self.ov_dc.is_null() && !self.ov_bmp.is_null() && self.ov_w >= w && self.ov_h >= h {
            return true;
        }
        self.free_overlay_surface();
        let dc = CreateCompatibleDC(ref_hdc);
        if dc.is_null() {
            return false;
        }
        let bmp = CreateCompatibleBitmap(ref_hdc, w, h);
        if bmp.is_null() {
            DeleteDC(dc);
            return false;
        }
        let old = SelectObject(dc, bmp as *mut c_void);
        self.ov_dc = dc;
        self.ov_bmp = bmp;
        self.ov_old_bmp = old;
        self.ov_w = w;
        self.ov_h = h;
        true
    }

    unsafe fn free_base_surface(&mut self) {
        if !self.base_dc.is_null() {
            if !self.base_old_bmp.is_null() {
                SelectObject(self.base_dc, self.base_old_bmp);
                self.base_old_bmp = null_mut();
            }
            if !self.base_bmp.is_null() {
                DeleteObject(self.base_bmp as *mut c_void);
                self.base_bmp = null_mut();
            }
            DeleteDC(self.base_dc);
            self.base_dc = null_mut();
        }
        self.cache_w = 0;
        self.cache_h = 0;
    }

    unsafe fn free_overlay_surface(&mut self) {
        if !self.ov_dc.is_null() {
            if !self.ov_old_bmp.is_null() {
                SelectObject(self.ov_dc, self.ov_old_bmp);
                self.ov_old_bmp = null_mut();
            }
            if !self.ov_bmp.is_null() {
                DeleteObject(self.ov_bmp as *mut c_void);
                self.ov_bmp = null_mut();
            }
            DeleteDC(self.ov_dc);
            self.ov_dc = null_mut();
        }
        self.ov_w = 0;
        self.ov_h = 0;
    }

    fn resolve_pinned_index(&mut self, history: &VecDeque<PerfHistoryPoint>) -> Option<usize> {
        let tid = self.pinned_tick_id?;
        if let Some(pos) = history.iter().position(|h| h.tick_id == tid) {
            Some(pos)
        } else {
            self.pinned_tick_id = None;
            self.pinned_overview_slot = None;
            None
        }
    }

    unsafe fn render_base_cache(
        &mut self,
        aw: i32,
        ah: i32,
        ctx: &PerfPaintCtx,
        perf: &SystemPerfStats,
        history: &VecDeque<PerfHistoryPoint>,
        procs: &[ProcessInfo],
    ) {
        let pal = ctx.theme.palette();
        let s = ctx.lang.strings();
        let tcols = card_theme_cols(pal);
        let mem_dc = self.base_dc;
        let bg_b = CreateSolidBrush(pal.bg);
        let local = RECT {
            left: 0,
            top: 0,
            right: aw,
            bottom: ah,
        };
        FillRect(mem_dc, &local, bg_b);
        DeleteObject(bg_b as *mut c_void);

        let d = ctx.dpi;
        let pad = scale_dpi(14, d);
        let hdr_h = scale_dpi(32, d);

        // 重置当帧缓存与热区
        self.cached_history_len = history.len();
        self.start_slot = HISTORY_CAP.saturating_sub(history.len());
        self.history_tick_ids.clear();
        self.history_tick_ids.reserve(history.len());
        for h in history {
            self.history_tick_ids.push(h.tick_id);
        }

        let pinned_idx = self.resolve_pinned_index(history);

        self.chart_rects = [empty_rect(); 4];
        self.chart_inner = [empty_rect(); 4];
        self.overview_cards_local = [empty_rect(); 4];
        self.back_btn_local = None;
        self.thumb_cards_local = [empty_rect(); 4];
        self.cpu_mode_btns_local = [
            (empty_rect(), CpuChartMode::Overall),
            (empty_rect(), CpuChartMode::LogicalCores),
        ];
        self.pawnio_btn_local = None;
        self.pawnio_dir_btn_local = None;
        self.pin_prev_btn_local = None;
        self.pin_next_btn_local = None;
        self.unpin_btn_local = None;
        self.pinned_detail_btn_local = None;
        self.pinned_card_rect_local = None;
        self.detail_top5_rows.clear();
        self.core_grid_rect = empty_rect();
        self.core_cell_rects.clear();
        self.core_latest_pcts = if let Some(pidx) = pinned_idx {
            history[pidx].per_core_cpu.clone()
        } else {
            perf.per_core_cpu.clone()
        };

        let old_bk = SetBkMode(mem_dc, TRANSPARENT as i32);

        // ===== 顶部清爽标题 + 右侧控件（总览显示分段滑块，详情页隐藏冗余分段栏，仅保留实时/回溯状态胶囊） =====
        let is_overview = matches!(self.view_mode, PerfViewMode::Overview);
        let seg_pad = scale_dpi(3, d);
        let seg_w_each = match ctx.lang {
            Lang::ZhCn => scale_dpi(54, d),
            Lang::EnUs => scale_dpi(62, d),
        };
        let seg_total_w = seg_w_each * 5 + seg_pad * 2;
        let seg_rc = if is_overview {
            RECT {
                left: (aw - pad - seg_total_w).max(pad + scale_dpi(120, d)),
                top: pad,
                right: aw - pad,
                bottom: pad + hdr_h,
            }
        } else {
            RECT {
                left: aw - pad,
                top: pad,
                right: aw - pad,
                bottom: pad + hdr_h,
            }
        };

        let page_title = match self.view_mode {
            PerfViewMode::Overview => s.perf_title,
            PerfViewMode::Detail(PerfDetailTab::Cpu) => s.perf_title_cpu,
            PerfViewMode::Detail(PerfDetailTab::Memory) => s.perf_title_mem,
            PerfViewMode::Detail(PerfDetailTab::Disk) => s.perf_title_disk,
            PerfViewMode::Detail(PerfDetailTab::Gpu) => s.perf_title_gpu,
        };
        let title_w = measure_text_width(mem_dc, ctx.font_l1, page_title) + scale_dpi(8, d);
        let title_r = (pad + title_w).min(seg_rc.left - scale_dpi(10, d));
        draw_line(
            mem_dc,
            ctx.font_l1,
            pal.text_primary,
            page_title,
            RECT {
                left: pad,
                top: pad,
                right: title_r.max(pad + scale_dpi(70, d)),
                bottom: pad + hdr_h,
            },
            DT_LEFT,
        );

        let status_slot = RECT {
            left: title_r + scale_dpi(10, d),
            top: pad,
            right: if is_overview {
                seg_rc.left - scale_dpi(10, d)
            } else {
                aw - pad
            },
            bottom: pad + hdr_h,
        };

        if let Some(pidx) = pinned_idx {
            let slot_theme = match self.view_mode {
                PerfViewMode::Detail(t) => tcols[t.index()],
                PerfViewMode::Overview => {
                    tcols[self.pinned_overview_slot.unwrap_or(0).min(3)]
                }
            };
            self.paint_top_history_control_bar(
                mem_dc,
                status_slot,
                pidx,
                history,
                slot_theme,
                ctx,
            );
        } else if !is_overview && status_slot.right > status_slot.left + scale_dpi(70, d) {
            // 详情页非锁定态：右侧显示克制的「● 实时采集中」胶囊，消除重复分段导航栏
            let live_lbl = s.perf_live_status;
            let dot_sz = scale_dpi(7, d);
            let pad_l = scale_dpi(10, d);
            let pad_r = scale_dpi(12, d);
            let lbl_w = measure_text_width(mem_dc, ctx.font_l3, live_lbl);
            let pill_h = scale_dpi(26, d).min(hdr_h);
            let pill_w = (pad_l + dot_sz + scale_dpi(6, d) + lbl_w + pad_r)
                .min(status_slot.right - status_slot.left);
            let pill_y = status_slot.top + ((status_slot.bottom - status_slot.top) - pill_h) / 2;
            let pill_rc = RECT {
                left: status_slot.right - pill_w,
                top: pill_y,
                right: status_slot.right,
                bottom: pill_y + pill_h,
            };
            draw_round_rect(
                mem_dc,
                pill_rc.left as f32 + 0.5,
                pill_rc.top as f32 + 0.5,
                (pill_rc.right - pill_rc.left) as f32 - 1.0,
                (pill_rc.bottom - pill_rc.top) as f32 - 1.0,
                (pill_h as f32) * 0.5,
                Some(colorref_to_argb(0xFF, pal.bg_surface_subtle)),
                Some((colorref_to_argb(0xFF, pal.border_default), 1.0)),
            );
            let live_brush = GpBrush::solid(colorref_to_argb(0xFF, pal.accent_disk));
            fill_circle_cached(
                mem_dc,
                (pill_rc.left + pad_l) as f32 + (dot_sz as f32) * 0.5,
                pill_rc.top as f32 + (pill_h as f32) * 0.5,
                dot_sz as f32,
                &live_brush,
                None,
            );
            draw_line(
                mem_dc,
                ctx.font_l3,
                pal.text_secondary,
                live_lbl,
                RECT {
                    left: pill_rc.left + pad_l + dot_sz + scale_dpi(6, d),
                    top: pill_rc.top,
                    right: pill_rc.right - pad_r,
                    bottom: pill_rc.bottom,
                },
                DT_LEFT,
            );
        }

        if is_overview {
            let seg_labels: [(&str, PerfViewMode); 5] = [
                (s.perf_seg_labels[0], PerfViewMode::Overview),
                (s.perf_seg_labels[1], PerfViewMode::Detail(PerfDetailTab::Cpu)),
                (s.perf_seg_labels[2], PerfViewMode::Detail(PerfDetailTab::Memory)),
                (s.perf_seg_labels[3], PerfViewMode::Detail(PerfDetailTab::Disk)),
                (s.perf_seg_labels[4], PerfViewMode::Detail(PerfDetailTab::Gpu)),
            ];
            draw_round_rect(
                mem_dc,
                seg_rc.left as f32 + 0.5,
                seg_rc.top as f32 + 0.5,
                (seg_rc.right - seg_rc.left) as f32 - 1.0,
                (seg_rc.bottom - seg_rc.top) as f32 - 1.0,
                scale_dpi(9, d) as f32,
                Some(colorref_to_argb(0xFF, pal.seg_track)),
                Some((colorref_to_argb(0xFF, pal.seg_border), 1.0)),
            );
            let inner_w = (seg_rc.right - seg_rc.left - seg_pad * 2).max(50);
            let each_w = inner_w / 5;
            for (i, &(lbl, mode)) in seg_labels.iter().enumerate() {
                let sl = seg_rc.left + seg_pad + i as i32 * each_w;
                let sr = if i == 4 {
                    seg_rc.right - seg_pad
                } else {
                    sl + each_w
                };
                let btn_rc = RECT {
                    left: sl,
                    top: seg_rc.top + seg_pad,
                    right: sr,
                    bottom: seg_rc.bottom - seg_pad,
                };
                self.seg_btns_local[i] = (btn_rc, mode);
                let active = self.view_mode == mode;
                if active {
                    draw_segment_thumb(
                        mem_dc,
                        btn_rc.left as f32 + 0.5,
                        btn_rc.top as f32 + 0.5,
                        (btn_rc.right - btn_rc.left) as f32 - 1.0,
                        (btn_rc.bottom - btn_rc.top) as f32 - 1.0,
                        scale_dpi(6, d) as f32,
                        colorref_to_argb(0xFF, pal.seg_thumb),
                        pal.seg_thumb_border_argb,
                        pal.is_dark,
                    );
                }
                draw_line(
                    mem_dc,
                    ctx.font_l2,
                    if active { pal.text_primary } else { pal.text_desc },
                    lbl,
                    btn_rc,
                    DT_CENTER,
                );
            }
        } else {
            self.seg_btns_local = [(empty_rect(), PerfViewMode::Overview); 5];
        }

        let body_top = pad + hdr_h + scale_dpi(12, d);
        let body_rc = RECT {
            left: pad,
            top: body_top,
            right: aw - pad,
            bottom: ah - pad,
        };

        match self.view_mode {
            PerfViewMode::Overview => {
                self.render_overview_base(mem_dc, body_rc, ctx, perf, history, procs, pinned_idx);
            }
            PerfViewMode::Detail(tab) => {
                self.render_detail_base(
                    mem_dc,
                    body_rc,
                    tab,
                    ctx,
                    perf,
                    history,
                    procs,
                    pinned_idx,
                );
            }
        }

        SetBkMode(mem_dc, old_bk);
    }

    /// 顶部唯一历史回溯微胶囊控制组：`● 历史快照 HH:MM:SS  |  [‹ 上一帧]  [下一帧 ›]  [回到实时 ✕]`
    unsafe fn paint_top_history_control_bar(
        &mut self,
        hdc: HDC,
        slot: RECT,
        pidx: usize,
        history: &VecDeque<PerfHistoryPoint>,
        accent: u32,
        ctx: &PerfPaintCtx,
    ) {
        let avail_w = slot.right - slot.left;
        if avail_w < scale_dpi(180, ctx.dpi) {
            return;
        }
        let pal = ctx.theme.palette();
        let s = ctx.lang.strings();
        let d = ctx.dpi;
        let hms = &history[pidx].hms;
        let can_prev = pidx > 0;
        let can_next = pidx + 1 < history.len();

        let full_lbl = format!("{} {hms}", s.hist_snapshot_prefix);
        let compact_lbl = hms.clone();

        let pill_h = scale_dpi(26, d);
        let pill_y = slot.top + ((slot.bottom - slot.top) - pill_h) / 2;
        let dot_sz = scale_dpi(7, d);
        let pad_l = scale_dpi(10, d);
        let pad_r = scale_dpi(4, d);
        let sep_w = scale_dpi(12, d);
        let gap = scale_dpi(4, d);

        let full_prev = s.hist_prev;
        let full_next = s.hist_next;
        let full_live = s.hist_live;

        let w_lbl_full = measure_text_width(hdc, ctx.font_l3, &full_lbl);
        let w_prev_full = measure_text_width(hdc, ctx.font_l3, full_prev) + scale_dpi(12, d);
        let w_next_full = measure_text_width(hdc, ctx.font_l3, full_next) + scale_dpi(12, d);
        let w_live_full = measure_text_width(hdc, ctx.font_l3, full_live) + scale_dpi(14, d);
        let total_full = pad_l + dot_sz + scale_dpi(6, d) + w_lbl_full + sep_w + w_prev_full + gap + w_next_full + gap + w_live_full + pad_r;

        let (lbl_txt, prev_txt, next_txt, live_txt, w_lbl, w_prev, w_next, w_live) =
            if total_full <= avail_w {
                (
                    full_lbl,
                    full_prev,
                    full_next,
                    full_live,
                    w_lbl_full,
                    w_prev_full,
                    w_next_full,
                    w_live_full,
                )
            } else {
                let w_l = measure_text_width(hdc, ctx.font_l3, &compact_lbl);
                let w_p = scale_dpi(22, d);
                let w_n = scale_dpi(22, d);
                let w_lv = measure_text_width(hdc, ctx.font_l3, s.hist_live_short) + scale_dpi(12, d);
                (compact_lbl, "‹", "›", s.hist_live_short, w_l, w_p, w_n, w_lv)
            };

        let bar_w = (pad_l + dot_sz + scale_dpi(6, d) + w_lbl + sep_w + w_prev + gap + w_next + gap + w_live + pad_r)
            .min(avail_w);
        let bar_x = slot.right - bar_w;
        let bar_rc = RECT {
            left: bar_x,
            top: pill_y,
            right: slot.right,
            bottom: pill_y + pill_h,
        };

        // 柔和微投影控制条底胶囊
        draw_elevated_card(
            hdc,
            bar_rc.left as f32 + 0.5,
            bar_rc.top as f32 + 0.5,
            (bar_rc.right - bar_rc.left) as f32 - 1.0,
            (bar_rc.bottom - bar_rc.top) as f32 - 1.0,
            (pill_h as f32) * 0.5,
            colorref_to_argb(0xFF, pal.card),
            Some((colorref_to_argb(0xFF, pal.pin_border), 1.0)),
            pal.is_dark,
        );

        // 主题色实心状态小圆点 + 时间文字
        let dot_cx = (bar_rc.left + pad_l) as f32 + (dot_sz as f32) * 0.5;
        let dot_cy = bar_rc.top as f32 + (pill_h as f32) * 0.5;
        let dot_slot = match self.view_mode {
            PerfViewMode::Detail(t) => t.index(),
            PerfViewMode::Overview => self.pinned_overview_slot.unwrap_or(0).min(3),
        };
        fill_circle_cached(
            hdc,
            dot_cx,
            dot_cy,
            dot_sz as f32,
            &self.gp_dot_brushes[dot_slot],
            None,
        );

        let lbl_l = bar_rc.left + pad_l + dot_sz + scale_dpi(6, d);
        let lbl_r = lbl_l + w_lbl;
        draw_line(
            hdc,
            ctx.font_l3,
            pal.text_primary,
            &lbl_txt,
            RECT {
                left: lbl_l,
                top: bar_rc.top,
                right: lbl_r,
                bottom: bar_rc.bottom,
            },
            DT_LEFT,
        );

        // 极细竖向分隔线 `|`
        let sep_x = lbl_r + sep_w / 2;
        let old_p = SelectObject(hdc, ctx.grid_pen as *mut c_void);
        MoveToEx(hdc, sep_x, bar_rc.top + scale_dpi(5, d), null_mut());
        LineTo(hdc, sep_x, bar_rc.bottom - scale_dpi(5, d));
        SelectObject(hdc, old_p);

        let btn_h = pill_h - scale_dpi(6, d);
        let btn_y = bar_rc.top + scale_dpi(3, d);
        let btn_rad = (btn_h as f32) * 0.5;

        // [‹ 上一帧]
        let prev_l = lbl_r + sep_w;
        let prev_rc = RECT {
            left: prev_l,
            top: btn_y,
            right: prev_l + w_prev,
            bottom: btn_y + btn_h,
        };
        draw_round_rect(
            hdc,
            prev_rc.left as f32 + 0.5,
            prev_rc.top as f32 + 0.5,
            (prev_rc.right - prev_rc.left) as f32 - 1.0,
            (prev_rc.bottom - prev_rc.top) as f32 - 1.0,
            btn_rad,
            Some(colorref_to_argb(0xFF, pal.neutral_pill_bg)),
            None,
        );
        draw_line(
            hdc,
            ctx.font_l3,
            if can_prev { pal.text_desc } else { pal.text_faint },
            prev_txt,
            prev_rc,
            DT_CENTER,
        );
        if can_prev {
            self.pin_prev_btn_local = Some(prev_rc);
        }

        // [下一帧 ›]
        let next_l = prev_rc.right + gap;
        let next_rc = RECT {
            left: next_l,
            top: btn_y,
            right: next_l + w_next,
            bottom: btn_y + btn_h,
        };
        draw_round_rect(
            hdc,
            next_rc.left as f32 + 0.5,
            next_rc.top as f32 + 0.5,
            (next_rc.right - next_rc.left) as f32 - 1.0,
            (next_rc.bottom - next_rc.top) as f32 - 1.0,
            btn_rad,
            Some(colorref_to_argb(0xFF, pal.neutral_pill_bg)),
            None,
        );
        draw_line(
            hdc,
            ctx.font_l3,
            if can_next { pal.text_desc } else { pal.text_faint },
            next_txt,
            next_rc,
            DT_CENTER,
        );
        if can_next {
            self.pin_next_btn_local = Some(next_rc);
        }

        // [回到实时 ✕]
        let live_l = next_rc.right + gap;
        let live_rc = RECT {
            left: live_l,
            top: btn_y,
            right: (live_l + w_live).min(bar_rc.right - pad_r),
            bottom: btn_y + btn_h,
        };
        draw_round_rect(
            hdc,
            live_rc.left as f32 + 0.5,
            live_rc.top as f32 + 0.5,
            (live_rc.right - live_rc.left) as f32 - 1.0,
            (live_rc.bottom - live_rc.top) as f32 - 1.0,
            btn_rad,
            Some(colorref_to_argb(0xFF, accent)),
            None,
        );
        draw_line(
            hdc,
            ctx.font_l3,
            rgb(0xFF, 0xFF, 0xFF),
            live_txt,
            live_rc,
            DT_CENTER,
        );
        self.unpin_btn_local = Some(live_rc);
    }

    // ========================================================================
    // 视图 1：2×2 总览模式（三段式状态自适应柔和色调 + 真实峰值 + 锁定快照卡）
    // ========================================================================
    #[allow(clippy::too_many_arguments)]
    unsafe fn render_overview_base(
        &mut self,
        mem_dc: HDC,
        body: RECT,
        ctx: &PerfPaintCtx,
        perf: &SystemPerfStats,
        history: &VecDeque<PerfHistoryPoint>,
        procs: &[ProcessInfo],
        pinned_idx: Option<usize>,
    ) {
        let pal = ctx.theme.palette();
        let s = ctx.lang.strings();
        let tcols = card_theme_cols(pal);
        let d = ctx.dpi;
        let gap = scale_dpi(14, d);
        let avail_w = (body.right - body.left - gap).max(200);
        let avail_h = (body.bottom - body.top - gap).max(200);
        let cw = avail_w / 2;
        let ch = avail_h / 2;

        let card_rects = [
            RECT {
                left: body.left,
                top: body.top,
                right: body.left + cw,
                bottom: body.top + ch,
            },
            RECT {
                left: body.left + cw + gap,
                top: body.top,
                right: body.right,
                bottom: body.top + ch,
            },
            RECT {
                left: body.left,
                top: body.top + ch + gap,
                right: body.left + cw,
                bottom: body.bottom,
            },
            RECT {
                left: body.left + cw + gap,
                top: body.top + ch + gap,
                right: body.right,
                bottom: body.bottom,
            },
        ];
        self.overview_cards_local = card_rects;

        let pinned_slot = if pinned_idx.is_some() {
            self.pinned_overview_slot
        } else {
            None
        };

        let cpu_top3 = collect_top_cpu(procs, 3);
        let mem_top3 = collect_top_mem(procs, 3);
        let disk_top3 = collect_top_disk(procs, 3);
        let gpu_top3 = collect_top_gpu(procs, 3, ctx.lang);

        // 1. CPU 卡片
        let cpu_lvl = cpu_load_level(perf.cpu_percent, perf.cpu_temp_c);
        let mut cpu_chips: Vec<KpiChip> = Vec::with_capacity(4);
        if let Some(status_chip) = load_status_chip(
            cpu_lvl,
            perf.cpu_temp_c.map(|t| t > 85.0).unwrap_or(false),
            pal,
            ctx.lang,
        ) {
            cpu_chips.push(status_chip);
        }
        if let Some(ghz) = perf.cpu_freq_ghz.or(perf.cpu_base_ghz) {
            cpu_chips.push(KpiChip {
                text: format!("{:.2} GHz", ghz),
                bg: pal.neutral_pill_bg,
                border: pal.neutral_pill_bd,
                text_col: pal.text_primary,
            });
        }
        if let Some(t) = perf.cpu_temp_c {
            let (bg, border, text_col) = thermal_pill_colors(t, pal);
            cpu_chips.push(KpiChip {
                text: format!("{:.0}°C", t),
                bg,
                border,
                text_col,
            });
        }
        if let Some(w) = perf.cpu_power_w {
            cpu_chips.push(KpiChip {
                text: format!("{:.0} W", w),
                bg: pal.power_pill_bg,
                border: pal.power_pill_bd,
                text_col: pal.power_pill_fg,
            });
        }
        let core_str = match ctx.lang {
            Lang::ZhCn => {
                if perf.p_cores > 0 && perf.e_cores > 0 {
                    format!("{}P+{}E ({}线程)", perf.p_cores, perf.e_cores, perf.logical_cpus)
                } else {
                    format!("{}核 / {}线程", perf.physical_cores.max(1), perf.logical_cpus)
                }
            }
            Lang::EnUs => {
                if perf.p_cores > 0 && perf.e_cores > 0 {
                    format!("{}P+{}E ({}T)", perf.p_cores, perf.e_cores, perf.logical_cpus)
                } else {
                    format!("{}C / {}T", perf.physical_cores.max(1), perf.logical_cpus)
                }
            }
        };
        let cpu_pawnio_mode = if perf.cpu_temp_c.is_none() {
            Some(perf.pawnio_status)
        } else {
            None
        };
        let cpu_vals: Vec<f64> = history.iter().map(|h| h.cpu_pct as f64).collect();
        self.paint_overview_card_base(
            mem_dc,
            0,
            card_rects[0],
            ctx,
            "CPU",
            &format!("{:.1}%", perf.cpu_percent),
            &cpu_chips,
            &core_str,
            cpu_pawnio_mode,
            &cpu_vals,
            100.0,
            "100%",
            "50%",
            tcols[0],
            cpu_lvl,
            &cpu_top3,
            None,
            if pinned_slot == Some(0) { pinned_idx } else { None },
            history,
        );

        // 2. 物理内存卡片
        let mem_lvl = mem_load_level(perf.mem_load_percent);
        let used_gb = perf.mem_used_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let total_gb = perf.mem_total_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let avail_gb = (total_gb - used_gb).max(0.0);
        let commit_u = perf.commit_used_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let commit_l = perf.commit_limit_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let commit_ratio = if commit_l > 0.1 {
            (commit_u / commit_l).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mut mem_chips: Vec<KpiChip> = Vec::with_capacity(2);
        if let Some(status_chip) = load_status_chip(mem_lvl, false, pal, ctx.lang) {
            mem_chips.push(status_chip);
        }
        mem_chips.push(KpiChip {
            text: format!("{}%", perf.mem_load_percent),
            bg: pal.purple_pill_bg,
            border: pal.purple_pill_bd,
            text_col: tcols[1],
        });
        let mem_sub = match ctx.lang {
            Lang::ZhCn => format!("可用 {:.1} GB  •  已提交 {:.1}/{:.1} GB", avail_gb, commit_u, commit_l),
            Lang::EnUs => format!("Avail {:.1} GB  •  Commit {:.1}/{:.1} GB", avail_gb, commit_u, commit_l),
        };
        let mem_vals: Vec<f64> = history.iter().map(|h| h.mem_pct as f64).collect();
        self.paint_overview_card_base(
            mem_dc,
            1,
            card_rects[1],
            ctx,
            s.perf_mem_title,
            &format!("{:.1} / {:.1} GB", used_gb, total_gb),
            &mem_chips,
            &mem_sub,
            None,
            &mem_vals,
            100.0,
            "100%",
            "50%",
            tcols[1],
            mem_lvl,
            &mem_top3,
            Some(commit_ratio),
            if pinned_slot == Some(1) { pinned_idx } else { None },
            history,
        );

        // 3. 磁盘 I/O 卡片
        let disk_vals: Vec<f64> = history.iter().map(|h| h.disk_mb_s).collect();
        let disk_lvl = disk_load_level(perf.disk_total_bytes_per_sec / (1024.0 * 1024.0));
        let disk_peak = disk_vals.iter().copied().fold(5.0f64, f64::max).max(5.0);
        let disk_max = (disk_peak * 1.2).ceil();
        let mut disk_chips: Vec<KpiChip> = Vec::new();
        if let Some(status_chip) = load_status_chip(disk_lvl, false, pal, ctx.lang) {
            disk_chips.push(status_chip);
        }
        let disk_sub = match ctx.lang {
            Lang::ZhCn => format!("全进程实时读写  •  量程 {:.0} MB/s", disk_max),
            Lang::EnUs => format!("All-process R/W  •  Scale {:.0} MB/s", disk_max),
        };
        self.paint_overview_card_base(
            mem_dc,
            2,
            card_rects[2],
            ctx,
            s.perf_disk_title,
            &format_disk_rate(perf.disk_total_bytes_per_sec),
            &disk_chips,
            &disk_sub,
            None,
            &disk_vals,
            disk_max,
            &format!("{:.0}M/s", disk_max),
            &format!("{:.0}M", disk_max * 0.5),
            tcols[2],
            disk_lvl,
            &disk_top3,
            None,
            if pinned_slot == Some(2) { pinned_idx } else { None },
            history,
        );

        // 4. GPU 卡片
        let gpu_lvl = gpu_load_level(perf.gpu_util_percent, perf.gpu_temp_c);
        let gpu_headline = match perf.gpu_util_percent {
            Some(u) => format!("{:.0}%", u),
            None => "--".to_owned(),
        };
        let mut gpu_chips: Vec<KpiChip> = Vec::with_capacity(4);
        if let Some(status_chip) = load_status_chip(
            gpu_lvl,
            perf.gpu_temp_c.map(|t| t > 85.0).unwrap_or(false),
            pal,
            ctx.lang,
        ) {
            gpu_chips.push(status_chip);
        }
        if let Some(t) = perf.gpu_temp_c {
            let (bg, border, text_col) = thermal_pill_colors(t, pal);
            gpu_chips.push(KpiChip {
                text: format!("{:.0}°C", t),
                bg,
                border,
                text_col,
            });
        }
        if let Some(w) = perf.gpu_power_w {
            gpu_chips.push(KpiChip {
                text: format!("{:.0} W", w),
                bg: pal.power_pill_bg,
                border: pal.power_pill_bd,
                text_col: pal.power_pill_fg,
            });
        }
        if let Some(c) = perf.gpu_clock_mhz {
            gpu_chips.push(KpiChip {
                text: format!("{c} MHz"),
                bg: pal.neutral_pill_bg,
                border: pal.neutral_pill_bd,
                text_col: pal.text_primary,
            });
        }
        let vram_u = perf.gpu_vram_used_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let vram_t = perf.gpu_vram_total_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let vram_sub = match ctx.lang {
            Lang::ZhCn => {
                if vram_t > 0.05 {
                    format!("专用显存 {:.1} / {:.1} GB", vram_u, vram_t)
                } else if vram_u > 0.01 {
                    format!("显存占用 {:.1} GB", vram_u)
                } else {
                    "显存 / 共享内存自动调度".to_owned()
                }
            }
            Lang::EnUs => {
                if vram_t > 0.05 {
                    format!("Dedicated VRAM {:.1} / {:.1} GB", vram_u, vram_t)
                } else if vram_u > 0.01 {
                    format!("VRAM {:.1} GB", vram_u)
                } else {
                    s.perf_vram_auto.to_owned()
                }
            }
        };
        let gpu_vals: Vec<f64> = history.iter().map(|h| h.gpu_pct as f64).collect();
        let gpu_title = if perf.gpu_name.is_empty() {
            "GPU".to_owned()
        } else {
            format!("GPU · {}", perf.gpu_name)
        };
        self.paint_overview_card_base(
            mem_dc,
            3,
            card_rects[3],
            ctx,
            &gpu_title,
            &gpu_headline,
            &gpu_chips,
            &vram_sub,
            None,
            &gpu_vals,
            100.0,
            "100%",
            "50%",
            tcols[3],
            gpu_lvl,
            &gpu_top3,
            None,
            if pinned_slot == Some(3) { pinned_idx } else { None },
            history,
        );
    }

    // ========================================================================
    // 视图 2：Win11 风格详情下钻模式（去重、等宽分列微表格、状态微色调）
    // ========================================================================
    #[allow(clippy::too_many_arguments)]
    unsafe fn render_detail_base(
        &mut self,
        mem_dc: HDC,
        body: RECT,
        tab: PerfDetailTab,
        ctx: &PerfPaintCtx,
        perf: &SystemPerfStats,
        history: &VecDeque<PerfHistoryPoint>,
        procs: &[ProcessInfo],
        pinned_idx: Option<usize>,
    ) {
        let d = ctx.dpi;
        let gap = scale_dpi(14, d);
        let rail_w = scale_dpi(188, d).min(((body.right - body.left) * 28) / 100);

        let rail_rc = RECT {
            left: body.left,
            top: body.top,
            right: body.left + rail_w,
            bottom: body.bottom,
        };
        let detail_rc = RECT {
            left: rail_rc.right + gap,
            top: body.top,
            right: body.right,
            bottom: body.bottom,
        };

        self.paint_detail_rail(mem_dc, rail_rc, tab, ctx, perf, history);
        self.paint_detail_main_panel(mem_dc, detail_rc, tab, ctx, perf, history, procs, pinned_idx);
    }

    unsafe fn paint_detail_rail(
        &mut self,
        hdc: HDC,
        rail: RECT,
        active_tab: PerfDetailTab,
        ctx: &PerfPaintCtx,
        perf: &SystemPerfStats,
        history: &VecDeque<PerfHistoryPoint>,
    ) {
        let pal = ctx.theme.palette();
        let s = ctx.lang.strings();
        let tcols = card_theme_cols(pal);
        let d = ctx.dpi;
        let back_h = scale_dpi(32, d);
        let back_rc = RECT {
            left: rail.left,
            top: rail.top,
            right: rail.right,
            bottom: rail.top + back_h,
        };
        draw_elevated_card(
            hdc,
            back_rc.left as f32 + 0.5,
            back_rc.top as f32 + 0.5,
            (back_rc.right - back_rc.left) as f32 - 1.0,
            (back_rc.bottom - back_rc.top) as f32 - 1.0,
            scale_dpi(9, d) as f32,
            colorref_to_argb(0xFF, pal.card),
            Some((colorref_to_argb(0xFF, pal.border), 1.0)),
            pal.is_dark,
        );
        draw_line(
            hdc,
            ctx.font_l2,
            pal.blue,
            s.perf_back_overview,
            RECT {
                left: back_rc.left + scale_dpi(12, d),
                top: back_rc.top,
                right: back_rc.right - scale_dpi(8, d),
                bottom: back_rc.bottom,
            },
            DT_LEFT,
        );
        self.back_btn_local = Some(back_rc);

        let item_gap = scale_dpi(9, d);
        let start_y = back_rc.bottom + scale_dpi(10, d);
        let avail_h = (rail.bottom - start_y - item_gap * 3).max(scale_dpi(200, d));
        let card_h = (avail_h / 4).clamp(scale_dpi(58, d), scale_dpi(84, d));

        let cpu_vals: Vec<f64> = history.iter().map(|h| h.cpu_pct as f64).collect();
        let mem_vals: Vec<f64> = history.iter().map(|h| h.mem_pct as f64).collect();
        let disk_vals: Vec<f64> = history.iter().map(|h| h.disk_mb_s).collect();
        let disk_max = disk_vals.iter().copied().fold(5.0f64, f64::max).max(5.0) * 1.2;
        let gpu_vals: Vec<f64> = history.iter().map(|h| h.gpu_pct as f64).collect();

        let used_gb = perf.mem_used_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let total_gb = perf.mem_total_bytes as f64 / (1024.0 * 1024.0 * 1024.0);

        let cpu_l1 = match perf.cpu_freq_ghz.or(perf.cpu_base_ghz) {
            Some(g) => format!("{:.0}% · {:.2}G", perf.cpu_percent, g),
            None => format!("{:.1}%", perf.cpu_percent),
        };
        let cpu_l2 = match (perf.cpu_temp_c, perf.cpu_power_w) {
            (Some(t), Some(w)) => format!("{:.0}°C · {:.0}W", t, w),
            (Some(t), None) => format!("{:.0}°C", t),
            (None, Some(w)) => format!("{:.0}W", w),
            (None, None) => match ctx.lang {
                Lang::ZhCn => format!("{}核/{}线", perf.physical_cores.max(1), perf.logical_cpus),
                Lang::EnUs => format!("{}C/{}T", perf.physical_cores.max(1), perf.logical_cpus),
            },
        };

        let gpu_l1 = match (perf.gpu_util_percent, perf.gpu_temp_c) {
            (Some(u), Some(t)) => format!("{:.0}% · {:.0}°C", u, t),
            (Some(u), None) => format!("{:.0}%", u),
            (None, Some(t)) => format!("{:.0}°C", t),
            (None, None) => "--".to_owned(),
        };
        let gpu_l2 = match (perf.gpu_power_w, perf.gpu_clock_mhz) {
            (Some(w), Some(c)) => format!("{:.0}W · {}MHz", w, c),
            (Some(w), None) => format!("{:.0}W", w),
            (None, Some(c)) => format!("{} MHz", c),
            (None, None) => {
                let vt = perf.gpu_vram_total_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
                if vt > 0.05 {
                    match ctx.lang {
                        Lang::ZhCn => format!("{:.1} GB 显存", vt),
                        Lang::EnUs => format!("{:.1} GB VRAM", vt),
                    }
                } else {
                    s.perf_gpu_monitor.to_owned()
                }
            }
        };

        let levels = [
            cpu_load_level(perf.cpu_percent, perf.cpu_temp_c),
            mem_load_level(perf.mem_load_percent),
            disk_load_level(perf.disk_total_bytes_per_sec / (1024.0 * 1024.0)),
            gpu_load_level(perf.gpu_util_percent, perf.gpu_temp_c),
        ];

        let mem_total_str = match ctx.lang {
            Lang::ZhCn => format!("共 {:.1} GB", total_gb),
            Lang::EnUs => format!("Total {:.1} GB", total_gb),
        };
        let thumbs: [(&str, String, String, &[f64], f64, u32); 4] = [
            ("CPU", cpu_l1, cpu_l2, &cpu_vals, 100.0, tcols[0]),
            (
                s.perf_mem_title,
                format!("{}% · {:.1}G", perf.mem_load_percent, used_gb),
                mem_total_str,
                &mem_vals,
                100.0,
                tcols[1],
            ),
            (
                s.perf_disk_title,
                format_disk_rate(perf.disk_total_bytes_per_sec),
                s.perf_disk_live_sub.to_owned(),
                &disk_vals,
                disk_max,
                tcols[2],
            ),
            ("GPU", gpu_l1, gpu_l2, &gpu_vals, 100.0, tcols[3]),
        ];

        for (idx, (title, line1, line2, series, max_y, theme)) in thumbs.iter().enumerate() {
            let cy = start_y + idx as i32 * (card_h + item_gap);
            let rc = RECT {
                left: rail.left,
                top: cy,
                right: rail.right,
                bottom: (cy + card_h).min(rail.bottom),
            };
            self.thumb_cards_local[idx] = rc;
            let active = active_tab.index() == idx;
            let (surf_bg, surf_bd, accent_col, status_hint) =
                load_level_surface(levels[idx], *theme, pal, ctx.lang);
            let (bd_col, bd_w) = if active {
                (accent_col, 1.6)
            } else {
                (surf_bd, 1.0)
            };

            draw_elevated_card(
                hdc,
                rc.left as f32 + 0.5,
                rc.top as f32 + 0.5,
                (rc.right - rc.left) as f32 - 1.0,
                (rc.bottom - rc.top) as f32 - 1.0,
                scale_dpi(10, d) as f32,
                colorref_to_argb(0xFF, surf_bg),
                Some((colorref_to_argb(0xFF, bd_col), bd_w)),
                pal.is_dark,
            );

            let px = scale_dpi(8, d);
            let spark_w = scale_dpi(54, d);
            let spark_h = (card_h - scale_dpi(20, d)).clamp(scale_dpi(26, d), scale_dpi(40, d));
            let spark_y = rc.top + (card_h - spark_h) / 2;
            let spark_rc = RECT {
                left: rc.left + px,
                top: spark_y,
                right: rc.left + px + spark_w,
                bottom: spark_y + spark_h,
            };
            paint_mini_sparkline(hdc, spark_rc, series, *max_y, accent_col, true, pal);

            let tx = spark_rc.right + scale_dpi(8, d);
            let tr = rc.right - scale_dpi(8, d);
            let ty = rc.top + scale_dpi(7, d);
            let rh = ((card_h - scale_dpi(14, d)) / 3).max(scale_dpi(13, d));
            draw_line(
                hdc,
                ctx.font_l2,
                if active || levels[idx] != LoadLevel::Normal {
                    accent_col
                } else {
                    pal.text_primary
                },
                title,
                RECT {
                    left: tx,
                    top: ty,
                    right: tr,
                    bottom: ty + rh,
                },
                DT_LEFT,
            );
            draw_line(
                hdc,
                ctx.font_l3,
                pal.text_primary,
                line1,
                RECT {
                    left: tx,
                    top: ty + rh,
                    right: tr,
                    bottom: ty + rh * 2,
                },
                DT_LEFT,
            );
            let sub_line = if let Some(st) = status_hint {
                format!("{st} · {line2}")
            } else {
                line2.clone()
            };
            draw_line(
                hdc,
                ctx.font_l3,
                if status_hint.is_some() {
                    accent_col
                } else {
                    pal.text_muted
                },
                &sub_line,
                RECT {
                    left: tx,
                    top: ty + rh * 2,
                    right: tr,
                    bottom: rc.bottom - scale_dpi(5, d),
                },
                DT_LEFT,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn paint_detail_main_panel(
        &mut self,
        hdc: HDC,
        rc: RECT,
        tab: PerfDetailTab,
        ctx: &PerfPaintCtx,
        perf: &SystemPerfStats,
        history: &VecDeque<PerfHistoryPoint>,
        procs: &[ProcessInfo],
        pinned_idx: Option<usize>,
    ) {
        let pal = ctx.theme.palette();
        let s = ctx.lang.strings();
        let tcols = card_theme_cols(pal);
        let d = ctx.dpi;
        draw_elevated_card(
            hdc,
            rc.left as f32 + 0.5,
            rc.top as f32 + 0.5,
            (rc.right - rc.left) as f32 - 1.0,
            (rc.bottom - rc.top) as f32 - 1.0,
            scale_dpi(12, d) as f32,
            colorref_to_argb(0xFF, pal.card),
            Some((colorref_to_argb(0xFF, pal.border), 1.0)),
            pal.is_dark,
        );

        let px = scale_dpi(18, d);
        let py = scale_dpi(14, d);
        let inner_l = rc.left + px;
        let inner_r = rc.right - px;
        let inner_w = (inner_r - inner_l).max(160);
        let theme = tcols[tab.index()];
        let pinned_pt = pinned_idx.and_then(|i| history.get(i));

        // ===== 1. 顶部标题 + 完整硬件型号名称 =====
        let (big_title, hw_model) = match tab {
            PerfDetailTab::Cpu => (
                "CPU",
                if perf.cpu_name.is_empty() {
                    match ctx.lang {
                        Lang::ZhCn => format!("{} 核 / {} 逻辑处理器", perf.physical_cores.max(1), perf.logical_cpus),
                        Lang::EnUs => format!("{} Cores / {} Logical CPUs", perf.physical_cores.max(1), perf.logical_cpus),
                    }
                } else {
                    perf.cpu_name.clone()
                },
            ),
            PerfDetailTab::Memory => {
                let total_gb = perf.mem_total_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
                (s.perf_mem_title, format!("{:.1} GB {}", total_gb, s.perf_mem_sub_suffix))
            }
            PerfDetailTab::Disk => (s.perf_disk_title, s.perf_disk_sub_name.to_owned()),
            PerfDetailTab::Gpu => (
                "GPU",
                if perf.gpu_name.is_empty() {
                    s.perf_gpu_fallback_title.to_owned()
                } else {
                    perf.gpu_name.clone()
                },
            ),
        };

        let title_w = measure_text_width(hdc, ctx.font_l1, big_title) + scale_dpi(10, d);
        draw_line(
            hdc,
            ctx.font_l1,
            pal.text_primary,
            big_title,
            RECT {
                left: inner_l,
                top: rc.top + py - scale_dpi(2, d),
                right: inner_l + title_w,
                bottom: rc.top + py + scale_dpi(26, d),
            },
            DT_LEFT,
        );
        draw_line(
            hdc,
            ctx.font_l2,
            pal.text_desc,
            &hw_model,
            RECT {
                left: inner_l + title_w + scale_dpi(8, d),
                top: rc.top + py + scale_dpi(1, d),
                right: inner_r,
                bottom: rc.top + py + scale_dpi(24, d),
            },
            DT_RIGHT,
        );

        // ===== 2. 清爽副行 =====
        let sub_top = rc.top + py + scale_dpi(26, d);
        let sub_h = scale_dpi(26, d);
        if tab == PerfDetailTab::Cpu {
            let mode_track_w = scale_dpi(184, d).min(inner_w / 2);
            let track_rc = RECT {
                left: inner_l,
                top: sub_top,
                right: inner_l + mode_track_w,
                bottom: sub_top + sub_h,
            };
            draw_round_rect(
                hdc,
                track_rc.left as f32 + 0.5,
                track_rc.top as f32 + 0.5,
                (track_rc.right - track_rc.left) as f32 - 1.0,
                (track_rc.bottom - track_rc.top) as f32 - 1.0,
                scale_dpi(8, d) as f32,
                Some(colorref_to_argb(0xFF, pal.seg_track)),
                Some((colorref_to_argb(0xFF, pal.seg_border), 1.0)),
            );
            let sp = scale_dpi(3, d);
            let w0 = ((mode_track_w - sp * 2) * 42) / 100;
            let b0 = RECT {
                left: track_rc.left + sp,
                top: track_rc.top + sp,
                right: track_rc.left + sp + w0,
                bottom: track_rc.bottom - sp,
            };
            let b1 = RECT {
                left: b0.right,
                top: track_rc.top + sp,
                right: track_rc.right - sp,
                bottom: track_rc.bottom - sp,
            };
            self.cpu_mode_btns_local = [(b0, CpuChartMode::Overall), (b1, CpuChartMode::LogicalCores)];
            let core_btn_lbl = format!("{} ({})", s.perf_cpu_cores, perf.logical_cpus);
            for (brc, mode, lbl) in [
                (b0, CpuChartMode::Overall, s.perf_cpu_overall),
                (b1, CpuChartMode::LogicalCores, core_btn_lbl.as_str()),
            ] {
                let act = self.cpu_chart_mode == mode;
                if act {
                    draw_segment_thumb(
                        hdc,
                        brc.left as f32 + 0.5,
                        brc.top as f32 + 0.5,
                        (brc.right - brc.left) as f32 - 1.0,
                        (brc.bottom - brc.top) as f32 - 1.0,
                        scale_dpi(5, d) as f32,
                        colorref_to_argb(0xFF, pal.seg_thumb),
                        pal.seg_thumb_border_argb,
                        pal.is_dark,
                    );
                }
                draw_line(
                    hdc,
                    ctx.font_l3,
                    if act { pal.text_primary } else { pal.text_desc },
                    lbl,
                    brc,
                    DT_CENTER,
                );
            }

            if perf.cpu_temp_c.is_none() {
                self.paint_pawnio_pills(
                    hdc,
                    inner_r,
                    track_rc.right + scale_dpi(10, d),
                    sub_top + scale_dpi(2, d),
                    sub_top + sub_h - scale_dpi(2, d),
                    perf.pawnio_status,
                    ctx,
                );
            }
        } else {
            let sub_desc = match tab {
                PerfDetailTab::Memory => {
                    let u = perf.mem_used_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
                    let t = perf.mem_total_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
                    match ctx.lang {
                        Lang::ZhCn => format!("当前占用 {:.1} / {:.1} GB ({}%)  ·  5 分钟历史曲线", u, t, perf.mem_load_percent),
                        Lang::EnUs => format!("In use {:.1} / {:.1} GB ({}%)  ·  5-Min History", u, t, perf.mem_load_percent),
                    }
                }
                PerfDetailTab::Disk => match ctx.lang {
                    Lang::ZhCn => format!(
                        "当前总读写吞吐 {}  ·  5 分钟历史曲线",
                        format_disk_rate(perf.disk_total_bytes_per_sec)
                    ),
                    Lang::EnUs => format!(
                        "Current R/W Throughput {}  ·  5-Min History",
                        format_disk_rate(perf.disk_total_bytes_per_sec)
                    ),
                },
                PerfDetailTab::Gpu => {
                    let u = perf.gpu_vram_used_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
                    let t = perf.gpu_vram_total_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
                    match ctx.lang {
                        Lang::ZhCn => {
                            if t > 0.05 {
                                format!("专用显存 {:.1} / {:.1} GB  ·  5 分钟历史曲线", u, t)
                            } else {
                                "实时图形与显存遥测  ·  5 分钟历史曲线".to_owned()
                            }
                        }
                        Lang::EnUs => {
                            if t > 0.05 {
                                format!("Dedicated VRAM {:.1} / {:.1} GB  ·  5-Min History", u, t)
                            } else {
                                s.perf_gpu_sub_name.to_owned()
                            }
                        }
                    }
                }
                PerfDetailTab::Cpu => String::new(),
            };
            draw_line(
                hdc,
                ctx.font_l2,
                pal.text_muted,
                &sub_desc,
                RECT {
                    left: inner_l,
                    top: sub_top,
                    right: inner_r,
                    bottom: sub_top + sub_h,
                },
                DT_LEFT,
            );
        }

        // ===== 3. 纵向区段分配：高精度图表区 + 双微灰内嵌参数子卡 + 分列等宽 Top 5 微表格 =====
        let chart_top = sub_top + sub_h + scale_dpi(8, d);
        let total_avail = (rc.bottom - py - chart_top).max(scale_dpi(240, d));
        let top5_row_h = scale_dpi(18, d);
        let top5_h = scale_dpi(38, d) + top5_row_h * 5;
        let specs_h = match tab {
            PerfDetailTab::Cpu => scale_dpi(152, d),
            PerfDetailTab::Memory | PerfDetailTab::Gpu => scale_dpi(114, d),
            PerfDetailTab::Disk => scale_dpi(94, d),
        };
        let sec_gap = scale_dpi(10, d);
        let chart_h = (total_avail - specs_h - top5_h - sec_gap * 2).max(scale_dpi(104, d));
        let chart_rc = RECT {
            left: inner_l,
            top: chart_top,
            right: inner_r,
            bottom: chart_top + chart_h,
        };

        if tab == PerfDetailTab::Cpu && self.cpu_chart_mode == CpuChartMode::LogicalCores {
            self.paint_cpu_logical_cores_grid(hdc, chart_rc, ctx, perf, history, pinned_pt);
        } else {
            let (series, max_y, max_lbl, mid_lbl): (Vec<f64>, f64, String, String) = match tab {
                PerfDetailTab::Cpu => (
                    history.iter().map(|h| h.cpu_pct as f64).collect(),
                    100.0,
                    "100%".to_owned(),
                    "50%".to_owned(),
                ),
                PerfDetailTab::Memory => (
                    history.iter().map(|h| h.mem_pct as f64).collect(),
                    100.0,
                    "100%".to_owned(),
                    "50%".to_owned(),
                ),
                PerfDetailTab::Disk => {
                    let v: Vec<f64> = history.iter().map(|h| h.disk_mb_s).collect();
                    let m = (v.iter().copied().fold(5.0f64, f64::max).max(5.0) * 1.2).ceil();
                    (v, m, format!("{:.0} MB/s", m), format!("{:.0} MB/s", m * 0.5))
                }
                PerfDetailTab::Gpu => (
                    history.iter().map(|h| h.gpu_pct as f64).collect(),
                    100.0,
                    "100%".to_owned(),
                    "50%".to_owned(),
                ),
            };
            self.paint_area_chart_base(
                hdc,
                tab.index(),
                chart_rc,
                ctx,
                &series,
                max_y,
                &max_lbl,
                &mid_lbl,
                theme,
                pinned_idx,
                history,
                true,
            );
        }

        // 3B. Level 3：双微灰内嵌圆角子面板（干净去重，不再塞重复“锁定时刻”行）
        let specs_rc = RECT {
            left: inner_l,
            top: chart_rc.bottom + sec_gap,
            right: inner_r,
            bottom: chart_rc.bottom + sec_gap + specs_h,
        };
        paint_detail_specs(hdc, specs_rc, tab, ctx, perf, history, procs, pinned_pt);

        // 3C. Level 3：分列对齐微表格 Top 5（仅当前维度主指标着主题色，其余中性深灰 #4B5563 + 等宽数字）
        let top5_top = specs_rc.bottom + sec_gap;
        let top5_rc = RECT {
            left: inner_l,
            top: top5_top,
            right: inner_r,
            bottom: rc.bottom - scale_dpi(12, d),
        };
        self.paint_detail_top5(hdc, top5_rc, tab, ctx, procs, pinned_pt);
    }

    /// CPU 逻辑核心自适应网格
    unsafe fn paint_cpu_logical_cores_grid(
        &mut self,
        hdc: HDC,
        rc: RECT,
        ctx: &PerfPaintCtx,
        perf: &SystemPerfStats,
        history: &VecDeque<PerfHistoryPoint>,
        pinned_pt: Option<&PerfHistoryPoint>,
    ) {
        let pal = ctx.theme.palette();
        let d = ctx.dpi;
        self.core_grid_rect = rc;
        self.core_cell_rects.clear();

        let n_cores = perf.logical_cpus.max(1).min(64) as usize;
        let (cols, rows) = choose_core_grid(n_cores);
        let gap = scale_dpi(5, d);
        let cell_w = ((rc.right - rc.left - gap * (cols as i32 - 1)) / cols as i32).max(24);
        let cell_h = ((rc.bottom - rc.top - gap * (rows as i32 - 1)) / rows as i32).max(24);

        let mut core_series: Vec<f64> = Vec::with_capacity(history.len());
        let border_col = if pinned_pt.is_some() {
            pal.pin_border
        } else {
            pal.chart_border
        };

        for core_idx in 0..n_cores {
            let r = core_idx / cols;
            let c = core_idx % cols;
            let cl = rc.left + c as i32 * (cell_w + gap);
            let ct = rc.top + r as i32 * (cell_h + gap);
            let cr = if c + 1 == cols { rc.right } else { cl + cell_w };
            let cb = if r + 1 == rows { rc.bottom } else { ct + cell_h };
            let cell = RECT {
                left: cl,
                top: ct,
                right: cr,
                bottom: cb,
            };
            self.core_cell_rects.push(cell);

            draw_round_rect(
                hdc,
                cell.left as f32 + 0.5,
                cell.top as f32 + 0.5,
                (cell.right - cell.left) as f32 - 1.0,
                (cell.bottom - cell.top) as f32 - 1.0,
                scale_dpi(6, d) as f32,
                Some(colorref_to_argb(0xFF, pal.chart_bg)),
                Some((colorref_to_argb(0xFF, border_col), 1.0)),
            );

            core_series.clear();
            for h in history {
                let v = h.per_core_cpu.get(core_idx).copied().unwrap_or(0.0) as f64;
                core_series.push(v);
            }

            let cur_pct = if let Some(pp) = pinned_pt {
                pp.per_core_cpu.get(core_idx).copied().unwrap_or(0.0)
            } else {
                perf.per_core_cpu.get(core_idx).copied().unwrap_or(0.0)
            };
            let pad_x = scale_dpi(5, d);
            let lbl_h = scale_dpi(13, d);
            let chart_box = RECT {
                left: cell.left + 2,
                top: cell.top + lbl_h + 1,
                right: cell.right - 2,
                bottom: cell.bottom - 2,
            };
            paint_mini_sparkline(hdc, chart_box, &core_series, 100.0, pal.cpu_line, false, pal);

            draw_line(
                hdc,
                ctx.font_l3,
                pal.text_muted,
                &format!("CPU {core_idx}"),
                RECT {
                    left: cell.left + pad_x,
                    top: cell.top + 1,
                    right: cell.left + (cr - cl) / 2 + scale_dpi(6, d),
                    bottom: cell.top + lbl_h + 1,
                },
                DT_LEFT,
            );
            let pct_col = if cur_pct > 85.0 {
                pal.crit_accent
            } else if cur_pct >= 60.0 {
                pal.elev_accent
            } else {
                pal.text_primary
            };
            draw_line(
                hdc,
                ctx.font_l3,
                pct_col,
                &format!("{:.0}%", cur_pct),
                RECT {
                    left: cell.left + (cr - cl) / 2 - scale_dpi(4, d),
                    top: cell.top + 1,
                    right: cell.right - pad_x,
                    bottom: cell.top + lbl_h + 1,
                },
                DT_RIGHT,
            );
        }
    }

    /// 详情页底部 Top 5 分列对齐微表格
    unsafe fn paint_detail_top5(
        &mut self,
        hdc: HDC,
        rc: RECT,
        tab: PerfDetailTab,
        ctx: &PerfPaintCtx,
        procs: &[ProcessInfo],
        pinned_pt: Option<&PerfHistoryPoint>,
    ) {
        let pal = ctx.theme.palette();
        let s = ctx.lang.strings();
        let tcols = card_theme_cols(pal);
        let d = ctx.dpi;
        let is_pinned = pinned_pt.is_some();
        let theme_col = tcols[tab.index()];

        let top5_bg = if is_pinned {
            pal.bg_snapshot
        } else {
            pal.subcard_bg
        };
        let top5_bd = if is_pinned {
            pal.border_snapshot
        } else {
            pal.subcard_border
        };
        draw_round_rect(
            hdc,
            rc.left as f32 + 0.5,
            rc.top as f32 + 0.5,
            (rc.right - rc.left) as f32 - 1.0,
            (rc.bottom - rc.top) as f32 - 1.0,
            scale_dpi(10, d) as f32,
            Some(colorref_to_argb(0xFF, top5_bg)),
            Some((colorref_to_argb(0xFF, top5_bd), 1.0)),
        );

        let pad_x = scale_dpi(12, d);
        let pad_y = scale_dpi(7, d);
        let hdr_h = scale_dpi(19, d);

        let inner_w = (rc.right - rc.left - pad_x * 2).max(200);
        let col_gap = scale_dpi(6, d);
        let (w_cpu, w_mem, w_disk, w_gpu) = if inner_w >= scale_dpi(460, d) {
            (
                scale_dpi(54, d),
                scale_dpi(68, d),
                scale_dpi(68, d),
                scale_dpi(56, d),
            )
        } else {
            (
                scale_dpi(46, d),
                scale_dpi(58, d),
                scale_dpi(58, d),
                scale_dpi(48, d),
            )
        };
        let x_gpu_r = rc.right - pad_x;
        let x_gpu_l = x_gpu_r - w_gpu;
        let x_disk_r = x_gpu_l - col_gap;
        let x_disk_l = x_disk_r - w_disk;
        let x_mem_r = x_disk_l - col_gap;
        let x_mem_l = x_mem_r - w_mem;
        let x_cpu_r = x_mem_l - col_gap;
        let x_cpu_l = x_cpu_r - w_cpu;
        let name_right_lim = (x_cpu_l - scale_dpi(10, d)).max(rc.left + pad_x + scale_dpi(80, d));

        let hdr_title = if is_pinned {
            match tab {
                PerfDetailTab::Cpu => s.top5_hist_cpu,
                PerfDetailTab::Memory => s.top5_hist_mem,
                PerfDetailTab::Disk => s.top5_hist_disk,
                PerfDetailTab::Gpu => s.top5_hist_gpu,
            }
        } else {
            match tab {
                PerfDetailTab::Cpu => s.top5_live_cpu,
                PerfDetailTab::Memory => s.top5_live_mem,
                PerfDetailTab::Disk => s.top5_live_disk,
                PerfDetailTab::Gpu => s.top5_live_gpu,
            }
        };
        draw_line(
            hdc,
            ctx.font_l3,
            if is_pinned { pal.text_primary } else { pal.text_muted },
            hdr_title,
            RECT {
                left: rc.left + pad_x,
                top: rc.top + pad_y,
                right: name_right_lim,
                bottom: rc.top + pad_y + hdr_h,
            },
            DT_LEFT,
        );

        let col_defs: [(&str, i32, i32, PerfDetailTab); 4] = [
            (s.top5_col_cpu, x_cpu_l, x_cpu_r, PerfDetailTab::Cpu),
            (s.top5_col_mem, x_mem_l, x_mem_r, PerfDetailTab::Memory),
            (s.top5_col_disk, x_disk_l, x_disk_r, PerfDetailTab::Disk),
            (s.top5_col_gpu, x_gpu_l, x_gpu_r, PerfDetailTab::Gpu),
        ];
        for (lbl, cl, cr, ctab) in col_defs {
            let is_primary = ctab == tab;
            draw_line(
                hdc,
                ctx.font_l3,
                if is_primary { theme_col } else { pal.text_muted },
                lbl,
                RECT {
                    left: cl,
                    top: rc.top + pad_y,
                    right: cr,
                    bottom: rc.top + pad_y + hdr_h,
                },
                DT_RIGHT,
            );
        }

        let sep_y = rc.top + pad_y + hdr_h + scale_dpi(2, d);
        let old_p = SelectObject(hdc, ctx.grid_pen as *mut c_void);
        MoveToEx(hdc, rc.left + pad_x, sep_y, null_mut());
        LineTo(hdc, rc.right - pad_x, sep_y);
        SelectObject(hdc, old_p);

        let entries: Vec<ProcessMomentEntry> = if let Some(pp) = pinned_pt {
            pp.top_list_for_slot(tab.index()).iter().take(5).cloned().collect()
        } else {
            match tab {
                PerfDetailTab::Cpu => snapshot_top_cpu(procs, 5),
                PerfDetailTab::Memory => snapshot_top_mem(procs, 5),
                PerfDetailTab::Disk => snapshot_top_disk(procs, 5),
                PerfDetailTab::Gpu => snapshot_top_gpu(procs, 5),
            }
        };

        let list_top = sep_y + scale_dpi(3, d);
        let row_h = scale_dpi(18, d);
        let rank_w = scale_dpi(16, d);

        for (idx, e) in entries.iter().take(5).enumerate() {
            let ry = list_top + idx as i32 * row_h;
            if ry + row_h > rc.bottom - scale_dpi(2, d) {
                break;
            }
            let row_rc = RECT {
                left: rc.left + pad_x,
                top: ry,
                right: rc.right - pad_x,
                bottom: ry + row_h,
            };
            self.detail_top5_rows.push((row_rc, e.pid, e.name.clone()));

            draw_line(
                hdc,
                ctx.font_l2,
                pal.text_muted,
                &format!("{}", idx + 1),
                RECT {
                    left: row_rc.left,
                    top: ry,
                    right: row_rc.left + rank_w,
                    bottom: ry + row_h,
                },
                DT_LEFT,
            );

            let name_l = row_rc.left + rank_w + scale_dpi(2, d);
            let pid_str = format!(" ({})", e.pid);
            let name_w = measure_text_width(hdc, ctx.font_l2, &e.name);
            let pid_w = measure_text_width(hdc, ctx.font_l3, &pid_str);
            let avail_name_w = (name_right_lim - name_l).max(40);
            if name_w + pid_w + scale_dpi(4, d) <= avail_name_w {
                draw_line(
                    hdc,
                    ctx.font_l2,
                    pal.text_primary,
                    &e.name,
                    RECT {
                        left: name_l,
                        top: ry,
                        right: name_l + name_w + scale_dpi(2, d),
                        bottom: ry + row_h,
                    },
                    DT_LEFT,
                );
                draw_line(
                    hdc,
                    ctx.font_l3,
                    pal.text_faint,
                    &pid_str,
                    RECT {
                        left: name_l + name_w + scale_dpi(2, d),
                        top: ry,
                        right: name_right_lim,
                        bottom: ry + row_h,
                    },
                    DT_LEFT,
                );
            } else {
                draw_line(
                    hdc,
                    ctx.font_l2,
                    pal.text_primary,
                    &e.name,
                    RECT {
                        left: name_l,
                        top: ry,
                        right: name_right_lim,
                        bottom: ry + row_h,
                    },
                    DT_LEFT,
                );
            }

            let vals = [
                (e.fmt_cpu_col(), x_cpu_l, x_cpu_r, PerfDetailTab::Cpu, e.cpu_pct < 0.05),
                (e.fmt_mem_col(), x_mem_l, x_mem_r, PerfDetailTab::Memory, false),
                (e.fmt_disk_col(), x_disk_l, x_disk_r, PerfDetailTab::Disk, e.disk_kbps < 1.0),
                (
                    e.fmt_gpu_col(),
                    x_gpu_l,
                    x_gpu_r,
                    PerfDetailTab::Gpu,
                    e.gpu_pct < 0.1 && e.gpu_vram_mb < 1.0,
                ),
            ];
            for (txt, cl, cr, ctab, is_zero) in vals {
                let is_primary = ctab == tab;
                let col = if is_primary {
                    if is_zero { pal.text_faint } else { theme_col }
                } else if is_zero {
                    pal.text_faint
                } else {
                    pal.text_num
                };
                draw_line(
                    hdc,
                    ctx.font_l2,
                    col,
                    &txt,
                    RECT {
                        left: cl,
                        top: ry,
                        right: cr,
                        bottom: ry + row_h,
                    },
                    DT_RIGHT,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn paint_pawnio_pills(
        &mut self,
        hdc: HDC,
        right_edge: i32,
        min_left: i32,
        top: i32,
        bottom: i32,
        pstatus: PawnIoStatus,
        ctx: &PerfPaintCtx,
    ) -> i32 {
        let pal = ctx.theme.palette();
        let s = ctx.lang.strings();
        let d = ctx.dpi;
        let dir_txt = s.pawnio_open_dir;
        let setup_txt = if pstatus == PawnIoStatus::ModuleMissing {
            s.pawnio_missing_bin
        } else {
            s.pawnio_cfg_temp
        };
        let btn_gap = scale_dpi(5, d);
        let dir_w = measure_text_width(hdc, ctx.font_l3, dir_txt) + scale_dpi(14, d);
        let setup_w = measure_text_width(hdc, ctx.font_l3, setup_txt) + scale_dpi(14, d);

        let setup_rc = RECT {
            left: (right_edge - setup_w).max(min_left),
            top,
            right: right_edge,
            bottom,
        };
        let dir_rc = RECT {
            left: (setup_rc.left - btn_gap - dir_w).max(min_left),
            top,
            right: setup_rc.left - btn_gap,
            bottom,
        };

        let mut leftmost = setup_rc.left;
        let dir_highlight = pstatus == PawnIoStatus::ModuleMissing;
        let (dir_bg, dir_bd, dir_fg) = if dir_highlight {
            (pal.link_pill_bg, pal.link_pill_bd, pal.blue)
        } else {
            (pal.neutral_pill_bg, pal.neutral_pill_bd, pal.text_desc)
        };
        if dir_rc.right - dir_rc.left >= scale_dpi(42, d) {
            draw_round_rect(
                hdc,
                dir_rc.left as f32 + 0.5,
                dir_rc.top as f32 + 0.5,
                (dir_rc.right - dir_rc.left) as f32 - 1.0,
                (dir_rc.bottom - dir_rc.top) as f32 - 1.0,
                scale_dpi(6, d) as f32,
                Some(colorref_to_argb(0xFF, dir_bg)),
                Some((colorref_to_argb(0xFF, dir_bd), 1.0)),
            );
            draw_line(hdc, ctx.font_l3, dir_fg, dir_txt, dir_rc, DT_CENTER);
            self.pawnio_dir_btn_local = Some(dir_rc);
            leftmost = dir_rc.left;
        }

        draw_round_rect(
            hdc,
            setup_rc.left as f32 + 0.5,
            setup_rc.top as f32 + 0.5,
            (setup_rc.right - setup_rc.left) as f32 - 1.0,
            (setup_rc.bottom - setup_rc.top) as f32 - 1.0,
            scale_dpi(6, d) as f32,
            Some(colorref_to_argb(0xFF, pal.link_pill_bg)),
            Some((colorref_to_argb(0xFF, pal.link_pill_bd), 1.0)),
        );
        draw_line(hdc, ctx.font_l3, pal.blue, setup_txt, setup_rc, DT_CENTER);
        self.pawnio_btn_local = Some(setup_rc);
        leftmost
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn paint_overview_card_base(
        &mut self,
        hdc: HDC,
        card_idx: usize,
        rc: RECT,
        ctx: &PerfPaintCtx,
        title: &str,
        headline: &str,
        kpi_chips: &[KpiChip],
        subtitle: &str,
        pawnio_prompt: Option<PawnIoStatus>,
        series: &[f64],
        max_y: f64,
        max_y_label: &str,
        mid_y_label: &str,
        theme_col: u32,
        load_level: LoadLevel,
        top3: &[(u32, String, String)],
        commit_ratio: Option<f64>,
        pinned_sample_idx: Option<usize>,
        history: &VecDeque<PerfHistoryPoint>,
    ) {
        let pal = ctx.theme.palette();
        let d = ctx.dpi;
        let rad = scale_dpi(12, d) as f32;
        let is_card_pinned = pinned_sample_idx.is_some();
        let (surf_bg, surf_bd, headline_col, _) =
            load_level_surface(load_level, theme_col, pal, ctx.lang);
        let (bd_col, bd_w) = if is_card_pinned {
            (theme_col, 1.4)
        } else {
            (surf_bd, 1.0)
        };
        draw_elevated_card(
            hdc,
            rc.left as f32 + 0.5,
            rc.top as f32 + 0.5,
            (rc.right - rc.left) as f32 - 1.0,
            (rc.bottom - rc.top) as f32 - 1.0,
            rad,
            colorref_to_argb(0xFF, surf_bg),
            Some((colorref_to_argb(0xFF, bd_col), bd_w)),
            pal.is_dark,
        );

        let px = scale_dpi(16, d);
        let py = scale_dpi(12, d);

        let chip_h = scale_dpi(20, d);
        let chip_gap = scale_dpi(4, d);
        let chip_pad_x = scale_dpi(10, d);
        let chip_y = rc.top + py + scale_dpi(1, d);
        let mut right_cursor = rc.right - px;

        for chip in kpi_chips.iter().rev() {
            let tw = measure_text_width(hdc, ctx.font_l3, &chip.text) + chip_pad_x;
            let cl = right_cursor - tw;
            if cl > rc.left + px + scale_dpi(88, d) {
                let chip_rc = RECT {
                    left: cl,
                    top: chip_y,
                    right: right_cursor,
                    bottom: chip_y + chip_h,
                };
                draw_round_rect(
                    hdc,
                    chip_rc.left as f32 + 0.5,
                    chip_rc.top as f32 + 0.5,
                    (chip_rc.right - chip_rc.left) as f32 - 1.0,
                    (chip_rc.bottom - chip_rc.top) as f32 - 1.0,
                    scale_dpi(6, d) as f32,
                    Some(colorref_to_argb(0xFF, chip.bg)),
                    Some((colorref_to_argb(0xFF, chip.border), 1.0)),
                );
                draw_line(hdc, ctx.font_l3, chip.text_col, &chip.text, chip_rc, DT_CENTER);
                right_cursor = cl - chip_gap;
            }
        }
        if !kpi_chips.is_empty() {
            right_cursor -= scale_dpi(3, d);
        }

        let headline_w = measure_text_width(hdc, ctx.font_l1, headline) + scale_dpi(4, d);
        let min_title_w = scale_dpi(48, d);
        let avail_for_hl = (right_cursor - (rc.left + px + min_title_w)).max(scale_dpi(48, d));
        let val_w = headline_w.min(avail_for_hl);
        let hl_left = right_cursor - val_w;

        draw_line(
            hdc,
            ctx.font_l2,
            pal.text_primary,
            title,
            RECT {
                left: rc.left + px,
                top: rc.top + py,
                right: (hl_left - scale_dpi(8, d)).max(rc.left + px + scale_dpi(36, d)),
                bottom: rc.top + py + scale_dpi(23, d),
            },
            DT_LEFT,
        );
        draw_line(
            hdc,
            ctx.font_l1,
            headline_col,
            headline,
            RECT {
                left: hl_left,
                top: rc.top + py - scale_dpi(2, d),
                right: right_cursor,
                bottom: rc.top + py + scale_dpi(25, d),
            },
            DT_RIGHT,
        );

        let sub_top = rc.top + py + scale_dpi(26, d);
        let sub_bot = sub_top + scale_dpi(19, d);
        self.overview_detail_rects[card_idx] = empty_rect();
        self.overview_detail_bgs[card_idx] = surf_bg;
        if let Some(pstatus) = pawnio_prompt {
            let leftmost = self.paint_pawnio_pills(
                hdc,
                rc.right - px,
                rc.left + px + scale_dpi(54, d),
                sub_top - scale_dpi(1, d),
                sub_bot + scale_dpi(1, d),
                pstatus,
                ctx,
            );
            draw_line(
                hdc,
                ctx.font_l2,
                pal.text_muted,
                subtitle,
                RECT {
                    left: rc.left + px,
                    top: sub_top,
                    right: (leftmost - scale_dpi(6, d)).max(rc.left + px + scale_dpi(40, d)),
                    bottom: sub_bot,
                },
                DT_LEFT,
            );
        } else if !is_card_pinned {
            let cue_txt = ctx.lang.strings().perf_detail_btn;
            let cue_w = measure_text_width(hdc, ctx.font_l2, cue_txt) + scale_dpi(4, d);
            let cue_rc = RECT {
                left: (rc.right - px - cue_w).max(rc.left + px + scale_dpi(60, d)),
                top: sub_top,
                right: rc.right - px,
                bottom: sub_bot,
            };
            self.overview_detail_rects[card_idx] = cue_rc;
            draw_line(
                hdc,
                ctx.font_l2,
                pal.text_muted,
                subtitle,
                RECT {
                    left: rc.left + px,
                    top: sub_top,
                    right: (cue_rc.left - scale_dpi(8, d)).max(rc.left + px + scale_dpi(40, d)),
                    bottom: sub_bot,
                },
                DT_LEFT,
            );
            draw_line(hdc, ctx.font_l2, pal.text_muted, cue_txt, cue_rc, DT_RIGHT);
        } else {
            draw_line(
                hdc,
                ctx.font_l2,
                pal.text_muted,
                subtitle,
                RECT {
                    left: rc.left + px,
                    top: sub_top,
                    right: rc.right - px,
                    bottom: sub_bot,
                },
                DT_LEFT,
            );
        }

        let top3_row_h = scale_dpi(18, d);
        let gpu_hdr_h = if card_idx == 3 && !is_card_pinned {
            scale_dpi(15, d)
        } else {
            0
        };
        let pinned_snap_h = scale_dpi(102, d);
        let bottom_block_h = if is_card_pinned {
            pinned_snap_h
        } else {
            let commit_h = if commit_ratio.is_some() {
                scale_dpi(11, d)
            } else {
                0
            };
            top3_row_h * 3 + scale_dpi(4, d) + commit_h + gpu_hdr_h
        };

        let chart_top = rc.top + py + scale_dpi(47, d);
        let chart_bottom = (rc.bottom - py - bottom_block_h - scale_dpi(6, d))
            .max(chart_top + scale_dpi(44, d));
        let chart_rc = RECT {
            left: rc.left + px,
            top: chart_top,
            right: rc.right - px,
            bottom: chart_bottom,
        };

        self.paint_area_chart_base(
            hdc,
            card_idx,
            chart_rc,
            ctx,
            series,
            max_y,
            max_y_label,
            mid_y_label,
            theme_col,
            pinned_sample_idx,
            history,
            false,
        );

        if let Some(pidx) = pinned_sample_idx {
            if let Some(sample) = history.get(pidx) {
                let snap_rc = RECT {
                    left: rc.left + scale_dpi(12, d),
                    top: chart_rc.bottom + scale_dpi(6, d),
                    right: rc.right - scale_dpi(12, d),
                    bottom: rc.bottom - scale_dpi(10, d),
                };
                self.paint_overview_pinned_snapshot_card(
                    hdc, card_idx, snap_rc, ctx, sample, theme_col,
                );
                return;
            }
        }

        let mut list_top = chart_rc.bottom + scale_dpi(7, d);
        if card_idx == 3 {
            let hdr_h = scale_dpi(15, d);
            draw_line(
                hdc,
                ctx.font_l3,
                pal.text_muted,
                ctx.lang.strings().perf_top3_vram,
                RECT {
                    left: rc.left + px,
                    top: list_top - scale_dpi(1, d),
                    right: rc.right - px,
                    bottom: list_top + hdr_h - scale_dpi(1, d),
                },
                DT_LEFT,
            );
            list_top += hdr_h;
        }
        if let Some(ratio) = commit_ratio {
            draw_mini_bar_aa(
                hdc,
                RECT {
                    left: rc.left + px,
                    top: list_top,
                    right: rc.right - px,
                    bottom: list_top + scale_dpi(5, d),
                },
                ratio,
                headline_col,
                pal,
            );
            list_top += scale_dpi(11, d);
        }

        let vw = scale_dpi(106, d);
        for (idx, (_, name, val)) in top3.iter().enumerate() {
            let ry = list_top + idx as i32 * top3_row_h;
            if ry + top3_row_h > rc.bottom - scale_dpi(4, d) {
                break;
            }
            draw_line(
                hdc,
                ctx.font_l2,
                pal.text_desc,
                &format!("Top{}  {}", idx + 1, name),
                RECT {
                    left: rc.left + px,
                    top: ry,
                    right: (rc.right - px - vw).max(rc.left + px + scale_dpi(60, d)),
                    bottom: ry + top3_row_h,
                },
                DT_LEFT,
            );
            draw_line(
                hdc,
                ctx.font_l2,
                pal.text_primary,
                val,
                RECT {
                    left: rc.right - px - vw,
                    top: ry,
                    right: rc.right - px,
                    bottom: ry + top3_row_h,
                },
                DT_RIGHT,
            );
        }
    }

    /// 总览卡片钉住时的简洁“锁定快照卡”（无重复恢复按钮；突出分主次颜色的 Top 3 明细与 [完整详情 ›]）
    unsafe fn paint_overview_pinned_snapshot_card(
        &mut self,
        hdc: HDC,
        card_idx: usize,
        rc: RECT,
        ctx: &PerfPaintCtx,
        sample: &PerfHistoryPoint,
        theme_col: u32,
    ) {
        let pal = ctx.theme.palette();
        let s = ctx.lang.strings();
        let d = ctx.dpi;
        self.pinned_card_rect_local = Some(rc);

        draw_elevated_card(
            hdc,
            rc.left as f32 + 0.5,
            rc.top as f32 + 0.5,
            (rc.right - rc.left) as f32 - 1.0,
            (rc.bottom - rc.top) as f32 - 1.0,
            scale_dpi(9, d) as f32,
            colorref_to_argb(0xFF, pal.pin_snap_bg),
            Some((colorref_to_argb(0xFF, pal.pin_border), 1.0)),
            pal.is_dark,
        );

        let px = scale_dpi(10, d);
        let py = scale_dpi(6, d);
        let btn_h = scale_dpi(19, d);

        let detail_txt = match ctx.lang {
            Lang::ZhCn => "完整详情 ›",
            Lang::EnUs => s.perf_detail_btn,
        };
        let detail_w = measure_text_width(hdc, ctx.font_l3, detail_txt) + scale_dpi(14, d);
        let detail_rc = RECT {
            left: (rc.right - px - detail_w).max(rc.left + px + scale_dpi(90, d)),
            top: rc.top + py,
            right: rc.right - px,
            bottom: rc.top + py + btn_h,
        };
        draw_round_rect(
            hdc,
            detail_rc.left as f32 + 0.5,
            detail_rc.top as f32 + 0.5,
            (detail_rc.right - detail_rc.left) as f32 - 1.0,
            (detail_rc.bottom - detail_rc.top) as f32 - 1.0,
            scale_dpi(6, d) as f32,
            Some(colorref_to_argb(0xFF, pal.link_pill_bg)),
            Some((colorref_to_argb(0xFF, pal.link_pill_bd), 1.0)),
        );
        draw_line(hdc, ctx.font_l3, pal.blue, detail_txt, detail_rc, DT_CENTER);
        self.pinned_detail_btn_local = Some((detail_rc, PerfDetailTab::from_index(card_idx)));

        let hdr_right = (detail_rc.left - scale_dpi(6, d)).max(rc.left + px + scale_dpi(60, d));
        draw_line(
            hdc,
            ctx.font_l3,
            pal.text_primary,
            &sample.summary_metric_line(card_idx, ctx.lang),
            RECT {
                left: rc.left + px,
                top: rc.top + py,
                right: hdr_right,
                bottom: rc.top + py + btn_h,
            },
            DT_LEFT,
        );

        let sep_y = rc.top + py + btn_h + scale_dpi(4, d);
        let old_p = SelectObject(hdc, ctx.grid_pen as *mut c_void);
        MoveToEx(hdc, rc.left + px, sep_y, null_mut());
        LineTo(hdc, rc.right - px, sep_y);
        SelectObject(hdc, old_p);

        let row_h = scale_dpi(18, d);
        let col2_w = scale_dpi(66, d);
        let col1_w = scale_dpi(66, d);
        let col_gap = scale_dpi(6, d);
        let list_y = sep_y + scale_dpi(4, d);
        for (i, e) in sample.top_list_for_slot(card_idx).iter().take(3).enumerate() {
            let ry = list_y + i as i32 * row_h;
            if ry + row_h > rc.bottom - scale_dpi(2, d) {
                break;
            }
            let (primary_s, aux_s) = e.overview_pair(card_idx);
            let c2_r = rc.right - px;
            let c2_l = c2_r - col2_w;
            let c1_r = c2_l - col_gap;
            let c1_l = c1_r - col1_w;

            draw_line(
                hdc,
                ctx.font_l2,
                pal.text_primary,
                &format!("{}  {}", i + 1, e.name),
                RECT {
                    left: rc.left + px,
                    top: ry,
                    right: (c1_l - scale_dpi(6, d)).max(rc.left + px + scale_dpi(60, d)),
                    bottom: ry + row_h,
                },
                DT_LEFT,
            );
            draw_line(
                hdc,
                ctx.font_l2,
                theme_col,
                &primary_s,
                RECT {
                    left: c1_l,
                    top: ry,
                    right: c1_r,
                    bottom: ry + row_h,
                },
                DT_RIGHT,
            );
            draw_line(
                hdc,
                ctx.font_l2,
                pal.text_num,
                &aux_s,
                RECT {
                    left: c2_l,
                    top: ry,
                    right: c2_r,
                    bottom: ry + row_h,
                },
                DT_RIGHT,
            );
        }
    }

    /// 高精度图表区：4 等分虚线网格 + 1 分钟竖向时间线 + 真实历史峰值标记 + 右端实时亮点 + 极简钉住胶囊
    #[allow(clippy::too_many_arguments)]
    unsafe fn paint_area_chart_base(
        &mut self,
        hdc: HDC,
        slot: usize,
        rc: RECT,
        ctx: &PerfPaintCtx,
        series: &[f64],
        max_y: f64,
        max_y_label: &str,
        mid_y_label: &str,
        theme_col: u32,
        pinned_sample_idx: Option<usize>,
        history: &VecDeque<PerfHistoryPoint>,
        is_detail_big: bool,
    ) {
        let pal = ctx.theme.palette();
        let d = ctx.dpi;
        draw_round_rect(
            hdc,
            rc.left as f32 + 0.5,
            rc.top as f32 + 0.5,
            (rc.right - rc.left) as f32 - 1.0,
            (rc.bottom - rc.top) as f32 - 1.0,
            scale_dpi(8, d) as f32,
            Some(colorref_to_argb(0xFF, pal.chart_bg)),
            Some((colorref_to_argb(0xFF, pal.chart_border), 1.0)),
        );

        let il = rc.left + 2;
        let ir = rc.right - 2;
        let it = rc.top + 3;
        let ib = rc.bottom - 2;
        let gw = (ir - il).max(1) as f32;
        let gh = (ib - it).max(1) as f32;

        // 1. 4 等分横向虚线刻度（25% / 50% / 75%）+ 5 等分竖向 1 分钟时间参考虚线
        for pct in [25, 50, 75] {
            let gy = ib as f32 - (gh * pct as f32) / 100.0;
            draw_line_cached(hdc, il as f32, gy, ir as f32, gy, &self.gp_grid_h_pen);
        }
        for frac in [0.2f32, 0.4, 0.6, 0.8] {
            let gx = il as f32 + gw * frac;
            draw_line_cached(hdc, gx, it as f32, gx, ib as f32, &self.gp_grid_v_pen);
        }

        self.chart_rects[slot] = rc;
        self.chart_inner[slot] = RECT {
            left: il,
            top: it,
            right: ir,
            bottom: ib,
        };

        let pts = &mut self.curve_pts[slot];
        pts.clear();

        let count = series.len();
        let start_slot = HISTORY_CAP.saturating_sub(count);
        let mut peak_info: Option<(usize, f64)> = None;

        if count >= 2 && max_y > 0.0 {
            pts.reserve(count);
            for (i, &v) in series.iter().enumerate() {
                let s = start_slot + i;
                let x = il as f32 + (s as f32 / (HISTORY_CAP - 1) as f32) * gw;
                let norm = (v / max_y).clamp(0.0, 1.0) as f32;
                let y = ib as f32 - norm * gh;
                pts.push(GpPointF { x, y });
                if peak_info.map(|(_, pv)| v > pv).unwrap_or(true) {
                    peak_info = Some((i, v));
                }
            }

            let clip = GpRectF {
                x: il as f32,
                y: it as f32,
                width: gw,
                height: gh + 1.0,
            };
            draw_swift_area_chart(hdc, clip, pts, ib as f32, theme_col, 2.0);
        }

        // 2. 右侧清晰刻度标注（100% / 50% / 详情大图补 0%）
        let lbl_w = scale_dpi(64, d);
        let lbl_h = scale_dpi(13, d);
        draw_line(
            hdc,
            ctx.font_l3,
            pal.text_faint,
            max_y_label,
            RECT {
                left: rc.right - lbl_w - scale_dpi(6, d),
                top: rc.top + scale_dpi(2, d),
                right: rc.right - scale_dpi(6, d),
                bottom: rc.top + scale_dpi(2, d) + lbl_h,
            },
            DT_RIGHT,
        );
        if (rc.bottom - rc.top) >= scale_dpi(72, d) {
            let mid_y = (it + ib) / 2;
            draw_line(
                hdc,
                ctx.font_l3,
                pal.text_faint,
                mid_y_label,
                RECT {
                    left: rc.right - lbl_w - scale_dpi(6, d),
                    top: mid_y - lbl_h,
                    right: rc.right - scale_dpi(6, d),
                    bottom: mid_y,
                },
                DT_RIGHT,
            );
        }
        if is_detail_big && (rc.bottom - rc.top) >= scale_dpi(100, d) {
            draw_line(
                hdc,
                ctx.font_l3,
                pal.text_faint,
                if slot == 2 { "0" } else { "0%" },
                RECT {
                    left: rc.right - lbl_w - scale_dpi(6, d),
                    top: rc.bottom - lbl_h - scale_dpi(2, d),
                    right: rc.right - scale_dpi(6, d),
                    bottom: rc.bottom - scale_dpi(2, d),
                },
                DT_RIGHT,
            );
        }

        // 3. 100% 真实历史峰值标记
        if let Some((pk_idx, pk_val)) = peak_info {
            if pk_val >= 0.05 {
                if let Some(&pk_pt) = self.curve_pts[slot].get(pk_idx) {
                    draw_line_cached(
                        hdc,
                        il as f32,
                        pk_pt.y,
                        ir as f32,
                        pk_pt.y,
                        &self.gp_peak_pens[slot],
                    );
                    let pk_d = scale_dpi(5, d).max(5) as f32;
                    fill_circle_cached(
                        hdc,
                        pk_pt.x,
                        pk_pt.y,
                        pk_d,
                        &self.gp_dot_brushes[slot],
                        Some(&self.gp_peak_border),
                    );

                    let peak_word = match ctx.lang {
                        Lang::ZhCn => "峰值",
                        Lang::EnUs => "Peak",
                    };
                    let peak_txt = match slot {
                        2 => {
                            if pk_val >= 1.0 {
                                format!("{peak_word} {:.1} MB/s", pk_val)
                            } else {
                                format!("{peak_word} {:.0} KB/s", pk_val * 1024.0)
                            }
                        }
                        1 => format!("{peak_word} {:.0}%", pk_val),
                        _ => format!("{peak_word} {:.1}%", pk_val),
                    };
                    let pw = measure_text_width(hdc, ctx.font_l3, &peak_txt) + scale_dpi(12, d);
                    let ph = scale_dpi(16, d);
                    let prc = RECT {
                        left: rc.left + scale_dpi(6, d),
                        top: rc.top + scale_dpi(4, d),
                        right: (rc.left + scale_dpi(6, d) + pw).min(rc.right - lbl_w - scale_dpi(10, d)),
                        bottom: rc.top + scale_dpi(4, d) + ph,
                    };
                    if prc.right - prc.left >= scale_dpi(44, d) {
                        draw_round_rect(
                            hdc,
                            prc.left as f32 + 0.5,
                            prc.top as f32 + 0.5,
                            (prc.right - prc.left) as f32 - 1.0,
                            (prc.bottom - prc.top) as f32 - 1.0,
                            scale_dpi(8, d) as f32,
                            Some(pal.peak_label_bg_argb),
                            Some((colorref_to_argb(0x45, theme_col), 1.0)),
                        );
                        draw_line(hdc, ctx.font_l3, theme_col, &peak_txt, prc, DT_CENTER);
                    }
                }
            }
        }

        // 4. 曲线最右端当前实时时刻亮色小锚点
        if let Some(&last_pt) = self.curve_pts[slot].last() {
            let live_halo = scale_dpi(10, d) as f32;
            let live_dot = scale_dpi(5, d).max(5) as f32;
            fill_circle_cached(hdc, last_pt.x, last_pt.y, live_halo, &self.gp_pin_halos[slot], None);
            fill_circle_cached(
                hdc,
                last_pt.x,
                last_pt.y,
                live_dot,
                &self.gp_dot_brushes[slot],
                Some(&self.gp_peak_border),
            );
        }

        // 5. 钉住历史锚点
        if let Some(pidx) = pinned_sample_idx {
            if let (Some(&pt), Some(sample)) = (self.curve_pts[slot].get(pidx), history.get(pidx)) {
                draw_line_cached(hdc, pt.x, it as f32, pt.x, ib as f32, &self.gp_pin_lines[slot]);

                let halo_d = scale_dpi(14, d) as f32;
                let ring_d = scale_dpi(9, d) as f32;
                let core_d = scale_dpi(5, d).max(5) as f32;
                fill_circle_cached(hdc, pt.x, pt.y, halo_d, &self.gp_pin_halos[slot], None);
                fill_circle_cached(hdc, pt.x, pt.y, ring_d, &self.gp_white_brush, None);
                fill_circle_cached(hdc, pt.x, pt.y, core_d, &self.gp_dot_brushes[slot], None);

                let tag = format!("{} · {}", sample.hms, sample.compact_anchor_value(slot));
                let tw = measure_text_width(hdc, ctx.font_l3, &tag) + scale_dpi(12, d);
                let th = scale_dpi(17, d);
                let tx = (pt.x.round() as i32 - tw / 2).clamp(
                    rc.left + scale_dpi(4, d),
                    (rc.right - tw - scale_dpi(4, d)).max(rc.left + 4),
                );
                let ty = rc.top + scale_dpi(4, d);
                let tag_rc = RECT {
                    left: tx,
                    top: ty,
                    right: tx + tw,
                    bottom: ty + th,
                };
                draw_round_rect(
                    hdc,
                    tag_rc.left as f32 + 0.5,
                    tag_rc.top as f32 + 0.5,
                    (tag_rc.right - tag_rc.left) as f32 - 1.0,
                    (tag_rc.bottom - tag_rc.top) as f32 - 1.0,
                    scale_dpi(8, d) as f32,
                    Some(pal.tip_bg_argb),
                    Some((colorref_to_argb(0xB8, theme_col), 1.0)),
                );
                draw_line(hdc, ctx.font_l3, theme_col, &tag, tag_rc, DT_CENTER);
            }
        }
    }

    /// 极轻量顶层抗锯齿曲线悬停叠加（3 行无截断动态气泡，含功耗 W 读数）
    unsafe fn paint_hover_overlay_single_chart(
        &mut self,
        target_hdc: HDC,
        area: RECT,
        card_idx: usize,
        sample_idx: usize,
        ctx: &PerfPaintCtx,
        sample: &PerfHistoryPoint,
    ) {
        let rc = self.chart_rects[card_idx];
        let inner = self.chart_inner[card_idx];
        let cw = rc.right - rc.left;
        let ch = rc.bottom - rc.top;
        if cw <= 8 || ch <= 8 {
            return;
        }
        if !self.ensure_overlay_surface(target_hdc, cw, ch) {
            return;
        }

        let hdc = self.ov_dc;
        BitBlt(hdc, 0, 0, cw, ch, self.base_dc, rc.left, rc.top, SRCCOPY);

        let pt_base = self.curve_pts[card_idx][sample_idx];
        let px = pt_base.x - rc.left as f32;
        let py = pt_base.y - rc.top as f32;
        let it = (inner.top - rc.top) as f32;
        let ib = (inner.bottom - rc.top) as f32;
        let pal = ctx.theme.palette();
        let s = ctx.lang.strings();
        let tcols = card_theme_cols(pal);
        let d = ctx.dpi;
        let theme_col = tcols[card_idx];

        draw_line_cached(hdc, px, it, px, ib, &self.gp_dash_pen);

        let dot_d = scale_dpi(8, d) as f32;
        fill_circle_cached(
            hdc,
            px,
            py,
            dot_d,
            &self.gp_dot_brushes[card_idx],
            Some(&self.gp_dot_border),
        );

        let time_line = sample.hms.as_str();
        let metric_line = sample.summary_metric_line(card_idx, ctx.lang);
        let busy_line = match card_idx {
            0 => format!("{}: {} ({:.1}%)", s.hover_busiest, sample.top_cpu.0, sample.top_cpu.1),
            1 => format!("{}: {} ({:.0} MB)", s.hover_largest, sample.top_mem.0, sample.top_mem.1),
            2 => format!(
                "{}: {} ({})",
                s.hover_busiest,
                sample.top_disk.0,
                format_disk_rate(sample.top_disk.1)
            ),
            _ => format!("{}: {}", s.hover_busiest, sample.top_gpu),
        };

        let w_time = measure_tooltip_line_w(hdc, ctx.font_l3, time_line);
        let w_metric = measure_tooltip_line_w(hdc, ctx.font_l3, &metric_line);
        let w_busy = measure_tooltip_line_w(hdc, ctx.font_l3, &busy_line);

        let pad_x_total = scale_dpi(24, d);
        let pad_x = pad_x_total / 2;
        let pad_y = scale_dpi(7, d);
        let line_gap = scale_dpi(2, d);
        let max_tip_w = (cw - scale_dpi(10, d)).max(scale_dpi(120, d));
        let desired_w = w_time.max(w_metric).max(w_busy) + pad_x_total;
        let tip_w = desired_w.clamp(scale_dpi(128, d).min(max_tip_w), max_tip_w);
        let content_w = (tip_w - pad_x_total).max(40);

        let h_time = measure_wrapped_height(hdc, ctx.font_l3, time_line, content_w)
            .max(scale_dpi(13, d));
        let h_metric = measure_wrapped_height(hdc, ctx.font_l3, &metric_line, content_w)
            .max(scale_dpi(15, d));
        let h_busy =
            measure_wrapped_height(hdc, ctx.font_l3, &busy_line, content_w).max(scale_dpi(14, d));
        let tip_h = (pad_y * 2 + h_time + line_gap + h_metric + line_gap + h_busy)
            .min((ch - scale_dpi(6, d)).max(scale_dpi(40, d)));

        let offset = scale_dpi(10, d);
        let px_i = px.round() as i32;
        let tip_x = if px_i + offset + tip_w <= cw - 4 {
            px_i + offset
        } else if px_i - offset - tip_w >= 4 {
            px_i - offset - tip_w
        } else {
            (cw - tip_w - 4).max(4)
        };
        let tip_y = scale_dpi(24, d).min((ch - tip_h - 4).max(2));
        let tip_rc = RECT {
            left: tip_x,
            top: tip_y,
            right: tip_x + tip_w,
            bottom: tip_y + tip_h,
        };

        draw_round_rect_cached(
            hdc,
            tip_rc.left as f32 + 0.5,
            tip_rc.top as f32 + 0.5,
            (tip_rc.right - tip_rc.left) as f32 - 1.0,
            (tip_rc.bottom - tip_rc.top) as f32 - 1.0,
            scale_dpi(9, d) as f32,
            Some(&self.gp_tip_bg),
            Some(&self.gp_tip_border),
        );

        let old_bk = SetBkMode(hdc, TRANSPARENT as i32);
        let mut cy = tip_rc.top + pad_y;
        let bottom_limit = tip_rc.bottom - scale_dpi(3, d);

        draw_wrapped_line(
            hdc,
            ctx.font_l3,
            pal.text_muted,
            time_line,
            RECT {
                left: tip_rc.left + pad_x,
                top: cy,
                right: tip_rc.right - pad_x,
                bottom: (cy + h_time).min(bottom_limit),
            },
        );
        cy += h_time + line_gap;

        if cy < bottom_limit {
            draw_wrapped_line(
                hdc,
                ctx.font_l3,
                theme_col,
                &metric_line,
                RECT {
                    left: tip_rc.left + pad_x,
                    top: cy,
                    right: tip_rc.right - pad_x,
                    bottom: (cy + h_metric).min(bottom_limit),
                },
            );
            cy += h_metric + line_gap;
        }

        if cy < bottom_limit {
            draw_wrapped_line(
                hdc,
                ctx.font_l3,
                pal.text_primary,
                &busy_line,
                RECT {
                    left: tip_rc.left + pad_x,
                    top: cy,
                    right: tip_rc.right - pad_x,
                    bottom: bottom_limit,
                },
            );
        }
        SetBkMode(hdc, old_bk);

        BitBlt(
            target_hdc,
            area.left + rc.left,
            area.top + rc.top,
            cw,
            ch,
            hdc,
            0,
            0,
            SRCCOPY,
        );
    }

    /// 逻辑核心网格悬停高亮
    unsafe fn paint_hover_overlay_core_cell(
        &mut self,
        target_hdc: HDC,
        area: RECT,
        core_idx: usize,
        ctx: &PerfPaintCtx,
    ) {
        let rc = self.core_grid_rect;
        let cw = rc.right - rc.left;
        let ch = rc.bottom - rc.top;
        if cw <= 8 || ch <= 8 || core_idx >= self.core_cell_rects.len() {
            return;
        }
        if !self.ensure_overlay_surface(target_hdc, cw, ch) {
            return;
        }

        let hdc = self.ov_dc;
        BitBlt(hdc, 0, 0, cw, ch, self.base_dc, rc.left, rc.top, SRCCOPY);

        let pal = ctx.theme.palette();
        let d = ctx.dpi;
        let cell = offset_rect(self.core_cell_rects[core_idx], -rc.left, -rc.top);
        draw_round_rect_cached(
            hdc,
            cell.left as f32 + 0.8,
            cell.top as f32 + 0.8,
            (cell.right - cell.left) as f32 - 1.6,
            (cell.bottom - cell.top) as f32 - 1.6,
            scale_dpi(6, d) as f32,
            None,
            Some(&self.gp_core_hover_pen),
        );

        let pct = self.core_latest_pcts.get(core_idx).copied().unwrap_or(0.0);
        let badge = match ctx.lang {
            Lang::ZhCn => format!("逻辑核心 #{core_idx} · {pct:.1}%"),
            Lang::EnUs => format!("Core #{core_idx} · {pct:.1}%"),
        };
        let bw = measure_tooltip_line_w(hdc, ctx.font_l3, &badge) + scale_dpi(18, d);
        let bh = scale_dpi(22, d);
        let bx = (cell.left + (cell.right - cell.left - bw) / 2).clamp(4, (cw - bw - 4).max(4));
        let by = if cell.top >= bh + 6 {
            cell.top - bh - 4
        } else {
            (cell.bottom + 4).min((ch - bh - 4).max(4))
        };
        let brc = RECT {
            left: bx,
            top: by,
            right: bx + bw,
            bottom: by + bh,
        };
        draw_round_rect_cached(
            hdc,
            brc.left as f32 + 0.5,
            brc.top as f32 + 0.5,
            (brc.right - brc.left) as f32 - 1.0,
            (brc.bottom - brc.top) as f32 - 1.0,
            scale_dpi(7, d) as f32,
            Some(&self.gp_tip_bg),
            Some(&self.gp_tip_border),
        );
        let old_bk = SetBkMode(hdc, TRANSPARENT as i32);
        draw_line(hdc, ctx.font_l3, pal.cpu_line, &badge, brc, DT_CENTER);
        SetBkMode(hdc, old_bk);

        BitBlt(
            target_hdc,
            area.left + rc.left,
            area.top + rc.top,
            cw,
            ch,
            hdc,
            0,
            0,
            SRCCOPY,
        );
    }
}

impl Drop for PerfPageRenderer {
    fn drop(&mut self) {
        unsafe {
            self.free_base_surface();
            self.free_overlay_surface();
        }
    }
}

// ============================================================================
// 辅助排版、双微灰内嵌子卡与 Top-N 历史快照聚合函数
// ============================================================================

fn load_status_chip(
    level: LoadLevel,
    is_overheat: bool,
    pal: &ThemePalette,
    lang: Lang,
) -> Option<KpiChip> {
    let s = lang.strings();
    match level {
        LoadLevel::Normal => None,
        LoadLevel::Elevated => Some(KpiChip {
            text: s.load_elevated.to_owned(),
            bg: pal.elev_badge_bg,
            border: pal.elev_badge_bd,
            text_col: pal.elev_accent,
        }),
        LoadLevel::Critical => Some(KpiChip {
            text: if is_overheat {
                s.load_overheat
            } else {
                s.load_critical
            }
            .to_owned(),
            bg: pal.crit_badge_bg,
            border: pal.crit_badge_bd,
            text_col: pal.crit_accent,
        }),
    }
}

fn choose_core_grid(n: usize) -> (usize, usize) {
    match n {
        0..=1 => (1, 1),
        2 => (2, 1),
        3..=4 => (2, 2),
        5..=6 => (3, 2),
        7..=8 => (4, 2),
        9 => (3, 3),
        10..=12 => (4, 3),
        13..=16 => (4, 4),
        17..=20 => (5, 4),
        21..=24 => (6, 4),
        25..=28 => (7, 4),
        29..=32 => (8, 4),
        _ => {
            let cols = (n as f64).sqrt().ceil() as usize;
            let rows = n.div_ceil(cols);
            (cols, rows)
        }
    }
}

unsafe fn paint_mini_sparkline(
    hdc: HDC,
    rc: RECT,
    series: &[f64],
    max_y: f64,
    theme_col: u32,
    draw_frame: bool,
    pal: &ThemePalette,
) {
    let w = (rc.right - rc.left) as f32;
    let h = (rc.bottom - rc.top) as f32;
    if w <= 6.0 || h <= 6.0 {
        return;
    }
    if draw_frame {
        draw_round_rect(
            hdc,
            rc.left as f32 + 0.5,
            rc.top as f32 + 0.5,
            w - 1.0,
            h - 1.0,
            4.0,
            Some(colorref_to_argb(0xFF, pal.chart_bg)),
            Some((colorref_to_argb(0xFF, pal.chart_border), 1.0)),
        );
    }
    let count = series.len();
    if count < 2 || max_y <= 0.0 {
        return;
    }
    let il = rc.left as f32 + 1.5;
    let it = rc.top as f32 + 2.0;
    let ib = rc.bottom as f32 - 1.5;
    let gw = (w - 3.0).max(1.0);
    let gh = (ib - it).max(1.0);
    let start_slot = HISTORY_CAP.saturating_sub(count);
    let mut pts: Vec<GpPointF> = Vec::with_capacity(count);
    for (i, &v) in series.iter().enumerate() {
        let s = start_slot + i;
        let x = il + (s as f32 / (HISTORY_CAP - 1) as f32) * gw;
        let norm = (v / max_y).clamp(0.0, 1.0) as f32;
        let y = ib - norm * gh;
        pts.push(GpPointF { x, y });
    }
    let clip = GpRectF {
        x: il,
        y: it,
        width: gw,
        height: gh + 1.0,
    };
    draw_swift_area_chart(hdc, clip, &pts, ib, theme_col, 1.4);
}

/// Level 3 双微灰内嵌圆角子卡（干净去重，不再在参数区插入重复“锁定时刻”行）
#[allow(clippy::too_many_arguments)]
unsafe fn paint_detail_specs(
    hdc: HDC,
    rc: RECT,
    tab: PerfDetailTab,
    ctx: &PerfPaintCtx,
    perf: &SystemPerfStats,
    history: &VecDeque<PerfHistoryPoint>,
    procs: &[ProcessInfo],
    pinned_pt: Option<&PerfHistoryPoint>,
) {
    let pal = ctx.theme.palette();
    let s = ctx.lang.strings();
    let d = ctx.dpi;
    let sub_gap = scale_dpi(10, d);
    let total_w = (rc.right - rc.left - sub_gap).max(120);
    let left_w = (total_w * 52) / 100;

    let left_card = RECT {
        left: rc.left,
        top: rc.top,
        right: rc.left + left_w,
        bottom: rc.bottom,
    };
    let right_card = RECT {
        left: left_card.right + sub_gap,
        top: rc.top,
        right: rc.right,
        bottom: rc.bottom,
    };

    let (l_bg, l_bd) = if pinned_pt.is_some() {
        (pal.bg_snapshot, pal.border_snapshot)
    } else {
        (pal.subcard_bg, pal.subcard_border)
    };
    let sub_rad = scale_dpi(10, d) as f32;
    draw_round_rect(
        hdc,
        left_card.left as f32 + 0.5,
        left_card.top as f32 + 0.5,
        (left_card.right - left_card.left) as f32 - 1.0,
        (left_card.bottom - left_card.top) as f32 - 1.0,
        sub_rad,
        Some(colorref_to_argb(0xFF, l_bg)),
        Some((colorref_to_argb(0xFF, l_bd), 1.0)),
    );
    draw_round_rect(
        hdc,
        right_card.left as f32 + 0.5,
        right_card.top as f32 + 0.5,
        (right_card.right - right_card.left) as f32 - 1.0,
        (right_card.bottom - right_card.top) as f32 - 1.0,
        sub_rad,
        Some(colorref_to_argb(0xFF, pal.subcard_bg)),
        Some((colorref_to_argb(0xFF, pal.subcard_border), 1.0)),
    );

    let pad_x = scale_dpi(12, d);
    let pad_y = scale_dpi(8, d);
    let left_box = RECT {
        left: left_card.left + pad_x,
        top: left_card.top + pad_y,
        right: left_card.right - pad_x,
        bottom: left_card.bottom - pad_y,
    };
    let right_box = RECT {
        left: right_card.left + pad_x,
        top: right_card.top + pad_y,
        right: right_card.right - pad_x,
        bottom: right_card.bottom - pad_y,
    };

    match tab {
        PerfDetailTab::Cpu => {
            let (util_v, freq_opt, temp_opt, power_opt) = if let Some(pp) = pinned_pt {
                (
                    pp.cpu_pct,
                    pp.cpu_freq_ghz.or(perf.cpu_base_ghz),
                    pp.cpu_temp_c,
                    pp.cpu_power_w,
                )
            } else {
                (
                    perf.cpu_percent,
                    perf.cpu_freq_ghz.or(perf.cpu_base_ghz),
                    perf.cpu_temp_c,
                    perf.cpu_power_w,
                )
            };
            let speed_s = freq_opt
                .map(|g| format!("{:.2} GHz", g))
                .unwrap_or_else(|| "--".to_owned());
            let (temp_s, temp_col) = match temp_opt {
                Some(t) => (format!("{:.0}°C", t), thermal_text_color(t, pal)),
                None => (s.spec_not_enabled.to_owned(), pal.text_muted),
            };
            let power_s = power_opt
                .map(|w| format!("{:.1} W", w))
                .unwrap_or_else(|| "--".to_owned());
            let is_snap = pinned_pt.is_some();
            let left_items: [(&str, String, u32); 6] = [
                (s.spec_util, format!("{:.1}%", util_v), pal.cpu_line),
                (if is_snap { s.spec_snap_speed } else { s.spec_speed }, speed_s, pal.text_primary),
                (if is_snap { s.spec_snap_temp } else { s.spec_pkg_temp }, temp_s, temp_col),
                (if is_snap { s.spec_snap_power } else { s.spec_pkg_power }, power_s, pal.power_pill_fg),
                (
                    s.spec_pth,
                    format!(
                        "{} / {} / {}",
                        perf.total_processes, perf.total_threads, perf.total_handles
                    ),
                    pal.text_primary,
                ),
                (
                    s.spec_uptime,
                    format_sys_uptime(perf.system_uptime_secs),
                    pal.text_primary,
                ),
            ];
            paint_kpi_grid_2col(hdc, left_box, &left_items, ctx);

            let base_s = perf
                .cpu_base_ghz
                .map(|g| format!("{:.2} GHz", g))
                .unwrap_or_else(|| "--".to_owned());
            let core_s = if perf.p_cores > 0 && perf.e_cores > 0 {
                format!("{} ({}P+{}E)", perf.physical_cores, perf.p_cores, perf.e_cores)
            } else {
                format!("{}", perf.physical_cores.max(1))
            };
            let right_rows: [(&str, String); 8] = [
                (s.spec_base_speed, base_s),
                (s.spec_sockets, format!("{}", perf.cpu_sockets.max(1))),
                (s.spec_cores, core_s),
                (s.spec_logical_cpus, format!("{}", perf.logical_cpus)),
                (
                    s.spec_virt,
                    if perf.virtualization_enabled {
                        s.spec_enabled.to_owned()
                    } else {
                        s.spec_disabled.to_owned()
                    },
                ),
                (s.spec_l1, format_cache_bytes(perf.cpu_l1_bytes)),
                (s.spec_l2, format_cache_bytes(perf.cpu_l2_bytes)),
                (s.spec_l3, format_cache_bytes(perf.cpu_l3_bytes)),
            ];
            paint_kv_rows(hdc, right_box, &right_rows, ctx);
        }
        PerfDetailTab::Memory => {
            let (used_gb, total_gb, pct) = if let Some(pp) = pinned_pt {
                (pp.mem_used_gb, pp.mem_total_gb, pp.mem_pct.round() as u32)
            } else {
                (
                    perf.mem_used_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
                    perf.mem_total_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
                    perf.mem_load_percent,
                )
            };
            let avail_gb = (total_gb - used_gb).max(0.0);
            let commit_u = perf.commit_used_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
            let commit_l = perf.commit_limit_bytes as f64 / (1024.0 * 1024.0 * 1024.0);

            let left_items: [(&str, String, u32); 4] = [
                (s.spec_in_use, format!("{:.1} GB ({}%)", used_gb, pct), pal.mem_line),
                (s.spec_avail, format!("{:.1} GB", avail_gb), pal.text_primary),
                (
                    s.spec_commit,
                    format!("{:.1} / {:.1} GB", commit_u, commit_l),
                    pal.text_primary,
                ),
                (s.spec_installed_ram, format!("{:.1} GB", total_gb), pal.text_primary),
            ];
            paint_kpi_grid_2col(hdc, left_box, &left_items, ctx);

            let right_rows: [(&str, String); 4] = [
                (s.spec_sys_cache, format_mem_bytes(perf.mem_cache_bytes)),
                (s.spec_paged_pool, format_mem_bytes(perf.mem_paged_pool_bytes)),
                (s.spec_nonpaged_pool, format_mem_bytes(perf.mem_non_paged_pool_bytes)),
                (s.spec_proc_threads, format!("{} / {}", perf.total_processes, perf.total_threads)),
            ];
            paint_kv_rows(hdc, right_box, &right_rows, ctx);
        }
        PerfDetailTab::Disk => {
            let peak_mb = history.iter().map(|h| h.disk_mb_s).fold(0.0f64, f64::max);
            let active_io = procs
                .iter()
                .filter(|p| p.pid > 4 && p.disk_bytes_per_sec >= 1024.0)
                .count();
            let rate_val = if let Some(pp) = pinned_pt {
                format_disk_rate(pp.disk_mb_s * 1024.0 * 1024.0)
            } else {
                format_disk_rate(perf.disk_total_bytes_per_sec)
            };
            let left_items: [(&str, String, u32); 2] = [
                (s.spec_rw_rate, rate_val, pal.disk_line),
                (s.spec_peak_5m, format!("{:.1} MB/s", peak_mb), pal.text_primary),
            ];
            paint_kpi_grid_2col(hdc, left_box, &left_items, ctx);

            let active_val = match ctx.lang {
                Lang::ZhCn => format!("{active_io} 个"),
                Lang::EnUs => format!("{active_io}"),
            };
            let right_rows: [(&str, String); 3] = [
                (s.spec_active_io, active_val),
                (s.spec_metric_scope, s.spec_metric_scope_val.to_owned()),
                (s.spec_hist_win, s.spec_hist_win_val.to_owned()),
            ];
            paint_kv_rows(hdc, right_box, &right_rows, ctx);
        }
        PerfDetailTab::Gpu => {
            let (util_s, temp_opt, power_opt, fan_opt, clk_opt, vram_u_gb) =
                if let Some(pp) = pinned_pt {
                    (
                        format!("{:.0}%", pp.gpu_pct),
                        pp.gpu_temp_c,
                        pp.gpu_power_w,
                        pp.gpu_fan_percent,
                        pp.gpu_clock_mhz,
                        pp.gpu_vram_used_gb,
                    )
                } else {
                    (
                        perf.gpu_util_percent
                            .map(|u| format!("{:.0}%", u))
                            .unwrap_or_else(|| "--".to_owned()),
                        perf.gpu_temp_c,
                        perf.gpu_power_w,
                        perf.gpu_fan_percent,
                        perf.gpu_clock_mhz,
                        perf.gpu_vram_used_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
                    )
                };
            let (temp_s, temp_col) = match temp_opt {
                Some(t) => (format!("{:.0}°C", t), thermal_text_color(t, pal)),
                None => ("--".to_owned(), pal.text_muted),
            };
            let power_s = power_opt
                .map(|w| format!("{:.1} W", w))
                .unwrap_or_else(|| "--".to_owned());
            let fan_s = fan_opt
                .map(|f| format!("{f}%"))
                .unwrap_or_else(|| "--".to_owned());

            let is_snap = pinned_pt.is_some();
            let left_items: [(&str, String, u32); 4] = [
                (s.spec_gpu_util, util_s, pal.gpu_line),
                (if is_snap { s.spec_snap_temp } else { s.spec_core_temp }, temp_s, temp_col),
                (if is_snap { s.spec_snap_power } else { s.spec_live_power }, power_s, pal.power_pill_fg),
                (s.spec_fan_speed, fan_s, pal.text_primary),
            ];
            paint_kpi_grid_2col(hdc, left_box, &left_items, ctx);

            let vram_t = perf.gpu_vram_total_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
            let vram_s = if vram_t > 0.05 {
                format!("{:.1} / {:.1} GB", vram_u_gb, vram_t)
            } else if vram_u_gb > 0.01 {
                format!("{:.1} GB", vram_u_gb)
            } else {
                "--".to_owned()
            };
            let clk_s = clk_opt
                .map(|c| format!("{c} MHz"))
                .unwrap_or_else(|| "--".to_owned());
            let mclk_s = perf
                .gpu_mem_clock_mhz
                .map(|c| format!("{c} MHz"))
                .unwrap_or_else(|| "--".to_owned());

            let right_rows: [(&str, String); 4] = [
                (s.spec_gpu_clk, clk_s),
                (s.spec_mem_clk, mclk_s),
                (s.spec_ded_vram, vram_s),
                (s.spec_adapter, perf.gpu_name.clone()),
            ];
            paint_kv_rows(hdc, right_box, &right_rows, ctx);
        }
    }
}

unsafe fn paint_kpi_grid_2col(
    hdc: HDC,
    rc: RECT,
    items: &[(&str, String, u32)],
    ctx: &PerfPaintCtx,
) {
    let pal = ctx.theme.palette();
    let d = ctx.dpi;
    let rows = items.len().div_ceil(2).max(1);
    let col_w = ((rc.right - rc.left) / 2).max(60);
    let row_h = ((rc.bottom - rc.top) / rows as i32).max(scale_dpi(34, d));
    let lbl_h = scale_dpi(14, d);

    for (i, (lbl, val, col)) in items.iter().enumerate() {
        let r = i / 2;
        let c = i % 2;
        let x = rc.left + c as i32 * col_w;
        let y = rc.top + r as i32 * row_h;
        let cell_r = (x + col_w - scale_dpi(8, d)).min(rc.right);
        draw_line(
            hdc,
            ctx.font_l3,
            pal.text_muted,
            lbl,
            RECT {
                left: x,
                top: y,
                right: cell_r,
                bottom: y + lbl_h,
            },
            DT_LEFT,
        );
        draw_line(
            hdc,
            ctx.font_l2,
            *col,
            val,
            RECT {
                left: x,
                top: y + lbl_h,
                right: cell_r,
                bottom: (y + row_h - scale_dpi(2, d)).min(rc.bottom),
            },
            DT_LEFT,
        );
    }
}

unsafe fn paint_kv_rows(hdc: HDC, rc: RECT, rows: &[(&str, String)], ctx: &PerfPaintCtx) {
    let pal = ctx.theme.palette();
    let d = ctx.dpi;
    let n = rows.len().max(1) as i32;
    let rh = ((rc.bottom - rc.top) / n).clamp(scale_dpi(15, d), scale_dpi(24, d));
    let key_w = scale_dpi(88, d).min((rc.right - rc.left) / 2);

    for (i, (k, v)) in rows.iter().enumerate() {
        let y = rc.top + i as i32 * rh;
        if y + rh > rc.bottom + 2 {
            break;
        }
        draw_line(
            hdc,
            ctx.font_l3,
            pal.text_muted,
            k,
            RECT {
                left: rc.left,
                top: y,
                right: rc.left + key_w,
                bottom: y + rh,
            },
            DT_LEFT,
        );
        draw_line(
            hdc,
            ctx.font_l3,
            pal.text_primary,
            v,
            RECT {
                left: rc.left + key_w + scale_dpi(4, d),
                top: y,
                right: rc.right,
                bottom: y + rh,
            },
            DT_RIGHT,
        );
    }
}

fn format_sys_uptime(secs: u64) -> String {
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3_600;
    let mins = (secs % 3_600) / 60;
    let s = secs % 60;
    format!("{days}:{hours:02}:{mins:02}:{s:02}")
}

fn format_cache_bytes(bytes: u64) -> String {
    if bytes == 0 {
        "--".to_owned()
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{} KB", bytes / 1024)
    }
}

fn format_mem_bytes(bytes: u64) -> String {
    if bytes == 0 {
        "--".to_owned()
    } else if bytes >= 1024 * 1024 * 1024 {
        format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else {
        format!("{:.0} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

unsafe fn draw_mini_bar_aa(
    hdc: HDC,
    rc: RECT,
    ratio: f64,
    fill_col: u32,
    pal: &ThemePalette,
) {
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
        Some(colorref_to_argb(0xFF, pal.border)),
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

unsafe fn draw_line(
    hdc: HDC,
    font: HFONT,
    color: u32,
    text: &str,
    mut rc: RECT,
    align: u32,
) {
    let old = SelectObject(hdc, font as *mut c_void);
    SetTextColor(hdc, color);
    let wide = to_wide(text);
    DrawTextW(
        hdc,
        wide.as_ptr(),
        (wide.len() - 1) as i32,
        &mut rc,
        DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX | align,
    );
    SelectObject(hdc, old);
}

unsafe fn measure_text_width(hdc: HDC, font: HFONT, text: &str) -> i32 {
    let old = SelectObject(hdc, font as *mut c_void);
    let wide = to_wide(text);
    let mut sz = SIZE { cx: 0, cy: 0 };
    GetTextExtentPoint32W(hdc, wide.as_ptr(), (wide.len() - 1) as i32, &mut sz);
    SelectObject(hdc, old);
    sz.cx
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

fn snapshot_top_cpu(procs: &[ProcessInfo], limit: usize) -> Vec<ProcessMomentEntry> {
    let mut v: Vec<&ProcessInfo> = procs.iter().filter(|p| p.pid != 0).collect();
    v.sort_by(|a, b| {
        b.cpu_percent
            .total_cmp(&a.cpu_percent)
            .then_with(|| b.working_set_bytes.cmp(&a.working_set_bytes))
    });
    v.into_iter()
        .take(limit)
        .map(ProcessMomentEntry::from_proc)
        .collect()
}

fn snapshot_top_mem(procs: &[ProcessInfo], limit: usize) -> Vec<ProcessMomentEntry> {
    let mut v: Vec<&ProcessInfo> = procs.iter().filter(|p| p.pid != 0).collect();
    v.sort_by(|a, b| b.working_set_bytes.cmp(&a.working_set_bytes));
    v.into_iter()
        .take(limit)
        .map(ProcessMomentEntry::from_proc)
        .collect()
}

fn snapshot_top_disk(procs: &[ProcessInfo], limit: usize) -> Vec<ProcessMomentEntry> {
    let mut v: Vec<&ProcessInfo> = procs.iter().filter(|p| p.pid != 0).collect();
    v.sort_by(|a, b| {
        b.disk_bytes_per_sec
            .total_cmp(&a.disk_bytes_per_sec)
            .then_with(|| b.working_set_bytes.cmp(&a.working_set_bytes))
    });
    v.into_iter()
        .take(limit)
        .map(ProcessMomentEntry::from_proc)
        .collect()
}

fn snapshot_top_gpu(procs: &[ProcessInfo], limit: usize) -> Vec<ProcessMomentEntry> {
    let any_real_util = procs.iter().any(|p| p.pid > 4 && p.gpu_percent >= 0.5);
    if any_real_util {
        let mut v: Vec<&ProcessInfo> = procs
            .iter()
            .filter(|p| p.pid > 4 && (p.gpu_percent > 0.0 || p.gpu_vram_bytes > 0))
            .collect();
        v.sort_by(|a, b| {
            b.gpu_percent
                .total_cmp(&a.gpu_percent)
                .then_with(|| b.gpu_vram_bytes.cmp(&a.gpu_vram_bytes))
        });
        return v
            .into_iter()
            .take(limit)
            .map(ProcessMomentEntry::from_proc)
            .collect();
    }

    let any_real_vram = procs.iter().any(|p| p.pid > 4 && p.gpu_vram_bytes > 0);
    if any_real_vram {
        let mut v: Vec<&ProcessInfo> = procs
            .iter()
            .filter(|p| p.pid > 4 && p.gpu_vram_bytes > 0)
            .collect();
        v.sort_by(|a, b| b.gpu_vram_bytes.cmp(&a.gpu_vram_bytes));
        return v
            .into_iter()
            .take(limit)
            .map(ProcessMomentEntry::from_proc)
            .collect();
    }

    let mut v: Vec<&ProcessInfo> = procs
        .iter()
        .filter(|p| {
            p.pid > 4
                && (p.command_line.to_ascii_lowercase().contains("gpu-process")
                    || p.name.eq_ignore_ascii_case("dwm.exe")
                    || p.has_visible_window)
        })
        .collect();
    v.sort_by(|a, b| b.working_set_bytes.cmp(&a.working_set_bytes));
    v.into_iter()
        .take(limit)
        .map(ProcessMomentEntry::from_proc)
        .collect()
}

fn collect_top_cpu(procs: &[ProcessInfo], limit: usize) -> Vec<(u32, String, String)> {
    snapshot_top_cpu(procs, limit)
        .into_iter()
        .map(|e| (e.pid, e.name, format!("{:.1}%", e.cpu_pct)))
        .collect()
}

fn collect_top_mem(procs: &[ProcessInfo], limit: usize) -> Vec<(u32, String, String)> {
    use std::collections::HashMap;
    struct FamAgg {
        label: String,
        rep_pid: u32,
        rep_ws: u64,
        total_ws: u64,
        count: usize,
    }
    let mut map: HashMap<String, FamAgg> = HashMap::new();
    for p in procs {
        if p.pid == 0 {
            continue;
        }
        let key = if !p.group_key.is_empty() {
            p.group_key.clone()
        } else {
            p.name.to_ascii_lowercase()
        };
        let label = if !p.group_label.is_empty() {
            p.group_label.clone()
        } else {
            p.name.clone()
        };
        let entry = map.entry(key).or_insert_with(|| FamAgg {
            label,
            rep_pid: p.pid,
            rep_ws: p.working_set_bytes,
            total_ws: 0,
            count: 0,
        });
        entry.total_ws += p.working_set_bytes;
        entry.count += 1;
        if p.working_set_bytes > entry.rep_ws {
            entry.rep_ws = p.working_set_bytes;
            entry.rep_pid = p.pid;
        }
    }
    let mut list: Vec<FamAgg> = map.into_values().collect();
    list.sort_by(|a, b| b.total_ws.cmp(&a.total_ws));
    list.into_iter()
        .take(limit)
        .map(|f| {
            let name = if f.count > 1 {
                format!("{} ({})", f.label, f.count)
            } else {
                f.label
            };
            let mb = f.total_ws as f64 / (1024.0 * 1024.0);
            (f.rep_pid, name, format!("{:.0} MB", mb))
        })
        .collect()
}

fn collect_top_disk(procs: &[ProcessInfo], limit: usize) -> Vec<(u32, String, String)> {
    use std::collections::HashMap;
    struct FamAgg {
        label: String,
        rep_pid: u32,
        rep_disk: f64,
        total_disk: f64,
        total_ws: u64,
        count: usize,
    }
    let mut map: HashMap<String, FamAgg> = HashMap::new();
    for p in procs {
        if p.pid == 0 {
            continue;
        }
        let key = if !p.group_key.is_empty() {
            p.group_key.clone()
        } else {
            p.name.to_ascii_lowercase()
        };
        let label = if !p.group_label.is_empty() {
            p.group_label.clone()
        } else {
            p.name.clone()
        };
        let entry = map.entry(key).or_insert_with(|| FamAgg {
            label,
            rep_pid: p.pid,
            rep_disk: p.disk_bytes_per_sec,
            total_disk: 0.0,
            total_ws: 0,
            count: 0,
        });
        entry.total_disk += p.disk_bytes_per_sec;
        entry.total_ws += p.working_set_bytes;
        entry.count += 1;
        if p.disk_bytes_per_sec > entry.rep_disk {
            entry.rep_disk = p.disk_bytes_per_sec;
            entry.rep_pid = p.pid;
        }
    }
    let mut list: Vec<FamAgg> = map.into_values().collect();
    list.sort_by(|a, b| {
        b.total_disk
            .total_cmp(&a.total_disk)
            .then_with(|| b.total_ws.cmp(&a.total_ws))
    });
    list.into_iter()
        .take(limit)
        .map(|f| {
            let name = if f.count > 1 {
                format!("{} ({})", f.label, f.count)
            } else {
                f.label
            };
            (f.rep_pid, name, format_disk_rate(f.total_disk))
        })
        .collect()
}

fn collect_top_gpu(procs: &[ProcessInfo], limit: usize, _lang: Lang) -> Vec<(u32, String, String)> {
    let any_real_util = procs.iter().any(|p| p.pid > 4 && p.gpu_percent >= 0.5);
    let any_real_vram = procs.iter().any(|p| p.pid > 4 && p.gpu_vram_bytes > 0);
    snapshot_top_gpu(procs, limit)
        .into_iter()
        .map(|e| {
            let val = if any_real_util {
                if e.gpu_vram_mb >= 1.0 {
                    format!("{:.1}% · {:.0}M", e.gpu_pct, e.gpu_vram_mb)
                } else {
                    format!("{:.1}%", e.gpu_pct)
                }
            } else if any_real_vram {
                format!("{:.0} MB", e.gpu_vram_mb)
            } else {
                format!("{:.0} MB", e.mem_mb)
            };
            (e.pid, e.name, val)
        })
        .collect()
}

/// 结合 GDI+ `GdipMeasureString` 与 GDI 文本宽度测算单行真实渲染宽度（零截断）
unsafe fn measure_tooltip_line_w(hdc: HDC, font: HFONT, text: &str) -> i32 {
    let gdi_w = measure_text_width(hdc, font, text);
    let gdip_w = measure_string_gdiplus(hdc, font, text, 0.0)
        .map(|(w, _)| w.ceil() as i32)
        .unwrap_or(0);
    gdi_w.max(gdip_w)
}

/// 在给定最大宽度下测算自动换行后的真实高度（仅当文字宽于图表极限时自动折行兜底）
unsafe fn measure_wrapped_height(hdc: HDC, font: HFONT, text: &str, max_w: i32) -> i32 {
    let old = SelectObject(hdc, font as *mut c_void);
    let wide = to_wide(text);
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: max_w.max(24),
        bottom: 0,
    };
    let h = DrawTextW(
        hdc,
        wide.as_ptr(),
        (wide.len() - 1) as i32,
        &mut rc,
        DT_CALCRECT | DT_LEFT | DT_WORDBREAK | DT_NOPREFIX,
    );
    SelectObject(hdc, old);
    h.max(rc.bottom - rc.top)
}

/// 气泡内部清晰文本绘制（支持自动换行，禁用 `DT_END_ELLIPSIS`，彻底杜绝 `...`）
unsafe fn draw_wrapped_line(hdc: HDC, font: HFONT, color: u32, text: &str, mut rc: RECT) {
    let old = SelectObject(hdc, font as *mut c_void);
    SetTextColor(hdc, color);
    let wide = to_wide(text);
    DrawTextW(
        hdc,
        wide.as_ptr(),
        (wide.len() - 1) as i32,
        &mut rc,
        DT_LEFT | DT_WORDBREAK | DT_NOPREFIX,
    );
    SelectObject(hdc, old);
}
