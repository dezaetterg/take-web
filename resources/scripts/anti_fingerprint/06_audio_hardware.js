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

    if (typeof OfflineAudioCompletionEvent !== 'undefined' && OfflineAudioCompletionEvent.prototype) {
        const renderedDesc = Object.getOwnPropertyDescriptor(OfflineAudioCompletionEvent.prototype, 'renderedBuffer');
        if (renderedDesc && renderedDesc.get) {
            const origGetRendered = renderedDesc.get;
            Object.defineProperty(OfflineAudioCompletionEvent.prototype, 'renderedBuffer', {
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
    if (typeof OfflineAudioContext !== 'undefined' && OfflineAudioContext.prototype) {
        offlineProtos.push(OfflineAudioContext.prototype);
    }
    if (typeof webkitOfflineAudioContext !== 'undefined' && webkitOfflineAudioContext.prototype &&
        offlineProtos.indexOf(webkitOfflineAudioContext.prototype) === -1) {
        offlineProtos.push(webkitOfflineAudioContext.prototype);
    }
    for (const offlineProto of offlineProtos) {
        if (!offlineProto.startRendering) continue;
        const origStartRendering = offlineProto.startRendering;
        const hookedStartRendering = function() {
            const ret = origStartRendering.apply(this, arguments);
            if (ret && typeof ret.then === 'function') {
                return ret.then(function(renderedBuffer) {
                    markReadOnlyBuffer(renderedBuffer);
                    return renderedBuffer;
                });
            }
            return ret;
        };
        offlineProto.startRendering = registerNative(hookedStartRendering, 'startRendering', origStartRendering);

        const oncompleteDesc = Object.getOwnPropertyDescriptor(offlineProto, 'oncomplete');
        if (oncompleteDesc && oncompleteDesc.set) {
            const origSetOnComplete = oncompleteDesc.set;
            const hookedSetOnComplete = function(handler) {
                if (typeof handler === 'function') {
                    const wrapped = function(ev) {
                        if (ev && ev.renderedBuffer) markReadOnlyBuffer(ev.renderedBuffer);
                        return handler.apply(this, arguments);
                    };
                    return origSetOnComplete.call(this, wrapped);
                }
                return origSetOnComplete.call(this, handler);
            };
            Object.defineProperty(offlineProto, 'oncomplete', {
                get: oncompleteDesc.get,
                set: registerNative(hookedSetOnComplete, 'set oncomplete'),
                enumerable: oncompleteDesc.enumerable,
                configurable: oncompleteDesc.configurable
            });
        }

        if (offlineProto.addEventListener) {
            const origOfflineAddListener = offlineProto.addEventListener;
            const wrappedCompleteListeners = new WeakMap();
            const hookedOfflineAddListener = function(type, listener, options) {
                if (type === 'complete' && typeof listener === 'function') {
                    let wrapped = wrappedCompleteListeners.get(listener);
                    if (!wrapped) {
                        wrapped = function(ev) {
                            if (ev && ev.renderedBuffer) markReadOnlyBuffer(ev.renderedBuffer);
                            return listener.apply(this, arguments);
                        };
                        wrappedCompleteListeners.set(listener, wrapped);
                    }
                    return origOfflineAddListener.call(this, type, wrapped, options);
                }
                return origOfflineAddListener.apply(this, arguments);
            };
            offlineProto.addEventListener = registerNative(hookedOfflineAddListener, 'addEventListener', origOfflineAddListener);
        }
    }

    const audioCtxProto = typeof BaseAudioContext !== 'undefined'
        ? BaseAudioContext.prototype
        : (typeof AudioContext !== 'undefined' ? AudioContext.prototype : null);
    if (audioCtxProto && audioCtxProto.decodeAudioData) {
        const origDecodeAudioData = audioCtxProto.decodeAudioData;
        const hookedDecodeAudioData = function(audioData, successCallback, errorCallback) {
            const wrappedSuccess = typeof successCallback === 'function'
                ? function(decoded) {
                    markReadOnlyBuffer(decoded);
                    return successCallback.apply(this, arguments);
                }
                : undefined;
            const args = wrappedSuccess
                ? [audioData, wrappedSuccess, errorCallback]
                : arguments;
            const ret = origDecodeAudioData.apply(this, args);
            if (ret && typeof ret.then === 'function') {
                return ret.then(function(decoded) {
                    markReadOnlyBuffer(decoded);
                    return decoded;
                });
            }
            return ret;
        };
        audioCtxProto.decodeAudioData = registerNative(hookedDecodeAudioData, 'decodeAudioData', origDecodeAudioData);
    }

    if (typeof AudioBuffer !== 'undefined') {
        const origGetChannelData = AudioBuffer.prototype.getChannelData;
        const hookedGetChannelData = function(channel) {
            const buffer = origGetChannelData.apply(this, arguments);
            try {
                if (buffer && readOnlyAudioBuffers.has(this)) {
                    let perBufferMap = clonedChannelCache.get(this);
                    if (!perBufferMap) {
                        perBufferMap = new Map();
                        clonedChannelCache.set(this, perBufferMap);
                    }
                    if (perBufferMap.has(channel)) {
                        return perBufferMap.get(channel);
                    }
                    const clone = new Float32Array(buffer);
                    const len = clone.length;
                    const seed = (getDomainSeed() ^ 0xA5A5A5A5 ^ ((channel | 0) * 997)) >>> 0;
                    const prng = createPrng(seed);
                    const audioScale = getDomainAudioScale();
                    for (let i = 0; i < len; i++) {
                        clone[i] = clone[i] * audioScale + (prng() - 0.5) * 1e-5;
                    }
                    perBufferMap.set(channel, clone);
                    recordDefense('audio', 1);
                    return clone;
                }
            } catch (_) {}
            return buffer;
        };
        AudioBuffer.prototype.getChannelData = registerNative(hookedGetChannelData, 'getChannelData');

        if (AudioBuffer.prototype.copyFromChannel) {
            const origCopyFromChannel = AudioBuffer.prototype.copyFromChannel;
            const hookedCopyFromChannel = function(destination, channelNumber, startInChannel) {
                origCopyFromChannel.apply(this, arguments);
                try {
                    if (destination && !farbledDestinations.has(destination)) {
                        farbledDestinations.add(destination);
                        recordDefense('audio', 1);
                        const len = destination.length;
                        const seed = (getDomainSeed() ^ 0xA5A5A5A5 ^ ((channelNumber | 0) * 997) ^ ((startInChannel | 0) * 31)) >>> 0;
                        const prng = createPrng(seed);
                        const audioScale = getDomainAudioScale();
                        for (let i = 0; i < len; i++) {
                            destination[i] = destination[i] * audioScale + (prng() - 0.5) * 1e-5;
                        }
                    }
                } catch (_) {}
            };
            AudioBuffer.prototype.copyFromChannel = registerNative(hookedCopyFromChannel, 'copyFromChannel');
        }
    }

    if (typeof AudioProcessingEvent !== 'undefined' && AudioProcessingEvent.prototype) {
        const origInputBufDesc = Object.getOwnPropertyDescriptor(AudioProcessingEvent.prototype, 'inputBuffer');
        if (origInputBufDesc && origInputBufDesc.get) {
            const origGetInputBuf = origInputBufDesc.get;
            Object.defineProperty(AudioProcessingEvent.prototype, 'inputBuffer', {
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

    if (typeof AnalyserNode !== 'undefined') {
        const origGetFloatFreq = AnalyserNode.prototype.getFloatFrequencyData;
        const hookedGetFloatFreq = function(array) {
            origGetFloatFreq.apply(this, arguments);
            try {
                if (array && array.length > 0) {
                    recordDefense('audio', 1);
                    const seed = (getDomainSeed() ^ 0x5A5A5A5A) >>> 0;
                    const prng = createPrng(seed);
                    for (let i = 0; i < array.length; i += 10) {
                        array[i] += (prng() - 0.5) * 1e-3;
                    }
                }
            } catch (_) {}
        };
        AnalyserNode.prototype.getFloatFrequencyData = registerNative(hookedGetFloatFreq, 'getFloatFrequencyData');

        const origGetByteFreq = AnalyserNode.prototype.getByteFrequencyData;
        const hookedGetByteFreq = function(array) {
            origGetByteFreq.apply(this, arguments);
            try {
                if (array && array.length > 0) {
                    recordDefense('audio', 1);
                    const seed = (getDomainSeed() ^ 0xC3C3C3C3) >>> 0;
                    const prng = createPrng(seed);
                    for (let i = 0; i < array.length; i += 10) {
                        array[i] = Math.max(0, Math.min(255, array[i] + (prng() < 0.5 ? 1 : -1)));
                    }
                }
            } catch (_) {}
        };
        AnalyserNode.prototype.getByteFrequencyData = registerNative(hookedGetByteFreq, 'getByteFrequencyData');

        if (AnalyserNode.prototype.getFloatTimeDomainData) {
            const origGetFloatTime = AnalyserNode.prototype.getFloatTimeDomainData;
            const hookedGetFloatTime = function(array) {
                origGetFloatTime.apply(this, arguments);
                try {
                    if (array && array.length > 0) {
                        recordDefense('audio', 1);
                        const seed = (getDomainSeed() ^ 0x3C3C3C3C) >>> 0;
                        const prng = createPrng(seed);
                        for (let i = 0; i < array.length; i += 10) {
                            array[i] += (prng() - 0.5) * 1e-5;
                        }
                    }
                } catch (_) {}
            };
            AnalyserNode.prototype.getFloatTimeDomainData = registerNative(hookedGetFloatTime, 'getFloatTimeDomainData');
        }
    }

    // --- 9. Battery API Protection ---
    if (typeof navigator !== 'undefined' && 'getBattery' in navigator) {
        const fakeBattery = {
            charging: true,
            chargingTime: 0,
            dischargingTime: Infinity,
            level: 1.0,
            addEventListener: function() {},
            removeEventListener: function() {},
            dispatchEvent: function() { return false; }
        };
        const hookedGetBattery = function() {
            return Promise.resolve(fakeBattery);
        };
        navigator.getBattery = registerNative(hookedGetBattery, 'getBattery');
    }

    // --- 10. High-Resolution Timer Coarsening (Anti-Clock Skew & Side-Channel Shield) ---
    // Balanced uses 2ms steps to preserve React/Comet frame slicing; Strict enforces 20ms steps.
    const TIMER_RESOLUTION_MS = STRICT_FP_MODE ? 20 : 2;

    if (typeof performance !== 'undefined' && performance.now) {
        const origPerfNow = performance.now;
        const hookedPerfNow = function() {
            if (++timerHitsInWindow <= 10) {
                recordDefense('timers', 1);
            }
            const raw = origPerfNow.call(performance);
            return Math.floor(raw / TIMER_RESOLUTION_MS) * TIMER_RESOLUTION_MS;
        };
        performance.now = registerNative(hookedPerfNow, 'now');
    }

    // --- 11. MediaDevices Enumeration Protection ---
    // Prevents fingerprinting via hardware microphones, webcams, and persistent device IDs
    // before permission is granted, while preserving real MediaDeviceInfo prototype and post-permission devices.
    if (typeof MediaDevices !== 'undefined' && MediaDevices.prototype.enumerateDevices) {
        const origEnumerateDevices = MediaDevices.prototype.enumerateDevices;
        const makeSyntheticMediaDevice = function(kind) {
            const proto = (typeof MediaDeviceInfo !== 'undefined' && MediaDeviceInfo.prototype)
                ? MediaDeviceInfo.prototype
                : Object.prototype;
            const obj = Object.create(proto);
            Object.defineProperties(obj, {
                deviceId: { value: "default", enumerable: true, configurable: true },
                kind: { value: kind, enumerable: true, configurable: true },
                label: { value: "", enumerable: true, configurable: true },
                groupId: { value: "group-default", enumerable: true, configurable: true },
                toJSON: {
                    value: registerNative(function() {
                        return { deviceId: this.deviceId, kind: this.kind, label: this.label, groupId: this.groupId };
                    }, 'toJSON'),
                    enumerable: false,
                    configurable: true
                }
            });
            return obj;
        };
        const hookedEnumerateDevices = function() {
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
            return Promise.resolve(fallback());
        };
        MediaDevices.prototype.enumerateDevices = registerNative(hookedEnumerateDevices, 'enumerateDevices', origEnumerateDevices);
    }

