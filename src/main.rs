#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod connections;
mod hardware;
mod i18n;
mod pawnio;
mod perf_ui;
mod process;
mod rules;
mod settings_ui;
mod startup;
mod tags;
mod theme;
mod ui;
mod win_api;

use win_api::enable_debug_privilege;
use win_api::gdiplus::GdiplusGuard;

fn main() {
    let debug_priv_enabled = enable_debug_privilege();
    let _comctl_ok = ui::init_common_controls();
    let _gdip_guard = GdiplusGuard::startup();

    #[cfg(debug_assertions)]
    println!(
        "[ClearPulse] SeDebugPrivilege={debug_priv_enabled}, InitCommonControlsEx={_comctl_ok}"
    );

    ui::run_main_window(debug_priv_enabled);
}
