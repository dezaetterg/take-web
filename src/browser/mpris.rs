//! MPRIS D-Bus integration for TakeWeb (`org.mpris.MediaPlayer2.takeweb`).
//! Exposes media player controls (Play, Pause, Next, Previous) directly via GLib/GIO D-Bus
//! without spawning extra async runtimes or threads.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gio::prelude::*;
use gtk4::gio;
use gtk4::glib::{self, variant::ObjectPath};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    Play,
    Pause,
    PlayPause,
    Stop,
    Next,
    Previous,
    Raise,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackStatus {
    Playing,
    Paused,
    Stopped,
}

impl PlaybackStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Playing => "Playing",
            Self::Paused => "Paused",
            Self::Stopped => "Stopped",
        }
    }
}

pub type MediaCommandCallback = Arc<dyn Fn(MediaCommand) + Send + Sync + 'static>;

#[derive(Debug, Clone)]
pub struct MediaState {
    pub status: PlaybackStatus,
    pub title: String,
    pub artist: String,
    pub url: String,
}

impl Default for MediaState {
    fn default() -> Self {
        Self {
            status: PlaybackStatus::Stopped,
            title: "TakeWeb".to_string(),
            artist: String::new(),
            url: String::new(),
        }
    }
}

const MPRIS_OBJECT_PATH: &str = "/org/mpris/MediaPlayer2";
const MPRIS_BUS_NAME: &str = "org.mpris.MediaPlayer2.takeweb";
const MPRIS_ROOT_IFACE: &str = "org.mpris.MediaPlayer2";
const MPRIS_PLAYER_IFACE: &str = "org.mpris.MediaPlayer2.Player";

const MPRIS_INTROSPECTION_XML: &str = r#"
<node>
  <interface name="org.mpris.MediaPlayer2">
    <method name="Raise"/>
    <method name="Quit"/>
    <property name="CanQuit" type="b" access="read"/>
    <property name="Fullscreen" type="b" access="readwrite"/>
    <property name="CanSetFullscreen" type="b" access="read"/>
    <property name="CanRaise" type="b" access="read"/>
    <property name="HasTrackList" type="b" access="read"/>
    <property name="Identity" type="s" access="read"/>
    <property name="DesktopEntry" type="s" access="read"/>
    <property name="SupportedUriSchemes" type="as" access="read"/>
    <property name="SupportedMimeTypes" type="as" access="read"/>
  </interface>
  <interface name="org.mpris.MediaPlayer2.Player">
    <method name="Next"/>
    <method name="Previous"/>
    <method name="Pause"/>
    <method name="PlayPause"/>
    <method name="Stop"/>
    <method name="Play"/>
    <method name="Seek">
      <arg direction="in" type="x" name="Offset"/>
    </method>
    <method name="SetPosition">
      <arg direction="in" type="o" name="TrackId"/>
      <arg direction="in" type="x" name="Position"/>
    </method>
    <method name="OpenUri">
      <arg direction="in" type="s" name="Uri"/>
    </method>
    <property name="PlaybackStatus" type="s" access="read"/>
    <property name="LoopStatus" type="s" access="readwrite"/>
    <property name="Rate" type="d" access="readwrite"/>
    <property name="Shuffle" type="b" access="readwrite"/>
    <property name="Metadata" type="a{sv}" access="read"/>
    <property name="Volume" type="d" access="readwrite"/>
    <property name="Position" type="x" access="read"/>
    <property name="MinimumRate" type="d" access="read"/>
    <property name="MaximumRate" type="d" access="read"/>
    <property name="CanGoNext" type="b" access="read"/>
    <property name="CanGoPrevious" type="b" access="read"/>
    <property name="CanPlay" type="b" access="read"/>
    <property name="CanPause" type="b" access="read"/>
    <property name="CanSeek" type="b" access="read"/>
    <property name="CanControl" type="b" access="read"/>
  </interface>
</node>
"#;

#[derive(Default)]
struct InnerMpris {
    state: MediaState,
    connection: Option<gio::DBusConnection>,
    registration_ids: Vec<gio::RegistrationId>,
    owner_id: Option<gio::OwnerId>,
}

pub struct MprisController {
    inner: Arc<Mutex<InnerMpris>>,
}

