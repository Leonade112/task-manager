use std::ffi::c_void;

use windows_sys::Win32::Foundation::{POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateSolidBrush, DeleteDC, DeleteObject,
    DrawTextW, FillRect, SelectObject, SetBkMode, SetTextColor, DT_CENTER, DT_END_ELLIPSIS,
    DT_LEFT, DT_NOPREFIX, DT_PATH_ELLIPSIS, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, HDC, HFONT,
    SRCCOPY, TRANSPARENT,
};

use crate::i18n::Lang;
use crate::pawnio::{PawnIoDiagInfo, PawnIoStatus};
use crate::startup::HistoryRetention;
use crate::theme::{ThemeMode, ThemePalette, ThemePreference, UiPerfMode};
use crate::win_api::gdiplus::{
    colorref_to_argb, draw_elevated_card, draw_icon_sun_moon, draw_round_rect, draw_segment_thumb,
    draw_toggle_switch,
};
use crate::win_api::to_wide;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsAction {
    SetThemePref(ThemePreference),
    SetLang(Lang),
    SetRefreshMs(u32),
    SetUiMode(UiPerfMode),
    SetRetention(HistoryRetention),
    ClearHistory,
    ToggleAutoStart,
    ToggleCloseToTray,
    OpenCfgFile,
    TogglePawnIoMaint,
    InstallPawnIoDriver,
    DeployPawnIoModules,
    OpenPawnIoDir,
    RedetectPawnIo,
}

pub struct SettingsPaintCtx<'a> {
    pub dpi: u32,
    pub font_l1: HFONT,
    pub font_l2: HFONT,
    pub font_l3: HFONT,
    pub lang: Lang,
    pub theme: ThemeMode,
    pub theme_pref: ThemePreference,
    pub ui_mode: UiPerfMode,
    pub refresh_ms: u32,
    pub retention: HistoryRetention,
    pub history_len: usize,
    pub history_cap: usize,
    pub autostart: bool,
    pub close_to_tray: bool,
    pub debug_priv_enabled: bool,
    pub cpu_name: &'a str,
    pub pawnio_status: PawnIoStatus,
    pub pawnio_diag: &'a PawnIoDiagInfo,
}

pub struct SettingsPageRenderer {
    hits: Vec<(RECT, SettingsAction)>,
    hover_idx: Option<usize>,
    pawnio_maint_expanded: bool,
    scroll_y: i32,
    max_scroll: i32,
}

impl SettingsPageRenderer {
    pub fn new() -> Self {
        Self {
            hits: Vec::with_capacity(28),
            hover_idx: None,
            pawnio_maint_expanded: false,
            scroll_y: 0,
            max_scroll: 0,
        }
    }

    pub fn toggle_pawnio_maint(&mut self) {
        self.pawnio_maint_expanded = !self.pawnio_maint_expanded;
    }

    pub fn on_mouse_wheel(&mut self, delta: i32, dpi: u32) -> bool {
        if self.max_scroll <= 0 {
            if self.scroll_y != 0 {
                self.scroll_y = 0;
                return true;
            }
            return false;
        }
        let step = scale_dpi(48, dpi);
        let dir = if delta > 0 { -1 } else { 1 };
        let next = (self.scroll_y + dir * step).clamp(0, self.max_scroll);
        if next != self.scroll_y {
            self.scroll_y = next;
            true
        } else {
            false
        }
    }

    pub fn clear_hover(&mut self) {
        self.hover_idx = None;
    }

    pub fn hit_test_interactive(&self, pt: POINT) -> bool {
        self.hits
            .iter()
            .any(|(r, _)| pt.x >= r.left && pt.x <= r.right && pt.y >= r.top && pt.y <= r.bottom)
    }

    pub fn hit_test_click(&self, pt: POINT) -> Option<SettingsAction> {
        self.hits
            .iter()
            .find(|(r, _)| pt.x >= r.left && pt.x <= r.right && pt.y >= r.top && pt.y <= r.bottom)
            .map(|(_, act)| *act)
    }

    pub fn on_mouse_move(&mut self, pt: POINT) -> bool {
        let next = self
            .hits
            .iter()
            .position(|(r, _)| pt.x >= r.left && pt.x <= r.right && pt.y >= r.top && pt.y <= r.bottom);
        if next != self.hover_idx {
            self.hover_idx = next;
            true
        } else {
            false
        }
    }

    pub fn on_mouse_leave(&mut self) -> bool {
        if self.hover_idx.is_some() {
            self.hover_idx = None;
            true
        } else {
            false
        }
    }

