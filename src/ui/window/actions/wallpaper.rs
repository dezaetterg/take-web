use gtk4::gdk_pixbuf;
use gtk4::prelude::*;
use std::rc::Rc;
use webkit6::prelude::*;

use super::super::{Inner, START_URL};
use crate::browser::scheme_handler::detect_raster_wallpaper_mime;

const MAX_WALLPAPER_INPUT_BYTES: usize = 64 * 1024 * 1024;
const MAX_WALLPAPER_ENCODED_BYTES: usize = 2_500_000;
const MAX_WALLPAPER_RAW_FALLBACK_BYTES: usize = 3_500_000;
const MAX_WALLPAPER_DIMENSION: i32 = 16384;
const MAX_WALLPAPER_PIXELS: u64 = 64_000_000;

fn scale_pixbuf_max_dim(pixbuf: &gdk_pixbuf::Pixbuf, max_dim: i32) -> Option<gdk_pixbuf::Pixbuf> {
    let w = pixbuf.width();
    let h = pixbuf.height();
    if w <= 0 || h <= 0 {
        return None;
    }
    if w <= max_dim && h <= max_dim {
        return Some(pixbuf.clone());
    }
    let (tw, th) = if w >= h {
        let scaled_h = (((h as i64) * (max_dim as i64)) + (w as i64 / 2)) / (w as i64);
        (max_dim, (scaled_h as i32).max(1))
    } else {
        let scaled_w = (((w as i64) * (max_dim as i64)) + (h as i64 / 2)) / (h as i64);
        ((scaled_w as i32).max(1), max_dim)
    };
    pixbuf.scale_simple(tw, th, gdk_pixbuf::InterpType::Bilinear)
}

