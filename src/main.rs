mod browser;
mod i18n;
mod privacy;
mod storage;
mod ui;

use std::cell::RefCell;
use std::rc::Rc;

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
        println!("  -h, --help          Show this help message");
        println!("  -v, --version       Show version information");
        println!("  -p, --private       Open a private browsing window");
        println!("  --new-window        Open a new browser window");
        println!("  --app=<URL>         Run web app in standalone chromeless mode");
        println!(
            "  --wayland           Use native Wayland backend (experimental, faster, less tested)"
        );
        println!("  --x11               Use X11/XWayland graphics backend");
        println!("  --test-suite        Run built-in browser test suite\n");
        return glib::ExitCode::SUCCESS;
    }

    let db_path = glib::user_data_dir().join("takeweb/browser.db");

    if let Some(raw_backend) = resolve_set_graphics_backend_arg(&args) {
        let Some(normalized) = normalize_graphics_backend(raw_backend) else {
            eprintln!("Invalid graphics backend '{raw_backend}'. Expected: auto, wayland, or x11.");
            return glib::ExitCode::FAILURE;
        };
        if let Some(parent) = db_path.parent() {
            if let Err(err) = std::fs::create_dir_all(parent) {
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
    glib::set_application_name("Take Web");

    // Enforce modern TLS 1.2+ with AEAD ciphers across all GIO/GnuTLS/libsoup network operations
    browser::network::apply_tls_hardening();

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

    let is_test_suite = args.iter().any(|arg| arg == "--test-suite");
    let is_private = args.iter().any(|arg| arg == "--private" || arg == "-p");
    let is_new_window = args.iter().any(|arg| arg == "--new-window");
    let app_url = args.iter().enumerate().find_map(|(i, arg)| {
        if let Some(url) = arg.strip_prefix("--app=") {
            Some(url.to_string())
        } else if arg == "--app" {
            args.get(i + 1).cloned()
        } else {
            None
        }
    });

    let cli_urls: Vec<String> = args
        .iter()
        .skip(1)
        .filter(|arg| !arg.starts_with('-'))
        .cloned()
        .collect();

    let mut skip_next = false;
    let mut gtk_args = Vec::new();
    for arg in &args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if arg == "--app" {
            skip_next = true;
            continue;
        }
        if arg.starts_with("--app=")
            || arg == "--test-suite"
            || arg == "--private"
            || arg == "-p"
            || arg == "--new-window"
            || arg == "--wayland"
            || arg == "--x11"
        {
            continue;
        }
        gtk_args.push(arg.clone());
    }

    let mut flags = gtk4::gio::ApplicationFlags::HANDLES_OPEN;
    if is_test_suite || is_new_window || app_url.is_some() || cli_backend.is_some() {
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

    // The window's signal handlers only hold weak references to its state,
    // so something has to own it for as long as the application runs.
    let browser: Rc<RefCell<Option<BrowserWindow>>> = Rc::new(RefCell::new(None));

    let browser_activate = Rc::clone(&browser);
    let urls_activate = cli_urls.clone();
    let app_url_activate = app_url.clone();
    app.connect_activate(move |app| {
        let mut slot = browser_activate.borrow_mut();
        if let Some(existing) = slot.as_ref() {
            if is_private {
                existing.enter_private_mode();
            }
            existing.present();
            return;
        }

        let window = if let Some(ref target_url) = app_url_activate {
            BrowserWindow::new_app_mode(app, target_url)
        } else {
            BrowserWindow::new(app, is_test_suite, &urls_activate, is_private)
        };
        window.present();
        *slot = Some(window);
    });

    let browser_open = Rc::clone(&browser);
    let app_url_open = app_url.clone();
    app.connect_open(move |app, files, _hint| {
        let uris: Vec<String> = files
            .iter()
            .map(|f| {
                let uri = f.uri().to_string();
                if let Some(rest) = uri.strip_prefix("about:") {
                    let target = rest.trim_start_matches('/').trim_end_matches('/');
                    if target == "blank" || target.is_empty() {
                        return "about:blank".to_string();
                    }
                }
                if uri.starts_with("file://") && !f.query_exists(gtk4::gio::Cancellable::NONE) {
                    if let Some(path) = f.path() {
                        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                            if name.contains('.') && !name.contains(' ') {
                                return name.to_string();
                            }
                        }
                    }
                }
                uri
            })
            .collect();
        let mut slot = browser_open.borrow_mut();
        if let Some(existing) = slot.as_ref() {
            if is_private {
                existing.open_private_tabs(&uris);
            } else {
                for (i, uri) in uris.iter().enumerate() {
                    existing.open_tab(uri, i == 0);
                }
            }
            existing.present();
            return;
        }

        let window = if let Some(ref target_url) = app_url_open {
            BrowserWindow::new_app_mode(app, target_url)
        } else {
            BrowserWindow::new(app, is_test_suite, &uris, is_private)
        };
        window.present();
        *slot = Some(window);
    });

    app.run_with_args(&gtk_args)
}

#[cfg(test)]
mod tests {
    use super::{
        normalize_graphics_backend, resolve_cli_graphics_backend, resolve_set_graphics_backend_arg,
    };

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
}
