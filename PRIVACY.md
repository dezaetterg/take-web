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
When anti-fingerprinting (`anti_fingerprint/*.js`) is active, ICE candidate gathering and SDP outputs strip private local LAN addresses (RFC 1918, `127.0.0.0/8`, link-local, unique-local IPv6) and `.local` mDNS hostnames across `createOffer`, `createAnswer`, `setLocalDescription`, `onicecandidate` (getter+setter via `WeakMap`), and `EventTarget.prototype.addEventListener`/`removeEventListener`, while `MediaDeviceInfo.prototype` hides persistent device and group IDs (`""`) until mic/camera permission is granted. Note that public STUN reflexive candidates (`srflx`) can still expose your external WAN IP when WebRTC is left enabled — enable **WebRTC Protection** in Settings (`webrtc_protection = true`, which disables WebRTC at the WebKit engine level) or use a VPN if you need full WebRTC IP suppression.

### Cookies, HTTPS-Only, and Storage Isolation
- WebKit Intelligent Tracking Prevention (ITP) is enabled by default, and cookie policy defaults to `no_third_party`.
- **HTTPS-Only:** upgrades `http://` (case-insensitive) across direct navigation, redirects, `GET` forms, JS navigations, subframes, and auth/OAuth URLs, and blocks insecure `POST` form submissions when HTTPS-Only is active.
- **Private Browsing & Session Isolation:** private windows use an ephemeral in-memory `NetworkSession` with a separate rotating `private_session_secret` and `private_bridge_token` (unlinkable from normal windows), CLI `--private <url>` enters ephemeral mode before opening URLs, profile directories/files use `0700`/`0600` permissions, and `PrivateSessionGuard` (`Ctrl+Shift+L`) uses PBKDF2-HMAC-SHA256 (`600,000` iterations in release) with exponential lockout backoff after 3 failed attempts, `write_volatile` zeroization, and explicit D-Bus screen-locker interfaces.
- **Scheme, Upload, & Error-Page Safety:** `take://` is registered display-isolated + local with `Cross-Origin-Resource-Policy: same-origin` so third-party origins cannot probe internal resources; custom start-page wallpapers are decoded under strict size/magic/IHDR pixel-bomb limits and served separately via `take://start/custom_wallpaper` (persistent `0o600`, blocked from ephemeral sessions) and `take://start/private_custom_wallpaper` (RAM-only, ephemeral-gated); `take-bergamot://` enforces exact `take://translator` host authorization and CORS; `take://test-suite` is gated behind `--test-suite`; `file://`/`take://` navigation is blocked across middle-click, context menu, and `window.open("")`; file choosers validate active view/mode and display origin host in the title; custom error pages enforce strict CSP and `data-*` attributes without inline handlers; download names truncate cleanly on UTF-8 char boundaries with `symlink_metadata`/`canonicalize` path checks.

### Network Trackers
- Ad and tracker blocking uses `adblock-rust` (`~179k` bundled rules from EasyList, EasyPrivacy, Peter Lowe, uBlock filters, and RUAdList) split into lazy-loaded `network.dat` inside `libtakeweb_web_extension.so` and off-thread `cosmetic.dat` in the UI process, paired with isolated-world cosmetic hiding (`cosmetic_filter.js`) and lightweight `scriptlet_for_url()` injection on `LoadEvent::Committed`.
- All internal IPC handlers (`takeCosmetic`, `trackerBlocked`, `fingerprintDefended`, `settingsChange`, `takeAction`, `takeMedia`, `takeTranslate`, `takeReaderMode`) are isolated in the `takeweb-ipc` world with CSPRNG tokens, payload byte caps, and per-second rate limits. Known tracker requests are capped (`<= 512` per tab) and written via a non-starving `AsyncDb` queue. When `adblock_auto_update` is enabled in Settings, filter lists stream-download with a `25 MB` incremental byte limit at most once every 48 hours; there is no startup update check against GitHub Releases.

### URL Query Stripping
Navigation URLs and copied links strip known tracking parameters in [`crates/takeweb-privacy/src/url_cleaner.rs`](crates/takeweb-privacy/src/url_cleaner.rs) using an `O(1)` `HashSet` lookup and a `16 KB` input guard:
- Prefix match: `utm_*` (`utm_source`, `utm_medium`, `utm_campaign`, `utm_content`, `utm_term`, `utm_id`, etc.).
- Exact parameters: `gclid`, `gbraid`, `wbraid`, `_ga`, `_gl`, `gad_source`, `gclsrc`, `dclid`, `fbclid`, `igshid`, `fref`, `yclid`, `ymclid`, `_openstat`, `vk_click_id`, `twclid`, `msclkid`, `ttclid`, `mc_cid`, `mc_eid`, `_hsenc`, `_hsmi`, `vero_id`, `vero_conv`, `mkt_tok`, `zanpid`, `wickedid`, `irclickid`, `ref_src`, `ref_url`, `from_source`.
- Functional OAuth parameters and fragments are preserved.