impl MprisController {
    pub fn new<F>(on_command: F) -> Self
    where
        F: Fn(MediaCommand) + Send + Sync + 'static,
    {
        let inner = Arc::new(Mutex::new(InnerMpris::default()));
        let command_cb: MediaCommandCallback = Arc::new(on_command);

        let inner_acquired = Arc::clone(&inner);
        let cmd_acquired = Arc::clone(&command_cb);
        let inner_lost = Arc::clone(&inner);

        let owner_id = gio::bus_own_name(
            gio::BusType::Session,
            MPRIS_BUS_NAME,
            gio::BusNameOwnerFlags::NONE,
            move |conn, _name| {
                register_mpris_interfaces(&conn, &inner_acquired, &cmd_acquired);
            },
            |_conn, name| {
                log::info!("Registered {name} on session D-Bus");
            },
            move |_conn, name| {
                log::debug!("Lost or unavailable D-Bus name: {name}");
                let mut guard = inner_lost.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(c) = guard.connection.take() {
                    for id in guard.registration_ids.drain(..) {
                        let _ = c.unregister_object(id);
                    }
                }
            },
        );

        inner.lock().unwrap_or_else(|e| e.into_inner()).owner_id = Some(owner_id);
        Self { inner }
    }

    pub fn update_playback(&self, status: PlaybackStatus, title: &str, artist: &str, url: &str) {
        let new_state = MediaState {
            status,
            title: truncate_utf8(title, 256),
            artist: truncate_utf8(artist, 256),
            url: truncate_utf8(url, 2048),
        };

        let (conn_opt, status_changed) = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let prev_status = guard.state.status;
            guard.state = new_state.clone();
            (guard.connection.clone(), prev_status != new_state.status)
        };

        if let Some(conn) = conn_opt {
            let mut changed: HashMap<&str, glib::Variant> = HashMap::new();
            changed.insert("Metadata", build_metadata_variant(&new_state));
            if status_changed {
                changed.insert("PlaybackStatus", new_state.status.as_str().to_variant());
            }
            let invalidated: Vec<&str> = Vec::new();
            let params = (MPRIS_PLAYER_IFACE, changed, invalidated).to_variant();
            let _ = conn.emit_signal(
                None,
                MPRIS_OBJECT_PATH,
                "org.freedesktop.DBus.Properties",
                "PropertiesChanged",
                Some(&params),
            );
        }
    }
}

impl Drop for MprisController {
    fn drop(&mut self) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(conn) = guard.connection.take() {
            for id in guard.registration_ids.drain(..) {
                let _ = conn.unregister_object(id);
            }
        }
        if let Some(owner_id) = guard.owner_id.take() {
            gio::bus_unown_name(owner_id);
        }
    }
}

fn build_metadata_variant(state: &MediaState) -> glib::Variant {
    let mut map: HashMap<&str, glib::Variant> = HashMap::new();
    if let Ok(track_id) = ObjectPath::try_from("/org/mpris/MediaPlayer2/CurrentTrack") {
        map.insert("mpris:trackid", track_id.to_variant());
    }
    if !state.title.is_empty() {
        map.insert("xesam:title", state.title.as_str().to_variant());
    }
    if !state.artist.is_empty() {
        map.insert("xesam:artist", vec![state.artist.as_str()].to_variant());
    }
    if !state.url.is_empty() {
        map.insert("xesam:url", state.url.as_str().to_variant());
    }
    map.to_variant()
}

fn read_root_property(name: &str) -> glib::Variant {
    match name {
        "CanQuit" | "CanRaise" => true.to_variant(),
        "CanSetFullscreen" | "HasTrackList" | "Fullscreen" => false.to_variant(),
        "Identity" => "TakeWeb".to_variant(),
        "DesktopEntry" => "takeweb".to_variant(),
        "SupportedUriSchemes" => vec!["http", "https"].to_variant(),
        "SupportedMimeTypes" => {
            vec!["audio/mpeg", "audio/ogg", "video/mp4", "video/webm"].to_variant()
        }
        _ => "".to_variant(),
    }
}

fn read_player_property(name: &str, state: &MediaState) -> glib::Variant {
    match name {
        "PlaybackStatus" => state.status.as_str().to_variant(),
        "LoopStatus" => "None".to_variant(),
        "Rate" | "Volume" | "MinimumRate" | "MaximumRate" => 1.0_f64.to_variant(),
        "Shuffle" | "CanSeek" => false.to_variant(),
        "CanGoNext" | "CanGoPrevious" | "CanPlay" | "CanPause" | "CanControl" => true.to_variant(),
        "Position" => 0_i64.to_variant(),
        "Metadata" => build_metadata_variant(state),
        _ => "".to_variant(),
    }
}

