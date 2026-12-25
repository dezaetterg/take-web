use gtk4::gdk::Display;
use gtk4::CssProvider;
use libadwaita as adw;
use std::cell::RefCell;

const PALETTE_DARK: &str = include_str!("../../resources/css/palette_dark.css");
const PALETTE_LIGHT: &str = include_str!("../../resources/css/palette_light.css");
const SHELL_CSS: &str = include_str!("../../resources/css/shell.css");
const SIDEBAR_CSS: &str = include_str!("../../resources/css/sidebar.css");
const POPOVERS_CSS: &str = include_str!("../../resources/css/popovers.css");
const OVERLAYS_CSS: &str = include_str!("../../resources/css/overlays.css");
const SETTINGS_WINDOW_CSS: &str = include_str!("../../resources/css/settings_window.css");

use crate::ui::adaptive_color::{self, AdaptiveColorMode, Rgb};

struct ActiveStyleState {
    provider: CssProvider,
    mode: String,
    is_dark: bool,
}

struct ActiveAdaptiveState {
    provider: CssProvider,
    key: (Rgb, AdaptiveColorMode, bool),
}

thread_local! {
    static ACTIVE_STYLE: RefCell<Option<ActiveStyleState>> = const { RefCell::new(None) };
    static ADAPTIVE_STYLE: RefCell<Option<ActiveAdaptiveState>> = const { RefCell::new(None) };
}

static ACTIVE_THEME_DARK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn is_active_theme_dark() -> bool {
    ACTIVE_THEME_DARK.load(std::sync::atomic::Ordering::Relaxed)
}

/// Assembles the complete GTK4 stylesheet by prepending the active theme palette
/// followed by the modular component stylesheets.
pub(crate) fn build_stylesheet(is_dark: bool) -> String {
    let palette = if is_dark { PALETTE_DARK } else { PALETTE_LIGHT };
    let total_len = palette.len()
        + SHELL_CSS.len()
        + SIDEBAR_CSS.len()
        + POPOVERS_CSS.len()
        + OVERLAYS_CSS.len()
        + SETTINGS_WINDOW_CSS.len()
        + 20;
    let mut combined = String::with_capacity(total_len);
    combined.push_str(palette);
    combined.push('\n');
    combined.push_str(SHELL_CSS);
    combined.push('\n');
    combined.push_str(SIDEBAR_CSS);
    combined.push('\n');
    combined.push_str(POPOVERS_CSS);
    combined.push('\n');
    combined.push_str(OVERLAYS_CSS);
    combined.push('\n');
    combined.push_str(SETTINGS_WINDOW_CSS);
    combined
}

/// Applies (or swaps) the browser CSS provider and icon theme mode on the default GDK display.
/// No-ops if both `mode` and `is_dark` already match the currently installed provider.
pub(crate) fn apply_style(mode: &str, is_dark: bool) {
    ACTIVE_THEME_DARK.store(is_dark, std::sync::atomic::Ordering::Relaxed);
    let normalized = if mode == "system" {
        "system"
    } else {
        "takeweb"
    };

    let Some(display) = Display::default() else {
        return;
    };

    ACTIVE_STYLE.with(|cell| {
        if let Some(current) = cell.borrow().as_ref() {
            if current.mode == normalized && current.is_dark == is_dark {
                return;
            }
        }

        if let Some(old) = cell.borrow_mut().take() {
            gtk4::style_context_remove_provider_for_display(&display, &old.provider);
        }

        let provider = CssProvider::new();
        let css = build_stylesheet(is_dark);
        provider.load_from_string(&css);

        let priority = if normalized == "system" {
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION
        } else {
            gtk4::STYLE_PROVIDER_PRIORITY_USER + 50
        };

        gtk4::style_context_add_provider_for_display(&display, &provider, priority);
        *cell.borrow_mut() = Some(ActiveStyleState {
            provider,
            mode: normalized.to_string(),
            is_dark,
        });

        crate::ui::icons::apply_icon_theme_mode(&display, normalized);
    });

    if normalized == "system" {
        clear_adaptive_provider(&display);
    }
}

fn clear_adaptive_provider(display: &Display) {
    ADAPTIVE_STYLE.with(|cell| {
        if let Some(old) = cell.borrow_mut().take() {
            gtk4::style_context_remove_provider_for_display(display, &old.provider);
        }
    });
}

