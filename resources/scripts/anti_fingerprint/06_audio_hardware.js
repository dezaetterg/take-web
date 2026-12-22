    // --- 8. AudioContext Fingerprinting Protection (Non-Destructive) ---
    // Track OfflineAudioContext/decodeAudioData read-back buffers so getChannelData returns
    // a cached perturbed Float32Array clone while internal PCM playback buffers remain untouched.
    function markReadOnlyBuffer(buf) {
        try {
            if (buf && typeof buf === 'object') {
                readOnlyAudioBuffers.add(buf);
            }
        } catch (_) {}
    }

    function getDomainAudioScale() {
        const seed = (getDomainSeed() ^ 0xA1D105C1) >>> 0;
        const unit = ((seed & 0xFFFF) / 32767.5) - 1.0;
        const signed = unit >= 0 ? (0.25 + unit * 0.75) : (-0.25 + unit * 0.75);
        return 1 + signed * 1e-4;
    }

    const TIMER_RESOLUTION_MS = STRICT_FP_MODE ? 20 : 2;
    const nativeCos = Math.cos;
    const syntheticMediaDevices = new WeakMap();
    const iceOrAudioPatched = new WeakSet();

    function applyAudioAndHardwarePatch(w) {
        if (!w) return;
        try {
            if (w.OfflineAudioCompletionEvent && w.OfflineAudioCompletionEvent.prototype) {
                const renderedDesc = nativeGetOwnPropertyDescriptor(w.OfflineAudioCompletionEvent.prototype, 'renderedBuffer');
                if (renderedDesc && renderedDesc.get) {
                    const origGetRendered = renderedDesc.get;
                    nativeDefineProperty(w.OfflineAudioCompletionEvent.prototype, 'renderedBuffer', {
                        get: registerNative(function() {
                            const buf = origGetRendered.call(this);
                            if (buf) markReadOnlyBuffer(buf);
                            return buf;
                        }, 'get renderedBuffer', origGetRendered),
                        enumerable: renderedDesc.enumerable,
                        configurable: renderedDesc.configurable
                    });
                }
            }

            const offlineProtos = [];
            if (w.OfflineAudioContext && w.OfflineAudioContext.prototype) {
                offlineProtos.push(w.OfflineAudioContext.prototype);
            }
            if (w.webkitOfflineAudioContext && w.webkitOfflineAudioContext.prototype &&
                offlineProtos.indexOf(w.webkitOfflineAudioContext.prototype) === -1) {
                offlineProtos.push(w.webkitOfflineAudioContext.prototype);
            }
            for (const offlineProto of offlineProtos) {
                if (!offlineProto.startRendering) continue;
                const origStartRendering = offlineProto.startRendering;
                offlineProto.startRendering = registerNative(function() {
                    const ret = origStartRendering.apply(this, arguments);
                    if (ret && typeof ret.then === 'function') {
                        return ret.then(function(renderedBuffer) {
                            markReadOnlyBuffer(renderedBuffer);
                            return renderedBuffer;
                        });
                    }
                    return ret;
                }, 'startRendering', origStartRendering);

                const oncompleteDesc = nativeGetOwnPropertyDescriptor(offlineProto, 'oncomplete');
                if (oncompleteDesc && oncompleteDesc.set) {
                    const origGetOnComplete = oncompleteDesc.get;
                    const origSetOnComplete = oncompleteDesc.set;
                    const onCompleteHandlers = new WeakMap();
                    nativeDefineProperty(offlineProto, 'oncomplete', {
                        get: registerNative(function() {
                            if (origGetOnComplete) origGetOnComplete.call(this);
                            return onCompleteHandlers.has(this) ? onCompleteHandlers.get(this) : null;
                        }, 'get oncomplete', origGetOnComplete),
                        set: registerNative(function(handler) {
                            if (typeof handler === 'function') {
                                onCompleteHandlers.set(this, handler);
                                const wrapped = function(ev) {
                                    if (ev && ev.renderedBuffer) markReadOnlyBuffer(ev.renderedBuffer);
                                    return handler.apply(this, arguments);
                                };
                                return origSetOnComplete.call(this, wrapped);
                            }
                            onCompleteHandlers.delete(this);
                            return origSetOnComplete.call(this, handler);
                        }, 'set oncomplete', origSetOnComplete),
                        enumerable: oncompleteDesc.enumerable,
                        configurable: oncompleteDesc.configurable
                    });
                }

                if (offlineProto.addEventListener) {
                    const origOfflineAddListener = offlineProto.addEventListener;
                    const origOfflineRemoveListener = offlineProto.removeEventListener;
                    const wrappedCompleteListeners = new WeakMap();
                    offlineProto.addEventListener = registerNative(function(type, listener, options) {
                        if (type === 'complete' && listener && (typeof listener === 'function' || typeof listener.handleEvent === 'function')) {
                            let wrapped = wrappedCompleteListeners.get(listener);
                            if (!wrapped) {
                                wrapped = typeof listener === 'function'
                                    ? function(ev) {
                                        if (ev && ev.renderedBuffer) markReadOnlyBuffer(ev.renderedBuffer);
                                        return listener.apply(this, arguments);
                                    }
                                    : {
                                        handleEvent: function(ev) {
                                            if (ev && ev.renderedBuffer) markReadOnlyBuffer(ev.renderedBuffer);
                                            return listener.handleEvent(ev);
                                        }
                                    };
                                wrappedCompleteListeners.set(listener, wrapped);
                            }
                            return origOfflineAddListener.call(this, type, wrapped, options);
                        }
                        return origOfflineAddListener.apply(this, arguments);
                    }, 'addEventListener', origOfflineAddListener);
                    if (origOfflineRemoveListener) {
                        offlineProto.removeEventListener = registerNative(function(type, listener, options) {
                            if (type === 'complete' && listener) {
                                const wrapped = wrappedCompleteListeners.get(listener);
                                if (wrapped) {
                                    return origOfflineRemoveListener.call(this, type, wrapped, options);
                                }
                            }
                            return origOfflineRemoveListener.apply(this, arguments);
                        }, 'removeEventListener', origOfflineRemoveListener);
                    }
                }
            }

            const audioCtxProto = (w.BaseAudioContext && w.BaseAudioContext.prototype)
                ? w.BaseAudioContext.prototype
                : (w.AudioContext ? w.AudioContext.prototype : null);
            if (audioCtxProto && audioCtxProto.decodeAudioData) {
                const origDecodeAudioData = audioCtxProto.decodeAudioData;
                audioCtxProto.decodeAudioData = registerNative(function(audioData, successCallback, errorCallback) {
                    const wrappedSuccess = typeof successCallback === 'function'
                        ? function(decoded) {
                            markReadOnlyBuffer(decoded);
                            return successCallback.apply(this, arguments);
                        }
                        : undefined;
                    const args = wrappedSuccess ? [audioData, wrappedSuccess, errorCallback] : arguments;
                    const ret = origDecodeAudioData.apply(this, args);
                    if (ret && typeof ret.then === 'function') {
                        return ret.then(function(decoded) {
                            markReadOnlyBuffer(decoded);
                            return decoded;
                        });
                    }
                    return ret;
                }, 'decodeAudioData', origDecodeAudioData);
            }

            if (w.AudioBuffer && w.AudioBuffer.prototype) {
                const abProto = w.AudioBuffer.prototype;
                const origGetChannelData = abProto.getChannelData;
                const getPerturbedChannel = function(audioBuf, rawBuffer, chIdx) {
                    let perBufferMap = clonedChannelCache.get(audioBuf);
                    if (!perBufferMap) {
                        perBufferMap = new Map();
                        clonedChannelCache.set(audioBuf, perBufferMap);
                    }
                    if (perBufferMap.has(chIdx)) {
                        return perBufferMap.get(chIdx);
                    }
                    const F32Ctor = w.Float32Array || NativeFloat32Array;
                    const clone = new F32Ctor(rawBuffer);
                    const len = clone.length;
                    const seed = (getDomainSeed() ^ 0xA1D105C1 ^ nativeImul(chIdx, 997)) >>> 0;
                    const prng = createPrng(seed);
                    const audioScale = getDomainAudioScale();
                    const tiltRaw = prng() * 2 - 1;
                    const c1 = tiltRaw >= 0 ? (1.5e-3 + tiltRaw * 2.5e-3) : (-1.5e-3 + tiltRaw * 2.5e-3);
                    const c2 = (prng() * 2 - 1) * 3e-3;
                    const freq = 1 + prng() * 2;
                    const phase = prng() * 6.283185307179586;
                    const alphaRaw = prng() * 2 - 1;
                    const alpha = alphaRaw >= 0 ? (8e-3 + alphaRaw * 1e-2) : (-8e-3 + alphaRaw * 1e-2);
                    const k3Raw = prng() * 2 - 1;
                    const k3 = k3Raw >= 0 ? (1.5e-2 + k3Raw * 1.7e-2) : (-1.5e-2 + k3Raw * 1.7e-2);
                    let maxAbs = 0;
                    for (let i = 0; i < len; i++) {
                        const a = nativeAbs(clone[i]);
                        if (a > maxAbs) maxAbs = a;
                    }
                    const invPeak = maxAbs > 1e-12 ? (1 / maxAbs) : 0;
                    const invLen = len > 0 ? (1 / len) : 0;
                    let anyModified = false;
                    let prevRaw = 0;
                    for (let i = 0; i < len; i++) {
                        const v = clone[i];
                        const prev = prevRaw;
                        prevRaw = v;
                        const absV = nativeAbs(v);
                        if (absV > 1e-12) {
                            const t = i * invLen;
                            const env = audioScale + c1 * (t - 0.5) + c2 * nativeCos(6.283185307179586 * t * freq + phase);
                            const base = nativeAbs(prev) > 1e-12 ? (v * (1 - alpha) + prev * alpha) : v;
                            const u = base * invPeak;
                            const shaped = base + k3 * u * u * u * maxAbs;
                            clone[i] = shaped * env * (1 + (prng() - 0.5) * 4e-4);
                            anyModified = true;
                        }
                    }
                    perBufferMap.set(chIdx, clone);
                    if (anyModified) {
                        recordDefense('audio', 1);
                    }
                    return clone;
                };

                abProto.getChannelData = registerNative(function(channel) {
                    const buffer = origGetChannelData.apply(this, arguments);
                    try {
                        if (buffer && readOnlyAudioBuffers.has(this)) {
                            return getPerturbedChannel(this, buffer, channel | 0);
                        }
                    } catch (_) {}
                    return buffer;
                }, 'getChannelData', origGetChannelData);

                if (abProto.copyFromChannel) {
                    const origCopyFromChannel = abProto.copyFromChannel;
                    abProto.copyFromChannel = registerNative(function(destination, channelNumber, startInChannel) {
                        origCopyFromChannel.apply(this, arguments);
                        try {
                            if (destination && readOnlyAudioBuffers.has(this)) {
                                const chIdx = channelNumber | 0;
                                const raw = origGetChannelData.call(this, chIdx);
                                if (!raw) return;
                                const perturbed = getPerturbedChannel(this, raw, chIdx);
                                const start = startInChannel ? (startInChannel | 0) : 0;
                                const count = nativeMin(destination.length, nativeMax(0, perturbed.length - start));
                                for (let i = 0; i < count; i++) {
                                    destination[i] = perturbed[start + i];
                                }
                            }
                        } catch (_) {}
                    }, 'copyFromChannel', origCopyFromChannel);
                }
            }

            if (w.DynamicsCompressorNode && w.DynamicsCompressorNode.prototype) {
                const redDesc = nativeGetOwnPropertyDescriptor(w.DynamicsCompressorNode.prototype, 'reduction');
                if (redDesc && typeof redDesc.get === 'function') {
                    const origRedGet = redDesc.get;
                    nativeDefineProperty(w.DynamicsCompressorNode.prototype, 'reduction', {
                        get: registerNative(function() {
                            const origVal = origRedGet.call(this);
                            if (typeof origVal === 'number' && Number.isFinite(origVal) && origVal !== 0) {
                                const prng = createPrng((getDomainSeed() ^ 0x44434D50) >>> 0);
                                return origVal + (prng() - 0.5) * 2e-2;
                            }
                            return origVal;
                        }, 'get reduction', origRedGet),
                        enumerable: redDesc.enumerable,
                        configurable: redDesc.configurable
                    });
                }
            }

            if (w.AudioProcessingEvent && w.AudioProcessingEvent.prototype) {
                const origInputBufDesc = nativeGetOwnPropertyDescriptor(w.AudioProcessingEvent.prototype, 'inputBuffer');
                if (origInputBufDesc && origInputBufDesc.get) {
                    const origGetInputBuf = origInputBufDesc.get;
                    nativeDefineProperty(w.AudioProcessingEvent.prototype, 'inputBuffer', {
                        get: registerNative(function() {
                            const buf = origGetInputBuf.call(this);
                            if (buf) markReadOnlyBuffer(buf);
                            return buf;
                        }, 'get inputBuffer', origGetInputBuf),
                        enumerable: origInputBufDesc.enumerable,
                        configurable: origInputBufDesc.configurable
                    });
                }
            }

            if (w.AnalyserNode && w.AnalyserNode.prototype) {
                const anProto = w.AnalyserNode.prototype;
                if (anProto.getFloatFrequencyData) {
                    const origGetFloatFreq = anProto.getFloatFrequencyData;
                    anProto.getFloatFrequencyData = registerNative(function(array) {
                        origGetFloatFreq.apply(this, arguments);
                        try {
                            if (array && array.length > 0) {
                                let hasSignal = false;
                                for (let i = 0; i < array.length; i++) {
                                    if (Number.isFinite(array[i]) && array[i] > -100) {
                                        hasSignal = true;
                                        break;
                                    }
                                }
                                if (!hasSignal) return;
                                recordDefense('audio', 1);
                                const seed = (getDomainSeed() ^ 0x5A5A5A5A) >>> 0;
                                const prng = createPrng(seed);
                                for (let i = 0; i < array.length; i++) {
                                    if (Number.isFinite(array[i]) && array[i] > -100) {
                                        array[i] += (prng() - 0.5) * 1e-3;
                                    }
                                }
                            }
                        } catch (_) {}
                    }, 'getFloatFrequencyData', origGetFloatFreq);
                }
                if (anProto.getByteFrequencyData) {
                    const origGetByteFreq = anProto.getByteFrequencyData;
                    anProto.getByteFrequencyData = registerNative(function(array) {
                        origGetByteFreq.apply(this, arguments);
                        try {
                            if (array && array.length > 0) {
                                let hasSignal = false;
                                for (let i = 0; i < array.length; i++) {
                                    if (array[i] !== 0) {
                                        hasSignal = true;
                                        break;
                                    }
                                }
                                if (!hasSignal) return;
                                recordDefense('audio', 1);
                                const seed = (getDomainSeed() ^ 0xC3C3C3C3) >>> 0;
                                const prng = createPrng(seed);
                                for (let i = 0; i < array.length; i++) {
                                    if (array[i] !== 0) {
                                        array[i] = nativeMax(0, nativeMin(255, array[i] + (prng() < 0.5 ? 1 : -1)));
                                    }
                                }
                            }
                        } catch (_) {}
                    }, 'getByteFrequencyData', origGetByteFreq);
                }
                if (anProto.getFloatTimeDomainData) {
                    const origGetFloatTime = anProto.getFloatTimeDomainData;
                    anProto.getFloatTimeDomainData = registerNative(function(array) {
                        origGetFloatTime.apply(this, arguments);
                        try {
                            if (array && array.length > 0) {
                                let hasSignal = false;
                                for (let i = 0; i < array.length; i++) {
                                    if (nativeAbs(array[i]) > 1e-12) {
                                        hasSignal = true;
                                        break;
                                    }
                                }
                                if (!hasSignal) return;
                                recordDefense('audio', 1);
                                const seed = (getDomainSeed() ^ 0x3C3C3C3C) >>> 0;
                                const prng = createPrng(seed);
                                for (let i = 0; i < array.length; i++) {
                                    if (nativeAbs(array[i]) > 1e-12) {
                                        array[i] += (prng() - 0.5) * 1e-5;
                                    }
                                }
                            }
                        } catch (_) {}
                    }, 'getFloatTimeDomainData', origGetFloatTime);
                }
                if (anProto.getByteTimeDomainData) {
                    const origGetByteTime = anProto.getByteTimeDomainData;
                    anProto.getByteTimeDomainData = registerNative(function(array) {
                        origGetByteTime.apply(this, arguments);
                        try {
                            if (array && array.length > 0) {
                                let hasSignal = false;
                                for (let i = 0; i < array.length; i++) {
                                    if (array[i] !== 128) {
                                        hasSignal = true;
                                        break;
                                    }
                                }
                                if (!hasSignal) return;
                                recordDefense('audio', 1);
                                const seed = (getDomainSeed() ^ 0x69696969) >>> 0;
                                const prng = createPrng(seed);
                                for (let i = 0; i < array.length; i++) {
                                    if (array[i] !== 128) {
                                        array[i] = nativeMax(0, nativeMin(255, array[i] + (prng() < 0.5 ? 1 : -1)));
                                    }
                                }
                            }
                        } catch (_) {}
                    }, 'getByteTimeDomainData', origGetByteTime);
                }
            }

            if (w.navigator && 'getBattery' in w.navigator) {
                const fakeBattery = {
                    charging: true,
                    chargingTime: 0,
                    dischargingTime: Infinity,
                    level: 1.0,
                    addEventListener: function() {},
                    removeEventListener: function() {},
                    dispatchEvent: function() { return false; }
                };
                w.navigator.getBattery = registerNative(function() {
                    return w.Promise ? w.Promise.resolve(fakeBattery) : Promise.resolve(fakeBattery);
                }, 'getBattery');
            }

            if (w.Performance && w.Performance.prototype && w.Performance.prototype.now) {
                const origPerfNow = w.Performance.prototype.now;
                w.Performance.prototype.now = registerNative(function() {
                    const raw = origPerfNow.call(this);
                    if (++timerHitsInWindow <= 10) {
                        recordDefense('timers', 1);
                    }
                    return nativeFloor(raw / TIMER_RESOLUTION_MS) * TIMER_RESOLUTION_MS;
                }, 'now', origPerfNow);
            } else if (w.performance && w.performance.now) {
                const origPerfNow = w.performance.now;
                w.performance.now = registerNative(function() {
                    if (++timerHitsInWindow <= 10) {
                        recordDefense('timers', 1);
                    }
                    const raw = origPerfNow.call(w.performance);
                    return nativeFloor(raw / TIMER_RESOLUTION_MS) * TIMER_RESOLUTION_MS;
                }, 'now', origPerfNow);
            }

            const quantizeMs = (v) => (typeof v === 'number' && Number.isFinite(v))
                ? nativeFloor(v / TIMER_RESOLUTION_MS) * TIMER_RESOLUTION_MS
                : v;

            if (w.Event && w.Event.prototype) {
                const tsDesc = nativeGetOwnPropertyDescriptor(w.Event.prototype, 'timeStamp');
                if (tsDesc && tsDesc.get && tsDesc.configurable) {
                    const origTs = tsDesc.get;
                    nativeDefineProperty(w.Event.prototype, 'timeStamp', {
                        get: registerNative(function() {
                            return quantizeMs(origTs.call(this));
                        }, 'get timeStamp', origTs),
                        enumerable: tsDesc.enumerable,
                        configurable: true
                    });
                }
            }

            if (w.PerformanceEntry && w.PerformanceEntry.prototype) {
                for (const prop of ['startTime', 'duration']) {
                    const pDesc = nativeGetOwnPropertyDescriptor(w.PerformanceEntry.prototype, prop);
                    if (pDesc && pDesc.get && pDesc.configurable) {
                        const origP = pDesc.get;
                        nativeDefineProperty(w.PerformanceEntry.prototype, prop, {
                            get: registerNative(function() {
                                return quantizeMs(origP.call(this));
                            }, 'get ' + prop, origP),
                            enumerable: pDesc.enumerable,
                            configurable: true
                        });
                    }
                }
            }

            if (typeof w.requestAnimationFrame === 'function') {
                const origRaf = w.requestAnimationFrame;
                w.requestAnimationFrame = registerNative(function(cb) {
                    if (typeof cb !== 'function') return origRaf.apply(this, arguments);
                    return origRaf.call(this, function(ts) {
                        return cb.call(this, quantizeMs(ts));
                    });
                }, 'requestAnimationFrame', origRaf);
            }

            if (STRICT_FP_MODE) {
                if (w.File && w.File.prototype) {
                    const lmDesc = nativeGetOwnPropertyDescriptor(w.File.prototype, 'lastModified');
                    if (lmDesc && typeof lmDesc.get === 'function' && lmDesc.configurable) {
                        const origLmGet = lmDesc.get;
                        nativeDefineProperty(w.File.prototype, 'lastModified', {
                            get: registerNative(function() {
                                return quantizeMs(origLmGet.call(this));
                            }, 'get lastModified', origLmGet),
                            enumerable: lmDesc.enumerable,
                            configurable: true
                        });
                    }
                }
                if (w.Date && typeof w.Date.now === 'function') {
                    const origDateNow = w.Date.now;
                    const pageStartMs = origDateNow.call(w.Date);
                    w.Date.now = registerNative(function() {
                        return quantizeMs(origDateNow.call(this));
                    }, 'now', origDateNow);
                    const dp = w.Date.prototype;
                    if (dp && typeof dp.getTime === 'function') {
                        const OrigDate = w.Date;
                        const origGetTime = dp.getTime;
                        const origValueOf = dp.valueOf;
                        const origGetMs = dp.getMilliseconds;
                        const origGetUtcMs = dp.getUTCMilliseconds;
                        const origToISO = dp.toISOString;
                        const toPrimSym = typeof Symbol === 'function' && Symbol.toPrimitive;
                        const origToPrim = toPrimSym ? dp[toPrimSym] : null;
                        const getCoarsenedMs = function(dateObj) {
                            const raw = origGetTime.call(dateObj);
                            if (typeof raw === 'number' && Number.isFinite(raw) && raw >= pageStartMs && raw <= origDateNow.call(OrigDate)) {
                                return quantizeMs(raw);
                            }
                            return raw;
                        };
                        const origSetTime = dp.setTime;
                        if (typeof origSetTime === 'function') {
                            const dateSetSpecs = [
                                ['setSeconds', 2], ['setUTCSeconds', 2],
                                ['setMinutes', 3], ['setUTCMinutes', 3],
                                ['setHours', 4], ['setUTCHours', 4],
                                ['setDate', 99], ['setUTCDate', 99],
                                ['setMonth', 99], ['setUTCMonth', 99],
                                ['setFullYear', 99], ['setUTCFullYear', 99],
                                ['setYear', 99]
                            ];
                            for (let si = 0; si < dateSetSpecs.length; si++) {
                                const sName = dateSetSpecs[si][0];
                                const minMs = dateSetSpecs[si][1];
                                const origSet = dp[sName];
                                if (typeof origSet !== 'function') continue;
                                dp[sName] = registerNative(function() {
                                    if (arguments.length < minMs) {
                                        const raw = origGetTime.call(this);
                                        if (typeof raw === 'number' && Number.isFinite(raw) && raw >= pageStartMs && raw <= origDateNow.call(OrigDate)) {
                                            origSetTime.call(this, quantizeMs(raw));
                                        }
                                    }
                                    return origSet.apply(this, arguments);
                                }, sName, origSet);
                            }
                        }
                        dp.getTime = registerNative(function() {
                            return getCoarsenedMs(this);
                        }, 'getTime', origGetTime);
                        if (typeof origValueOf === 'function') {
                            dp.valueOf = registerNative(function() {
                                return getCoarsenedMs(this);
                            }, 'valueOf', origValueOf);
                        }
                        if (typeof origGetMs === 'function') {
                            dp.getMilliseconds = registerNative(function() {
                                const raw = origGetTime.call(this);
                                const c = getCoarsenedMs(this);
                                return c !== raw ? (((c % 1000) + 1000) % 1000) : origGetMs.call(this);
                            }, 'getMilliseconds', origGetMs);
                        }
                        if (typeof origGetUtcMs === 'function') {
                            dp.getUTCMilliseconds = registerNative(function() {
                                const raw = origGetTime.call(this);
                                const c = getCoarsenedMs(this);
                                return c !== raw ? (((c % 1000) + 1000) % 1000) : origGetUtcMs.call(this);
                            }, 'getUTCMilliseconds', origGetUtcMs);
                        }
                        if (typeof origToISO === 'function') {
                            dp.toISOString = registerNative(function() {
                                const raw = origGetTime.call(this);
                                const c = getCoarsenedMs(this);
                                return c !== raw ? origToISO.call(new OrigDate(c)) : origToISO.call(this);
                            }, 'toISOString', origToISO);
                        }
                        if (toPrimSym && typeof origToPrim === 'function') {
                            nativeDefineProperty(dp, toPrimSym, {
                                value: registerNative(function(hint) {
                                    if (hint === 'number') {
                                        return getCoarsenedMs(this);
                                    }
                                    return origToPrim.call(this, hint);
                                }, '[Symbol.toPrimitive]', origToPrim),
                                writable: false,
                                enumerable: false,
                                configurable: true
                            });
                        }
                    }
                }
                if (w.Temporal && w.Temporal.Now && typeof w.Temporal.Now.instant === 'function' && w.Temporal.Instant && typeof w.Temporal.Instant.fromEpochMilliseconds === 'function') {
                    const origTempInstant = w.Temporal.Now.instant;
                    const fromEpochMs = w.Temporal.Instant.fromEpochMilliseconds;
                    const TemporalInstant = w.Temporal.Instant;
                    const tNow = w.Temporal.Now;
                    const getQuantizedInstant = function() {
                        const inst = origTempInstant.call(tNow);
                        return fromEpochMs.call(TemporalInstant, quantizeMs(inst.epochMilliseconds));
                    };
                    nativeDefineProperty(tNow, 'instant', {
                        value: registerNative(function() {
                            return getQuantizedInstant();
                        }, 'instant', origTempInstant),
                        writable: true,
                        enumerable: false,
                        configurable: true
                    });
                    const deriveZdt = function(tzLike) {
                        const targetTz = tzLike === undefined ? 'UTC' : tzLike;
                        return getQuantizedInstant().toZonedDateTimeISO(targetTz);
                    };
                    const derivedTempMethods = [
                        ['zonedDateTimeISO', function(tzLike) { return deriveZdt(tzLike); }],
                        ['plainDateTimeISO', function(tzLike) { return deriveZdt(tzLike).toPlainDateTime(); }],
                        ['plainTimeISO', function(tzLike) { return deriveZdt(tzLike).toPlainTime(); }],
                        ['plainDateISO', function(tzLike) { return deriveZdt(tzLike).toPlainDate(); }]
                    ];
                    for (let i = 0; i < derivedTempMethods.length; i++) {
                        const mName = derivedTempMethods[i][0];
                        const mFn = derivedTempMethods[i][1];
                        const origFn = tNow[mName];
                        if (typeof origFn !== 'function') continue;
                        nativeDefineProperty(tNow, mName, {
                            value: registerNative(mFn, mName, origFn),
                            writable: true,
                            enumerable: false,
                            configurable: true
                        });
                    }
                }
                const quantizeProtoGetters = (proto, props) => {
                    if (!proto) return;
                    for (let i = 0; i < props.length; i++) {
                        const prop = props[i];
                        const desc = nativeGetOwnPropertyDescriptor(proto, prop);
                        if (desc && desc.get && desc.configurable) {
                            const origG = desc.get;
                            nativeDefineProperty(proto, prop, {
                                get: registerNative(function() {
                                    return quantizeMs(origG.call(this));
                                }, 'get ' + prop, origG),
                                enumerable: desc.enumerable,
                                configurable: true
                            });
                        }
                    }
                };
                if (w.PerformanceResourceTiming && w.PerformanceResourceTiming.prototype) {
                    quantizeProtoGetters(w.PerformanceResourceTiming.prototype, [
                        'workerStart',
                        'redirectStart',
                        'redirectEnd',
                        'fetchStart',
                        'domainLookupStart',
                        'domainLookupEnd',
                        'connectStart',
                        'connectEnd',
                        'secureConnectionStart',
                        'requestStart',
                        'finalResponseHeadersStart',
                        'firstInterimResponseStart',
                        'responseStart',
                        'responseEnd',
                        'workerRouterEvaluationStart',
                        'workerCacheLookupStart'
                    ]);
                }
                if (w.PerformanceNavigationTiming && w.PerformanceNavigationTiming.prototype) {
                    quantizeProtoGetters(w.PerformanceNavigationTiming.prototype, [
                        'unloadEventStart',
                        'unloadEventEnd',
                        'domInteractive',
                        'domContentLoadedEventStart',
                        'domContentLoadedEventEnd',
                        'domComplete',
                        'loadEventStart',
                        'loadEventEnd',
                        'criticalCHRestart'
                    ]);
                }
                if (w.AnimationTimeline && w.AnimationTimeline.prototype) {
                    quantizeProtoGetters(w.AnimationTimeline.prototype, ['currentTime']);
                }
                if (w.Performance && w.Performance.prototype) {
                    const toDesc = nativeGetOwnPropertyDescriptor(w.Performance.prototype, 'timeOrigin');
                    if (toDesc && toDesc.get && toDesc.configurable) {
                        const origTo = toDesc.get;
                        nativeDefineProperty(w.Performance.prototype, 'timeOrigin', {
                            get: registerNative(function() {
                                return quantizeMs(origTo.call(this));
                            }, 'get timeOrigin', origTo),
                            enumerable: toDesc.enumerable,
                            configurable: true
                        });
                    }
                }
                if (w.BaseAudioContext && w.BaseAudioContext.prototype) {
                    const bacProto = w.BaseAudioContext.prototype;
                    const ctDesc = nativeGetOwnPropertyDescriptor(bacProto, 'currentTime');
                    if (ctDesc && ctDesc.get && ctDesc.configurable) {
                        const origCt = ctDesc.get;
                        nativeDefineProperty(bacProto, 'currentTime', {
                            get: registerNative(function() {
                                const step = TIMER_RESOLUTION_MS / 1000;
                                return nativeFloor(origCt.call(this) / step) * step;
                            }, 'get currentTime', origCt),
                            enumerable: ctDesc.enumerable,
                            configurable: true
                        });
                    }
                    const awDesc = nativeGetOwnPropertyDescriptor(bacProto, 'audioWorklet');
                    if (awDesc && awDesc.configurable) {
                        nativeDefineProperty(bacProto, 'audioWorklet', {
                            get: registerNative(function() {
                                return undefined;
                            }, 'get audioWorklet'),
                            enumerable: awDesc.enumerable,
                            configurable: true
                        });
                    }
                    const srDesc = nativeGetOwnPropertyDescriptor(bacProto, 'sampleRate');
                    if (srDesc && srDesc.get && srDesc.configurable) {
                        const origSr = srDesc.get;
                        nativeDefineProperty(bacProto, 'sampleRate', {
                            get: registerNative(function() {
                                if (typeof w.OfflineAudioContext !== 'undefined' && this instanceof w.OfflineAudioContext) {
                                    return origSr.call(this);
                                }
                                return 48000;
                            }, 'get sampleRate', origSr),
                            enumerable: srDesc.enumerable,
                            configurable: true
                        });
                    }
                }
                if (w.AudioContext && w.AudioContext.prototype) {
                    const acProto = w.AudioContext.prototype;
                    for (const latProp of ['baseLatency', 'outputLatency']) {
                        const lDesc = nativeGetOwnPropertyDescriptor(acProto, latProp);
                        if (lDesc && lDesc.get && lDesc.configurable) {
                            nativeDefineProperty(acProto, latProp, {
                                get: registerNative(function() { return 0.01; }, 'get ' + latProp, lDesc.get),
                                enumerable: lDesc.enumerable,
                                configurable: true
                            });
                        }
                    }
                }
                if (w.AudioDestinationNode && w.AudioDestinationNode.prototype) {
                    const mcDesc = nativeGetOwnPropertyDescriptor(w.AudioDestinationNode.prototype, 'maxChannelCount');
                    if (mcDesc && mcDesc.get && mcDesc.configurable) {
                        nativeDefineProperty(w.AudioDestinationNode.prototype, 'maxChannelCount', {
                            get: registerNative(function() { return 2; }, 'get maxChannelCount', mcDesc.get),
                            enumerable: mcDesc.enumerable,
                            configurable: true
                        });
                    }
                }
                try {
                    if ('AudioWorklet' in w) {
                        nativeDefineProperty(w, 'AudioWorklet', {
                            value: undefined,
                            writable: true,
                            enumerable: false,
                            configurable: true
                        });
                    }
                    if ('AudioWorkletNode' in w) {
                        nativeDefineProperty(w, 'AudioWorkletNode', {
                            value: undefined,
                            writable: true,
                            enumerable: false,
                            configurable: true
                        });
                    }
                } catch (_) {}
            }

            if (w.MediaDevices && w.MediaDevices.prototype && w.MediaDevices.prototype.enumerateDevices) {
                const origEnumerateDevices = w.MediaDevices.prototype.enumerateDevices;
                const mdiProto = w.MediaDeviceInfo ? w.MediaDeviceInfo.prototype : null;
                if (mdiProto && !iceOrAudioPatched.has(mdiProto)) {
                    iceOrAudioPatched.add(mdiProto);
                    for (const prop of ['deviceId', 'kind', 'label', 'groupId']) {
                        const desc = nativeGetOwnPropertyDescriptor(mdiProto, prop);
                        if (desc && desc.get && desc.configurable) {
                            const origG = desc.get;
                            nativeDefineProperty(mdiProto, prop, {
                                get: registerNative(function() {
                                    const synth = syntheticMediaDevices.get(this);
                                    if (synth) return synth[prop];
                                    return origG.call(this);
                                }, 'get ' + prop, origG),
                                enumerable: desc.enumerable,
                                configurable: desc.configurable
                            });
                        }
                    }
                    if (typeof mdiProto.toJSON === 'function') {
                        const origToJson = mdiProto.toJSON;
                        mdiProto.toJSON = registerNative(function() {
                            const synth = syntheticMediaDevices.get(this);
                            if (synth) {
                                return {
                                    deviceId: synth.deviceId,
                                    kind: synth.kind,
                                    label: synth.label,
                                    groupId: synth.groupId
                                };
                            }
                            return origToJson.call(this);
                        }, 'toJSON', origToJson);
                    }
                }
                const makeSyntheticMediaDevice = function(kind) {
                    const proto = mdiProto || Object.prototype;
                    const obj = nativeCreate(proto);
                    const data = { deviceId: '', kind: kind, label: '', groupId: '' };
                    if (mdiProto) {
                        syntheticMediaDevices.set(obj, data);
                    } else {
                        nativeDefineProperties(obj, {
                            deviceId: { value: '', enumerable: false, configurable: true },
                            kind: { value: kind, enumerable: false, configurable: true },
                            label: { value: '', enumerable: false, configurable: true },
                            groupId: { value: '', enumerable: false, configurable: true },
                            toJSON: {
                                value: registerNative(function() {
                                    return { deviceId: this.deviceId, kind: this.kind, label: this.label, groupId: this.groupId };
                                }, 'toJSON'),
                                enumerable: false,
                                configurable: true
                            }
                        });
                    }
                    return obj;
                };
                w.MediaDevices.prototype.enumerateDevices = registerNative(function() {
                    const fallback = function() {
                        return [
                            makeSyntheticMediaDevice("audioinput"),
                            makeSyntheticMediaDevice("videoinput"),
                            makeSyntheticMediaDevice("audiooutput")
                        ];
                    };
                    try {
                        const p = origEnumerateDevices.apply(this, arguments);
                        if (p && typeof p.then === 'function') {
                            return p.then(function(devices) {
                                if (Array.isArray(devices) && devices.some(function(d) { return d && typeof d.label === 'string' && d.label.length > 0; })) {
                                    return devices;
                                }
                                return fallback();
                            }, function() {
                                return fallback();
                            });
                        }
                    } catch (_) {}
                    return w.Promise ? w.Promise.resolve(fallback()) : Promise.resolve(fallback());
                }, 'enumerateDevices', origEnumerateDevices);
            }
        } catch (_) {}
    }

    if (typeof window !== 'undefined') applyAudioAndHardwarePatch(window);
    realmPatchers.push(applyAudioAndHardwarePatch);

