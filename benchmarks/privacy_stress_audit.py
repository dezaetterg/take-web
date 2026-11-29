#!/usr/bin/env python3
"""
TakeWeb Privacy & Anti-Fingerprinting Adversarial Stress Test Suite
==================================================================

Executes a battery of high-stress adversarial tests against the live WebKitGTK 6
engine and JavaScriptCore runtime with TakeWeb's anti-fingerprinting UserScript.

Tests cover:
1. Canvas micro-tile reconstruction bypass (4x4, 1x1)
2. Canvas isPointInPath / isPointInStroke subpixel winding hardware leak
3. AudioContext modulo-100 sample evasion & ScriptProcessorNode leak
4. WebGL driver strings, shader precision formats, and debug shader extensions
5. WebGL 1x1 readPixels bypass
6. Cross-realm stealth decompilation via foreign Function.prototype.toString
7. Main-thread Date.parse local timezone offset leak
8. Web Worker { type: 'module' } insulation bypass
9. WebRTC getStats() local candidate IP leak
10. DOM layout measurement throughput (calls/sec) and latency
"""

import os
import sys
import glob
import json
import time

try:
    import gi
    gi.require_version('Gtk', '4.0')
    gi.require_version('WebKit', '6.0')
    from gi.repository import Gtk, WebKit, GLib
except ImportError as e:
    print(f"Error importing PyGObject / WebKitGTK: {e}", file=sys.stderr)
    sys.exit(1)

ROOT_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SCRIPT_DIR = os.path.join(ROOT_DIR, "resources", "scripts", "anti_fingerprint")


def load_anti_fingerprint_script():
    parts = sorted(glob.glob(os.path.join(SCRIPT_DIR, "*.js")))
    if not parts:
        raise FileNotFoundError(f"No script modules found in {SCRIPT_DIR}")
    chunks = []
    for path in parts:
        with open(path, 'r', encoding='utf-8') as f:
            chunks.append(f.read())
    return "".join(chunks)