/// Installs or removes the adaptive chrome palette provider above the base stylesheet.
pub(crate) fn apply_adaptive_color(
    color: Option<Rgb>,
    mode: AdaptiveColorMode,
    base_is_dark: bool,
    gtk_theme_mode: &str,
) {
    let Some(display) = Display::default() else {
        return;
    };
    if gtk_theme_mode == "system" || mode == AdaptiveColorMode::Off {
        clear_adaptive_provider(&display);
        return;
    }
    let Some(rgb) = color else {
        clear_adaptive_provider(&display);
        return;
    };

    let next_key = (rgb, mode, base_is_dark);
    ADAPTIVE_STYLE.with(|cell| {
        if let Some(current) = cell.borrow().as_ref() {
            if current.key == next_key {
                return;
            }
        }
        if let Some(old) = cell.borrow_mut().take() {
            gtk4::style_context_remove_provider_for_display(&display, &old.provider);
        }
        let css = adaptive_color::build_adaptive_palette_css(rgb, mode, base_is_dark);
        if css.is_empty() {
            return;
        }
        let provider = CssProvider::new();
        provider.load_from_string(&css);
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_USER + 51,
        );
        *cell.borrow_mut() = Some(ActiveAdaptiveState {
            provider,
            key: next_key,
        });
    });
}

/// Resolves dark-mode boolean from persisted `"theme"` setting (`"light"`, `"dark"`, `"system"`).
pub(crate) fn resolve_initial_is_dark(theme_setting: Option<&str>) -> bool {
    match theme_setting {
        Some("light") => false,
        Some("system") | Some("auto") => adw::StyleManager::default().is_dark(),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn extract_defined_tokens(css: &str) -> BTreeSet<&str> {
        css.lines()
            .filter_map(|line| {
                let trimmed = line.trim_start();
                let rest = trimmed.strip_prefix("@define-color ")?;
                rest.split_whitespace().next()
            })
            .collect()
    }

    fn extract_referenced_take_tokens(css: &str) -> BTreeSet<String> {
        let mut tokens = BTreeSet::new();
        let bytes = css.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'@' && css[i + 1..].starts_with("take_") {
                let start = i + 1;
                let mut end = start;
                while end < bytes.len()
                    && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_')
                {
                    end += 1;
                }
                tokens.insert(css[start..end].to_string());
                i = end;
            } else {
                i += 1;
            }
        }
        tokens
    }

    #[test]
    fn palettes_define_identical_token_sets() {
        let dark = extract_defined_tokens(PALETTE_DARK);
        let light = extract_defined_tokens(PALETTE_LIGHT);
        assert!(!dark.is_empty(), "dark palette must define tokens");
        let only_dark: Vec<_> = dark.difference(&light).copied().collect();
        let only_light: Vec<_> = light.difference(&dark).copied().collect();
        assert!(
            only_dark.is_empty() && only_light.is_empty(),
            "palette token mismatch: only_dark={only_dark:?}, only_light={only_light:?}"
        );
    }

    #[test]
    fn all_referenced_take_tokens_exist_in_palettes() {
        let dark = extract_defined_tokens(PALETTE_DARK);
        let light = extract_defined_tokens(PALETTE_LIGHT);
        let component_css = [
            SHELL_CSS,
            SIDEBAR_CSS,
            POPOVERS_CSS,
            OVERLAYS_CSS,
            SETTINGS_WINDOW_CSS,
        ]
        .join("\n");
        let referenced = extract_referenced_take_tokens(&component_css);
        assert!(
            !referenced.is_empty(),
            "component CSS should reference @take_* semantic tokens"
        );

        let missing_dark: Vec<_> = referenced
            .iter()
            .filter(|tok| !dark.contains(tok.as_str()))
            .collect();
        let missing_light: Vec<_> = referenced
            .iter()
            .filter(|tok| !light.contains(tok.as_str()))
            .collect();

        assert!(
            missing_dark.is_empty() && missing_light.is_empty(),
            "undefined @take_* tokens: missing_dark={missing_dark:?}, missing_light={missing_light:?}"
        );
    }

    #[test]
    fn light_mode_overrides_minimized() {
        let component_css = [
            SHELL_CSS,
            SIDEBAR_CSS,
            POPOVERS_CSS,
            OVERLAYS_CSS,
            SETTINGS_WINDOW_CSS,
        ]
        .join("\n");
        let count = component_css.matches(".light-mode").count();
        assert!(
            count < 30,
            "expected minimal .light-mode overrides thanks to dual palettes, found {count}"
        );
    }
}
