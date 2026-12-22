use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use pbkdf2::pbkdf2_hmac;
use sha2::Sha256;
use subtle::ConstantTimeEq;
use zeroize::Zeroize;

#[cfg(not(test))]
const PBKDF2_ITERATIONS: u32 = 600_000;
#[cfg(test)]
const PBKDF2_ITERATIONS: u32 = 10_000;

/// RFC 2898 PBKDF2-HMAC-SHA256 deriving a 32-byte key via RustCrypto (`pbkdf2` + `sha2`).
fn pbkdf2_hmac_sha256(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let mut dk = [0u8; 32];
    pbkdf2_hmac::<Sha256>(password, salt, iterations, &mut dk);
    dk
}

fn constant_time_eq(a: &[u8; 32], b: &[u8; 32]) -> bool {
    bool::from(a.ct_eq(b))
}

pub struct PasswordCheckChallenge {
    pub generation: u64,
    pub salt: [u8; 16],
    pub expected_hash: [u8; 32],
}

impl Drop for PasswordCheckChallenge {
    fn drop(&mut self) {
        self.salt.zeroize();
        self.expected_hash.zeroize();
    }
}

pub struct PrivateSessionGuard {
    password_hash: RefCell<Option<[u8; 32]>>,
    salt: RefCell<Option<[u8; 16]>>,
    is_locked: Cell<bool>,
    has_prompted_for_setup: Cell<bool>,
    failed_attempts: Cell<u32>,
    locked_until: Cell<Option<Instant>>,
    generation: Cell<u64>,
    in_flight: Cell<bool>,
}

impl Drop for PrivateSessionGuard {
    fn drop(&mut self) {
        self.clear_secrets();
    }
}

impl PrivateSessionGuard {
    pub fn new() -> Self {
        Self {
            password_hash: RefCell::new(None),
            salt: RefCell::new(None),
            is_locked: Cell::new(false),
            has_prompted_for_setup: Cell::new(false),
            failed_attempts: Cell::new(0),
            locked_until: Cell::new(None),
            generation: Cell::new(0),
            in_flight: Cell::new(false),
        }
    }

    fn clear_secrets(&self) {
        if let Some(ref mut hash) = *self.password_hash.borrow_mut() {
            hash.zeroize();
        }
        *self.password_hash.borrow_mut() = None;
        if let Some(ref mut salt) = *self.salt.borrow_mut() {
            salt.zeroize();
        }
        *self.salt.borrow_mut() = None;
    }

    pub fn is_rate_limited(&self) -> bool {
        self.locked_until
            .get()
            .is_some_and(|until| Instant::now() < until)
    }

    pub fn has_password(&self) -> bool {
        self.password_hash.borrow().is_some()
    }

    pub fn is_locked(&self) -> bool {
        self.has_password() && self.is_locked.get()
    }

    pub fn set_locked(&self, locked: bool) {
        self.is_locked.set(locked && self.has_password());
    }

    pub fn has_prompted(&self) -> bool {
        self.has_prompted_for_setup.get()
    }

    pub fn set_has_prompted(&self, prompted: bool) {
        self.has_prompted_for_setup.set(prompted);
    }

    pub fn clear_password(&self) {
        self.clear_secrets();
        self.failed_attempts.set(0);
        self.locked_until.set(None);
        self.is_locked.set(false);
        self.in_flight.set(false);
        self.generation.set(self.generation.get().wrapping_add(1));
    }

    pub fn is_in_flight(&self) -> bool {
        self.in_flight.get()
    }

    pub fn begin_password_setup(&self) -> Option<u64> {
        if self.in_flight.get() {
            return None;
        }
        self.in_flight.set(true);
        Some(self.generation.get())
    }

    pub fn derive_password_material(mut password: String) -> Option<([u8; 16], [u8; 32])> {
        let trimmed = password.trim();
        let material = if trimmed.is_empty() {
            None
        } else {
            let salt = Self::generate_csprng_salt();
            let hash = pbkdf2_hmac_sha256(trimmed.as_bytes(), &salt, PBKDF2_ITERATIONS);
            Some((salt, hash))
        };
        password.zeroize();
        material
    }

