use std::sync::atomic::{AtomicBool, Ordering};

use crate::tags::rgb;
use crate::win_api::query_system_apps_use_light_theme;

static LIGHTWEIGHT_UI_ACTIVE: AtomicBool = AtomicBool::new(false);

#[inline]
pub fn is_lightweight_ui() -> bool {
    LIGHTWEIGHT_UI_ACTIVE.load(Ordering::Relaxed)
}

#[inline]
pub fn set_lightweight_ui(lightweight: bool) {
    LIGHTWEIGHT_UI_ACTIVE.store(lightweight, Ordering::Relaxed);
}

/// 视觉与性能模式：精致动效（默认，120~160ms 按需缓动 + 微投影 + 渐变 + Toast 淡入淡出）vs 极简轻量化
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum UiPerfMode {
    #[default]
    Rich,
    Lightweight,
}

impl UiPerfMode {
    pub fn from_cfg_str(s: &str) -> Self {
        let t = s.trim();
        if t.eq_ignore_ascii_case("lightweight") || t.eq_ignore_ascii_case("lite") {
            Self::Lightweight
        } else {
            Self::Rich
        }
    }

    #[inline]
    pub fn as_cfg_str(self) -> &'static str {
        match self {
            Self::Rich => "rich",
            Self::Lightweight => "lightweight",
        }
    }

    #[allow(dead_code)]
    #[inline]
    pub fn is_rich(self) -> bool {
        self == Self::Rich
    }
}

/// 界面主题偏好设置：白天 / 午夜 / 跟随 Windows 系统
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ThemePreference {
    Light,
    Midnight,
    #[default]
    System,
}

impl ThemePreference {
    pub fn from_cfg_str(s: &str) -> Self {
        let t = s.trim();
        if t.eq_ignore_ascii_case("midnight") || t.eq_ignore_ascii_case("dark") {
            Self::Midnight
        } else if t.eq_ignore_ascii_case("light") {
            Self::Light
        } else {
            Self::System
        }
    }

    #[inline]
    pub fn as_cfg_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Midnight => "midnight",
            Self::System => "system",
        }
    }

    #[inline]
    pub fn resolve(self) -> ThemeMode {
        match self {
            Self::Light => ThemeMode::Light,
            Self::Midnight => ThemeMode::Midnight,
            Self::System => {
                if query_system_apps_use_light_theme() {
                    ThemeMode::Light
                } else {
                    ThemeMode::Midnight
                }
            }
        }
    }
}

/// 实际渲染主题模式：Apple 白天浅色 vs Apple 午夜暗色
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    Light,
    Midnight,
}

impl ThemeMode {
    #[inline]
    pub fn tokens(self) -> &'static ThemeTokens {
        match self {
            Self::Light => &LIGHT_TOKENS,
            Self::Midnight => &MIDNIGHT_TOKENS,
        }
    }

    #[inline]
    pub fn palette(self) -> &'static ThemeTokens {
        self.tokens()
    }
}

/// 单一色彩源 ThemeTokens（全应用进程表、网络连接表、性能总览/详情、偏好设置、Toast 共用）
#[allow(dead_code)]
pub struct ThemeTokens {
    pub is_dark: bool,

    // 核心语义 Tokens（严格对齐商业级视觉规范）
    pub bg_canvas: u32,
    pub bg_sidebar: u32,
    pub bg_surface: u32,
    pub bg_surface_subtle: u32,
    pub bg_hover: u32,
    pub bg_pill_idle: u32,
    pub bg_snapshot: u32,
    pub border_default: u32,
    pub border_subtle: u32,
    pub border_snapshot: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
    pub text_muted: u32,
    pub accent_primary: u32,
    pub accent_memory: u32,
    pub accent_disk: u32,
    pub accent_gpu: u32,
    pub status_warning: u32,
    pub status_danger: u32,

    // 语义兼容映射字段
    pub bg: u32,
    pub sidebar_bg: u32,
    pub card: u32,
    pub header_bg: u32,
    pub subcard_bg: u32,
    pub subcard_border: u32,
    pub chart_bg: u32,
    pub chart_border: u32,
    pub border: u32,
    pub row_line: u32,
    pub row_hover: u32,
    pub row_sel: u32,
    pub search_bg: u32,
    pub search_border: u32,
    pub seg_track: u32,
    pub seg_border: u32,
    pub seg_thumb: u32,
    pub seg_thumb_border_argb: u32,
    pub nav_hover_bg: u32,

