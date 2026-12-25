#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdaptiveColorMode {
    Off,
    Tinted,
    Full,
}

impl AdaptiveColorMode {
    pub fn from_setting(val: &str) -> Self {
        match val.trim().to_ascii_lowercase().as_str() {
            "off" => Self::Off,
            "tinted" => Self::Tinted,
            _ => Self::Full,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    fn rgba(self, alpha: f64) -> String {
        format!("rgba({}, {}, {}, {:.2})", self.r, self.g, self.b, alpha)
    }
}

const WHITE: Rgb = Rgb::new(255, 255, 255);
const DARK_INK: Rgb = Rgb::new(20, 23, 29);
const NEUTRAL_DARK_BG: Rgb = Rgb::new(26, 29, 36);
const NEUTRAL_LIGHT_BG: Rgb = Rgb::new(240, 242, 245);

fn srgb_to_linear(channel: u8) -> f64 {
    let c = channel as f64 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn relative_luminance(c: Rgb) -> f64 {
    0.2126 * srgb_to_linear(c.r) + 0.7152 * srgb_to_linear(c.g) + 0.0722 * srgb_to_linear(c.b)
}

pub fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

pub fn rgb_to_hsl(c: Rgb) -> (f64, f64, f64) {
    let r = c.r as f64 / 255.0;
    let g = c.g as f64 / 255.0;
    let b = c.b as f64 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    if d.abs() < 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if (max - r).abs() < 1e-6 {
        ((g - b) / d + if g < b { 6.0 } else { 0.0 }) / 6.0
    } else if (max - g).abs() < 1e-6 {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    (h, s, l)
}

fn hue_to_rgb(p: f64, q: f64, mut t: f64) -> f64 {
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        p + (q - p) * 6.0 * t
    } else if t < 0.5 {
        q
    } else if t < 2.0 / 3.0 {
        p + (q - p) * (2.0 / 3.0 - t) * 6.0
    } else {
        p
    }
}

pub fn hsl_to_rgb(h: f64, s: f64, l: f64) -> Rgb {
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);
    if s.abs() < 1e-6 {
        let v = (l * 255.0).round().clamp(0.0, 255.0) as u8;
        return Rgb::new(v, v, v);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let r = (hue_to_rgb(p, q, h + 1.0 / 3.0) * 255.0)
        .round()
        .clamp(0.0, 255.0) as u8;
    let g = (hue_to_rgb(p, q, h) * 255.0).round().clamp(0.0, 255.0) as u8;
    let b = (hue_to_rgb(p, q, h - 1.0 / 3.0) * 255.0)
        .round()
        .clamp(0.0, 255.0) as u8;
    Rgb::new(r, g, b)
}

pub fn mix_rgb(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| -> u8 {
        ((x as f64) * (1.0 - t) + (y as f64) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Rgb::new(lerp(a.r, b.r), lerp(a.g, b.g), lerp(a.b, b.b))
}

fn shift_lightness(c: Rgb, delta: f64) -> Rgb {
    let (h, s, l) = rgb_to_hsl(c);
    hsl_to_rgb(h, s, (l + delta).clamp(0.0, 1.0))
}

fn ensure_contrast(mut fg: Rgb, bg: Rgb, min_ratio: f64, prefer_light: bool) -> Rgb {
    let target = if prefer_light { WHITE } else { DARK_INK };
    for step in 0..=16 {
        if contrast_ratio(fg, bg) >= min_ratio {
            return fg;
        }
        fg = mix_rgb(fg, target, step as f64 / 16.0);
    }
    target
}

/// Resolves the effective chrome base color and whether foreground ink should be light (`is_dark`).
pub fn resolve_chrome_base(raw: Rgb, mode: AdaptiveColorMode, base_is_dark: bool) -> (Rgb, bool) {
    let (h, s, l) = rgb_to_hsl(raw);
    match mode {
        AdaptiveColorMode::Off => {
            if base_is_dark {
                (NEUTRAL_DARK_BG, true)
            } else {
                (NEUTRAL_LIGHT_BG, false)
            }
        }
        AdaptiveColorMode::Tinted => {
            let clamped_s = s.min(0.55);
            let target_l = if base_is_dark {
                l.clamp(0.16, 0.22)
            } else {
                l.clamp(0.88, 0.95)
            };
            let hue_tint = hsl_to_rgb(h, clamped_s, target_l);
            let base = if base_is_dark {
                NEUTRAL_DARK_BG
            } else {
                NEUTRAL_LIGHT_BG
            };
            let mut mixed = mix_rgb(base, hue_tint, 0.35);
            let min_fg = if base_is_dark { WHITE } else { DARK_INK };
            let (_, mut ms, mut ml) = rgb_to_hsl(mixed);
            while contrast_ratio(min_fg, mixed) < 7.0 {
                ml = if base_is_dark {
                    (ml - 0.02).max(0.04)
                } else {
                    (ml + 0.02).min(0.98)
                };
                ms *= 0.95;
                mixed = hsl_to_rgb(h, ms, ml);
                if (base_is_dark && ml <= 0.04) || (!base_is_dark && ml >= 0.98) {
                    break;
                }
            }
            (mixed, base_is_dark)
        }
        AdaptiveColorMode::Full => {
            let max_s = if l > 0.72 { 0.45 } else { 0.62 };
            let clamped_s = s.min(max_s);
            let mut adj_l = l;
            let raw_lum = relative_luminance(hsl_to_rgb(h, clamped_s, adj_l));
            let is_dark = if raw_lum < 0.22 {
                true
            } else if raw_lum > 0.42 {
                false
            } else {
                adj_l = if base_is_dark { 0.22 } else { 0.88 };
                base_is_dark
            };
            let mut bg = hsl_to_rgb(h, clamped_s, adj_l);
            let ink = if is_dark { WHITE } else { DARK_INK };
            let mut guard = 0;
            while contrast_ratio(ink, bg) < 7.0 && guard < 40 {
                adj_l = if is_dark {
                    (adj_l - 0.02).max(0.04)
                } else {
                    (adj_l + 0.02).min(0.98)
                };
                bg = hsl_to_rgb(h, clamped_s, adj_l);
                guard += 1;
            }
            (bg, is_dark)
        }
    }
}

/// Computes cohesive surface, text, border, popover, and accent overrides for GTK4/Libadwaita.
pub fn build_adaptive_palette_css(raw: Rgb, mode: AdaptiveColorMode, base_is_dark: bool) -> String {
    if mode == AdaptiveColorMode::Off {
        return String::new();
    }
    let (chrome_bg, is_dark) = resolve_chrome_base(raw, mode, base_is_dark);
    let (h, s, _) = rgb_to_hsl(raw);

    let (
        header_top,
        header_deep,
        sidebar_bg,
        popover_bg,
        capsule_attached,
        base_bg,
        tabview_bg,
        raised_bg,
        text_primary,
        text_secondary,
        text_dim,
        text_placeholder,
        border_subtle,
        border_faint,
        border_medium,
        border_strong,
        border_capsule,
        border_capsule_hover,
        surface_subtle,
        surface_card,
        surface_card_border,
        surface_hover,
        surface_hover_strong,
        surface_hover_nav,
        surface_active,
        surface_pill,
        surface_capsule,
        surface_capsule_hover,
        surface_capsule_focus,
        surface_capsule_btn_hover,
        tab_bg_selected,
        tab_bg_hover,
        tab_shadow,
        tab_close_hover,
        popover_shadow,
        popover_shadow_soft,
        popover_shadow_deep,
        find_bg,
        status_bg,
        permission_bg,
        dock_active_bg,
        dock_active_border,
        dialog_entry_bg,
        dialog_btn_bg,
        dialog_btn_hover,
        dialog_btn_active,
        dialog_suggested_bg,
        dialog_suggested_border,
        dialog_suggested_hover,
        dialog_suggested_active,
        shadow_subtle,
        reading_shadow,
    ) = if is_dark {
        let header_top = shift_lightness(chrome_bg, 0.03);
        let header_deep = shift_lightness(chrome_bg, -0.025);
        let sidebar = shift_lightness(chrome_bg, -0.035);
        let popover = ensure_contrast_surface(shift_lightness(chrome_bg, 0.045), WHITE, 6.0, true);
        let capsule_attached = shift_lightness(popover, 0.03);
        let base = shift_lightness(chrome_bg, -0.02);
        let tabview = shift_lightness(chrome_bg, -0.05);
        let raised = shift_lightness(chrome_bg, 0.055);
        let primary = WHITE;
        let secondary = ensure_contrast(mix_rgb(WHITE, chrome_bg, 0.28), popover, 4.5, true);
        let dim = ensure_contrast(mix_rgb(WHITE, chrome_bg, 0.45), chrome_bg, 3.2, true);
        (
            header_top,
            header_deep,
            sidebar,
            popover,
            capsule_attached,
            base,
            tabview,
            raised,
            primary,
            secondary,
            dim,
            dim,
            "rgba(255, 255, 255, 0.10)",
            "rgba(255, 255, 255, 0.08)",
            "rgba(255, 255, 255, 0.14)",
            "rgba(255, 255, 255, 0.18)",
            "rgba(255, 255, 255, 0.14)",
            "rgba(255, 255, 255, 0.22)",
            "rgba(255, 255, 255, 0.06)",
            "rgba(255, 255, 255, 0.07)",
            "rgba(255, 255, 255, 0.10)",
            "rgba(255, 255, 255, 0.09)",
            "rgba(255, 255, 255, 0.11)",
            "rgba(255, 255, 255, 0.12)",
            "rgba(255, 255, 255, 0.18)",
            "rgba(255, 255, 255, 0.12)",
            "rgba(255, 255, 255, 0.10)",
            "rgba(255, 255, 255, 0.14)",
            "rgba(255, 255, 255, 0.17)",
            "rgba(255, 255, 255, 0.15)",
            "rgba(255, 255, 255, 0.17)",
            "rgba(255, 255, 255, 0.09)",
            "rgba(0, 0, 0, 0.30)",
            "rgba(255, 255, 255, 0.20)",
            "rgba(0, 0, 0, 0.55)",
            "rgba(0, 0, 0, 0.45)",
            "rgba(0, 0, 0, 0.60)",
            popover.rgba(0.92),
            popover.rgba(0.95),
            popover.rgba(0.96),
            "rgba(255, 255, 255, 0.20)",
            "rgba(255, 255, 255, 0.24)",
            "rgba(255, 255, 255, 0.10)",
            "rgba(255, 255, 255, 0.12)",
            "rgba(255, 255, 255, 0.18)",
            "rgba(255, 255, 255, 0.24)",
            "rgba(255, 255, 255, 0.16)",
            "rgba(255, 255, 255, 0.22)",
            "rgba(255, 255, 255, 0.24)",
            "rgba(255, 255, 255, 0.30)",
            "rgba(0, 0, 0, 0.28)",
            "transparent",
        )
    } else {
        let header_top = shift_lightness(chrome_bg, 0.03);
        let header_deep = shift_lightness(chrome_bg, -0.03);
        let sidebar = shift_lightness(chrome_bg, -0.02);
        let popover =
            ensure_contrast_surface(shift_lightness(chrome_bg, 0.035), DARK_INK, 6.0, false);
        let capsule_attached = shift_lightness(popover, 0.015);
        let base = shift_lightness(chrome_bg, 0.01);
        let tabview = WHITE;
        let raised = shift_lightness(chrome_bg, 0.04);
        let primary = DARK_INK;
        let secondary = ensure_contrast(mix_rgb(DARK_INK, chrome_bg, 0.32), popover, 4.5, false);
        let dim = ensure_contrast(mix_rgb(DARK_INK, chrome_bg, 0.48), chrome_bg, 3.2, false);
        (
            header_top,
            header_deep,
            sidebar,
            popover,
            capsule_attached,
            base,
            tabview,
            raised,
            primary,
            secondary,
            dim,
            dim,
            "rgba(0, 0, 0, 0.09)",
            "rgba(0, 0, 0, 0.07)",
            "rgba(0, 0, 0, 0.13)",
            "rgba(0, 0, 0, 0.16)",
            "rgba(0, 0, 0, 0.14)",
            "rgba(0, 0, 0, 0.22)",
            "rgba(0, 0, 0, 0.04)",
            "rgba(255, 255, 255, 0.72)",
            "rgba(0, 0, 0, 0.09)",
            "rgba(0, 0, 0, 0.06)",
            "rgba(0, 0, 0, 0.07)",
            "rgba(0, 0, 0, 0.07)",
            "rgba(0, 0, 0, 0.12)",
            "rgba(0, 0, 0, 0.07)",
            "rgba(255, 255, 255, 0.78)",
            "rgba(255, 255, 255, 0.88)",
            "rgba(255, 255, 255, 0.96)",
            "rgba(0, 0, 0, 0.07)",
            "rgba(255, 255, 255, 0.86)",
            "rgba(0, 0, 0, 0.055)",
            "rgba(0, 0, 0, 0.08)",
            "rgba(0, 0, 0, 0.10)",
            "rgba(0, 0, 0, 0.16)",
            "rgba(0, 0, 0, 0.12)",
            "rgba(0, 0, 0, 0.18)",
            popover.rgba(0.94),
            popover.rgba(0.96),
            popover.rgba(0.97),
            "rgba(255, 255, 255, 0.90)",
            "rgba(0, 0, 0, 0.12)",
            "rgba(0, 0, 0, 0.06)",
            "rgba(0, 0, 0, 0.06)",
            "rgba(0, 0, 0, 0.10)",
            "rgba(0, 0, 0, 0.14)",
            "rgba(255, 255, 255, 0.85)",
            "rgba(0, 0, 0, 0.16)",
            "rgba(255, 255, 255, 0.95)",
            "rgba(0, 0, 0, 0.08)",
            "rgba(0, 0, 0, 0.04)",
            "rgba(0, 0, 0, 0.04)",
        )
    };

    let accent = if s < 0.10 {
        if is_dark {
            Rgb::new(41, 151, 255)
        } else {
            Rgb::new(0, 112, 243)
        }
    } else if is_dark {
        ensure_contrast(
            hsl_to_rgb(h, s.clamp(0.45, 0.80), 0.64),
            chrome_bg,
            3.0,
            true,
        )
    } else {
        ensure_contrast(
            hsl_to_rgb(h, s.clamp(0.45, 0.78), 0.42),
            chrome_bg,
            3.2,
            false,
        )
    };
    let accent_bright = if is_dark {
        shift_lightness(accent, 0.08)
    } else {
        shift_lightness(accent, -0.06)
    };
    let accent_on = if contrast_ratio(WHITE, accent) >= contrast_ratio(DARK_INK, accent) {
        WHITE
    } else {
        DARK_INK
    };
    let accent_soft = accent.rgba(if is_dark { 0.22 } else { 0.14 });
    let accent_focus = accent.rgba(if is_dark { 0.34 } else { 0.24 });
    let sidebar_active_fg = if is_dark {
        WHITE
    } else {
        ensure_contrast(accent_bright, chrome_bg, 4.5, false)
    };

    format!(
        r#"/* Adaptive Chrome Color */
@define-color window_bg_color {base_bg};
@define-color window_fg_color {text_primary};
@define-color view_bg_color {base_bg};
@define-color view_fg_color {text_primary};
@define-color headerbar_bg_color {chrome_bg};
@define-color headerbar_fg_color {text_primary};
@define-color headerbar_backdrop_color {chrome_bg};
@define-color popover_bg_color {popover_bg};
@define-color popover_fg_color {text_primary};
@define-color dialog_bg_color {popover_bg};
@define-color sidebar_bg_color {sidebar_bg};
@define-color sidebar_backdrop_color {sidebar_bg};
@define-color accent_bg_color {accent};
@define-color accent_color {accent_bright};

@define-color take_bg_base {base_bg};
@define-color take_bg_header {chrome_bg};
@define-color take_bg_header_top {header_top};
@define-color take_bg_header_deep {header_deep};
@define-color take_bg_sidebar {sidebar_bg};
@define-color take_bg_raised {raised_bg};
@define-color take_bg_tabview {tabview_bg};
@define-color take_bg_popover {popover_bg};
@define-color take_bg_popover_alt {popover_bg};
@define-color take_bg_dock {popover_bg};
@define-color take_bg_capsule_attached {capsule_attached};

@define-color take_accent {accent};
@define-color take_accent_bright {accent_bright};
@define-color take_accent_link {accent_bright};
@define-color take_accent_soft {accent_soft};
@define-color take_accent_hover {accent_bright};
@define-color take_accent_focus_ring {accent_focus};

@define-color take_text_primary {text_primary};
@define-color take_text_strong {text_primary};
@define-color take_text_secondary {text_secondary};
@define-color take_text_dim {text_dim};
@define-color take_text_placeholder {text_placeholder};
@define-color take_text_on_accent {accent_on};

@define-color take_border_subtle {border_subtle};
@define-color take_border_faint {border_faint};
@define-color take_border_medium {border_medium};
@define-color take_border_strong {border_strong};
@define-color take_border_capsule {border_capsule};
@define-color take_border_capsule_hover {border_capsule_hover};

@define-color take_surface_subtle {surface_subtle};
@define-color take_surface_card {surface_card};
@define-color take_surface_card_border {surface_card_border};
@define-color take_surface_hover {surface_hover};
@define-color take_surface_hover_strong {surface_hover_strong};
@define-color take_surface_hover_nav {surface_hover_nav};
@define-color take_surface_active {surface_active};
@define-color take_surface_pill {surface_pill};
@define-color take_surface_capsule {surface_capsule};
@define-color take_surface_capsule_hover {surface_capsule_hover};
@define-color take_surface_capsule_focus {surface_capsule_focus};
@define-color take_surface_capsule_btn_hover {surface_capsule_btn_hover};

@define-color take_tab_bg_selected {tab_bg_selected};
@define-color take_tab_bg_hover {tab_bg_hover};
@define-color take_tab_shadow {tab_shadow};
@define-color take_tab_close_hover {tab_close_hover};

@define-color take_sidebar_hover {surface_hover};
@define-color take_sidebar_active_bg {accent_soft};
@define-color take_sidebar_active_fg {sidebar_active_fg};

@define-color take_popover_shadow {popover_shadow};
@define-color take_popover_shadow_soft {popover_shadow_soft};
@define-color take_popover_shadow_deep {popover_shadow_deep};
@define-color take_search_entry_bg {surface_subtle};
@define-color take_search_entry_focus {accent_focus};
@define-color take_omnibox_sel_bg {accent_soft};
@define-color take_omnibox_sel_border {accent_focus};
@define-color take_omnibox_sel_fg {text_primary};
@define-color take_omnibox_url {text_secondary};
@define-color take_omnibox_sel_url {text_primary};
@define-color take_omnibox_hist_badge_bg {surface_pill};
@define-color take_omnibox_hist_badge_fg {text_secondary};

@define-color take_engine_text {text_primary};
@define-color take_engine_subtext {text_secondary};
@define-color take_engine_accent {accent_bright};
@define-color take_engine_avatar_bg {surface_pill};
@define-color take_engine_badge_bg {accent_soft};
@define-color take_engine_badge_border {accent_focus};

@define-color take_shield_subtext {text_secondary};
@define-color take_shield_trackers_bg {surface_subtle};
@define-color take_shield_link_hover {accent_soft};

@define-color take_translate_banner_desc {text_secondary};
@define-color take_translate_secondary_bg {surface_hover_strong};

@define-color take_find_bg {find_bg};
@define-color take_find_border {border_strong};
@define-color take_find_focus_border {accent};
@define-color take_find_focus_ring {accent_focus};
@define-color take_status_bg {status_bg};
@define-color take_permission_bg {permission_bg};
@define-color take_permission_border {border_strong};

@define-color take_dock_btn_fg {text_secondary};
@define-color take_dock_btn_hover {surface_hover};
@define-color take_dock_active_bg {dock_active_bg};
@define-color take_dock_active_border {dock_active_border};

@define-color take_dialog_bg {popover_bg};
@define-color take_dialog_fg {text_primary};
@define-color take_dialog_border {border_medium};
@define-color take_dialog_entry_bg {dialog_entry_bg};
@define-color take_dialog_btn_bg {dialog_btn_bg};
@define-color take_dialog_btn_hover {dialog_btn_hover};
@define-color take_dialog_btn_active {dialog_btn_active};
@define-color take_dialog_suggested_bg {dialog_suggested_bg};
@define-color take_dialog_suggested_border {dialog_suggested_border};
@define-color take_dialog_suggested_hover {dialog_suggested_hover};
@define-color take_dialog_suggested_active {dialog_suggested_active};
@define-color take_dialog_suggested_fg {text_primary};

@define-color take_shadow_subtle {shadow_subtle};
@define-color take_reading_shadow {reading_shadow};
{settings_isolation}
"#,
        base_bg = base_bg.hex(),
        chrome_bg = chrome_bg.hex(),
        header_top = header_top.hex(),
        header_deep = header_deep.hex(),
        sidebar_bg = sidebar_bg.hex(),
        popover_bg = popover_bg.hex(),
        capsule_attached = capsule_attached.hex(),
        raised_bg = raised_bg.hex(),
        tabview_bg = tabview_bg.hex(),
        accent = accent.hex(),
        accent_bright = accent_bright.hex(),
        accent_soft = accent_soft,
        accent_focus = accent_focus,
        accent_on = accent_on.hex(),
        text_primary = text_primary.hex(),
        text_secondary = text_secondary.hex(),
        text_dim = text_dim.hex(),
        text_placeholder = text_placeholder.hex(),
        sidebar_active_fg = sidebar_active_fg.hex(),
        find_bg = find_bg,
        status_bg = status_bg,
        permission_bg = permission_bg,
        settings_isolation = settings_dialog_isolation_css(base_is_dark),
    )
}

fn settings_dialog_isolation_css(base_is_dark: bool) -> &'static str {
    if base_is_dark {
        r#"
.take-settings-dialog,
dialog.take-settings-dialog,
dialog.take-settings-dialog sheet,
window.dialog-window.take-settings-dialog {
    --window-bg-color: #14171d;
    --window-fg-color: #ffffff;
    --view-bg-color: #14171d;
    --view-fg-color: #ffffff;
    --headerbar-bg-color: #1a1d24;
    --headerbar-fg-color: #ffffff;
    --headerbar-backdrop-color: #1a1d24;
    --sidebar-bg-color: #111317;
    --sidebar-fg-color: #ffffff;
    --sidebar-backdrop-color: #111317;
    --card-bg-color: rgba(255, 255, 255, 0.08);
    --card-fg-color: #ffffff;
    --dialog-bg-color: #1c1f27;
    --dialog-fg-color: #ffffff;
    --popover-bg-color: #252730;
    --popover-fg-color: #ffffff;
    --accent-bg-color: #007aff;
    --accent-color: #2997ff;
    --accent-fg-color: #ffffff;
    background-color: #14171d;
    color: #ffffff;
}
.take-settings-dialog toolbarview,
.take-settings-dialog toastoverlay {
    background-color: #14171d;
}
.take-settings-dialog toolbarview > .top-bar,
.take-settings-dialog toolbarview > top-bar {
    background-color: #1a1d24;
    border-bottom-color: rgba(255, 255, 255, 0.06);
}
.take-settings-dialog popover > contents,
.take-settings-dialog popover > arrow {
    background-color: #252730;
    color: #ffffff;
    border-color: rgba(255, 255, 255, 0.12);
}
.take-settings-dialog popover modelbutton {
    color: #ffffff;
}
.take-settings-dialog popover modelbutton:hover {
    background-color: rgba(255, 255, 255, 0.07);
    color: #ffffff;
}
.take-settings-dialog switch:checked {
    background-color: #007aff;
}
.take-settings-dialog switch > slider {
    background-color: #ffffff;
}
.take-settings-dialog checkbutton radio {
    border-color: rgba(255, 255, 255, 0.14);
}
.take-settings-dialog checkbutton:checked radio {
    background-color: #007aff;
    border-color: #007aff;
    color: #ffffff;
}
.take-settings-dialog .take-privacy-pill {
    color: #007aff;
}
.take-settings-dialog .take-privacy-hero.privacy-custom .take-privacy-pill {
    color: #9ba3b4;
}
.take-settings-dialog .take-privacy-scale highlight {
    background-color: #007aff;
}
.take-settings-dialog .take-privacy-scale slider {
    background-color: #ffffff;
    border-color: #007aff;
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.28);
}
.take-settings-dialog .take-privacy-stop {
    color: #646b7a;
}
.take-settings-dialog .take-privacy-stop:hover {
    color: #ffffff;
    background-color: rgba(255, 255, 255, 0.07);
}
.take-settings-dialog .take-privacy-stop.active-stop {
    color: #2997ff;
}
.take-settings-dialog button.suggested-action {
    background-color: #007aff;
    color: #ffffff;
}
.take-settings-dialog button.suggested-action:hover {
    background-color: #2b95ff;
}"#
    } else {
        r#"
.take-settings-dialog,
dialog.take-settings-dialog,
dialog.take-settings-dialog sheet,
window.dialog-window.take-settings-dialog {
    --window-bg-color: #f6f8fa;
    --window-fg-color: #1f2328;
    --view-bg-color: #f6f8fa;
    --view-fg-color: #1f2328;
    --headerbar-bg-color: #f0f2f5;
    --headerbar-fg-color: #1f2328;
    --headerbar-backdrop-color: #f0f2f5;
    --sidebar-bg-color: #f6f8fa;
    --sidebar-fg-color: #1f2328;
    --sidebar-backdrop-color: #f6f8fa;
    --card-bg-color: #ffffff;
    --card-fg-color: #1f2328;
    --dialog-bg-color: #ffffff;
    --dialog-fg-color: #1f2328;
    --popover-bg-color: #ffffff;
    --popover-fg-color: #1f2328;
    --accent-bg-color: #007aff;
    --accent-color: #0066cc;
    --accent-fg-color: #ffffff;
    background-color: #f6f8fa;
    color: #1f2328;
}
.take-settings-dialog toolbarview,
.take-settings-dialog toastoverlay {
    background-color: #f6f8fa;
}
.take-settings-dialog toolbarview > .top-bar,
.take-settings-dialog toolbarview > top-bar {
    background-color: #f0f2f5;
    border-bottom-color: rgba(0, 0, 0, 0.06);
}
.take-settings-dialog popover > contents,
.take-settings-dialog popover > arrow {
    background-color: #ffffff;
    color: #1f2328;
    border-color: rgba(0, 0, 0, 0.12);
}
.take-settings-dialog popover modelbutton {
    color: #1f2328;
}
.take-settings-dialog popover modelbutton:hover {
    background-color: rgba(0, 0, 0, 0.05);
    color: #1f2328;
}
.take-settings-dialog switch:checked {
    background-color: #007aff;
}
.take-settings-dialog switch > slider {
    background-color: #ffffff;
}
.take-settings-dialog checkbutton radio {
    border-color: rgba(0, 0, 0, 0.14);
}
.take-settings-dialog checkbutton:checked radio {
    background-color: #007aff;
    border-color: #007aff;
    color: #ffffff;
}
.take-settings-dialog .take-privacy-pill {
    color: #007aff;
}
.take-settings-dialog .take-privacy-hero.privacy-custom .take-privacy-pill {
    color: #57606a;
}
.take-settings-dialog .take-privacy-scale highlight {
    background-color: #007aff;
}
.take-settings-dialog .take-privacy-scale slider {
    background-color: #ffffff;
    border-color: #007aff;
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.04);
}
.take-settings-dialog .take-privacy-stop {
    color: #656d76;
}
.take-settings-dialog .take-privacy-stop:hover {
    color: #1f2328;
    background-color: rgba(0, 0, 0, 0.05);
}
.take-settings-dialog .take-privacy-stop.active-stop {
    color: #0066cc;
}
.take-settings-dialog button.suggested-action {
    background-color: #007aff;
    color: #ffffff;
}
.take-settings-dialog button.suggested-action:hover {
    background-color: #0969da;
}"#
    }
}

fn ensure_contrast_surface(mut surface: Rgb, ink: Rgb, min_ratio: f64, is_dark: bool) -> Rgb {
    let (h, s, mut l) = rgb_to_hsl(surface);
    let mut guard = 0;
    while contrast_ratio(ink, surface) < min_ratio && guard < 30 {
        l = if is_dark {
            (l - 0.02).max(0.05)
        } else {
            (l + 0.02).min(0.99)
        };
        surface = hsl_to_rgb(h, s, l);
        guard += 1;
    }
    surface
}

pub fn parse_theme_color_payload(json: &str) -> Option<(Option<Rgb>, String)> {
    if json.len() > 2048 {
        return None;
    }
    let val: serde_json::Value = serde_json::from_str(json).ok()?;
    let obj = val.as_object()?;
    let href = obj
        .get("href")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if !href.is_empty() && !href.starts_with("http://") && !href.starts_with("https://") {
        return None;
    }
    if obj.get("clear").and_then(|v| v.as_bool()) == Some(true) {
        return Some((None, href));
    }
    let to_u8 = |k: &str| -> Option<u8> {
        let n = obj.get(k)?.as_u64()?;
        u8::try_from(n).ok()
    };
    let r = to_u8("r")?;
    let g = to_u8("g")?;
    let b = to_u8("b")?;
    Some((Some(Rgb::new(r, g, b)), href))
}

const EXTRACTOR_FN_JS: &str = r#"
let colorCtx = null;
function parseRgbMatch(s) {
    const m = s.match(/^rgba?\(\s*([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)(?:[,\/\s]+([\d.]+))?\s*\)$/);
    if (!m) return null;
    const a = m[4] === undefined ? 1 : parseFloat(m[4]);
    if (!Number.isFinite(a) || a < 0.85) return null;
    return {
        r: Math.round(Math.min(255, Math.max(0, +m[1]))),
        g: Math.round(Math.min(255, Math.max(0, +m[2]))),
        b: Math.round(Math.min(255, Math.max(0, +m[3])))
    };
}
function parseHexMatch(s) {
    const m = s.match(/^#([0-9a-f]{3}|[0-9a-f]{6})$/);
    if (!m) return null;
    const hex = m[1].length === 3
        ? m[1][0] + m[1][0] + m[1][1] + m[1][1] + m[1][2] + m[1][2]
        : m[1];
    return {
        r: parseInt(hex.slice(0, 2), 16),
        g: parseInt(hex.slice(2, 4), 16),
        b: parseInt(hex.slice(4, 6), 16)
    };
}
function parseCssColor(raw) {
    if (!raw || typeof raw !== 'string') return null;
    const s = raw.trim().toLowerCase();
    if (!s || s === 'transparent') return null;
    const fast = parseRgbMatch(s) || parseHexMatch(s);
    if (fast) return fast;
    try {
        if (!colorCtx) {
            const c = document.createElement('canvas');
            c.width = 1;
            c.height = 1;
            colorCtx = c.getContext('2d', { willReadFrequently: true });
        }
        if (!colorCtx) return null;
        colorCtx.fillStyle = '#010203';
        colorCtx.fillStyle = s;
        if (colorCtx.fillStyle === '#010203') {
            colorCtx.fillStyle = '#040506';
            colorCtx.fillStyle = s;
            if (colorCtx.fillStyle === '#040506') return null;
        }
        const norm = String(colorCtx.fillStyle).trim().toLowerCase();
        const parsed = parseRgbMatch(norm) || parseHexMatch(norm);
        if (parsed) return parsed;
        colorCtx.clearRect(0, 0, 1, 1);
        colorCtx.fillRect(0, 0, 1, 1);
        const d = colorCtx.getImageData(0, 0, 1, 1).data;
        if (d[3] < 217) return null;
        return { r: d[0], g: d[1], b: d[2] };
    } catch (_) {
        return null;
    }
}
function extractMetaThemeColor() {
    try {
        const metas = document.querySelectorAll('meta[name="theme-color" i]');
        let generic = null;
        for (const meta of metas) {
            const content = meta.getAttribute('content');
            if (!content) continue;
            const media = (meta.getAttribute('media') || '').trim();
            if (media) {
                try {
                    if (window.matchMedia(media).matches) {
                        const c = parseCssColor(content);
                        if (c) return c;
                    }
                } catch (_) {}
            } else if (!generic) {
                generic = parseCssColor(content);
            }
        }
        return generic;
    } catch (_) {
        return null;
    }
}
function extractThemeColor() {
    try {
        const meta = extractMetaThemeColor();
        if (meta) return meta;

        const vw = Math.max(window.innerWidth || 0, 1);
        const opaqueBgOf = (el) => {
            let cur = el;
            let depth = 0;
            while (cur && cur.nodeType === 1 && depth < 12) {
                const bg = getComputedStyle(cur).backgroundColor;
                const parsed = parseCssColor(bg);
                if (parsed) return parsed;
                cur = cur.parentElement;
                depth++;
            }
            return null;
        };
        const samples = [];
        for (const frac of [0.15, 0.5, 0.85]) {
            const x = Math.min(vw - 1, Math.max(0, Math.round(vw * frac)));
            const el = document.elementFromPoint(x, 4);
            const c = opaqueBgOf(el);
            if (c) samples.push(c);
        }
        if (samples.length >= 2) {
            const key = (c) => `${c.r},${c.g},${c.b}`;
            const counts = new Map();
            let best = samples[0];
            let bestN = 0;
            for (const c of samples) {
                const k = key(c);
                const n = (counts.get(k) || 0) + 1;
                counts.set(k, n);
                if (n > bestN) { bestN = n; best = c; }
            }
            if (bestN >= 2) return best;
        }
        const landmark = document.querySelector('header, nav');
        if (landmark) {
            const rect = landmark.getBoundingClientRect();
            if (rect.top <= 40 && rect.width >= vw * 0.6 && rect.height >= 24) {
                const c = opaqueBgOf(landmark);
                if (c) return c;
            }
        }
        if (samples.length > 0) return samples[0];
        if (document.body) {
            const bc = parseCssColor(getComputedStyle(document.body).backgroundColor);
            if (bc) return bc;
        }
        if (document.documentElement) {
            const hc = parseCssColor(getComputedStyle(document.documentElement).backgroundColor);
            if (hc) return hc;
        }
    } catch (_) {}
    return null;
}
"#;

pub fn extract_script() -> &'static str {
    static SCRIPT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SCRIPT.get_or_init(|| {
        format!(
            "(function(){{{EXTRACTOR_FN_JS}const c = extractThemeColor(); return c ? JSON.stringify({{r:c.r,g:c.g,b:c.b,href:location.href}}) : '';}})()"
        )
    })
}

pub fn build_observer_script() -> String {
    format!(
        r#"(function() {{
    if (window.top !== window || window.__take_theme_observer__) return;
    window.__take_theme_observer__ = true;
    {EXTRACTOR_FN_JS}
    let lastKey = '';
    let timer = null;
    let docObserver = null;
    let headObserver = null;
    let metaQueued = false;
    function post(metaOnly) {{
        try {{
            const h = window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.takeThemeColor;
            if (!h) return;
            const c = metaOnly ? extractMetaThemeColor() : extractThemeColor();
            if (metaOnly && !c) return;
            const href = location.href || '';
            const key = c ? `${{c.r}},${{c.g}},${{c.b}}|${{href}}` : `clear|${{href}}`;
            if (key === lastKey) return;
            lastKey = key;
            if (c) {{
                h.postMessage(JSON.stringify({{ r: c.r, g: c.g, b: c.b, href }}));
            }} else {{
                h.postMessage(JSON.stringify({{ clear: true, href }}));
            }}
        }} catch (_) {{}}
    }}
    function schedule(delayMs) {{
        if (timer) clearTimeout(timer);
        timer = setTimeout(() => post(false), delayMs);
    }}
    function scheduleEvent() {{
        schedule(40);
    }}
    function scheduleMutation() {{
        schedule(120);
    }}
    function onDomReady() {{
        if (docObserver) {{
            docObserver.disconnect();
            docObserver = null;
        }}
        post(false);
        if (typeof requestAnimationFrame === 'function') {{
            requestAnimationFrame(() => post(false));
        }}
        if (!headObserver && document.head && typeof MutationObserver === 'function') {{
            headObserver = new MutationObserver(scheduleMutation);
            headObserver.observe(document.head, {{ childList: true, subtree: true, attributes: true, attributeFilter: ['content', 'media'] }});
        }}
    }}
    if (document.readyState === 'loading') {{
        post(true);
        if (typeof MutationObserver === 'function') {{
            docObserver = new MutationObserver(() => {{
                if (metaQueued) return;
                metaQueued = true;
                const run = () => {{
                    metaQueued = false;
                    post(true);
                }};
                if (typeof queueMicrotask === 'function') {{
                    queueMicrotask(run);
                }} else {{
                    Promise.resolve().then(run);
                }}
            }});
            docObserver.observe(document, {{ childList: true, subtree: true }});
        }}
        document.addEventListener('DOMContentLoaded', onDomReady, {{ once: true }});
    }} else {{
        onDomReady();
    }}
    window.addEventListener('load', scheduleEvent, true);
    window.addEventListener('pageshow', scheduleEvent, true);
    window.addEventListener('popstate', scheduleEvent, true);
}})();"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_COLORS: [Rgb; 9] = [
        Rgb::new(0x20, 0x12, 0x3a),
        Rgb::new(0xff, 0xff, 0xff),
        Rgb::new(0x00, 0x00, 0x00),
        Rgb::new(0xff, 0x00, 0xff),
        Rgb::new(0xff, 0xff, 0x00),
        Rgb::new(0x0d, 0x11, 0x17),
        Rgb::new(0xcc, 0x00, 0x00),
        Rgb::new(0x00, 0x7a, 0xff),
        Rgb::new(0x80, 0x80, 0x80),
    ];