fn register_mpris_interfaces(
    conn: &gio::DBusConnection,
    inner: &Arc<Mutex<InnerMpris>>,
    command_cb: &MediaCommandCallback,
) {
    let Ok(node_info) = gio::DBusNodeInfo::for_xml(MPRIS_INTROSPECTION_XML) else {
        log::warn!("Failed to parse MPRIS introspection XML");
        return;
    };

    let mut reg_ids = Vec::new();

    if let Some(root_iface) = node_info.lookup_interface(MPRIS_ROOT_IFACE) {
        let cb_method = Arc::clone(command_cb);
        match conn
            .register_object(MPRIS_OBJECT_PATH, &root_iface)
            .method_call(move |_, _, _, _, method_name, _, invocation| {
                match method_name {
                    "Raise" => cb_method(MediaCommand::Raise),
                    "Quit" => cb_method(MediaCommand::Quit),
                    _ => {}
                }
                invocation.return_value(None);
            })
            .property(|_, _, _, _, prop_name| read_root_property(prop_name))
            .set_property(|_, _, _, _, _, _| true)
            .build()
        {
            Ok(id) => reg_ids.push(id),
            Err(e) => log::warn!("Failed to register MPRIS root D-Bus interface: {e}"),
        }
    }

    if let Some(player_iface) = node_info.lookup_interface(MPRIS_PLAYER_IFACE) {
        let cb_method = Arc::clone(command_cb);
        let state_prop = Arc::clone(inner);
        match conn
            .register_object(MPRIS_OBJECT_PATH, &player_iface)
            .method_call(move |_, _, _, _, method_name, _, invocation| {
                match method_name {
                    "Next" => cb_method(MediaCommand::Next),
                    "Previous" => cb_method(MediaCommand::Previous),
                    "Pause" => cb_method(MediaCommand::Pause),
                    "PlayPause" => cb_method(MediaCommand::PlayPause),
                    "Stop" => cb_method(MediaCommand::Stop),
                    "Play" => cb_method(MediaCommand::Play),
                    _ => {}
                }
                invocation.return_value(None);
            })
            .property(move |_, _, _, _, prop_name| {
                let guard = state_prop.lock().unwrap_or_else(|e| e.into_inner());
                read_player_property(prop_name, &guard.state)
            })
            .set_property(|_, _, _, _, _, _| true)
            .build()
        {
            Ok(id) => reg_ids.push(id),
            Err(e) => log::warn!("Failed to register MPRIS player D-Bus interface: {e}"),
        }
    }

    let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
    guard.connection = Some(conn.clone());
    guard.registration_ids = reg_ids;
}

fn truncate_utf8(s: &str, max_chars: usize) -> String {
    match s.char_indices().nth(max_chars) {
        Some((idx, _)) => s[..idx].to_string(),
        None => s.to_string(),
    }
}

pub const MEDIA_LISTENER_SCRIPT: &str = r#"
(function() {
    if (window.__take_media_hooked__) return;
    window.__take_media_hooked__ = true;

    function notifyMedia(event, target) {
        try {
            if (!window.webkit || !window.webkit.messageHandlers || !window.webkit.messageHandlers.takeMedia) return;
            let title = document.title || '';
            let artist = window.location.hostname || '';
            if (navigator.mediaSession && navigator.mediaSession.metadata) {
                if (navigator.mediaSession.metadata.title) title = navigator.mediaSession.metadata.title;
                if (navigator.mediaSession.metadata.artist) artist = navigator.mediaSession.metadata.artist;
            }
            let position = (target && typeof target.currentTime === 'number') ? target.currentTime : 0;
            window.webkit.messageHandlers.takeMedia.postMessage(JSON.stringify({
                event: event,
                title: title,
                artist: artist,
                url: window.location.href || '',
                position: position
            }));
        } catch (_) {}
    }

    document.addEventListener('play', (e) => {
        if (!e.isTrusted || !(e.target instanceof HTMLMediaElement)) return;
        let now = Date.now();
        if (e.target.__last_state_sync__ && now - e.target.__last_state_sync__ < 250) return;
        e.target.__last_state_sync__ = now;
        notifyMedia('play', e.target);
    }, true);
    document.addEventListener('pause', (e) => {
        if (!e.isTrusted || !(e.target instanceof HTMLMediaElement)) return;
        let now = Date.now();
        if (e.target.__last_state_sync__ && now - e.target.__last_state_sync__ < 250) return;
        e.target.__last_state_sync__ = now;
        notifyMedia('pause', e.target);
    }, true);
    document.addEventListener('ended', (e) => {
        if (e.isTrusted && e.target instanceof HTMLMediaElement) notifyMedia('ended', e.target);
    }, true);
    document.addEventListener('timeupdate', (e) => {
        if (e.isTrusted && e.target instanceof HTMLMediaElement && !e.target.paused) {
            let now = Date.now();
            if (!e.target.__last_pos_sync__ || now - e.target.__last_pos_sync__ > 4000) {
                e.target.__last_pos_sync__ = now;
                notifyMedia('timeupdate', e.target);
            }
        }
    }, true);

    let lastDirtyState = null;
    let formCheckTimer = null;

    function checkFormDirtyNow() {
        formCheckTimer = null;
        try {
            if (!window.webkit || !window.webkit.messageHandlers || !window.webkit.messageHandlers.takeMedia) return;
            const inputs = document.querySelectorAll('input:not([type="hidden"]):not([type="submit"]):not([type="button"]):not([type="reset"]), textarea, [contenteditable="true"], [contenteditable=""]');
            let isDirty = false;
            for (let i = 0; i < inputs.length; i++) {
                const el = inputs[i];
                if (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA') {
                    if (el.value && el.value.length > 0 && el.value !== el.defaultValue) {
                        isDirty = true;
                        break;
                    }
                } else if (el.isContentEditable) {
                    const txt = el.textContent;
                    if (txt && txt.trim().length > 0) {
                        isDirty = true;
                        break;
                    }
                }
            }
            if (isDirty === lastDirtyState) return;
            lastDirtyState = isDirty;
            window.webkit.messageHandlers.takeMedia.postMessage(JSON.stringify({
                event: 'form_state',
                dirty: isDirty,
                url: window.location.href
            }));
        } catch (_) {}
    }

    function scheduleFormCheck() {
        if (formCheckTimer !== null) return;
        formCheckTimer = setTimeout(checkFormDirtyNow, 250);
    }

    document.addEventListener('input', scheduleFormCheck, true);
    document.addEventListener('change', checkFormDirtyNow, true);
    document.addEventListener('submit', function() {
        setTimeout(checkFormDirtyNow, 100);
    }, true);
    document.addEventListener('reset', function() {
        setTimeout(checkFormDirtyNow, 100);
    }, true);
})();
"#;

