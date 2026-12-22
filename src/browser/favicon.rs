use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex, OnceLock};

use gio::prelude::*;
use gtk4::gdk;
use gtk4::prelude::*;

const MAX_FAVICON_CACHE_ENTRIES: usize = 256;
const MAX_FAVICON_DIMENSION: i32 = 256;
const MAX_FAVICON_FILE_BYTES: u64 = 512 * 1024;

struct FaviconSaveJob {
    file_path: PathBuf,
    dir: PathBuf,
    domain_key: String,
    width: i32,
    height: i32,
    stride: usize,
    pixels: Vec<u8>,
    tx: crate::browser::async_util::oneshot::Sender<bool>,
    saving_ref: Arc<Mutex<HashSet<String>>>,
}

pub struct FaviconManager {
    cache: Arc<Mutex<HashMap<String, gdk::Texture>>>,
    saving: Arc<Mutex<HashSet<String>>>,
    save_tx: OnceLock<SyncSender<FaviconSaveJob>>,
    dir: PathBuf,
}

static INSTANCE: OnceLock<FaviconManager> = OnceLock::new();

impl FaviconManager {
    pub fn global() -> &'static Self {
        INSTANCE.get_or_init(|| {
            let dir = glib::user_data_dir().join("takeweb").join("favicons");
            let _ = crate::browser::fs_util::ensure_private_dir(&dir);
            Self {
                cache: Arc::new(Mutex::new(HashMap::new())),
                saving: Arc::new(Mutex::new(HashSet::new())),
                save_tx: OnceLock::new(),
                dir,
            }
        })
    }

    fn save_sender(&self) -> &SyncSender<FaviconSaveJob> {
        self.save_tx.get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel::<FaviconSaveJob>(64);
            let _ = std::thread::Builder::new()
                .name("takeweb-favicon".into())
                .spawn(move || {
                    for job in rx {
                        let tmp_path = job.dir.join(format!(
                            ".{}.{}.tmp.png",
                            job.domain_key,
                            std::process::id()
                        ));
                        let bytes = glib::Bytes::from_owned(job.pixels);
                        let mem_tex = gdk::MemoryTexture::new(
                            job.width,
                            job.height,
                            gdk::MemoryFormat::B8g8r8a8Premultiplied,
                            &bytes,
                            job.stride,
                        );
                        let mut saved_ok = false;
                        if mem_tex.save_to_png(&tmp_path).is_ok() {
                            crate::browser::fs_util::set_private_file_mode(&tmp_path);
                            if fs::rename(&tmp_path, &job.file_path).is_ok() {
                                saved_ok = true;
                            } else {
                                let _ = fs::remove_file(&tmp_path);
                            }
                        } else {
                            let _ = fs::remove_file(&tmp_path);
                        }
                        if let Ok(mut saving) = job.saving_ref.lock() {
                            saving.remove(&job.domain_key);
                        }
                        let _ = job.tx.send(saved_ok);
                    }
                });
            tx
        })
    }

    /// Validates and normalizes a domain name so it can never escape the favicons directory.
    pub fn sanitize_domain_key(domain: &str) -> Option<String> {
        let d = domain
            .trim()
            .trim_start_matches("www.")
            .to_ascii_lowercase();
        if d.is_empty()
            || d.len() > 128
            || d == "localhost"
            || d.starts_with('.')
            || d.ends_with('.')
            || d.contains("..")
            || d.contains('/')
            || d.contains('\\')
            || d.contains('\0')
            || d.starts_with("take:")
            || d.starts_with("about:")
        {
            return None;
        }
        if !d
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        {
            return None;
        }
        Some(d)
    }

    pub fn cached_file_path(&self, domain: &str) -> Option<PathBuf> {
        let key = Self::sanitize_domain_key(domain)?;
        Some(self.dir.join(format!("{key}.png")))
    }

    fn insert_cache_bounded(&self, key: String, texture: gdk::Texture) {
        if let Ok(mut cache) = self.cache.lock() {
            if cache.len() >= MAX_FAVICON_CACHE_ENTRIES && !cache.contains_key(&key) {
                let drop_count = MAX_FAVICON_CACHE_ENTRIES / 2;
                let victims: Vec<String> = cache.keys().take(drop_count).cloned().collect();
                for k in victims {
                    cache.remove(&k);
                }
            }
            cache.insert(key, texture);
        }
    }

    pub fn extract_domain(url_or_domain: &str) -> String {
        let trimmed = url_or_domain.trim();
        if let Ok(parsed) = url::Url::parse(trimmed) {
            if let Some(host) = parsed.host_str() {
                return host.trim_start_matches("www.").to_lowercase();
            }
        }
        let clean = trimmed
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_start_matches("www.")
            .split('/')
            .next()
            .unwrap_or(trimmed)
            .split(':')
            .next()
            .unwrap_or(trimmed);
        clean.to_lowercase()
    }

    pub fn get_cached(&self, domain: &str) -> Option<gdk::Texture> {
        let d = Self::sanitize_domain_key(domain)?;
        if let Ok(cache) = self.cache.lock() {
            if let Some(tex) = cache.get(&d) {
                return Some(tex.clone());
            }
        }
        let file_path = self.dir.join(format!("{}.png", d));
        if fs::metadata(&file_path).is_ok_and(|m| m.len() <= MAX_FAVICON_FILE_BYTES) {
            let gfile = gio::File::for_path(&file_path);
            if let Ok(texture) = gdk::Texture::from_file(&gfile) {
                self.insert_cache_bounded(d, texture.clone());
                return Some(texture);
            }
        }
        None
    }

    pub fn save_texture(&self, domain: &str, texture: &gdk::Texture) {
        self.save_texture_with_callback(domain, texture, None::<fn()>);
    }

    pub fn save_texture_with_callback<F: FnOnce() + 'static>(
        &self,
        domain: &str,
        texture: &gdk::Texture,
        on_saved: Option<F>,
    ) {
        let Some(d) = Self::sanitize_domain_key(domain) else {
            return;
        };
        let width = texture.width();
        let height = texture.height();
        if width <= 0
            || height <= 0
            || width > MAX_FAVICON_DIMENSION
            || height > MAX_FAVICON_DIMENSION
        {
            return;
        }
        self.insert_cache_bounded(d.clone(), texture.clone());
        let file_path = self.dir.join(format!("{}.png", d));
        if std::fs::metadata(&file_path).is_ok_and(|m| m.len() > 0) {
            return;
        }
        if let Ok(mut saving) = self.saving.lock() {
            if !saving.insert(d.clone()) {
                return;
            }
        }
        let stride = (width as usize).saturating_mul(4);
        let Some(total) = stride.checked_mul(height as usize) else {
            if let Ok(mut saving) = self.saving.lock() {
                saving.remove(&d);
            }
            return;
        };
        let mut pixels = vec![0u8; total];
        texture.download(&mut pixels, stride);

        let (tx, rx) = crate::browser::async_util::oneshot::channel::<bool>();
        if let Some(cb) = on_saved {
            glib::spawn_future_local(async move {
                if matches!(rx.await, Ok(true)) {
                    cb();
                }
            });
        }

        let job = FaviconSaveJob {
            file_path,
            dir: self.dir.clone(),
            domain_key: d.clone(),
            width,
            height,
            stride,
            pixels,
            tx,
            saving_ref: Arc::clone(&self.saving),
        };
        if self.save_sender().try_send(job).is_err() {
            if let Ok(mut saving) = self.saving.lock() {
                saving.remove(&d);
            }
        }
    }

    pub fn clear_all(&self) {
        if let Ok(mut guard) = self.cache.lock() {
            guard.clear();
        }
        Self::clear_cache_dir(&self.dir);
    }

    fn clear_cache_dir(dir: &std::path::Path) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let is_png = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("png"));
            if !is_png {
                continue;
            }
            if let Ok(ft) = entry.file_type() {
                if ft.is_file() {
                    let _ = fs::remove_file(&path);
                }
            }
        }
    }

    pub fn create_favicon_widget(url_or_domain: &str, _title: &str) -> gtk4::Widget {
        let domain = Self::extract_domain(url_or_domain);
        let image = gtk4::Image::new();
        image.set_pixel_size(18);
        image.add_css_class("take-favicon-img");

        if let Some(texture) = Self::global().get_cached(&domain) {
            image.set_paintable(Some(&texture));
            return image.upcast();
        }

        image.set_icon_name(Some("web-browser-symbolic"));
        image.upcast()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_domain_key_blocks_traversal_and_invalid_names() {
        assert_eq!(
            FaviconManager::sanitize_domain_key("www.Example.COM"),
            Some("example.com".to_string())
        );
        assert_eq!(
            FaviconManager::sanitize_domain_key("sub.domain-1.org"),
            Some("sub.domain-1.org".to_string())
        );
        assert_eq!(
            FaviconManager::sanitize_domain_key("../../etc/passwd"),
            None
        );
        assert_eq!(FaviconManager::sanitize_domain_key("foo/bar.com"), None);
        assert_eq!(FaviconManager::sanitize_domain_key("foo\\bar.com"), None);
        assert_eq!(FaviconManager::sanitize_domain_key(".hidden"), None);
        assert_eq!(FaviconManager::sanitize_domain_key("a..b.com"), None);
        assert_eq!(FaviconManager::sanitize_domain_key("localhost"), None);
        assert_eq!(FaviconManager::sanitize_domain_key("take://start"), None);
        assert_eq!(FaviconManager::sanitize_domain_key(""), None);
    }

    #[test]
    fn extract_domain_normalizes_www_and_subpaths() {
        assert_eq!(
            FaviconManager::extract_domain("https://www.apple.com/nl/"),
            FaviconManager::extract_domain("https://apple.com")
        );
        assert_eq!(
            FaviconManager::extract_domain("https://www.google.com/search?q=test"),
            "google.com"
        );
    }

    #[test]
    fn clear_cache_dir_removes_only_png_files() {
        let dir =
            std::env::temp_dir().join(format!("takeweb_favicon_clear_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let png = dir.join("example.com.png");
        let keep = dir.join("notes.txt");
        fs::write(&png, b"png").unwrap();
        fs::write(&keep, b"txt").unwrap();

        FaviconManager::clear_cache_dir(&dir);

        assert!(!png.exists());
        assert!(keep.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
