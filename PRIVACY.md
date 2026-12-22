# TakeWeb Privacy and Security Architecture (`0.2.1-beta`)

[Русская версия](PRIVACY.ru.md)

This document specifies the privacy and isolation mechanisms in `TakeWeb 0.2.1-beta`, along with their practical limits and compatibility tradeoffs.

## Threat Model and Beta Disclaimer

> **Beta Status and Limitations**
>
> TakeWeb is beta software, not a formal anonymity suite or a Tor Browser replacement. Websites and your ISP still see your public IP address unless you route traffic through a VPN or proxy. Because anti-fingerprinting operates via WebKit settings and a document-start UserScript, advanced anti-bot or fingerprinting scripts can still identify WebKitGTK characteristics or lag on complex web apps.

```text
+-----------------------------------------------------------------------+
|                            Web Applications                           |
+-----------------------------------+-----------------------------------+
                                    |
                    +---------------+---------------+
                    |                               |
          [Blocked / Stripped]             [Masked / Perturbed]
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
When anti-fingerprinting (`anti_fingerprint/*.js`) is enabled:
- ICE candidate gathering and SDP outputs strip private LAN addresses (RFC 1918, `127.0.0.0/8`, link-local, unique-local IPv6) and `.local` mDNS hostnames across `createOffer`, `createAnswer`, `setLocalDescription`, `onicecandidate` (getter/setter via `WeakMap`), and `EventTarget.prototype.addEventListener`/`removeEventListener`.
- `MediaDeviceInfo.prototype` masks persistent device and group IDs (`""`) until microphone or camera permission is granted.
- Note: public STUN reflexive candidates (`srflx`) can still expose your external WAN IP when WebRTC remains enabled - enable **WebRTC Protection** in Settings (`webrtc_protection = true`, which disables WebRTC at the WebKit engine level) or use a VPN for full WebRTC IP suppression.

### Cookies, HTTPS-Only, and Storage Isolation
- **Tracking prevention & cookies:** WebKit Intelligent Tracking Prevention (ITP) is enabled in default presets (`Balanced`, `Strict`, `Maximum`), and cookie policy defaults to `no_third_party`.
- **HTTPS-Only:** Upgrades `http://` (case-insensitive) across direct navigation, redirects, `GET` forms, JS navigations, subframes, and auth/OAuth URLs, and blocks insecure `POST` submissions when HTTPS-Only is enabled.
- **Private windows & session guard:** Private windows use an ephemeral in-memory `NetworkSession` with a separate rotating `private_session_secret` and `private_bridge_token` (unlinkable from persistent windows); `--private <url>` forwards via `HANDLES_COMMAND_LINE` and enters ephemeral mode before opening URLs; `Ctrl+Shift+P` toggles private mode and `Ctrl+Shift+L` locks/exits the private session; profile directories and sensitive files use `0700`/`0600` permissions; `PrivateSessionGuard` provides an in-memory UI screen-lock (protects against casual shoulder-surfing and does not encrypt `WebKitWebProcess` RAM), offloading RustCrypto PBKDF2-HMAC-SHA256 (`600,000` iterations in release builds, `pbkdf2` + `sha2` + `subtle`) to background worker threads with exponential lockout after 3 failed attempts, `zeroize` memory wiping, and D-Bus screen-locker interfaces.
- **Scheme & wallpaper isolation:** `take://` is registered `display_isolated` + `local` with `Cross-Origin-Resource-Policy: same-origin`. Custom start-page wallpapers are decoded under strict size, magic-byte, and IHDR bounds and served separately via `take://start/custom_wallpaper` (`0o600` on disk, blocked in ephemeral views) and `take://start/private_custom_wallpaper` (RAM-only, ephemeral-gated). `take-bergamot://` enforces exact `take://translator` host authorization and CORS, and `take://test-suite` requires `--test-suite` (debug builds only).
- **Navigation, file chooser, error page, & download guards:** Transitions to `file://`/`take://` from web content are blocked across link clicks, middle-click, context menu actions, and `window.open("")`. File choosers validate active view/mode and show the origin host in the title. Error pages enforce strict CSP and `data-*` attributes without inline handlers. Download filenames truncate on UTF-8 char boundaries with `symlink_metadata`/`canonicalize` path checks. PWA `.desktop` files escape Freedesktop special characters.

### Network Trackers and Internal IPC
- Ad and tracker blocking runs via `adblock-rust` (`~179k` bundled rules from EasyList, EasyPrivacy, Peter Lowe, uBlock filters, and RUAdList) split into lazy-loaded `network.dat` inside `libtakeweb_web_extension.so` and off-thread `cosmetic.dat` in the UI process, paired with isolated-world cosmetic hiding (`cosmetic_filter.js`) and lightweight `scriptlet_for_url()` injection on `LoadEvent::Committed`.
- Internal IPC handlers (`takeCosmetic`, `trackerBlocked`, `fingerprintDefended`, `settingsChange`, `takeAction`, `takeMedia`, `takeTranslate`, `takeReaderMode`) run exclusively in the `takeweb-ipc` script world with CSPRNG tokens, JSON payload caps, and per-second rate limits.
- Per-tab blocked tracker logs are capped (`<= 512` domains) and queued asynchronously via `AsyncDb`. `adblock_auto_update` is disabled by default (opt-in in Settings); when enabled, it stream-downloads filter updates with a `25 MB` incremental cap at most once every 48 hours. There is no startup check against GitHub Releases.

### URL Query Stripping
Navigation URLs and copied links strip known tracking parameters in [`crates/takeweb-privacy/src/url_cleaner.rs`](crates/takeweb-privacy/src/url_cleaner.rs) using an `O(1)` `HashSet` lookup and a `16 KB` length guard:
- Prefix match: `utm_*` (`utm_source`, `utm_medium`, `utm_campaign`, `utm_content`, `utm_term`, `utm_id`, etc.).
- Exact parameters: `gclid`, `gbraid`, `wbraid`, `_ga`, `_gl`, `gad_source`, `gclsrc`, `dclid`, `fbclid`, `igshid`, `fref`, `yclid`, `ymclid`, `_openstat`, `vk_click_id`, `twclid`, `msclkid`, `ttclid`, `mc_cid`, `mc_eid`, `_hsenc`, `_hsmi`, `vero_id`, `vero_conv`, `mkt_tok`, `zanpid`, `wickedid`, `irclickid`, `ref_src`, `ref_url`, `from_source`.
- Functional OAuth parameters and `#` fragments are preserved.

---

## 2. Masked Vectors and Protection Modes

TakeWeb generates a 256-bit CSPRNG session secret from `/dev/urandom` at startup (plus a separate rotating secret for private windows). Anti-fingerprinting exposes two script modes (`Balanced` default, `Strict` optional) inside the four Privacy presets in `take://settings`:

### Privacy Presets (`take://settings`)
- **Basic:** Adblock on; HTTPS-Only, Anti-FP, Strict Anti-FP, Letterboxing, Standardize Language, ITP, Autoplay Block, and WebRTC Protection off; cookies set to `always`; JavaScript on.
- **Balanced (Default):** Adblock, HTTPS-Only, Anti-FP, and ITP on; cookies `no_third_party`; Strict Anti-FP, Letterboxing, Standardize Language, Autoplay Block, and WebRTC Protection off; JavaScript on.
- **Strict:** Enables all Balanced protections plus Strict Anti-FP, Letterboxing, Standardize Language (`en-US`), Autoplay Block, and WebRTC Protection; cookies `no_third_party`; JavaScript on.
- **Maximum:** Enables all Strict protections, sets cookies to `never`, and disables JavaScript.
- Changing any individual toggle switches the indicator to **Custom**.

### `Balanced` vs `Strict` Anti-Fingerprinting
- **Balanced (`STRICT_FP_MODE = false`):**
  - Protects Canvas (`toDataURL`, `toBlob`, `getImageData`, `isPointInPath`, `<= 2x2` WebP and `1x1`/`4x4` probes, plus Worker `OffscreenCanvas.convertToBlob`).
  - Protects WebGL (`readPixels` across cross-realm `ArrayBuffer.isView` buffers and WebGL2 `PIXEL_PACK_BUFFER` `getBufferSubData`).
  - Protects AudioContext (`getChannelData`, `copyFromChannel` immune to repeat-call/zero-buffer bypasses, `AnalyserNode` float and `getByteTimeDomainData`, `OfflineAudioContext`, `ScriptProcessorNode`).
  - Masks WebRTC (`RTCStatsReport.prototype`-preserving `getStats()` redaction), `navigator.hardwareConcurrency`, coherent `plugins`/`mimeTypes`/`pdfViewerEnabled`, WebIDL `MediaDeviceInfo.toJSON`, `navigator.platform` / User-Agent, `en-US` `.toLocaleString()` formatting, touch APIs, prototype-isolated `Worker`/`SharedWorker`/nested-Worker realms (`srcdoc`/`about:blank` + navigated iframes), and `FontFaceSet.prototype.check` / `queryLocalFonts`.
  - Preserves host timezone, native `screen` / `devicePixelRatio` / `matchMedia`, and fast synchronous DOM geometry (`offsetWidth`, `getBoundingClientRect`).
- **Strict (`STRICT_FP_MODE = true`):**
  - Uses WebKitGTK's native `WebContext` `time-zone-override="UTC"` (without overriding `LC_ALL`), wraps `Temporal.*.prototype.toLocaleString()`, drops `Proxy(Date)` to avoid `user-script` stack leaks on native exceptions, aligns `Intl`/`Date`/`Temporal`/Workers to `UTC`, coarsens `performance.now()`, `Date.now()`, `Temporal.Now.instant()`, `PerformanceResourceTiming`, `PerformanceNavigationTiming`, `AnimationTimeline.currentTime`, and Worker `Date.now()` to `20 ms` (note: `+new Date()` stays at `1 ms`), and normalizes `Screen` / `devicePixelRatio = 1` / `ScreenOrientation` / JS `window.matchMedia` (clamped `>=` viewport).
  - Expands `HW_CORE_POOL` to `[2, 4, 6, 8, 10, 12, 16, 24]`, intersects `getSupportedExtensions()` with real GPU-supported WebGL extensions (avoiding `claimedButNull` mismatches), hides `AudioWorklet` and `AudioWorkletNode`, and applies per-domain plugin subset farbling.
  - Enables multi-script/vertical-metric Font Shield probes (Latin, Cyrillic, CJK, Arabic, Math, Emoji) with event/DOM-driven cache invalidation (`DOMTokenList`, `dataset`, `className`/`id`, attributes, `<style>`, `CSSStyleSheet`, `document.fonts`) and `MutationObserver`-silent `<style>` + inline font sanitization across `offsetWidth`, `offsetHeight`, `clientWidth`, `clientHeight`, `getBoundingClientRect`, `getClientRects`, `Range.prototype`, and `measureText`.

### Native WebKitGTK Engine Features (`WebKitFeature`)
Where upstream WebKitGTK provides native C++ toggles in [`configure_engine_features`](src/browser/engine/mod.rs), TakeWeb enforces them directly at the engine layer rather than relying solely on JS wrappers:
- **Hardened tabs (`Balanced` and `Strict`):** disables `ShouldAllowUserInstalledFonts`, `EnumeratingVisibleNetworkInterfaces`, `ExposeCaptureDevicesAfterCapture`, and `ExposeDefaultSpeakerAsSpecificDevice`; enables `GlobalPrivacyControl` and `VerifyWindowOpenUserGestureFromUIProcess`.
- **Shared security & background throttling (`Hardened` and `Compat`):** enables `BlobFileAccessEnforcement`, `ContentDispositionAttachmentSandbox`, `HiddenPageDOMTimerThrottlingAutoIncreases`, and `ShouldDropNearSuspendedAssertionAfterDelay`.
- **`Strict` mode only:** disables `GamepadVibrationActuator` and `BeaconAPI` in the engine (sites with an anti-FP compatibility exemption keep them enabled); `navigator.getGamepads()` and `speechSynthesis.getVoices()` stay masked by the anti-fingerprint layer rather than toggled natively so WebKitGTK settings transitions cannot crash OAuth popups.

### Concrete Values Exposed to Web Content
- **User-Agent & Platform:** Aligned to Linux WebKitGTK (`Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15` and `Linux x86_64`), matching WebKitGTK without `MacIntel` mismatches.
- **Canvas:** Deterministic PRNG noise seeded from origin domain + session key using startup-cached primordials (immune to `createElement` hijacking) across all exported canvases and small probes.
- **WebGL:** Preserves the upstream WebKitGTK default masked WebGL persona (`gl.VENDOR` = `WebKit`, `gl.RENDERER` = `WebKit WebGL`, `WEBGL_debug_renderer_info` = `Apple Inc.` / `Apple GPU` gated behind explicit `getExtension('WEBGL_debug_renderer_info')` with WebGL1/WebGL2 separation), prototype-backed `WebGLShaderPrecisionFormat` in main world and Workers, normalized limits (`16384`), and `readPixels` / PBO perturbation.
- **AudioContext:** Per-session cloned buffer perturbation across `AudioBuffer`, `AnalyserNode`, and `OfflineAudioContext` (`startRendering` + `oncomplete` getter/setter) using cached math primordials.
- **Hardware Concurrency, Plugins, & RAM:** `navigator.hardwareConcurrency` selects from `[4, 6, 8, 12, 16]` in `Balanced` or `[2, 4, 6, 8, 10, 12, 16, 24]` in `Strict` via domain seed; `Navigator.prototype.deviceMemory` is deleted; `navigator.plugins` (5 PDF entries), `navigator.mimeTypes` (2 PDF entries), and `navigator.pdfViewerEnabled` (`true`) are served via WebIDL prototype getters and cross-realm `Navigator.prototype` tracking.
- **Display, Touch, Timezone, & Locale:** Screen normalized to `1920x1080` + MQ4 `matchMedia` (`>=`, `<=`, `=`, comma lists, `color`, dynamic viewport `orientation`), `maxTouchPoints = 0`, `TouchEvent` deleted. `Balanced` keeps native host timezone; `Strict` maps timezones to `UTC`. When `standardize_language` is active, `Intl.*`, `Date.prototype.toLocale*`, `Number.prototype.toLocaleString`, `BigInt.prototype.toLocaleString`, and `String.prototype.localeCompare` align to `en-US`.
- **Workers, Stealth Primitives, & Plain-HTTP Scoping:** Prototype-based `Worker`/`SharedWorker` wrappers avoid `Proxy` traps and kill-switches, receive only a 32-bit `DOMAIN_SEED`, resolve relative `fetch`/`XHR` URLs, and wrap nested Workers up to depth 8 (failing closed with `SecurityError` past 8). Spoofed functions match JSC multiline `Function.prototype.toString` (`\n    [native code]\n`) across navigated `srcdoc`/`about:blank`/HTTP iframes, exact argument arity, WebIDL receiver brand checks, and `1/64 px` `ClientRects` quantization. In `libtakeweb_web_extension.so`, top-level `http://` navigations missing `Sec-Fetch-Dest` match HTTPS document header scoping.
- **System Fonts (`fontconfig`):** Isolated fontconfig rules load inside `WebKitWebProcess` via `FcConfigParseAndLoad`/`FcConfigSetCurrent` without setting `FONTCONFIG_FILE` in the environment, hiding personal font directories (`~/.fonts`, `~/.local/share/fonts`).

### Per-Site Compatibility Controls
- **Take Shield:** Clicking the shield icon in the address bar lets you toggle Content Blocker and Anti-Fingerprinting independently per domain.
- **Private Windows:** Per-site exceptions in private mode reside only in RAM (`private_fp_disabled_domains`) and clear when all private tabs close.
- **Default OAuth Exemptions:** Fresh profiles seed default anti-FP-only exemptions (adblock remains enabled) for `accounts.google.com` and `appleid.apple.com` so OAuth sign-in flows work out of the box; exemptions are scoped to the top-level frame hostname (`getTopLevelFrameHostname()`), so third-party OAuth iframes (such as Google One Tap) inside non-exempt sites remain protected. Both exemptions can be removed in Settings.
- **Facebook Compatibility Banner:** Visiting `facebook.com` displays a dismissible banner to grant a per-domain anti-FP exemption or hide the notice.

---

## 3. TLS Transport Configuration

GIO / libsoup networking enforces [`HARDENED_TLS_PRIORITY`](src/browser/network.rs#L19) via `G_TLS_GNUTLS_PRIORITY`:

```text
NORMAL:-VERS-ALL:+VERS-TLS1.3:+VERS-TLS1.2
```

- **Protocols:** TLS 1.2 and TLS 1.3 only (`SSL 3.0`, `TLS 1.0`, `TLS 1.1` disabled).
- **Ciphers and Key Exchange:** Uses standard GnuTLS `NORMAL` cipher and signature ordering to stay compatible with TLS 1.2 servers and avoid creating a TakeWeb-unique JA3/JA4 handshake fingerprint.
- **Proxy & Flatpak sandbox:** Configured proxy settings (`HTTP`/`SOCKS5`/`socks5h`) apply to both WebKit browsing sessions and internal `libsoup` clients (update checks, filter list updates, and Bergamot model downloads). `socks5://` and `socks4://` are automatically upgraded to `socks5h://` and `socks4a://` so DNS resolves through the proxy. Invalid or empty URLs in `custom` proxy mode fail closed via `http://127.0.0.1:0` instead of falling back to direct connections. In Flatpak builds, downloads go to `~/Downloads` (`--filesystem=xdg-download:create` grants the sandbox `rw` access to that directory), and screen-lock integration uses `--system-talk-name=org.freedesktop.login1`.
- **Additional hardening & engine limits:** Cosmetic rules apply via native `UserStyleSheet` (no `<style data-take-cosmetic>` marker in page DOM). When `libtakeweb_web_extension.so` is loaded, WebKit's native `UserContentFilter` carries 24 disjunction-free Private Network Access rules (`.local`, `.internal`, `.lan`, RFC 1918, loopback including `127.x` and `0x7f*`, link-local, `100.64.0.0/10`, `fe80::/10`, `fc00::/7`, `::ffff:*`) that stay active even if AdBlock is turned off, so every tracker blocked on pages/iframes/Workers is counted by `adblock-rust` in Shield and `take://trackers`; `default_rules.json` is attached only as a fallback when the WebExtension is unavailable. Enabling a `custom` proxy automatically enables WebRTC protection to prevent WAN IP leaks around the proxy. `compat_settings` no longer enables automatic popups on exempted domains. `ws://`/`wss://` pass through `adblock-rust`, HTTPS-Only, and a JS `WebSocket` constructor guard that blocks public-to-local connections and upgrades public `ws://` on `https:` pages. Strict mode scopes `domainSeed` to an expanded multi-tenant `eTLD+1` suffix list, scrubs `user-script:`/`blob:`/`importScripts` (and leading `@[native code]`) frames from wrapper and Worker `Error.stack` traces, revokes Dedicated Worker `blob:` wrapper URLs immediately, blocks `fetch`/`XHR`/`importScripts` against internal bootstrap blobs in both Workers and main/iframe realms (failing closed on nested Worker `SecurityError`), uses full 8-bit `hashColor` single-channel `±1` Canvas/WebGL farbling (defeating `& 0xFE` masking, bucket collisions, and `3×3`/`4×4` median recovery with zero spatial speckles on flat fills and full `subrect`/`1×1`/`2×2`/Worker consistency), applies a 2-tap FIR tilt + smooth low-frequency Audio warp + per-sample jitter (`> 1e-12`) and `DynamicsCompressorNode.reduction` perturbation (defeating `sum1/sum2` and normalized high-pass ratios while leaving silence untouched), guards `RTCIceTransport` candidates and `icecandidateerror` events, closes Font Shield `var()`, `getComputedStyle` (`width`/`height`/`inlineSize`/`blockSize`, including `::before`/`::after` pseudo-elements), `@font-face { src: local(...) }` (`<style>`, `CSSStyleSheet`, `new FontFace`), and `OffscreenCanvas` (main + Worker), supports recursive MQ4 `not`/`and`/`or`, 3-part ranges, and extra features in `matchMedia`, coarsens `+new Date()` / `Date.prototype` (including `set*` shifts, without `Proxy(Date)` or corrupting future synthetic dates) and `File.lastModified` to `20 ms`, matches iframe `outerWidth`/`outerHeight` to the top window, uses a standard empty `ErrorEvent('error')` under Strict `CSP: worker-src 'self'`, and offers opt-in JSC no-JIT (`JSC_useJIT=0`). Remaining upstream WebKitGTK limits include GnuTLS/libsoup3 network fingerprint uniqueness, unpartitioned HSTS/TLS session tickets, no built-in DoH/ECH or OOPIF `SiteIsolation`, DNS-rebinding PNA, CNAME cloaking, native CSS `@media` viewport/DPR queries without JS, and default top-level OAuth anti-FP exceptions (`accounts.google.com`, `appleid.apple.com`) kept for sign-in compatibility.

---

## 4. Verification and Caveats

1. **Automated Unit Tests (`cargo test --workspace` - 333 tests: `288` unit + `3` CLI integration in `takeweb`, `34` `takeweb-privacy`, `8` `takeweb-web-extension`):**
   - Tracking-parameter stripping, `O(1)` lookup, `16 KB` DoS bounds, and OAuth/fragment preservation (`takeweb_privacy::url_cleaner::tests`, `tracker_classify::tests`, `adblock_engine::tests`).
   - Plain-HTTP top-document vs subresource header scoping (`takeweb-web-extension`), TLS priority enforcement, HTTPS-Only + session TLS exceptions, error-page CSP escaping, isolated schemes + `take://translator` Bergamot host checks, download path safety, file chooser / PWA escaping, and native `WebKitFeature` toggles across Balanced, Compat, and Strict profiles.
   - Primordial caching, stealth wrapper arity/format, Worker `DOMAIN_SEED` isolation, CustomEvent iframe realm detection independent of native GPC, WebIDL `plugins`/`mimeTypes`/`pdfViewerEnabled` getters, ClientRects, audio/Canvas/WebGL/WebRTC guards, private exception isolation, and `PrivateSessionGuard` lockout/zeroize.
   - Non-starving `AsyncDb` flush timing and database isolation.
2. **Live WebKitGTK Audit (`scripts/verify_privacy.sh` / `benchmarks/privacy_stress_audit.py`):**
   - Verifies Balanced, Strict (including `UTC` timezone isolation in Workers), and HTTP Worker/CSP modes inside real `WebKitGTK 6` processes covering native `WebKitFeature` state, `1x1`/`4x4`/`2x2` WebP Canvas probes, cross-realm `readPixels`, `copyFromChannel` / `getByteTimeDomainData`, `MediaDeviceInfo.toJSON`, coherent `plugins`/`mimeTypes`/`pdfViewerEnabled`, Font Shield same-tick DOM invalidation, Worker/SharedWorker strict-CSP & kill-switch resistance, cross-frame `Function.prototype.toString` across navigated iframes, `Date.parse`, and DOM/Rect throughput.
3. **Public Web Checkers & Limitations:**
   - Checked against EFF [Cover Your Tracks](https://coveryourtracks.eff.org) (`assets/screenshots/privacy_test.png`), [BrowserLeaks](https://browserleaks.com) (per-session randomized Canvas/WebGL hashes, `No Leak` WebRTC, GPC `true`), and [CreepJS](https://abrahamjuliot.github.io/creepjs/) (`0% stealth`, `0% headless`, per-session FP ID rotation).
   - **Limitations:** Online checkers and self-audits are point-in-time tests on a single machine, not a formal cryptographic audit. In Strict mode, `<style>` CSS `@media` queries still reflect the engine's layout viewport independently of `window.matchMedia`, and sites using custom WebKit behavioral probes or your real IP address can still correlate sessions.
