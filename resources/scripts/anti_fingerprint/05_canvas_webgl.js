    // --- 6. Canvas Fingerprinting Protection (Non-Destructive) ---
    // Perturbs 2D getImageData and exported snapshots using deterministic per-pixel
    // coordinate-anchored noise on a copy, never mutating live <canvas> contents.
    let origGetImageData = null;
    let origPutImageData = null;
    let origOffscreenGetImageData = null;
    let origOffscreenPutImageData = null;

    function hashPixelCoord(domainSeed, absX, absY) {
        let h = (domainSeed ^ nativeImul(absX | 0, 0x9E3779B1) ^ nativeImul(absY | 0, 0x85EBCA77)) >>> 0;
        h ^= h >>> 16;
        h = nativeImul(h, 0x7FEB352D);
        h ^= h >>> 15;
        h = nativeImul(h, 0x846CA68B);
        h ^= h >>> 16;
        return h >>> 0;
    }

    function applyRgbaPixelNoise(data, domainSeed, width, height, offsetX, offsetY, haloData, haloW, haloH, haloX, haloY) {
        const len = data.length;
        const totalPixels = nativeFloor(len / 4);
        if (totalPixels <= 0) return false;
        const w = (typeof width === 'number' && width > 0) ? (width | 0) : totalPixels;
        const h = (typeof height === 'number' && height > 0) ? (height | 0) : 1;
        const ox = offsetX | 0;
        const oy = offsetY | 0;
        const maxRows = nativeMin(h, nativeFloor((totalPixels + w - 1) / w));
        if (haloData && haloW > 0 && haloH > 0) {
            const hw = haloW | 0;
            const hh = haloH | 0;
            const hx = haloX | 0;
            const hy = haloY | 0;
            let modified = false;
            for (let py = 0; py < maxRows; py++) {
                const absY = oy + py;
                const ry = absY - hy;
                if (ry < 0 || ry >= hh) continue;
                const rowBase = py * w;
                const rowLimit = nativeMin(w, totalPixels - rowBase);
                const haloRowBase = ry * hw;
                for (let px = 0; px < rowLimit; px++) {
                    const absX = ox + px;
                    const rx = absX - hx;
                    if (rx < 0 || rx >= hw) continue;
                    const hi = (haloRowBase + rx) * 4;
                    const r = haloData[hi];
                    const g = haloData[hi + 1];
                    const b = haloData[hi + 2];
                    const a = haloData[hi + 3];
                    if ((r | g | b | a) === 0) continue;
                    let differs = false;
                    if (rx > 0) {
                        const ni = hi - 4;
                        if (haloData[ni] !== r || haloData[ni + 1] !== g || haloData[ni + 2] !== b || haloData[ni + 3] !== a) differs = true;
                    }
                    if (!differs && rx + 1 < hw) {
                        const ni = hi + 4;
                        if (haloData[ni] !== r || haloData[ni + 1] !== g || haloData[ni + 2] !== b || haloData[ni + 3] !== a) differs = true;
                    }
                    if (!differs && ry > 0) {
                        const ni = hi - hw * 4;
                        if (haloData[ni] !== r || haloData[ni + 1] !== g || haloData[ni + 2] !== b || haloData[ni + 3] !== a) differs = true;
                    }
                    if (!differs && ry + 1 < hh) {
                        const ni = hi + hw * 4;
                        if (haloData[ni] !== r || haloData[ni + 1] !== g || haloData[ni + 2] !== b || haloData[ni + 3] !== a) differs = true;
                    }
                    if (!differs) continue;
                    const pixelIdx = (rowBase + px) * 4;
                    const hv = hashPixelCoord(domainSeed, absX, absY);
                    const channel = pixelIdx + ((hv >>> 1) % 3);
                    const delta = (hv & 1) ? 1 : -1;
                    const next = data[channel] + delta;
                    data[channel] = next < 0 ? 0 : (next > 255 ? 255 : next);
                    modified = true;
                }
            }
            return modified;
        }
        if (totalPixels === 1) {
            return false;
        }
        const edgeFlags = new Uint8Array(totalPixels);
        let hasEdge = false;
        for (let py = 0; py < maxRows; py++) {
            const rowBase = py * w;
            const rowLimit = nativeMin(w, totalPixels - rowBase);
            for (let px = 0; px < rowLimit; px++) {
                const p = rowBase + px;
                const i = p * 4;
                const r = data[i];
                const g = data[i + 1];
                const b = data[i + 2];
                const a = data[i + 3];
                if ((r | g | b | a) === 0) continue;
                let differs = false;
                if (px > 0) {
                    const ni = i - 4;
                    if (data[ni] !== r || data[ni + 1] !== g || data[ni + 2] !== b || data[ni + 3] !== a) differs = true;
                }
                if (!differs && px + 1 < rowLimit) {
                    const ni = i + 4;
                    if (data[ni] !== r || data[ni + 1] !== g || data[ni + 2] !== b || data[ni + 3] !== a) differs = true;
                }
                if (!differs && py > 0) {
                    const np = p - w;
                    if (np < totalPixels) {
                        const ni = np * 4;
                        if (data[ni] !== r || data[ni + 1] !== g || data[ni + 2] !== b || data[ni + 3] !== a) differs = true;
                    }
                }
                if (!differs && py + 1 < maxRows) {
                    const np = p + w;
                    if (np < totalPixels) {
                        const ni = np * 4;
                        if (data[ni] !== r || data[ni + 1] !== g || data[ni + 2] !== b || data[ni + 3] !== a) differs = true;
                    }
                }
                if (differs) {
                    edgeFlags[p] = 1;
                    hasEdge = true;
                }
            }
        }
        if (!hasEdge) return false;
        let modified = false;
        for (let py = 0; py < maxRows; py++) {
            const absY = oy + py;
            const rowBase = py * w;
            const rowLimit = nativeMin(w, totalPixels - rowBase);
            for (let px = 0; px < rowLimit; px++) {
                const p = rowBase + px;
                if (!edgeFlags[p]) continue;
                const pixelIdx = p * 4;
                const hv = hashPixelCoord(domainSeed, ox + px, absY);
                const channel = pixelIdx + ((hv >>> 1) % 3);
                const delta = (hv & 1) ? 1 : -1;
                const next = data[channel] + delta;
                data[channel] = next < 0 ? 0 : (next > 255 ? 255 : next);
                modified = true;
            }
        }
        return modified;
    }

    function wrapGetImageData(origFn) {
        return function(sx, sy, sw, sh, settings) {
            const imgData = origFn.apply(this, arguments);
            try {
                const data = imgData && imgData.data;
                const canvasEl = this.canvas;
                const isTinyCanary = Boolean(canvasEl && (canvasEl.width <= 0 || canvasEl.height <= 0));
                if (data && !isTinyCanary) {
                    const dw = imgData.width || nativeAbs(sw | 0) || 1;
                    const dh = imgData.height || nativeAbs(sh | 0) || 1;
                    const rawSx = sx | 0;
                    const rawSy = sy | 0;
                    const rawSw = sw | 0;
                    const rawSh = sh | 0;
                    const nx = rawSw < 0 ? (rawSx + rawSw) : rawSx;
                    const ny = rawSh < 0 ? (rawSy + rawSh) : rawSy;
                    let modified = false;
                    let usedHalo = false;
                    if (canvasEl && canvasEl.width > 0 && canvasEl.height > 0) {
                        const hx0 = nativeMax(0, nx - 1);
                        const hy0 = nativeMax(0, ny - 1);
                        const hx1 = nativeMin(canvasEl.width, nx + dw + 1);
                        const hy1 = nativeMin(canvasEl.height, ny + dh + 1);
                        const hw = hx1 - hx0;
                        const hh = hy1 - hy0;
                        if (hw > 0 && hh > 0 && hw * hh <= 1048576) {
                            const haloImg = origFn.call(this, hx0, hy0, hw, hh);
                            if (haloImg && haloImg.data) {
                                modified = applyRgbaPixelNoise(data, getDomainSeed(), dw, dh, nx, ny, haloImg.data, hw, hh, hx0, hy0);
                                usedHalo = true;
                            }
                        }
                    }
                    if (!usedHalo) {
                        modified = applyRgbaPixelNoise(data, getDomainSeed(), dw, dh, nx, ny);
                    }
                    if (modified) {
                        recordDefense('canvas', 1);
                    }
                }
            } catch (_) {}
            return imgData;
        };
    }

    function createPerturbedCanvasClone(sourceCanvas, c2dOrigGet, c2dOrigPut) {
        if (!sourceCanvas || sourceCanvas.width <= 0 || sourceCanvas.height <= 0) return null;
        const readFn2d = c2dOrigGet || origGetImageData;
        if (!readFn2d) return null;
        try {
            const isOffscreen = Boolean(NativeOffscreenCanvas && sourceCanvas instanceof NativeOffscreenCanvas) ||
                Boolean(sourceCanvas.constructor && sourceCanvas.constructor.name === 'OffscreenCanvas');
            let clone = null;
            const ownerDoc = sourceCanvas.ownerDocument || (typeof document !== 'undefined' ? document : null);
            const ownerWin = ownerDoc && ownerDoc.defaultView;
            if (isOffscreen) {
                const OffCtor = (ownerWin && ownerWin.OffscreenCanvas) || NativeOffscreenCanvas;
                if (OffCtor) clone = new OffCtor(sourceCanvas.width, sourceCanvas.height);
            } else if (ownerDoc && nativeCreateElement) {
                clone = nativeCreateElement.call(ownerDoc, 'canvas');
                clone.width = sourceCanvas.width;
                clone.height = sourceCanvas.height;
            }
            if (!clone) return null;
            const cloneCtx = isOffscreen
                ? (nativeOffscreenGetContext ? nativeOffscreenGetContext.call(clone, '2d') : clone.getContext('2d'))
                : (nativeCanvasGetContext ? nativeCanvasGetContext.call(clone, '2d') : clone.getContext('2d'));
            if (!cloneCtx) return null;

            if (isOffscreen || !nativeDrawImage) {
                cloneCtx.drawImage(sourceCanvas, 0, 0);
            } else {
                nativeDrawImage.call(cloneCtx, sourceCanvas, 0, 0);
            }

            const readFn = isOffscreen ? (origOffscreenGetImageData || cloneCtx.getImageData) : readFn2d;
            const writeFn = isOffscreen
                ? (origOffscreenPutImageData || cloneCtx.putImageData)
                : (c2dOrigPut || origPutImageData || cloneCtx.putImageData);
            const domainSeed = getDomainSeed();
            const w = clone.width;
            const h = clone.height;

            const regions = (w * h <= 524288)
                ? [[0, 0, w, h]]
                : (() => {
                    const rw = nativeMin(w, 512);
                    const rh = nativeMin(h, 256);
                    return [
                        [0, 0, rw, rh],
                        [nativeFloor((w - rw) / 2), nativeFloor((h - rh) / 2), rw, rh],
                        [nativeMax(0, w - rw), 0, rw, rh],
                        [0, nativeMax(0, h - rh), rw, rh],
                        [nativeMax(0, w - rw), nativeMax(0, h - rh), rw, rh]
                    ];
                })();

            let anyModified = false;
            for (let i = 0; i < regions.length; i++) {
                const [rx, ry, rw, rh] = regions[i];
                const img = readFn.call(cloneCtx, rx, ry, rw, rh);
                if (img && img.data && img.data.length >= 4 && applyRgbaPixelNoise(img.data, domainSeed, img.width || rw, img.height || rh, rx | 0, ry | 0)) {
                    writeFn.call(cloneCtx, img, rx, ry);
                    anyModified = true;
                }
            }
            if (anyModified) {
                recordDefense('canvas', 1);
            }
            return clone;
        } catch (_) {
            return null;
        }
    }

    const hookedPrecisionProtos = new WeakSet();
    const precisionOverrides = new WeakMap();

    // --- 7. WebGL Spoofing & Readback Farbling ---
    // Coherent Safari/WebKit Apple GPU persona: normalizes WebGL1 + WebGL2 hardware limits,
    // allowlists Safari/Apple GPU extensions (eliminating Linux Mesa spoofing mismatches),
    // and perturbs readPixels buffers deterministically per origin.
    const TARGET_WEBGL_VENDOR = 'Apple Inc.';
    const TARGET_WEBGL_RENDERER = 'Apple GPU';

    function spoofWebGLParameter(pname, vendor, renderer, isWebGL2, enabledExts) {
        const allowGl2 = isWebGL2 !== false;
        const Int32Ctor = typeof NativeInt32Array !== 'undefined' ? NativeInt32Array : Int32Array;
        const Float32Ctor = typeof NativeFloat32Array !== 'undefined' ? NativeFloat32Array : Float32Array;
        switch (pname) {
            case 0x9245:
                return (!enabledExts || enabledExts.has('webgl_debug_renderer_info')) ? vendor : null;
            case 0x9246:
                return (!enabledExts || enabledExts.has('webgl_debug_renderer_info')) ? renderer : null;
            case 0x1F00: return 'WebKit';
            case 0x1F01: return 'WebKit WebGL';
            case 0x0D33: return 16384;
            case 0x851C: return 16384;
            case 0x84E8: return 16384;
            case 0x0D3A: return new Int32Ctor([16384, 16384]);
            case 0x8073: return allowGl2 ? 2048 : null;
            case 0x88FF: return allowGl2 ? 2048 : null;
            case 0x846E: return new Float32Ctor([1, 1]);
            case 0x846D: return new Float32Ctor([1, 511]);
            case 0x8872: return 16;
            case 0x8B4C: return 16;
            case 0x8B4D: return 32;
            case 0x8DFC: return 31;
            case 0x8DFB: return 1024;
            case 0x8DFD: return 1024;
            case 0x8869: return 16;
            case 0x8D57: return allowGl2 ? 4 : null;
            case 0x8A2F: return allowGl2 ? 24 : null;
            case 0x8A2B: return allowGl2 ? 12 : null;
            case 0x8A2D: return allowGl2 ? 12 : null;
            case 0x8A2E: return allowGl2 ? 24 : null;
            case 0x8A30: return allowGl2 ? 65536 : null;
            case 0x8B4A: return allowGl2 ? 4096 : null;
            case 0x8B49: return allowGl2 ? 4096 : null;
            case 0x8A31: return allowGl2 ? 200704 : null;
            case 0x8A33: return allowGl2 ? 200704 : null;
            case 0x8B4B: return allowGl2 ? 124 : null;
            case 0x9122: return allowGl2 ? 124 : null;
            case 0x9125: return allowGl2 ? 124 : null;
            case 0x8824: return allowGl2 ? 8 : null;
            case 0x8CDF: return allowGl2 ? 8 : null;
            case 0x8C8B: return allowGl2 ? 4 : null;
            case 0x8C8A: return allowGl2 ? 64 : null;
            case 0x8C80: return allowGl2 ? 4 : null;
            case 0x84FF:
                return (!enabledExts || enabledExts.has('ext_texture_filter_anisotropic')) ? 16 : null;
            case 0x8D6B: return allowGl2 ? 4294967294 : null;
            case 0x9247: return allowGl2 ? 0 : null;
            default: return undefined;
        }
    }

    function isBlockedWebGLExtension(name) {
        if (typeof name !== 'string') return false;
        const lower = name.toLowerCase();
        if (lower === 'webgl_debug_shaders' || /^(nv_|amd_|ati_)/.test(lower) || /_(nv|amd|ati)$/.test(lower)) {
            return true;
        }
        const allowed = {
            'angle_instanced_arrays': 1,
            'ext_blend_minmax': 1,
            'ext_clip_control': 1,
            'ext_color_buffer_float': 1,
            'ext_color_buffer_half_float': 1,
            'ext_depth_clamp': 1,
            'ext_float_blend': 1,
            'ext_frag_depth': 1,
            'ext_polygon_offset_clamp': 1,
            'ext_shader_texture_lod': 1,
            'ext_srgb': 1,
            'ext_texture_filter_anisotropic': 1,
            'ext_texture_norm16': 1,
            'khr_parallel_shader_compile': 1,
            'oes_draw_buffers_indexed': 1,
            'oes_element_index_uint': 1,
            'oes_fbo_render_mipmap': 1,
            'oes_standard_derivatives': 1,
            'oes_texture_float': 1,
            'oes_texture_float_linear': 1,
            'oes_texture_half_float': 1,
            'oes_texture_half_float_linear': 1,
            'oes_vertex_array_object': 1,
            'webgl_clip_cull_distance': 1,
            'webgl_color_buffer_float': 1,
            'webgl_compressed_texture_astc': 1,
            'webgl_compressed_texture_etc': 1,
            'webgl_compressed_texture_pvrtc': 1,
            'webgl_compressed_texture_s3tc': 1,
            'webgl_compressed_texture_s3tc_srgb': 1,
            'webgl_debug_renderer_info': 1,
            'webgl_depth_texture': 1,
            'webgl_draw_buffers': 1,
            'webgl_lose_context': 1,
            'webgl_multi_draw': 1
        };
        return !Object.prototype.hasOwnProperty.call(allowed, lower);
    }

    function computeSubpixelJitter(x, y, salt) {
        if (typeof x !== 'number' || typeof y !== 'number' || !Number.isFinite(x) || !Number.isFinite(y)) {
            return null;
        }
        const hasSubpixel = (nativeAbs(x - nativeRound(x)) > 0.0001) || (nativeAbs(y - nativeRound(y)) > 0.0001);
        if (!hasSubpixel) return null;
        const prng = createPrng((getDomainSeed() ^ salt) >>> 0);
        return [(prng() - 0.5) * 0.0005, (prng() - 0.5) * 0.0005];
    }

    const CANONICAL_WEBGL1_EXTS = [
        'ANGLE_instanced_arrays',
        'EXT_blend_minmax',
        'EXT_color_buffer_half_float',
        'EXT_float_blend',
        'EXT_frag_depth',
        'EXT_shader_texture_lod',
        'EXT_texture_filter_anisotropic',
        'OES_element_index_uint',
        'OES_standard_derivatives',
        'OES_texture_float',
        'OES_texture_float_linear',
        'OES_texture_half_float',
        'OES_texture_half_float_linear',
        'OES_vertex_array_object',
        'WEBGL_color_buffer_float',
        'WEBGL_compressed_texture_etc',
        'WEBGL_compressed_texture_s3tc',
        'WEBGL_depth_texture',
        'WEBGL_draw_buffers',
        'WEBGL_lose_context'
    ];

    const CANONICAL_WEBGL2_EXTS = [
        'EXT_color_buffer_float',
        'EXT_color_buffer_half_float',
        'EXT_float_blend',
        'EXT_texture_filter_anisotropic',
        'OES_texture_float_linear',
        'WEBGL_compressed_texture_etc',
        'WEBGL_compressed_texture_s3tc',
        'WEBGL_lose_context'
    ];

    function applyWebGLReadbackNoise(pixels, format, seed, startOffset, maxLength, rectX, rectY, rectW, rectH, haloData, haloW, haloH, haloX, haloY) {
        if (!pixels || typeof ArrayBuffer === 'undefined' || !ArrayBuffer.isView(pixels)) {
            return false;
        }
        const tag = Object.prototype.toString.call(pixels);
        const start = typeof startOffset === 'number' && startOffset > 0 ? nativeFloor(startOffset) : 0;
        const hasRect = typeof rectW === 'number' && rectW > 0 && typeof rectH === 'number' && rectH > 0;
        if (tag === '[object DataView]') {
            const avail = nativeMax(0, pixels.byteLength - start);
            const len = typeof maxLength === 'number' && maxLength > 0 ? nativeMin(avail, nativeFloor(maxLength)) : avail;
            if (len < 4) return false;
            if (format === 0x1908 && hasRect) {
                const totalPixels = nativeFloor(len / 4);
                const w = rectW | 0;
                const h = rectH | 0;
                const ox = rectX | 0;
                const oy = rectY | 0;
                const maxRows = nativeMin(h, nativeFloor((totalPixels + w - 1) / w));
                if (haloData && haloW > 0 && haloH > 0) {
                    const hw = haloW | 0;
                    const hh = haloH | 0;
                    const hx = haloX | 0;
                    const hy = haloY | 0;
                    let modified = false;
                    for (let py = 0; py < maxRows; py++) {
                        const absY = oy + py;
                        const ry = absY - hy;
                        if (ry < 0 || ry >= hh) continue;
                        const rowBase = py * w;
                        const rowLimit = nativeMin(w, totalPixels - rowBase);
                        const haloRowBase = ry * hw;
                        for (let px = 0; px < rowLimit; px++) {
                            const absX = ox + px;
                            const rx = absX - hx;
                            if (rx < 0 || rx >= hw) continue;
                            const hi = (haloRowBase + rx) * 4;
                            const r = haloData[hi];
                            const g = haloData[hi + 1];
                            const bl = haloData[hi + 2];
                            const a = haloData[hi + 3];
                            if ((r | g | bl | a) === 0) continue;
                            let differs = false;
                            if (rx > 0) {
                                const ni = hi - 4;
                                if (haloData[ni] !== r || haloData[ni + 1] !== g || haloData[ni + 2] !== bl || haloData[ni + 3] !== a) differs = true;
                            }
                            if (!differs && rx + 1 < hw) {
                                const ni = hi + 4;
                                if (haloData[ni] !== r || haloData[ni + 1] !== g || haloData[ni + 2] !== bl || haloData[ni + 3] !== a) differs = true;
                            }
                            if (!differs && ry > 0) {
                                const ni = hi - hw * 4;
                                if (haloData[ni] !== r || haloData[ni + 1] !== g || haloData[ni + 2] !== bl || haloData[ni + 3] !== a) differs = true;
                            }
                            if (!differs && ry + 1 < hh) {
                                const ni = hi + hw * 4;
                                if (haloData[ni] !== r || haloData[ni + 1] !== g || haloData[ni + 2] !== bl || haloData[ni + 3] !== a) differs = true;
                            }
                            if (!differs) continue;
                            const b = start + (rowBase + px) * 4;
                            const hv = hashPixelCoord(seed, absX, absY);
                            const ch = (hv >>> 1) % 3;
                            const delta = (hv & 1) ? 1 : -1;
                            const cur = pixels.getUint8(b + ch);
                            pixels.setUint8(b + ch, cur + delta < 0 ? 0 : (cur + delta > 255 ? 255 : cur + delta));
                            modified = true;
                        }
                    }
                    return modified;
                }
                if (totalPixels === 1) {
                    return false;
                }
                const edgeFlags = new Uint8Array(totalPixels);
                let hasEdge = false;
                for (let py = 0; py < maxRows; py++) {
                    const rowBase = py * w;
                    const rowLimit = nativeMin(w, totalPixels - rowBase);
                    for (let px = 0; px < rowLimit; px++) {
                        const p = rowBase + px;
                        const b = start + p * 4;
                        const r = pixels.getUint8(b);
                        const g = pixels.getUint8(b + 1);
                        const bl = pixels.getUint8(b + 2);
                        const a = pixels.getUint8(b + 3);
                        if ((r | g | bl | a) === 0) continue;
                        let differs = false;
                        if (px > 0) {
                            const nb = b - 4;
                            if (pixels.getUint8(nb) !== r || pixels.getUint8(nb + 1) !== g || pixels.getUint8(nb + 2) !== bl || pixels.getUint8(nb + 3) !== a) differs = true;
                        }
                        if (!differs && px + 1 < rowLimit) {
                            const nb = b + 4;
                            if (pixels.getUint8(nb) !== r || pixels.getUint8(nb + 1) !== g || pixels.getUint8(nb + 2) !== bl || pixels.getUint8(nb + 3) !== a) differs = true;
                        }
                        if (!differs && py > 0) {
                            const np = p - w;
                            if (np < totalPixels) {
                                const nb = start + np * 4;
                                if (pixels.getUint8(nb) !== r || pixels.getUint8(nb + 1) !== g || pixels.getUint8(nb + 2) !== bl || pixels.getUint8(nb + 3) !== a) differs = true;
                            }
                        }
                        if (!differs && py + 1 < maxRows) {
                            const np = p + w;
                            if (np < totalPixels) {
                                const nb = start + np * 4;
                                if (pixels.getUint8(nb) !== r || pixels.getUint8(nb + 1) !== g || pixels.getUint8(nb + 2) !== bl || pixels.getUint8(nb + 3) !== a) differs = true;
                            }
                        }
                        if (differs) {
                            edgeFlags[p] = 1;
                            hasEdge = true;
                        }
                    }
                }
                if (!hasEdge) return false;
                let modified = false;
                for (let py = 0; py < maxRows; py++) {
                    const absY = oy + py;
                    const rowBase = py * w;
                    const rowLimit = nativeMin(w, totalPixels - rowBase);
                    for (let px = 0; px < rowLimit; px++) {
                        const p = rowBase + px;
                        if (!edgeFlags[p]) continue;
                        const b = start + p * 4;
                        const hv = hashPixelCoord(seed, ox + px, absY);
                        const ch = (hv >>> 1) % 3;
                        const delta = (hv & 1) ? 1 : -1;
                        const cur = pixels.getUint8(b + ch);
                        pixels.setUint8(b + ch, cur + delta < 0 ? 0 : (cur + delta > 255 ? 255 : cur + delta));
                        modified = true;
                    }
                }
                return modified;
            }
            const prng = createPrng(seed);
            const count = nativeMin(32, nativeMax(1, nativeFloor(len / 4)));
            for (let k = 0; k < count; k++) {
                const byteIdx = start + nativeFloor(prng() * len);
                const cur = pixels.getUint8(byteIdx);
                pixels.setUint8(byteIdx, nativeMax(0, nativeMin(255, cur + (prng() < 0.5 ? 1 : -1))));
            }
            return true;
        }
        const avail = nativeMax(0, (pixels.length || 0) - start);
        const len = typeof maxLength === 'number' && maxLength > 0 ? nativeMin(avail, nativeFloor(maxLength)) : avail;
        if (len < 4) return false;
        if (tag === '[object Uint8Array]' || tag === '[object Uint8ClampedArray]') {
            const view = start === 0 && len === pixels.length ? pixels : pixels.subarray(start, start + len);
            if (format === 0x1908) {
                return applyRgbaPixelNoise(view, seed, hasRect ? rectW : nativeFloor(len / 4), hasRect ? rectH : 1, rectX | 0, rectY | 0, haloData, haloW, haloH, haloX, haloY);
            }
            const prng = createPrng(seed);
            const count = nativeMin(256, nativeMax(1, nativeFloor(len / 4)));
            for (let k = 0; k < count; k++) {
                const idx = nativeFloor(prng() * len);
                view[idx] = nativeMax(0, nativeMin(255, view[idx] + (prng() < 0.5 ? 1 : -1)));
            }
            return true;
        }
        if (tag === '[object Float32Array]' || tag === '[object Float64Array]') {
            const prng = createPrng(seed);
            const count = nativeMin(32, nativeMax(4, nativeFloor(len / 4)));
            let modified = false;
            for (let k = 0; k < count * 4 && !modified || k < count; k++) {
                const idx = start + nativeFloor(prng() * len);
                if (format === 0x1908 && (idx % 4 === 3 || pixels[idx - (idx % 4) + 3] === 0)) continue;
                pixels[idx] += (prng() - 0.5) * 1e-3;
                modified = true;
            }
            return modified;
        }
        if (/^\[object (?:Uint16Array|Int16Array|Int8Array|Int32Array|Uint32Array)\]$/.test(tag)) {
            const prng = createPrng(seed);
            const count = nativeMin(32, nativeMax(1, nativeFloor(len / 4)));
            for (let k = 0; k < count; k++) {
                const idx = start + nativeFloor(prng() * len);
                pixels[idx] += (prng() < 0.5 ? 1 : -1);
            }
            return true;
        }
        return false;
    }

    function hookWebGL(proto, isWebGL2, targetWin) {
        if (!proto) return;
        const ctxEnabledExts = new WeakMap();
        const emptyExtSet = new Set();
        const rawGetParam = proto.getParameter || null;
        if (proto.getParameter) {
            const origGetParam = proto.getParameter;
            const hookedGetParam = function(pname) {
                if (arguments.length === 0) {
                    return origGetParam.apply(this, arguments);
                }
                origGetParam.call(this, 0x1F00);
                const exts = ctxEnabledExts.get(this) || emptyExtSet;
                const spoofed = spoofWebGLParameter(pname, TARGET_WEBGL_VENDOR, TARGET_WEBGL_RENDERER, isWebGL2, exts);
                if (spoofed !== undefined) {
                    if (pname === 0x9245 || pname === 0x9246) {
                        recordDefense('webgl', 1);
                    }
                    return spoofed;
                }
                return origGetParam.apply(this, arguments);
            };
            proto.getParameter = registerNative(hookedGetParam, 'getParameter', origGetParam);
        }
        if (proto.getShaderPrecisionFormat) {
            const origPrecision = proto.getShaderPrecisionFormat;
            proto.getShaderPrecisionFormat = registerNative(function(shaderType, precisionType) {
                const res = origPrecision.apply(this, arguments);
                if (!res) return res;
                const isFloat = (precisionType === 0x8DF0 || precisionType === 0x8DF1 || precisionType === 0x8DF2);
                const isHigh = (precisionType === 0x8DF2 || precisionType === 0x8DF5);
                const isMed = (precisionType === 0x8DF1 || precisionType === 0x8DF4);
                const rMin = isFloat ? (isHigh ? 127 : 15) : (isHigh ? 31 : 15);
                const rMax = isFloat ? (isHigh ? 127 : 15) : (isHigh ? 30 : 14);
                const prec = isFloat ? (isHigh ? 23 : (isMed ? 10 : 8)) : 0;
                precisionOverrides.set(res, { rangeMin: rMin, rangeMax: rMax, precision: prec });
                return res;
            }, 'getShaderPrecisionFormat', origPrecision);
        }
        if (proto.getSupportedExtensions) {
            const origGetExts = proto.getSupportedExtensions;
            proto.getSupportedExtensions = registerNative(function() {
                const exts = origGetExts.apply(this, arguments);
                if (!Array.isArray(exts)) return exts;
                if (STRICT_FP_MODE) {
                    const realSet = new Set();
                    for (let i = 0; i < exts.length; i++) {
                        if (typeof exts[i] === 'string') {
                            realSet.add(nativeStrToLower.call(exts[i]));
                        }
                    }
                    const canonical = isWebGL2 ? CANONICAL_WEBGL2_EXTS : CANONICAL_WEBGL1_EXTS;
                    return canonical.filter(e => realSet.has(nativeStrToLower.call(e)));
                }
                return exts.filter(e => !isBlockedWebGLExtension(e));
            }, 'getSupportedExtensions', origGetExts);
        }
        if (proto.getExtension) {
            const origGetExt = proto.getExtension;
            proto.getExtension = registerNative(function(name) {
                if (isBlockedWebGLExtension(name)) return null;
                const res = origGetExt.apply(this, arguments);
                if (res && typeof name === 'string') {
                    let set = ctxEnabledExts.get(this);
                    if (!set) {
                        set = new Set();
                        ctxEnabledExts.set(this, set);
                    }
                    set.add(nativeStrToLower.call(name));
                }
                return res;
            }, 'getExtension', origGetExt);
        }
        if (proto.readPixels) {
            const origReadPixels = proto.readPixels;
            const hookedReadPixels = function(x, y, width, height, format, type, pixels) {
                origReadPixels.apply(this, arguments);
                try {
                    const dw = this.drawingBufferWidth | 0;
                    const dh = this.drawingBufferHeight | 0;
                    const isCanvasTiny = (dw <= 0 || dh <= 0);
                    if (!isCanvasTiny && pixels && ArrayBuffer.isView(pixels)) {
                        const rx = x | 0;
                        const ry = y | 0;
                        const rw = width | 0;
                        const rh = height | 0;
                        let haloBuf = null;
                        let hw = 0;
                        let hh = 0;
                        let hx0 = 0;
                        let hy0 = 0;
                        if (format === 0x1908 && type === 0x1401 && rw > 0 && rh > 0) {
                            let defaultPack = true;
                            if (isWebGL2 && rawGetParam) {
                                try {
                                    defaultPack = (rawGetParam.call(this, 0x0D02) === 0)
                                        && (rawGetParam.call(this, 0x0D04) === 0)
                                        && (rawGetParam.call(this, 0x0D03) === 0);
                                } catch (_) {
                                    defaultPack = false;
                                }
                            }
                            if (defaultPack) {
                                hx0 = nativeMax(0, rx - 1);
                                hy0 = nativeMax(0, ry - 1);
                                const hx1 = nativeMin(dw, rx + rw + 1);
                                const hy1 = nativeMin(dh, ry + rh + 1);
                                hw = hx1 - hx0;
                                hh = hy1 - hy0;
                                if (hw > 0 && hh > 0 && hw * hh <= 1048576) {
                                    const tmp = new Uint8Array(hw * hh * 4);
                                    origReadPixels.call(this, hx0, hy0, hw, hh, 0x1908, 0x1401, tmp);
                                    haloBuf = tmp;
                                }
                            }
                        }
                        if (applyWebGLReadbackNoise(pixels, format, getDomainSeed(), 0, undefined, rx, ry, rw, rh, haloBuf, hw, hh, hx0, hy0)) {
                            recordDefense('webgl', 1);
                        }
                    }
                } catch (_) {}
            };
            proto.readPixels = registerNative(hookedReadPixels, 'readPixels', origReadPixels);
        }
        if (isWebGL2 && proto.getBufferSubData) {
            const origGetBufferSubData = proto.getBufferSubData;
            proto.getBufferSubData = registerNative(function(target, srcByteOffset, dstBuffer, dstOffset, length) {
                origGetBufferSubData.apply(this, arguments);
                try {
                    if (target === 0x88EB && dstBuffer && ArrayBuffer.isView(dstBuffer)) {
                        const isCanvasTiny = (this.drawingBufferWidth <= 0 || this.drawingBufferHeight <= 0);
                        if (!isCanvasTiny) {
                            const seed = (getDomainSeed() ^ nativeImul(srcByteOffset | 0, 131) ^ 0x50424F31) >>> 0;
                            if (applyWebGLReadbackNoise(dstBuffer, 0, seed, dstOffset || 0, length)) {
                                recordDefense('webgl', 1);
                            }
                        }
                    }
                } catch (_) {}
            }, 'getBufferSubData', origGetBufferSubData);
        }
    }

    function applyCanvasAndWebGLPatch(w) {
        if (!w) return;
        let localOrigGet = null;
        let localOrigPut = null;
        try {
            if (w.CanvasRenderingContext2D && w.CanvasRenderingContext2D.prototype) {
                const c2d = w.CanvasRenderingContext2D.prototype;
                localOrigGet = c2d.getImageData;
                localOrigPut = c2d.putImageData;
                if (w === window) {
                    origGetImageData = localOrigGet;
                    origPutImageData = localOrigPut;
                }
                c2d.getImageData = registerNative(wrapGetImageData(localOrigGet), 'getImageData', localOrigGet);

                const isPath2DObj = (arg) => (typeof Path2D !== 'undefined' && arg instanceof Path2D) ||
                    (w.Path2D && arg instanceof w.Path2D);

                if (c2d.isPointInPath) {
                    const origPointInPath = c2d.isPointInPath;
                    c2d.isPointInPath = registerNative(function(firstArg, yArg, thirdArg, fourthArg) {
                        if (isPath2DObj(firstArg) && arguments.length >= 3) {
                            const jitter = computeSubpixelJitter(yArg, thirdArg, 0x50415448);
                            if (jitter) {
                                return arguments.length >= 4
                                    ? origPointInPath.call(this, firstArg, yArg + jitter[0], thirdArg + jitter[1], fourthArg)
                                    : origPointInPath.call(this, firstArg, yArg + jitter[0], thirdArg + jitter[1]);
                            }
                        } else if (arguments.length >= 2) {
                            const jitter = computeSubpixelJitter(firstArg, yArg, 0x50415448);
                            if (jitter) {
                                return arguments.length >= 3
                                    ? origPointInPath.call(this, firstArg + jitter[0], yArg + jitter[1], thirdArg)
                                    : origPointInPath.call(this, firstArg + jitter[0], yArg + jitter[1]);
                            }
                        }
                        return origPointInPath.apply(this, arguments);
                    }, 'isPointInPath', origPointInPath);
                }

                if (c2d.isPointInStroke) {
                    const origPointInStroke = c2d.isPointInStroke;
                    c2d.isPointInStroke = registerNative(function(firstArg, yArg, thirdArg) {
                        if (isPath2DObj(firstArg) && arguments.length >= 3) {
                            const jitter = computeSubpixelJitter(yArg, thirdArg, 0x5354524B);
                            if (jitter) {
                                return origPointInStroke.call(this, firstArg, yArg + jitter[0], thirdArg + jitter[1]);
                            }
                        } else if (arguments.length >= 2) {
                            const jitter = computeSubpixelJitter(firstArg, yArg, 0x5354524B);
                            if (jitter) {
                                return origPointInStroke.call(this, firstArg + jitter[0], yArg + jitter[1]);
                            }
                        }
                        return origPointInStroke.apply(this, arguments);
                    }, 'isPointInStroke', origPointInStroke);
                }
            }

            if (w.OffscreenCanvasRenderingContext2D && w.OffscreenCanvasRenderingContext2D.prototype) {
                const o2d = w.OffscreenCanvasRenderingContext2D.prototype;
                const localOffGet = o2d.getImageData;
                const localOffPut = o2d.putImageData;
                if (w === window) {
                    origOffscreenGetImageData = localOffGet;
                    origOffscreenPutImageData = localOffPut;
                }
                o2d.getImageData = registerNative(wrapGetImageData(localOffGet), 'getImageData', localOffGet);
            }

            if (w.HTMLCanvasElement && w.HTMLCanvasElement.prototype) {
                const hcp = w.HTMLCanvasElement.prototype;
                const origToDataURL = hcp.toDataURL;
                hcp.toDataURL = registerNative(function(type) {
                    const isWebpProbe = type && typeof type === 'string' && nativeStrToLower.call(type) === 'image/webp' && this.width <= 2 && this.height <= 2;
                    const target = (this.width > 0 && this.height > 0 && createPerturbedCanvasClone(this, localOrigGet, localOrigPut)) || this;
                    if (isWebpProbe) {
                        const res = origToDataURL.apply(target, arguments);
                        if (res && res.startsWith('data:image/webp')) return res;
                        return 'data:image/webp;base64,UklGRhoAAABXRUJQVlA4TA0AAAAvAAAAEAcQERGIiP4HAA==';
                    }
                    return origToDataURL.apply(target, arguments);
                }, 'toDataURL', origToDataURL);

                const origToBlob = hcp.toBlob;
                hcp.toBlob = registerNative(function(callback, type) {
                    const isWebpProbe = typeof callback === 'function' && type && typeof type === 'string' && nativeStrToLower.call(type) === 'image/webp' && this.width <= 2 && this.height <= 2;
                    const target = (this.width > 0 && this.height > 0 && createPerturbedCanvasClone(this, localOrigGet, localOrigPut)) || this;
                    if (isWebpProbe) {
                        const args = Array.prototype.slice.call(arguments);
                        args[0] = function(blob) {
                            if (blob && blob.type === 'image/webp') {
                                callback(blob);
                                return;
                            }
                            try {
                                const raw = atob('UklGRhoAAABXRUJQVlA4TA0AAAAvAAAAEAcQERGIiP4HAA==');
                                const bytes = new NativeUint8Array(raw.length);
                                for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
                                callback(new NativeBlob([bytes], { type: 'image/webp' }));
                                return;
                            } catch (_) {}
                            callback(blob);
                        };
                        return origToBlob.apply(target, args);
                    }
                    return origToBlob.apply(target, arguments);
                }, 'toBlob', origToBlob);
            }

            if (w.OffscreenCanvas && w.OffscreenCanvas.prototype && w.OffscreenCanvas.prototype.convertToBlob) {
                const origConvertToBlob = w.OffscreenCanvas.prototype.convertToBlob;
                w.OffscreenCanvas.prototype.convertToBlob = registerNative(function() {
                    const target = (this.width > 0 && this.height > 0 && createPerturbedCanvasClone(this, localOrigGet, localOrigPut)) || this;
                    return origConvertToBlob.apply(target, arguments);
                }, 'convertToBlob', origConvertToBlob);
            }

            if (typeof w.createImageBitmap === 'function') {
                const origCreateImageBitmap = w.createImageBitmap;
                w.createImageBitmap = registerNative(function(image) {
                    const isCanvas = (typeof HTMLCanvasElement !== 'undefined' && image instanceof HTMLCanvasElement) ||
                        (w.HTMLCanvasElement && image instanceof w.HTMLCanvasElement) ||
                        (typeof OffscreenCanvas !== 'undefined' && image instanceof OffscreenCanvas) ||
                        (w.OffscreenCanvas && image instanceof w.OffscreenCanvas);
                    if (isCanvas && image.width > 0 && image.height > 0) {
                        const clone = createPerturbedCanvasClone(image, localOrigGet, localOrigPut);
                        if (clone) {
                            const args = Array.prototype.slice.call(arguments);
                            args[0] = clone;
                            return origCreateImageBitmap.apply(this, args);
                        }
                    }
                    return origCreateImageBitmap.apply(this, arguments);
                }, 'createImageBitmap', origCreateImageBitmap);
            }

            if (w.WebGLShaderPrecisionFormat && w.WebGLShaderPrecisionFormat.prototype && !hookedPrecisionProtos.has(w.WebGLShaderPrecisionFormat.prototype)) {
                const spfProto = w.WebGLShaderPrecisionFormat.prototype;
                hookedPrecisionProtos.add(spfProto);
                for (const prop of ['rangeMin', 'rangeMax', 'precision']) {
                    const d = nativeGetOwnPropertyDescriptor(spfProto, prop);
                    if (d && d.get && d.configurable) {
                        const origG = d.get;
                        nativeDefineProperty(spfProto, prop, {
                            get: registerNative(function() {
                                const raw = origG.call(this);
                                const ov = precisionOverrides.get(this);
                                return ov ? ov[prop] : raw;
                            }, 'get ' + prop, origG),
                            enumerable: d.enumerable,
                            configurable: d.configurable
                        });
                    }
                }
            }
            if (w.WebGLRenderingContext) {
                hookWebGL(w.WebGLRenderingContext.prototype, false, w);
            }
            if (w.WebGL2RenderingContext) {
                hookWebGL(w.WebGL2RenderingContext.prototype, true, w);
            }
        } catch (_) {}
    }

    if (typeof window !== 'undefined') applyCanvasAndWebGLPatch(window);
    realmPatchers.push(applyCanvasAndWebGLPatch);