    pub unsafe fn paint(&mut self, target_hdc: HDC, content_area: RECT, ctx: &SettingsPaintCtx) {
        let cw = content_area.right - content_area.left;
        let ch = content_area.bottom - content_area.top;
        if cw <= 40 || ch <= 40 {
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
        let pal = ctx.theme.palette();
        let bg_br = CreateSolidBrush(pal.bg);
        let local_rc = RECT {
            left: 0,
            top: 0,
            right: cw,
            bottom: ch,
        };
        FillRect(mem_dc, &local_rc, bg_br);
        DeleteObject(bg_br as *mut c_void);

        self.hits.clear();
        let ox = content_area.left;
        let oy = content_area.top;
        let d = ctx.dpi;
        let s = ctx.lang.strings();
        let pad = scale_dpi(18, d);
        let max_inner = scale_dpi(940, d);
        let inner_w = (cw - pad * 2).min(max_inner).max(scale_dpi(380, d));
        let x0 = pad + ((cw - pad * 2 - inner_w).max(0)) / 2;

        let card_pad = scale_dpi(14, d);
        let row_h = scale_dpi(32, d);
        let row_gap = scale_dpi(6, d);
        let card_gap = scale_dpi(12, d);
        let card_radius = scale_dpi(12, d) as f32;
        let seg_h = scale_dpi(28, d);

        // 预先估算总高度并钳位 scroll_y（保证窗口缩放后无空洞）
        let c1_h = scale_dpi(32, d) + row_h * 3 + row_gap * 2 + card_pad;
        let c_mode_h = scale_dpi(32, d) + row_h + scale_dpi(22, d) + card_pad;
        let c2_h = scale_dpi(32, d) + row_h * 2 + row_gap + card_pad;
        let c_win_h = scale_dpi(32, d) + row_h * 3 + row_gap * 2 + card_pad;
        let sub_h = scale_dpi(90, d);
        let btn_row_h = scale_dpi(30, d);
        let active_pawnio = ctx.pawnio_status == PawnIoStatus::Active;
        let extra_maint_h = if active_pawnio && self.pawnio_maint_expanded {
            scale_dpi(8, d) + btn_row_h
        } else {
            0
        };
        let c3_h = scale_dpi(36, d) + sub_h + scale_dpi(12, d) + btn_row_h + extra_maint_h + card_pad;
        let footer_h = scale_dpi(22, d);
        let total_h = scale_dpi(12, d)
            + scale_dpi(26, d)
            + scale_dpi(24, d)
            + c1_h
            + card_gap
            + c_mode_h
            + card_gap
            + c2_h
            + card_gap
            + c_win_h
            + card_gap
            + c3_h
            + scale_dpi(12, d)
            + footer_h
            + scale_dpi(12, d);
        self.max_scroll = (total_h - ch).max(0);
        self.scroll_y = self.scroll_y.clamp(0, self.max_scroll);

        // 1. 顶部标题与可点击配置文件路径副标题
        let mut y = scale_dpi(12, d) - self.scroll_y;
        draw_text_single(
            mem_dc,
            ctx.font_l1,
            pal.text_primary,
            s.set_title,
            RECT {
                left: x0,
                top: y,
                right: x0 + inner_w,
                bottom: y + scale_dpi(26, d),
            },
            DT_LEFT,
        );
        y += scale_dpi(26, d);
        let pre_w = measure_text_width(mem_dc, ctx.font_l3, s.set_subtitle_prefix);
        let cfg_w = measure_text_width(mem_dc, ctx.font_l3, s.set_cfg_filename);
        let sub_row_rect = RECT {
            left: x0,
            top: y,
            right: (x0 + pre_w + scale_dpi(4, d)).min(x0 + inner_w),
            bottom: y + scale_dpi(18, d),
        };
        draw_text_single(
            mem_dc,
            ctx.font_l3,
            pal.text_muted,
            s.set_subtitle_prefix,
            sub_row_rect,
            DT_LEFT | DT_END_ELLIPSIS,
        );
        let cfg_l = sub_row_rect.right;
        let cfg_r = (cfg_l + cfg_w + scale_dpi(4, d)).min(x0 + inner_w);
        if cfg_r > cfg_l + scale_dpi(24, d) {
            let cfg_rc = RECT {
                left: cfg_l,
                top: y,
                right: cfg_r,
                bottom: y + scale_dpi(18, d),
            };
            let hit_rc = RECT {
                left: cfg_rc.left + ox,
                top: cfg_rc.top + oy,
                right: cfg_rc.right + ox,
                bottom: cfg_rc.bottom + oy,
            };
            let hit_idx = self.hits.len();
            self.hits.push((hit_rc, SettingsAction::OpenCfgFile));
            let cfg_hovered = self.hover_idx == Some(hit_idx);
            draw_text_single(
                mem_dc,
                ctx.font_l3,
                if cfg_hovered { pal.blue_hover } else { pal.blue },
                s.set_cfg_filename,
                cfg_rc,
                DT_LEFT | DT_END_ELLIPSIS,
            );
            if cfg_hovered {
                let ul_br = CreateSolidBrush(pal.blue_hover);
                let ul_rc = RECT {
                    left: cfg_rc.left,
                    top: cfg_rc.bottom - scale_dpi(2, d),
                    right: (cfg_rc.left + cfg_w).min(cfg_rc.right),
                    bottom: cfg_rc.bottom - scale_dpi(1, d),
                };
                FillRect(mem_dc, &ul_rc, ul_br);
                DeleteObject(ul_br as *mut c_void);
            }
        }
        y += scale_dpi(24, d);

        // ===== 卡片 1：外观与语言 =====
        let c1 = RECT {
            left: x0,
            top: y,
            right: x0 + inner_w,
            bottom: y + c1_h,
        };
        draw_elevated_card(
            mem_dc,
            c1.left as f32 + 0.5,
            c1.top as f32 + 0.5,
            (c1.right - c1.left) as f32 - 1.0,
            (c1.bottom - c1.top) as f32 - 1.0,
            card_radius,
            colorref_to_argb(0xFF, pal.card),
            Some((colorref_to_argb(0xFF, pal.border), 1.0)),
            pal.is_dark,
        );
        draw_text_single(
            mem_dc,
            ctx.font_l2,
            pal.text_primary,
            s.set_card_appearance,
            RECT {
                left: c1.left + card_pad,
                top: c1.top + scale_dpi(9, d),
                right: c1.right - card_pad,
                bottom: c1.top + scale_dpi(30, d),
            },
            DT_LEFT,
        );

        let rx_right = c1.right - card_pad;
        let lx = c1.left + card_pad;
        let mut ry = c1.top + scale_dpi(34, d);

        // 行 1.1：主题（白天 | 午夜 | 跟随系统）
        draw_text_single(
            mem_dc,
            ctx.font_l2,
            pal.text_desc,
            s.set_lbl_theme,
            RECT {
                left: lx,
                top: ry,
                right: lx + scale_dpi(200, d),
                bottom: ry + row_h,
            },
            DT_LEFT,
        );
        let seg_theme_w = scale_dpi(310, d).min(inner_w - scale_dpi(180, d));
        let seg_y = ry + (row_h - seg_h) / 2;
        self.paint_segmented_row(
            mem_dc,
            ctx,
            pal,
            ox,
            oy,
            RECT {
                left: rx_right - seg_theme_w,
                top: seg_y,
                right: rx_right,
                bottom: seg_y + seg_h,
            },
            &[
                (
                    s.set_opt_light,
                    ctx.theme_pref == ThemePreference::Light,
                    SettingsAction::SetThemePref(ThemePreference::Light),
                    Some(false),
                ),
                (
                    s.set_opt_midnight,
                    ctx.theme_pref == ThemePreference::Midnight,
                    SettingsAction::SetThemePref(ThemePreference::Midnight),
                    Some(true),
                ),
                (
                    s.set_opt_system,
                    ctx.theme_pref == ThemePreference::System,
                    SettingsAction::SetThemePref(ThemePreference::System),
                    None,
                ),
            ],
        );
        draw_row_divider(mem_dc, pal, lx, rx_right, ry + row_h + row_gap / 2);
        ry += row_h + row_gap;

        // 行 1.2：语言（简体中文 | English）
        draw_text_single(
            mem_dc,
            ctx.font_l2,
            pal.text_desc,
            s.set_lbl_lang,
            RECT {
                left: lx,
                top: ry,
                right: lx + scale_dpi(200, d),
                bottom: ry + row_h,
            },
            DT_LEFT,
        );
        let seg_lang_w = scale_dpi(220, d);
        let seg_y = ry + (row_h - seg_h) / 2;
        self.paint_segmented_row(
            mem_dc,
            ctx,
            pal,
            ox,
            oy,
            RECT {
                left: rx_right - seg_lang_w,
                top: seg_y,
                right: rx_right,
                bottom: seg_y + seg_h,
            },
            &[
                (
                    s.set_opt_zh,
                    ctx.lang == Lang::ZhCn,
                    SettingsAction::SetLang(Lang::ZhCn),
                    None,
                ),
                (
                    s.set_opt_en,
                    ctx.lang == Lang::EnUs,
                    SettingsAction::SetLang(Lang::EnUs),
                    None,
                ),
            ],
        );
        draw_row_divider(mem_dc, pal, lx, rx_right, ry + row_h + row_gap / 2);
        ry += row_h + row_gap;

        // 行 1.3：自动刷新频率（1s | 2s | 5s）
        draw_text_single(
            mem_dc,
            ctx.font_l2,
            pal.text_desc,
            s.set_lbl_refresh,
            RECT {
                left: lx,
                top: ry,
                right: lx + scale_dpi(200, d),
                bottom: ry + row_h,
            },
            DT_LEFT,
        );
        let seg_ref_w = scale_dpi(220, d);
        let seg_y = ry + (row_h - seg_h) / 2;
        self.paint_segmented_row(
            mem_dc,
            ctx,
            pal,
            ox,
            oy,
            RECT {
                left: rx_right - seg_ref_w,
                top: seg_y,
                right: rx_right,
                bottom: seg_y + seg_h,
            },
            &[
                (
                    s.set_opt_1s,
                    ctx.refresh_ms == 1000,
                    SettingsAction::SetRefreshMs(1000),
                    None,
                ),
                (
                    s.set_opt_2s,
                    ctx.refresh_ms == 2000,
                    SettingsAction::SetRefreshMs(2000),
                    None,
                ),
                (
                    s.set_opt_5s,
                    ctx.refresh_ms == 5000,
                    SettingsAction::SetRefreshMs(5000),
                    None,
                ),
            ],
        );

        y = c1.bottom + card_gap;

        // ===== 卡片 2：视觉与性能模式 =====
        let cm = RECT {
            left: x0,
            top: y,
            right: x0 + inner_w,
            bottom: y + c_mode_h,
        };
        draw_elevated_card(
            mem_dc,
            cm.left as f32 + 0.5,
            cm.top as f32 + 0.5,
            (cm.right - cm.left) as f32 - 1.0,
            (cm.bottom - cm.top) as f32 - 1.0,
            card_radius,
            colorref_to_argb(0xFF, pal.card),
            Some((colorref_to_argb(0xFF, pal.border), 1.0)),
            pal.is_dark,
        );
        draw_text_single(
            mem_dc,
            ctx.font_l2,
            pal.text_primary,
            s.set_card_ui_mode,
            RECT {
                left: lx,
                top: cm.top + scale_dpi(9, d),
                right: rx_right,
                bottom: cm.top + scale_dpi(30, d),
            },
            DT_LEFT,
        );
        ry = cm.top + scale_dpi(34, d);
        draw_text_single(
            mem_dc,
            ctx.font_l2,
            pal.text_desc,
            s.set_lbl_ui_mode,
            RECT {
                left: lx,
                top: ry,
                right: lx + scale_dpi(200, d),
                bottom: ry + row_h,
            },
            DT_LEFT,
        );
        let seg_mode_w = scale_dpi(260, d).min(inner_w - scale_dpi(180, d));
        let seg_y = ry + (row_h - seg_h) / 2;
        self.paint_segmented_row(
            mem_dc,
            ctx,
            pal,
            ox,
            oy,
            RECT {
                left: rx_right - seg_mode_w,
                top: seg_y,
                right: rx_right,
                bottom: seg_y + seg_h,
            },
            &[
                (
                    s.set_opt_rich,
                    ctx.ui_mode == UiPerfMode::Rich,
                    SettingsAction::SetUiMode(UiPerfMode::Rich),
                    None,
                ),
                (
                    s.set_opt_lightweight,
                    ctx.ui_mode == UiPerfMode::Lightweight,
                    SettingsAction::SetUiMode(UiPerfMode::Lightweight),
                    None,
                ),
            ],
        );
        let mode_desc = match ctx.ui_mode {
            UiPerfMode::Rich => s.set_ui_mode_desc_rich,
            UiPerfMode::Lightweight => s.set_ui_mode_desc_light,
        };
        draw_text_single(
            mem_dc,
            ctx.font_l3,
            pal.text_muted,
            mode_desc,
            RECT {
                left: lx,
                top: ry + row_h,
                right: rx_right,
                bottom: ry + row_h + scale_dpi(20, d),
            },
            DT_LEFT | DT_END_ELLIPSIS,
        );

        y = cm.bottom + card_gap;

        // ===== 卡片 3：性能历史回溯策略 =====
        let c2 = RECT {
            left: x0,
            top: y,
            right: x0 + inner_w,
            bottom: y + c2_h,
        };
        draw_elevated_card(
            mem_dc,
            c2.left as f32 + 0.5,
            c2.top as f32 + 0.5,
            (c2.right - c2.left) as f32 - 1.0,
            (c2.bottom - c2.top) as f32 - 1.0,
            card_radius,
            colorref_to_argb(0xFF, pal.card),
            Some((colorref_to_argb(0xFF, pal.border), 1.0)),
            pal.is_dark,
        );
        draw_text_single(
            mem_dc,
            ctx.font_l2,
            pal.text_primary,
            s.set_card_history,
            RECT {
                left: c2.left + card_pad,
                top: c2.top + scale_dpi(9, d),
                right: c2.right - card_pad,
                bottom: c2.top + scale_dpi(30, d),
            },
            DT_LEFT,
        );

        ry = c2.top + scale_dpi(34, d);
        draw_text_single(
            mem_dc,
            ctx.font_l2,
            pal.text_desc,
            s.set_lbl_retention,
            RECT {
                left: lx,
                top: ry,
                right: lx + scale_dpi(180, d),
                bottom: ry + row_h,
            },
            DT_LEFT,
        );
        let seg_ret_w = scale_dpi(340, d).min(inner_w - scale_dpi(190, d));
        let seg_y = ry + (row_h - seg_h) / 2;
        self.paint_segmented_row(
            mem_dc,
            ctx,
            pal,
            ox,
            oy,
            RECT {
                left: rx_right - seg_ret_w,
                top: seg_y,
                right: rx_right,
                bottom: seg_y + seg_h,
            },
            &[
                (
                    s.set_ret_opts[0],
                    ctx.retention == HistoryRetention::Session,
                    SettingsAction::SetRetention(HistoryRetention::Session),
                    None,
                ),
                (
                    s.set_ret_opts[1],
                    ctx.retention == HistoryRetention::Days1,
                    SettingsAction::SetRetention(HistoryRetention::Days1),
                    None,
                ),
                (
                    s.set_ret_opts[2],
                    ctx.retention == HistoryRetention::Days7,
                    SettingsAction::SetRetention(HistoryRetention::Days7),
                    None,
                ),
                (
                    s.set_ret_opts[3],
                    ctx.retention == HistoryRetention::Days30,
                    SettingsAction::SetRetention(HistoryRetention::Days30),
                    None,
                ),
            ],
        );
        draw_row_divider(mem_dc, pal, lx, rx_right, ry + row_h + row_gap / 2);
        ry += row_h + row_gap;

        // 行 2.2：历史存储占用显示 + 清空按钮
        draw_text_single(
            mem_dc,
            ctx.font_l2,
            pal.text_desc,
            s.set_lbl_hist_storage,
            RECT {
                left: lx,
                top: ry,
                right: lx + scale_dpi(160, d),
                bottom: ry + row_h,
            },
            DT_LEFT,
        );
        let clr_btn_w = scale_dpi(124, d);
        let clr_btn_h = scale_dpi(28, d);
        let approx_kb = (ctx.history_len * 2) / 3 + 1;
        let storage_note = match ctx.lang {
            Lang::ZhCn => {
                if ctx.retention == HistoryRetention::Session {
                    format!(
                        "内存环形缓冲：{}/{} 点（约 {} KB）· 退出即清空",
                        ctx.history_len, ctx.history_cap, approx_kb
                    )
                } else {
                    format!(
                        "内存缓存：{}/{} 点（约 {} KB）· 落盘归档配置已保存",
                        ctx.history_len, ctx.history_cap, approx_kb
                    )
                }
            }
            Lang::EnUs => {
                if ctx.retention == HistoryRetention::Session {
                    format!(
                        "Memory ring: {}/{} pts (~{} KB) · session-only",
                        ctx.history_len, ctx.history_cap, approx_kb
                    )
                } else {
                    format!(
                        "Memory ring: {}/{} pts (~{} KB) · disk archive policy saved",
                        ctx.history_len, ctx.history_cap, approx_kb
                    )
                }
            }
        };
        draw_text_single(
            mem_dc,
            ctx.font_l3,
            pal.text_muted,
            &storage_note,
            RECT {
                left: lx + scale_dpi(156, d),
                top: ry,
                right: rx_right - clr_btn_w - scale_dpi(12, d),
                bottom: ry + row_h,
            },
            DT_RIGHT | DT_END_ELLIPSIS,
        );
        self.paint_action_pill(
            mem_dc,
            ctx,
            ox,
            oy,
            RECT {
                left: rx_right - clr_btn_w,
                top: ry + (row_h - clr_btn_h) / 2,
                right: rx_right,
                bottom: ry + (row_h - clr_btn_h) / 2 + clr_btn_h,
            },
            s.set_btn_clear_history,
            PillStyle::DangerSoft(pal),
            SettingsAction::ClearHistory,
        );

        y = c2.bottom + card_gap;

        // ===== 卡片 4：窗口与启动行为 =====
        let cw_card = RECT {
            left: x0,
            top: y,
            right: x0 + inner_w,
            bottom: y + c_win_h,
        };
        draw_elevated_card(
            mem_dc,
            cw_card.left as f32 + 0.5,
            cw_card.top as f32 + 0.5,
            (cw_card.right - cw_card.left) as f32 - 1.0,
            (cw_card.bottom - cw_card.top) as f32 - 1.0,
            card_radius,
            colorref_to_argb(0xFF, pal.card),
            Some((colorref_to_argb(0xFF, pal.border), 1.0)),
            pal.is_dark,
        );
        draw_text_single(
            mem_dc,
            ctx.font_l2,
            pal.text_primary,
            s.set_card_window,
            RECT {
                left: cw_card.left + card_pad,
                top: cw_card.top + scale_dpi(9, d),
                right: cw_card.right - card_pad,
                bottom: cw_card.top + scale_dpi(30, d),
            },
            DT_LEFT,
        );
        ry = cw_card.top + scale_dpi(34, d);
        let sw_w = scale_dpi(38, d);
        let sw_h = scale_dpi(20, d);

        // 行 4.1：开机自动启动
        draw_text_single(
            mem_dc,
            ctx.font_l2,
            pal.text_desc,
            s.set_lbl_autostart,
            RECT {
                left: lx,
                top: ry,
                right: rx_right - sw_w - scale_dpi(12, d),
                bottom: ry + row_h,
            },
            DT_LEFT | DT_END_ELLIPSIS,
        );
        let sw1_rc = RECT {
            left: rx_right - sw_w,
            top: ry + (row_h - sw_h) / 2,
            right: rx_right,
            bottom: ry + (row_h - sw_h) / 2 + sw_h,
        };
        self.hits.push((
            RECT {
                left: sw1_rc.left + ox,
                top: sw1_rc.top + oy,
                right: sw1_rc.right + ox,
                bottom: sw1_rc.bottom + oy,
            },
            SettingsAction::ToggleAutoStart,
        ));
        draw_toggle_switch(
            mem_dc,
            sw1_rc.left as f32,
            sw1_rc.top as f32,
            sw_w as f32,
            sw_h as f32,
            ctx.autostart,
            colorref_to_argb(0xFF, pal.blue),
            colorref_to_argb(0xFF, pal.switch_off_bg),
            colorref_to_argb(0xFF, 0x00FF_FFFF),
        );
        draw_row_divider(mem_dc, pal, lx, rx_right, ry + row_h + row_gap / 2);
        ry += row_h + row_gap;

        // 行 4.2：关闭主窗口时最小化到托盘
        draw_text_single(
            mem_dc,
            ctx.font_l2,
            pal.text_desc,
            s.set_lbl_close_to_tray,
            RECT {
                left: lx,
                top: ry,
                right: rx_right - sw_w - scale_dpi(12, d),
                bottom: ry + row_h,
            },
            DT_LEFT | DT_END_ELLIPSIS,
        );
        let sw2_rc = RECT {
            left: rx_right - sw_w,
            top: ry + (row_h - sw_h) / 2,
            right: rx_right,
            bottom: ry + (row_h - sw_h) / 2 + sw_h,
        };
        self.hits.push((
            RECT {
                left: sw2_rc.left + ox,
                top: sw2_rc.top + oy,
                right: sw2_rc.right + ox,
                bottom: sw2_rc.bottom + oy,
            },
            SettingsAction::ToggleCloseToTray,
        ));
        draw_toggle_switch(
            mem_dc,
            sw2_rc.left as f32,
            sw2_rc.top as f32,
            sw_w as f32,
            sw_h as f32,
            ctx.close_to_tray,
            colorref_to_argb(0xFF, pal.blue),
            colorref_to_argb(0xFF, pal.switch_off_bg),
            colorref_to_argb(0xFF, 0x00FF_FFFF),
        );
        draw_row_divider(mem_dc, pal, lx, rx_right, ry + row_h + row_gap / 2);
        ry += row_h + row_gap;

        // 行 4.3：当前提权状态（只读徽章）
        draw_text_single(
            mem_dc,
            ctx.font_l2,
            pal.text_desc,
            s.set_lbl_priv_status,
            RECT {
                left: lx,
                top: ry,
                right: lx + scale_dpi(180, d),
                bottom: ry + row_h,
            },
            DT_LEFT,
        );
        let (priv_txt, priv_bg, priv_bd, priv_fg) = if ctx.debug_priv_enabled {
            (
                s.set_priv_admin_ok,
                pal.cool_badge_bg,
                pal.cool_badge_bd,
                pal.cool_badge_fg,
            )
        } else {
            (
                s.set_priv_limited,
                pal.elev_badge_bg,
                pal.elev_badge_bd,
                pal.elev_accent,
            )
        };
        paint_status_badge(
            mem_dc,
            ctx.font_l3,
            d,
            RECT {
                left: lx + scale_dpi(180, d),
                top: ry,
                right: rx_right,
                bottom: ry + row_h,
            },
            priv_txt,
            priv_bg,
            priv_bd,
            priv_fg,
        );

        y = cw_card.bottom + card_gap;

        // ===== 卡片 5：内核硬件传感器（PawnIO 一键配置助手 + 折叠维护项） =====
        let c3 = RECT {
            left: x0,
            top: y,
            right: x0 + inner_w,
            bottom: y + c3_h,
        };
        draw_elevated_card(
            mem_dc,
            c3.left as f32 + 0.5,
            c3.top as f32 + 0.5,
            (c3.right - c3.left) as f32 - 1.0,
            (c3.bottom - c3.top) as f32 - 1.0,
            card_radius,
            colorref_to_argb(0xFF, pal.card),
            Some((colorref_to_argb(0xFF, pal.border), 1.0)),
            pal.is_dark,
        );
        draw_text_single(
            mem_dc,
            ctx.font_l2,
            pal.text_primary,
            s.set_card_pawnio,
            RECT {
                left: c3.left + card_pad,
                top: c3.top + scale_dpi(9, d),
                right: c3.right - scale_dpi(160, d),
                bottom: c3.top + scale_dpi(30, d),
            },
            DT_LEFT,
        );

        // 卡片右上角总体运行状态微胶囊
        let (live_txt, live_bg, live_bd, live_fg) = match ctx.pawnio_status {
            PawnIoStatus::Active => (
                s.set_status_active,
                pal.cool_badge_bg,
                pal.cool_badge_bd,
                pal.cool_badge_fg,
            ),
            PawnIoStatus::OpenFailed => (
                s.set_status_blocked,
                pal.elev_badge_bg,
                pal.elev_badge_bd,
                pal.elev_accent,
            ),
            PawnIoStatus::UnsupportedCpu => (
                s.set_status_unsupported,
                pal.neutral_pill_bg,
                pal.neutral_pill_bd,
                pal.text_muted,
            ),
            PawnIoStatus::DriverNotInstalled | PawnIoStatus::ModuleMissing => (
                if ctx.pawnio_diag.driver_installed {
                    s.set_status_missing
                } else {
                    s.set_status_not_installed
                },
                pal.elev_badge_bg,
                pal.elev_badge_bd,
                pal.elev_accent,
            ),
        };
        paint_status_badge(
            mem_dc,
            ctx.font_l3,
            d,
            RECT {
                left: rx_right - scale_dpi(190, d),
                top: c3.top + scale_dpi(10, d),
                right: rx_right,
                bottom: c3.top + scale_dpi(32, d),
            },
            live_txt,
            live_bg,
            live_bd,
            live_fg,
        );

        // 内嵌微灰传感器状态子面板
        let sub = RECT {
            left: lx,
            top: c3.top + scale_dpi(36, d),
            right: rx_right,
            bottom: c3.top + scale_dpi(36, d) + sub_h,
        };
        draw_round_rect(
            mem_dc,
            sub.left as f32 + 0.5,
            sub.top as f32 + 0.5,
            (sub.right - sub.left) as f32 - 1.0,
            (sub.bottom - sub.top) as f32 - 1.0,
            scale_dpi(9, d) as f32,
            Some(colorref_to_argb(0xFF, pal.subcard_bg)),
            Some((colorref_to_argb(0xFF, pal.subcard_border), 1.0)),
        );

        let sub_pad = scale_dpi(12, d);
        let sub_row_h = scale_dpi(24, d);
        let s_lx = sub.left + sub_pad;
        let s_rx = sub.right - sub_pad;
        let mut sy = sub.top + scale_dpi(9, d);

        // 子行 1：识别处理器型号
        let cpu_display = if ctx.cpu_name.is_empty() {
            ctx.pawnio_diag.cpu_kind.cpu_label(ctx.lang).to_owned()
        } else {
            format!(
                "{}  ·  {}",
                ctx.cpu_name,
                ctx.pawnio_diag.cpu_kind.cpu_label(ctx.lang)
            )
        };
        draw_text_single(
            mem_dc,
            ctx.font_l3,
            pal.text_muted,
            s.set_lbl_cpu_model,
            RECT {
                left: s_lx,
                top: sy,
                right: s_lx + scale_dpi(110, d),
                bottom: sy + sub_row_h,
            },
            DT_LEFT,
        );
        draw_text_single(
            mem_dc,
            ctx.font_l2,
            pal.text_primary,
            &cpu_display,
            RECT {
                left: s_lx + scale_dpi(114, d),
                top: sy,
                right: s_rx,
                bottom: sy + sub_row_h,
            },
            DT_LEFT | DT_END_ELLIPSIS,
        );
        sy += sub_row_h;

        // 子行 2：PawnIO 驱动状态 + CPU 签名模块状态（左右两栏）
        let mid_x = (s_lx + s_rx) / 2;
        draw_text_single(
            mem_dc,
            ctx.font_l3,
            pal.text_muted,
            s.set_lbl_driver_status,
            RECT {
                left: s_lx,
                top: sy,
                right: s_lx + scale_dpi(110, d),
                bottom: sy + sub_row_h,
            },
            DT_LEFT,
        );
        let drv_txt = if ctx.pawnio_diag.driver_installed {
            format!("● {}", s.set_status_installed)
        } else {
            format!("○ {}", s.set_status_not_installed)
        };
        draw_text_single(
            mem_dc,
            ctx.font_l2,
            if ctx.pawnio_diag.driver_installed {
                pal.cool_badge_fg
            } else {
                pal.elev_accent
            },
            &drv_txt,
            RECT {
                left: s_lx + scale_dpi(114, d),
                top: sy,
                right: mid_x - scale_dpi(12, d),
                bottom: sy + sub_row_h,
            },
            DT_LEFT | DT_END_ELLIPSIS,
        );

        draw_text_single(
            mem_dc,
            ctx.font_l3,
            pal.text_muted,
            s.set_lbl_module_status,
            RECT {
                left: mid_x,
                top: sy,
                right: mid_x + scale_dpi(110, d),
                bottom: sy + sub_row_h,
            },
            DT_LEFT,
        );
        let mod_name = ctx.pawnio_diag.cpu_kind.module_filename();
        let mod_txt = if ctx.pawnio_diag.module_ready {
            format!("● {} ({})", s.set_status_ready, mod_name)
        } else {
            format!("○ {} ({})", s.set_status_missing, mod_name)
        };
        draw_text_single(
            mem_dc,
            ctx.font_l2,
            if ctx.pawnio_diag.module_ready {
                pal.cool_badge_fg
            } else {
                pal.elev_accent
            },
            &mod_txt,
            RECT {
                left: mid_x + scale_dpi(112, d),
                top: sy,
                right: s_rx,
                bottom: sy + sub_row_h,
            },
            DT_LEFT | DT_END_ELLIPSIS,
        );
        sy += sub_row_h;

        // 子行 3：目标模块目录路径
        draw_text_single(
            mem_dc,
            ctx.font_l3,
            pal.text_muted,
            s.set_lbl_module_dir,
            RECT {
                left: s_lx,
                top: sy,
                right: s_lx + scale_dpi(110, d),
                bottom: sy + sub_row_h,
            },
            DT_LEFT,
        );
        let dir_str = ctx
            .pawnio_diag
            .module_path
            .as_ref()
            .and_then(|p| p.parent())
            .unwrap_or(&ctx.pawnio_diag.target_dir)
            .to_string_lossy()
            .into_owned();
        draw_text_single(
            mem_dc,
            ctx.font_l3,
            pal.text_diag,
            &dir_str,
            RECT {
                left: s_lx + scale_dpi(114, d),
                top: sy,
                right: s_rx,
                bottom: sy + sub_row_h,
            },
            DT_LEFT | DT_PATH_ELLIPSIS,
        );

        // 操作按钮栏（正常运行态下折叠驱动安装/重部署按钮，保持卡片清爽）
        let by = sub.bottom + scale_dpi(12, d);
        let btn_gap = scale_dpi(8, d);
        if active_pawnio {
            let w_redetect = scale_dpi(142, d);
            let w_dir = scale_dpi(116, d);
            self.paint_action_pill(
                mem_dc,
                ctx,
                ox,
                oy,
                RECT {
                    left: lx,
                    top: by,
                    right: lx + w_redetect,
                    bottom: by + btn_row_h,
                },
                s.set_btn_redetect,
                PillStyle::TealAccent(pal),
                SettingsAction::RedetectPawnIo,
            );
            self.paint_action_pill(
                mem_dc,
                ctx,
                ox,
                oy,
                RECT {
                    left: lx + w_redetect + btn_gap,
                    top: by,
                    right: lx + w_redetect + btn_gap + w_dir,
                    bottom: by + btn_row_h,
                },
                s.set_btn_open_dir,
                PillStyle::Neutral(pal),
                SettingsAction::OpenPawnIoDir,
            );

            let maint_lbl = if self.pawnio_maint_expanded {
                match ctx.lang {
                    Lang::ZhCn => "维护与重装驱动 ▴",
                    Lang::EnUs => "Driver maintenance ▴",
                }
            } else {
                s.set_pawnio_maint
            };
            let mw = measure_text_width(mem_dc, ctx.font_l3, maint_lbl) + scale_dpi(16, d);
            let maint_rc = RECT {
                left: (rx_right - mw).max(lx + w_redetect + btn_gap + w_dir + btn_gap),
                top: by,
                right: rx_right,
                bottom: by + btn_row_h,
            };
            let hit_idx = self.hits.len();
            self.hits.push((
                RECT {
                    left: maint_rc.left + ox,
                    top: maint_rc.top + oy,
                    right: maint_rc.right + ox,
                    bottom: maint_rc.bottom + oy,
                },
                SettingsAction::TogglePawnIoMaint,
            ));
            let m_hov = self.hover_idx == Some(hit_idx);
            if m_hov {
                draw_round_rect(
                    mem_dc,
                    maint_rc.left as f32,
                    maint_rc.top as f32,
                    (maint_rc.right - maint_rc.left) as f32,
                    (maint_rc.bottom - maint_rc.top) as f32,
                    scale_dpi(7, d) as f32,
                    Some(colorref_to_argb(0xFF, pal.bg_hover)),
                    None,
                );
            }
            draw_text_single(
                mem_dc,
                ctx.font_l3,
                pal.text_secondary,
                maint_lbl,
                maint_rc,
                DT_CENTER | DT_END_ELLIPSIS,
            );

            if self.pawnio_maint_expanded {
                let by2 = by + btn_row_h + scale_dpi(8, d);
                let half_w = (rx_right - lx - btn_gap) / 2;
                self.paint_action_pill(
                    mem_dc,
                    ctx,
                    ox,
                    oy,
                    RECT {
                        left: lx,
                        top: by2,
                        right: lx + half_w,
                        bottom: by2 + btn_row_h,
                    },
                    s.set_btn_install_driver,
                    PillStyle::Neutral(pal),
                    SettingsAction::InstallPawnIoDriver,
                );
                self.paint_action_pill(
                    mem_dc,
                    ctx,
                    ox,
                    oy,
                    RECT {
                        left: lx + half_w + btn_gap,
                        top: by2,
                        right: rx_right,
                        bottom: by2 + btn_row_h,
                    },
                    s.set_btn_deploy_modules,
                    PillStyle::Neutral(pal),
                    SettingsAction::DeployPawnIoModules,
                );
            }
        } else {
            let btn_total_w = rx_right - lx - btn_gap * 3;
            let w1 = (btn_total_w * 27) / 100;
            let w2 = (btn_total_w * 31) / 100;
            let w3 = (btn_total_w * 21) / 100;
            let w4 = btn_total_w - w1 - w2 - w3;

            let drv_style = if !ctx.pawnio_diag.driver_installed {
                PillStyle::PrimaryBlue(pal)
            } else {
                PillStyle::Neutral(pal)
            };
            let mod_style = if ctx.pawnio_diag.driver_installed && !ctx.pawnio_diag.module_ready {
                PillStyle::PrimaryBlue(pal)
            } else {
                PillStyle::Neutral(pal)
            };

            let mut bx = lx;
            self.paint_action_pill(
                mem_dc,
                ctx,
                ox,
                oy,
                RECT {
                    left: bx,
                    top: by,
                    right: bx + w1,
                    bottom: by + btn_row_h,
                },
                s.set_btn_install_driver,
                drv_style,
                SettingsAction::InstallPawnIoDriver,
            );
            bx += w1 + btn_gap;
            self.paint_action_pill(
                mem_dc,
                ctx,
                ox,
                oy,
                RECT {
                    left: bx,
                    top: by,
                    right: bx + w2,
                    bottom: by + btn_row_h,
                },
                s.set_btn_deploy_modules,
                mod_style,
                SettingsAction::DeployPawnIoModules,
            );
            bx += w2 + btn_gap;
            self.paint_action_pill(
                mem_dc,
                ctx,
                ox,
                oy,
                RECT {
                    left: bx,
                    top: by,
                    right: bx + w3,
                    bottom: by + btn_row_h,
                },
                s.set_btn_open_dir,
                PillStyle::Neutral(pal),
                SettingsAction::OpenPawnIoDir,
            );
            bx += w3 + btn_gap;
            self.paint_action_pill(
                mem_dc,
                ctx,
                ox,
                oy,
                RECT {
                    left: bx,
                    top: by,
                    right: bx + w4,
                    bottom: by + btn_row_h,
                },
                s.set_btn_redetect,
                PillStyle::TealAccent(pal),
                SettingsAction::RedetectPawnIo,
            );
        }

        // 底部极简版本与版权尾注
        let fy = c3.bottom + scale_dpi(12, d);
        draw_text_single(
            mem_dc,
            ctx.font_l3,
            pal.text_muted,
            s.set_footer_version,
            RECT {
                left: x0,
                top: fy,
                right: x0 + inner_w,
                bottom: fy + footer_h,
            },
            DT_CENTER | DT_END_ELLIPSIS,
        );

        // 若窗口高度较小产生垂直滚动，右侧绘制克制苹果细滑块
        if self.max_scroll > 0 && ch > scale_dpi(40, d) {
            let track_h = (ch - scale_dpi(16, d)).max(24);
            let thumb_h = ((ch * track_h) / total_h.max(ch)).max(scale_dpi(28, d));
            let travel = (track_h - thumb_h).max(1);
            let thumb_y = scale_dpi(8, d) + (self.scroll_y * travel) / self.max_scroll.max(1);
            let sb_w = scale_dpi(4, d);
            draw_round_rect(
                mem_dc,
                (cw - scale_dpi(7, d)) as f32,
                thumb_y as f32,
                sb_w as f32,
                thumb_h as f32,
                sb_w as f32 * 0.5,
                Some(colorref_to_argb(0x66, pal.text_muted)),
                None,
            );
        }

        BitBlt(target_hdc, ox, oy, cw, ch, mem_dc, 0, 0, SRCCOPY);
        SelectObject(mem_dc, old_bm);
        DeleteObject(mem_bm as *mut c_void);
        DeleteDC(mem_dc);
    }

    unsafe fn paint_segmented_row(
        &mut self,
        hdc: HDC,
        ctx: &SettingsPaintCtx,
        pal: &ThemePalette,
        ox: i32,
        oy: i32,
        track: RECT,
        items: &[(&str, bool, SettingsAction, Option<bool>)],
    ) {
        let d = ctx.dpi;
        let n = items.len().max(1) as i32;
        draw_round_rect(
            hdc,
            track.left as f32 + 0.5,
            track.top as f32 + 0.5,
            (track.right - track.left) as f32 - 1.0,
            (track.bottom - track.top) as f32 - 1.0,
            scale_dpi(8, d) as f32,
            Some(colorref_to_argb(0xFF, pal.seg_track)),
            Some((colorref_to_argb(0xFF, pal.seg_border), 1.0)),
        );

        let pad = scale_dpi(2, d);
        let inner_w = (track.right - track.left - pad * 2).max(20);
        let inner_h = (track.bottom - track.top - pad * 2).max(16);
        let seg_y = track.top + pad;
        let mut sx = track.left + pad;
        for (idx, &(label, active, action, icon_is_dark)) in items.iter().enumerate() {
            let bw = if idx as i32 + 1 == n {
                (track.right - pad) - sx
            } else {
                inner_w / n
            };
            let item_rc = RECT {
                left: sx,
                top: seg_y,
                right: sx + bw,
                bottom: seg_y + inner_h,
            };
            let hit_rc = RECT {
                left: item_rc.left + ox,
                top: item_rc.top + oy,
                right: item_rc.right + ox,
                bottom: item_rc.bottom + oy,
            };
            let hit_idx = self.hits.len();
            self.hits.push((hit_rc, action));
            let hovered = self.hover_idx == Some(hit_idx);

            if active {
                draw_segment_thumb(
                    hdc,
                    item_rc.left as f32 + 0.5,
                    item_rc.top as f32 + 0.5,
                    (item_rc.right - item_rc.left) as f32 - 1.0,
                    (item_rc.bottom - item_rc.top) as f32 - 1.0,
                    scale_dpi(6, d) as f32,
                    colorref_to_argb(0xFF, pal.seg_thumb),
                    pal.seg_thumb_border_argb,
                    pal.is_dark,
                );
            } else if hovered {
                draw_round_rect(
                    hdc,
                    item_rc.left as f32 + 0.5,
                    item_rc.top as f32 + 0.5,
                    (item_rc.right - item_rc.left) as f32 - 1.0,
                    (item_rc.bottom - item_rc.top) as f32 - 1.0,
                    scale_dpi(6, d) as f32,
                    Some(colorref_to_argb(0xFF, pal.nav_hover_bg)),
                    None,
                );
            }

            let text_col = if active {
                pal.text_primary
            } else {
                pal.text_desc
            };

            if let Some(is_moon) = icon_is_dark {
                let icon_sz = scale_dpi(12, d) as f32;
                let icon_cx = item_rc.left as f32 + scale_dpi(16, d) as f32;
                let icon_cy = (item_rc.top + item_rc.bottom) as f32 * 0.5;
                let stroke = (1.4 * d as f32 / 96.0).max(1.25);
                draw_icon_sun_moon(hdc, icon_cx, icon_cy, icon_sz, is_moon, stroke, pal.num_warn);
                draw_text_single(
                    hdc,
                    ctx.font_l3,
                    text_col,
                    label,
                    RECT {
                        left: item_rc.left + scale_dpi(18, d),
                        top: item_rc.top,
                        right: item_rc.right - scale_dpi(4, d),
                        bottom: item_rc.bottom,
                    },
                    DT_CENTER | DT_END_ELLIPSIS,
                );
            } else {
                draw_text_single(
                    hdc,
                    ctx.font_l3,
                    text_col,
                    label,
                    item_rc,
                    DT_CENTER | DT_END_ELLIPSIS,
                );
            }

            sx += bw;
        }
    }

    unsafe fn paint_action_pill(
        &mut self,
        hdc: HDC,
        ctx: &SettingsPaintCtx,
        ox: i32,
        oy: i32,
        rc: RECT,
        label: &str,
        style: PillStyle,
        action: SettingsAction,
    ) {
        let hit_rc = RECT {
            left: rc.left + ox,
            top: rc.top + oy,
            right: rc.right + ox,
            bottom: rc.bottom + oy,
        };
        let hit_idx = self.hits.len();
        self.hits.push((hit_rc, action));
        let hovered = self.hover_idx == Some(hit_idx);
        let (bg, bd, fg) = style.colors(hovered);
        draw_round_rect(
            hdc,
            rc.left as f32 + 0.5,
            rc.top as f32 + 0.5,
            (rc.right - rc.left) as f32 - 1.0,
            (rc.bottom - rc.top) as f32 - 1.0,
            scale_dpi(8, ctx.dpi) as f32,
            Some(colorref_to_argb(0xFF, bg)),
            Some((colorref_to_argb(0xFF, bd), 1.0)),
        );
        draw_text_single(
            hdc,
            ctx.font_l3,
            fg,
            label,
            RECT {
                left: rc.left + scale_dpi(6, ctx.dpi),
                top: rc.top,
                right: rc.right - scale_dpi(6, ctx.dpi),
                bottom: rc.bottom,
            },
            DT_CENTER | DT_END_ELLIPSIS,
        );
    }
}

#[derive(Clone, Copy)]
enum PillStyle<'a> {
    PrimaryBlue(&'a ThemePalette),
    TealAccent(&'a ThemePalette),
    DangerSoft(&'a ThemePalette),
    Neutral(&'a ThemePalette),
}

impl<'a> PillStyle<'a> {
    fn colors(self, hovered: bool) -> (u32, u32, u32) {
        match self {
            Self::PrimaryBlue(p) => {
                let bg = if hovered { p.blue_hover } else { p.blue };
                (bg, bg, 0x00FF_FFFF)
            }
            Self::TealAccent(p) => {
                let bg = if hovered { p.teal_hover_bg } else { p.teal_bg };
                (bg, p.teal_bd, p.teal_fg)
            }
            Self::DangerSoft(p) => {
                let bg = if hovered { p.danger_solid } else { p.danger_bg };
                let fg = if hovered { 0x00FF_FFFF } else { p.danger_text };
                let bd = if hovered { p.danger_solid } else { p.danger_border };
                (bg, bd, fg)
            }
            Self::Neutral(p) => {
                let bg = if hovered { p.btn_hover_bg } else { p.dock_pill_bg };
                let bd = if hovered { p.btn_hover_border } else { p.border };
                (bg, bd, p.text_primary)
            }
        }
    }
}

unsafe fn paint_status_badge(
    hdc: HDC,
    font: HFONT,
    dpi: u32,
    rc: RECT,
    text: &str,
    bg: u32,
    bd: u32,
    fg: u32,
) {
    let tw = measure_text_width(hdc, font, text);
    let badge_w = (tw + scale_dpi(18, dpi)).min(rc.right - rc.left).max(scale_dpi(64, dpi));
    let badge_h = scale_dpi(20, dpi);
    let by = rc.top + ((rc.bottom - rc.top) - badge_h) / 2;
    let brc = RECT {
        left: rc.right - badge_w,
        top: by,
        right: rc.right,
        bottom: by + badge_h,
    };
    draw_round_rect(
        hdc,
        brc.left as f32 + 0.5,
        brc.top as f32 + 0.5,
        (brc.right - brc.left) as f32 - 1.0,
        (brc.bottom - brc.top) as f32 - 1.0,
        (badge_h as f32) * 0.5,
        Some(colorref_to_argb(0xFF, bg)),
        Some((colorref_to_argb(0xFF, bd), 1.0)),
    );
    draw_text_single(hdc, font, fg, text, brc, DT_CENTER | DT_END_ELLIPSIS);
}

unsafe fn draw_row_divider(hdc: HDC, pal: &ThemePalette, x1: i32, x2: i32, y: i32) {
    let br = CreateSolidBrush(pal.row_line);
    let r = RECT {
        left: x1,
        top: y,
        right: x2,
        bottom: y + 1,
    };
    FillRect(hdc, &r, br);
    DeleteObject(br as *mut c_void);
}

unsafe fn draw_text_single(hdc: HDC, font: HFONT, color: u32, text: &str, mut rc: RECT, flags: u32) {
    let old_font = SelectObject(hdc, font as *mut c_void);
    let old_bk = SetBkMode(hdc, TRANSPARENT as i32);
    SetTextColor(hdc, color);
    let w = to_wide(text);
    let len = (w.len().saturating_sub(1)) as i32;
    DrawTextW(
        hdc,
        w.as_ptr(),
        len,
        &mut rc,
        DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | flags,
    );
    SetBkMode(hdc, old_bk);
    SelectObject(hdc, old_font);
}

unsafe fn measure_text_width(hdc: HDC, font: HFONT, text: &str) -> i32 {
    let old_font = SelectObject(hdc, font as *mut c_void);
    let mut sz = windows_sys::Win32::Foundation::SIZE { cx: 0, cy: 0 };
    let w = to_wide(text);
    let len = (w.len().saturating_sub(1)) as i32;
    windows_sys::Win32::Graphics::Gdi::GetTextExtentPoint32W(hdc, w.as_ptr(), len, &mut sz);
    SelectObject(hdc, old_font);
    sz.cx
}

#[inline]
fn scale_dpi(px: i32, dpi: u32) -> i32 {
    ((px as i64 * dpi as i64 + 48) / 96) as i32
}
