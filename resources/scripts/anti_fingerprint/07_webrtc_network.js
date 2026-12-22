    // --- 12. WebRTC Local IP & Host ICE Candidate Masking ---
    function applyWebRTCAndDevicePatch(w) {
        if (!w) return;
        try {
            if (w.RTCPeerConnection && w.RTCPeerConnection.prototype) {
                const PRIV_V4_RE = /(192\.168\.\d+\.\d+|10\.\d+\.\d+\.\d+|172\.(?:1[6-9]|2\d|3[0-1])\.\d+\.\d+|127\.\d+\.\d+\.\d+|169\.254\.\d+\.\d+|100\.(?:6[4-9]|[7-9]\d|1[01]\d|12[0-7])\.\d+\.\d+)/;
                const PRIV_V6_RE = /(?:^|[\s:])(?:fe[89ab][0-9a-f]:|f[cd][0-9a-f]{2}:)[0-9a-f:]+|(?:^|[\s:])::1(?=$|[\s:%])|::ffff:(?:7f[0-9a-f]{2}|0?a[0-9a-f]{2}|a9fe|c0a8|ac1[0-9a-f]|64[4-7][0-9a-f]):[0-9a-f]{1,4}(?=$|[\s:%])/i;
                const MDNS_RE = /[a-z0-9-]+\.local\b/i;
                const HOST_TYP_RE = /\btyp\s+host\b/i;

                function isSensitiveIceText(str) {
                    if (!str || typeof str !== 'string') return false;
                    return safeRegexTest(PRIV_V4_RE, str) || safeRegexTest(PRIV_V6_RE, str) || safeRegexTest(MDNS_RE, str);
                }

                function isHostIceCandidateObj(c) {
                    if (!c) return false;
                    return c.type === 'host' || (typeof c.candidate === 'string' && safeRegexTest(HOST_TYP_RE, c.candidate));
                }

                function shouldDropIceEvent(event) {
                    const c = event && event.candidate;
                    if (!c) return false;
                    if (isHostIceCandidateObj(c) || isSensitiveIceText(c.candidate) || isSensitiveIceText(c.address)) {
                        recordDefense('webrtc', 1);
                        return true;
                    }
                    return false;
                }

                function sanitizeSdp(sdp) {
                    if (!sdp || typeof sdp !== 'string') return sdp;
                    const sep = sdp.includes('\r\n') ? '\r\n' : '\n';
                    const lines = nativeStrSplit.call(sdp, sep);
                    const kept = [];
                    let changed = false;

                    for (let i = 0; i < lines.length; i++) {
                        const line = lines[i];
                        if (safeRegexTest(/^a=candidate:/i, line) && (isSensitiveIceText(line) || safeRegexTest(HOST_TYP_RE, line))) {
                            changed = true;
                            continue;
                        }
                        let updated = safeRegexReplace(
                            line,
                            /(^|[\s:])(IP4\s+)(192\.168\.\d+\.\d+|10\.\d+\.\d+\.\d+|172\.(?:1[6-9]|2\d|3[0-1])\.\d+\.\d+|127\.\d+\.\d+\.\d+|169\.254\.\d+\.\d+|100\.(?:6[4-9]|[7-9]\d|1[01]\d|12[0-7])\.\d+\.\d+)/g,
                            (m) => m[1] + m[2] + '0.0.0.0'
                        );
                        updated = safeRegexReplace(
                            updated,
                            /(^|[\s:])(IP6\s+)(?!::(?:\s|$))[0-9a-f:.]+(?:%[^\s]+)?/ig,
                            (m) => m[1] + m[2] + '::'
                        );
                        updated = safeRegexReplace(updated, /[a-z0-9-]+\.local\b/ig, '0.0.0.0');
                        if (updated !== line) changed = true;
                        kept.push(updated);
                    }

                    if (changed) {
                        recordDefense('webrtc', 1);
                        return kept.join(sep);
                    }
                    return sdp;
                }

                const RtcSdpCtor = w.RTCSessionDescription || (typeof RTCSessionDescription !== 'undefined' ? RTCSessionDescription : null);
                function sanitizeSessionDesc(desc) {
                    if (!desc || !desc.sdp) return desc;
                    const cleanSdp = sanitizeSdp(desc.sdp);
                    if (cleanSdp === desc.sdp) return desc;
                    try {
                        if (RtcSdpCtor) {
                            return new RtcSdpCtor({ type: desc.type, sdp: cleanSdp });
                        }
                    } catch (_) {}
                    return {
                        type: desc.type,
                        sdp: cleanSdp,
                        toJSON: function() { return { type: this.type, sdp: this.sdp }; }
                    };
                }

                function wrapSdpMethod(proto, methodName) {
                    const origMethod = proto[methodName];
                    if (!origMethod) return;
                    proto[methodName] = registerNative(function(firstArg) {
                        if (typeof firstArg === 'function') {
                            const args = Array.prototype.slice.call(arguments);
                            const origSuccess = args[0];
                            args[0] = function(desc) {
                                return origSuccess.call(this, sanitizeSessionDesc(desc));
                            };
                            return origMethod.apply(this, args);
                        }
                        const ret = origMethod.apply(this, arguments);
                        if (ret && typeof ret.then === 'function') {
                            return ret.then(sanitizeSessionDesc);
                        }
                        return ret;
                    }, methodName, origMethod);
                }

                const rpcProto = w.RTCPeerConnection.prototype;
                wrapSdpMethod(rpcProto, 'createOffer');
                wrapSdpMethod(rpcProto, 'createAnswer');

                if (typeof rpcProto.setLocalDescription === 'function') {
                    const origSetLocalDesc = rpcProto.setLocalDescription;
                    rpcProto.setLocalDescription = registerNative(function(desc) {
                        if (desc && typeof desc === 'object' && typeof desc.sdp === 'string') {
                            const args = Array.prototype.slice.call(arguments);
                            args[0] = sanitizeSessionDesc(desc);
                            return origSetLocalDesc.apply(this, args);
                        }
                        return origSetLocalDesc.apply(this, arguments);
                    }, 'setLocalDescription', origSetLocalDesc);
                }

                const isPrivateCandidateAddr = (addr) => {
                    if (typeof addr !== 'string' || !addr) return false;
                    const trimmed = addr.trim();
                    const hostLike = (trimmed.indexOf(':') !== -1 && !trimmed.startsWith('['))
                        ? ('[' + trimmed + ']')
                        : trimmed;
                    return isPrivateOrLocalHost(hostLike) || isSensitiveIceText(trimmed);
                };

                const redactCand = (cand) => {
                    if (!cand || typeof cand !== 'object') return cand;
                    const addr = cand.address || cand.ip || '';
                    if (isHostIceCandidateObj(cand) || isPrivateCandidateAddr(addr) || isSensitiveIceText(cand.candidate)) {
                        return null;
                    }
                    return cand;
                };

                function shouldDropIceErrorEvent(event) {
                    if (!event || typeof event !== 'object') return false;
                    if (event.address && isPrivateCandidateAddr(String(event.address))) {
                        recordDefense('webrtc', 1);
                        return true;
                    }
                    if (typeof event.url === 'string' && event.url) {
                        if (isSensitiveIceText(event.url)) {
                            recordDefense('webrtc', 1);
                            return true;
                        }
                        try {
                            const m = /^[a-z0-9+.-]+:(?:\/\/)?(\[[^\]]+\]|[^/:?#]+)/i.exec(event.url);
                            if (m && m[1] && isPrivateOrLocalHost(m[1])) {
                                recordDefense('webrtc', 1);
                                return true;
                            }
                        } catch (_) {}
                    }
                    return false;
                }

                if (w.RTCIceTransport && w.RTCIceTransport.prototype) {
                    if (typeof w.RTCIceTransport.prototype.getSelectedCandidatePair === 'function') {
                        const origGetPair = w.RTCIceTransport.prototype.getSelectedCandidatePair;
                        w.RTCIceTransport.prototype.getSelectedCandidatePair = registerNative(function() {
                            const pair = origGetPair.apply(this, arguments);
                            if (!pair || typeof pair !== 'object') return pair;
                            const local = redactCand(pair.local);
                            if (!local) return null;
                            return { local: local, remote: pair.remote };
                        }, 'getSelectedCandidatePair', origGetPair);
                    }
                    if (typeof w.RTCIceTransport.prototype.getLocalCandidates === 'function') {
                        const origGetLocalCands = w.RTCIceTransport.prototype.getLocalCandidates;
                        w.RTCIceTransport.prototype.getLocalCandidates = registerNative(function() {
                            const list = origGetLocalCands.apply(this, arguments);
                            if (!Array.isArray(list)) return list;
                            const filtered = [];
                            for (let i = 0; i < list.length; i++) {
                                if (redactCand(list[i])) {
                                    filtered.push(list[i]);
                                }
                            }
                            return filtered;
                        }, 'getLocalCandidates', origGetLocalCands);
                    }
                }

                const sdpProps = ['localDescription', 'currentLocalDescription', 'pendingLocalDescription'];
                for (let i = 0; i < sdpProps.length; i++) {
                    const propName = sdpProps[i];
                    const desc = nativeGetOwnPropertyDescriptor(rpcProto, propName);
                    if (desc && desc.get) {
                        const origGet = desc.get;
                        nativeDefineProperty(rpcProto, propName, {
                            get: registerNative(function() {
                                return sanitizeSessionDesc(origGet.call(this));
                            }, 'get ' + propName),
                            enumerable: desc.enumerable,
                            configurable: desc.configurable
                        });
                    }
                }

                const iceCandidateDesc = nativeGetOwnPropertyDescriptor(rpcProto, 'onicecandidate');
                const iceCandidateHandlers = new WeakMap();
                if (iceCandidateDesc && iceCandidateDesc.set) {
                    const origGetIceCandidate = iceCandidateDesc.get;
                    const origSetIceCandidate = iceCandidateDesc.set;
                    nativeDefineProperty(rpcProto, 'onicecandidate', {
                        get: registerNative(function() {
                            if (origGetIceCandidate) origGetIceCandidate.call(this);
                            return iceCandidateHandlers.has(this) ? iceCandidateHandlers.get(this) : null;
                        }, 'get onicecandidate', origGetIceCandidate),
                        set: registerNative(function(handler) {
                            iceCandidateHandlers.set(this, typeof handler === 'function' ? handler : null);
                            if (typeof handler === 'function') {
                                const wrappedHandler = function(event) {
                                    if (shouldDropIceEvent(event)) return;
                                    return handler.apply(this, arguments);
                                };
                                return origSetIceCandidate.call(this, wrappedHandler);
                            }
                            return origSetIceCandidate.call(this, handler);
                        }, 'set onicecandidate', origSetIceCandidate),
                        enumerable: iceCandidateDesc.enumerable,
                        configurable: iceCandidateDesc.configurable
                    });
                }

                const iceCandidateErrorDesc = nativeGetOwnPropertyDescriptor(rpcProto, 'onicecandidateerror');
                const iceCandidateErrorHandlers = new WeakMap();
                if (iceCandidateErrorDesc && iceCandidateErrorDesc.set) {
                    const origGetIceCandidateErr = iceCandidateErrorDesc.get;
                    const origSetIceCandidateErr = iceCandidateErrorDesc.set;
                    nativeDefineProperty(rpcProto, 'onicecandidateerror', {
                        get: registerNative(function() {
                            if (origGetIceCandidateErr) origGetIceCandidateErr.call(this);
                            return iceCandidateErrorHandlers.has(this) ? iceCandidateErrorHandlers.get(this) : null;
                        }, 'get onicecandidateerror', origGetIceCandidateErr),
                        set: registerNative(function(handler) {
                            iceCandidateErrorHandlers.set(this, typeof handler === 'function' ? handler : null);
                            if (typeof handler === 'function') {
                                const wrappedHandler = function(event) {
                                    if (shouldDropIceErrorEvent(event)) return;
                                    return handler.apply(this, arguments);
                                };
                                return origSetIceCandidateErr.call(this, wrappedHandler);
                            }
                            return origSetIceCandidateErr.call(this, handler);
                        }, 'set onicecandidateerror', origSetIceCandidateErr),
                        enumerable: iceCandidateErrorDesc.enumerable,
                        configurable: iceCandidateErrorDesc.configurable
                    });
                }

                const listenerTargetProto = (w.EventTarget && w.EventTarget.prototype) ? w.EventTarget.prototype : rpcProto;
                const origTargetAddEventListener = listenerTargetProto.addEventListener;
                const origTargetRemoveEventListener = listenerTargetProto.removeEventListener;
                const iceListenerWrappers = new WeakMap();
                const iceErrorListenerWrappers = new WeakMap();
                const isRtcInst = (obj) => (w.RTCPeerConnection && obj instanceof w.RTCPeerConnection) ||
                    (typeof RTCPeerConnection !== 'undefined' && obj instanceof RTCPeerConnection);

                if (origTargetAddEventListener) {
                    listenerTargetProto.addEventListener = registerNative(function(type, listener, options) {
                        const typeStr = String(type);
                        if ((typeStr === 'icecandidate' || typeStr === 'icecandidateerror') && isRtcInst(this) && listener && (typeof listener === 'function' || typeof listener === 'object')) {
                            const map = typeStr === 'icecandidateerror' ? iceErrorListenerWrappers : iceListenerWrappers;
                            const dropFn = typeStr === 'icecandidateerror' ? shouldDropIceErrorEvent : shouldDropIceEvent;
                            let wrapped = map.get(listener);
                            if (!wrapped) {
                                wrapped = typeof listener === 'function'
                                    ? function(event) {
                                        if (dropFn(event)) return;
                                        return listener.apply(this, arguments);
                                    }
                                    : {
                                        handleEvent: function(event) {
                                            if (dropFn(event)) return;
                                            if (typeof listener.handleEvent === 'function') {
                                                return listener.handleEvent(event);
                                            }
                                        }
                                    };
                                map.set(listener, wrapped);
                            }
                            return origTargetAddEventListener.call(this, typeStr, wrapped, options);
                        }
                        return origTargetAddEventListener.call(this, typeStr, listener, options);
                    }, 'addEventListener', origTargetAddEventListener);
                }

                if (origTargetRemoveEventListener) {
                    listenerTargetProto.removeEventListener = registerNative(function(type, listener, options) {
                        const typeStr = String(type);
                        if ((typeStr === 'icecandidate' || typeStr === 'icecandidateerror') && isRtcInst(this) && listener) {
                            const map = typeStr === 'icecandidateerror' ? iceErrorListenerWrappers : iceListenerWrappers;
                            const wrapped = map.get(listener);
                            if (wrapped) {
                                return origTargetRemoveEventListener.call(this, typeStr, wrapped, options);
                            }
                        }
                        return origTargetRemoveEventListener.call(this, typeStr, listener, options);
                    }, 'removeEventListener', origTargetRemoveEventListener);
                }

                const sanitizedStatsMaps = new WeakMap();
                const patchRTCStatsReportProto = (proto) => {
                    if (!proto || iceOrAudioPatched.has(proto)) return;
                    iceOrAudioPatched.add(proto);
                    const sizeDesc = nativeGetOwnPropertyDescriptor(proto, 'size');
                    if (sizeDesc && typeof sizeDesc.get === 'function') {
                        const origSize = sizeDesc.get;
                        nativeDefineProperty(proto, 'size', {
                            get: registerNative(function() {
                                const m = sanitizedStatsMaps.get(this);
                                return m ? m.size : origSize.call(this);
                            }, 'get size', origSize),
                            enumerable: sizeDesc.enumerable,
                            configurable: sizeDesc.configurable
                        });
                    }
                    for (const methodName of ['get', 'has', 'entries', 'keys', 'values']) {
                        if (typeof proto[methodName] === 'function') {
                            const origMethod = proto[methodName];
                            proto[methodName] = registerNative(function() {
                                const m = sanitizedStatsMaps.get(this);
                                return m ? m[methodName].apply(m, arguments) : origMethod.apply(this, arguments);
                            }, methodName, origMethod);
                        }
                    }
                    if (typeof proto.forEach === 'function') {
                        const origForEach = proto.forEach;
                        proto.forEach = registerNative(function(cb, thisArg) {
                            const m = sanitizedStatsMaps.get(this);
                            if (!m) return origForEach.apply(this, arguments);
                            const reportObj = this;
                            m.forEach(function(val, key) {
                                cb.call(thisArg, val, key, reportObj);
                            });
                        }, 'forEach', origForEach);
                    }
                    if (typeof Symbol !== 'undefined' && Symbol.iterator && typeof proto[Symbol.iterator] === 'function') {
                        const origIter = proto[Symbol.iterator];
                        proto[Symbol.iterator] = registerNative(function() {
                            const m = sanitizedStatsMaps.get(this);
                            return m ? m[Symbol.iterator]() : origIter.call(this);
                        }, 'entries', origIter);
                    }
                };

                const sanitizeStatsPromise = (ret, statsProto) => {
                    if (!ret || typeof ret.then !== 'function') return ret;
                    return ret.then(function(report) {
                        if (!report || typeof report.forEach !== 'function') return report;
                        let redacted = false;
                        const sanitized = new Map();
                        report.forEach(function(stat, id) {
                            if (stat && (stat.type === 'local-candidate' || stat.type === 'remote-candidate')) {
                                if (stat.candidateType === 'host' || isSensitiveIceText(stat.ip) || isSensitiveIceText(stat.address) || isSensitiveIceText(stat.url)) {
                                    redacted = true;
                                    return;
                                }
                                if (nativeHasOwn.call(stat, 'relatedAddress') || stat.relatedAddress !== undefined) {
                                    redacted = true;
                                    const cleanStat = nativeAssign(nativeCreate(nativeGetPrototypeOf(stat) || Object.prototype), stat);
                                    delete cleanStat.relatedAddress;
                                    delete cleanStat.relatedPort;
                                    sanitized.set(id, cleanStat);
                                    return;
                                }
                            }
                            sanitized.set(id, stat);
                        });
                        if (redacted) {
                            recordDefense('webrtc', 1);
                            if (statsProto) {
                                const wrappedReport = nativeCreate(statsProto);
                                sanitizedStatsMaps.set(wrappedReport, sanitized);
                                return wrappedReport;
                            }
                            return sanitized;
                        }
                        return report;
                    });
                };

                if (rpcProto.getStats) {
                    const statsProto = w.RTCStatsReport && w.RTCStatsReport.prototype ? w.RTCStatsReport.prototype : null;
                    patchRTCStatsReportProto(statsProto);
                    const origGetStats = rpcProto.getStats;
                    rpcProto.getStats = registerNative(function() {
                        return sanitizeStatsPromise(origGetStats.apply(this, arguments), statsProto);
                    }, 'getStats', origGetStats);

                    for (const statsCtorName of ['RTCRtpSender', 'RTCRtpReceiver']) {
                        const ctor = w[statsCtorName];
                        if (ctor && ctor.prototype && ctor.prototype.getStats) {
                            const origPeerStats = ctor.prototype.getStats;
                            ctor.prototype.getStats = registerNative(function() {
                                return sanitizeStatsPromise(origPeerStats.apply(this, arguments), statsProto);
                            }, 'getStats', origPeerStats);
                        }
                    }
                }
            }

            try {
                if (w.Navigator && w.Navigator.prototype && w.Navigator.prototype.getGamepads) {
                    w.Navigator.prototype.getGamepads = registerNative(function() {
                        return [null, null, null, null];
                    }, 'getGamepads', w.Navigator.prototype.getGamepads);
                }
                if (w.navigator && Object.prototype.hasOwnProperty.call(w.navigator, 'getGamepads')) {
                    w.navigator.getGamepads = registerNative(function() {
                        return [null, null, null, null];
                    }, 'getGamepads', w.navigator.getGamepads);
                }
            } catch (_) {}

            try {
                if (w.SpeechSynthesis && w.SpeechSynthesis.prototype && typeof w.SpeechSynthesis.prototype.getVoices === 'function') {
                    const origGetVoices = w.SpeechSynthesis.prototype.getVoices;
                    w.SpeechSynthesis.prototype.getVoices = registerNative(function() {
                        origGetVoices.call(this);
                        return [];
                    }, 'getVoices', origGetVoices);
                } else if (w.speechSynthesis && typeof w.speechSynthesis.getVoices === 'function') {
                    w.speechSynthesis.getVoices = registerNative(function() {
                        return [];
                    }, 'getVoices', w.speechSynthesis.getVoices);
                }
            } catch (_) {}

            try {
                if (w.Navigator && w.Navigator.prototype) delete w.Navigator.prototype.userAgentData;
                if (w.navigator) delete w.navigator.userAgentData;
            } catch (_) {}
        } catch (_) {}
    }

    if (typeof window !== 'undefined') applyWebRTCAndDevicePatch(window);
    realmPatchers.push(applyWebRTCAndDevicePatch);

    // --- 14. Network Header Alignment Safeguard (Client-side XHR / Fetch) ---
    // Fallback tracker detection when the WebProcess extension is inactive.
    const shouldInterceptFetchXhr = ADBLOCK_ENABLED && !IS_ADBLOCK_EXCEPTED && !WEB_EXTENSION_ACTIVE;
    if (shouldInterceptFetchXhr && typeof window !== 'undefined' && window.fetch) {
        const origFetch = window.fetch;
        window.fetch = registerNative(function(input) {
            const url = typeof input === 'string' ? input : (input && input.url ? input.url : '');
            if (url && (url.includes('gen_204') || url.includes('client_204'))) {
                checkAndReportTracker(url, 'Telemetry Intercept');
            }
            return origFetch.apply(this, arguments).catch(err => {
                checkAndReportTracker(url, 'Blocked Network Fetch');
                throw err;
            });
        }, 'fetch', origFetch);
    }

    // --- 15. Real-Time Tracker Detection & Reporting ---
    const KNOWN_TRACKER_DOMAINS = [
        'google-analytics.com', 'googletagmanager.com', 'doubleclick.net',
        'googleadservices.com', 'googlesyndication.com', 'googletagservices.com',
        '2mdn.net', 'admob.com', 'ogads-pa.clients6.google.com',
        'facebook.net', 'connect.facebook.net', 'pixel.facebook.com',
        'mc.yandex.ru', 'mc.yandex.com', 'an.yandex.ru', 'awaps.yandex.net',
        'hotjar.com', 'hotjar.io', 'fullstory.com', 'logrocket.io', 'logrocket.com',
        'mouseflow.com', 'crazyegg.com', 'smartlook.com', 'clarity.ms',
        'criteo.com', 'criteo.net', 'scorecardresearch.com', 'comscore.com',
        'adnxs.com', 'appnexus.com', 'rubiconproject.com', 'pubmatic.com',
        'openx.net', 'casalemedia.com', 'smartadserver.com', 'adform.net',
        'teads.tv', '3lift.com', 'sharethrough.com', 'taboola.com', 'outbrain.com',
        'amazon-adsystem.com', 'adroll.com', 'quantserve.com',
        'segment.io', 'segment.com', 'mixpanel.com', 'amplitude.com', 'posthog.com',
        'heapanalytics.com', 'braze.com', 'appsflyer.com', 'adjust.com', 'branch.io',
        'chartbeat.com', 'chartbeat.net', 'parsely.com', 'optimizely.com', 'abtasty.com',
        'bat.bing.com', 'analytics.twitter.com', 'ads-twitter.com',
        'top-fwz1.mail.ru', 'analytics.tiktok.com',
        'newrelic.com', 'nr-data.net', 'bugsnag.com', 'browser-intake-datadoghq.com', 'sentry.io'
    ];

    function matchesTrackerDomain(host, domain) {
        return host === domain || (host.length > domain.length && host.endsWith('.' + domain));
    }

    function checkAndReportTracker(rawUrl, source) {
        if (!rawUrl || typeof rawUrl !== 'string') return false;
        if (!ADBLOCK_ENABLED || IS_ADBLOCK_EXCEPTED) return false;
        try {
            const base = (typeof window !== 'undefined' && window.location && window.location.href) || 'https://localhost/';
            const parsed = new URL(rawUrl, base);
            const host = (parsed.hostname || '').toLowerCase();
            const path = (parsed.pathname || '').toLowerCase();
            if ((/(^|\.)google\.[a-z.]+$/i.test(host) || rawUrl.charCodeAt(0) === 47) &&
                (path.includes('/gen_204') || path.includes('/client_204'))) {
                sendInternalIpc('trackerBlocked', { url: rawUrl, rule: source || 'Telemetry Intercept' });
                return true;
            }
            if (/^play\.google\./i.test(host) && path.includes('/log')) {
                sendInternalIpc('trackerBlocked', { url: rawUrl, rule: source || 'Telemetry Intercept' });
                return true;
            }
            for (let i = 0; i < KNOWN_TRACKER_DOMAINS.length; i++) {
                if (matchesTrackerDomain(host, KNOWN_TRACKER_DOMAINS[i])) {
                    sendInternalIpc('trackerBlocked', {
                        url: rawUrl,
                        rule: source || 'Content Filter'
                    });
                    return true;
                }
            }
        } catch (_) {}
        return false;
    }

    if (ADBLOCK_ENABLED && !IS_ADBLOCK_EXCEPTED && !WEB_EXTENSION_ACTIVE) {
        if (typeof window !== 'undefined') {
            window.addEventListener('error', function(event) {
                const target = event && event.target;
                if (target) {
                    const src = target.src || target.href;
                    if (src) {
                        checkAndReportTracker(src, 'WebKit Content Filter');
                    }
                }
            }, true);
        }

        const coerceBeaconUrl = (url) => {
            if (typeof url === 'string') return url;
            if (url && typeof url.href === 'string') return url.href;
            return url == null ? '' : String(url);
        };

        if (typeof Navigator !== 'undefined' && Navigator.prototype && typeof Navigator.prototype.sendBeacon === 'function') {
            const origSendBeacon = Navigator.prototype.sendBeacon;
            Navigator.prototype.sendBeacon = registerNative(function(url, data) {
                if (checkAndReportTracker(coerceBeaconUrl(url), 'Beacon Telemetry')) {
                    return true;
                }
                return origSendBeacon.apply(this, arguments);
            }, 'sendBeacon', origSendBeacon);
        } else if (typeof navigator !== 'undefined' && navigator.sendBeacon) {
            const origSendBeacon = navigator.sendBeacon;
            navigator.sendBeacon = registerNative(function(url, data) {
                if (checkAndReportTracker(coerceBeaconUrl(url), 'Beacon Telemetry')) {
                    return true;
                }
                return origSendBeacon.apply(this, arguments);
            }, 'sendBeacon', origSendBeacon);
        }

        if (shouldInterceptFetchXhr && typeof window !== 'undefined' && window.XMLHttpRequest) {
            const origOpen = window.XMLHttpRequest.prototype.open;
            window.XMLHttpRequest.prototype.open = registerNative(function(method, url) {
                if (url && typeof url === 'string' && (url.includes('gen_204') || url.includes('client_204'))) {
                    checkAndReportTracker(url, 'Telemetry Intercept');
                }
                return origOpen.apply(this, arguments);
            }, 'open', origOpen);
        }
    }

    // --- 16. Cross-Origin Referrer Trimming ---
    try {
        if (typeof Document !== 'undefined' && Document.prototype) {
            const refDesc = nativeGetOwnPropertyDescriptor(Document.prototype, 'referrer');
            if (refDesc && refDesc.get && refDesc.configurable) {
                const origRefGet = refDesc.get;
                nativeDefineProperty(Document.prototype, 'referrer', {
                    get: registerNative(function() {
                        const rawRef = origRefGet.call(this);
                        if (this !== document || !rawRef) return rawRef;
                        try {
                            const currentOrigin = window.location.origin;
                            const parsed = new URL(rawRef);
                            if (parsed.origin && parsed.origin !== 'null' && parsed.origin !== currentOrigin) {
                                return STRICT_FP_MODE ? '' : (parsed.origin + '/');
                            }
                        } catch (_) {}
                        return rawRef;
                    }, 'get referrer', origRefGet),
                    enumerable: refDesc.enumerable,
                    configurable: true
                });
            }
        }
    } catch (_) {}

    // --- 17. Mask window.webkit on standard web pages ---
    try {
        const isTakePage = (typeof window !== 'undefined' && window.location && window.location.protocol === 'take:');
        if (!isTakePage && typeof window !== 'undefined') {
            try {
                delete window.webkit;
                delete Window.prototype.webkit;
            } catch (_) {}
        }
    } catch (_) {}

    // --- 17b. Guard WebSocket against public-to-local leaks and HTTPS ws:// downgrades ---
    function isPrivateOrLocalHost(rawHost) {
        if (!rawHost || typeof rawHost !== 'string') return false;
        let h = String.prototype.toLowerCase.call(rawHost).trim();
        while (h.endsWith('.')) h = h.slice(0, -1);
        if (!h) return false;
        if (h === 'localhost' || h.endsWith('.localhost') || h.endsWith('.local') || h.endsWith('.lan') || h.endsWith('.internal')) {
            return true;
        }
        if (h.startsWith('[') && h.endsWith(']')) {
            const v6 = h.slice(1, -1);
            if (v6 === '::1' || v6 === '::' || /^fe[89ab][0-9a-f]:/i.test(v6) || /^f[cd][0-9a-f]{2}:/i.test(v6)) {
                return true;
            }
            if (v6.startsWith('::ffff:')) {
                const mapped = v6.slice(7);
                if (/^\d+\.\d+\.\d+\.\d+$/.test(mapped)) {
                    return isPrivateOrLocalHost(mapped);
                }
                const parts = mapped.split(':');
                if (parts.length === 2) {
                    const hi = parseInt(parts[0], 16);
                    const lo = parseInt(parts[1], 16);
                    if (Number.isFinite(hi) && Number.isFinite(lo)) {
                        const ip = `${(hi >>> 8) & 255}.${hi & 255}.${(lo >>> 8) & 255}.${lo & 255}`;
                        return isPrivateOrLocalHost(ip);
                    }
                }
                return true;
            }
            return false;
        }
        const m = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/.exec(h);
        if (!m) return false;
        const a = Number(m[1]);
        const b = Number(m[2]);
        if (a === 0 || a === 10 || a === 127) return true;
        if (a === 169 && b === 254) return true;
        if (a === 172 && b >= 16 && b <= 31) return true;
        if (a === 192 && b === 168) return true;
        if (a === 100 && b >= 64 && b <= 127) return true;
        return false;
    }

    function installWebSocketGuard(w) {
        if (!w || typeof w.WebSocket !== 'function') return;
        const OrigWS = w.WebSocket;
        const OrigURL = w.URL || (typeof URL !== 'undefined' ? URL : null);
        if (!OrigURL) return;

        function WrappedWebSocket(url, protocols) {
            if (!(this instanceof WrappedWebSocket)) {
                throw new TypeError("Failed to construct 'WebSocket': Please use the 'new' operator.");
            }
            let targetUrl = url;
            try {
                const pageLoc = w.location;
                if (pageLoc && (pageLoc.protocol === 'http:' || pageLoc.protocol === 'https:')) {
                    const pageHost = pageLoc.hostname || '';
                    const pageIsLocal = isPrivateOrLocalHost(pageHost);
                    const parsed = new OrigURL(String(url), pageLoc.href);
                    if (parsed.protocol === 'ws:' || parsed.protocol === 'wss:') {
                        const targetIsLocal = isPrivateOrLocalHost(parsed.hostname);
                        if (!pageIsLocal && targetIsLocal) {
                            const DOMExc = w.DOMException || (typeof DOMException !== 'undefined' ? DOMException : null);
                            if (DOMExc) {
                                throw new DOMExc('The operation is insecure.', 'SecurityError');
                            }
                            const err = new Error('The operation is insecure.');
                            err.name = 'SecurityError';
                            throw err;
                        }
                        if (pageLoc.protocol === 'https:' && parsed.protocol === 'ws:' && !targetIsLocal) {
                            parsed.protocol = 'wss:';
                            targetUrl = parsed.href;
                        }
                    }
                }
            } catch (err) {
                if (err && err.name === 'SecurityError') {
                    throw err;
                }
            }
            return arguments.length >= 2 ? new OrigWS(targetUrl, protocols) : new OrigWS(targetUrl);
        }

        try {
            WrappedWebSocket.prototype = OrigWS.prototype;
            nativeDefineProperty(OrigWS.prototype, 'constructor', {
                value: WrappedWebSocket,
                writable: true,
                enumerable: false,
                configurable: true
            });
            for (const c of [['CONNECTING', 0], ['OPEN', 1], ['CLOSING', 2], ['CLOSED', 3]]) {
                nativeDefineProperty(WrappedWebSocket, c[0], {
                    value: c[1],
                    writable: false,
                    enumerable: true,
                    configurable: false
                });
            }
            nativeDefineProperty(w, 'WebSocket', {
                value: registerNativeCtor(WrappedWebSocket, 'WebSocket'),
                writable: true,
                enumerable: false,
                configurable: true
            });
        } catch (_) {}
    }

    if (typeof window !== 'undefined') installWebSocketGuard(window);
    realmPatchers.push(installWebSocketGuard);

