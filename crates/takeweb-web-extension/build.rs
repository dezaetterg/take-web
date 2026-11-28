fn main() {
    pkg_config::Config::new()
        .probe("webkitgtk-web-process-extension-6.0")
        .expect("webkitgtk-web-process-extension-6.0 pkg-config dependency");
    pkg_config::Config::new()
        .probe("libsoup-3.0")
        .expect("libsoup-3.0 pkg-config dependency");
}
