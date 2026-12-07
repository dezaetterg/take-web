use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

#[cfg(not(test))]
const PBKDF2_ITERATIONS: u32 = 600_000;
#[cfg(test)]
const PBKDF2_ITERATIONS: u32 = 10_000;

fn zeroize_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        // SAFETY: `b` is a valid, aligned mutable reference to initialized stack/heap memory.
        unsafe { std::ptr::write_volatile(b, 0) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

/// Minimal zero-allocation FIPS 180-4 SHA-256 implementation for PBKDF2-HMAC-SHA256.
fn sha256_bytes(chunks: &[&[u8]]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let compress = |s: &mut [u32; 8], block: &[u8; 64]| {
        let mut w = [0u32; 64];
        for (i, chunk) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*chunk);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *s;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        s[0] = s[0].wrapping_add(a);
        s[1] = s[1].wrapping_add(b);
        s[2] = s[2].wrapping_add(c);
        s[3] = s[3].wrapping_add(d);
        s[4] = s[4].wrapping_add(e);
        s[5] = s[5].wrapping_add(f);
        s[6] = s[6].wrapping_add(g);
        s[7] = s[7].wrapping_add(h);
    };

    let mut buf = [0u8; 64];
    let mut buf_len = 0usize;
    let mut total_bits = 0u64;

    for chunk in chunks {
        total_bits = total_bits.wrapping_add((chunk.len() as u64) * 8);
        let mut offset = 0usize;
        while offset < chunk.len() {
            let take = (64 - buf_len).min(chunk.len() - offset);
            buf[buf_len..buf_len + take].copy_from_slice(&chunk[offset..offset + take]);
            buf_len += take;
            offset += take;
            if buf_len == 64 {
                compress(&mut state, &buf);
                buf_len = 0;
            }
        }
    }

    buf[buf_len] = 0x80;
    buf_len += 1;
    if buf_len > 56 {
        buf[buf_len..64].fill(0);
        compress(&mut state, &buf);
        buf_len = 0;
    }
    buf[buf_len..56].fill(0);
    buf[56..64].copy_from_slice(&total_bits.to_be_bytes());
    compress(&mut state, &buf);

    let mut out = [0u8; 32];
    for (i, word) in state.iter().enumerate() {
        out[i * 4..(i + 1) * 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn hmac_sha256_precomputed(ipad: &[u8; 64], opad: &[u8; 64], data: &[&[u8]]) -> [u8; 32] {
    let mut inner_chunks: [&[u8]; 3] = [ipad, &[], &[]];
    let inner = match data.len() {
        1 => {
            inner_chunks[1] = data[0];
            sha256_bytes(&inner_chunks[..2])
        }
        2 => {
            inner_chunks[1] = data[0];
            inner_chunks[2] = data[1];
            sha256_bytes(&inner_chunks[..3])
        }
        _ => sha256_bytes(&[ipad]),
    };
    sha256_bytes(&[opad, &inner])
}

/// RFC 2898 PBKDF2-HMAC-SHA256 deriving a 32-byte key on the stack (zero heap allocations).
fn pbkdf2_hmac_sha256(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let mut key_block = [0u8; 64];
    if password.len() > 64 {
        let hashed = sha256_bytes(&[password]);
        key_block[..32].copy_from_slice(&hashed);
    } else {
        key_block[..password.len()].copy_from_slice(password);
    }

    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }

    let mut u = hmac_sha256_precomputed(&ipad, &opad, &[salt, &1u32.to_be_bytes()]);
    let mut dk = u;
    for _ in 1..iterations {
        u = hmac_sha256_precomputed(&ipad, &opad, &[&u]);
        for (d, b) in dk.iter_mut().zip(u.iter()) {
            *d ^= *b;
        }
    }
    zeroize_bytes(&mut key_block);
    zeroize_bytes(&mut ipad);
    zeroize_bytes(&mut opad);
    zeroize_bytes(&mut u);
    dk
}

fn constant_time_eq(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub struct PasswordCheckChallenge {
    pub generation: u64,
    pub salt: [u8; 16],
    pub expected_hash: [u8; 32],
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
            zeroize_bytes(hash);
        }
        *self.password_hash.borrow_mut() = None;
        if let Some(ref mut salt) = *self.salt.borrow_mut() {
            zeroize_bytes(salt);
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
        self.is_locked.get()
    }

    pub fn set_locked(&self, locked: bool) {
        self.is_locked.set(locked);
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
        zeroize_bytes(unsafe { password.as_bytes_mut() });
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
                zeroize_bytes(&mut salt);
                zeroize_bytes(&mut hash);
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
        salt: [u8; 16],
        mut expected_hash: [u8; 32],
    ) -> bool {
        let mut actual_hash =
            pbkdf2_hmac_sha256(password.trim().as_bytes(), &salt, PBKDF2_ITERATIONS);
        let ok = constant_time_eq(&actual_hash, &expected_hash);
        zeroize_bytes(&mut actual_hash);
        zeroize_bytes(&mut expected_hash);
        zeroize_bytes(unsafe { password.as_bytes_mut() });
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
        if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
            use std::io::Read;
            if f.read_exact(&mut buf).is_ok() {
                return buf;
            }
        }
        let t = (glib::monotonic_time() as u64).to_le_bytes();
        let pid = std::process::id().to_le_bytes();
        buf[..8].copy_from_slice(&t);
        buf[8..12].copy_from_slice(&pid);
        buf[12..16].copy_from_slice(&t[..4]);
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
                                        let cb = Rc::clone(&cb_lock);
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
