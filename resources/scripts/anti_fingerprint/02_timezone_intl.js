    // --- 3. Time Zone & Date Masking (Strict mode: UTC; Balanced mode: native host timezone) ---
    const SAFE_DEFAULT_LOCALE = (() => {
        try {
            const rawLang = (typeof window !== 'undefined' && window.__TAKE_LANG__) || '/*__TAKE_NAV_LANG__*/';
            return (rawLang && rawLang.indexOf('/*') === -1) ? rawLang : 'en-US';
        } catch (_) {
            return 'en-US';
        }
    })();

    const SPOOFED_TIMEZONE = STRICT_FP_MODE ? 'UTC' : null;

    function tzOffsetMinutes() {
        return 0;
    }

    function utcWall(dateObj) {
        const WEEKDAYS = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
        const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
        const pad2 = (n) => (n < 10 ? '0' + n : String(n));
        const yr = String(dateObj.getUTCFullYear()).padStart(4, '0');
        const datePart = WEEKDAYS[dateObj.getUTCDay()] + ' ' + MONTHS[dateObj.getUTCMonth()] + ' ' + pad2(dateObj.getUTCDate()) + ' ' + yr;
        const timeHms = pad2(dateObj.getUTCHours()) + ':' + pad2(dateObj.getUTCMinutes()) + ':' + pad2(dateObj.getUTCSeconds());
        return { datePart, timePart: timeHms + ' GMT+0000 (Coordinated Universal Time)' };
    }

    function installDateAndIntlSpoof(scope, tzName, defaultLocale, wrapFn, wrapCtorFn) {
        const nativeWrap = typeof wrapFn === 'function' ? wrapFn : (fn) => fn;
        const nativeCtorWrap = typeof wrapCtorFn === 'function' ? wrapCtorFn : (fn) => fn;
        const hasTzSpoof = typeof tzName === 'string' && tzName.length > 0;
        const isDefaultLocaleArg = (loc) => loc === undefined || (Array.isArray(loc) && loc.length === 0);
        const injectTzLocale = (locales, options) => {
            const nextLocales = (isDefaultLocaleArg(locales) && defaultLocale) ? defaultLocale : locales;
            if (!hasTzSpoof || (options && typeof options === 'object' && options.timeZone !== undefined)) {
                return [nextLocales, options];
            }
            const nextOptions = options ? Object.assign({}, options) : {};
            nextOptions.timeZone = tzName;
            return [nextLocales, nextOptions];
        };

        let tzAlreadyNative = !hasTzSpoof;
        let locAlreadyNative = !defaultLocale;
        try {
            if (typeof scope.Intl !== 'undefined' && scope.Intl.DateTimeFormat) {
                const nativeResolved = new scope.Intl.DateTimeFormat().resolvedOptions();
                if (hasTzSpoof && nativeResolved && nativeResolved.timeZone === tzName) {
                    tzAlreadyNative = true;
                }
                if (defaultLocale && nativeResolved && nativeResolved.locale === defaultLocale) {
                    locAlreadyNative = true;
                }
            }
        } catch (_) {}

        if ((!tzAlreadyNative || !locAlreadyNative) && typeof scope.Intl !== 'undefined' && scope.Intl.DateTimeFormat) {
            const OrigDTF = scope.Intl.DateTimeFormat;
            const origResolvedOptions = OrigDTF.prototype.resolvedOptions;
            try {
                if (hasTzSpoof) {
                    OrigDTF.prototype.resolvedOptions = nativeWrap(function() {
                        const opts = origResolvedOptions.apply(this, arguments);
                        if (!opts.timeZone || opts.timeZone === tzName) {
                            opts.timeZone = tzName;
                        }
                        return opts;
                    }, 'resolvedOptions', origResolvedOptions);
                }
                const dtfProxy = nativeCtorWrap(new Proxy(OrigDTF, {
                    construct(target, args, newTarget) {
                        try {
                            const pair = injectTzLocale(args[0], args[1]);
                            return Reflect.construct(target, pair, newTarget === dtfProxy ? target : newTarget);
                        } catch (err) {
                            if (typeof scrubUserScriptStack === 'function') scrubUserScriptStack(err);
                            throw err;
                        }
                    },
                    apply(target, thisArg, args) {
                        try {
                            const pair = injectTzLocale(args[0], args[1]);
                            return Reflect.apply(target, thisArg, pair);
                        } catch (err) {
                            if (typeof scrubUserScriptStack === 'function') scrubUserScriptStack(err);
                            throw err;
                        }
                    }
                }), 'DateTimeFormat');
                nativeDefineProperty(OrigDTF.prototype, 'constructor', {
                    value: dtfProxy,
                    writable: true,
                    configurable: true,
                    enumerable: false
                });
                nativeDefineProperty(scope.Intl, 'DateTimeFormat', {
                    value: dtfProxy,
                    writable: true,
                    configurable: true,
                    enumerable: false
                });
            } catch (_) {}
        }

        const wrapLocaleOnlyIntl = (ctorName) => {
            if (typeof scope.Intl === 'undefined' || !scope.Intl[ctorName]) return;
            const OrigCtor = scope.Intl[ctorName];
            try {
                const ctorProxy = nativeCtorWrap(new Proxy(OrigCtor, {
                    construct(target, args, newTarget) {
                        const nextArgs = Array.prototype.slice.call(args);
                        if (nextArgs.length === 0) {
                            if (defaultLocale) nextArgs.push(defaultLocale);
                        } else if (isDefaultLocaleArg(nextArgs[0]) && defaultLocale) {
                            nextArgs[0] = defaultLocale;
                        }
                        return Reflect.construct(target, nextArgs, newTarget === ctorProxy ? target : newTarget);
                    },
                    apply(target, thisArg, args) {
                        const nextArgs = Array.prototype.slice.call(args);
                        if (nextArgs.length === 0) {
                            if (defaultLocale) nextArgs.push(defaultLocale);
                        } else if (isDefaultLocaleArg(nextArgs[0]) && defaultLocale) {
                            nextArgs[0] = defaultLocale;
                        }
                        return Reflect.apply(target, thisArg, nextArgs);
                    }
                }), ctorName);
                if (OrigCtor.prototype) {
                    nativeDefineProperty(OrigCtor.prototype, 'constructor', {
                        value: ctorProxy,
                        writable: true,
                        configurable: true,
                        enumerable: false
                    });
                }
                nativeDefineProperty(scope.Intl, ctorName, {
                    value: ctorProxy,
                    writable: true,
                    configurable: true,
                    enumerable: false
                });
            } catch (_) {}
        };
        if (!locAlreadyNative) {
            for (const intlName of ['NumberFormat', 'Collator', 'RelativeTimeFormat', 'PluralRules', 'ListFormat', 'Segmenter', 'DisplayNames']) {
                wrapLocaleOnlyIntl(intlName);
            }
        }

        if ((hasTzSpoof || defaultLocale) && typeof scope.Temporal !== 'undefined' && scope.Temporal) {
            const T = scope.Temporal;
            if (hasTzSpoof && T.Now) {
                const tNow = T.Now;
                try {
                    if (typeof tNow.timeZoneId === 'function') {
                        const origTzId = tNow.timeZoneId;
                        nativeDefineProperty(tNow, 'timeZoneId', {
                            value: nativeWrap(function() {
                                return tzName;
                            }, 'timeZoneId', origTzId),
                            writable: true,
                            enumerable: false,
                            configurable: true
                        });
                    }
                    for (const mName of ['zonedDateTimeISO', 'plainDateTimeISO', 'plainDateISO', 'plainTimeISO']) {
                        const origFn = tNow[mName];
                        if (typeof origFn !== 'function') continue;
                        nativeDefineProperty(tNow, mName, {
                            value: nativeWrap(function(tzLike) {
                                return origFn.call(this, tzLike === undefined ? tzName : tzLike);
                            }, mName, origFn),
                            writable: true,
                            enumerable: false,
                            configurable: true
                        });
                    }
                } catch (_) {}
            }
            try {
                if (T.Instant && T.Instant.prototype && typeof T.Instant.prototype.toLocaleString === 'function') {
                    const origInstLoc = T.Instant.prototype.toLocaleString;
                    T.Instant.prototype.toLocaleString = nativeWrap(function(locales, options) {
                        const pair = injectTzLocale(locales, options);
                        return pair[1] === undefined
                            ? origInstLoc.call(this, pair[0])
                            : origInstLoc.call(this, pair[0], pair[1]);
                    }, 'toLocaleString', origInstLoc);
                }
                if (defaultLocale) {
                    const localeOnlyTemporalTypes = [
                        'ZonedDateTime',
                        'PlainDateTime',
                        'PlainDate',
                        'PlainTime',
                        'PlainYearMonth',
                        'PlainMonthDay',
                        'Duration'
                    ];
                    for (let ti = 0; ti < localeOnlyTemporalTypes.length; ti++) {
                        const ctor = T[localeOnlyTemporalTypes[ti]];
                        const proto = ctor && ctor.prototype;
                        if (!proto || typeof proto.toLocaleString !== 'function') continue;
                        const origLoc = proto.toLocaleString;
                        proto.toLocaleString = nativeWrap(function(locales, options) {
                            const nextLocales = isDefaultLocaleArg(locales) ? defaultLocale : locales;
                            return options === undefined
                                ? origLoc.call(this, nextLocales)
                                : origLoc.call(this, nextLocales, options);
                        }, 'toLocaleString', origLoc);
                    }
                }
            } catch (_) {}
        }

        if (defaultLocale) {
            try {
                if (scope.String && scope.String.prototype) {
                    const sProto = scope.String.prototype;
                    for (const mName of ['toLocaleLowerCase', 'toLocaleUpperCase']) {
                        const origFn = sProto[mName];
                        if (typeof origFn !== 'function') continue;
                        sProto[mName] = nativeWrap(function(locales) {
                            return origFn.call(this, isDefaultLocaleArg(locales) ? defaultLocale : locales);
                        }, mName, origFn);
                    }
                }
                if (scope.Array && scope.Array.prototype && typeof scope.Array.prototype.toLocaleString === 'function') {
                    const aProto = scope.Array.prototype;
                    const origArrLoc = aProto.toLocaleString;
                    aProto.toLocaleString = nativeWrap(function(locales, options) {
                        const pair = injectTzLocale(locales, options);
                        return pair[1] === undefined
                            ? origArrLoc.call(this, pair[0])
                            : origArrLoc.call(this, pair[0], pair[1]);
                    }, 'toLocaleString', origArrLoc);
                }
            } catch (_) {}
        }

        if ((hasTzSpoof || defaultLocale) && typeof scope.Date !== 'undefined' && scope.Date.prototype) {
            const dProtoLocale = scope.Date.prototype;
            const origDateGetTime = dProtoLocale.getTime;
            for (const mName of ['toLocaleString', 'toLocaleDateString', 'toLocaleTimeString']) {
                const origLocaleFn = dProtoLocale[mName];
                if (typeof origLocaleFn === 'function') {
                    dProtoLocale[mName] = nativeWrap(function(locales, options) {
                        if (Number.isNaN(origDateGetTime.call(this))) {
                            return origLocaleFn.apply(this, arguments);
                        }
                        const pair = injectTzLocale(locales, options);
                        return pair[1] === undefined
                            ? origLocaleFn.call(this, pair[0])
                            : origLocaleFn.call(this, pair[0], pair[1]);
                    }, mName, origLocaleFn);
                }
            }
        }

        if (defaultLocale) {
            try {
                if (scope.Number && scope.Number.prototype && typeof scope.Number.prototype.toLocaleString === 'function') {
                    const origNumToLocale = scope.Number.prototype.toLocaleString;
                    scope.Number.prototype.toLocaleString = nativeWrap(function(locales, options) {
                        const nextLocales = isDefaultLocaleArg(locales) ? defaultLocale : locales;
                        return options === undefined
                            ? origNumToLocale.call(this, nextLocales)
                            : origNumToLocale.call(this, nextLocales, options);
                    }, 'toLocaleString', origNumToLocale);
                }
                if (typeof scope.BigInt === 'function' && scope.BigInt.prototype && typeof scope.BigInt.prototype.toLocaleString === 'function') {
                    const origBigIntToLocale = scope.BigInt.prototype.toLocaleString;
                    scope.BigInt.prototype.toLocaleString = nativeWrap(function(locales, options) {
                        const nextLocales = isDefaultLocaleArg(locales) ? defaultLocale : locales;
                        return options === undefined
                            ? origBigIntToLocale.call(this, nextLocales)
                            : origBigIntToLocale.call(this, nextLocales, options);
                    }, 'toLocaleString', origBigIntToLocale);
                }
                if (scope.String && scope.String.prototype && typeof scope.String.prototype.localeCompare === 'function') {
                    const origLocaleCompare = scope.String.prototype.localeCompare;
                    scope.String.prototype.localeCompare = nativeWrap(function(that, locales, options) {
                        const nextLocales = isDefaultLocaleArg(locales) ? defaultLocale : locales;
                        return options === undefined
                            ? origLocaleCompare.call(this, that, nextLocales)
                            : origLocaleCompare.call(this, that, nextLocales, options);
                    }, 'localeCompare', origLocaleCompare);
                }
            } catch (_) {}
        }

        if (hasTzSpoof && typeof scope.Date !== 'undefined' && scope.Date.prototype) {
            const OrigDate = scope.Date;
            const dProto = OrigDate.prototype;
            const origGetTime = dProto.getTime;
            const origSetTime = dProto.setTime;
            const origGetTimezoneOffset = dProto.getTimezoneOffset;
            const origDateParseNative = OrigDate.parse;
            const origToString = dProto.toString;
            const origToDateString = dProto.toDateString;
            const origToTimeString = dProto.toTimeString;
            const origGetUTCFullYear = dProto.getUTCFullYear;
            const origGetUTCMonth = dProto.getUTCMonth;
            const origGetUTCDate = dProto.getUTCDate;
            const origGetUTCDay = dProto.getUTCDay;
            const origGetUTCHours = dProto.getUTCHours;
            const origGetUTCMinutes = dProto.getUTCMinutes;
            const origGetUTCSeconds = dProto.getUTCSeconds;
            const origGetUTCMilliseconds = dProto.getUTCMilliseconds;

            const toWallMs = (utcMs) => utcMs - tzOffsetMinutes(tzName, utcMs) * 60000;
            const wallToUtcMs = (y, m, d, hh, mm, ss, ms) => {
                const approxUtc = OrigDate.UTC(y, m, d, hh, mm, ss, ms);
                if (Number.isNaN(approxUtc)) return NaN;
                const off1 = tzOffsetMinutes(tzName, approxUtc + tzOffsetMinutes(tzName, approxUtc) * 60000);
                return approxUtc + off1 * 60000;
            };
            const currentWallObj = (dateInst) => {
                const ms = origGetTime.call(dateInst);
                if (Number.isNaN(ms)) return null;
                return new OrigDate(toWallMs(ms));
            };

            dProto.getTimezoneOffset = nativeWrap(function() {
                const ms = origGetTime.call(this);
                return Number.isNaN(ms) ? NaN : tzOffsetMinutes(tzName, ms);
            }, 'getTimezoneOffset', origGetTimezoneOffset);

            dProto.toDateString = nativeWrap(function() {
                if (Number.isNaN(origGetTime.call(this))) return origToDateString.call(this);
                return utcWall(this).datePart;
            }, 'toDateString', origToDateString);

            dProto.toTimeString = nativeWrap(function() {
                if (Number.isNaN(origGetTime.call(this))) return origToTimeString.call(this);
                return utcWall(this).timePart;
            }, 'toTimeString', origToTimeString);

            dProto.toString = nativeWrap(function() {
                if (Number.isNaN(origGetTime.call(this))) return origToString.call(this);
                const w = utcWall(this);
                return w.datePart + ' ' + w.timePart;
            }, 'toString', origToString);

            const localGetters = [
                ['getFullYear', origGetUTCFullYear],
                ['getMonth', origGetUTCMonth],
                ['getDate', origGetUTCDate],
                ['getDay', origGetUTCDay],
                ['getHours', origGetUTCHours],
                ['getMinutes', origGetUTCMinutes],
                ['getSeconds', origGetUTCSeconds],
                ['getMilliseconds', origGetUTCMilliseconds]
            ];
            for (const [name, utcFn] of localGetters) {
                dProto[name] = nativeWrap(function() {
                    const w = currentWallObj(this);
                    return w ? utcFn.call(w) : NaN;
                }, name, dProto[name]);
            }
            if (typeof dProto.getYear === 'function') {
                dProto.getYear = nativeWrap(function() {
                    const w = currentWallObj(this);
                    return w ? (origGetUTCFullYear.call(w) - 1900) : NaN;
                }, 'getYear', dProto.getYear);
            }

            const installWallSetter = (name, applyArgs) => {
                if (typeof dProto[name] !== 'function') return;
                dProto[name] = nativeWrap(function() {
                    const w = currentWallObj(this);
                    if (!w) return origSetTime.call(this, NaN);
                    const p = [
                        origGetUTCFullYear.call(w),
                        origGetUTCMonth.call(w),
                        origGetUTCDate.call(w),
                        origGetUTCHours.call(w),
                        origGetUTCMinutes.call(w),
                        origGetUTCSeconds.call(w),
                        origGetUTCMilliseconds.call(w)
                    ];
                    applyArgs(p, arguments);
                    return origSetTime.call(this, wallToUtcMs(p[0], p[1], p[2], p[3], p[4], p[5], p[6]));
                }, name, dProto[name]);
            };
            installWallSetter('setMilliseconds', (p, a) => { p[6] = Number(a[0]); });
            installWallSetter('setSeconds', (p, a) => { p[5] = Number(a[0]); if (a.length > 1) p[6] = Number(a[1]); });
            installWallSetter('setMinutes', (p, a) => { p[4] = Number(a[0]); if (a.length > 1) p[5] = Number(a[1]); if (a.length > 2) p[6] = Number(a[2]); });
            installWallSetter('setHours', (p, a) => { p[3] = Number(a[0]); if (a.length > 1) p[4] = Number(a[1]); if (a.length > 2) p[5] = Number(a[2]); if (a.length > 3) p[6] = Number(a[3]); });
            installWallSetter('setDate', (p, a) => { p[2] = Number(a[0]); });
            installWallSetter('setMonth', (p, a) => { p[1] = Number(a[0]); if (a.length > 1) p[2] = Number(a[1]); });
            installWallSetter('setFullYear', (p, a) => { p[0] = Number(a[0]); if (a.length > 1) p[1] = Number(a[1]); if (a.length > 2) p[2] = Number(a[2]); });
            installWallSetter('setYear', (p, a) => { const y = Number(a[0]); p[0] = (y >= 0 && y <= 99) ? (1900 + y) : y; });

            const LOCAL_ISO_RE = /^(\d{4})-(\d{2})-(\d{2})[T ](\d{2}):(\d{2})(?::(\d{2})(?:\.(\d{1,3}))?)?$/;
            const DATE_ONLY_ISO_RE = /^\d{4}(?:-\d{2}(?:-\d{2})?)?$/;
            const EXPLICIT_TZ_RE = /(?:\b(?:GMT|UTC|[ECMP][SD]T)\b|Z$|[+-]\d{2}:?\d{2})/i;
            const parseDateStringUtc = (dateStr) => {
                const trimmed = dateStr.trim();
                const m = LOCAL_ISO_RE.exec(trimmed);
                if (m) {
                    return wallToUtcMs(
                        Number(m[1]), Number(m[2]) - 1, Number(m[3]),
                        Number(m[4]), Number(m[5]), m[6] ? Number(m[6]) : 0, m[7] ? Number(m[7].padEnd(3, '0')) : 0
                    );
                }
                if (DATE_ONLY_ISO_RE.test(trimmed) || EXPLICIT_TZ_RE.test(trimmed)) {
                    return origDateParseNative.call(OrigDate, dateStr);
                }
                const gmtMs = origDateParseNative.call(OrigDate, trimmed + ' GMT');
                if (!Number.isNaN(gmtMs)) {
                    return gmtMs;
                }
                const nativeMs = origDateParseNative.call(OrigDate, dateStr);
                if (Number.isNaN(nativeMs)) {
                    return nativeMs;
                }
                const nativeOff = origGetTimezoneOffset.call(new OrigDate(nativeMs));
                const wallMs = nativeMs - nativeOff * 60000;
                const targetOff = tzOffsetMinutes(tzName, wallMs + tzOffsetMinutes(tzName, wallMs) * 60000);
                return wallMs + targetOff * 60000;
            };
            try {
                if (OrigDate.parse) {
                    const origDateParse = OrigDate.parse;
                    const hookedDateParse = function(dateStr) {
                        if (typeof dateStr === 'string') {
                            return parseDateStringUtc(dateStr);
                        }
                        return origDateParse.apply(this, arguments);
                    };
                    OrigDate.parse = nativeWrap(hookedDateParse, 'parse', origDateParse);
                }
            } catch (_) {}
        }
    }

    installDateAndIntlSpoof(typeof globalThis !== 'undefined' ? globalThis : window, SPOOFED_TIMEZONE, SAFE_DEFAULT_LOCALE, registerNative, registerNativeCtor);
    realmPatchers.push(function(w) {
        installDateAndIntlSpoof(w, SPOOFED_TIMEZONE, SAFE_DEFAULT_LOCALE, registerNative, registerNativeCtor);
    });

