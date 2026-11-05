# TakeWeb Privacy and Security Architecture

This document describes the technical defenses implemented in TakeWeb to mitigate device fingerprinting, tracking, and transport-level vulnerabilities.

## Threat Model and Boundaries

> **Important Disclaimer**
> 
> TakeWeb is not a Tor replacement. Your public IP is still visible to websites and your ISP.
> 
> TakeWeb does not route network traffic through an anonymization overlay network. Websites you visit can identify your public egress IP address unless you utilize an external VPN or SOCKS proxy.

TakeWeb defends against cross-site tracking, behavioral fingerprinting, and cryptographic degradation while preserving web platform compatibility.

```
+-----------------------------------------------------------------------+
|                            Web Applications                           |
+-----------------------------------+-----------------------------------+
                                    |
                    +---------------+---------------+
                    |                               |
          [Blocked at Source]              [Masked and Farbled]
          * WebRTC IP discovery            * HTML5 Canvas readout
          * Third-party tracking cookies   * WebGL vendor / renderer
          * Known telemetry endpoints      * Hardware concurrency / RAM
          * URL click identifiers          * System font enumeration
                    |                               |
                    +---------------+---------------+
                                    |
                        +-----------v-----------+
                        |  Hardened TLS Stack   |
                        |  TLS 1.2+ & AEAD only |
                        +-----------------------+
```

---

## 1. Blocked Vectors

### WebRTC IP Leaks
Standard WebRTC implementations leak private local network addresses (RFC 1918) and public IPv4/IPv6 addresses via ICE candidate gathering. TakeWeb neutralizes this vector:
* Peer connection candidates are filtered before exposure to web scripts.
* `navigator.mediaDevices.enumerateDevices` returns dummy device identifiers without exposing hardware model strings.

### Third-Party Cookies and Cross-Site State
* WebKit Intelligent Tracking Prevention (ITP) is enabled by default.
* Cookie jars and local storage are partitioned by top-level origin.
* Ephemeral sessions operate in isolated memory without writing cookies or cache files to persistent disk.

### Network Trackers and Telemetry
* Ad and tracker blocking operates at the native WebKit engine level via compiled `UserContentFilter` rules.
* Network requests matching known tracker domains and telemetry endpoints (such as `gen_204` or `client_204`) are intercepted before dispatch.
* Because filtering occurs inside the network process before DOM injection, client-side detection scripts find no injected extension elements, resulting in `Adblock: Not Detected` on tools such as BrowserLeaks.

### URL Query Stripping
Navigation URLs are automatically sanitized. Common tracking parameters (`utm_source`, `utm_medium`, `utm_campaign`, `utm_term`, `utm_content`, `fbclid`, `gclid`, `yclid`, `mc_eid`) are stripped before request initiation.

---

## 2. Masked Vectors

### Canvas Fingerprinting
Canvas fingerprinting scripts draw hidden graphics to measure variations in OS font rasterization, subpixel rendering, and GPU composition. TakeWeb protects canvas extraction:
* Methods `toDataURL`, `toBlob`, and `getImageData` apply deterministic per-domain noise.
* The noise generator uses a PRNG seeded with a session secret combined with the origin domain. The seed refreshes on every application launch, preventing long-term identifier retention.
* Microscopic probe requests (such as 1x1 test pixels) pass through unmodified. This neutralizes canary trap heuristics while ensuring full fingerprint surfaces receive protection.

### WebGL Hardware Masking
* Unmasked renderer and vendor parameters (`0x9245` and `0x9246`) report standardized identifiers (`Apple Inc.` and `Apple GPU`).
* WebGL `readPixels` buffers exceeding microscopic dimensions receive subtle pseudorandom noise.

### Hardware and Platform Spoofing
* `navigator.hardwareConcurrency` returns a fixed value of `8`.
* `navigator.deviceMemory` returns a fixed value of `8`.
* `navigator.maxTouchPoints` returns `0`.
* Navigator platform and user-agent strings are aligned to macOS Safari to blend into standard consumer browser populations.
* Date and timezone APIs enforce UTC alignment to avoid exposing geographic location.

### Feature Detection and Stealth
Browser fingerprinting suites inspect native function integrity via `Function.prototype.toString`:
* All modified methods preserve the native function string representation (`function name() { [native code] }`).
* Function wrappers are constructed without a `.prototype` property and throw errors if called with `new`, matching native browser builtins.
* Canvas WebP exports (`toDataURL('image/webp')` and `toBlob`) provide valid base64 fallbacks to prevent platform-specific feature detection discrepancies.

