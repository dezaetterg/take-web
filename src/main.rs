mod browser;
mod i18n;
mod privacy;
mod storage;
mod ui;

use gtk4::prelude::*;
use libadwaita as adw;
use ui::BrowserWindow;

const APP_ID: &str = "io.github.dezaetterg.TakeWeb";

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn normalize_graphics_backend(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "auto" => Some("auto"),
        "wayland" => Some("wayland"),
        "x11" => Some("x11"),
        _ => None,
    }
}

fn resolve_cli_graphics_backend(args: &[String]) -> Option<&'static str> {
    let mut selected = None;
    for arg in args.iter().skip(1) {
        match arg.as_str() {
            "--wayland" => selected = Some("wayland"),
            "--x11" => selected = Some("x11"),
            _ => {}
        }
    }
    selected
}

fn resolve_set_graphics_backend_arg(args: &[String]) -> Option<&str> {
    for (i, arg) in args.iter().enumerate().skip(1) {
        if let Some(val) = arg.strip_prefix("--set-graphics-backend=") {
            return Some(val);
        }
        if arg == "--set-graphics-backend" {
            return args.get(i + 1).map(String::as_str).or(Some(""));
        }
    }
    None
}

#[derive(Debug, Default, PartialEq, Eq)]
struct CliInvocation {
    is_private: bool,
    is_new_window: bool,
    urls: Vec<String>,
}

fn normalize_cli_target(raw: &str, allow_test_suite: bool) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("about:") {
        let target = rest.trim_start_matches('/').trim_end_matches('/');
        if target == "blank" || target.is_empty() {
            return Some("about:blank".to_string());
        }
    }
    if !allow_test_suite
        && (lower == "take://test-suite" || lower.starts_with("take://test-suite/"))
    {
        return None;
    }
    Some(trimmed.to_string())
}

fn parse_cli_invocation(args: &[String], allow_test_suite: bool) -> CliInvocation {
    let mut inv = CliInvocation::default();
    let mut skip_next = false;
    let mut after_double_dash = false;

    for arg in args.iter().skip(1) {
        if skip_next {
            skip_next = false;
            continue;
        }
        if !after_double_dash {
            if arg == "--" {
                after_double_dash = true;
                continue;
            }
            if arg == "--app" || arg == "--set-graphics-backend" {
                skip_next = true;
                continue;
            }
            if arg.starts_with("--app=")
                || arg.starts_with("--set-graphics-backend=")
                || arg == "--test-suite"
                || arg == "--safe-mode"
                || arg == "--wayland"
                || arg == "--x11"
                || arg == "-h"
                || arg == "--help"
                || arg == "-v"
                || arg == "--version"
            {
                continue;
            }
            if arg == "--private" || arg == "-p" {
                inv.is_private = true;
                continue;
            }
            if arg == "--new-window" {
                inv.is_new_window = true;
                continue;
            }
            if arg.starts_with('-') {
                continue;
            }
        }
        if let Some(url) = normalize_cli_target(arg, allow_test_suite) {
            inv.urls.push(url);
        }
    }

    inv
}

fn has_safe_mode_flag(args: &[String]) -> bool {
    for arg in args.iter().skip(1) {
        if arg == "--" {
            break;
        }
        if arg == "--safe-mode" {
            return true;
        }
    }
    false
}

fn has_test_suite_flag(args: &[String]) -> bool {
    for arg in args.iter().skip(1) {
        if arg == "--" {
            break;
        }
        if arg == "--test-suite" {
            return true;
        }
    }
    false
}

fn apply_jit_hardening_from_db() {
    let db_path = glib::user_data_dir().join("takeweb/browser.db");
    if !db_path.is_file() {
        return;
    }
    let flags =
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let Ok(conn) = rusqlite::Connection::open_with_flags(&db_path, flags) else {
        return;
    };
    let disable_jit = conn
        .query_row(
            "SELECT value FROM app_settings WHERE key = 'disable_jit'",
            [],
            |row| row.get::<_, String>(0),
        )
        .is_ok_and(|v| v == "true");
    if disable_jit {
        unsafe {
            std::env::set_var("JSC_useJIT", "0");
            std::env::set_var("JSC_useDFGJIT", "0");
            std::env::set_var("JSC_useFTLJIT", "0");
        }
        log::info!("JSC JIT disabled via user setting");
    }
}

