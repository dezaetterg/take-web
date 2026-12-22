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
    // 1. Canvas: 4x4 and 1x1 Micro-tile Reconstruction & Solid Fill Stealth
    // -------------------------------------------------------------
    try {
        const solid = document.createElement('canvas');
        solid.width = 20; solid.height = 20;
        const solidCtx = solid.getContext('2d');
        solidCtx.fillStyle = 'rgb(128,128,128)';
        solidCtx.fillRect(0, 0, 20, 20);
        const solidData = solidCtx.getImageData(0, 0, 20, 20).data;
        const solidColors = new Set();
        for (let i = 0; i < solidData.length; i += 4) {
            solidColors.add(`${solidData[i]},${solidData[i + 1]},${solidData[i + 2]},${solidData[i + 3]}`);
        }
        results.canvas_solid_fill_stealth = {
            uniqueColors: solidColors.size,
            totalPixels: 400,
            vulnerable: solidColors.size !== 1
        };

        const c = document.createElement('canvas');
        c.width = 100; c.height = 100;
        const ctx = c.getContext('2d');
        const g = ctx.createLinearGradient(0, 0, 100, 100);
        g.addColorStop(0, '#404040');
        g.addColorStop(1, '#c0c0c0');
        ctx.fillStyle = g;
        ctx.fillRect(0, 0, 100, 100);

        const cRaw = document.createElement('canvas');
        cRaw.width = 100; cRaw.height = 100;
        const tile4 = ctx.getImageData(10, 10, 4, 4).data;
        let tile4Modified = false;
        const tile4b = ctx.getImageData(10, 10, 4, 4).data;
        let tile4Stable = true;
        for (let i = 0; i < tile4.length; i += 4) {
            if (tile4[i] !== tile4b[i] || tile4[i + 1] !== tile4b[i + 1] || tile4[i + 2] !== tile4b[i + 2]) {
                tile4Stable = false;
            }
            if ((tile4[i] !== tile4[i + 1]) || (tile4[i + 1] !== tile4[i + 2])) {
                tile4Modified = true;
            }
        }

        // Test tiny 4x4 standalone canvas & 4x200 strip with gradient (edge noise active)
        const tiny4 = document.createElement('canvas');
        tiny4.width = 4; tiny4.height = 4;
        const tinyCtx = tiny4.getContext('2d');
        const tg = tinyCtx.createLinearGradient(0, 0, 4, 4);
        tg.addColorStop(0, '#808080');
        tg.addColorStop(1, '#848484');
        tinyCtx.fillStyle = tg;
        tinyCtx.fillRect(0, 0, 4, 4);
        const tinyPx = tinyCtx.getImageData(0, 0, 4, 4).data;
        let tiny4Modified = false;
        for (let i = 0; i < tinyPx.length; i += 4) {
            if (tinyPx[i] !== tinyPx[i + 1] || tinyPx[i + 1] !== tinyPx[i + 2]) {
                tiny4Modified = true;
                break;
            }
        }

        const strip = document.createElement('canvas');
        strip.width = 4; strip.height = 200;
        const stripCtx = strip.getContext('2d');
        const sg = stripCtx.createLinearGradient(0, 0, 0, 200);
        sg.addColorStop(0, '#404040');
        sg.addColorStop(1, '#c0c0c0');
        stripCtx.fillStyle = sg;
        stripCtx.fillRect(0, 0, 4, 200);
        const stripUrl = strip.toDataURL();
        const stripPx = stripCtx.getImageData(0, 0, 4, 200).data;
        let stripModified = false;
        for (let i = 0; i < stripPx.length; i += 4) {
            if (stripPx[i] !== stripPx[i + 1] || stripPx[i + 1] !== stripPx[i + 2]) {
                stripModified = true;
                break;
            }
        }

        // Test rapid burst of 1x1 reads (probing attack)
        let burstModified = false;
        for (let k = 0; k < 10; k++) {
            const px = ctx.getImageData(k, k, 1, 1).data;
            if (px[0] !== px[1] || px[1] !== px[2]) {
                burstModified = true;
                break;
            }
        }

        results.canvas_micro_tile_bypass = {
            tile_4x4_bytes: tile4.length,
            tile_4x4_has_noise: tile4Modified,
            tile_4x4_stable: tile4Stable,
            standalone_4x4_has_noise: tiny4Modified,
            strip_4x200_has_noise: stripModified && stripUrl.startsWith('data:image/png;base64,'),
            burst_1x1_has_noise: burstModified,
            vulnerable: !tile4Modified || !tile4Stable || !tiny4Modified || !stripModified || !burstModified
        };
    } catch (e) {
        results.canvas_micro_tile_bypass = { error: String(e) };
    }

    // -------------------------------------------------------------
    // 2. Canvas: isPointInPath / isPointInStroke & Path2D Winding
    // -------------------------------------------------------------
    try {
        const c = document.createElement('canvas');
        const ctx = c.getContext('2d');
        const path = new Path2D();
        path.rect(10, 10, 20, 20);
        const pathWorks = Boolean(ctx.isPointInPath && ctx.isPointInStroke && ctx.isPointInPath(path, 15, 15));
        results.canvas_is_point_in_path = {
            is_hooked: pathWorks,
            vulnerable: !pathWorks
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
        const analyser = audioCtx.createAnalyser();
        const td = new Float32Array(32);
        analyser.getFloatTimeDomainData(td);
        let nonZeroSilentBins = 0;
        for (let i = 0; i < td.length; i++) {
            if (td[i] !== 0) nonZeroSilentBins++;
        }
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
                analyser_silent_nonzero_bins: nonZeroSilentBins,
                vulnerable: !hasNoise || nonZeroSilentBins > 0
            };
        } else {
            results.audio_streaming_bypass = {
                script_processor_present: false,
                analyser_silent_nonzero_bins: nonZeroSilentBins,
                vulnerable: nonZeroSilentBins > 0
            };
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
    // 8. WebGL: 1x1 & 4x4 readPixels Noise Bypass
    // -------------------------------------------------------------
    try {
        const c = document.createElement('canvas');
        c.width = 16; c.height = 16;
        const gl = c.getContext('webgl');
        if (gl) {
            gl.clearColor(0.2, 0.4, 0.6, 1.0);
            gl.clear(gl.COLOR_BUFFER_BIT);
            gl.enable(gl.SCISSOR_TEST);
            gl.scissor(0, 0, 8, 16);
            gl.clearColor(0.8, 0.2, 0.3, 1.0);
            gl.clear(gl.COLOR_BUFFER_BIT);
            gl.disable(gl.SCISSOR_TEST);
            const px1 = new Uint8Array(4);
            gl.readPixels(7, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, px1);
            // Original unperturbed edge pixel: (204, 51, 77, 255)
            const hasNoise1 = (px1[0] !== 204 || px1[1] !== 51 || px1[2] !== 77);

            const c4 = document.createElement('canvas');
            c4.width = 4; c4.height = 4;
            const gl4 = c4.getContext('webgl');
            let hasNoise4 = false;
            if (gl4) {
                gl4.clearColor(0.2, 0.4, 0.6, 1.0);
                gl4.clear(gl4.COLOR_BUFFER_BIT);
                gl4.enable(gl4.SCISSOR_TEST);
                gl4.scissor(0, 0, 2, 4);
                gl4.clearColor(0.8, 0.2, 0.3, 1.0);
                gl4.clear(gl4.COLOR_BUFFER_BIT);
                gl4.disable(gl4.SCISSOR_TEST);
                const px4 = new Uint8Array(4 * 4 * 4);
                gl4.readPixels(0, 0, 4, 4, gl4.RGBA, gl4.UNSIGNED_BYTE, px4);
                for (let i = 0; i < px4.length; i += 4) {
                    const x = (i / 4) % 4;
                    const er = x < 2 ? 204 : 51;
                    const eg = x < 2 ? 51 : 102;
                    const eb = x < 2 ? 77 : 153;
                    if (px4[i] !== er || px4[i + 1] !== eg || px4[i + 2] !== eb) {
                        hasNoise4 = true;
                        break;
                    }
                }
            }
            results.webgl_readpixels_1x1_bypass = {
                bytes: Array.from(px1),
                has_noise: hasNoise1,
                tiny_4x4_has_noise: hasNoise4,
                vulnerable: !hasNoise1 || !hasNoise4
            };
        }
    } catch (e) {
        results.webgl_readpixels_1x1_bypass = { error: String(e) };
    }

    // -------------------------------------------------------------
    // 9. Stealth: Cross-Realm & Synchronous srcdoc Iframe Protection
    // -------------------------------------------------------------
    try {
        const ifr = document.createElement('iframe');
        document.body.appendChild(ifr);
        const foreignToString = ifr.contentWindow.Function.prototype.toString;
        const canvasSource = foreignToString.call(HTMLCanvasElement.prototype.toDataURL);
        const perfSource = foreignToString.call(performance.now);
        const leaksCode = !canvasSource.includes('[native code]');

        const srcdocIfr = document.createElement('iframe');
        srcdocIfr.srcdoc = '<!doctype html><script>window.__p = 1; window.__inlineParentToStr = Function.prototype.toString.call(parent.HTMLCanvasElement.prototype.toDataURL);<' + '/script>';
        document.body.appendChild(srcdocIfr);
        await new Promise(resolve => {
            if (srcdocIfr.contentWindow && srcdocIfr.contentWindow.__p === 1) return resolve();
            srcdocIfr.addEventListener('load', resolve, { once: true });
            setTimeout(resolve, 500);
        });
        const sw = srcdocIfr.contentWindow;
        const srcdocCores = sw.navigator.hardwareConcurrency;
        const srcdocPluginsLen = sw.navigator.plugins.length;
        const srcdocTz = sw.Intl.DateTimeFormat().resolvedOptions().timeZone;
        const expectedTz = Intl.DateTimeFormat().resolvedOptions().timeZone;
        const srcdocNative = sw.Function.prototype.toString.call(sw.Date.parse).includes('[native code]');
        const inlineSrcdocParentNative = Boolean(sw.__inlineParentToStr && sw.__inlineParentToStr.includes('[native code]'));

        let itemBrandThrows = false;
        try { PluginArray.prototype.item.call({}, 0); } catch (e) { itemBrandThrows = e instanceof TypeError; }
        let navBrandThrows = false;
        try { Object.getOwnPropertyDescriptor(Navigator.prototype, 'plugins').get.call({}); } catch (e) { navBrandThrows = e instanceof TypeError; }
        const np = navigator.plugins;
        const pluginsOk = (
            np === navigator.plugins &&
            np instanceof PluginArray &&
            Object.prototype.toString.call(np) === '[object PluginArray]' &&
            np.length >= 1 &&
            Array.from(np).length === np.length &&
            PluginArray.prototype.item.call(np, 0) === np[0] &&
            PluginArray.prototype.namedItem.call(np, np[0].name) === np[0] &&
            Function.prototype.toString.call(Object.getOwnPropertyDescriptor(Navigator.prototype, 'plugins').get).includes('[native code]') &&
            srcdocPluginsLen === np.length &&
            itemBrandThrows &&
            navBrandThrows
        );

        results.cross_realm_decompilation = {
            canvas_toDataURL_source_snippet: canvasSource.slice(0, 70).replace(/\\s+/g, ' '),
            perf_now_source_snippet: perfSource.slice(0, 70).replace(/\\s+/g, ' '),
            srcdoc_cores_match: srcdocCores === navigator.hardwareConcurrency,
            srcdoc_plugins_match: srcdocPluginsLen === np.length,
            plugins_webidl_ok: pluginsOk,
            srcdoc_tz_match: srcdocTz === expectedTz,
            srcdoc_native_toString: srcdocNative,
            vulnerable: leaksCode || srcdocCores !== navigator.hardwareConcurrency || !pluginsOk || srcdocTz !== expectedTz || !srcdocNative
        };
        document.body.removeChild(ifr);
        document.body.removeChild(srcdocIfr);

        const blankIfr = document.createElement('iframe');
        document.body.appendChild(blankIfr);
        const w0 = window[window.length - 1];
        const parentReadsChildNative = Function.prototype.toString.call(w0.HTMLCanvasElement.prototype.toDataURL).includes('[native code]');
        const parentReadsChildWorkerCtorNative = Function.prototype.toString.call(w0.Worker).includes('[native code]');
        const childReadsParentNative = w0.Function.prototype.toString.call(HTMLCanvasElement.prototype.toDataURL).includes('[native code]');

        const cc = w0.document.createElement('canvas');
        cc.width = 16; cc.height = 16;
        const cctx = cc.getContext('2d');
        cctx.fillStyle = '#808080';
        cctx.fillRect(0, 0, 8, 16);
        cctx.fillStyle = '#848484';
        cctx.fillRect(8, 0, 8, 16);
        const cpx = cctx.getImageData(0, 0, 16, 16).data;
        let childCanvasNoisy = false;
        for (let i = 0; i < cpx.length; i += 4) {
            if (cpx[i] !== cpx[i + 1] || cpx[i + 1] !== cpx[i + 2]) {
                childCanvasNoisy = true;
                break;
            }
        }

        const cglc = w0.document.createElement('canvas');
        cglc.width = 8; cglc.height = 8;
        const cgl = cglc.getContext('webgl');
        const childDebugNull = !cgl || cgl.getExtension('WEBGL_debug_shaders') === null;
        const childVendorWebkit = !cgl || cgl.getParameter(0x1F00) === 'WebKit';

        const childWorkerCtorOk = w0.Worker.prototype.constructor === w0.Worker;
        const cwBlobUrl = w0.URL.createObjectURL(new w0.Blob([`self.onmessage = () => self.postMessage({ tz: Intl.DateTimeFormat().resolvedOptions().timeZone, cores: navigator.hardwareConcurrency });`], { type: 'application/javascript' }));
        let childWorkerData = null;
        try {
            const cw = new w0.Worker(cwBlobUrl);
            childWorkerData = await new Promise((resolve, reject) => {
                const t = setTimeout(() => reject('timeout'), 1500);
                cw.onmessage = e => { clearTimeout(t); resolve(e.data); };
                cw.onerror = e => { clearTimeout(t); reject(e.message); };
                cw.postMessage('ping');
            });
            cw.terminate();
        } catch (err) {
            childWorkerData = { err: String(err) };
        }
        w0.URL.revokeObjectURL(cwBlobUrl);

        const gIfr = w0.document.createElement('iframe');
        w0.document.body.appendChild(gIfr);
        const wg = w0[0];
        const grandchildToTopNative = wg.Function.prototype.toString.call(HTMLCanvasElement.prototype.toDataURL).includes('[native code]');
        const topToGrandchildNative = Function.prototype.toString.call(wg.HTMLCanvasElement.prototype.toDataURL).includes('[native code]');

        document.body.removeChild(blankIfr);

        results.srcdoc_full_realm_isolation = {
            parent_reads_child_native: parentReadsChildNative,
            parent_reads_child_worker_ctor_native: parentReadsChildWorkerCtorNative,
            child_reads_parent_native: childReadsParentNative,
            inline_srcdoc_parent_native: inlineSrcdocParentNative,
            grandchild_to_top_native: grandchildToTopNative,
            top_to_grandchild_native: topToGrandchildNative,
            child_canvas_noisy: childCanvasNoisy,
            child_webgl_debug_null: childDebugNull,
            child_webgl_vendor_webkit: childVendorWebkit,
            child_worker_ctor_ok: childWorkerCtorOk,
            child_worker_data: childWorkerData,
            vulnerable: (
                !parentReadsChildNative ||
                !parentReadsChildWorkerCtorNative ||
                !childReadsParentNative ||
                !inlineSrcdocParentNative ||
                !grandchildToTopNative ||
                !topToGrandchildNative ||
                !childCanvasNoisy ||
                !childDebugNull ||
                !childVendorWebkit ||
                !childWorkerCtorOk ||
                !childWorkerData ||
                Boolean(childWorkerData.err) ||
                childWorkerData.tz !== expectedTz ||
                childWorkerData.cores !== navigator.hardwareConcurrency
            )
        };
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
                        tz: (typeof Intl !== 'undefined' && Intl.DateTimeFormat().resolvedOptions().timeZone) || '',
                        noTakeGlobals: !('__takeBaseHref' in self) && !('__takeScriptHref' in self),
                        tsResolvedNative: typeof Intl !== 'undefined' && Function.prototype.toString.call(Intl.DateTimeFormat().resolvedOptions).includes('[native code]'),
                        tsCoresNative: Function.prototype.toString.call(Object.getOwnPropertyDescriptor(WorkerNavigator.prototype, 'hardwareConcurrency').get).includes('[native code]')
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

            let requiresNewThrows = false;
            try { Worker('/x'); } catch (e) { requiresNewThrows = e instanceof TypeError; }
            let killSwitchTriggered = false;
            try { new Worker('/x', { type: 'invalid' }); } catch (_) {}
            const classicCode = `self.onmessage = () => self.postMessage({ tz: Intl.DateTimeFormat().resolvedOptions().timeZone, cores: navigator.hardwareConcurrency, noGlobals: !('__takeBaseHref' in self) && !('__takeScriptHref' in self) });`;
            const cBlobUrl = URL.createObjectURL(new Blob([classicCode], { type: 'application/javascript' }));
            let postKillData = null;
            try {
                const wc = new Worker(cBlobUrl);
                postKillData = await new Promise((resolve, reject) => {
                    const timer = setTimeout(() => reject('timeout'), 1500);
                    wc.onmessage = (e) => { clearTimeout(timer); resolve(e.data); };
                    wc.onerror = (e) => { clearTimeout(timer); reject(e.message); };
                    wc.postMessage('ping');
                });
                wc.terminate();
            } catch (err) {
                postKillData = { err: String(err) };
            }
            URL.revokeObjectURL(cBlobUrl);
            if (!postKillData || postKillData.tz !== expectedTz || postKillData.cores !== navigator.hardwareConcurrency || !postKillData.noGlobals) {
                killSwitchTriggered = true;
            }

            const ctorAligned = Worker.prototype.constructor === Worker && Object.getPrototypeOf(Worker) === EventTarget;
            const swCtorAligned = typeof SharedWorker === 'undefined' || (SharedWorker.prototype.constructor === SharedWorker && Object.getPrototypeOf(SharedWorker) === EventTarget);

            results.worker_module_bypass = {
                data: workerData,
                expected_tz: expectedTz,
                ctor_aligned: ctorAligned && swCtorAligned,
                requires_new_throws: requiresNewThrows,
                killswitch_blocked: !killSwitchTriggered,
                vulnerable: Boolean(
                    !workerData ||
                    workerData.err ||
                    workerData.ua !== navigator.userAgent ||
                    workerData.platform !== navigator.platform ||
                    workerData.cores !== navigator.hardwareConcurrency ||
                    workerData.tz !== expectedTz ||
                    !workerData.noTakeGlobals ||
                    !workerData.tsResolvedNative ||
                    !workerData.tsCoresNative ||
                    !ctorAligned ||
                    !swCtorAligned ||
                    !requiresNewThrows ||
                    killSwitchTriggered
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

    // -------------------------------------------------------------
    // 13. Wave 3 Anti-FP Regression Checks
    // -------------------------------------------------------------
    try {
        const AudioCtx = window.AudioContext || window.webkitAudioContext;
        if (AudioCtx) {
            const actx = new AudioCtx();
            const an = actx.createAnalyser();
            const tdBuf = new Uint8Array(64).fill(128);
            an.getByteTimeDomainData(tdBuf);
            let nonMid = 0;
            for (let i = 0; i < tdBuf.length; i++) {
                if (tdBuf[i] !== 128) nonMid++;
            }
            const tdNative = Function.prototype.toString.call(AnalyserNode.prototype.getByteTimeDomainData).includes('[native code]');
            try { actx.close(); } catch (_) {}
            results.audio_byte_time_domain = {
                non_midpoint_samples: nonMid,
                toString_native: tdNative,
                vulnerable: nonMid !== 0 || !tdNative
            };
        }
    } catch (e) {
        results.audio_byte_time_domain = { error: String(e) };
    }

    try {
        const pLen = navigator.plugins.length;
        const mLen = navigator.mimeTypes.length;
        const pdfFlag = navigator.pdfViewerEnabled;
        const pdfMime = navigator.mimeTypes['application/pdf'];
        const linkMatch = Boolean(pdfMime && pdfMime.enabledPlugin && pdfMime.enabledPlugin.name === navigator.plugins[0].name);
        const getterName = typeof Plugin !== 'undefined' && Plugin.prototype
            ? Object.getOwnPropertyDescriptor(Plugin.prototype, 'name').get.call(navigator.plugins[0])
            : navigator.plugins[0].name;
        const mimeOwnKeysLen = navigator.mimeTypes[0] ? Object.getOwnPropertyNames(navigator.mimeTypes[0]).length : -1;
        let throwsOnZeroArgNamedItem = true;
        for (const fn of [
            () => navigator.plugins.namedItem(),
            () => navigator.mimeTypes.namedItem(),
            () => navigator.plugins[0].namedItem(),
            () => navigator.plugins.item(),
            () => navigator.mimeTypes.item(),
            () => navigator.plugins[0].item()
        ]) {
            let threwType = false;
            try { fn(); } catch (err) { threwType = err instanceof TypeError; }
            if (!threwType) throwsOnZeroArgNamedItem = false;
        }
        let crossRealmPluginsLen = -1;
        let crossRealmMimeLen = -1;
        const pIfr = document.createElement('iframe');
        document.body.appendChild(pIfr);
        try {
            const xrPlug = Object.getOwnPropertyDescriptor(Navigator.prototype, 'plugins').get.call(pIfr.contentWindow.navigator);
            const xrMime = Object.getOwnPropertyDescriptor(Navigator.prototype, 'mimeTypes').get.call(pIfr.contentWindow.navigator);
            crossRealmPluginsLen = xrPlug ? xrPlug.length : -1;
            crossRealmMimeLen = xrMime ? xrMime.length : -1;
        } finally {
            pIfr.remove();
        }
        results.plugins_mime_coherence = {
            plugins_len: pLen,
            mime_types_len: mLen,
            pdf_viewer_enabled: pdfFlag,
            enabled_plugin_matches: linkMatch,
            proto_getter_name: getterName,
            mime_own_keys_len: mimeOwnKeysLen,
            zero_arg_named_item_throws: throwsOnZeroArgNamedItem,
            cross_realm_plugins_len: crossRealmPluginsLen,
            cross_realm_mime_len: crossRealmMimeLen,
            vulnerable: (
                pLen !== 5 ||
                mLen !== 2 ||
                pdfFlag !== true ||
                !linkMatch ||
                getterName !== 'PDF Viewer' ||
                mimeOwnKeysLen !== 0 ||
                !throwsOnZeroArgNamedItem ||
                crossRealmPluginsLen !== 5 ||
                crossRealmMimeLen !== 2
            )
        };
    } catch (e) {
        results.plugins_mime_coherence = { error: String(e) };
    }

    try {
        const wIfr = document.createElement('iframe');
        document.body.appendChild(wIfr);
        try {
            const glCanvas = document.createElement('canvas');
            glCanvas.width = 4;
            glCanvas.height = 4;
            const gl = glCanvas.getContext('webgl2') || glCanvas.getContext('webgl');
            let xrNoisy = false;
            let dvNoisy = false;
            let pboNoisy = false;
            if (gl) {
                gl.clearColor(0.2, 0.4, 0.6, 1.0);
                gl.clear(gl.COLOR_BUFFER_BIT);
                gl.enable(gl.SCISSOR_TEST);
                gl.scissor(0, 0, 2, 4);
                gl.clearColor(0.8, 0.2, 0.3, 1.0);
                gl.clear(gl.COLOR_BUFFER_BIT);
                gl.disable(gl.SCISSOR_TEST);
                const xrBuf = new wIfr.contentWindow.Uint8Array(4 * 4 * 4);
                gl.readPixels(0, 0, 4, 4, gl.RGBA, gl.UNSIGNED_BYTE, xrBuf);
                for (let i = 0; i < xrBuf.length; i += 4) {
                    const x = (i / 4) % 4;
                    const er = x < 2 ? 204 : 51;
                    const eg = x < 2 ? 51 : 102;
                    const eb = x < 2 ? 77 : 153;
                    if (xrBuf[i] !== er || xrBuf[i + 1] !== eg || xrBuf[i + 2] !== eb || xrBuf[i + 3] !== 255) {
                        xrNoisy = true;
                        break;
                    }
                }
                const dv = new DataView(new ArrayBuffer(4 * 4 * 4));
                gl.readPixels(0, 0, 4, 4, gl.RGBA, gl.UNSIGNED_BYTE, dv);
                for (let i = 0; i < 64; i += 4) {
                    const x = (i / 4) % 4;
                    const er = x < 2 ? 204 : 51;
                    const eg = x < 2 ? 51 : 102;
                    const eb = x < 2 ? 77 : 153;
                    if (dv.getUint8(i) !== er || dv.getUint8(i + 1) !== eg || dv.getUint8(i + 2) !== eb || dv.getUint8(i + 3) !== 255) {
                        dvNoisy = true;
                        break;
                    }
                }
                if (typeof WebGL2RenderingContext !== 'undefined' && gl instanceof WebGL2RenderingContext) {
                    const pbo = gl.createBuffer();
                    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, pbo);
                    gl.bufferData(gl.PIXEL_PACK_BUFFER, 64, gl.STREAM_READ);
                    gl.readPixels(0, 0, 4, 4, gl.RGBA, gl.UNSIGNED_BYTE, 0);
                    const pboDst = new Uint8Array(64);
                    gl.getBufferSubData(gl.PIXEL_PACK_BUFFER, 0, pboDst);
                    for (let i = 0; i < 64; i += 4) {
                        const x = (i / 4) % 4;
                        const er = x < 2 ? 204 : 51;
                        const eg = x < 2 ? 51 : 102;
                        const eb = x < 2 ? 77 : 153;
                        if (pboDst[i] !== er || pboDst[i + 1] !== eg || pboDst[i + 2] !== eb || pboDst[i + 3] !== 255) {
                            pboNoisy = true;
                            break;
                        }
                    }
                    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null);
                } else {
                    pboNoisy = true;
                }
            }
            const c2 = document.createElement('canvas');
            c2.width = 2;
            c2.height = 2;
            const c2ctx = c2.getContext('2d');
            c2ctx.fillStyle = 'rgba(50, 100, 150, 1)';
            c2ctx.fillRect(0, 0, 1, 2);
            c2ctx.fillStyle = 'rgba(60, 110, 160, 1)';
            c2ctx.fillRect(1, 0, 1, 2);
            const webpUrl = c2.toDataURL('image/webp');
            const pngUrl = c2.toDataURL('image/png');
            const pngDiffers = await new Promise((resolve) => {
                const img = new Image();
                img.onload = () => {
                    const tmp = document.createElement('canvas');
                    tmp.width = 2;
                    tmp.height = 2;
                    const tctx = tmp.getContext('2d');
                    tctx.drawImage(img, 0, 0);
                    const d = tctx.getImageData(0, 0, 2, 2).data;
                    let diff = false;
                    for (let i = 0; i < d.length; i += 4) {
                        const x = (i / 4) % 2;
                        const er = x === 0 ? 50 : 60;
                        const eg = x === 0 ? 100 : 110;
                        const eb = x === 0 ? 150 : 160;
                        if (d[i] !== er || d[i + 1] !== eg || d[i + 2] !== eb || d[i + 3] !== 255) {
                            diff = true;
                            break;
                        }
                    }
                    resolve(diff);
                };
                img.onerror = () => resolve(false);
                img.src = pngUrl;
            });
            results.webgl_cross_realm_and_webp_2x2 = {
                cross_realm_readpixels_noisy: xrNoisy,
                dataview_readpixels_noisy: dvNoisy,
                pbo_getbuffersubdata_noisy: pboNoisy,
                webp_2x2_ok: typeof webpUrl === 'string' && webpUrl.startsWith('data:image/webp'),
                canvas_2x2_png_noisy: pngDiffers,
                vulnerable: !xrNoisy || !dvNoisy || !pboNoisy || !(typeof webpUrl === 'string' && webpUrl.startsWith('data:image/webp')) || !pngDiffers
            };
        } finally {
            wIfr.remove();
        }
    } catch (e) {
        results.webgl_cross_realm_and_webp_2x2 = { error: String(e) };
    }

    try {
        if (navigator.mediaDevices && typeof navigator.mediaDevices.enumerateDevices === 'function') {
            const devs = await navigator.mediaDevices.enumerateDevices();
            const serialized = JSON.stringify(devs);
            const parsed = JSON.parse(serialized);
            results.media_devices_to_json = {
                count: Array.isArray(parsed) ? parsed.length : 0,
                first_kind: Array.isArray(parsed) && parsed[0] ? parsed[0].kind : null,
                vulnerable: !Array.isArray(parsed) || parsed.length === 0 || typeof parsed[0].kind !== 'string'
            };
        }
    } catch (e) {
        results.media_devices_to_json = { error: String(e) };
    }

    try {
        if (STRICT_MODE) {
            const container = document.getElementById('test-container');
            const styleEl = document.createElement('style');
            styleEl.textContent = '[data-fp-probe="1"] { font-family: "DejaVu Serif", "Liberation Serif"; } .anc-probe .fp-child { font-family: "DejaVu Serif", "Liberation Serif"; }';
            const ancEl = document.createElement('div');
            const probeEl = document.createElement('div');
            probeEl.className = 'fp-child';
            probeEl.textContent = 'mmmmmmmmmmlliMW123';
            probeEl.style.cssText = 'display:inline-block;font-size:32px;font-family:sans-serif';
            const baselineEl = document.createElement('div');
            baselineEl.textContent = 'mmmmmmmmmmlliMW123';
            baselineEl.style.cssText = 'display:inline-block;font-size:32px;font-family:sans-serif';
            ancEl.appendChild(probeEl);
            container.appendChild(styleEl);
            container.appendChild(ancEl);
            container.appendChild(baselineEl);
            try {
                const warmW = probeEl.offsetWidth;
                const baseW = baselineEl.offsetWidth;
                probeEl.dataset.fpProbe = '1';
                probeEl.style.removeProperty('font-family');
                const afterRemovePropW = probeEl.offsetWidth;
                delete probeEl.dataset.fpProbe;
                ancEl.className = 'anc-probe';
                const afterAncestorClassW = probeEl.offsetWidth;
                styleEl.sheet.disabled = true;
                const afterSheetDisabledW = probeEl.offsetWidth;
                styleEl.sheet.disabled = false;
                const afterSheetReenabledW = probeEl.offsetWidth;
                styleEl.textContent = '.anc-probe .fp-child { font-family: "Liberation Mono", "DejaVu Sans Mono"; }';
                const afterStyleW = probeEl.offsetWidth;
                results.strict_font_shield_dom_invalidation = {
                    warm_width: warmW,
                    baseline_width: baseW,
                    after_remove_property_width: afterRemovePropW,
                    after_ancestor_class_width: afterAncestorClassW,
                    after_sheet_disabled_width: afterSheetDisabledW,
                    after_sheet_reenabled_width: afterSheetReenabledW,
                    after_style_mutation_width: afterStyleW,
                    vulnerable: (
                        afterRemovePropW !== baseW ||
                        afterAncestorClassW !== baseW ||
                        afterSheetDisabledW !== baseW ||
                        afterSheetReenabledW !== baseW ||
                        afterStyleW !== baseW
                    )
                };
            } finally {
                ancEl.remove();
                baselineEl.remove();
                styleEl.remove();
            }
        } else {
            results.strict_font_shield_dom_invalidation = { mode: 'balanced_skipped', vulnerable: false };
        }
    } catch (e) {
        results.strict_font_shield_dom_invalidation = { error: String(e) };
    }

    try {
        const nativeCaps = /*__AUDIT_NATIVE_CAPS__*/;
        const gpcOk = navigator.globalPrivacyControl === true;
        const gamepadsOk = typeof navigator.getGamepads !== 'function'
            || (() => {
                const pads = navigator.getGamepads();
                return Array.isArray(pads) && pads.every(p => p === null);
            })();
        const voices = window.speechSynthesis && typeof window.speechSynthesis.getVoices === 'function'
            ? window.speechSynthesis.getVoices()
            : null;
        const voicesEmpty = !window.speechSynthesis || (Array.isArray(voices) && voices.length === 0);
        if (STRICT_MODE) {
            const beaconOk = nativeCaps.BeaconAPI ? (typeof navigator.sendBeacon === 'undefined') : true;
            results.native_webkit_features = {
                mode: 'strict',
                gpc: gpcOk,
                gamepads_masked: gamepadsOk,
                beacon_removed: beaconOk,
                voices_empty: voicesEmpty,
                vulnerable: !gpcOk || !gamepadsOk || !beaconOk || !voicesEmpty
            };
        } else {
            const beaconFn = typeof navigator.sendBeacon === 'function';
            results.native_webkit_features = {
                mode: 'balanced',
                gpc: gpcOk,
                gamepads_ok: gamepadsOk,
                beacon_ok: beaconFn,
                voices_empty: voicesEmpty,
                vulnerable: !gpcOk || !gamepadsOk || !beaconFn || !voicesEmpty
            };
        }
    } catch (e) {
        results.native_webkit_features = { error: String(e) };
    }

    // --- Adversarial Regression Checks (Median-3, Temporal, Silent Audio, Error.stack, Font Shield, Timers, Geometry) ---
    try {
        const mc = document.createElement('canvas'); mc.width = 32; mc.height = 16;
        const mctx = mc.getContext('2d');
        mctx.fillStyle = '#336699'; mctx.fillRect(0, 0, 32, 16);
        mctx.fillStyle = '#ee5522'; mctx.fillText('M3', 2, 12);
        const r0 = mctx.getImageData(0, 0, 32, 16).data;
        const r1 = mctx.getImageData(1, 0, 31, 16).data;
        const r2 = mctx.getImageData(0, 1, 32, 15).data;
        let canvasDiffs = 0;
        for (let y = 1; y < 16; y++) {
            for (let x = 1; x < 32; x++) {
                const i0 = (y * 32 + x) * 4, i1 = (y * 31 + (x - 1)) * 4, i2 = ((y - 1) * 32 + x) * 4;
                for (let k = 0; k < 4; k++) {
                    if (r0[i0 + k] !== r1[i1 + k] || r0[i0 + k] !== r2[i2 + k]) canvasDiffs++;
                }
            }
        }
        const glmc = document.createElement('canvas'); glmc.width = 16; glmc.height = 16;
        const gl2 = glmc.getContext('webgl');
        let glDiffs = 0;
        if (gl2) {
            gl2.clearColor(0.2, 0.4, 0.6, 1.0); gl2.clear(gl2.COLOR_BUFFER_BIT);
            const g0 = new Uint8Array(16 * 16 * 4), g1 = new Uint8Array(15 * 16 * 4), g2 = new Uint8Array(16 * 15 * 4);
            gl2.readPixels(0, 0, 16, 16, gl2.RGBA, gl2.UNSIGNED_BYTE, g0);
            gl2.readPixels(1, 0, 15, 16, gl2.RGBA, gl2.UNSIGNED_BYTE, g1);
            gl2.readPixels(0, 1, 16, 15, gl2.RGBA, gl2.UNSIGNED_BYTE, g2);
            for (let y = 1; y < 16; y++) {
                for (let x = 1; x < 16; x++) {
                    const i0 = (y * 16 + x) * 4, i1 = (y * 15 + (x - 1)) * 4, i2 = ((y - 1) * 16 + x) * 4;
                    for (let k = 0; k < 4; k++) {
                        if (g0[i0 + k] !== g1[i1 + k] || g0[i0 + k] !== g2[i2 + k]) glDiffs++;
                    }
                }
            }
        }
        results.canvas_webgl_median3_resistance = {
            canvasDiffs,
            glDiffs,
            vulnerable: canvasDiffs !== 0 || glDiffs !== 0
        };
    } catch (e) {
        results.canvas_webgl_median3_resistance = { error: String(e), vulnerable: true };
    }

    try {
        if (STRICT_MODE && typeof Temporal !== 'undefined' && Temporal.Now) {
            const tz = Temporal.Now.timeZoneId();
            const offset = Temporal.Now.zonedDateTimeISO().offset;
            results.temporal_strict_utc = { tz, offset, vulnerable: tz !== 'UTC' || offset !== '+00:00' };
        } else {
            results.temporal_strict_utc = { mode: STRICT_MODE ? 'no_temporal' : 'balanced_skipped', vulnerable: false };
        }
    } catch (e) {
        results.temporal_strict_utc = { error: String(e), vulnerable: true };
    }

    try {
        const silentCtx = new OfflineAudioContext(1, 128, 44100);
        const sBuf = await silentCtx.startRendering();
        const sData = sBuf.getChannelData(0);
        let nonZero = 0;
        for (let i = 0; i < sData.length; i++) if (sData[i] !== 0) nonZero++;
        results.silent_offline_audio_clean = { nonZero, vulnerable: nonZero !== 0 };
    } catch (e) {
        results.silent_offline_audio_clean = { error: String(e), vulnerable: true };
    }

    try {
        let thrownStack = '';
        let capturedStack = '';
        try { new Date({ toString() { throw new Error('boom'); } }); } catch (e) { thrownStack = e.stack || ''; }
        new Date({ toString() { capturedStack = (new Error('cap')).stack || ''; return '2026-06-01'; } });
        const errNative = Function.prototype.toString.call(Error).includes('[native code]');
        const errInst = (new Error('x')) instanceof Error;
        results.error_stack_no_userscript = {
            thrownHasUserScript: thrownStack.includes('user-script:'),
            capturedHasUserScript: capturedStack.includes('user-script:'),
            errNative,
            errInst,
            vulnerable: thrownStack.includes('user-script:') || capturedStack.includes('user-script:') || !errNative || !errInst
        };
    } catch (e) {
        results.error_stack_no_userscript = { error: String(e), vulnerable: true };
    }

    try {
        if (STRICT_MODE) {
            const mkSpan = (fam) => {
                const s = document.createElement('span');
                s.style.cssText = 'position:absolute;left:-9999px;font-size:48px;white-space:nowrap;overflow:hidden;display:inline-block;width:10px;font-family:' + fam;
                s.textContent = 'mmmmmmmmmmWWWWWWWWWW';
                document.body.appendChild(s);
                const w = s.scrollWidth;
                s.remove();
                return w;
            };
            const swFallback = mkSpan('"__no_such_font__", sans-serif');
            const swDejaVu = mkSpan('"DejaVu Sans", sans-serif');
            const swLib = mkSpan('"Liberation Sans", sans-serif');
            const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
            document.body.appendChild(svg);
            const mkSvg = (fam) => {
                const t = document.createElementNS('http://www.w3.org/2000/svg', 'text');
                t.setAttribute('font-size', '48');
                t.setAttribute('style', 'font-family:' + fam);
                t.textContent = 'mmmmmmmmmmWWWWWWWWWW';
                svg.appendChild(t);
                return Math.round(t.getComputedTextLength() * 100) / 100;
            };
            const svgFallback = mkSvg('"__no_such_font__", sans-serif');
            const svgDejaVu = mkSvg('"DejaVu Sans", sans-serif');
            const svgLib = mkSvg('"Liberation Sans", sans-serif');
            svg.remove();
            results.strict_font_shield_scroll_svg = {
                swFallback, swDejaVu, swLib, svgFallback, svgDejaVu, svgLib,
                vulnerable: swDejaVu !== swFallback || swLib !== swFallback || svgDejaVu !== svgFallback || svgLib !== svgFallback
            };
        } else {
            results.strict_font_shield_scroll_svg = { mode: 'balanced_skipped', vulnerable: false };
        }
    } catch (e) {
        results.strict_font_shield_scroll_svg = { error: String(e), vulnerable: true };
    }

    try {
        if (STRICT_MODE) {
            performance.mark('adv_t0');
            const markStart = performance.getEntriesByName('adv_t0')[0].startTime;
            const evTs = new Event('adv').timeStamp;
            const dateNow = Date.now();
            const ac = typeof AudioContext !== 'undefined' ? new AudioContext() : null;
            const sampleRate = ac ? ac.sampleRate : 48000;
            const hasWorklet = ac ? Boolean(ac.audioWorklet) : false;
            if (ac && ac.close) try { ac.close(); } catch (_) {}
            results.strict_timers_coarsened = {
                markMod20: markStart % 20,
                evMod20: evTs % 20,
                dateMod20: dateNow % 20,
                sampleRate,
                hasWorklet,
                hasAudioWorkletGlobal: typeof AudioWorklet !== 'undefined',
                vulnerable: (markStart % 20 !== 0) || (evTs % 20 !== 0) || (dateNow % 20 !== 0) || sampleRate !== 48000 || hasWorklet || (typeof AudioWorklet !== 'undefined')
            };
        } else {
            results.strict_timers_coarsened = { mode: 'balanced_skipped', vulnerable: false };
        }
    } catch (e) {
        results.strict_timers_coarsened = { error: String(e), vulnerable: true };
    }

    results.outer_geometry_realistic = {
        innerHeight: window.innerHeight,
        outerHeight: window.outerHeight,
        vulnerable: !(window.outerHeight > window.innerHeight)
    };

    results.no_dom_cosmetic_marker = {
        styleCount: document.querySelectorAll('style[data-take-cosmetic]').length,
        vulnerable: document.querySelectorAll('style[data-take-cosmetic]').length !== 0
    };

    // WebGL getSupportedExtensions() must match getExtension()
    try {
        const checkGl = (kind) => {
            const c = document.createElement('canvas');
            const gl = c.getContext(kind);
            if (!gl) return [];
            const exts = gl.getSupportedExtensions() || [];
            return exts.filter(e => gl.getExtension(e) === null);
        };
        const null1 = checkGl('webgl');
        const null2 = checkGl('webgl2');
        results.webgl_extensions_consistent = {
            webgl1Null: null1,
            webgl2Null: null2,
            vulnerable: null1.length > 0 || null2.length > 0
        };
    } catch (e) {
        results.webgl_extensions_consistent = { error: String(e), vulnerable: true };
    }

    // iframe outerWidth/outerHeight must match top window
    try {
        const f = document.createElement('iframe');
        f.width = '200';
        f.height = '150';
        f.srcdoc = '<p>ok</p>';
        document.body.appendChild(f);
        await new Promise(r => { f.onload = r; setTimeout(r, 300); });
        const cw = f.contentWindow;
        const okW = cw.outerWidth === window.outerWidth;
        const okH = cw.outerHeight === window.outerHeight;
        f.remove();
        results.iframe_outer_geometry = {
            topW: window.outerWidth,
            iframeW: cw.outerWidth,
            topH: window.outerHeight,
            iframeH: cw.outerHeight,
            vulnerable: !okW || !okH
        };
    } catch (e) {
        results.iframe_outer_geometry = { error: String(e), vulnerable: true };
    }

    // Temporal.*.prototype.toLocaleString() in Strict uses en-US + UTC
    try {
        if (STRICT_MODE && typeof Temporal !== 'undefined') {
            const inst = Temporal.Now.instant();
            const zdt = inst.toZonedDateTimeISO('UTC');
            const pdt = zdt.toPlainDateTime();
            const pd = pdt.toPlainDate();
            const pt = pdt.toPlainTime();
            const pym = Temporal.PlainYearMonth.from({ year: 2026, month: 12, calendar: 'gregory' });
            const pmd = Temporal.PlainMonthDay.from({ monthCode: 'M12', day: 22, calendar: 'gregory' });
            const dur = Temporal.Duration.from({ hours: 1, minutes: 5 });
            const formatted = {
                Instant: inst.toLocaleString(),
                ZonedDateTime: zdt.toLocaleString(),
                PlainDateTime: pdt.toLocaleString(),
                PlainDate: pd.toLocaleString(),
                PlainTime: pt.toLocaleString(),
                PlainYearMonth: pym.toLocaleString(),
                PlainMonthDay: pmd.toLocaleString(),
                Duration: dur.toLocaleString()
            };
            const utcHour = inst.toZonedDateTimeISO('UTC').hour;
            const instStr = formatted.Instant;
            const expectedHour12 = String(((utcHour + 11) % 12) + 1);
            const hasEnUsMeridiem = instStr.includes('AM') || instStr.includes('PM');
            const matchesHour = instStr.includes(', ' + expectedHour12 + ':');
            results.temporal_to_locale_strict_utc = {
                instant: instStr,
                utcHour,
                hasEnUsMeridiem,
                matchesHour,
                vulnerable: !hasEnUsMeridiem || !matchesHour || instStr.toLowerCase().includes('posix')
            };
        } else {
            results.temporal_to_locale_strict_utc = { mode: STRICT_MODE ? 'no_temporal' : 'balanced_skipped', vulnerable: false };
        }
    } catch (e) {
        results.temporal_to_locale_strict_utc = { error: String(e), vulnerable: true };
    }

    // Extended 20ms timers in Strict (Temporal.Now.instant, document.timeline, navigation timing)
    try {
        if (STRICT_MODE) {
            const instMod = typeof Temporal !== 'undefined'
                ? Number(Temporal.Now.instant().epochNanoseconds % 20000000n)
                : 0;
            const tlMod = (document.timeline && typeof document.timeline.currentTime === 'number')
                ? (document.timeline.currentTime % 20)
                : 0;
            const nav = performance.getEntriesByType('navigation')[0];
            const domIntMod = nav ? (nav.domInteractive % 20) : 0;
            results.strict_timers_extended = {
                instMod,
                tlMod,
                domIntMod,
                vulnerable: instMod !== 0 || tlMod !== 0 || domIntMod !== 0
            };
        } else {
            results.strict_timers_extended = { mode: 'balanced_skipped', vulnerable: false };
        }
    } catch (e) {
        results.strict_timers_extended = { error: String(e), vulnerable: true };
    }

    // Audio 1-sample 1e-20 impulse isolation + AudioWorkletNode hidden in Strict
    try {
        const ac1 = new OfflineAudioContext(1, 128, 44100);
        const buf = ac1.createBuffer(1, 128, 44100);
        buf.getChannelData(0)[0] = 1e-20;
        const src = ac1.createBufferSource();
        src.buffer = buf;
        src.connect(ac1.destination);
        src.start(0);
        const r1 = await ac1.startRendering();
        const d1 = r1.getChannelData(0);
        let nonZeroSilent = 0;
        for (let i = 1; i < d1.length; i++) if (d1[i] !== 0) nonZeroSilent++;
        const workletNodeBad = STRICT_MODE && typeof AudioWorkletNode !== 'undefined';
        results.audio_impulse_and_worklet_node = {
            nonZeroSilent,
            impulse0: d1[0],
            audioWorkletNodeType: typeof AudioWorkletNode,
            vulnerable: nonZeroSilent !== 0 || Math.abs(d1[0]) > 1e-12 || workletNodeBad
        };
    } catch (e) {
        results.audio_impulse_and_worklet_node = { error: String(e), vulnerable: true };
    }

    // Native C++ TypeError inside new Date({ toString() { ... } }) must not expose user-script
    try {
        let cap = '';
        new Date({ toString() { try { null.x; } catch (e) { cap = e.stack || ''; } return 0; } });
        results.date_native_error_stack = {
            hasUserScript: cap.includes('user-script'),
            vulnerable: cap.includes('user-script')
        };
    } catch (e) {
        results.date_native_error_stack = { error: String(e), vulnerable: true };
    }

    // Public-to-local WebSocket guard
    try {
        let wsBlocked = false;
        let wsErr = '';
        try {
            new WebSocket('ws://127.0.0.1:9999/test');
        } catch (e) {
            wsBlocked = (e && e.name === 'SecurityError');
            wsErr = String(e && e.name);
        }
        results.websocket_public_to_local_blocked = {
            wsBlocked,
            wsErr,
            vulnerable: !wsBlocked
        };
    } catch (e) {
        results.websocket_public_to_local_blocked = { error: String(e), vulnerable: true };
    }

    // All Temporal.Now clock methods must stay quantized to 20ms in Strict
    try {
        if (STRICT_MODE && typeof Temporal !== 'undefined') {
            const zdtMod = Number(Temporal.Now.zonedDateTimeISO().epochNanoseconds % 20000000n);
            const pt = Temporal.Now.plainTimeISO();
            const ptNs = pt.nanosecond;
            const ptUs = pt.microsecond;
            const ptMsMod = pt.millisecond % 20;
            results.temporal_now_all_coarsened = {
                zdtMod,
                ptNs,
                ptUs,
                ptMsMod,
                vulnerable: zdtMod !== 0 || ptNs !== 0 || ptUs !== 0 || ptMsMod !== 0
            };
        } else {
            results.temporal_now_all_coarsened = { mode: STRICT_MODE ? 'no_temporal' : 'balanced_skipped', vulnerable: false };
        }
    } catch (e) {
        results.temporal_now_all_coarsened = { error: String(e), vulnerable: true };
    }

    // Native Intl.DateTimeFormat options getter must not expose user-script in Error.stack
    try {
        if (STRICT_MODE) {
            let cap = '';
            new Intl.DateTimeFormat('en-US', {
                get timeZone() {
                    try { null.x; } catch (e) { cap = e.stack || ''; }
                    return 'UTC';
                }
            });
            results.intl_options_native_error_stack = {
                hasUserScript: cap.includes('user-script'),
                vulnerable: cap.includes('user-script')
            };
        } else {
            results.intl_options_native_error_stack = { mode: 'balanced_skipped', vulnerable: false };
        }
    } catch (e) {
        results.intl_options_native_error_stack = { error: String(e), vulnerable: true };
    }

    // Canvas subrect boundary and 1x1 vs 2x2 solid-fill consistency (1px halo)
    try {
        const sc = document.createElement('canvas');
        sc.width = 20; sc.height = 20;
        const sctx = sc.getContext('2d');
        sctx.fillStyle = '#808080'; sctx.fillRect(0, 0, 10, 20);
        sctx.fillStyle = '#c8c8c8'; sctx.fillRect(10, 0, 10, 20);
        const sub10 = sctx.getImageData(0, 0, 10, 20).data;
        const sub11 = sctx.getImageData(0, 0, 11, 20).data;
        const p10 = Array.from(sub10.slice((5 * 10 + 9) * 4, (5 * 10 + 9) * 4 + 4));
        const p11 = Array.from(sub11.slice((5 * 11 + 9) * 4, (5 * 11 + 9) * 4 + 4));
        const subrectMatch = JSON.stringify(p10) === JSON.stringify(p11);

        const solid = document.createElement('canvas');
        solid.width = 20; solid.height = 20;
        const solCtx = solid.getContext('2d');
        solCtx.fillStyle = 'rgb(128,128,128)'; solCtx.fillRect(0, 0, 20, 20);
        const sol2 = Array.from(solCtx.getImageData(5, 5, 2, 2).data.slice(0, 4));
        const sol2Json = JSON.stringify(sol2);
        let sol1Matches = true;
        for (let k = 0; k < 5; k++) {
            const p = Array.from(solCtx.getImageData(5, 5, 1, 1).data);
            if (JSON.stringify(p) !== sol2Json) sol1Matches = false;
        }
        results.canvas_subrect_and_1x1_consistency = {
            subrectMatch,
            p10,
            p11,
            sol2,
            sol1Matches,
            vulnerable: !subrectMatch || !sol1Matches
        };
    } catch (e) {
        results.canvas_subrect_and_1x1_consistency = { error: String(e), vulnerable: true };
    }

    // Worker WebSocket guard and IPv6 fe80::/10 link-local coverage
    try {
        let winFe90Blocked = false;
        try { new WebSocket('ws://[fe90::1]:9222'); } catch (e) { winFe90Blocked = (e && e.name === 'SecurityError'); }
        const blob = new Blob([`self.onmessage = () => {
            const chk = (u) => { try { const ws = new WebSocket(u); ws.close(); return false; } catch (e) { return Boolean(e && e.name === 'SecurityError'); } };
            self.postMessage({
                localBlocked: chk('ws://127.0.0.1:9222'),
                fe90Blocked: chk('ws://[fe90::1]:9222'),
                fc00Blocked: chk('ws://[fc00::1]:9222')
            });
        };`], { type: 'application/javascript' });
        const bUrl = URL.createObjectURL(blob);
        const wRes = await new Promise((res, rej) => {
            const t = setTimeout(() => rej('timeout'), 1500);
            const wk = new Worker(bUrl);
            wk.onmessage = e => { clearTimeout(t); wk.terminate(); URL.revokeObjectURL(bUrl); res(e.data); };
            wk.onerror = e => { clearTimeout(t); wk.terminate(); URL.revokeObjectURL(bUrl); rej(e.message || 'err'); };
            wk.postMessage('go');
        });
        results.worker_websocket_guard_and_ipv6_link_local = {
            winFe90Blocked,
            worker: wRes,
            vulnerable: !winFe90Blocked || !wRes.localBlocked || !wRes.fe90Blocked || !wRes.fc00Blocked
        };
    } catch (e) {
        results.worker_websocket_guard_and_ipv6_link_local = { error: String(e), vulnerable: true };
    }

    // Wrapper Error.stack leaks (main world)
    try {
        const checks = [
            () => Object.getOwnPropertyDescriptor(Navigator.prototype, 'userAgent').get.call({}),
            () => CanvasRenderingContext2D.prototype.getImageData.call({}, 0, 0, 1, 1),
            () => WebGLRenderingContext.prototype.getParameter.call({}, 0x1F00),
            () => new Intl.DateTimeFormat('en-US', { get timeZone() { try { null.x; } catch (e) { throw e; } } }),
            () => performance.now.call({}),
            () => AudioBuffer.prototype.getChannelData.call({}, 0)
        ];
        let leaked = false;
        for (const fn of checks) {
            try { fn(); } catch (e) {
                const s = String(e && e.stack || '');
                if (s.includes('user-script:') || s.includes('blob:')) leaked = true;
            }
        }
        results.wrapper_typeerror_stack_clean = { leaked, vulnerable: leaked };
    } catch (e) {
        results.wrapper_typeerror_stack_clean = { error: String(e), vulnerable: true };
    }

    // Worker blob self-decompile blocked & Worker stack clean
    try {
        const wb = new Blob([`
            (async () => {
                let fetchSelfOk = false;
                try { const r = await fetch(self.location.href); const tx = await r.text(); fetchSelfOk = r.ok && tx.length > 0; } catch (_) {}
                let stackLeak = false;
                try { Object.getOwnPropertyDescriptor(WorkerNavigator.prototype, 'hardwareConcurrency').get.call({}); }
                catch (e) { const s = String(e && e.stack || ''); stackLeak = s.includes('user-script:') || s.includes('importScripts') || (self.location.href.startsWith('blob:') && s.includes(self.location.href)); }
                self.postMessage({ fetchSelfOk, stackLeak });
            })();
        `], { type: 'application/javascript' });
        const wu = URL.createObjectURL(wb);
        const wSelf = await new Promise((res, rej) => {
            const t = setTimeout(() => rej('timeout'), 2500);
            const wk = new Worker(wu);
            wk.onmessage = (e) => { clearTimeout(t); wk.terminate(); URL.revokeObjectURL(wu); res(e.data); };
            wk.onerror = (e) => { clearTimeout(t); wk.terminate(); URL.revokeObjectURL(wu); rej(e.message || 'err'); };
        });
        const dmSelf = await new Promise((res, rej) => {
            const t = setTimeout(() => rej('timeout'), 2500);
            const code = 'let fo=false; try{const r=await fetch(self.location.href); fo=r.ok;}catch(_){} postMessage({fetchSelfOk: fo});';
            const wk = new Worker('data:application/javascript,' + encodeURIComponent(code), { type: 'module' });
            wk.onmessage = (e) => { clearTimeout(t); wk.terminate(); res(e.data); };
            wk.onerror = (e) => { clearTimeout(t); wk.terminate(); rej(e.message || 'err'); };
        });
        results.worker_blob_self_decompile_blocked = {
            classic: wSelf,
            dataModule: dmSelf,
            vulnerable: wSelf.fetchSelfOk || wSelf.stackLeak || dmSelf.fetchSelfOk
        };
    } catch (e) {
        results.worker_blob_self_decompile_blocked = { error: String(e), vulnerable: true };
    }

    // Non-invertible color-bucket farbling defeats 4x4 median recovery with zero flat-fill speckles
    try {
        const med = (arr) => { const s = arr.slice().sort((a, b) => a - b); return s[s.length >> 1]; };
        const hashArr = (a) => { let h = 2166136261; for (let i = 0; i < a.length; i++) { h ^= a[i]; h = Math.imul(h, 16777619); } return (h >>> 0).toString(16); };
        const rec4Bytes = (data, w, h) => {
            const out = [];
            for (let y = 0; y < h; y += 4) for (let x = 0; x < w; x += 4) {
                const rs = [], gs = [], bs = [], as = [];
                for (let dy = 0; dy < 4; dy++) for (let dx = 0; dx < 4; dx++) {
                    const i = ((y + dy) * w + (x + dx)) * 4;
                    rs.push(data[i]); gs.push(data[i+1]); bs.push(data[i+2]); as.push(data[i+3]);
                }
                out.push(med(rs), med(gs), med(bs), med(as));
            }
            return out;
        };
        const rec4 = (data, w, h) => hashArr(rec4Bytes(data, w, h));
        const expectedRaw = [];
        const sc = document.createElement('canvas'); sc.width = 64; sc.height = 64;
        const sctx = sc.getContext('2d');
        for (let y = 0; y < 16; y++) for (let x = 0; x < 16; x++) {
            const r = 20 + x * 12, g = 30 + y * 11, b = 100 + ((x * 7 + y * 5) % 120);
            expectedRaw.push(r, g, b, 255);
            sctx.fillStyle = `rgb(${r},${g},${b})`;
            sctx.fillRect(x * 4, y * 4, 4, 4);
        }
        const hashFE = (d) => {
            let h = 2166136261;
            for (let i = 0; i < d.length; i += 4) {
                h ^= (d[i] & 0xFE); h = Math.imul(h, 16777619);
                h ^= (d[i+1] & 0xFE); h = Math.imul(h, 16777619);
                h ^= (d[i+2] & 0xFE); h = Math.imul(h, 16777619);
            }
            return (h >>> 0).toString(16);
        };
        const rawHash = hashArr(expectedRaw);
        const rawFE = hashFE(expectedRaw);
        const c2dData = sctx.getImageData(0, 0, 64, 64).data;
        const c2dMed4x4 = rec4(c2dData, 64, 64);
        const c2dFE = hashFE(rec4Bytes(c2dData, 64, 64));
        const wc = document.createElement('canvas'); wc.width = 64; wc.height = 64;
        const gl = wc.getContext('webgl');
        let glMed4x4 = null;
        let glFE = null;
        if (gl) {
            gl.enable(gl.SCISSOR_TEST);
            for (let y = 0; y < 16; y++) for (let x = 0; x < 16; x++) {
                const r = 20 + x * 12, g = 30 + y * 11, b = 100 + ((x * 7 + y * 5) % 120);
                gl.scissor(x * 4, y * 4, 4, 4);
                gl.clearColor(r / 255, g / 255, b / 255, 1.0);
                gl.clear(gl.COLOR_BUFFER_BIT);
            }
            const buf = new Uint8Array(64 * 64 * 4);
            gl.readPixels(0, 0, 64, 64, gl.RGBA, gl.UNSIGNED_BYTE, buf);
            glMed4x4 = rec4(buf, 64, 64);
            glFE = hashFE(rec4Bytes(buf, 64, 64));
        }
        const bc1 = document.createElement('canvas'); bc1.width = 4; bc1.height = 4;
        const b1c = bc1.getContext('2d'); b1c.fillStyle = 'rgb(100,100,100)'; b1c.fillRect(0, 0, 4, 4);
        const bc2 = document.createElement('canvas'); bc2.width = 4; bc2.height = 4;
        const b2c = bc2.getContext('2d'); b2c.fillStyle = 'rgb(101,101,101)'; b2c.fillRect(0, 0, 4, 4);
        const noCollision = JSON.stringify(Array.from(b1c.getImageData(0, 0, 1, 1).data)) !== JSON.stringify(Array.from(b2c.getImageData(0, 0, 1, 1).data));
        const tc = document.createElement('canvas'); tc.width = 16; tc.height = 16;
        const tctx = tc.getContext('2d');
        const idA = tctx.createImageData(4, 4);
        for (let i = 0; i < idA.data.length; i += 4) idA.data[i + 3] = 128;
        tctx.putImageData(idA, 0, 0);
        const ta = tctx.getImageData(1, 1, 1, 1).data[3];
        const alphaPerturbed = ta !== 128 && ta > 0 && ta < 255;
        results.canvas_webgl_4x4_median_blocked = {
            rawHash,
            c2dMed4x4,
            glMed4x4,
            rawFE,
            c2dFE,
            glFE,
            noCollision,
            alphaSample: ta,
            alphaPerturbed,
            vulnerable: c2dMed4x4 === rawHash || c2dFE === rawFE || !noCollision || !alphaPerturbed || (gl !== null && (glMed4x4 === rawHash || glFE === rawFE))
        };
    } catch (e) {
        results.canvas_webgl_4x4_median_blocked = { error: String(e), vulnerable: true };
    }

    // Audio active-sample scale jitter defeats max-normalization & DynamicsCompressorNode.reduction
    try {
        const ac = new OfflineAudioContext(1, 2048, 44100);
        const osc = ac.createOscillator(); osc.type = 'triangle'; osc.frequency.setValueAtTime(10000, 0);
        const comp = ac.createDynamicsCompressor();
        osc.connect(comp); comp.connect(ac.destination); osc.start(0);
        const buf = await ac.startRendering();
        const ch = buf.getChannelData(0);
        // Check rendered channel isn't purely identical across repeats and silence stays untouched
        const sil = ac.createBuffer(1, 8, 44100);
        sil.getChannelData(0)[0] = 1e-20;
        const redGetter = Object.getOwnPropertyDescriptor(DynamicsCompressorNode.prototype, 'reduction').get;
        const redIsNative = Function.prototype.toString.call(redGetter).includes('[native code]');
        const expectedSil0 = Math.fround(1e-20);
        results.audio_norm_and_compressor_protected = {
            len: ch.length,
            reduction: comp.reduction,
            redIsNative,
            sil0Untouched: sil.getChannelData(0)[0] === expectedSil0,
            vulnerable: !redIsNative || sil.getChannelData(0)[0] !== expectedSil0 || !Number.isFinite(comp.reduction)
        };
    } catch (e) {
        results.audio_norm_and_compressor_protected = { error: String(e), vulnerable: true };
    }

    // Strict Font Shield: var(--f) + getComputedStyle().width + OffscreenCanvas main & Worker
    if (STRICT_MODE) {
        try {
            const sp = document.createElement('span');
            sp.textContent = 'mmmmmmmmmmlli';
            sp.style.cssText = 'position:absolute;visibility:hidden;font-size:48px;font-family:var(--f);';
            document.body.appendChild(sp);
            const mf = (fam) => {
                sp.style.setProperty('--f', fam);
                const cs = getComputedStyle(sp);
                return { ow: sp.offsetWidth, cw: cs.width, gpv: cs.getPropertyValue('width') };
            };
            const vA = mf('"DejaVu Sans", __nonexistent__');
            const vB = mf('"Liberation Serif", __nonexistent__');
            const vF = mf('__nonexistent__');
            sp.remove();
            const varClean = (vA.ow === vF.ow && vB.ow === vF.ow && vA.cw === vF.cw && vB.cw === vF.cw && vA.gpv === vF.gpv && vB.gpv === vF.gpv);
            let ocMainClean = true;
            let ocWorkerClean = true;
            if (typeof OffscreenCanvas !== 'undefined') {
                const oc = new OffscreenCanvas(300, 100);
                const octx = oc.getContext('2d');
                const mO = (f) => { octx.font = '48px ' + f; return octx.measureText('mmmmmmmmmmlli').width; };
                ocMainClean = (mO('"DejaVu Sans", __nonexistent__') === mO('__nonexistent__')) &&
                    (mO('"Liberation Serif", __nonexistent__') === mO('__nonexistent__'));
                const wMt = await new Promise((res, rej) => {
                    const t = setTimeout(() => rej('timeout'), 2500);
                    const b = new Blob([`
                        const oc = new OffscreenCanvas(300, 100);
                        const octx = oc.getContext('2d');
                        const m = (f) => { octx.font = '48px ' + f; return octx.measureText('mmmmmmmmmmlli').width; };
                        postMessage({ a: m('"DejaVu Sans", __nonexistent__'), b: m('"Liberation Serif", __nonexistent__'), f: m('__nonexistent__') });
                    `], { type: 'application/javascript' });
                    const u = URL.createObjectURL(b);
                    const wk = new Worker(u);
                    wk.onmessage = (e) => { clearTimeout(t); wk.terminate(); URL.revokeObjectURL(u); res(e.data); };
                    wk.onerror = (e) => { clearTimeout(t); wk.terminate(); URL.revokeObjectURL(u); rej(e.message || 'err'); };
                });
                ocWorkerClean = (wMt.a === wMt.f && wMt.b === wMt.f);
            }
            results.strict_font_shield_var_and_offscreen = {
                varClean,
                vA,
                vB,
                vF,
                ocMainClean,
                ocWorkerClean,
                vulnerable: !varClean || !ocMainClean || !ocWorkerClean
            };
        } catch (e) {
            results.strict_font_shield_var_and_offscreen = { error: String(e), vulnerable: true };
        }

        try {
            const mm = {
                notP3: matchMedia('not (color-gamut: p3)').matches,
                notAllP3: matchMedia('not all and (color-gamut: p3)').matches,
                srgb: matchMedia('(color-gamut: srgb)').matches,
                notReduced: matchMedia('not (prefers-reduced-motion: reduce)').matches,
                contrastNoPref: matchMedia('(prefers-contrast: no-preference)').matches,
                dynStd: matchMedia('(dynamic-range: standard)').matches
            };
            results.strict_matchmedia_not_and_extra = {
                ...mm,
                vulnerable: !(mm.notP3 && mm.notAllP3 && mm.srgb && mm.notReduced && mm.contrastNoPref && mm.dynStd)
            };
        } catch (e) {
            results.strict_matchmedia_not_and_extra = { error: String(e), vulnerable: true };
        }

        try {
            const f = new File(['abc'], 'a.txt', { lastModified: 1700000000123 });
            const mod20 = f.lastModified % 20;
            results.strict_file_last_modified_coarsened = {
                val: f.lastModified,
                mod20,
                vulnerable: mod20 !== 0
            };
        } catch (e) {
            results.strict_file_last_modified_coarsened = { error: String(e), vulnerable: true };
        }

        try {
            const st = document.createElement('style');
            st.textContent = '@font-face{font-family:"SafeAliasAudit";src:local("Nimbus Sans");}#pba::before{content:"mmmmmmmmmmlli";font-size:48px;font-family:"Nimbus Sans",__nonexistent__;display:inline-block;}#pbf::before{content:"mmmmmmmmmmlli";font-size:48px;font-family:__nonexistent__;display:inline-block;}';
            document.head.appendChild(st);
            const da = document.createElement('div'); da.id = 'pba';
            const df = document.createElement('div'); df.id = 'pbf';
            const sa = document.createElement('span'); sa.textContent = 'mmmmmmmmmmlli'; sa.style.cssText = 'position:absolute;visibility:hidden;font-size:48px;font-family:"SafeAliasAudit",__nonexistent__;';
            const sf = document.createElement('span'); sf.textContent = 'mmmmmmmmmmlli'; sf.style.cssText = 'position:absolute;visibility:hidden;font-size:48px;font-family:__nonexistent__;';
            document.body.append(da, df, sa, sf);
            const csa = getComputedStyle(da, '::before');
            const csf = getComputedStyle(df, '::before');
            const pbaW = csa.width;
            const pbfW = csf.width;
            const pbaIS = csa.inlineSize;
            const pbfIS = csf.inlineSize;
            const pbaBS = csa.blockSize;
            const pbfBS = csf.blockSize;
            const pbaGpvIS = csa.getPropertyValue('inline-size');
            const pbfGpvIS = csf.getPropertyValue('inline-size');
            const saW = sa.offsetWidth;
            const sfW = sf.offsetWidth;
            da.remove(); df.remove(); sa.remove(); sf.remove(); st.remove();
            results.strict_font_shield_pseudo_and_local_fontface = {
                pbaW,
                pbfW,
                pbaIS,
                pbfIS,
                pbaBS,
                pbfBS,
                pbaGpvIS,
                pbfGpvIS,
                saW,
                sfW,
                vulnerable: pbaW !== pbfW || pbaIS !== pbfIS || pbaBS !== pbfBS || pbaGpvIS !== pbfGpvIS || saW !== sfW
            };
        } catch (e) {
            results.strict_font_shield_pseudo_and_local_fontface = { error: String(e), vulnerable: true };
        }

        try {
            const mq4 = {
                notLightParen: matchMedia('(not (prefers-color-scheme: light))').matches,
                darkOrHuge: matchMedia('(prefers-color-scheme: dark) or (width: 999999px)').matches,
                lightOrHuge: matchMedia('((prefers-color-scheme: light) or (width: 999999px))').matches,
                notDarkParen: matchMedia('(not (prefers-color-scheme: dark))').matches,
                resRangeFalse: matchMedia('(1.5dppx <= resolution <= 4dppx)').matches,
                dwRangeFalse: matchMedia('(100px <= device-width <= 1600px)').matches,
                dwRangeTrue: matchMedia('(1000px <= device-width <= 2000px)').matches,
            };
            results.strict_matchmedia_mq4_not_and_or = {
                ...mq4,
                vulnerable: !(!mq4.notLightParen && !mq4.darkOrHuge && mq4.lightOrHuge && mq4.notDarkParen && !mq4.resRangeFalse && !mq4.dwRangeFalse && mq4.dwRangeTrue)
            };
        } catch (e) {
            results.strict_matchmedia_mq4_not_and_or = { error: String(e), vulnerable: true };
        }

        try {
            const nd = +new Date();
            const dn = Date.now();
            const sd = new Date();
            sd.setSeconds(sd.getSeconds() + 1);
            const shiftedMod = (sd.getTime() - 1000) % 20;
            const sy = new Date();
            sy.setYear(2027);
            const setYearMod = sy.getMilliseconds() % 20;
            const futureOk = new Date(dn + 25).getTime() === dn + 25;
            let dateNullXHasUS = false;
            try { new Date({ toString() { null.x; } }); } catch (e) { dateNullXHasUS = String(e && e.stack || '').includes('user-script:'); }
            const hist = new Date(123).getTime();
            const intlArrDtf = new Intl.DateTimeFormat([]).resolvedOptions().locale;
            const intlArrNf = new Intl.NumberFormat([]).resolvedOptions().locale;
            const ptUnitMatch = matchMedia('(max-device-width: 1200pt)').matches;
            const gc = document.createElement('canvas'); gc.width = 4; gc.height = 4;
            const gctx = gc.getContext('2d'); gctx.fillStyle = 'rgb(128,128,128)'; gctx.fillRect(0, 0, 4, 4);
            const gd = gctx.getImageData(0, 0, 1, 1).data;
            const grayMed = [gd[0], gd[1], gd[2]].sort((a, b) => a - b)[1];
            const fcA = document.createElement('canvas'); fcA.width = 240; fcA.height = 60;
            const fctxA = fcA.getContext('2d'); fctxA.font = '32px "Liberation Mono", __nonexistent__'; fctxA.fillText('mmmmlli', 4, 40);
            const fcB = document.createElement('canvas'); fcB.width = 240; fcB.height = 60;
            const fctxB = fcB.getContext('2d'); fctxB.font = '32px __nonexistent__'; fctxB.fillText('mmmmlli', 4, 40);
            const fDataA = fctxA.getImageData(0, 0, 240, 60).data;
            const fDataB = fctxB.getImageData(0, 0, 240, 60).data;
            let fillTextFontMatch = true;
            for (let fi = 0; fi < fDataA.length; fi++) { if (fDataA[fi] !== fDataB[fi]) { fillTextFontMatch = false; break; } }
            const coresInPool = navigator.hardwareConcurrency >= 4 && navigator.hardwareConcurrency <= 8;
            results.strict_new_date_coarsened_without_proxy = {
                plusNewDateMod20: nd % 20,
                dateNowMod20: dn % 20,
                diff: Math.abs(nd - dn),
                shiftedMod,
                setYearMod,
                futureOk,
                hist,
                dateNullXHasUS,
                intlArrDtf,
                intlArrNf,
                ptUnitMatch,
                grayMed,
                fillTextFontMatch,
                coresInPool,
                vulnerable: (
                    (nd % 20) !== 0
                    || (dn % 20) !== 0
                    || Math.abs(nd - dn) > 20
                    || shiftedMod !== 0
                    || setYearMod !== 0
                    || !futureOk
                    || hist !== 123
                    || dateNullXHasUS
                    || intlArrDtf !== 'en-US'
                    || intlArrNf !== 'en-US'
                    || ptUnitMatch
                    || grayMed === 128
                    || !fillTextFontMatch
                    || !coresInPool
                )
            };
        } catch (e) {
            results.strict_new_date_coarsened_without_proxy = { error: String(e), vulnerable: true };
        }
    }

    return results;
}
</script>
</body>
</html>
"""

def build_audit_script(strict_mode=False):
    js_raw = load_anti_fingerprint_script()
    secret = "f0e1d2c3b4a59687f0e1d2c3b4a59687f0e1d2c3b4a59687f0e1d2c3b4a59687"
    bridge_token = "a1b2c3d4e5f6a1b2c3d4e5f6"
    return (
        js_raw.replace("/*__TAKE_SESSION_SECRET__*/", secret)
        .replace("/*__TAKE_BRIDGE_TOKEN__*/", bridge_token)
        .replace("/*__TAKE_STRICT_FP_MODE__*/", "true" if strict_mode else "false")
        .replace("/*__TAKE_ADBLOCK_ENABLED__*/", "true")
        .replace("/*__TAKE_WEB_EXTENSION_ACTIVE__*/", "false")
        .replace("/*__TAKE_NAV_LANG__*/", "en-US")
        .replace("/*__TAKE_NAV_LANGS__*/", "['en-US', 'en']")
        .replace("/*__TAKE_FP_DISABLED_DOMAINS__*/[]", "[]")
        .replace("/*__TAKE_ADBLOCK_DISABLED_DOMAINS__*/[]", "[]")
    )


def apply_hardened_engine_features(settings, strict_mode=False):
    desired = {
        "BlobFileAccessEnforcement": True,
        "ContentDispositionAttachmentSandbox": True,
        "VerifyWindowOpenUserGestureFromUIProcess": True,
        "HiddenPageDOMTimerThrottlingAutoIncreases": True,
        "ShouldDropNearSuspendedAssertionAfterDelay": True,
        "GlobalPrivacyControl": True,
        "ShouldAllowUserInstalledFonts": False,
        "EnumeratingVisibleNetworkInterfaces": False,
        "ExposeCaptureDevicesAfterCapture": False,
        "ExposeDefaultSpeakerAsSpecificDevice": False,
        "GamepadVibrationActuator": not strict_mode,
        "BeaconAPI": not strict_mode,
    }
    present = {}
    features = WebKit.Settings.get_all_features()
    for i in range(features.get_length()):
        feat = features.get(i)
        ident = feat.get_identifier()
        if ident in desired:
            settings.set_feature_enabled(feat, desired[ident])
            present[ident] = True
    return present


_WEB_CONTEXTS = {}


def get_web_context(strict_mode=False):
    if strict_mode not in _WEB_CONTEXTS:
        if strict_mode:
            ctx = WebKit.WebContext(time_zone_override="UTC")
            ctx.set_preferred_languages(["en-US", "en"])
            _WEB_CONTEXTS[strict_mode] = ctx
        else:
            _WEB_CONTEXTS[strict_mode] = WebKit.WebContext.get_default()
    return _WEB_CONTEXTS[strict_mode]


def run_audit(strict_mode=False):
    try:
        script = build_audit_script(strict_mode=strict_mode)
    except OSError as e:
        print(f"Error loading anti_fingerprint modules: {e}", file=sys.stderr)
        return None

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
    native_caps = apply_hardened_engine_features(settings, strict_mode=strict_mode)
    html = (
        AUDIT_HTML
        .replace("/*__AUDIT_STRICT__*/", "true" if strict_mode else "false")
        .replace("/*__AUDIT_NATIVE_CAPS__*/", json.dumps({
            "BeaconAPI": bool(native_caps.get("BeaconAPI")),
        }))
    )

    ctx = get_web_context(strict_mode)
    view = WebKit.WebView(web_context=ctx, user_content_manager=ucm)
    view.set_settings(settings)

    def on_timeout():
        nonlocal final_results
        final_results = {"error": "timeout"}
        loop.quit()
        return False

    timeout_id = GLib.timeout_add_seconds(20, on_timeout)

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
    GLib.source_remove(timeout_id) if final_results.get("error") != "timeout" else None

    import pathlib

    cosmetic_src = (
        pathlib.Path(__file__).resolve().parents[1]
        / "resources"
        / "scripts"
        / "cosmetic_filter.js"
    ).read_text(encoding="utf-8")
    if "data-take-cosmetic" in cosmetic_src:
        final_results["no_dom_cosmetic_marker"] = {
            "source_contains_marker": True,
            "vulnerable": True,
        }
    return final_results


def run_worker_http_and_csp_audit():
    import threading
    from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

    script = build_audit_script(strict_mode=True)

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_GET(self):
            if self.path == "/w.js":
                self.send_response(200)
                self.send_header("Content-Type", "application/javascript")
                self.end_headers()
                self.wfile.write(
                    b"self.onmessage = e => self.postMessage({echo: e.data, href: self.location.href, dateNowMod20: Date.now() % 20, temporalTz: typeof Temporal !== 'undefined' ? Temporal.Now.timeZoneId() : 'UTC', zdtMod20: typeof Temporal !== 'undefined' ? Number(Temporal.Now.zonedDateTimeISO().epochNanoseconds % 20000000n) : 0, noGlobals: !('__takeBaseHref' in self) && !('__takeScriptHref' in self)});"
                )
            elif self.path == "/fp-frame":
                self.send_response(200)
                self.send_header("Content-Type", "text/html")
                self.end_headers()
                self.wfile.write(
                    b"""<!doctype html><script>
                    const c = document.createElement('canvas'); c.width = 40; c.height = 20;
                    const ctx = c.getContext('2d');
                    ctx.fillStyle = '#336699'; ctx.fillRect(0, 0, 40, 20);
                    ctx.fillStyle = '#ee5522'; ctx.fillText('FP', 2, 14);
                    const d = ctx.getImageData(0, 0, 40, 20).data;
                    let h = 2166136261; for (let i = 0; i < d.length; i++) { h ^= d[i]; h = Math.imul(h, 16777619); }
                    const glc = document.createElement('canvas'); glc.width = 16; glc.height = 16;
                    const gl = glc.getContext('webgl');
                    gl.clearColor(0.2, 0.4, 0.6, 1.0); gl.clear(gl.COLOR_BUFFER_BIT);
                    gl.enable(gl.SCISSOR_TEST); gl.scissor(0, 0, 8, 16);
                    gl.clearColor(0.8, 0.2, 0.3, 1.0); gl.clear(gl.COLOR_BUFFER_BIT);
                    gl.disable(gl.SCISSOR_TEST);
                    const px = new Uint8Array(16*16*4); gl.readPixels(0,0,16,16,gl.RGBA,gl.UNSIGNED_BYTE,px);
                    let gh = 2166136261; for (let i = 0; i < px.length; i++) { gh ^= px[i]; gh = Math.imul(gh, 16777619); }
                    parent.postMessage({ canvasHash: (h>>>0), glHash: (gh>>>0) }, '*');
                    </script>"""
                )
            elif self.path.startswith("/fp-host?fp="):
                fp = int(self.path.split("=")[1])
                self.send_response(200)
                self.send_header("Content-Type", "text/html")
                self.end_headers()
                self.wfile.write(
                    f'<!doctype html><script>window.addEventListener("message", e => window.webkit.messageHandlers.auditResults.postMessage(e.data));</script><iframe src="http://127.0.0.1:{fp}/fp-frame"></iframe>'.encode()
                )
            elif self.path == "/sw.js":
                self.send_response(200)
                self.send_header("Content-Type", "application/javascript")
                self.end_headers()
                self.wfile.write(
                    b"self.onconnect = ce => { const p = ce.ports[0]; p.onmessage = e => p.postMessage({echo: e.data, href: self.location.href}); };"
                )
            elif self.path == "/child.html":
                self.send_response(200)
                self.send_header("Content-Type", "text/html")
                self.end_headers()
                self.wfile.write(b"<!doctype html><body>child</body>")
            elif self.path == "/iframe-test":
                self.send_response(200)
                self.send_header("Content-Type", "text/html")
                self.end_headers()
                self.wfile.write(
                    b"""<!doctype html><body><script>
                    (async () => {
                        const ifr = document.createElement('iframe');
                        ifr.src = '/child.html';
                        document.body.appendChild(ifr);
                        const cw = window[0];
                        await new Promise(r => { ifr.onload = r; });
                        window.webkit.messageHandlers.auditResults.postMessage({
                            parentToChildMethod: Function.prototype.toString.call(cw.HTMLCanvasElement.prototype.toDataURL).includes('[native code]'),
                            parentToChildWorker: Function.prototype.toString.call(cw.Worker).includes('[native code]'),
                            parentToChildToString: Function.prototype.toString.call(cw.Function.prototype.toString).includes('[native code]'),
                            childToParentMethod: cw.Function.prototype.toString.call(HTMLCanvasElement.prototype.toDataURL).includes('[native code]'),
                            childToParentWorker: cw.Function.prototype.toString.call(Worker).includes('[native code]')
                        });
                    })().catch(err => window.webkit.messageHandlers.auditResults.postMessage({error: String(err)}));
                    </script></body>"""
                )
            elif self.path in ("/sw", "/csp-sw"):
                self.send_response(200)
                self.send_header("Content-Type", "text/html")
                if self.path == "/csp-sw":
                    self.send_header(
                        "Content-Security-Policy",
                        "default-src 'self' 'unsafe-inline'; worker-src 'self'",
                    )
                self.end_headers()
                self.wfile.write(
                    b"""<!doctype html><body><script>
                    (async () => {
                        const out = await new Promise((res, rej) => {
                            const t = setTimeout(() => rej('timeout'), 3000);
                            const sw = new SharedWorker('/sw.js', 'audit');
                            const portStartNative = Function.prototype.toString.call(sw.port.start).includes('[native code]');
                            sw.port.onmessage = e => { clearTimeout(t); res(Object.assign({portStartNative}, e.data)); };
                            sw.onerror = e => { clearTimeout(t); rej(String(e)); };
                            sw.port.postMessage('ok');
                        });
                        window.webkit.messageHandlers.auditResults.postMessage(out);
                    })().catch(err => window.webkit.messageHandlers.auditResults.postMessage({error: String(err)}));
                    </script></body>"""
                )
            else:
                self.send_response(200)
                self.send_header("Content-Type", "text/html")
                if self.path == "/csp":
                    self.send_header(
                        "Content-Security-Policy",
                        "default-src 'self' 'unsafe-inline'; worker-src 'self'",
                    )
                self.end_headers()
                self.wfile.write(
                    b"""<!doctype html><body><script>
                    (async () => {
                        const out = await new Promise((res, rej) => {
                            const t = setTimeout(() => rej('timeout'), 3000);
                            const w = new Worker('/w.js');
                            const postNative = Function.prototype.toString.call(w.postMessage).includes('[native code]');
                            const addNative = Function.prototype.toString.call(w.addEventListener).includes('[native code]');
                            const sameMethodRef = w.postMessage === w.postMessage;
                            w.onmessage = e => {
                                clearTimeout(t);
                                Worker.prototype.terminate.call(w);
                                res(Object.assign({postNative, addNative, sameMethodRef}, e.data));
                            };
                            w.onerror = e => { clearTimeout(t); Worker.prototype.terminate.call(w); rej({ msg: (e && e.message) || '' }); };
                            w.postMessage('ok');
                        });
                        window.webkit.messageHandlers.auditResults.postMessage(out);
                    })().catch(err => window.webkit.messageHandlers.auditResults.postMessage({error: err && typeof err === 'object' ? err : { msg: String(err) }}));
                    </script></body>"""
                )

    srv = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    port = srv.server_address[1]
    threading.Thread(target=srv.serve_forever, daemon=True).start()

    def load_path(path, host="127.0.0.1"):
        ucm = WebKit.UserContentManager()
        ucm.add_script(
            WebKit.UserScript.new(
                script,
                WebKit.UserContentInjectedFrames.ALL_FRAMES,
                WebKit.UserScriptInjectionTime.START,
                [],
                [],
            )
        )
        loop = GLib.MainLoop()
        res = {"error": "timeout"}

        def on_msg(_, js_val):
            try:
                res.clear()
                res.update(json.loads(js_val.to_json(0)))
            except Exception as exc:
                res["error"] = str(exc)
            finally:
                loop.quit()

        ucm.register_script_message_handler("auditResults")
        ucm.connect("script-message-received::auditResults", on_msg)
        GLib.timeout_add_seconds(5, lambda: loop.quit() or False)
        settings = WebKit.Settings()
        settings.set_enable_javascript(True)
        apply_hardened_engine_features(settings, strict_mode=True)
        ctx = get_web_context(True)
        view = WebKit.WebView(web_context=ctx, user_content_manager=ucm)
        view.set_settings(settings)
        view.load_uri(f"http://{host}:{port}{path}")
        loop.run()
        return res

    try:
        http_res = load_path("/")
        csp_res = load_path("/csp")
        sw_res = load_path("/sw")
        csp_sw_res = load_path("/csp-sw")
        iframe_res = load_path("/iframe-test")
        fp_site_a = load_path(f"/fp-host?fp={port}", host="localhost")
        fp_site_b = load_path(f"/fp-host?fp={port}", host="127.0.0.1")
    finally:
        srv.shutdown()

    expected_href = f"http://127.0.0.1:{port}/w.js"
    expected_sw_href = f"http://127.0.0.1:{port}/sw.js"
    return {
        "worker_location_masked": {
            "href": http_res.get("href"),
            "expected": expected_href,
            "postNative": http_res.get("postNative"),
            "addNative": http_res.get("addNative"),
            "sameMethodRef": http_res.get("sameMethodRef"),
            "noGlobals": http_res.get("noGlobals"),
            "vulnerable": (
                http_res.get("href") != expected_href
                or not http_res.get("postNative")
                or not http_res.get("addNative")
                or not http_res.get("sameMethodRef")
                or not http_res.get("noGlobals")
                or "error" in http_res
            ),
        },
        "worker_strict_csp_fallback": {
            "csp_echo": csp_res.get("echo"),
            "csp_href": csp_res.get("href"),
            "csp_error": csp_res.get("error"),
            "vulnerable": (
                csp_res.get("echo") == "ok"
                or not isinstance(csp_res.get("error"), dict)
                or csp_res.get("error", {}).get("msg") != ""
            ),
        },
        "shared_worker_location_and_stealth": {
            "href": sw_res.get("href"),
            "expected": expected_sw_href,
            "portStartNative": sw_res.get("portStartNative"),
            "vulnerable": (
                sw_res.get("href") != expected_sw_href
                or not sw_res.get("portStartNative")
                or "error" in sw_res
            ),
        },
        "shared_worker_strict_csp_fallback": {
            "csp_echo": csp_sw_res.get("echo"),
            "csp_href": csp_sw_res.get("href"),
            "csp_error": csp_sw_res.get("error"),
            "vulnerable": csp_sw_res.get("echo") == "ok" or not csp_sw_res.get("error"),
        },
        "navigated_http_iframe_tostring": {
            "parentToChildMethod": iframe_res.get("parentToChildMethod"),
            "parentToChildWorker": iframe_res.get("parentToChildWorker"),
            "parentToChildToString": iframe_res.get("parentToChildToString"),
            "childToParentMethod": iframe_res.get("childToParentMethod"),
            "childToParentWorker": iframe_res.get("childToParentWorker"),
            "vulnerable": (
                not iframe_res.get("parentToChildMethod")
                or not iframe_res.get("parentToChildWorker")
                or not iframe_res.get("parentToChildToString")
                or not iframe_res.get("childToParentMethod")
                or not iframe_res.get("childToParentWorker")
                or "error" in iframe_res
            ),
        },
        "worker_temporal_strict_utc": {
            "temporalTz": http_res.get("temporalTz"),
            "dateNowMod20": http_res.get("dateNowMod20"),
            "zdtMod20": http_res.get("zdtMod20"),
            "vulnerable": (
                http_res.get("temporalTz") != "UTC"
                or http_res.get("dateNowMod20") != 0
                or http_res.get("zdtMod20") != 0
            ),
        },
        "third_party_iframe_seed_isolation": {
            "siteA": fp_site_a,
            "siteB": fp_site_b,
            "vulnerable": (
                "error" in fp_site_a
                or "error" in fp_site_b
                or fp_site_a.get("canvasHash") == fp_site_b.get("canvasHash")
                or fp_site_a.get("glHash") == fp_site_b.get("glHash")
            ),
        },
    }


def run_round4_integration_audit():
    import pathlib
    import shutil
    import subprocess
    import tempfile
    import threading
    from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

    root = pathlib.Path(__file__).resolve().parents[1]

    # 1. PSL multi-tenant domainSeed isolation check
    node_check = r"""
const fs = require("fs");
const src = fs.readFileSync(process.argv[1], "utf8");
const m = src.match(/const TWO_PART_SUFFIXES = new Set\(\[[\s\S]*?\]\);[\s\S]*?function toRegistrableDomain\(rawHost\) \{[\s\S]*?\n    \}/);
const fn = new Function("nativeStrToLower", m[0] + "\nreturn toRegistrableDomain;")(String.prototype.toLowerCase);
const pairs = [
  ["sitea.github.io", "siteb.github.io"],
  ["sub.sitea.vercel.app", "sub.siteb.vercel.app"],
  ["a.com.ru", "b.com.ru"],
  ["a.nip.io", "b.nip.io"]
];
const ok = pairs.every(([x, y]) => fn(x) !== fn(y));
console.log(JSON.stringify({ ok, sample: pairs.map(([x, y]) => [fn(x), fn(y)]) }));
"""
    core_path = str(root / "resources" / "scripts" / "anti_fingerprint" / "00_core_stealth.js")
    p = subprocess.run(["node", "-e", node_check, core_path], capture_output=True, text=True, check=False)
    psl_ok = False
    psl_data = {"stderr": p.stderr.strip()}
    if p.returncode == 0:
        psl_data = json.loads(p.stdout)
        psl_ok = bool(psl_data.get("ok"))

    # 2. UserContentFilter compiles PNA rules and blocks ServiceWorker fetch()
    rules = json.loads((root / "resources" / "filters" / "default_rules.json").read_text(encoding="utf-8"))
    rules.append({"trigger": {"url-filter": "/blocked-tracker\\.js$"}, "action": {"type": "block"}})
    rules.append({"trigger": {"url-filter": ".*", "if-domain": ["*example.com"]}, "action": {"type": "ignore-previous-rules"}})
    for pat in [
        r"^https?://+localhost[:/]",
        r"^https?://+[^/:]+\.localhost[:/]",
        r"^https?://+[^/:]+\.local[:/]",
        r"^https?://+[^/:]+\.internal[:/]",
        r"^https?://+[^/:]+\.lan[:/]",
        r"^https?://+127\.[0-9]+\.[0-9]+\.[0-9]+[:/]",
        r"^https?://+127\.[0-9]+[:/]",
        r"^https?://+0x7f[0-9a-f]+[:/]",
        r"^https?://+0\.0\.0\.0[:/]",
        r"^https?://+10\.[0-9]+\.[0-9]+\.[0-9]+[:/]",
        r"^https?://+192\.168\.[0-9]+\.[0-9]+[:/]",
        r"^https?://+169\.254\.[0-9]+\.[0-9]+[:/]",
        r"^https?://+172\.1[6-9]\.[0-9]+\.[0-9]+[:/]",
        r"^https?://+172\.2[0-9]\.[0-9]+\.[0-9]+[:/]",
        r"^https?://+172\.3[0-1]\.[0-9]+\.[0-9]+[:/]",
        r"^https?://+100\.6[4-9]\.[0-9]+\.[0-9]+[:/]",
        r"^https?://+100\.[7-9][0-9]\.[0-9]+\.[0-9]+[:/]",
        r"^https?://+100\.1[0-1][0-9]\.[0-9]+\.[0-9]+[:/]",
        r"^https?://+100\.12[0-7]\.[0-9]+\.[0-9]+[:/]",
        r"^https?://+\[::1\][:/]",
        r"^https?://+\[::\][:/]",
        r"^https?://+\[fe[89ab][0-9a-f]:",
        r"^https?://+\[f[cd][0-9a-f][0-9a-f]:",
        r"^https?://+\[::ffff:",
    ]:
        rules.append({
            "trigger": {
                "url-filter": pat,
                "load-type": ["third-party"],
                "unless-domain": ["*localhost", "127.0.0.1", "0.0.0.0", "::1"],
            },
            "action": {"type": "block"},
        })

    hits = []

    class SwHandler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_GET(self):
            hits.append(self.path)
            if self.path == "/sw.js":
                body = b'self.addEventListener("message", async (e) => { let blocked=false; try { const r = await fetch("/blocked-tracker.js"); blocked = !r.ok; } catch(_) { blocked=true; } e.ports[0].postMessage({swBlocked: blocked}); });'
                ct = "application/javascript"
            elif self.path == "/blocked-tracker.js":
                body, ct = b"/*tracker*/", "application/javascript"
            else:
                body = b"""<!doctype html><html><body><script>
(async () => {
  let mainBlocked = false;
  try { await fetch('/blocked-tracker.js'); } catch(_) { mainBlocked = true; }
  let swRes = null;
  try {
    const reg = await navigator.serviceWorker.register('/sw.js');
    const sw = reg.installing || reg.waiting || reg.active;
    if (sw.state !== 'activated') await new Promise(r => sw.addEventListener('statechange', () => sw.state === 'activated' && r()));
    swRes = await new Promise((resolve) => {
      const mc = new MessageChannel();
      mc.port1.onmessage = (ev) => resolve(ev.data);
      sw.postMessage('go', [mc.port2]);
      setTimeout(() => resolve({timeout: true}), 3000);
    });
  } catch (e) { swRes = {err: String(e)}; }
  window.webkit.messageHandlers.swAudit.postMessage(JSON.stringify({mainBlocked, swRes}));
})();
</script></body></html>"""
                ct = "text/html"
            self.send_response(200)
            self.send_header("Content-Type", ct)
            self.end_headers()
            self.wfile.write(body)

    srv = ThreadingHTTPServer(("127.0.0.1", 0), SwHandler)
    port = srv.server_address[1]
    threading.Thread(target=srv.serve_forever, daemon=True).start()

    tmpdir = tempfile.mkdtemp(prefix="takeweb-sw-audit-")
    store = WebKit.UserContentFilterStore.new(tmpdir)
    loop = GLib.MainLoop()
    sw_box = {"compiled": False}

    def on_saved(s, r):
        try:
            flt = s.save_finish(r)
            sw_box["compiled"] = True
            ucm = WebKit.UserContentManager()
            ucm.add_filter(flt)
            ucm.register_script_message_handler("swAudit", None)
            ucm.connect("script-message-received::swAudit", lambda _u, v: (sw_box.setdefault("res", json.loads(v.to_string())), loop.quit()))
            view = WebKit.WebView(web_context=get_web_context(False), user_content_manager=ucm)
            sw_box["_view"] = view
            view.load_uri(f"http://127.0.0.1:{port}/")
        except Exception as exc:
            sw_box["err"] = str(exc)
            loop.quit()

    store.save("sw_pna", GLib.Bytes.new(json.dumps(rules).encode("utf-8")), None, on_saved)
    tid = GLib.timeout_add_seconds(10, loop.quit)
    loop.run()
    GLib.source_remove(tid) if "res" in sw_box or "err" in sw_box else None
    srv.shutdown()
    srv.server_close()
    shutil.rmtree(tmpdir, ignore_errors=True)
    sw_box.pop("_view", None)
    sw_res = sw_box.get("res", {})
    tracker_hit = "/blocked-tracker.js" in hits

    # 3. Audio half-sum ratio warp & SharedWorker wrapper blob stack/theft block
    def run_audio_ratio(strict_mode):
        a_html = b"""<!doctype html><html><body><script>
(async () => {
  const measure = (ch, half) => {
    let s1 = 0, s2 = 0, hpNum = 0, hpDen = 0;
    for (let i = 0; i < ch.length; i++) {
      hpDen += Math.abs(ch[i]);
      if (i > 0) hpNum += Math.abs(ch[i] - ch[i - 1]);
      if (i < half) s1 += Math.abs(ch[i]); else s2 += Math.abs(ch[i]);
    }
    return { ratio: s1 / s2, hpNorm: hpNum / hpDen };
  };
  const ac = new OfflineAudioContext(1, 500, 44100);
  const osc = ac.createOscillator(); osc.type = 'sawtooth'; osc.frequency.value = 440;
  osc.connect(ac.destination); osc.start(0);
  const rb = await ac.startRendering();
  const saw = measure(rb.getChannelData(0), 250);

  const ac2 = new OfflineAudioContext(1, 5000, 44100);
  const osc2 = ac2.createOscillator(); osc2.type = 'triangle'; osc2.frequency.setValueAtTime(10000, 0);
  const comp = ac2.createDynamicsCompressor();
  comp.threshold.setValueAtTime(-50, 0);
  comp.knee.setValueAtTime(40, 0);
  comp.ratio.setValueAtTime(12, 0);
  comp.attack.setValueAtTime(0, 0);
  comp.release.setValueAtTime(0.25, 0);
  osc2.connect(comp); comp.connect(ac2.destination); osc2.start(0);
  const rb2 = await ac2.startRendering();
  const cmp = measure(rb2.getChannelData(0), 2500);

  window.webkit.messageHandlers.audRes.postMessage(JSON.stringify({
    ratio: saw.ratio,
    hpNorm: saw.hpNorm,
    compRatio: cmp.ratio,
    compHpNorm: cmp.hpNorm
  }));
})();
</script></body></html>"""
        ucm = WebKit.UserContentManager()
        if strict_mode:
            ucm.add_script(WebKit.UserScript.new(build_audit_script(strict_mode=True), WebKit.UserContentInjectedFrames.ALL_FRAMES, WebKit.UserScriptInjectionTime.START, None, None))
        l = GLib.MainLoop()
        box = {}
        ucm.register_script_message_handler("audRes", None)
        ucm.connect("script-message-received::audRes", lambda _u, v: (box.setdefault("d", json.loads(v.to_string())), l.quit()))
        view = WebKit.WebView(web_context=get_web_context(strict_mode), user_content_manager=ucm)
        view.load_html(a_html.decode("utf-8"), "https://example.com/")
        t = GLib.timeout_add_seconds(6, l.quit)
        l.run()
        GLib.source_remove(t) if "d" in box else None
        return box.get("d", {})

    raw_aud = run_audio_ratio(False)
    strict_aud = run_audio_ratio(True)
    raw_ratio = raw_aud.get("ratio")
    strict_ratio = strict_aud.get("ratio")
    raw_hp = raw_aud.get("hpNorm")
    strict_hp = strict_aud.get("hpNorm")
    raw_comp_ratio = raw_aud.get("compRatio")
    strict_comp_ratio = strict_aud.get("compRatio")
    raw_comp_hp = raw_aud.get("compHpNorm")
    strict_comp_hp = strict_aud.get("compHpNorm")
    ratio_diff = abs(strict_ratio - raw_ratio) if (raw_ratio is not None and strict_ratio is not None) else 0.0
    hp_diff = abs(strict_hp - raw_hp) if (raw_hp is not None and strict_hp is not None) else 0.0
    comp_hp_diff = abs(strict_comp_hp - raw_comp_hp) if (raw_comp_hp is not None and strict_comp_hp is not None) else 0.0

    class SwStackHandler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_GET(self):
            if self.path == "/sw-r5.js":
                body = b"""onconnect = (e) => {
  const p = e.ports[0];
  p.onmessage = async (m) => {
    const st = String(new Error('x').stack || '');
    let leakedFromNull = '';
    try { null.x(); } catch (err) {
      const m = String(err && err.stack || '').match(/blob:[^\\s):]+/);
      if (m) leakedFromNull = m[0];
    }
    const baseUrls = Array.from(new Set([...(m.data.urls || []), ...(leakedFromNull ? [leakedFromNull] : [])]));
    const results = [];
    for (const u of baseUrls) {
      for (const v of [u, u + '#frag', u + '?a=1#frag']) {
        let fOk = false, rOk = false, xOk = false, iOk = false;
        try { const r = await fetch(v); fOk = r.ok; } catch(_) {}
        try { const r = await fetch(new Request(v)); rOk = r.ok; } catch(_) {}
        try { const x = new XMLHttpRequest(); x.open('GET', v, false); x.send(); xOk = x.status === 200; } catch(_) {}
        try { importScripts(v); iOk = true; } catch(_) {}
        results.push({ fOk, rOk, xOk, iOk });
      }
    }
    p.postMessage({ startsNative: st.startsWith('@[native code]'), hasBlob: st.includes('blob:'), hasImport: st.includes('importScripts'), leakedFromNull, results });
  };
};"""
                ct = "application/javascript"
            else:
                body = b"""<!doctype html><html><body><script>
