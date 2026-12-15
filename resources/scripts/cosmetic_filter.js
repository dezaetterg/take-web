(function() {
    'use strict';
    if (window.__take_cosmetic_installed__) return;
    window.__take_cosmetic_installed__ = true;

    const href = String((window.location && window.location.href) || '');
    if (!href.startsWith('http://') && !href.startsWith('https://')) {
        return;
    }

    const handler = window.webkit &&
        window.webkit.messageHandlers &&
        window.webkit.messageHandlers.takeCosmetic;
    if (!handler || typeof handler.postMessage !== 'function') {
        return;
    }

    let styleEl = null;
    let generichide = false;
    let exceptions = [];
    let disabled = false;
    const MAX_SEEN_CLASSES = 4000;
    const MAX_SEEN_IDS = 2000;
    const MAX_PENDING_CLASSES = 500;
    const MAX_PENDING_IDS = 200;
    const MAX_MUTATION_NODES_PER_BATCH = 200;
    const seenClasses = new Set();
    const seenIds = new Set();
    const pendingClasses = new Set();
    const pendingIds = new Set();
    let surveyTimer = null;
    let surveyMicrotaskQueued = false;
    let lastFlushAt = 0;
    let observer = null;

    function ensureStyleElement() {
        if (styleEl && styleEl.isConnected) return styleEl;
        const doc = document;
        if (!doc) return null;
        const parent = doc.head || doc.documentElement;
        if (!parent) return null;
        styleEl = doc.createElement('style');
        styleEl.setAttribute('data-take-cosmetic', '1');
        parent.appendChild(styleEl);
        return styleEl;
    }

    function appendCss(cssText) {
        if (!cssText) return;
        const el = ensureStyleElement();
        if (el) {
            el.appendChild(document.createTextNode(cssText + '\n'));
        } else if (document.documentElement) {
            const onReady = function() {
                const target = ensureStyleElement();
                if (target) {
                    target.appendChild(document.createTextNode(cssText + '\n'));
                }
            };
            document.addEventListener('DOMContentLoaded', onReady, { once: true });
        }
    }

    function collectElementTokens(el) {
        if (!el || el.nodeType !== 1) return;
        if (
            el.id
            && !seenIds.has(el.id)
            && seenIds.size < MAX_SEEN_IDS
            && pendingIds.size < MAX_PENDING_IDS
        ) {
            seenIds.add(el.id);
            pendingIds.add(el.id);
        }
        const cls = el.classList;
        if (cls && cls.length > 0) {
            for (let i = 0; i < cls.length; i++) {
                const c = cls[i];
                if (
                    c
                    && !seenClasses.has(c)
                    && seenClasses.size < MAX_SEEN_CLASSES
                    && pendingClasses.size < MAX_PENDING_CLASSES
                ) {
                    seenClasses.add(c);
                    pendingClasses.add(c);
                }
            }
        }
    }

    function collectSubtree(root) {
        if (!root || generichide || disabled) return;
        collectElementTokens(root);
        if (typeof root.querySelectorAll === 'function') {
            const nodes = root.querySelectorAll('[id],[class]');
            const cap = Math.min(nodes.length, 2500);
            for (let i = 0; i < cap; i++) {
                collectElementTokens(nodes[i]);
            }
        }
    }

    function flushSurvey() {
        if (surveyTimer !== null) {
            clearTimeout(surveyTimer);
            surveyTimer = null;
        }
        surveyMicrotaskQueued = false;
        if (disabled || generichide) {
            pendingClasses.clear();
            pendingIds.clear();
            return;
        }
        if (pendingClasses.size === 0 && pendingIds.size === 0) {
            return;
        }
        lastFlushAt = Date.now();
        const classes = Array.from(pendingClasses).slice(0, MAX_PENDING_CLASSES);
        const ids = Array.from(pendingIds).slice(0, MAX_PENDING_IDS);
        pendingClasses.clear();
        pendingIds.clear();

        try {
            const res = handler.postMessage(JSON.stringify({
                type: 'survey',
                url: href,
                classes: classes,
                ids: ids,
                exceptions: exceptions
            }));
            if (res && typeof res.then === 'function') {
                res.then(function(raw) {
                    if (!raw) return;
                    const data = typeof raw === 'string' ? JSON.parse(raw) : raw;
                    if (data && data.css) {
                        appendCss(data.css);
                    }
                }).catch(function() {});
            }
        } catch (_) {}
    }

    function queueImmediateFlush() {
        if (surveyMicrotaskQueued) return;
        surveyMicrotaskQueued = true;
        const run = function() {
            surveyMicrotaskQueued = false;
            flushSurvey();
        };
        if (typeof queueMicrotask === 'function') {
            queueMicrotask(run);
        } else {
            Promise.resolve().then(run);
        }
    }

    function scheduleSurvey() {
        if (disabled || generichide) return;
        const elapsed = Date.now() - lastFlushAt;
        if (elapsed >= 150 && surveyTimer === null) {
            queueImmediateFlush();
            return;
        }
        if (surveyTimer !== null) return;
        surveyTimer = setTimeout(flushSurvey, 150);
    }

    function startObserver() {
        if (disabled || generichide || observer || !document.documentElement) return;
        collectSubtree(document.documentElement);
        flushSurvey();
        if (typeof MutationObserver === 'function') {
            observer = new MutationObserver(function(mutations) {
                let processedNodes = 0;
                for (let i = 0; i < mutations.length; i++) {
                    if (processedNodes >= MAX_MUTATION_NODES_PER_BATCH) break;
                    const m = mutations[i];
                    if (m.type === 'childList') {
                        for (let j = 0; j < m.addedNodes.length; j++) {
                            if (processedNodes >= MAX_MUTATION_NODES_PER_BATCH) break;
                            collectSubtree(m.addedNodes[j]);
                            processedNodes++;
                        }
                    } else if (m.type === 'attributes' && m.target) {
                        collectElementTokens(m.target);
                        processedNodes++;
                    }
                }
                if (pendingClasses.size > 0 || pendingIds.size > 0) {
                    scheduleSurvey();
                }
            });
            observer.observe(document.documentElement, {
                childList: true,
                subtree: true,
                attributes: true,
                attributeFilter: ['class', 'id']
            });
        }
    }

    try {
        const initPromise = handler.postMessage(JSON.stringify({
            type: 'init',
            url: href
        }));
        if (initPromise && typeof initPromise.then === 'function') {
            initPromise.then(function(raw) {
                if (!raw) return;
                const data = typeof raw === 'string' ? JSON.parse(raw) : raw;
                if (!data || data.disabled) {
                    disabled = true;
                    return;
                }
                generichide = Boolean(data.generichide);
                if (Array.isArray(data.exceptions)) {
                    exceptions = data.exceptions;
                }
                if (data.css) {
                    appendCss(data.css);
                }
                if (!generichide) {
                    if (document.readyState === 'loading') {
                        document.addEventListener('DOMContentLoaded', startObserver, { once: true });
                    } else {
                        startObserver();
                    }
                }
            }).catch(function() {});
        }
    } catch (_) {}
})();
