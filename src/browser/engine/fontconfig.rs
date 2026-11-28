/// Standardized Linux Fontconfig XML that hides personal user font directories and rare
/// PostScript/URW faces while keeping core Linux typography, distro-agnostic Noto paths
/// (Debian/Ubuntu, Arch, Fedora), standard GTK UI fonts, Cyrillic/CJK fallbacks, and Emoji intact.
const ISOLATED_FONTCONFIG_XML: &str = r#"<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
<fontconfig>
  <description>TakeWeb standardized Linux fontconfig profile</description>
  <dir>/usr/share/fonts</dir>
  <include ignore_missing="yes">/etc/fonts/conf.d</include>
  <cachedir>/var/cache/fontconfig</cachedir>
  <cachedir prefix="xdg">fontconfig</cachedir>
  <selectfont>
    <acceptfont>
      <glob>*/NotoColorEmoji*</glob>
      <glob>*/NotoMono*</glob>
      <glob>*/NotoSans-*</glob>
      <glob>*/NotoSansMono*</glob>
      <glob>*/NotoSansDisplay*</glob>
      <glob>*/NotoSerif-*</glob>
      <glob>*/NotoSerifDisplay*</glob>
      <glob>*/NotoSansMath*</glob>
      <glob>*/NotoSansSymbols*</glob>
      <glob>*/NotoSansArabic-*</glob>
      <glob>*/NotoSansHebrew-*</glob>
      <glob>*/NotoSansDevanagari-*</glob>
      <glob>*/NotoSansThai-*</glob>
      <glob>*/NotoSansBengali-*</glob>
      <glob>*/NotoSansTamil-*</glob>
      <glob>*/NotoSansGeorgian-*</glob>
      <glob>*/NotoSansArmenian-*</glob>
      <glob>*/NotoSansEthiopic-*</glob>
      <glob>*/Inter*</glob>
      <glob>*/Cantarell*</glob>
      <glob>*/Adwaita*</glob>
    </acceptfont>
    <rejectfont>
      <glob>*/.fonts*</glob>
      <glob>*/.local/share/fonts*</glob>
      <glob>*/X11*</glob>
      <glob>*/applefonts*</glob>
      <glob>*/hack*</glob>
      <glob>*/libreoffice*</glob>
      <glob>*/nanum*</glob>
      <glob>*/freefont*</glob>
      <glob>*/fira*</glob>
      <glob>*/lato*</glob>
      <glob>*/roboto*</glob>
      <glob>*/font-awesome*</glob>
      <glob>*/URWBookman*</glob>
      <glob>*/C059*</glob>
      <glob>*/P052*</glob>
      <glob>*/Z003*</glob>
      <glob>*/URWGothic*</glob>
      <glob>*/D050000L*</glob>
      <glob>*/StandardSymbolsPS*</glob>
      <glob>*/NotoSerifCJK*</glob>
      <glob>*/noto/*</glob>
      <glob>*/google-noto/*</glob>
      <pattern><patelt name="family"><string>Apple Color Emoji</string></patelt></pattern>
    </rejectfont>
  </selectfont>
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