fn should_reject_test_suite_flag(args: &[String], debug_build: bool) -> bool {
    if debug_build {
        return false;
    }
    for arg in args.iter().skip(1) {
        if arg == "--" {
            break;
        }
        if arg == "--test-suite" {
            return true;
        }
    }
    false
}

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|arg| arg == "--version" || arg == "-v") {
        println!("takeweb {}", env!("CARGO_PKG_VERSION"));
        return glib::ExitCode::SUCCESS;
    }

    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!(
            "TakeWeb {} — Fast, privacy-focused open-source web browser for Linux\n",
            env!("CARGO_PKG_VERSION")
        );
        println!("Usage:\n  takeweb [OPTIONS] [URL...]\n");
        println!("Options:");
        println!("  -h, --help                         Show this help message");
        println!("  -v, --version                      Show version information");
        println!("  -p, --private                      Open URLs in a private browsing session");
        println!("  --new-window                       Open a new browser window");
        println!("  --app=<URL>                        Run web app in standalone chromeless mode");
        println!(
            "  --wayland                          Use native Wayland backend (default on Wayland)"
        );
        println!("  --x11                              Use X11/XWayland compatibility backend");
        println!(
            "  --set-graphics-backend=<val>       Save backend preference (auto, wayland, x11)"
        );
        println!(
            "  --safe-mode                        Start without session restore, custom wallpaper, or DMABUF"
        );
        #[cfg(debug_assertions)]
        println!("  --test-suite                       Run built-in browser test suite");
        println!();
        return glib::ExitCode::SUCCESS;
    }

    if should_reject_test_suite_flag(&args, cfg!(debug_assertions)) {
        eprintln!("Error: --test-suite is only available in debug builds.");
        return glib::ExitCode::from(2);
    }

    let db_path = glib::user_data_dir().join("takeweb/browser.db");

    if let Some(raw_backend) = resolve_set_graphics_backend_arg(&args) {
        let Some(normalized) = normalize_graphics_backend(raw_backend) else {
            eprintln!("Invalid graphics backend '{raw_backend}'. Expected: auto, wayland, or x11.");
            return glib::ExitCode::FAILURE;
        };
        if let Some(parent) = db_path.parent() {
            if let Err(err) = crate::browser::fs_util::ensure_private_dir(parent) {
                eprintln!(
                    "Failed to create data directory {}: {err}",
                    parent.display()
                );
                return glib::ExitCode::FAILURE;
            }
        }
        match storage::database::BrowserDatabase::open(&db_path) {
            Ok(db) => {
                if let Err(err) = db.set_setting("graphics_backend", normalized) {
                    eprintln!("Failed to persist graphics_backend setting: {err}");
                    return glib::ExitCode::FAILURE;
                }
                return glib::ExitCode::SUCCESS;
            }
            Err(err) => {
                eprintln!(
                    "Failed to open browser database {}: {err}",
                    db_path.display()
                );
                return glib::ExitCode::FAILURE;
            }
        }
    }

    let cli_backend = resolve_cli_graphics_backend(&args);
    if let Some(backend) = cli_backend {
        unsafe {
            std::env::set_var("TAKEWEB_GDK_BACKEND", backend);
        }
    } else if std::env::var_os("TAKEWEB_GDK_BACKEND").is_none() && db_path.exists() {
        if let Ok(Some(saved)) =
            storage::database::BrowserDatabase::read_setting_readonly(&db_path, "graphics_backend")
        {
            match saved.trim().to_ascii_lowercase().as_str() {
                "wayland" => unsafe {
                    std::env::set_var("TAKEWEB_GDK_BACKEND", "wayland");
                },
                "x11" => unsafe {
                    std::env::set_var("TAKEWEB_GDK_BACKEND", "x11");
                },
                _ => {}
            }
        }
    }

    glib::set_prgname(Some("takeweb"));
    glib::set_application_name("TakeWeb");

    // Enforce TLS 1.2+ AEAD+PFS across all GIO/GnuTLS/libsoup network operations
    browser::network::apply_tls_hardening();

    // Apply opt-in JSC no-JIT lockdown before GTK/WebKit initializes any WebProcess
    if !has_test_suite_flag(&args) {
        apply_jit_hardening_from_db();
    }

    let is_safe_mode =
        has_safe_mode_flag(&args) || std::env::var("TAKEWEB_SAFE_MODE").is_ok_and(|v| v == "1");
    if is_safe_mode {
        unsafe {
            std::env::set_var("TAKEWEB_SAFE_MODE", "1");
            std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        }
    }

    // Set graphics, WebKit, and malloc environment variables in-process before GTK/WebKit init
    // to avoid a slow startup self-re-exec; opt into re-exec via TAKEWEB_FORCE_GRAPHICS_REEXEC=1.
    if std::env::var_os("TAKEWEB_FORCE_GRAPHICS_REEXEC").is_some()
        && std::env::var_os("TAKEWEB_GRAPHICS_REEXEC").is_none()
    {
        let cfg = browser::performance::calculate_graphics_config();
        if !cfg.is_empty() {
            if let Ok(exe) = std::env::current_exe() {
                let mut cmd = std::process::Command::new(exe);
                cmd.env("TAKEWEB_GRAPHICS_REEXEC", "1");
                for (k, v) in &cfg {
                    cmd.env(k, v);
                }
                cmd.args(std::env::args_os().skip(1));
                #[cfg(unix)]
                {
                    use std::os::unix::process::CommandExt;
                    let err = cmd.exec();
                    eprintln!("graphics re-exec failed: {err}");
                    std::process::exit(1);
                }
                #[cfg(not(unix))]
                {
                    match cmd.status() {
                        Ok(status) => std::process::exit(status.code().unwrap_or(1)),
                        Err(err) => {
                            eprintln!("graphics re-exec failed: {err}");
                            std::process::exit(1);
                        }
                    }
                }
            } else {
                eprintln!("warning: failed to resolve current_exe for graphics re-exec");
            }
        }
    }

    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    // MUST run before GTK/WebKit init
    browser::performance::configure_graphics_environment();
    browser::performance::apply_tuning();

    // Initialize locale based on saved user preference or system environment
    let configured_lang = if db_path.exists() {
        storage::database::BrowserDatabase::read_setting_readonly(&db_path, "ui_language")
            .ok()
            .flatten()
    } else {
        None
    };
    i18n::init_locale(configured_lang.as_deref());

    let is_test_suite = cfg!(debug_assertions) && args.iter().any(|arg| arg == "--test-suite");
    let app_url = args.iter().enumerate().find_map(|(i, arg)| {
        if let Some(url) = arg.strip_prefix("--app=") {
            Some(url.to_string())
        } else if arg == "--app" {
            args.get(i + 1).cloned()
        } else {
            None
        }
    });

    let mut skip_next = false;
    let mut gtk_args = Vec::new();
    for (idx, arg) in args.iter().enumerate() {
        if idx == 0 {
            gtk_args.push(arg.clone());
            continue;
        }
        if skip_next {
            skip_next = false;
            continue;
        }
        if arg == "--app" || arg == "--set-graphics-backend" {
            skip_next = true;
            continue;
        }
        if arg.starts_with("--app=")
            || arg.starts_with("--set-graphics-backend=")
            || arg == "--test-suite"
            || arg == "--safe-mode"
            || arg == "--wayland"
            || arg == "--x11"
        {
            continue;
        }
        gtk_args.push(arg.clone());
    }

    let mut flags = gtk4::gio::ApplicationFlags::HANDLES_COMMAND_LINE;
    if is_test_suite || is_safe_mode || app_url.is_some() || cli_backend.is_some() {
        flags |= gtk4::gio::ApplicationFlags::NON_UNIQUE;
    }

    let app_id = std::env::var("TAKEWEB_APP_ID").unwrap_or_else(|_| APP_ID.to_string());

    let app = adw::Application::builder()
        .application_id(&app_id)
        .flags(flags)
        .build();

    app.connect_startup(|_| {
        if let Some(display) = gtk4::gdk::Display::default() {
            crate::ui::icons::setup_icon_theme(&display);
        }
        gtk4::Window::set_default_icon_name("takeweb");
    });

    let app_url_activate = app_url.clone();
    app.connect_activate(move |app| {
        if let Some(existing) = BrowserWindow::active_or_first() {
            existing.present();
            return;
        }

        let window = if let Some(ref target_url) = app_url_activate {
            BrowserWindow::new_app_mode(app, target_url)
        } else {
            BrowserWindow::new(app, is_test_suite, &[], false)
        };
        window.present();
    });

    let app_url_cmd = app_url.clone();
    app.connect_command_line(move |app, cmdline| {
        let raw_args: Vec<String> = cmdline
            .arguments()
            .into_iter()
            .map(|os| os.to_string_lossy().into_owned())
            .collect();
        let inv = parse_cli_invocation(&raw_args, is_test_suite);

        if let Some(existing) = BrowserWindow::active_or_first() {
            if inv.is_new_window {
                let win = BrowserWindow::new(app, is_test_suite, &inv.urls, inv.is_private);
                win.present();
            } else if inv.is_private {
                if inv.urls.is_empty() {
                    existing.enter_private_mode();
                } else {
                    existing.open_private_tabs(&inv.urls);
                }
                existing.present();
            } else {
                for (i, uri) in inv.urls.iter().enumerate() {
                    existing.open_tab(uri, i == 0);
                }
                existing.present();
            }
            return glib::ExitCode::SUCCESS;
        }

        let window = if let Some(ref target_url) = app_url_cmd {
            BrowserWindow::new_app_mode(app, target_url)
        } else {
            BrowserWindow::new(app, is_test_suite, &inv.urls, inv.is_private)
        };
        window.present();
        glib::ExitCode::SUCCESS
    });

    app.run_with_args(&gtk_args)
}