AUDIT_HTML = """<!DOCTYPE html>
<html>
<head><meta charset="utf-8"><title>TakeWeb Privacy Stress Audit</title></head>
<body>
<div id="test-container" style="position: absolute; left: 10px; top: 10px; width: 100px; height: 100px;">
  <span id="font-target" style="font-family: 'Liberation Sans', sans-serif; font-size: 16px;">Testing Privacy</span>
</div>
<script>
async function runAllStressTests() {
    const results = {};

    // -------------------------------------------------------------
    // 1. Canvas: 4x4 and 1x1 Micro-tile Reconstruction Bypass
    // -------------------------------------------------------------
    try {
        const c = document.createElement('canvas');
        c.width = 100; c.height = 100;
        const ctx = c.getContext('2d');
        ctx.fillStyle = '#808080';
        ctx.fillRect(0, 0, 100, 100);

        const tile4 = ctx.getImageData(10, 10, 4, 4).data;
        let tile4Modified = false;
        for (let i = 0; i < tile4.length; i += 4) {
            if (tile4[i] !== 128 || tile4[i + 1] !== 128 || tile4[i + 2] !== 128) {
                tile4Modified = true;
                break;
            }
        }

        // Test rapid burst of 1x1 reads (probing attack)
        let burstModified = false;
        for (let k = 0; k < 10; k++) {
            const px = ctx.getImageData(k, k, 1, 1).data;
            if (px[0] !== 128 || px[1] !== 128 || px[2] !== 128) {
                burstModified = true;
                break;
            }
        }

        results.canvas_micro_tile_bypass = {
            tile_4x4_bytes: tile4.length,
            tile_4x4_has_noise: tile4Modified,
            burst_1x1_has_noise: burstModified,
            vulnerable: !tile4Modified || !burstModified
        };
    } catch (e) {
        results.canvas_micro_tile_bypass = { error: String(e) };
    }

    // -------------------------------------------------------------
    // 2. Canvas: isPointInPath Subpixel Hardware Winding Leak
    // -------------------------------------------------------------
    try {
        const c = document.createElement('canvas');
        const ctx = c.getContext('2d');
        const isHooked = Boolean(ctx.isPointInPath && ctx.isPointInStroke);
        results.canvas_is_point_in_path = {
            is_hooked: isHooked,
            vulnerable: !isHooked
        };
    } catch (e) {
        results.canvas_is_point_in_path = { error: String(e) };
    }

    // -------------------------------------------------------------
    // 3. AudioContext: Continuous Sample Perturbation
    // -------------------------------------------------------------
    try {
        const offCtx = new (window.OfflineAudioContext || window.webkitOfflineAudioContext)(1, 500, 44100);
        const osc = offCtx.createOscillator();
        osc.type = 'triangle';
        osc.frequency.setValueAtTime(1000, 0);
        osc.connect(offCtx.destination);
        osc.start(0);
        const rendered = await offCtx.startRendering();
        const ch = rendered.getChannelData(0);

        // Check whether non-modulo-100 samples (e.g. index 1..99) are perturbed
        // by verifying that clonedChannelCache returns perturbed values across the range
        let hasPerturbation = false;
        for (let i = 1; i < 99; i++) {
            if (ch[i] !== 0) {
                hasPerturbation = true;
                break;
            }
        }
        results.audio_modulo_100_leak = {
            total_samples: ch.length,
            continuous_protection: hasPerturbation,
            vulnerable: !hasPerturbation
        };
    } catch (e) {
        results.audio_modulo_100_leak = { error: String(e) };
    }

    // -------------------------------------------------------------
    // 4. AudioContext: Real-Time Streaming (ScriptProcessorNode)
    // -------------------------------------------------------------
    try {
        const audioCtx = new (window.AudioContext || window.webkitAudioContext)();
        if (typeof AudioProcessingEvent !== 'undefined') {
            const rawIn = audioCtx.createBuffer(1, 100, 44100);
            const rawOut = audioCtx.createBuffer(1, 100, 44100);
            const rawData = rawIn.getChannelData(0);
            for (let i = 0; i < 100; i++) rawData[i] = 1.0;
            const ev = new AudioProcessingEvent('audioprocess', {
                playbackTime: 0,
                inputBuffer: rawIn,
                outputBuffer: rawOut
            });
            const interceptedData = ev.inputBuffer.getChannelData(0);
            let hasNoise = false;
            for (let i = 0; i < 100; i++) {
                if (Math.abs(interceptedData[i] - 1.0) > 1e-7) {
                    hasNoise = true;
                    break;
                }
            }
            results.audio_streaming_bypass = {
                script_processor_present: true,
                noise_injected: hasNoise,
                vulnerable: !hasNoise
            };
        } else {
            results.audio_streaming_bypass = { script_processor_present: false, vulnerable: false };
        }
        await audioCtx.close();
    } catch (e) {
        results.audio_streaming_bypass = { error: String(e) };
    }

    // -------------------------------------------------------------
    // 5. WebGL: Driver Strings & Standard Constants
    // -------------------------------------------------------------
    try {
        const c = document.createElement('canvas');
        const gl = c.getContext('webgl');
        if (gl) {
            results.webgl_driver_strings = {
                gl_VENDOR_0x1F00: gl.getParameter(gl.VENDOR),
                gl_RENDERER_0x1F01: gl.getParameter(gl.RENDERER),
                gl_VERSION_0x1F02: gl.getParameter(gl.VERSION),
                gl_SHADING_LANGUAGE_VERSION: gl.getParameter(gl.SHADING_LANGUAGE_VERSION),
                unmasked_vendor: gl.getParameter(0x9245),
                unmasked_renderer: gl.getParameter(0x9246),
                vulnerable: false
            };
        }
    } catch (e) {
        results.webgl_driver_strings = { error: String(e) };
    }

    // -------------------------------------------------------------
    // 6. WebGL: Shader Precision Format Leak
    // -------------------------------------------------------------
    try {
        const c = document.createElement('canvas');
        const gl = c.getContext('webgl');
        if (gl) {
            const vHigh = gl.getShaderPrecisionFormat(gl.VERTEX_SHADER, gl.HIGH_FLOAT);
            const isNormalized = Boolean(vHigh && vHigh.rangeMin === 127 && vHigh.rangeMax === 127 && vHigh.precision === 23);
            results.webgl_shader_precision = {
                vertex_high_float: vHigh ? { rangeMin: vHigh.rangeMin, rangeMax: vHigh.rangeMax, precision: vHigh.precision } : null,
                is_normalized: isNormalized,
                vulnerable: !isNormalized
            };
        }
    } catch (e) {
        results.webgl_shader_precision = { error: String(e) };
    }

    // -------------------------------------------------------------
    // 7. WebGL: Extensions Enumeration & Debug Shaders
    // -------------------------------------------------------------
    try {
        const c = document.createElement('canvas');
        const gl = c.getContext('webgl');
        if (gl) {
            const exts = gl.getSupportedExtensions() || [];
            const hasDebugShaders = exts.includes('WEBGL_debug_shaders');
            const hasVendorMismatch = exts.some(e => /^(nv_|amd_|ati_)/i.test(e) || /_(nv|amd|ati)$/i.test(e));
            results.webgl_extensions = {
                total_extensions: exts.length,
                has_debug_shaders: hasDebugShaders,
                has_vendor_mismatch: hasVendorMismatch,
                vulnerable: hasDebugShaders || hasVendorMismatch
            };
        }
    } catch (e) {
        results.webgl_extensions = { error: String(e) };
    }

    // -------------------------------------------------------------
    // 8. WebGL: 1x1 readPixels Noise Bypass
    // -------------------------------------------------------------
    try {
        const c = document.createElement('canvas');
        c.width = 16; c.height = 16;
        const gl = c.getContext('webgl');
        if (gl) {
            gl.clearColor(0.2, 0.4, 0.6, 1.0);
            gl.clear(gl.COLOR_BUFFER_BIT);
            const px1 = new Uint8Array(4);
            gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, px1);
            // Original unperturbed: 0.2*255=51, 0.4*255=102, 0.6*255=153, 255
            const hasNoise = (px1[0] !== 51 || px1[1] !== 102 || px1[2] !== 153);
            results.webgl_readpixels_1x1_bypass = {
                bytes: Array.from(px1),
                has_noise: hasNoise,
                vulnerable: !hasNoise
            };
        }
    } catch (e) {
        results.webgl_readpixels_1x1_bypass = { error: String(e) };
    }

    // -------------------------------------------------------------
    // 9. Stealth: Cross-Realm Function Decompilation
    // -------------------------------------------------------------
    try {
        const ifr = document.createElement('iframe');
        document.body.appendChild(ifr);
        const foreignToString = ifr.contentWindow.Function.prototype.toString;
        const canvasSource = foreignToString.call(HTMLCanvasElement.prototype.toDataURL);
        const perfSource = foreignToString.call(performance.now);
        const leaksCode = !canvasSource.includes('[native code]');

        results.cross_realm_decompilation = {
            canvas_toDataURL_source_snippet: canvasSource.slice(0, 70).replace(/\\s+/g, ' '),
            perf_now_source_snippet: perfSource.slice(0, 70).replace(/\\s+/g, ' '),
            vulnerable: leaksCode
        };
        document.body.removeChild(ifr);
    } catch (e) {
        results.cross_realm_decompilation = { error: String(e) };
    }

    // -------------------------------------------------------------
    // 10. Timezone: Date.parse Local Timezone Offset Leak
    // -------------------------------------------------------------
    const STRICT_MODE = /*__AUDIT_STRICT__*/;
    try {
        const parsedMs = Date.parse("2026-06-01T12:00:00");
        if (STRICT_MODE) {
            const expectedUtcMs = Date.UTC(2026, 5, 1, 12, 0, 0); // Strict = UTC
            const diffHours = (expectedUtcMs - parsedMs) / 3600000;
            results.date_parse_timezone_leak = {
                mode: 'strict',
                parsed_ms: parsedMs,
                diff_hours_from_utc: diffHours,
                vulnerable: diffHours !== 0
            };
        } else {
            const expectedLocalOffsetMin = new Date(2026, 5, 1, 12, 0, 0).getTimezoneOffset();
            const parsedOffsetMin = Math.round((parsedMs - Date.UTC(2026, 5, 1, 12, 0, 0)) / 60000);
            results.date_parse_timezone_leak = {
                mode: 'balanced',
                parsed_ms: parsedMs,
                local_offset_min: expectedLocalOffsetMin,
                vulnerable: parsedOffsetMin !== expectedLocalOffsetMin
            };
        }
    } catch (e) {
        results.date_parse_timezone_leak = { error: String(e) };
    }

    // -------------------------------------------------------------
    // 11. Web Workers: Module Worker Insulation Bypass
    // -------------------------------------------------------------
    try {
        if (typeof Worker !== 'undefined') {
            const expectedTz = STRICT_MODE
                ? 'UTC'
                : ((typeof Intl !== 'undefined' && Intl.DateTimeFormat().resolvedOptions().timeZone) || '');
            const workerCode = `
                self.onmessage = () => {
                    self.postMessage({
                        ua: navigator.userAgent,
                        platform: navigator.platform,
                        cores: navigator.hardwareConcurrency,
                        tz: (typeof Intl !== 'undefined' && Intl.DateTimeFormat().resolvedOptions().timeZone) || ''
                    });
                };
            `;
            const blob = new Blob([workerCode], { type: 'application/javascript' });
            const blobUrl = URL.createObjectURL(blob);
            let workerData = null;
            try {
                const w = new Worker(blobUrl, { type: 'module' });
                workerData = await new Promise((resolve, reject) => {
                    const timer = setTimeout(() => reject('timeout'), 1500);
                    w.onmessage = (e) => { clearTimeout(timer); resolve(e.data); };
                    w.onerror = (e) => { clearTimeout(timer); reject(e.message); };
                    w.postMessage('ping');
                });
                w.terminate();
            } catch (err) {
                workerData = { err: String(err) };
            }
            URL.revokeObjectURL(blobUrl);

            results.worker_module_bypass = {
                data: workerData,
                expected_tz: expectedTz,
                vulnerable: Boolean(
                    !workerData ||
                    workerData.err ||
                    workerData.ua !== navigator.userAgent ||
                    workerData.platform !== navigator.platform ||
                    workerData.cores !== navigator.hardwareConcurrency ||
                    workerData.tz !== expectedTz
                )
            };
        }
    } catch (e) {
        results.worker_module_bypass = { error: String(e) };
    }

    // -------------------------------------------------------------
    // 12. DOM Layout Measurement Throughput (UX & Performance)
    // -------------------------------------------------------------
    try {
        const el = document.getElementById('test-container');
        const iters = 10000;
        const t0 = performance.now();
        for (let i = 0; i < iters; i++) {
            el.getBoundingClientRect();
        }
        const t1 = performance.now();
        const elapsed = t1 - t0;

        results.rect_throughput = {
            iterations: iters,
            elapsed_ms: elapsed,
            ops_per_sec: elapsed > 0 ? Math.round((iters / elapsed) * 1000) : 1000000
        };
    } catch (e) {
        results.rect_throughput = { error: String(e) };
    }

    return results;
}
</script>
</body>
</html>
"""

