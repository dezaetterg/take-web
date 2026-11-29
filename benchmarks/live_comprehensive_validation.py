#!/usr/bin/env python3
"""Comprehensive Live Compatibility and Privacy Audit for TakeWeb.

Tests:
1. WebGL 3D Graphics pipeline & shader compilation integrity.
2. Canvas 2D rendering, font layout, and isolated eyedropper preservation.
3. Web Audio API synthesis, analyser FFT, and real-time playback safety.
4. Web Worker & Module Worker message exchange and isolated stealth.
5. DOM timing monotonic jitter and cross-realm iframe protection.
6. Live website load test on 4 real external web properties.
"""

import glob
import os
import sys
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
        raise FileNotFoundError(f"No anti-fingerprint modules found in {SCRIPT_DIR}")
    chunks = []
    for part in parts:
        with open(part, "r", encoding="utf-8") as f:
            chunks.append(f.read())
    return "".join(chunks)

COMPREHENSIVE_HTML = """<!DOCTYPE html>
<html>
<head><meta charset="utf-8"><title>TakeWeb Comprehensive Compatibility Testbed</title></head>
<body>
<div id="test-root">
  <canvas id="cv2d" width="128" height="128"></canvas>
  <canvas id="cv3d" width="128" height="128"></canvas>
</div>
<script>
async function runAllTests() {
    const report = {
        webgl_3d: {},
        canvas_2d: {},
        web_audio: {},
        workers: {},
        stealth_native: {},
        timer: {}
    };

    // -------------------------------------------------------------
    // 1. WebGL 3D Pipeline & Draw Call Integrity
    // -------------------------------------------------------------
    try {
        const c = document.getElementById('cv3d');
        const gl = c.getContext('webgl');
        if (!gl) {
            report.webgl_3d = { error: 'No WebGL context' };
        } else {
            const vsSource = `
                attribute vec2 position;
                void main() {
                    gl_Position = vec4(position, 0.0, 1.0);
                }
            `;
            const fsSource = `
                precision mediump float;
                void main() {
                    gl_FragColor = vec4(0.2, 0.7, 0.4, 1.0);
                }
            `;
            const vs = gl.createShader(gl.VERTEX_SHADER);
            gl.shaderSource(vs, vsSource);
            gl.compileShader(vs);
            const vsOk = gl.getShaderParameter(vs, gl.COMPILE_STATUS);

            const fs = gl.createShader(gl.FRAGMENT_SHADER);
            gl.shaderSource(fs, fsSource);
            gl.compileShader(fs);
            const fsOk = gl.getShaderParameter(fs, gl.COMPILE_STATUS);

            const prog = gl.createProgram();
            gl.attachShader(prog, vs);
            gl.attachShader(prog, fs);
            gl.linkProgram(prog);
            const linkOk = gl.getProgramParameter(prog, gl.LINK_STATUS);
            gl.useProgram(prog);

            const buf = gl.createBuffer();
            gl.bindBuffer(gl.ARRAY_BUFFER, buf);
            const vertices = new Float32Array([-1, -1, 1, -1, -1, 1, -1, 1, 1, -1, 1, 1]);
            gl.bufferData(gl.ARRAY_BUFFER, vertices, gl.STATIC_DRAW);

            const posLoc = gl.getAttribLocation(prog, 'position');
            gl.enableVertexAttribArray(posLoc);
            gl.vertexAttribPointer(posLoc, 2, gl.FLOAT, false, 0, 0);

            gl.clearColor(0.0, 0.0, 0.0, 1.0);
            gl.clear(gl.COLOR_BUFFER_BIT);
            gl.drawArrays(gl.TRIANGLES, 0, 6);

            const err = gl.getError();
            const pix = new Uint8Array(4);
            gl.readPixels(64, 64, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pix);

            report.webgl_3d = {
                vs_compiled: vsOk,
                fs_compiled: fsOk,
                linked: linkOk,
                gl_error: err === gl.NO_ERROR ? 'NO_ERROR' : err,
                drawn_pixel: Array.from(pix),
                passed: vsOk && fsOk && linkOk && err === gl.NO_ERROR && pix[3] === 255
            };
        }
    } catch (e) {
        report.webgl_3d = { error: String(e), passed: false };
    }

    // -------------------------------------------------------------
    // 2. Canvas 2D: Render, Eyedropper Click & Subpixel Testing
    // -------------------------------------------------------------
    try {
        const c2 = document.getElementById('cv2d');
        const ctx = c2.getContext('2d');
        ctx.fillStyle = '#ff5722';
        ctx.fillRect(0, 0, 128, 128);
        ctx.font = '14px sans-serif';
        ctx.fillStyle = '#ffffff';
        ctx.fillText('TakeWeb', 10, 30);

        // Test 1: Isolated eyedropper click (1x1 read on separate canvas)
        const eyeCanvas = document.createElement('canvas');
        eyeCanvas.width = 10; eyeCanvas.height = 10;
        const eyeCtx = eyeCanvas.getContext('2d');
        eyeCtx.fillStyle = '#123456';
        eyeCtx.fillRect(0, 0, 10, 10);
        const eyePix = eyeCtx.getImageData(5, 5, 1, 1).data;
        const eyedropperClean = (eyePix[0] === 0x12 && eyePix[1] === 0x34 && eyePix[2] === 0x56 && eyePix[3] === 255);

        // Test 2: Subpixel winding shift
        ctx.beginPath();
        ctx.rect(10, 10, 50, 50);
        const inPathNominal = ctx.isPointInPath(25, 25);

        report.canvas_2d = {
            eyedropper_preserved: eyedropperClean,
            is_point_in_path_works: inPathNominal,
            passed: eyedropperClean && inPathNominal
        };
    } catch (e) {
        report.canvas_2d = { error: String(e), passed: false };
    }

    // -------------------------------------------------------------
    // 3. Web Audio: Active Synthesis & Analyser Fidelity
    // -------------------------------------------------------------
    try {
        const actx = new (window.AudioContext || window.webkitAudioContext)();
        const osc = actx.createOscillator();
        const gain = actx.createGain();
        const analyser = actx.createAnalyser();

        osc.type = 'sine';
        osc.frequency.setValueAtTime(440, actx.currentTime);
        gain.gain.setValueAtTime(0.2, actx.currentTime);

        osc.connect(gain);
        gain.connect(analyser);
        analyser.connect(actx.destination);

        osc.start();
        await new Promise(r => setTimeout(r, 60));

        const freqData = new Float32Array(analyser.frequencyBinCount);
        analyser.getFloatFrequencyData(freqData);

        let maxVal = -Infinity;
        let peakIdx = 0;
        for (let i = 0; i < freqData.length; i++) {
            if (freqData[i] > maxVal) {
                maxVal = freqData[i];
                peakIdx = i;
            }
        }
        osc.stop();
        await actx.close();

        report.web_audio = {
            synthesized: true,
            peak_db: maxVal,
            peak_bin: peakIdx,
            non_empty_fft: maxVal > -120,
            passed: maxVal > -120
        };
    } catch (e) {
        report.web_audio = { error: String(e), passed: false };
    }

    // -------------------------------------------------------------
    // 4. Workers: Standard & Module Message Handshake
    // -------------------------------------------------------------
    try {
        // Module Worker
        const modCode = `
            self.onmessage = function(e) {
                const tz = Intl.DateTimeFormat().resolvedOptions().timeZone;
                const cores = navigator.hardwareConcurrency;
                const plat = navigator.platform;
                self.postMessage({ echo: e.data, tz: tz, cores: cores, plat: plat });
            };
        `;
        const modBlob = new Blob([modCode], { type: 'application/javascript' });
        const modWorker = new Worker(URL.createObjectURL(modBlob), { type: 'module' });

        const modPromise = new Promise((resolve, reject) => {
            const timeout = setTimeout(() => reject('Module worker timeout'), 2000);
            modWorker.onmessage = (e) => {
                clearTimeout(timeout);
                modWorker.terminate();
                resolve(e.data);
            };
            modWorker.onerror = (e) => {
                clearTimeout(timeout);
                modWorker.terminate();
                reject(e.message);
            };
        });
        modWorker.postMessage('ping');
        const modResult = await modPromise;

        const expectedTz = Intl.DateTimeFormat().resolvedOptions().timeZone;
        report.workers = {
            module_worker_echo: modResult.echo === 'ping',
            worker_cores: modResult.cores,
            main_cores: navigator.hardwareConcurrency,
            tz: modResult.tz,
            platform: modResult.plat,
            passed: modResult.echo === 'ping' && modResult.cores === navigator.hardwareConcurrency && modResult.tz === expectedTz
        };
    } catch (e) {
        report.workers = { error: String(e), passed: false };
    }

    // -------------------------------------------------------------
    // 5. Stealth & Cross-Realm Verification
    // -------------------------------------------------------------
    try {
        const iframe = document.createElement('iframe');
        iframe.style.display = 'none';
        document.body.appendChild(iframe);
        const ifrWin = iframe.contentWindow;

        const dateParseToString = ifrWin.Function.prototype.toString.call(ifrWin.Date.parse);
        const cores = ifrWin.navigator.hardwareConcurrency;
        const tz = ifrWin.Intl.DateTimeFormat().resolvedOptions().timeZone;

        document.body.removeChild(iframe);

        const expectedTz = Intl.DateTimeFormat().resolvedOptions().timeZone;
        report.stealth_native = {
            iframe_date_parse_native: dateParseToString.includes('[native code]'),
            iframe_cores: cores,
            main_cores: navigator.hardwareConcurrency,
            iframe_tz: tz,
            passed: dateParseToString.includes('[native code]') && cores === navigator.hardwareConcurrency && tz === expectedTz
        };
    } catch (e) {
        report.stealth_native = { error: String(e), passed: false };
    }

    // -------------------------------------------------------------
    // 6. Monotonic High-Res Timer
    // -------------------------------------------------------------
    try {
        const t1 = performance.now();
        await new Promise(r => setTimeout(r, 20));
        const t2 = performance.now();
        report.timer = {
            monotonic: t2 > t1,
            delta_ms: Math.round((t2 - t1) * 100) / 100,
            passed: t2 > t1 && (t2 - t1) >= 15
        };
    } catch (e) {
        report.timer = { error: String(e), passed: false };
    }

    return report;
}
</script>
</body>
</html>
"""