#[cfg(test)]
mod tests {
    use super::{
        has_safe_mode_flag, normalize_graphics_backend, parse_cli_invocation,
        resolve_cli_graphics_backend, resolve_set_graphics_backend_arg,
        should_reject_test_suite_flag,
    };

    #[test]
    fn safe_mode_flag_detected_before_double_dash() {
        let on = vec!["takeweb".into(), "--safe-mode".into()];
        assert!(has_safe_mode_flag(&on));

        let after_dd = vec!["takeweb".into(), "--".into(), "--safe-mode".into()];
        assert!(!has_safe_mode_flag(&after_dd));

        let off = vec!["takeweb".into(), "https://example.com".into()];
        assert!(!has_safe_mode_flag(&off));
    }

    #[test]
    fn test_suite_flag_rejected_in_release_before_double_dash() {
        let with_flag = vec!["takeweb".into(), "--test-suite".into()];
        assert!(should_reject_test_suite_flag(&with_flag, false));
        assert!(!should_reject_test_suite_flag(&with_flag, true));

        let after_dd = vec!["takeweb".into(), "--".into(), "--test-suite".into()];
        assert!(!should_reject_test_suite_flag(&after_dd, false));

        let normal = vec!["takeweb".into(), "https://example.com".into()];
        assert!(!should_reject_test_suite_flag(&normal, false));
    }