    pub text_num: u32,
    pub text_desc: u32,
    pub text_diag: u32,
    pub text_faint: u32,
    pub text_protected: u32,
    pub text_eco: u32,
    pub num_warn: u32,
    pub num_high: u32,

    // 5 级统一交互按钮语义色
    pub blue: u32,
    pub blue_hover: u32,
    pub blue_press: u32,
    pub blue_tint_bg: u32,
    pub blue_tint_bd: u32,

    pub teal_bg: u32,
    pub teal_hover_bg: u32,
    pub teal_press_bg: u32,
    pub teal_bd: u32,
    pub teal_fg: u32,

    pub danger_bg: u32,
    pub danger_border: u32,
    pub danger_text: u32,
    pub danger_solid: u32,
    pub danger_press: u32,

    pub dis_bg: u32,
    pub dis_border: u32,
    pub dis_text: u32,

    pub dock_pill_bg: u32,
    pub dock_pill_hover: u32,
    pub dock_pill_press: u32,

    pub btn_border: u32,
    pub btn_hover_border: u32,
    pub btn_hover_bg: u32,
    pub btn_press_bg: u32,

    pub pause_bg: u32,
    pub pause_hover_bg: u32,
    pub pause_press_bg: u32,
    pub pause_bd: u32,
    pub pause_fg: u32,

    pub cpu_line: u32,
    pub mem_line: u32,
    pub disk_line: u32,
    pub gpu_line: u32,

    // 状态圆点（绿/琥珀/蓝/灰）
    pub dot_colors: [u32; 4],

    // 复选框 & 框选矩形
    pub chk_unchecked_border: u32,
    pub marquee_fill_argb: u32,
    pub marquee_border_argb: u32,

    // 状态指示色（卡片外壳保持中性 bg_surface，仅边线/角标/数值体现警告态）
    pub elev_card_bg: u32,
    pub elev_card_bd: u32,
    pub elev_accent: u32,
    pub elev_badge_bg: u32,
    pub elev_badge_bd: u32,

    pub crit_card_bg: u32,
    pub crit_card_bd: u32,
    pub crit_accent: u32,
    pub crit_badge_bg: u32,
    pub crit_badge_bd: u32,

    // 温区正常绿色胶囊 & 实时绿点
    pub cool_badge_bg: u32,
    pub cool_badge_bd: u32,
    pub cool_badge_fg: u32,

    // 微胶囊与快照视觉隔离
    pub link_pill_bg: u32,
    pub link_pill_bd: u32,
    pub neutral_pill_bg: u32,
    pub neutral_pill_bd: u32,
    pub purple_pill_bg: u32,
    pub purple_pill_bd: u32,
    pub power_pill_bg: u32,
    pub power_pill_bd: u32,
    pub power_pill_fg: u32,
    pub pin_border: u32,
    pub pin_snap_bg: u32,

    // Toast 浮层 & 开关控件
    pub toast_bg: u32,
    pub toast_border: u32,
    pub switch_off_bg: u32,

    // 图表网格 & 悬停气泡
    pub grid_line: u32,
    pub grid_h_argb: u32,
    pub grid_v_argb: u32,
    pub dash_pen_argb: u32,
    pub tip_bg_argb: u32,
    pub tip_border_argb: u32,
    pub dot_border_argb: u32,
    pub peak_label_bg_argb: u32,
}

pub type ThemePalette = ThemeTokens;