def build_user_script():
    js_raw = load_anti_fingerprint_script()

    secret = "a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2"
    script = js_raw.replace("/*__TAKE_SESSION_SECRET__*/", secret)
    script = script.replace("/*__TAKE_STRICT_FP_MODE__*/", "false")
    script = script.replace("/*__TAKE_NAV_LANG__*/", "en-US")
    script = script.replace("/*__TAKE_NAV_LANGS__*/", "['en-US', 'en']")
    script = script.replace("/*__TAKE_FP_DISABLED_DOMAINS__*/[]", "[]")
    script = script.replace("/*__TAKE_ADBLOCK_DISABLED_DOMAINS__*/[]", "[]")
    return script

def run_synthetic_suite():
    print("=== [1/2] Running Synthetic Compatibility & Stealth Test Suite ===")
    script = build_user_script()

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
    output = {}

    def on_msg(manager, js_result):
        nonlocal output
        try:
            val = js_result.to_json(0)
            output = json.loads(val)
        except Exception as e:
            output = {"error": str(e)}
        finally:
            loop.quit()

    ucm.register_script_message_handler("compatResults")
    ucm.connect("script-message-received::compatResults", on_msg)

    settings = WebKit.Settings()
    settings.set_enable_webgl(True)
    settings.set_enable_javascript(True)

    view = WebKit.WebView(user_content_manager=ucm)
    view.set_settings(settings)

    def on_load(web_view, event):
        if event == WebKit.LoadEvent.FINISHED:
            web_view.evaluate_javascript(
                "runAllTests().then(res => window.webkit.messageHandlers.compatResults.postMessage(res)).catch(e => window.webkit.messageHandlers.compatResults.postMessage({error: String(e)}));",
                -1, None, None, None, None
            )

    view.connect("load-changed", on_load)
    view.load_html(COMPREHENSIVE_HTML, "https://example.com/")
    loop.run()

    return output