    fn parse_hex_token(css: &str, name: &str) -> Rgb {
        let needle = format!("@define-color {name} #");
        let start = css.find(&needle).expect("token present") + needle.len();
        let hex = &css[start..start + 6];
        Rgb::new(
            u8::from_str_radix(&hex[0..2], 16).unwrap(),
            u8::from_str_radix(&hex[2..4], 16).unwrap(),
            u8::from_str_radix(&hex[4..6], 16).unwrap(),
        )
    }

    #[test]
    fn adaptive_palettes_maintain_wcag_contrast() {
        for mode in [AdaptiveColorMode::Full, AdaptiveColorMode::Tinted] {
            for base_dark in [true, false] {
                for raw in SAMPLE_COLORS {
                    let css = build_adaptive_palette_css(raw, mode, base_dark);
                    let header = parse_hex_token(&css, "take_bg_header");
                    let popover = parse_hex_token(&css, "take_bg_popover");
                    let primary = parse_hex_token(&css, "take_text_primary");
                    let secondary = parse_hex_token(&css, "take_text_secondary");
                    assert!(
                        contrast_ratio(primary, header) >= 7.0,
                        "primary/header contrast failed for {raw:?} mode={mode:?} base_dark={base_dark}"
                    );
                    assert!(
                        contrast_ratio(primary, popover) >= 6.0,
                        "primary/popover contrast failed for {raw:?} mode={mode:?} base_dark={base_dark}"
                    );
                    assert!(
                        contrast_ratio(secondary, popover) >= 4.5,
                        "secondary/popover contrast failed for {raw:?} mode={mode:?} base_dark={base_dark}"
                    );
                }
            }
        }
    }