---

## 3. Cryptographic Transport Security

WebKitGTK and GIO networking operations enforce strict cryptographic limits via GnuTLS priority rules:

```
NORMAL:-VERS-ALL:+VERS-TLS1.3:+VERS-TLS1.2:-CIPHER-ALL:+AES-256-GCM:+AES-128-GCM:+CHACHA20-POLY1305:-KX-ALL:+ECDHE-RSA:+ECDHE-ECDSA:-MAC-ALL:+AEAD
```

* **Permitted Protocols**: TLS 1.2 and TLS 1.3 only.
* **Prohibited Protocols**: SSL 3.0, TLS 1.0, and TLS 1.1 are completely disabled.
* **Cipher Suites**: Restricted to AEAD ciphers (AES-256-GCM, AES-128-GCM, and CHACHA20-POLY1305).
* **Key Exchange**: Ephemeral Diffie-Hellman only (ECDHE-RSA and ECDHE-ECDSA) ensuring Perfect Forward Secrecy.
* **Prohibited Ciphers**: Legacy CBC ciphers, RC4, 3DES, SHA-1 certificates, and static RSA key exchanges without forward secrecy are rejected at the handshake stage.

---

## 4. Empirical Verification and Test Results

The effectiveness of TakeWeb privacy controls has been validated against public testing suites: EFF Cover Your Tracks and the BrowserLeaks audit framework.

### EFF Cover Your Tracks

Testing conducted on the Electronic Frontier Foundation (EFF) [Cover Your Tracks](https://coveryourtracks.eff.org) suite confirmed full mitigation across primary tracking categories:

* **Tracking Ads**: Blocked.
* **Invisible Trackers**: Blocked.
* **Fingerprint Protection**: Randomized fingerprint verified. The browser presents a distinct signature on each run, preventing cross-session tracking.

<p align="center">
  <img src="assets/screenshots/privacy_test.png" width="800" alt="EFF Cover Your Tracks test result">
</p>

### BrowserLeaks Comprehensive Audit

Direct testing against the [BrowserLeaks](https://browserleaks.com) suite demonstrates the real-world operation of each defense layer:

| Audit Module | Observed Result | Technical Assessment |
| :--- | :--- | :--- |
| **WebRTC Leak** | `RTCPeerConnection: False`, `RTCDataChannel: False`. Status: `No Leak`. Local IP: `-`, Public IP: `-`. Media Devices: generic fallback (`n/a`). | Complete closure of P2P IP leakage channels. Private LAN and public egress addresses are never exposed to JavaScript. |
| **Canvas Fingerprint (Session 1)** | Signature: `06D1546CBE6CE2BA5AE0C7EE53D9CFAE` | Dynamic canvas noise active. Signature generated from domain seed and ephemeral session salt. |
| **Canvas Fingerprint (Session 2, Post-Restart)** | Signature: `DE824B17EE20DA2D340B3116456F370` | Uncorrelated signature across application lifecycles. Trackers cannot correlate sessions across browser restarts. |
| **WebGL Hardware Masking** | Vendor: `Apple Inc.`, Renderer: `Apple GPU`. Unmasked Vendor: `Apple Inc.`, Unmasked Renderer: `Apple GPU`. | Host graphics hardware (such as NVIDIA GeForce RTX 4060) is entirely hidden. The device presents as standard Apple hardware. |
| **Font Enumeration** | 12 fonts and 7 unique metrics detected. | Enforced font shield limits script visibility from 100+ native Linux packages to a uniform web-safe set. |
| **Geolocation API** | Origin permissions: `denied`. Global permissions: `denied`. | Location requests are intercepted and require explicit confirmation through a native GTK4 dialog. |
| **Content Filters & Proxy** | Proxy: `not detected`. Tor IP: `not detected`. Adblock: `not detected`. Canvas Protection: `not detected`. | Native WebKit content filtering operates without DOM injection artifacts. Stealth wrappers hide canvas protection canary traps. |
| **Feature Detection** | `Canvas.toDataURL image/webp`: `true`. Features count: `322/322`. Signature: `6283BD...`. | Valid WebP fallback resolves Linux WebKitGTK platform variance without exposing synthetic environments. |
| **TLS Client Test** | TLS 1.0: `Disabled`. TLS 1.1: `Disabled`. Permitted ciphers: AEAD (`AES-GCM`, `CHACHA20`). | Legacy protocols, CBC ciphers, and SHA-1 signatures are completely blocked at the socket layer. Network fingerprint matches modern Safari. |
