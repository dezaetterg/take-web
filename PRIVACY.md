# TakeWeb Privacy and Security Architecture (`0.1.2-beta`)

[Русская версия](PRIVACY.ru.md)

This document describes the privacy mechanisms implemented in `TakeWeb 0.1.2-beta`, along with their limitations and site-compatibility tradeoffs.

## Threat Model and Beta Disclaimer

> **Beta Status and Limitations**
>
> TakeWeb is beta software, not a formal anonymity suite or a Tor replacement. Websites and your ISP still see your public IP address unless you use a VPN or proxy. Anti-fingerprinting runs primarily through WebKit settings and a document-start UserScript, so advanced anti-bot or fingerprinting scripts can still notice WebKitGTK characteristics or behave unexpectedly on complex web apps.

```
+-----------------------------------------------------------------------+
|                            Web Applications                           |
+-----------------------------------+-----------------------------------+
                                    |
                    +---------------+---------------+
                    |                               |
          [Blocked / Stripped]             [Masked / Farbled]
          * WebRTC IP discovery            * HTML5 Canvas readback
          * Third-party tracking cookies   * WebGL vendor / renderer
          * Known tracker rules (filter)   * AudioContext buffers
          * URL click identifiers          * ClientRects / Font probing
                    |                               |
                    +---------------+---------------+
                                    |
                        +-----------v-----------+
                        |  Hardened TLS Stack   |
                        |  TLS 1.2+ & AEAD only |
                        +-----------------------+
```

---

## 1. Blocked and Stripped Vectors

### WebRTC IP Leaks
When anti-fingerprinting (`anti_fingerprint.js`) is active, ICE candidate gathering and SDP outputs strip private local LAN addresses (RFC 1918, `127.0.0.0/8`, link-local, unique-local IPv6) and `.local` mDNS hostnames, and `navigator.mediaDevices.enumerateDevices` returns generic fallback entries until mic/camera permission is granted. Note that public STUN reflexive candidates (`srflx`) can still expose your external WAN IP when WebRTC is left enabled — enable **WebRTC Protection** in Settings (`webrtc_protection = true`, which disables WebRTC at the WebKit engine level) or use a VPN if you need full WebRTC IP suppression.

### Cookies and Cross-Site Storage
- WebKit Intelligent Tracking Prevention (ITP) is enabled by default.
- Cookie acceptance policy defaults to `no_third_party`.
- Private windows use an ephemeral in-memory `NetworkSession` (`localStorage`, `IndexedDB`, cookies, and cache clear on close) and can be locked with a password (`Ctrl+Shift+L`).

### Network Trackers
- Ad and tracker blocking uses `adblock-rust` (`~179k` rules from EasyList, EasyPrivacy, Peter Lowe, uBlock filters, and RUAdList) inside `libtakeweb_web_extension.so` (`send-request` network blocking + split lazy `network.dat`) paired with isolated-world cosmetic hiding (`cosmetic.dat`).
- Known blocker/analytics requests are counted locally per domain and displayed in the Take Shield popover. When `adblock_auto_update` is enabled (configurable in Settings), filter lists refresh automatically at most once every 48 hours; there is no startup update check against GitHub Releases.

### URL Query Stripping
Navigation URLs and copied links strip known tracking parameters in [`src/privacy/url_cleaner.rs`](src/privacy/url_cleaner.rs):
- Prefix match: `utm_*` (`utm_source`, `utm_medium`, `utm_campaign`, `utm_content`, `utm_term`, `utm_id`, etc.).
- Exact parameters: `gclid`, `gbraid`, `wbraid`, `_ga`, `_gl`, `gad_source`, `gclsrc`, `dclid`, `fbclid`, `igshid`, `fref`, `yclid`, `ymclid`, `_openstat`, `vk_click_id`, `twclid`, `msclkid`, `ttclid`, `mc_cid`, `mc_eid`, `_hsenc`, `_hsmi`, `vero_id`, `vero_conv`, `mkt_tok`, `zanpid`, `wickedid`, `irclickid`, `ref_src`, `ref_url`, `from_source`.
- Functional OAuth parameters and fragments are preserved.

---

## 2. Masked Vectors and Protection Modes

TakeWeb exposes two anti-fingerprinting modes in Settings (`take://settings`), backed by a 256-bit random session secret generated per launch from `/dev/urandom`:

### `Balanced` (Default) vs `Strict`
- **Balanced (`STRICT_FP_MODE = false`):** protects Canvas (`toDataURL`, `toBlob`, `getImageData`), WebGL, AudioContext (`getChannelData`, `copyFromChannel`, frequency data, `decodeAudioData`, `OfflineAudioContext.startRendering`), WebRTC, `navigator.hardwareConcurrency`, `navigator.platform` / User-Agent, timezone, `Screen` dimensions, touch capabilities, and `FontFaceSet.prototype.check` / `queryLocalFonts` without hooking synchronous layout properties (`offsetWidth`, `getBoundingClientRect` DOM style rewrites).
- **Strict (`STRICT_FP_MODE = true`):** adds strict font whitelist sanitization across inline layout geometry (`offsetWidth`, `offsetHeight`, `getBoundingClientRect`, `getClientRects`, `Range.prototype`, `measureText`) and strict font rules (`ALLOWED_STRICT_FONTS`), at the cost of measurable DOM/layout latency (`~40 ms` vs `~26 ms` in offline speed tests).