    #[test]
    fn parse_payload_validates_bounds_and_schemes() {
        assert_eq!(
            parse_theme_color_payload(r#"{"r":32,"g":18,"b":58,"href":"https://example.org/"}"#),
            Some((
                Some(Rgb::new(32, 18, 58)),
                "https://example.org/".to_string()
            ))
        );
        assert_eq!(
            parse_theme_color_payload(r#"{"clear":true,"href":"https://example.org/"}"#),
            Some((None, "https://example.org/".to_string()))
        );
        assert!(
            parse_theme_color_payload(r#"{"r":300,"g":0,"b":0,"href":"https://a.com"}"#).is_none()
        );
        assert!(
            parse_theme_color_payload(r#"{"r":10,"g":10,"b":10,"href":"file:///etc/passwd"}"#)
                .is_none()
        );
        assert!(parse_theme_color_payload(&"a".repeat(2049)).is_none());
    }

    #[test]
    fn adaptive_css_emits_shell_and_take_tokens() {
        let css =
            build_adaptive_palette_css(Rgb::new(0x20, 0x12, 0x3a), AdaptiveColorMode::Full, true);
        for token in [
            "headerbar_bg_color",
            "popover_bg_color",
            "sidebar_bg_color",
            "take_bg_header",
            "take_bg_popover",
            "take_bg_sidebar",
            "take_text_primary",
        ] {
            assert!(css.contains(token), "missing token {token}");
        }
        assert!(build_adaptive_palette_css(
            Rgb::new(0x20, 0x12, 0x3a),
            AdaptiveColorMode::Off,
            true
        )
        .is_empty());
    }

    #[test]
    fn settings_dialog_stays_pinned_to_base_theme() {
        let dark_base_light_site =
            build_adaptive_palette_css(Rgb::new(0xf4, 0xf6, 0xf8), AdaptiveColorMode::Full, true);
        assert!(!dark_base_light_site.contains("@define-color card_bg_color"));
        assert!(!dark_base_light_site.contains("@define-color card_fg_color"));
        assert!(dark_base_light_site.contains(".take-settings-dialog"));
        assert!(dark_base_light_site.contains("--window-bg-color: #14171d;"));
        assert!(dark_base_light_site.contains("--headerbar-bg-color: #1a1d24;"));
        assert!(dark_base_light_site.contains("--accent-bg-color: #007aff;"));

        let light_base_dark_site =
            build_adaptive_palette_css(Rgb::new(0x20, 0x12, 0x3a), AdaptiveColorMode::Full, false);
        assert!(!light_base_dark_site.contains("@define-color card_bg_color"));
        assert!(!light_base_dark_site.contains("@define-color card_fg_color"));
        assert!(light_base_dark_site.contains(".take-settings-dialog"));
        assert!(light_base_dark_site.contains("--window-bg-color: #f6f8fa;"));
        assert!(light_base_dark_site.contains("--headerbar-bg-color: #f0f2f5;"));
        assert!(light_base_dark_site.contains("--accent-bg-color: #007aff;"));
    }

    #[test]
    fn extractor_scripts_do_not_mutate_dom() {
        let obs = build_observer_script();
        let ext = extract_script();
        assert!(!obs.contains("appendChild("));
        assert!(!ext.contains("appendChild("));
        assert!(obs.contains("extractMetaThemeColor"));
        assert!(ext.contains("extractMetaThemeColor"));
    }
}