    #[test]
    fn cli_graphics_backend_parsing_last_wins() {
        let none = vec!["takeweb".into(), "--private".into()];
        assert_eq!(resolve_cli_graphics_backend(&none), None);

        let wl = vec![
            "takeweb".into(),
            "--wayland".into(),
            "https://example.com".into(),
        ];
        assert_eq!(resolve_cli_graphics_backend(&wl), Some("wayland"));

        let x11_override = vec!["takeweb".into(), "--wayland".into(), "--x11".into()];
        assert_eq!(resolve_cli_graphics_backend(&x11_override), Some("x11"));
    }

    #[test]
    fn set_graphics_backend_arg_and_normalization() {
        assert_eq!(normalize_graphics_backend(" Wayland "), Some("wayland"));
        assert_eq!(normalize_graphics_backend("X11"), Some("x11"));
        assert_eq!(normalize_graphics_backend("auto"), Some("auto"));
        assert_eq!(normalize_graphics_backend("mir"), None);

        let eq_args = vec!["takeweb".into(), "--set-graphics-backend=wayland".into()];
        assert_eq!(resolve_set_graphics_backend_arg(&eq_args), Some("wayland"));

        let sep_args = vec![
            "takeweb".into(),
            "--set-graphics-backend".into(),
            "x11".into(),
        ];
        assert_eq!(resolve_set_graphics_backend_arg(&sep_args), Some("x11"));
    }

    #[test]
    fn cli_invocation_preserves_private_new_window_and_filters_internal_test_suite() {
        let args = vec![
            "takeweb".into(),
            "--private".into(),
            "https://example.com".into(),
            "about://blank".into(),
            "take://test-suite".into(),
        ];
        let inv = parse_cli_invocation(&args, false);
        assert!(inv.is_private);
        assert!(!inv.is_new_window);
        assert_eq!(
            inv.urls,
            vec!["https://example.com".to_string(), "about:blank".to_string()]
        );

        let nw_args = vec![
            "takeweb".into(),
            "-p".into(),
            "--new-window".into(),
            "--wayland".into(),
            "--set-graphics-backend".into(),
            "wayland".into(),
            "example.org".into(),
        ];
        let nw = parse_cli_invocation(&nw_args, true);
        assert!(nw.is_private);
        assert!(nw.is_new_window);
        assert_eq!(nw.urls, vec!["example.org".to_string()]);
    }
}