pub(crate) fn read_regular_file_bounded(file: &gio::File, max_bytes: usize) -> Option<Vec<u8>> {
    use std::io::Read;

    let info = file
        .query_info(
            "standard::type,standard::size",
            gio::FileQueryInfoFlags::NONE,
            None::<&gio::Cancellable>,
        )
        .ok()?;
    if info.file_type() != gio::FileType::Regular {
        return None;
    }
    let size = info.size();
    if size <= 0 || size as usize > max_bytes {
        return None;
    }
    let stream = file.read(None::<&gio::Cancellable>).ok()?;
    let mut reader = stream.into_read();
    let mut buf = Vec::with_capacity((size as usize).min(4 * 1024 * 1024));
    let mut chunk = [0u8; 65536];
    loop {
        let n = reader.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        if buf.len().saturating_add(n) > max_bytes {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    (!buf.is_empty()).then_some(buf)
}

pub(crate) fn encode_custom_wallpaper_bytes(bytes: &[u8]) -> Option<(Vec<u8>, &'static str)> {
    if bytes.is_empty() || bytes.len() > MAX_WALLPAPER_INPUT_BYTES {
        return None;
    }
    let mime = detect_raster_wallpaper_mime(bytes)?;
    if mime == "image/png" && bytes.len() >= 24 && &bytes[12..16] == b"IHDR" {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        if w == 0
            || h == 0
            || w > MAX_WALLPAPER_DIMENSION as u32
            || h > MAX_WALLPAPER_DIMENSION as u32
            || (w as u64).saturating_mul(h as u64) > MAX_WALLPAPER_PIXELS
        {
            return None;
        }
    }

    match gdk_pixbuf::PixbufLoader::with_mime_type(mime) {
        Ok(loader) => {
            let rejected = std::rc::Rc::new(std::cell::Cell::new(false));
            let rejected_flag = rejected.clone();
            loader.connect_size_prepared(move |ldr, w, h| {
                let pixels = (w as u64).saturating_mul(h as u64);
                if w <= 0
                    || h <= 0
                    || w > MAX_WALLPAPER_DIMENSION
                    || h > MAX_WALLPAPER_DIMENSION
                    || pixels > MAX_WALLPAPER_PIXELS
                {
                    rejected_flag.set(true);
                    ldr.set_size(1, 1);
                    return;
                }
                if w > 2560 || h > 2560 {
                    let (tw, th) = if w >= h {
                        let sh = (((h as i64) * 2560) + (w as i64 / 2)) / (w as i64);
                        (2560, (sh as i32).max(1))
                    } else {
                        let sw = (((w as i64) * 2560) + (h as i64 / 2)) / (h as i64);
                        ((sw as i32).max(1), 2560)
                    };
                    ldr.set_size(tw, th);
                }
            });
            let write_ok = loader.write(bytes).is_ok();
            let close_ok = loader.close().is_ok();
            if rejected.get() || !write_ok || !close_ok {
                return None;
            }
            let decoded = loader.pixbuf()?;
            let oriented = decoded.apply_embedded_orientation().unwrap_or(decoded);
            let scaled_2560 = scale_pixbuf_max_dim(&oriented, 2560)?;
            if oriented.has_alpha() {
                if let Ok(png_buf) = scaled_2560.save_to_bufferv("png", &[]) {
                    if png_buf.len() <= MAX_WALLPAPER_ENCODED_BYTES {
                        return Some((png_buf, "image/png"));
                    }
                }
            }
            for quality in &["88", "76"] {
                if let Ok(jpg_buf) = scaled_2560.save_to_bufferv("jpeg", &[("quality", quality)]) {
                    if jpg_buf.len() <= MAX_WALLPAPER_ENCODED_BYTES {
                        return Some((jpg_buf, "image/jpeg"));
                    }
                }
            }
            for &(max_dim, quality) in &[(1920, "78"), (1600, "70"), (1280, "62")] {
                if let Some(scaled) = scale_pixbuf_max_dim(&oriented, max_dim) {
                    if let Ok(jpg_buf) = scaled.save_to_bufferv("jpeg", &[("quality", quality)]) {
                        if jpg_buf.len() <= MAX_WALLPAPER_ENCODED_BYTES {
                            return Some((jpg_buf, "image/jpeg"));
                        }
                    }
                }
            }
            None
        }
        Err(_) => {
            if bytes.len() <= MAX_WALLPAPER_RAW_FALLBACK_BYTES {
                Some((bytes.to_vec(), mime))
            } else {
                None
            }
        }
    }
}

#[cfg(test)]
pub(crate) fn encode_custom_wallpaper_data_url(bytes: &[u8]) -> Option<String> {
    let (buf, mime) = encode_custom_wallpaper_bytes(bytes)?;
    Some(format!("data:{mime};base64,{}", glib::base64_encode(&buf)))
}

impl Inner {
    pub(crate) fn open_custom_wallpaper_picker(self: &Rc<Self>) {
        let split_is_start = self.split.active.get()
            && self.split.web_view.borrow().as_ref().is_some_and(|v| {
                v.uri()
                    .is_some_and(|u| crate::browser::BrowserEngine::logical_url(&u) == START_URL)
            });
        let has_tab_start = self
            .tabs
            .borrow()
            .iter()
            .any(|t| t.logical_url() == START_URL);
        if !has_tab_start && !split_is_start {
            return;
        }

        let is_private = if self.split.active.get() && self.split.focused.get() && split_is_start {
            self.is_private_mode.get()
        } else {
            self.current_tab().is_some_and(|t| t.is_private)
        };

        let img_filter = gtk4::FileFilter::new();
        img_filter.set_name(Some("Images"));
        img_filter.add_mime_type("image/*");
        let dialog = Self::create_filtered_file_dialog(Some(img_filter));

        let weak = Rc::downgrade(self);
        dialog.open(Some(&self.window), None::<&gio::Cancellable>, move |res| {
            let Ok(file) = res else {
                return;
            };
            let weak_task = weak.clone();
            glib::MainContext::default().spawn_local(async move {
                let encoded = gio::spawn_blocking(move || {
                    let bytes = read_regular_file_bounded(&file, MAX_WALLPAPER_INPUT_BYTES)?;
                    encode_custom_wallpaper_bytes(&bytes)
                })
                .await;
                let Some(this) = weak_task.upgrade() else {
                    return;
                };
                match encoded {
                    Ok(Some((buf, mime))) => {
                        let ts = glib::real_time() / 1000;
                        let url = if is_private {
                            let has_private_view = this.tabs.borrow().iter().any(|t| t.is_private)
                                || (this.split.active.get() && this.is_private_mode.get());
                            if !has_private_view {
                                return;
                            }
                            crate::browser::scheme_handler::set_private_custom_wallpaper(buf, mime);
                            format!("take://start/private_custom_wallpaper?v={ts}")
                        } else {
                            if let Err(err) =
                                crate::browser::scheme_handler::save_normal_custom_wallpaper(&buf)
                            {
                                log::warn!("Failed to persist custom wallpaper: {err}");
                                return;
                            }
                            format!("take://start/custom_wallpaper?v={ts}")
                        };
                        this.dispatch_custom_wallpaper(&url, is_private);
                    }
                    Ok(None) => {
                        log::warn!(
                            "Selected file rejected or could not be decoded as a supported wallpaper image"
                        );
                    }
                    Err(err) => {
                        log::warn!("Wallpaper encoding task failed: {err:?}");
                    }
                }
            });
        });
    }

    pub(crate) fn delete_custom_wallpaper(&self) {
        let split_is_start = self.split.active.get()
            && self.split.web_view.borrow().as_ref().is_some_and(|v| {
                v.uri()
                    .is_some_and(|u| crate::browser::BrowserEngine::logical_url(&u) == START_URL)
            });
        let is_private = if self.split.active.get() && self.split.focused.get() && split_is_start {
            self.is_private_mode.get()
        } else {
            self.current_tab().is_some_and(|t| t.is_private)
        };
        if is_private {
            crate::browser::scheme_handler::clear_private_custom_wallpaper();
        } else {
            crate::browser::scheme_handler::delete_normal_custom_wallpaper();
        }
    }

    fn dispatch_custom_wallpaper(&self, data_url: &str, is_private: bool) {
        let payload = serde_json::Value::String(data_url.to_string());
        for tab in self.tabs.borrow().iter() {
            if tab.is_private == is_private && tab.logical_url() == START_URL {
                if let Some(view) = tab.view() {
                    Self::dispatch_payload(&view, "__takeApplyCustomWallpaper", payload.clone());
                }
            }
        }
        if self.split.active.get() && self.is_private_mode.get() == is_private {
            if let Some(ref view) = *self.split.web_view.borrow() {
                let uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
                if crate::browser::BrowserEngine::logical_url(&uri) == START_URL {
                    Self::dispatch_payload(view, "__takeApplyCustomWallpaper", payload);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{detect_raster_wallpaper_mime, encode_custom_wallpaper_data_url};

    #[test]
    fn test_custom_wallpaper_mime_and_encode_rejects_svg_and_encodes_png() {
        assert_eq!(detect_raster_wallpaper_mime(b"<svg></svg>"), None);
        assert_eq!(detect_raster_wallpaper_mime(b""), None);
        assert_eq!(
            detect_raster_wallpaper_mime(b"RIFF\x00\x00\x00\x00WEBPVP8 "),
            Some("image/webp")
        );
        assert_eq!(
            detect_raster_wallpaper_mime(b"\xFF\xD8\xFF\xE0\x00\x10JFIF"),
            Some("image/jpeg")
        );
        assert_eq!(
            detect_raster_wallpaper_mime(b"\x00\x00\x00\x20ftypavif\x00\x00"),
            Some("image/avif")
        );

        assert!(encode_custom_wallpaper_data_url(b"<svg onload=alert(1)/>").is_none());
        let valid_svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><rect width="100" height="100" fill="red"/></svg>"#;
        assert!(encode_custom_wallpaper_data_url(valid_svg).is_none());

        // Forged 20000x20000 PNG IHDR pixel-bomb must be rejected before decoding full raster
        let forged_big_png: &[u8] = &[
            0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H',
            b'D', b'R', 0x00, 0x00, 0x4E, 0x20, 0x00, 0x00, 0x4E, 0x20, 0x08, 0x02, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        assert!(encode_custom_wallpaper_data_url(forged_big_png).is_none());

        let png = include_bytes!("../../../../resources/icons/takeweb_256.png");
        let encoded = encode_custom_wallpaper_data_url(png).expect("should encode PNG wallpaper");
        assert!(encoded.starts_with("data:image/png;base64,"));

        let tmp_dir = std::env::temp_dir().join(format!("takeweb-wp-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp_dir);
        let big_file = tmp_dir.join("oversize.bin");
        let ok_file = tmp_dir.join("valid.png");
        std::fs::write(&big_file, vec![0u8; 32]).unwrap();
        std::fs::write(&ok_file, png).unwrap();
        assert!(
            super::read_regular_file_bounded(&gtk4::gio::File::for_path(&big_file), 16).is_none()
        );
        let read_back =
            super::read_regular_file_bounded(&gtk4::gio::File::for_path(&ok_file), 1024 * 1024)
                .expect("valid regular file read");
        assert_eq!(read_back.len(), png.len());
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