pub const LIGHT_TOKENS: ThemeTokens = ThemeTokens {
    is_dark: false,

    bg_canvas: rgb(0xF4, 0xF6, 0xF9),
    bg_sidebar: rgb(0xEE, 0xF2, 0xF7),
    bg_surface: rgb(0xFF, 0xFF, 0xFF),
    bg_surface_subtle: rgb(0xF8, 0xFA, 0xFC),
    bg_hover: rgb(0xF1, 0xF5, 0xF9),
    bg_pill_idle: rgb(0xEA, 0xEF, 0xF5),
    bg_snapshot: rgb(0xF8, 0xFB, 0xFF),
    border_default: rgb(0xE2, 0xE8, 0xF0),
    border_subtle: rgb(0xF1, 0xF5, 0xF9),
    border_snapshot: rgb(0x93, 0xC5, 0xFD),
    text_primary: rgb(0x0F, 0x17, 0x2A),
    text_secondary: rgb(0x47, 0x55, 0x69),
    text_muted: rgb(0x94, 0xA3, 0xB8),
    accent_primary: rgb(0x25, 0x63, 0xEB),
    accent_memory: rgb(0x8B, 0x5C, 0xF6),
    accent_disk: rgb(0x10, 0xB9, 0x81),
    accent_gpu: rgb(0xF9, 0x73, 0x16),
    status_warning: rgb(0xD9, 0x77, 0x06),
    status_danger: rgb(0xDC, 0x26, 0x26),

    bg: rgb(0xF4, 0xF6, 0xF9),
    sidebar_bg: rgb(0xEE, 0xF2, 0xF7),
    card: rgb(0xFF, 0xFF, 0xFF),
    header_bg: rgb(0xF8, 0xFA, 0xFC),
    subcard_bg: rgb(0xF8, 0xFA, 0xFC),
    subcard_border: rgb(0xE2, 0xE8, 0xF0),
    chart_bg: rgb(0xF8, 0xFA, 0xFC),
    chart_border: rgb(0xE2, 0xE8, 0xF0),
    border: rgb(0xE2, 0xE8, 0xF0),
    row_line: rgb(0xF1, 0xF5, 0xF9),
    row_hover: rgb(0xF1, 0xF5, 0xF9),
    row_sel: rgb(0xE8, 0xF1, 0xFF),
    search_bg: rgb(0xEA, 0xEF, 0xF5),
    search_border: rgb(0xDC, 0xE3, 0xEC),
    seg_track: rgb(0xEA, 0xEF, 0xF5),
    seg_border: rgb(0xDC, 0xE3, 0xEC),
    seg_thumb: rgb(0xFF, 0xFF, 0xFF),
    seg_thumb_border_argb: 0x1800_0000,
    nav_hover_bg: rgb(0xE4, 0xE9, 0xF2),

    text_num: rgb(0x47, 0x55, 0x69),
    text_desc: rgb(0x47, 0x55, 0x69),
    text_diag: rgb(0x47, 0x55, 0x69),
    text_faint: rgb(0x94, 0xA3, 0xB8),
    text_protected: rgb(0x94, 0xA3, 0xB8),
    text_eco: rgb(0x10, 0xB9, 0x81),
    num_warn: rgb(0xD9, 0x77, 0x06),
    num_high: rgb(0xDC, 0x26, 0x26),

    blue: rgb(0x25, 0x63, 0xEB),
    blue_hover: rgb(0x1D, 0x4E, 0xD8),
    blue_press: rgb(0x1E, 0x40, 0xAF),
    blue_tint_bg: rgb(0xE8, 0xF0, 0xFE),
    blue_tint_bd: rgb(0xBF, 0xDB, 0xFE),

    teal_bg: rgb(0xEC, 0xFD, 0xF5),
    teal_hover_bg: rgb(0xD1, 0xFA, 0xE5),
    teal_press_bg: rgb(0xA7, 0xF3, 0xD0),
    teal_bd: rgb(0xA7, 0xF3, 0xD0),
    teal_fg: rgb(0x04, 0x78, 0x57),

    danger_bg: rgb(0xFE, 0xF2, 0xF2),
    danger_border: rgb(0xFE, 0xCA, 0xCA),
    danger_text: rgb(0xDC, 0x26, 0x26),
    danger_solid: rgb(0xDC, 0x26, 0x26),
    danger_press: rgb(0xB9, 0x1C, 0x1C),

    dis_bg: rgb(0xF8, 0xFA, 0xFC),
    dis_border: rgb(0xE2, 0xE8, 0xF0),
    dis_text: rgb(0x94, 0xA3, 0xB8),

    dock_pill_bg: rgb(0xEA, 0xEF, 0xF5),
    dock_pill_hover: rgb(0xDF, 0xE6, 0xEF),
    dock_pill_press: rgb(0xD3, 0xDC, 0xE8),

    btn_border: rgb(0xE2, 0xE8, 0xF0),
    btn_hover_border: rgb(0xCB, 0xD5, 0xE1),
    btn_hover_bg: rgb(0xF1, 0xF5, 0xF9),
    btn_press_bg: rgb(0xE2, 0xE8, 0xF0),

    pause_bg: rgb(0xFF, 0xF7, 0xED),
    pause_hover_bg: rgb(0xFF, 0xED, 0xD5),
    pause_press_bg: rgb(0xFE, 0xD7, 0xAA),
    pause_bd: rgb(0xFD, 0xBA, 0x74),
    pause_fg: rgb(0xD9, 0x77, 0x06),

    cpu_line: rgb(0x25, 0x63, 0xEB),
    mem_line: rgb(0x8B, 0x5C, 0xF6),
    disk_line: rgb(0x10, 0xB9, 0x81),
    gpu_line: rgb(0xF9, 0x73, 0x16),

    dot_colors: [
        rgb(0x10, 0xB9, 0x81),
        rgb(0xD9, 0x77, 0x06),
        rgb(0x25, 0x63, 0xEB),
        rgb(0x94, 0xA3, 0xB8),
    ],

    chk_unchecked_border: rgb(0xCB, 0xD5, 0xE1),
    marquee_fill_argb: 0x1E25_63EB,
    marquee_border_argb: 0x9925_63EB,

    // 卡片外底始终保持纯净 bg_surface，仅 1px 柔和边框/微胶囊体现警告状态
    elev_card_bg: rgb(0xFF, 0xFF, 0xFF),
    elev_card_bd: rgb(0xFC, 0xD3, 0x4D),
    elev_accent: rgb(0xD9, 0x77, 0x06),
    elev_badge_bg: rgb(0xFE, 0xF3, 0xC7),
    elev_badge_bd: rgb(0xFC, 0xD3, 0x4D),

    crit_card_bg: rgb(0xFF, 0xFF, 0xFF),
    crit_card_bd: rgb(0xFC, 0xA5, 0xA5),
    crit_accent: rgb(0xDC, 0x26, 0x26),
    crit_badge_bg: rgb(0xFE, 0xE2, 0xE2),
    crit_badge_bd: rgb(0xFC, 0xA5, 0xA5),

    cool_badge_bg: rgb(0xEC, 0xFD, 0xF5),
    cool_badge_bd: rgb(0xA7, 0xF3, 0xD0),
    cool_badge_fg: rgb(0x04, 0x78, 0x57),

    link_pill_bg: rgb(0xE8, 0xF0, 0xFE),
    link_pill_bd: rgb(0xBF, 0xDB, 0xFE),
    neutral_pill_bg: rgb(0xEA, 0xEF, 0xF5),
    neutral_pill_bd: rgb(0xE2, 0xE8, 0xF0),
    purple_pill_bg: rgb(0xF3, 0xEE, 0xFF),
    purple_pill_bd: rgb(0xDD, 0xD6, 0xFE),
    power_pill_bg: rgb(0xFF, 0xF7, 0xED),
    power_pill_bd: rgb(0xFE, 0xD7, 0xAA),
    power_pill_fg: rgb(0xD9, 0x77, 0x06),
    pin_border: rgb(0x93, 0xC5, 0xFD),
    pin_snap_bg: rgb(0xF8, 0xFB, 0xFF),

    toast_bg: rgb(0x0F, 0x17, 0x2A),
    toast_border: rgb(0x33, 0x41, 0x55),
    switch_off_bg: rgb(0xCB, 0xD5, 0xE1),

    grid_line: rgb(0xE2, 0xE8, 0xF0),
    grid_h_argb: 0x90CB_D5E1,
    grid_v_argb: 0x55CB_D5E1,
    dash_pen_argb: 0xD064_748B,
    tip_bg_argb: 0xFCFF_FFFF,
    tip_border_argb: 0xFFE2_E8F0,
    dot_border_argb: 0xFFFF_FFFF,
    peak_label_bg_argb: 0xE8FF_FFFF,
};

