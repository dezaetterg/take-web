pub mod adaptive_color;
pub mod app_menu;
pub mod downloads_popover;
pub mod find_bar;
#[cfg(test)]
pub(crate) mod gtk_test;
pub mod header_bar;
pub mod history_popover;
pub mod icons;
pub mod omnibox_popup;
pub mod permission_bar;
pub mod private_lock_dialog;
pub mod search_engine_popover;
pub mod settings_window;
pub mod shield_popover;
pub mod sidebar;
pub(crate) mod styles;
pub mod tab;
pub mod tab_overview_dock;
pub mod translate_popover;
pub mod window;

pub use window::BrowserWindow;