    pub fn finish_password_setup(
        &self,
        generation: u64,
        material: Option<([u8; 16], [u8; 32])>,
    ) -> bool {
        self.in_flight.set(false);
        if self.generation.get() != generation {
            if let Some((mut salt, mut hash)) = material {
                salt.zeroize();
                hash.zeroize();
            }
            return false;
        }
        self.clear_secrets();
        self.failed_attempts.set(0);
        self.locked_until.set(None);
        self.is_locked.set(false);
        if let Some((salt, hash)) = material {
            *self.salt.borrow_mut() = Some(salt);
            *self.password_hash.borrow_mut() = Some(hash);
        }
        true
    }

    #[cfg(test)]
    pub fn set_password(&self, password: &str) {
        let Some(gen_id) = self.begin_password_setup() else {
            return;
        };
        let material = Self::derive_password_material(password.to_string());
        let _ = self.finish_password_setup(gen_id, material);
    }

    pub fn begin_password_check(&self) -> Result<Option<PasswordCheckChallenge>, ()> {
        if self.in_flight.get() || self.is_rate_limited() {
            return Err(());
        }
        let hash_guard = self.password_hash.borrow();
        let salt_guard = self.salt.borrow();
        match (hash_guard.as_ref(), salt_guard.as_ref()) {
            (Some(expected_hash), Some(salt)) => {
                self.in_flight.set(true);
                Ok(Some(PasswordCheckChallenge {
                    generation: self.generation.get(),
                    salt: *salt,
                    expected_hash: *expected_hash,
                }))
            }
            (None, _) => Ok(None),
            _ => Err(()),
        }
    }

    pub fn verify_password_material(
        mut password: String,
        mut salt: [u8; 16],
        mut expected_hash: [u8; 32],
    ) -> bool {
        let mut actual_hash =
            pbkdf2_hmac_sha256(password.trim().as_bytes(), &salt, PBKDF2_ITERATIONS);
        let ok = constant_time_eq(&actual_hash, &expected_hash);
        actual_hash.zeroize();
        expected_hash.zeroize();
        salt.zeroize();
        password.zeroize();
        ok
    }

    pub fn finish_password_check(&self, generation: u64, ok: bool) -> bool {
        self.in_flight.set(false);
        if self.generation.get() != generation {
            return false;
        }
        if ok {
            self.failed_attempts.set(0);
            self.locked_until.set(None);
        } else {
            let fails = self.failed_attempts.get().saturating_add(1);
            self.failed_attempts.set(fails);
            if fails >= 3 {
                let secs = (1u64 << (fails - 3).min(5)).min(30);
                self.locked_until
                    .set(Some(Instant::now() + Duration::from_secs(secs)));
            }
        }
        ok
    }

    #[cfg(test)]
    pub fn check_password(&self, password: &str) -> bool {
        match self.begin_password_check() {
            Ok(None) => true,
            Ok(Some(ch)) => {
                let ok =
                    Self::verify_password_material(password.to_string(), ch.salt, ch.expected_hash);
                self.finish_password_check(ch.generation, ok)
            }
            Err(()) => false,
        }
    }

    pub fn reset(&self) {
        self.clear_password();
        self.has_prompted_for_setup.set(false);
    }

    fn generate_csprng_salt() -> [u8; 16] {
        let mut buf = [0u8; 16];
        if !crate::privacy::anti_fingerprint::fill_csprng_bytes(&mut buf) {
            panic!(
                "takeweb: OS CSPRNG unavailable; refusing to generate predictable password salt"
            );
        }
        buf
    }