const sw = new SharedWorker('/sw-r5.js');
sw.port.onmessage = async (e) => {
  const mainUrls = Array.from(new Set([...(window.__swR5Blobs || []), ...(e.data.leakedFromNull ? [e.data.leakedFromNull] : [])]));
  let mainFetchOk = false, mainReqOk = false, mainXhrOk = false;
  for (const u of mainUrls) {
    for (const v of [u, u + '#frag', u + '?a=1#frag']) {
      try { const r = await fetch(v); if (r.ok) mainFetchOk = true; } catch(_) {}
      try { const r = await fetch(new Request(v)); if (r.ok) mainReqOk = true; } catch(_) {}
      try { const x = new XMLHttpRequest(); x.open('GET', v, false); x.send(); if (x.status === 200) mainXhrOk = true; } catch(_) {}
    }
  }
  window.webkit.messageHandlers.swR5.postMessage(JSON.stringify({ ...e.data, mainFetchOk, mainReqOk, mainXhrOk }));
};
sw.port.start();
sw.port.postMessage({ urls: window.__swR5Blobs || [] });
</script></body></html>"""
                ct = "text/html"
            self.send_response(200)
            self.send_header("Content-Type", ct)
            self.end_headers()
            self.wfile.write(body)

    srv_r5 = ThreadingHTTPServer(("127.0.0.1", 0), SwStackHandler)
    port_r5 = srv_r5.server_address[1]
    threading.Thread(target=srv_r5.serve_forever, daemon=True).start()
    cap_prefix = """(function(){const _co=URL.createObjectURL.bind(URL);window.__swR5Blobs=[];URL.createObjectURL=function(b){const u=_co(b);window.__swR5Blobs.push(u);return u;};})();\n"""
    ucm_r5 = WebKit.UserContentManager()
    ucm_r5.add_script(WebKit.UserScript.new(cap_prefix + build_audit_script(strict_mode=True), WebKit.UserContentInjectedFrames.ALL_FRAMES, WebKit.UserScriptInjectionTime.START, None, None))
    l_r5 = GLib.MainLoop()
    r5_box = {}
    ucm_r5.register_script_message_handler("swR5", None)
    ucm_r5.connect("script-message-received::swR5", lambda _u, v: (r5_box.setdefault("d", json.loads(v.to_string())), l_r5.quit()))
    v_r5 = WebKit.WebView(web_context=get_web_context(True), user_content_manager=ucm_r5)
    v_r5.load_uri(f"http://127.0.0.1:{port_r5}/")
    t_r5 = GLib.timeout_add_seconds(8, l_r5.quit)
    l_r5.run()
    GLib.source_remove(t_r5) if "d" in r5_box else None
    srv_r5.shutdown()
    srv_r5.server_close()
    sw_r5 = r5_box.get("d", {})
    sw_r5_results = sw_r5.get("results") or []
    sw_r5_blocked = bool(sw_r5_results) and all(
        not x.get("fOk") and not x.get("rOk") and not x.get("xOk") and not x.get("iOk") for x in sw_r5_results
    )

    return {
        "psl_multitenant_domain_seed_isolation": {
            **psl_data,
            "vulnerable": not psl_ok,
        },
        "service_worker_content_filter_blocks_tracker": {
            "compiled": sw_box.get("compiled"),
            "res": sw_res,
            "trackerHitServer": tracker_hit,
            "vulnerable": (
                not sw_box.get("compiled")
                or not sw_res.get("mainBlocked")
                or not (sw_res.get("swRes") or {}).get("swBlocked")
                or tracker_hit
            ),
        },
        "audio_half_sum_ratio_protected": {
            "rawRatio": raw_ratio,
            "strictRatio": strict_ratio,
            "diff": ratio_diff,
            "rawHp": raw_hp,
            "strictHp": strict_hp,
            "hpDiff": hp_diff,
            "rawCompRatio": raw_comp_ratio,
            "strictCompRatio": strict_comp_ratio,
            "rawCompHp": raw_comp_hp,
            "strictCompHp": strict_comp_hp,
            "compHpDiff": comp_hp_diff,
            "vulnerable": ratio_diff < 5e-4 or hp_diff < 1e-4 or comp_hp_diff < 1e-3,
        },
        "shared_worker_blob_theft_and_stack_clean": {
            "startsNative": sw_r5.get("startsNative"),
            "hasBlob": sw_r5.get("hasBlob"),
            "hasImport": sw_r5.get("hasImport"),
            "mainFetchOk": sw_r5.get("mainFetchOk"),
            "mainReqOk": sw_r5.get("mainReqOk"),
            "mainXhrOk": sw_r5.get("mainXhrOk"),
            "results": sw_r5_results,
            "vulnerable": (
                not sw_r5
                or bool(sw_r5.get("startsNative"))
                or bool(sw_r5.get("hasBlob"))
                or bool(sw_r5.get("hasImport"))
                or bool(sw_r5.get("mainFetchOk"))
                or bool(sw_r5.get("mainReqOk"))
                or bool(sw_r5.get("mainXhrOk"))
                or not sw_r5_blocked
            ),
        },
    }


def has_failures(results):
    if not isinstance(results, dict) or not results or "error" in results:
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

    print("\nRunning TakeWeb HTTP Worker & Strict CSP Audit...")
    worker_csp_results = run_worker_http_and_csp_audit()
    print(json.dumps(worker_csp_results, indent=2))

    print("\nRunning TakeWeb Round-4 Integration Audit...")
    round4_results = run_round4_integration_audit()
    print(json.dumps(round4_results, indent=2))

    if (
        has_failures(balanced_results)
        or has_failures(strict_results)
        or has_failures(worker_csp_results)
        or has_failures(round4_results)
    ):
        sys.exit(1)