### Concrete Values Exposed to Web Content
- **User-Agent & Platform:** aligned to native Linux WebKit (`Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Safari/605.1.15` and `Linux x86_64`) without synthetic `Version/60.5` or mismatched `MacIntel` strings.
- **Canvas:** deterministic PRNG noise seeded from origin domain + ephemeral session salt (`toDataURL`, `toBlob`, `getImageData`). Single-pixel (`1x1`) readbacks pass through untouched to avoid canary traps while protecting larger canvases.
- **WebGL:** standardized to `Intel` (`TARGET_WEBGL_VENDOR`) and `Mesa Intel(R) UHD Graphics 620 (KBL GT2)`, normalized parameter ceiling (`16384`), blocked sensitive debug extensions, and subtle `readPixels` noise.
- **AudioContext:** per-session cloned buffer perturbation across `AudioBuffer` / `AnalyserNode` readouts.
- **Hardware Concurrency & RAM:** `navigator.hardwareConcurrency` selects from `HW_CORE_POOL = [2, 4, 8, 16]` based on session seed; `Navigator.prototype.deviceMemory` is deleted (consistent with WebKit/Safari behavior).
- **Display, Touch & Timezone:** screen normalized to `1920x1080`, touch points set to `0`, and `Date` / `Intl.DateTimeFormat` aligned to `America/New_York` whenever the exposed locale is English (matching `Accept-Language: en-US` and avoiding timezone/locale contradictions).
- **Stealth Wrappers:** wrapped APIs preserve `[native code]` via `Function.prototype.toString` and construct behavior matching native builtins.
- **System Fonts (`fontconfig`):** isolated fontconfig rules hide optional host user font directories outside standard system sets.

### Per-Site Compatibility Controls
Because aggressive anti-fingerprinting breaks or slows down some web applications:
- **Take Shield:** clicking the shield icon lets you disable Content Blocker or Anti-Fingerprinting independently per domain.
- **Private Windows:** per-site exceptions in private mode stay in RAM (`private_fp_disabled_domains`) and clear when all private tabs close.
- **Facebook Compatibility Banner:** navigating to `facebook.com` offers a dismissible banner to add a fingerprint exemption or dismiss permanently.

---

## 3. TLS Transport Configuration

GIO / libsoup networking enforces [`HARDENED_TLS_PRIORITY`](src/browser/network.rs#L23-L24) via `G_TLS_GNUTLS_PRIORITY`:

```text
NORMAL:-VERS-ALL:+VERS-TLS1.3:+VERS-TLS1.2:-KX-ALL:+ECDHE-ECDSA:+ECDHE-RSA:-CIPHER-ALL:+AES-128-GCM:+AES-256-GCM:+CHACHA20-POLY1305:-MAC-ALL:+AEAD:-GROUP-ALL:+GROUP-X25519:+GROUP-SECP256R1:+GROUP-SECP384R1
```

- **Protocols:** TLS 1.2 and TLS 1.3 only (`SSL 3.0`, `TLS 1.0`, `TLS 1.1` disabled).
- **Ciphers and Key Exchange:** AEAD ciphers (`AES-128-GCM`, `AES-256-GCM`, `CHACHA20-POLY1305`) with `ECDHE-ECDSA` / `ECDHE-RSA` over `X25519`, `secp256r1`, and `secp384r1` (explicitly listed to avoid `HelloRetryRequest` +1 RTT stalls).

---

## 4. How Privacy Is Verified (and What Is Not Claimed)

1. **Automated Unit Tests (`cargo test`):** the Rust test suite verifies:
   - Exact tracking-parameter stripping and preservation of functional/OAuth query strings (`privacy::url_cleaner::tests`).
   - TLS priority string enforcement and HTTPS-Only upgrade rules (`browser::network::tests`).
   - Presence of single-wrap ClientRects hooks, audio/Canvas/WebGL/WebRTC guards, Linux UA consistency without `MacIntel`/`Apple GPU`, timezone alignment, stealth wrapper properties, and private exception isolation (`privacy::anti_fingerprint::tests`, `browser::engine::tests`).
   - Tracker hit coalescing and database isolation (`storage::async_db::tests`, `storage::database::tests`).
2. **Public Web Checkers (historical manual checks):**
   - Earlier builds were checked against EFF [Cover Your Tracks](https://coveryourtracks.eff.org) (`assets/screenshots/privacy_test.png`: blocking tracking ads/invisible trackers, randomized fingerprint) and [BrowserLeaks](https://browserleaks.com).
   - **Important caveats:** online fingerprint checkers are point-in-time web tests on a single machine, not a formal cryptographic or security audit. Websites using custom WebKit behavioral probes, CSS feature detection, or your real IP address can still distinguish or correlate sessions.