    pub fn setup_system_lock_listener<F, W>(on_lock: F, on_wake: W)
    where
        F: Fn() + 'static,
        W: Fn() + 'static,
    {
        let lock_cb = Rc::new(on_lock);
        let wake_cb = Rc::new(on_wake);

        // 1. Subscribe asynchronously to system sleep via logind on SYSTEM bus
        {
            let cb_lock = Rc::clone(&lock_cb);
            let cb_wake = Rc::clone(&wake_cb);
            gio::bus_get(
                gio::BusType::System,
                gio::Cancellable::NONE,
                move |res| match res {
                    Ok(sys_bus) => {
                        let cb_sleep_lock = Rc::clone(&cb_lock);
                        let _ = sys_bus.subscribe_to_signal(
                            Some("org.freedesktop.login1"),
                            Some("org.freedesktop.login1.Manager"),
                            Some("PrepareForSleep"),
                            Some("/org/freedesktop/login1"),
                            None,
                            gio::DBusSignalFlags::NONE,
                            move |signal| {
                                if let Some(is_sleeping) =
                                    signal.parameters.child_value(0).get::<bool>()
                                {
                                    if is_sleeping {
                                        log::info!(
                                            "System sleep detected - locking private session"
                                        );
                                        let cb = Rc::clone(&cb_sleep_lock);
                                        glib::idle_add_local_once(move || cb());
                                    } else {
                                        log::info!(
                                            "System wake detected - restoring theme and rendering"
                                        );
                                        let cb = Rc::clone(&cb_wake);
                                        glib::idle_add_local_once(move || cb());
                                    }
                                }
                            },
                        );
                        let cb_logind_lock = Rc::clone(&cb_lock);
                        let _ = sys_bus.subscribe_to_signal(
                            Some("org.freedesktop.login1"),
                            Some("org.freedesktop.login1.Session"),
                            Some("Lock"),
                            None,
                            None,
                            gio::DBusSignalFlags::NONE,
                            move |_| {
                                log::info!(
                                    "logind session Lock detected - locking private session"
                                );
                                let cb = Rc::clone(&cb_logind_lock);
                                glib::idle_add_local_once(move || cb());
                            },
                        );
                        let cb_hint_lock = Rc::clone(&cb_lock);
                        let _ = sys_bus.subscribe_to_signal(
                            Some("org.freedesktop.login1"),
                            Some("org.freedesktop.DBus.Properties"),
                            Some("PropertiesChanged"),
                            None,
                            Some("org.freedesktop.login1.Session"),
                            gio::DBusSignalFlags::NONE,
                            move |signal| {
                                if signal.parameters.n_children() >= 2 {
                                    let changed = signal.parameters.child_value(1);
                                    let dict = glib::VariantDict::new(Some(&changed));
                                    if matches!(dict.lookup::<bool>("LockedHint"), Ok(Some(true))) {
                                        log::info!(
                                            "logind LockedHint=true - locking private session"
                                        );
                                        let cb = Rc::clone(&cb_hint_lock);
                                        glib::idle_add_local_once(move || cb());
                                    }
                                }
                            },
                        );
                    }
                    Err(err) => {
                        log::debug!("System D-Bus unavailable for sleep listener: {err}");
                    }
                },
            );
        }

        // 2. Subscribe asynchronously to screen lock on SESSION bus
        {
            let cb_lock = Rc::clone(&lock_cb);
            let cb_wake = Rc::clone(&wake_cb);
            gio::bus_get(
                gio::BusType::Session,
                gio::Cancellable::NONE,
                move |res| match res {
                    Ok(ses_bus) => {
                        for (bus_name, object_path, iface) in [
                            (
                                "org.freedesktop.ScreenSaver",
                                "/org/freedesktop/ScreenSaver",
                                "org.freedesktop.ScreenSaver",
                            ),
                            (
                                "org.freedesktop.ScreenSaver",
                                "/ScreenSaver",
                                "org.freedesktop.ScreenSaver",
                            ),
                            (
                                "org.gnome.ScreenSaver",
                                "/org/gnome/ScreenSaver",
                                "org.gnome.ScreenSaver",
                            ),
                            (
                                "org.cinnamon.ScreenSaver",
                                "/org/cinnamon/ScreenSaver",
                                "org.cinnamon.ScreenSaver",
                            ),
                            (
                                "org.mate.ScreenSaver",
                                "/org/mate/ScreenSaver",
                                "org.mate.ScreenSaver",
                            ),
                        ] {
                            let cb_l = Rc::clone(&cb_lock);
                            let cb_w = Rc::clone(&cb_wake);
                            let _ = ses_bus.subscribe_to_signal(
                                Some(bus_name),
                                Some(iface),
                                Some("ActiveChanged"),
                                Some(object_path),
                                None,
                                gio::DBusSignalFlags::NONE,
                                move |signal| {
                                    if let Some(is_active) =
                                        signal.parameters.child_value(0).get::<bool>()
                                    {
                                        if is_active {
                                            log::info!(
                                                "Screen lock detected - locking private session"
                                            );
                                            let cb = Rc::clone(&cb_l);
                                            glib::idle_add_local_once(move || cb());
                                        } else {
                                            log::info!(
                                                "Screen unlock detected - refreshing theme and rendering"
                                            );
                                            let cb = Rc::clone(&cb_w);
                                            glib::idle_add_local_once(move || cb());
                                        }
                                    }
                                },
                            );
                        }
                    }
                    Err(err) => {
                        log::debug!("Session D-Bus unavailable for screen-lock listener: {err}");
                    }
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pbkdf2_hmac_sha256_rfc6070_vectors() {
        // RFC 6070 / NIST vector: P="password", S="salt", c=1, dkLen=32
        let dk1 = pbkdf2_hmac_sha256(b"password", b"salt", 1);
        let hex1: String = dk1.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex1,
            "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b"
        );

        // P="password", S="salt", c=2, dkLen=32
        let dk2 = pbkdf2_hmac_sha256(b"password", b"salt", 2);
        let hex2: String = dk2.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex2,
            "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43"
        );
    }

    #[test]
    fn test_constant_time_eq() {
        let a = [0x42u8; 32];
        let mut b = [0x42u8; 32];
        assert!(constant_time_eq(&a, &b));
        b[31] ^= 1;
        assert!(!constant_time_eq(&a, &b));
    }

    #[test]
    fn test_guard_initial_state() {
        let guard = PrivateSessionGuard::new();
        assert!(!guard.has_password());
        assert!(!guard.is_locked());
        assert!(!guard.has_prompted());
    }

    #[test]
    fn test_guard_password_verification() {
        let guard = PrivateSessionGuard::new();
        guard.set_password("secret123");
        assert!(guard.has_password());
        assert!(guard.check_password("secret123"));
        assert!(!guard.check_password("wrong_password"));
        assert!(!guard.check_password(""));

        guard.set_has_prompted(true);
        guard.clear_password();
        assert!(!guard.has_password());
        assert!(!guard.is_locked());
        assert!(guard.has_prompted());
    }

    #[test]
    fn test_guard_lock_and_reset() {
        let guard = PrivateSessionGuard::new();
        guard.set_password("mypass");
        guard.set_has_prompted(true);
        guard.set_locked(true);
        assert!(guard.is_locked());

        guard.reset();
        assert!(!guard.has_password());
        assert!(!guard.is_locked());
        assert!(!guard.has_prompted());
        assert!(!guard.is_rate_limited());
    }

    #[test]
    fn test_guard_lockout_backoff_and_zeroize() {
        let guard = PrivateSessionGuard::new();
        guard.set_password("right-pass");
        assert!(!guard.is_rate_limited());

        assert!(!guard.check_password("bad1"));
        assert!(!guard.check_password("bad2"));
        assert!(!guard.is_rate_limited());
        assert!(!guard.check_password("bad3"));
        assert!(guard.is_rate_limited());
        assert!(!guard.check_password("right-pass"));

        guard.reset();
        assert!(!guard.is_rate_limited());
        assert!(!guard.has_password());
    }

    #[test]
    fn test_passwordless_guard_never_locks() {
        let guard = PrivateSessionGuard::new();
        assert!(!guard.has_password());
        assert!(!guard.is_locked());

        guard.set_locked(true);
        assert!(!guard.is_locked());

        guard.set_password("pw");
        guard.set_locked(true);
        assert!(guard.is_locked());

        guard.clear_password();
        assert!(!guard.is_locked());
        guard.set_locked(true);
        assert!(!guard.is_locked());
    }

    #[test]
    fn test_guard_async_in_flight_and_generation_invalidation() {
        let guard = PrivateSessionGuard::new();
        let setup_gen = guard.begin_password_setup().expect("first setup allowed");
        assert!(guard.is_in_flight());
        assert!(guard.begin_password_setup().is_none());

        let material = PrivateSessionGuard::derive_password_material("secret123".into());
        assert!(guard.finish_password_setup(setup_gen, material));
        assert!(!guard.is_in_flight());
        assert!(guard.has_password());

        let ch = guard
            .begin_password_check()
            .expect("check allowed")
            .expect("hash present");
        assert!(guard.is_in_flight());
        assert!(guard.begin_password_check().is_err());

        guard.reset();
        assert!(!guard.is_in_flight());
        let ok = PrivateSessionGuard::verify_password_material(
            "secret123".into(),
            ch.salt,
            ch.expected_hash,
        );
        assert!(ok);
        assert!(!guard.finish_password_check(ch.generation, ok));

        let stale_setup_gen = setup_gen;
        let stale_mat = PrivateSessionGuard::derive_password_material("other".into());
        assert!(!guard.finish_password_setup(stale_setup_gen, stale_mat));
        assert!(!guard.has_password());
    }
}