---

## 2. Masked Vectors and Protection Modes

TakeWeb exposes two anti-fingerprinting modes in Settings (`take://settings`), backed by a 256-bit CSPRNG session secret generated from `/dev/urandom` (with a separate secret rotated for private sessions):

### `Balanced` (Default) vs `Strict`
- **Balanced (`STRICT_FP_MODE = false`):** protects Canvas (`toDataURL`, `toBlob`, `getImageData`, `isPointInPath`, `2x2` WebP & `4x4`/`1x1` bursts, and Worker `OffscreenCanvas.convertToBlob`), WebGL (`readPixels` across cross-realm `ArrayBuffer.isView` buffers & WebGL2 `PIXEL_PACK_BUFFER` `getBufferSubData`), AudioContext (`getChannelData`, `copyFromChannel` immune to repeat-call/zero-buf bypasses, `AnalyserNode` including `getByteTimeDomainData`, `OfflineAudioContext`, `ScriptProcessorNode`), WebRTC (`RTCStatsReport.prototype`-preserving `getStats()` redaction), `navigator.hardwareConcurrency`, coherent `plugins`/`mimeTypes`/`pdfViewerEnabled`, WebIDL `MediaDeviceInfo.toJSON`, `navigator.platform` / User-Agent, `en-US` `.toLocaleString()` formatting, `Screen` + MQ4 `matchMedia`, touch APIs, prototype-isolated `Worker`/`SharedWorker`/`nested-Worker` realms (`srcdoc`/`about:blank` + navigated iframes), and `FontFaceSet.prototype.check` / `queryLocalFonts` while leaving host timezone and synchronous layout properties (`offsetWidth`, inline styles) fast.
- **Strict (`STRICT_FP_MODE = true`):** adds `UTC` timezone alignment (`Date`, `Date.parse` non-ISO strings, `Intl`, Workers, and child `WebKitWebProcess` `TZ`), expanded multi-script/vertical-metric Font Shield probes (Latin, Cyrillic, CJK, Arabic, Math, Emoji) with event/DOM-driven cache invalidation (`DOMTokenList`, `dataset`, `className`/`id`, attributes, `<style>`, `CSSStyleSheet`, `document.fonts`) instead of microtask flushes, and silent `<style>` + inline font sanitization (`MutationObserver`-suppressed across `offsetWidth`, `offsetHeight`, `clientWidth`, `clientHeight`, `getBoundingClientRect`, `getClientRects`, `Range.prototype`, and `measureText`) preserving `~167k ops/s` (`~60 ms` / 10k calls) while blocking same-tick stylesheet/DOM font probing.

### Concrete Values Exposed to Web Content
- **User-Agent & Platform:** aligned to native Linux WebKitGTK (`Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15` and `Linux x86_64`), matching WebKitGTK's standard version token without `MacIntel` mismatches.
- **Canvas:** deterministic PRNG noise seeded from origin domain + session key using startup-cached primordials (immune to fail-open `createElement` hijacking) across all exported canvases (including `<= 2x2` WebP probes) and `1x1` readback bursts.
- **WebGL:** keeps the native WebKitGTK persona (`gl.VENDOR` = `WebKit`, `gl.RENDERER` = `WebKit WebGL`, `WEBGL_debug_renderer_info` = `Apple Inc.` / `Apple GPU`, gated strictly behind explicit `getExtension('WEBGL_debug_renderer_info')` and WebGL1/WebGL2 enum separation), prototype-backed `WebGLShaderPrecisionFormat` in main world and Workers, normalized limits (`16384`), and subtle `readPixels` / PBO noise across typed-array/`DataView` readbacks.
- **AudioContext:** per-session cloned buffer perturbation across `AudioBuffer` / `AnalyserNode` (frequency and float/byte time-domain) / `OfflineAudioContext` (`startRendering` + `oncomplete` getter/setter) using cached math primordials.
- **Hardware Concurrency, Plugins, & RAM:** `navigator.hardwareConcurrency` selects from the core pool per session; `Navigator.prototype.deviceMemory` is deleted; `navigator.plugins` (5 standard PDF viewer entries), `navigator.mimeTypes` (2 PDF entries), and `navigator.pdfViewerEnabled` (`true`) are served coherently via WebIDL prototype getters and cross-realm `Navigator.prototype` state tracking.
- **Display, Touch, Timezone & Locale:** screen normalized to `1920x1080` + MQ4 `matchMedia` (`>=`, `<=`, `=`, comma lists, `color`, dynamic viewport `orientation`), `maxTouchPoints = 0`, `TouchEvent` deleted, `Balanced` retains the native host timezone while `Strict` maps `Date` / `Date.parse` / `Intl` / Workers to `UTC`, and `Intl.*`, `Date.prototype.toLocale*`, `Number.prototype.toLocaleString`, `BigInt.prototype.toLocaleString`, and `String.prototype.localeCompare` align with `en-US` when language standardization is enabled.
- **Workers, Stealth Primitives, & Plain-HTTP Scoping:** prototype-based `Worker`/`SharedWorker` wrappers expose no `Proxy` traps or kill-switches, receive only a 32-bit `DOMAIN_SEED` (no globals leaked in workers), resolve relative `fetch`/`XHR` URLs cleanly, and enforce nested `Worker` wrapping up to depth 8 (failing closed with `SecurityError` past 8). Spoofed functions match JSC multiline `Function.prototype.toString` (`\n    [native code]\n`) across navigated/nested `srcdoc` and `about:blank` iframes, exact argument arity, WebIDL receiver brand checks, prototype-level hooks (`Performance.prototype.now`, `Navigator.prototype.sendBeacon` with `URL` coercion when WebExtension is inactive, `Document.prototype.referrer`, `MediaQueryList.prototype.matches`, `SpeechSynthesis.prototype.getVoices`, `DOMRectList.prototype`), and `1/64 px` LayoutUnit-quantized `ClientRects`. In `libtakeweb_web_extension.so`, top-level `http://` navigations missing `Sec-Fetch-Dest` are scoped consistently with HTTPS header exceptions.
- **System Fonts (`fontconfig`):** isolated fontconfig rules inside `WebKitWebProcess` load directly via `FcConfigParseAndLoad`/`FcConfigSetCurrent` without setting `FONTCONFIG_FILE` in the environment, hiding personal user font directories (`~/.fonts`, `~/.local/share/fonts`).

