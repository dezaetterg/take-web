(function () {
    'use strict';

    if (window.__TakeTranslator) {
        return;
    }

    const SKIP_TAGS = new Set([
        'SCRIPT', 'STYLE', 'NOSCRIPT', 'CODE', 'PRE', 'KBD', 'SAMP', 'VAR',
        'TEXTAREA', 'INPUT', 'SELECT', 'OPTION', 'SVG', 'MATH', 'CANVAS',
        'IFRAME', 'OBJECT', 'EMBED', 'AUDIO', 'VIDEO', 'HEAD', 'META', 'LINK'
    ]);

    const INLINE_TAGS = new Set([
        'A', 'ABBR', 'B', 'BDI', 'BDO', 'CITE', 'DATA', 'DEL', 'DFN',
        'EM', 'FONT', 'I', 'INS', 'MARK', 'Q', 'S', 'SMALL', 'SPAN',
        'STRONG', 'SUB', 'SUP', 'TIME', 'U', 'WBR'
    ]);

    const OPAQUE_INLINE_TAGS = new Set([
        'CODE', 'KBD', 'SAMP', 'VAR', 'IMG', 'SVG', 'MATH', 'WBR'
    ]);

    const BLOCK_TAGS = new Set([
        'P', 'LI', 'H1', 'H2', 'H3', 'H4', 'H5', 'H6', 'TD', 'TH',
        'BLOCKQUOTE', 'ARTICLE', 'SECTION', 'FIGCAPTION', 'DD', 'DT',
        'SUMMARY', 'HEADER', 'FOOTER', 'NAV', 'ASIDE', 'MAIN', 'DIV'
    ]);

    const MAX_BATCH_ITEMS = 24;
    const MAX_BATCH_CHARS = 1800;
    const MAX_INLINE_SLOTS = 24;
    const MAX_INLINE_DEPTH = 4;
    const MAX_CACHE_SIZE = 4096;
    const FRAME_BUDGET_MS = 6.0;

    const originalTexts = new WeakMap();
    const translatedNodes = new Set();
    const translatedHtmlBlocks = [];
    let translatedHtmlNodes = new WeakSet();
    const pendingBlocks = new WeakMap();
    const translationCache = new Map();
    let isApplyingDomChange = false;

    const state = {
        isPageTranslated: false,
        userRestoredOriginal: false,
        isDownloading: false,
        isLoadingWasm: false,
        sourceLang: 'auto',
        effectiveSourceLang: 'en',
        targetLang: 'ru',
        selectionPopupEnabled: true,
        translatedCount: 0,
        cacheHits: 0,
        batchesProcessed: 0,
        activePairs: [],
        isPivot: false,
        mutationObserver: null,
        intersectionObserver: null,
        mutationTimer: null,
        pendingSelectionRequest: null,
        uiStrings: {
            title: 'Local Translation (Bergamot WASM)',
            badge: 'WASM • Local',
            translateButton: 'Translate',
            translateSelection: 'Translate Selection',
            translatePage: 'Translate Full Page',
            restorePage: 'Show Original',
            copy: 'Copy',
            copied: 'Copied',
            close: 'Close',
            downloading: 'Downloading Bergamot neural model...',
            loadingWasm: 'Initializing WebWorker and Bergamot WASM weights...'
        }
    };

    function postTranslateIpc(payload) {
        try {
            if (
                window.webkit &&
                window.webkit.messageHandlers &&
                window.webkit.messageHandlers.takeTranslate
            ) {
                const msg = Object.assign({}, payload, {
                    nonce: window.__TAKE_TAB_NONCE__ || ''
                });
                window.webkit.messageHandlers.takeTranslate.postMessage(JSON.stringify(msg));
                return true;
            }
        } catch (err) {
            console.warn('[TakeTranslator] IPC postMessage error:', err);
        }
        return false;
    }

    function fnv1aHash(str) {
        let h = 0x811c9dc5;
        for (let i = 0; i < str.length; i++) {
            h ^= str.charCodeAt(i);
            h = Math.imul(h, 0x01000193);
        }
        return (h >>> 0).toString(36);
    }

    function cacheGet(src, tgt, text, isHtml) {
        const prefix = isHtml ? 'H:' : 'T:';
        const key = prefix + src + ':' + tgt + ':' + fnv1aHash(text) + ':' + text.length;
        if (!translationCache.has(key)) {
            return null;
        }
        const val = translationCache.get(key);
        translationCache.delete(key);
        translationCache.set(key, val);
        state.cacheHits++;
        return val;
    }

    function cacheSet(src, tgt, text, translated, isHtml) {
        const prefix = isHtml ? 'H:' : 'T:';
        const key = prefix + src + ':' + tgt + ':' + fnv1aHash(text) + ':' + text.length;
        if (translationCache.size >= MAX_CACHE_SIZE) {
            const oldestKey = translationCache.keys().next().value;
            if (oldestKey !== undefined) {
                translationCache.delete(oldestKey);
            }
        }
        translationCache.set(key, translated);
    }

    function detectLanguage(text) {
        const sample = (text || '').slice(0, 1500);
        let cyrillic = 0;
        let han = 0;
        let kana = 0;
        let latin = 0;

        for (let i = 0; i < sample.length; i++) {
            const code = sample.charCodeAt(i);
            if (code >= 0x0400 && code <= 0x04FF) {
                cyrillic++;
            } else if (code >= 0x3040 && code <= 0x30FF) {
                kana++;
            } else if (code >= 0x4E00 && code <= 0x9FFF) {
                han++;
            } else if ((code >= 0x0041 && code <= 0x005A) || (code >= 0x0061 && code <= 0x007A)) {
                latin++;
            }
        }

        if (kana > 2) return 'ja';
        if (han > 4 && han * 2 >= latin) return 'zh';
        if (cyrillic > latin && cyrillic > 2) return 'ru';

        const htmlLang = (document.documentElement && document.documentElement.lang || '')
            .trim()
            .toLowerCase()
            .split(/[-_]/)[0];
        if (['en', 'ru', 'de', 'fr', 'es', 'zh', 'ja'].includes(htmlLang)) {
            if (htmlLang !== 'ru' || cyrillic > 0 || latin === 0) {
                return htmlLang;
            }
        }

        const lower = ' ' + sample.toLowerCase() + ' ';
        if (/[äöüß]/.test(lower) || /\b(und|der|die|das|nicht|mit|auf|für)\b/.test(lower)) {
            return 'de';
        }
        if (/[ñ¿¡]/.test(lower) || /\b(para|como|pero|más|esta|este|sobre)\b/.test(lower)) {
            return 'es';
        }
        if (/[œæç]/.test(lower) || /\b(dans|avec|pour|une|des|les|est|pas|plus)\b/.test(lower)) {
            return 'fr';
        }
        return 'en';
    }

    function detectPageLanguage() {
        let sample = '';
        if (document.body) {
            sample = (document.body.innerText || '').slice(0, 2000);
        }
        return detectLanguage(sample);
    }

    function resolveEffectiveSource(sourceLang, sampleText, targetLang) {
        if (sourceLang && sourceLang !== 'auto') {
            return sourceLang;
        }
        const detected = sampleText ? detectLanguage(sampleText) : detectPageLanguage();
        if (detected === targetLang) {
            return targetLang === 'en' ? 'ru' : 'en';
        }
        return detected;
    }

    const bergamotEngine = {
        initialized: false,
        loadedPairs: new Set(),
        nextMsgId: 1,
        pendingCallbacks: new Map(),

        markManifestReady(manifest) {
            this.initialized = true;
            if (manifest && Array.isArray(manifest.models)) {
                for (let i = 0; i < manifest.models.length; i++) {
                    if (manifest.models[i] && manifest.models[i].pair) {
                        this.loadedPairs.add(manifest.models[i].pair);
                    }
                }
            }
        },

        handleBatchResult(payload) {
            if (!payload || !payload.requestId) return;
            const cb = this.pendingCallbacks.get(payload.requestId);
            if (!cb) return;
            this.pendingCallbacks.delete(payload.requestId);
            if (payload.error) {
                cb.reject(new Error(payload.error));
            } else {
                cb.resolve(payload.translations || []);
            }
        },

        async translateBatch(texts, pairs, isPivot, isHtml) {
            if (!texts || texts.length === 0) {
                return [];
            }

            if (typeof window.__BERGAMOT_WASM_TRANSLATE__ === 'function') {
                return texts.map((t) => window.__BERGAMOT_WASM_TRANSLATE__(t, state.effectiveSourceLang, state.targetLang, Boolean(isHtml)));
            }

            const requestId = 'batch_' + (this.nextMsgId++) + '_' + Date.now();
            return await new Promise((resolve, reject) => {
                this.pendingCallbacks.set(requestId, { resolve, reject });
                const sent = postTranslateIpc({
                    type: 'translateBatch',
                    requestId,
                    sourceLang: state.effectiveSourceLang,
                    targetLang: state.targetLang,
                    pairs,
                    isPivot: Boolean(isPivot),
                    isHtml: Boolean(isHtml),
                    texts
                });
                if (!sent) {
                    this.pendingCallbacks.delete(requestId);
                    reject(new Error('Bergamot IPC channel unavailable'));
                }
            });
        }
    };

    function isSkippableElement(el) {
        let cur = el;
        while (cur && cur.nodeType === Node.ELEMENT_NODE) {
            if (cur.id === '__take_translate_host__') return true;
            if (SKIP_TAGS.has(cur.tagName)) return true;
            if (cur.getAttribute('translate') === 'no' || cur.classList.contains('notranslate')) return true;
            if (cur.isContentEditable) return true;
            cur = cur.parentElement;
        }
        return false;
    }

    function findBlockAncestorForElement(el) {
        let cur = el;
        while (cur && cur !== document.body) {
            if (BLOCK_TAGS.has(cur.tagName)) {
                return cur;
            }
            cur = cur.parentElement;
        }
        return document.body;
    }

    function isValidTranslatableText(str) {
        if (!str) return false;
        const trimmed = str.trim();
        if (trimmed.length < 2) return false;
        if (/^[\d\s\p{P}\p{S}]+$/u.test(trimmed)) return false;
        if (/^(https?:\/\/|take:\/\/)/i.test(trimmed)) return false;
        return true;
    }

    function escapeHtmlText(str) {
        return String(str)
            .replace(/&/g, '&amp;')
            .replace(/</g, '&lt;')
            .replace(/>/g, '&gt;');
    }

    function hasBlockDescendant(el) {
        if (!el || !el.children) return false;
        for (let i = 0; i < el.children.length; i++) {
            const child = el.children[i];
            if (!INLINE_TAGS.has(child.tagName) && !OPAQUE_INLINE_TAGS.has(child.tagName)) {
                return true;
            }
            if (hasBlockDescendant(child)) {
                return true;
            }
        }
        return false;
    }

    function isOpaqueInlineElement(el) {
        if (!el || el.nodeType !== Node.ELEMENT_NODE) return false;
        if (OPAQUE_INLINE_TAGS.has(el.tagName)) {
            return !hasBlockDescendant(el);
        }
        if (!INLINE_TAGS.has(el.tagName)) {
            return false;
        }
        if (
            (el.getAttribute('translate') === 'no' ||
                (el.classList && el.classList.contains('notranslate')) ||
                el.isContentEditable) &&
            !hasBlockDescendant(el)
        ) {
            return true;
        }
        if ((el.tagName === 'SUP' || el.tagName === 'SUB') && !hasBlockDescendant(el)) {
            const txt = (el.textContent || '').trim();
            if (!isValidTranslatableText(txt) || !/[a-zA-Z\u0400-\u04FF\u3040-\u30FF\u4E00-\u9FFF]/.test(txt)) {
                return true;
            }
        }
        if (!hasBlockDescendant(el)) {
            const txt = (el.textContent || '').trim();
            if (!txt || !isValidTranslatableText(txt)) {
                return true;
            }
        }
        return false;
    }

    function canInlineTraverse(el, depth) {
        if (!el || el.nodeType !== Node.ELEMENT_NODE || depth > MAX_INLINE_DEPTH) {
            return false;
        }
        if (!INLINE_TAGS.has(el.tagName) || el.id === '__take_translate_host__') {
            return false;
        }
        if (isSkippableElement(el)) {
            return false;
        }
        for (let i = 0; i < el.childNodes.length; i++) {
            const child = el.childNodes[i];
            if (child.nodeType === Node.TEXT_NODE || child.nodeType === Node.COMMENT_NODE) {
                continue;
            }
            if (child.nodeType === Node.ELEMENT_NODE) {
                if (isOpaqueInlineElement(child)) {
                    continue;
                }
                if (!canInlineTraverse(child, depth + 1)) {
                    return false;
                }
                continue;
            }
            return false;
        }
        return true;
    }

    function isInlineRunNode(node) {
        if (!node) return false;
        if (node.nodeType === Node.TEXT_NODE) return true;
        if (node.nodeType !== Node.ELEMENT_NODE) return false;
        if (node.id === '__take_translate_host__') return false;
        return isOpaqueInlineElement(node) || canInlineTraverse(node, 1);
    }

    function serializeInlineRun(runNodes) {
        const slotMap = new Map();
        const plainParts = [];
        let nextSlotId = 0;
        let translatableSlotCount = 0;
        let hasOpaque = false;

        function nextSiblingStartsWithSpace(nodes, idx) {
            if (idx + 1 >= nodes.length) return false;
            const next = nodes[idx + 1];
            if (next.nodeType === Node.TEXT_NODE) {
                return /^\s/.test(next.nodeValue || '');
            }
            return false;
        }

        function serializeList(nodes, depth) {
            const parts = [];
            for (let i = 0; i < nodes.length; i++) {
                const node = nodes[i];
                if (node.nodeType === Node.TEXT_NODE) {
                    const val = node.nodeValue || '';
                    plainParts.push(val);
                    parts.push(escapeHtmlText(val));
                } else if (node.nodeType === Node.COMMENT_NODE) {
                    continue;
                } else if (node.nodeType === Node.ELEMENT_NODE) {
                    if (isOpaqueInlineElement(node)) {
                        if (nextSlotId >= MAX_INLINE_SLOTS) return null;
                        const id = nextSlotId++;
                        hasOpaque = true;
                        slotMap.set(id, {
                            el: node,
                            opaque: true,
                            originalChildren: null,
                            hadTrailingSpace: nextSiblingStartsWithSpace(nodes, i)
                        });
                        parts.push('<span data-tw="' + id + '"></span>');
                    } else if (canInlineTraverse(node, depth)) {
                        if (nextSlotId >= MAX_INLINE_SLOTS) return null;
                        const id = nextSlotId++;
                        const originalChildren = Array.from(node.childNodes);
                        const innerHtml = serializeList(originalChildren, depth + 1);
                        if (innerHtml === null) return null;
                        if (isValidTranslatableText(node.textContent)) {
                            translatableSlotCount++;
                        }
                        slotMap.set(id, {
                            el: node,
                            opaque: false,
                            originalChildren,
                            hadTrailingSpace: nextSiblingStartsWithSpace(nodes, i)
                        });
                        parts.push('<span data-tw="' + id + '">' + innerHtml + '</span>');
                    } else {
                        return null;
                    }
                } else {
                    return null;
                }
            }
            return parts.join('');
        }

        const rawHtml = serializeList(runNodes, 1);
        if (rawHtml === null || slotMap.size === 0) {
            return null;
        }
        if (translatableSlotCount === 0 && !hasOpaque) {
            return null;
        }
        const plainText = plainParts.join('');
        if (!isValidTranslatableText(plainText)) {
            return null;
        }

        const leadMatch = rawHtml.match(/^(\s+)/);
        const trailMatch = rawHtml.match(/(\s+)$/);
        const leadingWs = leadMatch ? leadMatch[1] : '';
        const trailingWs = trailMatch ? trailMatch[1] : '';
        const html = rawHtml.slice(leadingWs.length, rawHtml.length - trailingWs.length);
        if (!html || html.length > MAX_BATCH_CHARS) {
            return null;
        }

        return {
            html,
            leadingWs,
            trailingWs,
            slotMap
        };
    }

    function collectPlainTextUnitsFromNode(node, blockEl, blockMap) {
        const walker = document.createTreeWalker(
            node,
            NodeFilter.SHOW_TEXT,
            {
                acceptNode(tNode) {
                    if (!isValidTranslatableText(tNode.nodeValue)) {
                        return NodeFilter.FILTER_REJECT;
                    }
                    if (isSkippableElement(tNode.parentElement)) {
                        return NodeFilter.FILTER_REJECT;
                    }
                    return NodeFilter.FILTER_ACCEPT;
                }
            }
        );
        let current;
        while ((current = walker.nextNode())) {
            if (!originalTexts.has(current)) {
                originalTexts.set(current, current.nodeValue);
            }
            let list = blockMap.get(blockEl);
            if (!list) {
                list = [];
                blockMap.set(blockEl, list);
            }
            list.push({
                kind: 'text',
                textNode: current
            });
        }
    }

    function pushBlockUnit(blockMap, blockEl, unit) {
        let list = blockMap.get(blockEl);
        if (!list) {
            list = [];
            blockMap.set(blockEl, list);
        }
        list.push(unit);
    }

    function collectTranslationUnits(root) {
        const blockMap = new Map();
        if (!root || isSkippableElement(root) || translatedHtmlNodes.has(root)) {
            return blockMap;
        }

        function flushInlineRun(parentEl, runNodes, blockEl) {
            if (runNodes.length === 0) return;
            let hasElement = false;
            for (let i = 0; i < runNodes.length; i++) {
                if (runNodes[i].nodeType === Node.ELEMENT_NODE) {
                    hasElement = true;
                    break;
                }
            }
            if (hasElement) {
                const serialized = serializeInlineRun(runNodes);
                if (serialized) {
                    pushBlockUnit(blockMap, blockEl, {
                        kind: 'html',
                        parent: parentEl,
                        runNodes: runNodes.slice(),
                        html: serialized.html,
                        leadingWs: serialized.leadingWs,
                        trailingWs: serialized.trailingWs,
                        slotMap: serialized.slotMap
                    });
                    return;
                }
            }
            for (let i = 0; i < runNodes.length; i++) {
                const n = runNodes[i];
                if (n.nodeType === Node.TEXT_NODE) {
                    if (isValidTranslatableText(n.nodeValue) && !isSkippableElement(n.parentElement)) {
                        if (!originalTexts.has(n)) {
                            originalTexts.set(n, n.nodeValue);
                        }
                        pushBlockUnit(blockMap, blockEl, {
                            kind: 'text',
                            textNode: n
                        });
                    }
                } else if (n.nodeType === Node.ELEMENT_NODE) {
                    collectPlainTextUnitsFromNode(n, blockEl, blockMap);
                }
            }
        }

        function walkElement(el) {
            if (!el || el.nodeType !== Node.ELEMENT_NODE) return;
            if (isSkippableElement(el) || translatedHtmlNodes.has(el)) return;

            const blockEl = findBlockAncestorForElement(el);
            const children = Array.from(el.childNodes);
            let runNodes = [];

            for (let i = 0; i < children.length; i++) {
                const child = children[i];
                if (child.nodeType === Node.COMMENT_NODE) {
                    continue;
                }
                if (!translatedHtmlNodes.has(child) && isInlineRunNode(child)) {
                    runNodes.push(child);
                } else {
                    flushInlineRun(el, runNodes, blockEl);
                    runNodes = [];
                    if (child.nodeType === Node.ELEMENT_NODE) {
                        walkElement(child);
                    }
                }
            }
            flushInlineRun(el, runNodes, blockEl);
        }

        walkElement(root);
        return blockMap;
    }

    function applyHtmlUnitTranslation(unit, translatedHtml) {
        if (!unit || !unit.parent || !unit.parent.isConnected || unit.runNodes.length === 0) {
            return false;
        }
        for (let i = 0; i < unit.runNodes.length; i++) {
            if (unit.runNodes[i].parentNode !== unit.parent) {
                return false;
            }
        }

        const parsedDoc = new DOMParser().parseFromString('<div>' + translatedHtml + '</div>', 'text/html');
        const wrapper = parsedDoc.body && parsedDoc.body.firstChild;
        if (!wrapper) {
            return false;
        }

        const SANITIZE_DROP_TAGS = new Set([
            'SCRIPT', 'STYLE', 'IFRAME', 'OBJECT', 'EMBED', 'NOSCRIPT', 'SVG', 'MATH', 'TEMPLATE'
        ]);
        const usedSlots = new Set();
        const placedOpaque = new Set();
        const trailingSpaceEls = new WeakSet();
        const pendingSlotUpdates = [];

        function ensureOpaqueSpacing(nodeArray) {
            for (let i = 0; i + 1 < nodeArray.length; i++) {
                const cur = nodeArray[i];
                const nxt = nodeArray[i + 1];
                if (trailingSpaceEls.has(cur) && nxt.nodeType === Node.TEXT_NODE) {
                    const text = nxt.nodeValue || '';
                    if (text.length > 0 && !/^[\s.,;:!?)\]»"'\u2014\u2013-]/.test(text)) {
                        nxt.nodeValue = ' ' + text;
                    }
                }
            }
        }

        function reconcileList(nodeList) {
            const out = [];
            for (let i = 0; i < nodeList.length; i++) {
                const n = nodeList[i];
                if (n.nodeType === Node.TEXT_NODE) {
                    out.push(document.createTextNode(n.nodeValue || ''));
                } else if (n.nodeType === Node.ELEMENT_NODE) {
                    if (n.tagName === 'SPAN' && n.hasAttribute('data-tw')) {
                        const rawId = n.getAttribute('data-tw') || '';
                        const id = /^\d+$/.test(rawId) ? Number(rawId) : -1;
                        const slot = unit.slotMap.get(id);
                        if (slot) {
                            if (slot.opaque) {
                                if (!placedOpaque.has(id)) {
                                    placedOpaque.add(id);
                                    if (slot.hadTrailingSpace) {
                                        trailingSpaceEls.add(slot.el);
                                    }
                                    out.push(slot.el);
                                }
                                continue;
                            }
                            const innerNodes = reconcileList(n.childNodes);
                            if (!usedSlots.has(id)) {
                                usedSlots.add(id);
                                pendingSlotUpdates.push({
                                    el: slot.el,
                                    originalChildren: slot.originalChildren,
                                    newChildren: innerNodes
                                });
                                out.push(slot.el);
                            } else {
                                const clone = slot.el.cloneNode(false);
                                if (clone.removeAttribute) {
                                    clone.removeAttribute('id');
                                }
                                for (let j = 0; j < innerNodes.length; j++) {
                                    clone.appendChild(innerNodes[j]);
                                }
                                out.push(clone);
                            }
                            continue;
                        }
                    }
                    if (SANITIZE_DROP_TAGS.has(n.tagName)) {
                        continue;
                    }
                    const fallbackChildren = reconcileList(n.childNodes);
                    for (let j = 0; j < fallbackChildren.length; j++) {
                        out.push(fallbackChildren[j]);
                    }
                }
            }
            ensureOpaqueSpacing(out);
            return out;
        }

        const reconciledTop = reconcileList(wrapper.childNodes);
        let missingOpaque = false;
        unit.slotMap.forEach((slot, id) => {
            if (slot.opaque && !placedOpaque.has(id)) {
                missingOpaque = true;
            }
        });
        if (missingOpaque) {
            return false;
        }

        const hasText = reconciledTop.some((n) => (n.textContent || '').trim().length > 0);
        if (!hasText && placedOpaque.size === 0) {
            return false;
        }

        if (unit.leadingWs) {
            reconciledTop.unshift(document.createTextNode(unit.leadingWs));
        }
        if (unit.trailingWs) {
            reconciledTop.push(document.createTextNode(unit.trailingWs));
        }

        const originalNodes = unit.runNodes.slice();
        const anchor = originalNodes[originalNodes.length - 1].nextSibling;
        const childSnapshots = [];

        isApplyingDomChange = true;
        try {
            for (let i = 0; i < pendingSlotUpdates.length; i++) {
                const upd = pendingSlotUpdates[i];
                childSnapshots.push({
                    el: upd.el,
                    originalChildren: upd.originalChildren
                });
                while (upd.el.firstChild) {
                    upd.el.removeChild(upd.el.firstChild);
                }
                for (let j = 0; j < upd.newChildren.length; j++) {
                    upd.el.appendChild(upd.newChildren[j]);
                }
            }

            for (let i = 0; i < originalNodes.length; i++) {
                if (originalNodes[i].parentNode === unit.parent) {
                    unit.parent.removeChild(originalNodes[i]);
                }
            }
            const refNode = anchor && anchor.parentNode === unit.parent ? anchor : null;
            for (let i = 0; i < reconciledTop.length; i++) {
                const topNode = reconciledTop[i];
                translatedHtmlNodes.add(topNode);
                unit.parent.insertBefore(topNode, refNode);
            }

            translatedHtmlBlocks.push({
                parent: unit.parent,
                anchor: refNode,
                originalNodes,
                childSnapshots,
                insertedNodes: reconciledTop
            });
        } finally {
            isApplyingDomChange = false;
        }

        state.translatedCount += Math.max(1, unit.slotMap.size);
        return true;
    }

    function createUnitBatches(units) {
        const batches = [];
        let currentBatch = [];
        let currentKind = null;
        let currentChars = 0;

        for (let i = 0; i < units.length; i++) {
            const unit = units[i];
            const raw = unit.kind === 'html'
                ? unit.html
                : (originalTexts.get(unit.textNode) ?? unit.textNode.nodeValue ?? '');
            if (
                currentBatch.length > 0 &&
                (currentKind !== unit.kind ||
                    currentBatch.length >= MAX_BATCH_ITEMS ||
                    currentChars + raw.length > MAX_BATCH_CHARS)
            ) {
                batches.push({ kind: currentKind, units: currentBatch });
                currentBatch = [];
                currentChars = 0;
            }
            currentKind = unit.kind;
            currentBatch.push(unit);
            currentChars += raw.length;
        }
        if (currentBatch.length > 0) {
            batches.push({ kind: currentKind, units: currentBatch });
        }
        return batches;
    }

    function applyLeadingTrailingWhitespace(originalText, trimmedText, translatedTrimmed) {
        const idx = originalText.indexOf(trimmedText);
        if (idx === -1) return translatedTrimmed;
        const lead = originalText.slice(0, idx);
        const trail = originalText.slice(idx + trimmedText.length);
        return lead + translatedTrimmed + trail;
    }

    async function processUnitQueue(units, onComplete) {
        const batches = createUnitBatches(units);
        const src = state.effectiveSourceLang;
        const tgt = state.targetLang;
        const pairs = state.activePairs;
        const isPivot = state.isPivot;
        let translatedInRun = 0;
        let batchErrors = 0;
        let lastBatchError = null;

        for (let b = 0; b < batches.length; b++) {
            if (!state.isPageTranslated) {
                return;
            }
            const batchInfo = batches[b];
            const batch = batchInfo.units;
            const isHtml = batchInfo.kind === 'html';
            const uncachedItems = [];
            const uncachedStrings = [];

            for (let i = 0; i < batch.length; i++) {
                const unit = batch[i];
                if (isHtml) {
                    const cached = cacheGet(src, tgt, unit.html, true);
                    if (cached !== null) {
                        if (applyHtmlUnitTranslation(unit, cached)) {
                            translatedInRun++;
                        }
                    } else {
                        uncachedItems.push({ unit, keyText: unit.html });
                        uncachedStrings.push(unit.html);
                    }
                } else {
                    const textNode = unit.textNode;
                    const orig = originalTexts.get(textNode) ?? textNode.nodeValue;
                    if (!orig) continue;
                    const trimmed = orig.trim();
                    if (!trimmed) continue;

                    const cached = cacheGet(src, tgt, trimmed, false);
                    if (cached !== null) {
                        const finalStr = applyLeadingTrailingWhitespace(orig, trimmed, cached);
                        if (textNode.nodeValue !== finalStr) {
                            textNode.nodeValue = finalStr;
                        }
                        translatedNodes.add(textNode);
                        state.translatedCount++;
                        translatedInRun++;
                    } else {
                        uncachedItems.push({ unit, textNode, orig, trimmed });
                        uncachedStrings.push(trimmed);
                    }
                }
            }

            if (uncachedStrings.length > 0) {
                try {
                    const translations = await bergamotEngine.translateBatch(
                        uncachedStrings,
                        pairs,
                        isPivot,
                        isHtml
                    );
                    if (!state.isPageTranslated) {
                        return;
                    }
                    await new Promise((resolve) => {
                        requestAnimationFrame(() => {
                            for (let i = 0; i < uncachedItems.length; i++) {
                                const item = uncachedItems[i];
                                const trText = translations[i];
                                if (typeof trText === 'string' && trText.length > 0) {
                                    if (isHtml) {
                                        cacheSet(src, tgt, item.keyText, trText, true);
                                        if (applyHtmlUnitTranslation(item.unit, trText)) {
                                            translatedInRun++;
                                        }
                                    } else {
                                        cacheSet(src, tgt, item.trimmed, trText, false);
                                        const finalStr = applyLeadingTrailingWhitespace(
                                            item.orig,
                                            item.trimmed,
                                            trText
                                        );
                                        if (item.textNode.nodeValue !== finalStr) {
                                            item.textNode.nodeValue = finalStr;
                                        }
                                        translatedNodes.add(item.textNode);
                                        state.translatedCount++;
                                        translatedInRun++;
                                    }
                                }
                            }
                            resolve();
                        });
                    });
                } catch (err) {
                    batchErrors++;
                    lastBatchError = err;
                    console.warn('[TakeTranslator] Batch translation error:', err);
                }
            }

            state.batchesProcessed++;
            if (translatedInRun === 0 && batchErrors > 0 && lastBatchError) {
                updatePageStatusPill(String(lastBatchError.message || lastBatchError));
            } else {
                updatePageStatusPill();
            }
        }

        if (typeof onComplete === 'function') {
            onComplete(!(translatedInRun === 0 && batchErrors > 0));
        }
    }

    function executeDomPageTranslation() {
        if (!document.body || !state.isPageTranslated) return;

        const blockMap = collectTranslationUnits(document.body);
        const viewportUnits = [];
        const offscreenBlocks = [];
        const viewportH = window.innerHeight || 800;

        blockMap.forEach((units, blockEl) => {
            if (!blockEl || typeof blockEl.getBoundingClientRect !== 'function') {
                viewportUnits.push(...units);
                return;
            }
            const rect = blockEl.getBoundingClientRect();
            const isNearViewport = rect.bottom >= -150 && rect.top <= viewportH + 300;
            if (isNearViewport) {
                viewportUnits.push(...units);
            } else {
                offscreenBlocks.push({ blockEl, units });
            }
        });

        processUnitQueue(viewportUnits, (ok) => {
            if (ok !== false) {
                postTranslateIpc({
                    type: 'translationFinished',
                    translatedCount: state.translatedCount,
                    sourceLang: state.effectiveSourceLang,
                    targetLang: state.targetLang,
                    isPivot: state.isPivot
                });
            }

            if (state.intersectionObserver) {
                state.intersectionObserver.disconnect();
            }
            if ('IntersectionObserver' in window && offscreenBlocks.length > 0) {
                state.intersectionObserver = new IntersectionObserver((entries) => {
                    if (!state.isPageTranslated) return;
                    const newlyVisible = [];
                    for (let i = 0; i < entries.length; i++) {
                        const entry = entries[i];
                        if (entry.isIntersecting) {
                            const units = pendingBlocks.get(entry.target);
                            if (units) {
                                newlyVisible.push(...units);
                                pendingBlocks.delete(entry.target);
                            }
                            state.intersectionObserver.unobserve(entry.target);
                        }
                    }
                    if (newlyVisible.length > 0) {
                        processUnitQueue(newlyVisible);
                    }
                }, { rootMargin: '320px 0px' });

                for (let i = 0; i < offscreenBlocks.length; i++) {
                    const item = offscreenBlocks[i];
                    pendingBlocks.set(item.blockEl, item.units);
                    state.intersectionObserver.observe(item.blockEl);
                }
            } else if (offscreenBlocks.length > 0) {
                const rest = [];
                for (let i = 0; i < offscreenBlocks.length; i++) {
                    rest.push(...offscreenBlocks[i].units);
                }
                processUnitQueue(rest);
            }
        });

        setupMutationObserver();
        showPageStatusPill();
    }

    function computeDesiredPairs(src, tgt) {
        if (src === tgt) return { isPivot: false, pairs: [] };
        if (src === 'en' || tgt === 'en') {
            return { isPivot: false, pairs: [`${src}-${tgt}`] };
        }
        return { isPivot: true, pairs: [`${src}-en`, `en-${tgt}`] };
    }

    function arePairsLoadedInWorker(pairs) {
        if (typeof window.__BERGAMOT_WASM_TRANSLATE__ === 'function') {
            return true;
        }
        if (!bergamotEngine.initialized || pairs.length === 0) {
            return false;
        }
        for (let i = 0; i < pairs.length; i++) {
            if (!bergamotEngine.loadedPairs.has(pairs[i])) {
                return false;
            }
        }
        return true;
    }

    function translatePage(sourceLang, targetLang) {
        state.sourceLang = sourceLang || state.sourceLang || 'auto';
        state.targetLang = targetLang || state.targetLang || 'ru';
        state.effectiveSourceLang = resolveEffectiveSource(state.sourceLang, '', state.targetLang);
        state.isPageTranslated = true;

        const planInfo = computeDesiredPairs(state.effectiveSourceLang, state.targetLang);
        state.activePairs = planInfo.pairs;
        state.isPivot = planInfo.isPivot;

        showPageStatusPill();

        if (arePairsLoadedInWorker(planInfo.pairs)) {
            executeDomPageTranslation();
            return;
        }

        state.isDownloading = true;
        updatePageStatusPill(state.uiStrings.downloading);

        postTranslateIpc({
            type: 'ensureModels',
            action: 'page',
            requestId: 'page_' + Date.now(),
            sourceLang: state.effectiveSourceLang,
            targetLang: state.targetLang,
            url: window.location.href
        });
    }

    async function translateSelectionAsync(text, sourceLang, targetLang) {
        const trimmed = (text || '').trim();
        if (!trimmed) return '';

        const effectiveSource = resolveEffectiveSource(sourceLang, trimmed, targetLang);
        if (effectiveSource === targetLang) {
            return trimmed;
        }

        const cached = cacheGet(effectiveSource, targetLang, trimmed);
        if (cached !== null) {
            return cached;
        }

        const planInfo = computeDesiredPairs(effectiveSource, targetLang);
        if (arePairsLoadedInWorker(planInfo.pairs)) {
            const out = await bergamotEngine.translateBatch([trimmed], planInfo.pairs, planInfo.isPivot);
            const translated = out[0] || trimmed;
            cacheSet(effectiveSource, targetLang, trimmed, translated);
            return translated;
        }

        return await new Promise((resolve, reject) => {
            const requestId = 'sel_' + Date.now();
            state.pendingSelectionRequest = {
                requestId,
                text: trimmed,
                sourceLang: effectiveSource,
                targetLang,
                resolve,
                reject
            };
            const sent = postTranslateIpc({
                type: 'ensureModels',
                action: 'selection',
                requestId,
                sourceLang: effectiveSource,
                targetLang
            });
            if (!sent) {
                state.pendingSelectionRequest = null;
                reject(new Error('IPC bridge unavailable'));
            }
        });
    }

    async function onModelsReady(manifest) {
        if (!manifest || !Array.isArray(manifest.models)) return;
        try {
            state.isDownloading = false;
            state.isLoadingWasm = true;
            updatePageStatusPill(state.uiStrings.loadingWasm);
            updateSelectionResultBox(state.uiStrings.loadingWasm);

            bergamotEngine.markManifestReady(manifest);

            state.isLoadingWasm = false;
            state.effectiveSourceLang = manifest.sourceLang || state.effectiveSourceLang;
            state.targetLang = manifest.targetLang || state.targetLang;
            state.isPivot = Boolean(manifest.isPivot);
            state.activePairs = manifest.models.map((m) => m.pair);

            if (manifest.action === 'selection' && state.pendingSelectionRequest) {
                const req = state.pendingSelectionRequest;
                state.pendingSelectionRequest = null;
                const out = await bergamotEngine.translateBatch(
                    [req.text],
                    state.activePairs,
                    state.isPivot
                );
                const result = out[0] || req.text;
                cacheSet(req.sourceLang, req.targetLang, req.text, result);
                req.resolve(result);
            } else if (manifest.action === 'page' || manifest.action === 'auto_page' || state.isPageTranslated) {
                if (manifest.requestId === 'auto_page' && state.userRestoredOriginal) {
                    return;
                }
                state.isPageTranslated = true;
                showPageStatusPill();
                executeDomPageTranslation();
            }
        } catch (err) {
            state.isDownloading = false;
            state.isLoadingWasm = false;
            console.error('[TakeTranslator] Failed to initialize Bergamot WASM:', err);
            updatePageStatusPill(String(err));
            if (state.pendingSelectionRequest) {
                const req = state.pendingSelectionRequest;
                state.pendingSelectionRequest = null;
                req.reject(err);
            }
        }
    }

    function onBatchResult(payload) {
        bergamotEngine.handleBatchResult(payload);
    }

    function onDownloadProgress(progress) {
        if (!progress) return;
        state.isDownloading = true;
        const pct = Math.round((progress.fraction || 0) * 100);
        const msg = `${state.uiStrings.downloading} ${progress.formattedDownloaded || ''} / ${progress.formattedTotal || ''} (${pct}%)`;
        updatePageStatusPill(msg);
        if (state.pendingSelectionRequest) {
            updateSelectionResultBox(msg);
        }
    }

    function onDownloadError(payload) {
        state.isDownloading = false;
        state.isLoadingWasm = false;
        const errMsg = (payload && payload.error) || 'Download error';
        updatePageStatusPill(errMsg);
        if (state.pendingSelectionRequest) {
            const req = state.pendingSelectionRequest;
            state.pendingSelectionRequest = null;
            req.reject(new Error(errMsg));
        }
    }

    function restorePage() {
        state.isPageTranslated = false;
        state.userRestoredOriginal = true;
        state.isDownloading = false;
        state.isLoadingWasm = false;
        if (state.mutationTimer) {
            clearTimeout(state.mutationTimer);
            state.mutationTimer = null;
        }
        if (state.intersectionObserver) {
            state.intersectionObserver.disconnect();
            state.intersectionObserver = null;
        }
        if (state.mutationObserver) {
            state.mutationObserver.disconnect();
            state.mutationObserver = null;
        }

        isApplyingDomChange = true;
        try {
            while (translatedHtmlBlocks.length > 0) {
                const rec = translatedHtmlBlocks.pop();
                if (!rec || !rec.parent || !rec.parent.isConnected) continue;
                for (let i = 0; i < rec.insertedNodes.length; i++) {
                    const ins = rec.insertedNodes[i];
                    if (ins && ins.parentNode === rec.parent) {
                        rec.parent.removeChild(ins);
                    }
                }
                for (let s = rec.childSnapshots.length - 1; s >= 0; s--) {
                    const snap = rec.childSnapshots[s];
                    while (snap.el.firstChild) {
                        snap.el.removeChild(snap.el.firstChild);
                    }
                    for (let k = 0; k < snap.originalChildren.length; k++) {
                        snap.el.appendChild(snap.originalChildren[k]);
                    }
                }
                const refNode = rec.anchor && rec.anchor.parentNode === rec.parent ? rec.anchor : null;
                for (let i = 0; i < rec.originalNodes.length; i++) {
                    rec.parent.insertBefore(rec.originalNodes[i], refNode);
                }
            }
        } finally {
            isApplyingDomChange = false;
        }
        translatedHtmlNodes = new WeakSet();

        const nodes = Array.from(translatedNodes);
        translatedNodes.clear();
        state.translatedCount = 0;

        let idx = 0;
        function restoreStep() {
            const start = performance.now();
            isApplyingDomChange = true;
            try {
                while (idx < nodes.length && (performance.now() - start) < FRAME_BUDGET_MS * 2) {
                    const node = nodes[idx++];
                    const orig = originalTexts.get(node);
                    if (orig !== undefined && node.nodeValue !== orig) {
                        node.nodeValue = orig;
                    }
                }
            } finally {
                isApplyingDomChange = false;
            }
            if (idx < nodes.length) {
                requestAnimationFrame(restoreStep);
            } else {
                updatePageStatusPill();
            }
        }
        requestAnimationFrame(restoreStep);
    }

    function setupMutationObserver() {
        if (state.mutationObserver || !('MutationObserver' in window) || !document.body) {
            return;
        }
        const MAX_PENDING_ROOTS = 256;
        const MAX_BATCH_UNITS = 200;
        const pendingRoots = new Set();
        state.mutationObserver = new MutationObserver((mutations) => {
            if (isApplyingDomChange || !state.isPageTranslated) return;
            for (let i = 0; i < mutations.length; i++) {
                if (pendingRoots.size >= MAX_PENDING_ROOTS) break;
                const added = mutations[i].addedNodes;
                for (let j = 0; j < added.length; j++) {
                    if (pendingRoots.size >= MAX_PENDING_ROOTS) break;
                    const node = added[j];
                    if (
                        node.nodeType === Node.ELEMENT_NODE &&
                        node.id !== '__take_translate_host__' &&
                        !translatedHtmlNodes.has(node)
                    ) {
                        pendingRoots.add(node);
                    }
                }
            }
            if (pendingRoots.size > 0 && !state.mutationTimer) {
                state.mutationTimer = setTimeout(() => {
                    state.mutationTimer = null;
                    if (!state.isPageTranslated) return;
                    const batchUnits = [];
                    pendingRoots.forEach((rootEl) => {
                        if (batchUnits.length >= MAX_BATCH_UNITS) return;
                        const blocks = collectTranslationUnits(rootEl);
                        for (const uList of blocks.values()) {
                            if (batchUnits.length >= MAX_BATCH_UNITS) break;
                            const remaining = MAX_BATCH_UNITS - batchUnits.length;
                            batchUnits.push(...uList.slice(0, remaining));
                        }
                    });
                    pendingRoots.clear();
                    if (batchUnits.length > 0 && arePairsLoadedInWorker(state.activePairs)) {
                        processUnitQueue(batchUnits);
                    }
                }, 500);
            }
        });

        state.mutationObserver.observe(document.body, {
            childList: true,
            subtree: true
        });
    }

    // Shadow-DOM floating translation UI

    let shadowRoot = null;
    let quickBtnEl = null;
    let popupCardEl = null;
    let statusPillEl = null;
    let currentSelectedText = '';
    let lastSelectionRect = null;

    function ensureShadowUi() {
        if (shadowRoot || !document.documentElement) return;

        const host = document.createElement('div');
        host.id = '__take_translate_host__';
        host.setAttribute('translate', 'no');
        host.className = 'notranslate';
        host.style.cssText = 'position:fixed;top:0;left:0;width:0;height:0;z-index:2147483647;pointer-events:none;';
        document.documentElement.appendChild(host);

        shadowRoot = host.attachShadow({ mode: 'closed' });

        const style = document.createElement('style');
        style.textContent = `
            * {
                box-sizing: border-box;
                font-family: "Inter", -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
            }
            .take-sel-trigger {
                position: fixed;
                pointer-events: auto;
                display: none;
                align-items: center;
                gap: 6px;
                padding: 6px 11px;
                border-radius: 999px;
                background: rgba(24, 28, 36, 0.96);
                color: #ffffff;
                border: 1px solid rgba(255, 255, 255, 0.16);
                box-shadow: 0 8px 24px rgba(0, 0, 0, 0.45);
                font-size: 12px;
                font-weight: 600;
                cursor: pointer;
                user-select: none;
                backdrop-filter: blur(16px);
                -webkit-backdrop-filter: blur(16px);
                transition: transform 0.14s ease, border-color 0.14s ease;
            }
            .take-sel-trigger:hover {
                transform: translateY(-1px);
                border-color: #2997ff;
            }
            .take-sel-trigger svg {
                width: 14px;
                height: 14px;
                color: #2997ff;
            }
            .take-popup-card {
                position: fixed;
                pointer-events: auto;
                display: none;
                flex-direction: column;
                gap: 10px;
                width: 340px;
                max-width: calc(100vw - 24px);
                padding: 14px;
                border-radius: 14px;
                background: rgba(24, 28, 36, 0.97);
                color: #ffffff;
                border: 1px solid rgba(255, 255, 255, 0.14);
                box-shadow: 0 18px 42px rgba(0, 0, 0, 0.55);
                backdrop-filter: blur(20px);
                -webkit-backdrop-filter: blur(20px);
            }
            .take-popup-header {
                display: flex;
                align-items: center;
                justify-content: space-between;
                gap: 8px;
            }
            .take-popup-title-row {
                display: flex;
                align-items: center;
                gap: 6px;
                font-size: 12.5px;
                font-weight: 700;
                color: #ffffff;
            }
            .take-wasm-badge {
                font-size: 10px;
                font-weight: 700;
                padding: 2px 6px;
                border-radius: 999px;
                background: rgba(48, 209, 88, 0.16);
                color: #30d158;
                border: 1px solid rgba(48, 209, 88, 0.35);
            }
            .take-popup-close {
                background: transparent;
                border: none;
                color: #9ba3b4;
                cursor: pointer;
                padding: 2px 6px;
                border-radius: 6px;
                font-size: 14px;
            }
            .take-popup-close:hover {
                background: rgba(255, 255, 255, 0.1);
                color: #ffffff;
            }
            .take-lang-bar {
                display: flex;
                align-items: center;
                gap: 6px;
            }
            .take-lang-select {
                flex: 1;
                background: rgba(255, 255, 255, 0.07);
                color: #ffffff;
                border: 1px solid rgba(255, 255, 255, 0.12);
                border-radius: 8px;
                padding: 4px 8px;
                font-size: 12px;
                outline: none;
            }
            .take-Popup-result {
                background: rgba(255, 255, 255, 0.05);
                border: 1px solid rgba(255, 255, 255, 0.08);
                border-radius: 10px;
                padding: 10px;
                font-size: 13px;
                line-height: 1.45;
                color: #f0f6fc;
                max-height: 160px;
                overflow-y: auto;
                white-space: pre-wrap;
                word-break: break-word;
            }
            .take-popup-actions {
                display: flex;
                align-items: center;
                justify-content: space-between;
                gap: 8px;
            }
            .take-btn {
                border: 1px solid rgba(255, 255, 255, 0.12);
                background: rgba(255, 255, 255, 0.07);
                color: #ffffff;
                border-radius: 8px;
                padding: 6px 10px;
                font-size: 11.5px;
                font-weight: 600;
                cursor: pointer;
                transition: background 0.14s ease;
            }
            .take-btn:hover {
                background: rgba(255, 255, 255, 0.14);
            }
            .take-btn-primary {
                background: #007aff;
                border-color: #007aff;
            }
            .take-btn-primary:hover {
                background: #2997ff;
            }
            .take-status-pill,
            .take-status-pill.take-light {
                --pill-bg: #ffffff;
                --pill-color: #1f2328;
                --pill-border: rgba(0, 0, 0, 0.14);
                --pill-shadow: 0 4px 20px rgba(0, 0, 0, 0.15), 0 1px 4px rgba(0, 0, 0, 0.08);
                --btn-bg: #f3f4f6;
                --btn-color: #1f2328;
                --btn-border: rgba(0, 0, 0, 0.12);
                --btn-hover: #e5e7eb;
                --badge-bg: rgba(46, 160, 67, 0.14);
                --badge-color: #1a7f37;
                --badge-border: rgba(46, 160, 67, 0.32);
                --close-color: #57606a;
                --close-hover: #1f2328;
                --close-hover-bg: rgba(0, 0, 0, 0.08);
            }
            .take-status-pill.take-dark {
                --pill-bg: rgba(24, 28, 36, 0.94);
                --pill-color: #ffffff;
                --pill-border: rgba(255, 255, 255, 0.15);
                --pill-shadow: 0 8px 24px rgba(0, 0, 0, 0.45);
                --btn-bg: rgba(255, 255, 255, 0.10);
                --btn-color: #ffffff;
                --btn-border: rgba(255, 255, 255, 0.15);
                --btn-hover: rgba(255, 255, 255, 0.18);
                --badge-bg: rgba(48, 209, 88, 0.16);
                --badge-color: #30d158;
                --badge-border: rgba(48, 209, 88, 0.35);
                --close-color: #9ba3b4;
                --close-hover: #ffffff;
                --close-hover-bg: rgba(255, 255, 255, 0.10);
            }
            .take-status-pill {
                position: fixed;
                bottom: 16px;
                right: 16px;
                pointer-events: auto;
                display: none;
                align-items: center;
                gap: 8px;
                padding: 6px 12px;
                border-radius: 999px;
                background: var(--pill-bg);
                color: var(--pill-color);
                border: 1px solid var(--pill-border);
                box-shadow: var(--pill-shadow);
                font-size: 12px;
                font-weight: 500;
                backdrop-filter: blur(16px);
                -webkit-backdrop-filter: blur(16px);
                z-index: 2147483647;
                transition: background 0.15s ease, color 0.15s ease, border-color 0.15s ease, box-shadow 0.15s ease;
            }
            .take-status-pill .take-wasm-badge {
                font-size: 10px;
                font-weight: 700;
                padding: 2px 6px;
                border-radius: 999px;
                background: var(--badge-bg);
                color: var(--badge-color);
                border: 1px solid var(--badge-border);
            }
            .take-status-pill .take-btn {
                background: var(--btn-bg);
                color: var(--btn-color);
                border: 1px solid var(--btn-border);
                border-radius: 8px;
                padding: 4px 10px;
                font-size: 11.5px;
                font-weight: 600;
                cursor: pointer;
                transition: background 0.14s ease, border-color 0.14s ease;
            }
            .take-status-pill .take-btn:hover {
                background: var(--btn-hover);
            }
            .take-status-pill .take-pill-close {
                background: transparent;
                border: none;
                color: var(--close-color);
                cursor: pointer;
                padding: 2px 6px;
                border-radius: 6px;
                font-size: 13px;
                transition: background 0.14s ease, color 0.14s ease;
            }
            .take-status-pill .take-pill-close:hover {
                background: var(--close-hover-bg);
                color: var(--close-hover);
            }
        `;
        shadowRoot.appendChild(style);

        quickBtnEl = document.createElement('button');
        quickBtnEl.className = 'take-sel-trigger';
        quickBtnEl.innerHTML = `
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <path d="M5 8l6 6"></path><path d="M4 14l6-6 2-3"></path><path d="M2 5h12"></path><path d="M7 2h1"></path>
                <path d="M22 22l-5-10-5 10"></path><path d="M14 18h6"></path>
            </svg>
            <span class="take-sel-label"></span>
        `;
        const quickLabel = quickBtnEl.querySelector('.take-sel-label');
        if (quickLabel) {
            quickLabel.textContent = state.uiStrings.translateButton || 'Translate';
        }
        quickBtnEl.addEventListener('mousedown', (e) => {
            e.preventDefault();
            e.stopPropagation();
            openSelectionPopupCard();
        });
        shadowRoot.appendChild(quickBtnEl);

        popupCardEl = document.createElement('div');
        popupCardEl.className = 'take-popup-card';
        popupCardEl.innerHTML = `
            <div class="take-popup-header">
                <div class="take-popup-title-row">
                    <span class="take-title-text">${state.uiStrings.title}</span>
                    <span class="take-wasm-badge">${state.uiStrings.badge}</span>
                </div>
                <button class="take-popup-close" title="${state.uiStrings.close}">✕</button>
            </div>
            <div class="take-lang-bar">
                <select class="take-lang-select take-src-select">
                    <option value="auto">Auto</option>
                    <option value="en">English (EN)</option>
                    <option value="ru">Русский (RU)</option>
                    <option value="de">Deutsch (DE)</option>
                    <option value="fr">Français (FR)</option>
                    <option value="es">Español (ES)</option>
                    <option value="zh">中文 (ZH)</option>
                    <option value="ja">日本語 (JA)</option>
                </select>
                <span>→</span>
                <select class="take-lang-select take-tgt-select">
                    <option value="ru">Русский (RU)</option>
                    <option value="en">English (EN)</option>
                    <option value="de">Deutsch (DE)</option>
                    <option value="fr">Français (FR)</option>
                    <option value="es">Español (ES)</option>
                    <option value="zh">中文 (ZH)</option>
                    <option value="ja">日本語 (JA)</option>
                </select>
            </div>
            <div class="take-Popup-result"></div>
            <div class="take-popup-actions">
                <button class="take-btn take-copy-btn">${state.uiStrings.copy}</button>
                <button class="take-btn take-btn-primary take-full-page-btn">${state.uiStrings.translatePage}</button>
            </div>
        `;
        popupCardEl.addEventListener('mousedown', (e) => e.stopPropagation());

        const closeBtn = popupCardEl.querySelector('.take-popup-close');
        const srcSelect = popupCardEl.querySelector('.take-src-select');
        const tgtSelect = popupCardEl.querySelector('.take-tgt-select');
        const copyBtn = popupCardEl.querySelector('.take-copy-btn');
        const fullPageBtn = popupCardEl.querySelector('.take-full-page-btn');
        const resultBox = popupCardEl.querySelector('.take-Popup-result');

        closeBtn.addEventListener('click', hideSelectionUi);

        function refreshSelectionTranslation() {
            state.sourceLang = srcSelect.value;
            state.targetLang = tgtSelect.value;
            resultBox.textContent = '…';
            translateSelectionAsync(currentSelectedText, state.sourceLang, state.targetLang)
                .then((out) => {
                    resultBox.textContent = out;
                })
                .catch((err) => {
                    resultBox.textContent = String(err.message || err);
                });
        }

        srcSelect.addEventListener('change', refreshSelectionTranslation);
        tgtSelect.addEventListener('change', refreshSelectionTranslation);

        copyBtn.addEventListener('click', () => {
            if (navigator.clipboard && resultBox.textContent) {
                navigator.clipboard.writeText(resultBox.textContent).catch(() => {});
            }
            copyBtn.textContent = state.uiStrings.copied;
            setTimeout(() => {
                copyBtn.textContent = state.uiStrings.copy;
            }, 1200);
        });

        fullPageBtn.addEventListener('click', () => {
            hideSelectionUi();
            translatePage(srcSelect.value, tgtSelect.value);
        });

        shadowRoot.appendChild(popupCardEl);

        statusPillEl = document.createElement('div');
        statusPillEl.className = 'take-status-pill';
        statusPillEl.innerHTML = `
            <span class="take-wasm-badge">WASM</span>
            <span class="take-status-text"></span>
            <button class="take-btn take-toggle-orig-btn"></button>
            <button class="take-popup-close take-pill-close">✕</button>
        `;
        const toggleOrigBtn = statusPillEl.querySelector('.take-toggle-orig-btn');
        const pillClose = statusPillEl.querySelector('.take-pill-close');

        toggleOrigBtn.addEventListener('click', () => {
            if (state.isPageTranslated) {
                restorePage();
            } else {
                translatePage(state.sourceLang, state.targetLang);
            }
        });
        pillClose.addEventListener('click', () => {
            statusPillEl.style.display = 'none';
        });

        shadowRoot.appendChild(statusPillEl);
    }

    function updateSelectionResultBox(text) {
        if (!popupCardEl) return;
        const resultBox = popupCardEl.querySelector('.take-Popup-result');
        if (resultBox) {
            resultBox.textContent = text;
        }
    }

    function isPageLight() {
        try {
            if (document.body) {
                const bodyStyle = window.getComputedStyle(document.body);
                const bg = bodyStyle.backgroundColor;
                if (bg && bg !== 'transparent' && bg !== 'rgba(0, 0, 0, 0)') {
                    const m = bg.match(/rgba?\((\d+),\s*(\d+),\s*(\d+)/);
                    if (m) {
                        const luma = 0.299 * parseInt(m[1], 10) + 0.587 * parseInt(m[2], 10) + 0.114 * parseInt(m[3], 10);
                        return luma > 130;
                    }
                }
            }
            if (document.documentElement) {
                const docStyle = window.getComputedStyle(document.documentElement);
                const bg = docStyle.backgroundColor;
                if (bg && bg !== 'transparent' && bg !== 'rgba(0, 0, 0, 0)') {
                    const m = bg.match(/rgba?\((\d+),\s*(\d+),\s*(\d+)/);
                    if (m) {
                        const luma = 0.299 * parseInt(m[1], 10) + 0.587 * parseInt(m[2], 10) + 0.114 * parseInt(m[3], 10);
                        return luma > 130;
                    }
                }
            }
        } catch (_) {}
        const docTheme = document.documentElement ? document.documentElement.getAttribute('data-theme') : null;
        if (docTheme === 'dark') return false;
        if (docTheme === 'light') return true;
        return true;
    }

    function syncTheme() {
        if (!statusPillEl) return;
        if (isPageLight()) {
            statusPillEl.classList.add('take-light');
            statusPillEl.classList.remove('take-dark');
        } else {
            statusPillEl.classList.add('take-dark');
            statusPillEl.classList.remove('take-light');
        }
    }

    function showPageStatusPill() {
        ensureShadowUi();
        if (!statusPillEl) return;
        syncTheme();
        statusPillEl.style.display = 'inline-flex';
        updatePageStatusPill();
    }

    function updatePageStatusPill(customMessage) {
        if (!statusPillEl) return;
        syncTheme();
        const txt = statusPillEl.querySelector('.take-status-text');
        const btn = statusPillEl.querySelector('.take-toggle-orig-btn');
        if (customMessage) {
            txt.textContent = customMessage;
            btn.textContent = state.uiStrings.restorePage;
            return;
        }
        if (state.isPageTranslated) {
            const pivotSuffix = state.isPivot ? ' • Pivot EN' : '';
            txt.textContent = `${state.effectiveSourceLang.toUpperCase()} → ${state.targetLang.toUpperCase()}${pivotSuffix} (${state.translatedCount})`;
            btn.textContent = state.uiStrings.restorePage;
        } else {
            txt.textContent = state.uiStrings.restorePage;
            btn.textContent = state.uiStrings.translatePage;
        }
    }

    function hideSelectionUi() {
        if (quickBtnEl) quickBtnEl.style.display = 'none';
        if (popupCardEl) popupCardEl.style.display = 'none';
    }

    function openSelectionPopupCard() {
        ensureShadowUi();
        if (!popupCardEl || !currentSelectedText) return;
        if (quickBtnEl) quickBtnEl.style.display = 'none';

        const srcSelect = popupCardEl.querySelector('.take-src-select');
        const tgtSelect = popupCardEl.querySelector('.take-tgt-select');
        const resultBox = popupCardEl.querySelector('.take-Popup-result');

        srcSelect.value = state.sourceLang;
        tgtSelect.value = state.targetLang;
        resultBox.textContent = '…';

        const rect = lastSelectionRect || { left: 24, bottom: 60, top: 40 };
        const top = Math.min(window.innerHeight - 230, Math.max(12, rect.bottom + 8));
        const left = Math.min(window.innerWidth - 356, Math.max(12, rect.left));

        popupCardEl.style.top = `${top}px`;
        popupCardEl.style.left = `${left}px`;
        popupCardEl.style.display = 'flex';

        translateSelectionAsync(currentSelectedText, state.sourceLang, state.targetLang)
            .then((out) => {
                resultBox.textContent = out;
            })
            .catch((err) => {
                resultBox.textContent = String(err.message || err);
            });
    }

    document.addEventListener('mouseup', () => {
        if (!state.selectionPopupEnabled) return;
        if (window.location.protocol === 'take:') return;

        setTimeout(() => {
            const sel = window.getSelection();
            const text = sel ? sel.toString().trim() : '';
            if (!text || text.length < 2 || text.length > 1200) {
                if (quickBtnEl) quickBtnEl.style.display = 'none';
                return;
            }
            if (sel.rangeCount === 0) return;
            const range = sel.getRangeAt(0);
            const containerEl = range.commonAncestorContainer.nodeType === Node.ELEMENT_NODE
                ? range.commonAncestorContainer
                : range.commonAncestorContainer.parentElement;
            if (isSkippableElement(containerEl)) return;

            currentSelectedText = text;
            lastSelectionRect = range.getBoundingClientRect();
            ensureShadowUi();
            if (!quickBtnEl) return;

            const top = Math.min(window.innerHeight - 44, Math.max(8, lastSelectionRect.bottom + 6));
            const left = Math.min(window.innerWidth - 130, Math.max(8, lastSelectionRect.left));
            quickBtnEl.style.top = `${top}px`;
            quickBtnEl.style.left = `${left}px`;
            quickBtnEl.style.display = 'inline-flex';
        }, 20);
    }, { passive: true });

    document.addEventListener('mousedown', (e) => {
        if (e.target && e.target.id === '__take_translate_host__') return;
        hideSelectionUi();
    }, { passive: true });

    document.addEventListener('keydown', (e) => {
        if (e.key === 'Escape') {
            hideSelectionUi();
        }
    }, { passive: true });

    function checkAndAutoTranslate(targetLang) {
        targetLang = targetLang || state.targetLang || 'ru';
        if (state.isPageTranslated || state.userRestoredOriginal) {
            return;
        }

        function runAutoCheck() {
            if (state.isPageTranslated || state.userRestoredOriginal) return;
            const detected = detectPageLanguage();
            state.effectiveSourceLang = detected;
            if (detected && detected !== targetLang) {
                translatePage(detected, targetLang);
            }
        }

        runAutoCheck();
        if (!state.isPageTranslated && !state.userRestoredOriginal) {
            setTimeout(runAutoCheck, 200);
            setTimeout(runAutoCheck, 600);
        }
    }

    window.__TakeTranslator = {
        translatePage,
        restorePage,
        checkAndAutoTranslate,
        translateText: translateSelectionAsync,
        openSelectionPopup: openSelectionPopupCard,
        onModelsReady,
        onBatchResult,
        onDownloadProgress,
        onDownloadError,
        setConfig(cfg) {
            if (!cfg) return;
            if (cfg.sourceLang) state.sourceLang = cfg.sourceLang;
            if (cfg.targetLang) state.targetLang = cfg.targetLang;
            if (typeof cfg.selectionPopupEnabled === 'boolean') {
                state.selectionPopupEnabled = cfg.selectionPopupEnabled;
                if (!state.selectionPopupEnabled) hideSelectionUi();
            }
            if (cfg.uiStrings) {
                Object.assign(state.uiStrings, cfg.uiStrings);
                if (quickBtnEl) {
                    const quickLabel = quickBtnEl.querySelector('.take-sel-label');
                    if (quickLabel) {
                        quickLabel.textContent = state.uiStrings.translateButton || 'Translate';
                    }
                }
            }
        },
        getStats() {
            return {
                isPageTranslated: state.isPageTranslated,
                isDownloading: state.isDownloading,
                isLoadingWasm: state.isLoadingWasm,
                translatedCount: state.translatedCount,
                cacheHits: state.cacheHits,
                cacheSize: translationCache.size,
                batchesProcessed: state.batchesProcessed,
                sourceLang: state.sourceLang,
                effectiveSourceLang: state.effectiveSourceLang,
                targetLang: state.targetLang,
                isPivot: state.isPivot,
                activePairs: state.activePairs,
                loadedPairs: Array.from(bergamotEngine.loadedPairs)
            };
        },
        detectPageLanguage: notifyPageLanguage
    };

    let langDetectRetries = 0;

    function notifyPageLanguage() {
        if (!document.body && !document.documentElement) return;
        const bodyText = document.body ? (document.body.innerText || '').trim() : '';
        const htmlLang = document.documentElement && document.documentElement.lang
            ? document.documentElement.lang.trim()
            : '';
        if (bodyText.length < 20 && !htmlLang && langDetectRetries < 2) {
            langDetectRetries++;
            setTimeout(notifyPageLanguage, 500);
            return;
        }
        const detected = detectPageLanguage();
        state.effectiveSourceLang = detected;
        postTranslateIpc({
            type: 'pageLanguageDetected',
            lang: detected,
            url: window.location.href
        });
    }

    if (document.readyState === 'complete') {
        notifyPageLanguage();
    } else {
        window.addEventListener('load', () => setTimeout(notifyPageLanguage, 80));
        document.addEventListener('DOMContentLoaded', () => setTimeout(notifyPageLanguage, 100));
        setTimeout(notifyPageLanguage, 250);
    }

    window.addEventListener('popstate', () => {
        state.userRestoredOriginal = false;
        langDetectRetries = 0;
        setTimeout(notifyPageLanguage, 200);
    });
})();