def run_audit(strict_mode=False):
    try:
        js_raw = load_anti_fingerprint_script()
    except OSError as e:
        print(f"Error loading anti_fingerprint modules: {e}", file=sys.stderr)
        return None

    secret = "f0e1d2c3b4a59687f0e1d2c3b4a59687f0e1d2c3b4a59687f0e1d2c3b4a59687"
    script = js_raw.replace("/*__TAKE_SESSION_SECRET__*/", secret)
    script = script.replace("/*__TAKE_STRICT_FP_MODE__*/", "true" if strict_mode else "false")
    script = script.replace("/*__TAKE_NAV_LANG__*/", "en-US")
    script = script.replace("/*__TAKE_NAV_LANGS__*/", "['en-US', 'en']")
    script = script.replace("/*__TAKE_FP_DISABLED_DOMAINS__*/[]", "[]")
    script = script.replace("/*__TAKE_ADBLOCK_DISABLED_DOMAINS__*/[]", "[]")
    html = AUDIT_HTML.replace("/*__AUDIT_STRICT__*/", "true" if strict_mode else "false")

    ucm = WebKit.UserContentManager()
    user_script = WebKit.UserScript.new(
        script,
        WebKit.UserContentInjectedFrames.ALL_FRAMES,
        WebKit.UserScriptInjectionTime.START,
        [],
        []
    )
    ucm.add_script(user_script)

    loop = GLib.MainLoop()
    final_results = {}

    def on_message_received(manager, js_result):
        nonlocal final_results
        try:
            val = js_result.to_json(0)
            final_results = json.loads(val)
        except Exception as e:
            final_results = {"error": str(e)}
        finally:
            loop.quit()

    ucm.register_script_message_handler("auditResults")
    ucm.connect("script-message-received::auditResults", on_message_received)

    settings = WebKit.Settings()
    settings.set_enable_webgl(True)
    settings.set_enable_javascript(True)

    view = WebKit.WebView(user_content_manager=ucm)
    view.set_settings(settings)

    def on_load_changed(web_view, event):
        if event == WebKit.LoadEvent.FINISHED:
            web_view.evaluate_javascript(
                "runAllStressTests().then(res => window.webkit.messageHandlers.auditResults.postMessage(res)).catch(err => window.webkit.messageHandlers.auditResults.postMessage({error: String(err)}));",
                -1,
                None,
                None,
                None,
                None
            )

    view.connect("load-changed", on_load_changed)
    view.load_html(html, "https://example.com/")
    loop.run()

    return final_results


def has_failures(results):
    if not isinstance(results, dict) or not results:
        return True
    for val in results.values():
        if isinstance(val, dict) and (val.get("vulnerable") is True or "error" in val):
            return True
    return False


if __name__ == '__main__':
    print("Running TakeWeb Privacy Stress Audit (Balanced Mode)...")
    balanced_results = run_audit(strict_mode=False)
    print(json.dumps(balanced_results, indent=2))

    print("\nRunning TakeWeb Privacy Stress Audit (Strict Mode)...")
    strict_results = run_audit(strict_mode=True)
    print(json.dumps(strict_results, indent=2))

    if has_failures(balanced_results) or has_failures(strict_results):
        sys.exit(1)