def run_live_site_tests():
    print("\n=== [2/2] Running Live Real-World Website Load Tests ===")
    script = build_user_script()

    sites = [
        {"name": "DuckDuckGo", "url": "https://duckduckgo.com"},
        {"name": "Wikipedia Linux", "url": "https://en.wikipedia.org/wiki/Linux"},
        {"name": "HackerNews", "url": "https://news.ycombinator.com"},
        {"name": "HttpBin Headers", "url": "https://httpbin.org/headers"}
    ]

    results = []

    for site in sites:
        print(f"-> Loading {site['name']} ({site['url']})...")
        ucm = WebKit.UserContentManager()
        user_script = WebKit.UserScript.new(
            script,
            WebKit.UserContentInjectedFrames.ALL_FRAMES,
            WebKit.UserScriptInjectionTime.START,
            [],
            []
        )
        ucm.add_script(user_script)

        settings = WebKit.Settings()
        settings.set_enable_webgl(True)
        settings.set_enable_javascript(True)
        settings.set_user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15")

        view = WebKit.WebView(user_content_manager=ucm)
        view.set_settings(settings)

        loop = GLib.MainLoop()
        site_res = {
            "name": site["name"],
            "url": site["url"],
            "status": "pending",
            "title": "",
            "errors": [],
            "js_eval": {}
        }

        start_time = time.time()
        timeout_id = None

        def on_timeout():
            site_res["status"] = "timeout"
            loop.quit()
            return False

        timeout_id = GLib.timeout_add_seconds(12, on_timeout)

        def on_eval_finished(web_view, res):
            try:
                js_val = web_view.evaluate_javascript_finish(res)
                site_res["js_eval"] = json.loads(js_val.to_string())
            except Exception as e:
                site_res["js_eval"] = {"error": str(e)}
            finally:
                if timeout_id:
                    GLib.source_remove(timeout_id)
                loop.quit()

        def on_load_changed(web_view, event):
            if event == WebKit.LoadEvent.FINISHED:
                site_res["status"] = "success"
                site_res["title"] = web_view.get_title() or ""
                # Evaluate DOM and privacy environment on live site
                web_view.evaluate_javascript(
                    """
                    (() => {
                        return JSON.stringify({
                            ready: document.readyState,
                            tz: Intl.DateTimeFormat().resolvedOptions().timeZone,
                            cores: navigator.hardwareConcurrency,
                            platform: navigator.platform,
                            date_parse_iso: Date.parse("2026-06-01T12:00:00") === 1780329600000,
                            has_canvas: typeof CanvasRenderingContext2D !== 'undefined'
                        });
                    })()
                    """,
                    -1, None, None, None, on_eval_finished
                )

        view.connect("load-changed", on_load_changed)
        view.load_uri(site["url"])
        loop.run()

        elapsed = round(time.time() - start_time, 2)
        site_res["elapsed_s"] = elapsed
        print(f"   Done in {elapsed}s: status={site_res['status']}, title='{site_res['title'][:35]}'")
        results.append(site_res)

    return results

if __name__ == '__main__':
    synthetic_results = run_synthetic_suite()
    print("\n--- Synthetic Results ---")
    print(json.dumps(synthetic_results, indent=2))

    live_results = run_live_site_tests()
    print("\n--- Live Site Results ---")
    print(json.dumps(live_results, indent=2))