pub const LIGHT_PALETTE: ThemeTokens = LIGHT_TOKENS;

pub const MIDNIGHT_TOKENS: ThemeTokens = ThemeTokens {
    is_dark: true,

    bg_canvas: rgb(0x0F, 0x12, 0x18),
    bg_sidebar: rgb(0x14, 0x18, 0x21),
    bg_surface: rgb(0x1A, 0x1F, 0x2B),
    bg_surface_subtle: rgb(0x21, 0x27, 0x36),
    bg_hover: rgb(0x25, 0x2C, 0x3D),
    bg_pill_idle: rgb(0x23, 0x29, 0x38),
    bg_snapshot: rgb(0x15, 0x20, 0x33),
    border_default: rgb(0x2A, 0x32, 0x44),
    border_subtle: rgb(0x1F, 0x25, 0x33),
    border_snapshot: rgb(0x3B, 0x82, 0xF6),
    text_primary: rgb(0xF1, 0xF5, 0xF9),
    text_secondary: rgb(0x94, 0xA3, 0xB8),
    text_muted: rgb(0x64, 0x74, 0x8B),
    accent_primary: rgb(0x3B, 0x82, 0xF6),
    accent_memory: rgb(0xA7, 0x8B, 0xFA),
    accent_disk: rgb(0x34, 0xD3, 0x99),
    accent_gpu: rgb(0xFB, 0x92, 0x3C),
    status_warning: rgb(0xF5, 0x9E, 0x0B),
    status_danger: rgb(0xEF, 0x44, 0x44),

    bg: rgb(0x0F, 0x12, 0x18),
    sidebar_bg: rgb(0x14, 0x18, 0x21),
    card: rgb(0x1A, 0x1F, 0x2B),
    header_bg: rgb(0x21, 0x27, 0x36),
    subcard_bg: rgb(0x21, 0x27, 0x36),
    subcard_border: rgb(0x2A, 0x32, 0x44),
    chart_bg: rgb(0x16, 0x1B, 0x25),
    chart_border: rgb(0x2A, 0x32, 0x44),
    border: rgb(0x2A, 0x32, 0x44),
    row_line: rgb(0x1F, 0x25, 0x33),
    row_hover: rgb(0x25, 0x2C, 0x3D),
    row_sel: rgb(0x1B, 0x34, 0x57),
    search_bg: rgb(0x23, 0x29, 0x38),
    search_border: rgb(0x2F, 0x38, 0x4C),
    seg_track: rgb(0x23, 0x29, 0x38),
    seg_border: rgb(0x2F, 0x38, 0x4C),
    seg_thumb: rgb(0x2D, 0x35, 0x48),
    seg_thumb_border_argb: 0x24FF_FFFF,
    nav_hover_bg: rgb(0x25, 0x2C, 0x3D),

    text_num: rgb(0x94, 0xA3, 0xB8),
    text_desc: rgb(0x94, 0xA3, 0xB8),
    text_diag: rgb(0x94, 0xA3, 0xB8),
    text_faint: rgb(0x64, 0x74, 0x8B),
    text_protected: rgb(0x64, 0x74, 0x8B),
    text_eco: rgb(0x34, 0xD3, 0x99),
    num_warn: rgb(0xF5, 0x9E, 0x0B),
    num_high: rgb(0xEF, 0x44, 0x44),

    blue: rgb(0x3B, 0x82, 0xF6),
    blue_hover: rgb(0x60, 0xA5, 0xFA),
    blue_press: rgb(0x25, 0x63, 0xEB),
    blue_tint_bg: rgb(0x1B, 0x2F, 0x4B),
    blue_tint_bd: rgb(0x2E, 0x50, 0x80),

    teal_bg: rgb(0x12, 0x33, 0x2E),
    teal_hover_bg: rgb(0x17, 0x45, 0x3E),
    teal_press_bg: rgb(0x1C, 0x55, 0x4C),
    teal_bd: rgb(0x21, 0x5D, 0x52),
    teal_fg: rgb(0x34, 0xD3, 0x99),

    danger_bg: rgb(0x33, 0x19, 0x1F),
    danger_border: rgb(0x5C, 0x26, 0x31),
    danger_text: rgb(0xEF, 0x44, 0x44),
    danger_solid: rgb(0xEF, 0x44, 0x44),
    danger_press: rgb(0xDC, 0x26, 0x26),

    dis_bg: rgb(0x1E, 0x24, 0x32),
    dis_border: rgb(0x2A, 0x32, 0x44),
    dis_text: rgb(0x52, 0x5E, 0x73),

    dock_pill_bg: rgb(0x23, 0x29, 0x38),
    dock_pill_hover: rgb(0x2C, 0x34, 0x47),
    dock_pill_press: rgb(0x34, 0x3D, 0x52),

    btn_border: rgb(0x2A, 0x32, 0x44),
    btn_hover_border: rgb(0x3D, 0x48, 0x61),
    btn_hover_bg: rgb(0x25, 0x2C, 0x3D),
    btn_press_bg: rgb(0x2D, 0x35, 0x49),

    pause_bg: rgb(0x33, 0x26, 0x13),
    pause_hover_bg: rgb(0x42, 0x31, 0x18),
    pause_press_bg: rgb(0x52, 0x3D, 0x1E),
    pause_bd: rgb(0x6B, 0x4D, 0x1F),
    pause_fg: rgb(0xF5, 0x9E, 0x0B),

    cpu_line: rgb(0x3B, 0x82, 0xF6),
    mem_line: rgb(0xA7, 0x8B, 0xFA),
    disk_line: rgb(0x34, 0xD3, 0x99),
    gpu_line: rgb(0xFB, 0x92, 0x3C),

    dot_colors: [
        rgb(0x34, 0xD3, 0x99),
        rgb(0xF5, 0x9E, 0x0B),
        rgb(0x3B, 0x82, 0xF6),
        rgb(0x64, 0x74, 0x8B),
    ],

    chk_unchecked_border: rgb(0x4B, 0x55, 0x68),
    marquee_fill_argb: 0x283B_82F6,
    marquee_border_argb: 0xB060_A5FA,

    // 卡片外底始终保持纯净 bg_surface，仅 1px 柔和边框/微胶囊体现警告状态
    elev_card_bg: rgb(0x1A, 0x1F, 0x2B),
    elev_card_bd: rgb(0x78, 0x51, 0x15),
    elev_accent: rgb(0xF5, 0x9E, 0x0B),
    elev_badge_bg: rgb(0x33, 0x26, 0x13),
    elev_badge_bd: rgb(0x6B, 0x4D, 0x1F),

    crit_card_bg: rgb(0x1A, 0x1F, 0x2B),
    crit_card_bd: rgb(0x7F, 0x25, 0x2C),
    crit_accent: rgb(0xEF, 0x44, 0x44),
    crit_badge_bg: rgb(0x38, 0x1B, 0x22),
    crit_badge_bd: rgb(0x73, 0x2B, 0x35),

    cool_badge_bg: rgb(0x11, 0x30, 0x27),
    cool_badge_bd: rgb(0x1E, 0x54, 0x43),
    cool_badge_fg: rgb(0x34, 0xD3, 0x99),

    link_pill_bg: rgb(0x1B, 0x2F, 0x4B),
    link_pill_bd: rgb(0x2B, 0x4A, 0x75),
    neutral_pill_bg: rgb(0x23, 0x29, 0x38),
    neutral_pill_bd: rgb(0x2F, 0x38, 0x4C),
    purple_pill_bg: rgb(0x2B, 0x1F, 0x3A),
    purple_pill_bd: rgb(0x4C, 0x33, 0x6B),
    power_pill_bg: rgb(0x2E, 0x21, 0x15),
    power_pill_bd: rgb(0x5E, 0x40, 0x21),
    power_pill_fg: rgb(0xFB, 0x92, 0x3C),
    pin_border: rgb(0x3B, 0x82, 0xF6),
    pin_snap_bg: rgb(0x15, 0x20, 0x33),

    toast_bg: rgb(0x25, 0x2C, 0x3D),
    toast_border: rgb(0x3B, 0x46, 0x60),
    switch_off_bg: rgb(0x39, 0x43, 0x58),

    grid_line: rgb(0x2A, 0x32, 0x44),
    grid_h_argb: 0x6638_4254,
    grid_v_argb: 0x4038_4254,
    dash_pen_argb: 0xD094_A3B8,
    tip_bg_argb: 0xF521_2736,
    tip_border_argb: 0xFF2A_3244,
    dot_border_argb: 0xFF1A_1F2B,
    peak_label_bg_argb: 0xEB1A_1F2B,
};