### Per-Site Compatibility Controls
Because aggressive anti-fingerprinting breaks or slows down some web applications:
- **Take Shield & Profiles:** clicking the shield icon lets you disable Content Blocker or Anti-Fingerprinting independently per domain; the `Work` profile explicitly disables profile-level blocking/anti-FP and indicates this clearly in Shield and Settings.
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

1. **Automated Unit Tests (`cargo test --workspace` — 214 tests: `183` `takeweb`, `26` `takeweb-privacy`, `5` `takeweb-web-extension`):**
   - Exact tracking-parameter stripping, `O(1)` lookup, `16 KB` DoS bounds, and OAuth/fragment preservation (`takeweb_privacy::url_cleaner::tests`, `tracker_classify::tests`, `adblock_engine::tests`).
   - Plain-HTTP top-document vs subresource header scoping (`takeweb-web-extension`), TLS priority string enforcement, HTTPS-Only rules, error-page CSP escaping, isolated schemes + exact `take://translator` Bergamot host checks, download path safety, and file chooser / PWA escaping (`browser::network::tests`, `error_page::tests`, `scheme_handler::tests`, `download_manager::tests`, `pwa::tests`, `policy::tests`).
   - Presence of primordials, stealth wrapper arity/format, Worker `DOMAIN_SEED` insulation, coherent `plugins`/`mimeTypes`/`pdfViewerEnabled` WebIDL getters, ClientRects, audio/Canvas/WebGL/WebRTC guards, private exception isolation, and `PrivateSessionGuard` lockout/zeroize (`privacy::anti_fingerprint::tests`, `session_guard::tests`, `browser::engine::tests`).
   - Non-starving `AsyncDb` periodic flush and database isolation (`storage::async_db::tests`, `storage::database::tests`).
2. **Live WebKitGTK Attack & Compatibility Audits (`benchmarks/privacy_stress_audit.py`):**
   - Verified in Balanced, Strict, and HTTP Worker/CSP modes across real `WebKitGTK 6` processes covering `1x1`/`4x4`/`2x2` WebP Canvas probes, cross-realm `readPixels`, `copyFromChannel` / `getByteTimeDomainData` audio checks, `MediaDeviceInfo.toJSON`, coherent `plugins`/`mimeTypes`/`pdfViewerEnabled` + cross-realm getters, Font Shield same-tick DOM invalidation (`dataset`, ancestor `className`, `<style>`), Worker/SharedWorker strict-CSP & kill-switch resistance, cross-frame `Function.prototype.toString` across navigated `srcdoc`/HTTP iframes, `Date.parse`, and DOM/Rect throughput.
3. **Public Web Checkers & Caveats:**
   - Earlier builds were checked against EFF [Cover Your Tracks](https://coveryourtracks.eff.org) (`assets/screenshots/privacy_test.png`: blocking tracking ads/invisible trackers, randomized fingerprint) and [BrowserLeaks](https://browserleaks.com).
   - **Important caveats:** online fingerprint checkers and self-audits are point-in-time web tests on a single machine, not a formal cryptographic certification. Websites using custom WebKit behavioral probes, CSS feature detection, or your real IP address can still distinguish or correlate sessions.
