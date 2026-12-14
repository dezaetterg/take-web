/// Strict allowlist Fontconfig XML that completely isolates TakeWeb from host `/etc/fonts/conf.d`,
/// user font directories, and distro-specific faces while keeping canonical Sans, Serif, Mono,
/// Cyrillic coverage, and Color Emoji intact with zero JS layout overhead.
const ISOLATED_FONTCONFIG_XML: &str = r#"<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
<fontconfig>
  <description>TakeWeb strict allowlist fontconfig profile</description>
  <dir>/usr/share/fonts</dir>
  <dir>/run/host/fonts</dir>
  <cachedir>/var/cache/fontconfig</cachedir>
  <cachedir prefix="xdg">takeweb/fontconfig/cache</cachedir>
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
      <pattern><patelt name="family"><string>Noto Sans</string></patelt></pattern>
      <pattern><patelt name="family"><string>Noto Serif</string></patelt></pattern>
      <pattern><patelt name="family"><string>Noto Sans Mono</string></patelt></pattern>
      <pattern><patelt name="family"><string>Noto Sans CJK SC</string></patelt></pattern>
      <pattern><patelt name="family"><string>Noto Sans CJK TC</string></patelt></pattern>
      <pattern><patelt name="family"><string>Noto Sans CJK JP</string></patelt></pattern>
      <pattern><patelt name="family"><string>Noto Sans CJK KR</string></patelt></pattern>
      <pattern><patelt name="family"><string>Noto Serif CJK SC</string></patelt></pattern>
      <pattern><patelt name="family"><string>Noto Serif CJK TC</string></patelt></pattern>
      <pattern><patelt name="family"><string>Noto Serif CJK JP</string></patelt></pattern>
      <pattern><patelt name="family"><string>Noto Serif CJK KR</string></patelt></pattern>
      <pattern><patelt name="family"><string>Noto Sans Arabic</string></patelt></pattern>
      <pattern><patelt name="family"><string>Noto Sans Hebrew</string></patelt></pattern>
      <pattern><patelt name="family"><string>Noto Sans Devanagari</string></patelt></pattern>
      <pattern><patelt name="family"><string>Noto Sans Math</string></patelt></pattern>
      <pattern><patelt name="family"><string>Noto Sans Symbols</string></patelt></pattern>
      <pattern><patelt name="family"><string>Noto Sans Symbols 2</string></patelt></pattern>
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
    <edit name="family" mode="append" binding="weak"><string>DejaVu Sans</string><string>Noto Sans</string><string>Noto Sans CJK SC</string><string>Noto Sans CJK JP</string><string>Noto Sans Arabic</string><string>Noto Sans Hebrew</string><string>Noto Sans Symbols 2</string><string>Noto Color Emoji</string></edit>
  </match>
  <match target="pattern">
    <test qual="any" name="family"><string>serif</string></test>
    <edit name="family" mode="prepend" binding="strong"><string>Liberation Serif</string></edit>
    <edit name="family" mode="append" binding="weak"><string>DejaVu Serif</string><string>Noto Serif</string><string>Noto Serif CJK SC</string><string>Noto Serif CJK JP</string><string>Noto Sans Arabic</string><string>Noto Sans Hebrew</string><string>Noto Sans Symbols 2</string><string>Noto Color Emoji</string></edit>
  </match>
  <match target="pattern">
    <test qual="any" name="family"><string>monospace</string></test>
    <edit name="family" mode="prepend" binding="strong"><string>Liberation Mono</string></edit>
    <edit name="family" mode="append" binding="weak"><string>DejaVu Sans Mono</string><string>Noto Sans Mono</string><string>Noto Sans CJK SC</string><string>Noto Sans CJK JP</string><string>Noto Sans Arabic</string><string>Noto Sans Hebrew</string><string>Noto Sans Symbols 2</string></edit>
  </match>
  <match target="pattern">
    <test qual="any" name="family"><string>emoji</string></test>
    <edit name="family" mode="prepend" binding="strong"><string>Noto Color Emoji</string></edit>
  </match>
  <alias><family>system-ui</family><prefer><family>Liberation Sans</family><family>DejaVu Sans</family></prefer></alias>
</fontconfig>
"#;

/// Writes the isolated Fontconfig profile under user cache dir and returns its directory.
pub fn ensure_isolated_fontconfig_file() -> Option<std::path::PathBuf> {
    let fc_dir = glib::user_cache_dir().join("takeweb").join("fontconfig");
    let fc_cache_dir = fc_dir.join("cache");
    if let Err(err) = std::fs::create_dir_all(&fc_cache_dir) {
        log::warn!("fontconfig: failed to create cache dir: {err}");
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&fc_dir, std::fs::Permissions::from_mode(0o700));
        let _ = std::fs::set_permissions(&fc_cache_dir, std::fs::Permissions::from_mode(0o700));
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
