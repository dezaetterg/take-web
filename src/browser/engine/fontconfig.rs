/// Strict allowlist Fontconfig XML that completely isolates TakeWeb from host `/etc/fonts/conf.d`,
/// user font directories, and distro-specific faces while keeping canonical Sans, Serif, Mono,
/// Cyrillic coverage, and Color Emoji intact with zero JS layout overhead.
const ISOLATED_FONTCONFIG_XML: &str = r#"<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
<fontconfig>
  <description>TakeWeb strict allowlist fontconfig profile</description>
  <dir>/usr/share/fonts</dir>
  <cachedir>/var/cache/fontconfig</cachedir>
  <cachedir prefix="xdg">fontconfig</cachedir>
  <selectfont>
    <rejectfont>
      <pattern></pattern>
    </rejectfont>
    <acceptfont>
      <pattern><patelt name="family"><string>Liberation Sans</string></patelt></pattern>
      <pattern><patelt name="family"><string>Liberation Serif</string></patelt></pattern>
      <pattern><patelt name="family"><string>Liberation Mono</string></patelt></pattern>
      <pattern><patelt name="family"><string>DejaVu Sans</string></patelt></pattern>
      <pattern><patelt name="family"><string>DejaVu Serif</string></patelt></pattern>
      <pattern><patelt name="family"><string>DejaVu Sans Mono</string></patelt></pattern>
      <pattern><patelt name="family"><string>Noto Color Emoji</string></patelt></pattern>
    </acceptfont>
    <rejectfont>
      <glob>*/DejaVu*Condensed*</glob>
      <glob>*/DejaVu*Light*</glob>
      <pattern><patelt name="family"><string>DejaVu Sans Condensed</string></patelt></pattern>
      <pattern><patelt name="family"><string>DejaVu Sans Light</string></patelt></pattern>
      <pattern><patelt name="family"><string>DejaVu Serif Condensed</string></patelt></pattern>
    </rejectfont>
  </selectfont>
  <match target="pattern">
    <test qual="any" name="family"><string>sans-serif</string></test>
    <edit name="family" mode="prepend" binding="strong"><string>Liberation Sans</string></edit>
    <edit name="family" mode="append" binding="weak"><string>DejaVu Sans</string><string>Noto Color Emoji</string></edit>
  </match>
  <match target="pattern">
    <test qual="any" name="family"><string>serif</string></test>
    <edit name="family" mode="prepend" binding="strong"><string>Liberation Serif</string></edit>
    <edit name="family" mode="append" binding="weak"><string>DejaVu Serif</string><string>Noto Color Emoji</string></edit>
  </match>
  <match target="pattern">
    <test qual="any" name="family"><string>monospace</string></test>
    <edit name="family" mode="prepend" binding="strong"><string>Liberation Mono</string></edit>
    <edit name="family" mode="append" binding="weak"><string>DejaVu Sans Mono</string></edit>
  </match>
  <match target="pattern">
    <test qual="any" name="family"><string>emoji</string></test>
    <edit name="family" mode="prepend" binding="strong"><string>Noto Color Emoji</string></edit>
  </match>
  <alias><family>system-ui</family><prefer><family>Liberation Sans</family><family>DejaVu Sans</family></prefer></alias>
  <alias><family>Arial</family><prefer><family>Liberation Sans</family></prefer></alias>
  <alias><family>Helvetica</family><prefer><family>Liberation Sans</family></prefer></alias>
  <alias><family>Helvetica Neue</family><prefer><family>Liberation Sans</family></prefer></alias>
  <alias><family>Times New Roman</family><prefer><family>Liberation Serif</family></prefer></alias>
  <alias><family>Times</family><prefer><family>Liberation Serif</family></prefer></alias>
  <alias><family>Courier New</family><prefer><family>Liberation Mono</family></prefer></alias>
  <alias><family>Courier</family><prefer><family>Liberation Mono</family></prefer></alias>
  <alias><family>Georgia</family><prefer><family>Liberation Serif</family></prefer></alias>
  <alias><family>Verdana</family><prefer><family>DejaVu Sans</family></prefer></alias>
</fontconfig>
"#;

/// Writes the isolated Fontconfig profile under user cache dir and returns its directory.
pub fn ensure_isolated_fontconfig_file() -> Option<std::path::PathBuf> {
    let fc_dir = glib::user_cache_dir().join("takeweb").join("fontconfig");
    if let Err(err) = std::fs::create_dir_all(&fc_dir) {
        log::warn!("fontconfig: failed to create cache dir: {err}");
        return None;
    }
    let conf_path = fc_dir.join("takeweb-fonts.conf");
    let needs_write = std::fs::read_to_string(&conf_path)
        .map(|existing| existing != ISOLATED_FONTCONFIG_XML)
        .unwrap_or(true);
    if needs_write {
        if let Err(err) = std::fs::write(&conf_path, ISOLATED_FONTCONFIG_XML) {
            log::warn!("fontconfig: failed to write {}: {err}", conf_path.display());
            return None;
        }
    }
    Some(conf_path)
}

/// Configures `FONTCONFIG_FILE` before GTK/WebKit initialization when not explicitly overridden.
pub fn configure_isolated_fontconfig() {
    if let Some(conf_path) = ensure_isolated_fontconfig_file() {
        if std::env::var_os("FONTCONFIG_FILE").is_none() {
            std::env::set_var("FONTCONFIG_FILE", &conf_path);
            log::info!(
                "fontconfig: isolated profile active at {}",
                conf_path.display()
            );
        }
    }
}