pub fn should_publish_mpris(tab_is_private: bool, window_is_private: bool) -> bool {
    !tab_is_private && !window_is_private
}

pub fn sanitize_mpris_url(uri: &str) -> String {
    let trimmed = uri.trim();
    let Ok(mut parsed) = url::Url::parse(trimmed) else {
        return String::new();
    };
    let scheme = parsed.scheme();
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return String::new();
    }
    let _ = parsed.set_username("");
    let _ = parsed.set_password(None);
    parsed.set_query(None);
    parsed.set_fragment(None);
    parsed.to_string()
}

pub fn media_urls_match(a: &str, b: &str) -> bool {
    let a_base = a.split('#').next().unwrap_or("");
    let b_base = b.split('#').next().unwrap_or("");
    !a_base.is_empty() && a_base == b_base
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_media_listener_script_valid() {
        assert!(MEDIA_LISTENER_SCRIPT.contains("takeMedia"));
        assert!(MEDIA_LISTENER_SCRIPT.contains("mediaSession"));
        assert!(MEDIA_LISTENER_SCRIPT.contains("HTMLMediaElement"));
        assert!(MEDIA_LISTENER_SCRIPT.contains("form_state"));
    }

    #[test]
    fn test_media_state_default() {
        let state = MediaState::default();
        assert_eq!(state.status, PlaybackStatus::Stopped);
        assert_eq!(state.title, "TakeWeb");
    }

    #[test]
    fn test_mpris_introspection_and_metadata_variant() {
        let node = gio::DBusNodeInfo::for_xml(MPRIS_INTROSPECTION_XML).expect("valid MPRIS XML");
        assert!(node.lookup_interface(MPRIS_ROOT_IFACE).is_some());
        assert!(node.lookup_interface(MPRIS_PLAYER_IFACE).is_some());

        let state = MediaState {
            status: PlaybackStatus::Playing,
            title: "Track".into(),
            artist: "Artist".into(),
            url: "https://example.com".into(),
        };
        let meta = build_metadata_variant(&state);
        assert_eq!(meta.type_(), "a{sv}");
        assert_eq!(read_root_property("DesktopEntry").str(), Some("takeweb"));
        assert_eq!(
            read_player_property("PlaybackStatus", &state).str(),
            Some("Playing")
        );
    }

    #[test]
    fn mpris_helpers_suppress_private_and_sanitize_urls() {
        assert!(should_publish_mpris(false, false));
        assert!(!should_publish_mpris(true, false));
        assert!(!should_publish_mpris(false, true));
        assert!(!should_publish_mpris(true, true));

        assert_eq!(
            sanitize_mpris_url("https://video.example/watch?v=secret#t=42"),
            "https://video.example/watch"
        );
        assert_eq!(
            sanitize_mpris_url("http://media.example/play?token=abc"),
            "http://media.example/play"
        );
        assert_eq!(
            sanitize_mpris_url("https://user:secret@media.example/play?v=1"),
            "https://media.example/play"
        );
        assert_eq!(sanitize_mpris_url("file:///home/user/private.mp4"), "");
        assert_eq!(sanitize_mpris_url("take://start/"), "");
        assert!(media_urls_match(
            "https://video.example/watch?v=1#t=10",
            "https://video.example/watch?v=1"
        ));
        assert!(!media_urls_match(
            "https://site-a.example/",
            "https://site-b.example/"
        ));
    }
}
