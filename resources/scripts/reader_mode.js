(function() {
    'use strict';

    if (window.__TakeReaderMode) return;

    let readerHost = null;
    let readerRoot = null;
    let savedDocOverflow = '';
    let savedBodyOverflow = '';
    let escapeHandler = null;
    let currentTheme = 'auto';
    let currentFontSize = 18;
    let uiStrings = {
        exit: 'Back to Original',
        fontDown: 'Decrease font size',
        fontUp: 'Increase font size',
        theme: 'Theme',
        defaultTitle: 'Article'
    };

    const UNLIKELY_CANDIDATES = /combx|comment|community|disqus|extra|foot|header|menu|remark|rss|shoutbox|sidebar|sponsor|ad-break|agegate|pagination|pager|popup|tweet|twitter|fb-|facebook|meta-social|share|nav|login|signup/i;
    const OK_MAYBE_ITS_CANDIDATE = /and|article|body|column|main|shadow|content|entry|page|pagination|post|text|blog|story/i;

    const SKIP_SUBTREE_TAGS = new Set([
        'SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE', 'NAV', 'HEADER', 'FOOTER',
        'ASIDE', 'FORM', 'BUTTON', 'INPUT', 'SELECT', 'TEXTAREA', 'IFRAME',
        'FRAME', 'FRAMESET', 'OBJECT', 'EMBED', 'APPLET', 'IMG', 'PICTURE',
        'FIGURE', 'SVG', 'MATH', 'CANVAS', 'VIDEO', 'AUDIO', 'SOURCE', 'TRACK',
        'MAP', 'AREA', 'DIALOG'
    ]);

    const ALLOWED_TAGS = new Set([
        'P', 'H1', 'H2', 'H3', 'H4', 'H5', 'H6',
        'UL', 'OL', 'LI', 'DL', 'DT', 'DD',
        'BLOCKQUOTE', 'PRE', 'CODE', 'KBD', 'SAMP',
        'EM', 'STRONG', 'B', 'I', 'U', 'S', 'SMALL', 'SUB', 'SUP', 'MARK', 'Q', 'CITE', 'ABBR', 'TIME',
        'BR', 'HR', 'A',
        'TABLE', 'THEAD', 'TBODY', 'TFOOT', 'TR', 'TH', 'TD', 'CAPTION',
        'ARTICLE', 'SECTION', 'DIV', 'SPAN'
    ]);

    function applyConfig(config) {
        if (!config || typeof config !== 'object') return;
        if (typeof config.theme === 'string' && ['auto', 'light', 'sepia', 'dark'].includes(config.theme)) {
            currentTheme = config.theme;
        }
        if (typeof config.fontSize === 'number' && Number.isFinite(config.fontSize)) {
            currentFontSize = Math.max(14, Math.min(26, Math.round(config.fontSize)));
        }
        if (config.strings && typeof config.strings === 'object') {
            if (typeof config.strings.exit === 'string' && config.strings.exit) uiStrings.exit = config.strings.exit;
            if (typeof config.strings.fontDown === 'string' && config.strings.fontDown) uiStrings.fontDown = config.strings.fontDown;
            if (typeof config.strings.fontUp === 'string' && config.strings.fontUp) uiStrings.fontUp = config.strings.fontUp;
            if (typeof config.strings.theme === 'string' && config.strings.theme) uiStrings.theme = config.strings.theme;
            if (typeof config.strings.defaultTitle === 'string' && config.strings.defaultTitle) uiStrings.defaultTitle = config.strings.defaultTitle;
        }
    }

    function getArticleTitle() {
        const ogTitle = document.querySelector('meta[property="og:title"]')?.getAttribute('content');
        if (ogTitle && ogTitle.trim()) return ogTitle.trim();

        const h1 = document.querySelector('h1');
        if (h1 && h1.innerText.trim()) return h1.innerText.trim();

        return document.title || uiStrings.defaultTitle;
    }

    function getArticleByline() {
        const authorMeta = document.querySelector('meta[name="author"]')?.getAttribute('content')
            || document.querySelector('meta[property="article:author"]')?.getAttribute('content');
        if (authorMeta && authorMeta.trim()) return authorMeta.trim();

        const bylineEl = document.querySelector('[rel="author"], .byline, .author, .entry-author, .article__author');
        if (bylineEl && bylineEl.innerText.trim()) return bylineEl.innerText.trim();

        const timeEl = document.querySelector('time');
        if (timeEl && timeEl.innerText.trim()) return timeEl.innerText.trim();

        return '';
    }

    function scoreNode(node) {
        if (!node || node.nodeType !== Node.ELEMENT_NODE) return 0;
        let score = 0;
        const tag = node.tagName.toLowerCase();

        if (tag === 'article' || tag === 'main' || node.getAttribute('role') === 'main') score += 35;
        if (tag === 'section') score += 15;
        if (tag === 'div') score += 5;

        const className = typeof node.className === 'string' ? node.className : '';
        const id = node.id || '';
        const matchStr = `${className} ${id}`;

        if (OK_MAYBE_ITS_CANDIDATE.test(matchStr)) score += 25;
        if (UNLIKELY_CANDIDATES.test(matchStr)) score -= 35;

        const pTags = node.getElementsByTagName('p');
        score += pTags.length * 5;

        const textLen = (node.innerText || '').trim().length;
        score += Math.min(Math.floor(textLen / 100), 50);

        const links = node.getElementsByTagName('a');
        let linkTextLen = 0;
        for (let i = 0; i < links.length; i++) {
            linkTextLen += (links[i].innerText || '').length;
        }
        const linkDensity = textLen > 0 ? (linkTextLen / textLen) : 1;
        if (linkDensity > 0.4) score -= 30;

        return score;
    }

    function findArticleElement() {
        const explicit = document.querySelector('article, [role="main"], .article-content, .post-content, .entry-content, #content, .story-body');
        if (explicit && (explicit.innerText || '').trim().length > 250) {
            return explicit;
        }

        const candidates = document.querySelectorAll('div, section, article, main');
        let bestCandidate = document.body;
        let maxScore = -999;

        for (let i = 0; i < candidates.length; i++) {
            const c = candidates[i];
            if (c.id === '__take_reader_host__') continue;
            const score = scoreNode(c);
            if (score > maxScore) {
                maxScore = score;
                bestCandidate = c;
            }
        }
        return bestCandidate;
    }

    function safeHttpHref(rawHref) {
        if (!rawHref || typeof rawHref !== 'string') return null;
        try {
            const resolved = new URL(rawHref, window.location.href);
            if (resolved.protocol === 'http:' || resolved.protocol === 'https:') {
                return resolved.href;
            }
        } catch (_) {}
        return null;
    }

    const MAX_SANITIZE_DEPTH = 40;
    const MAX_SANITIZE_NODES = 15000;

    function sanitizeNodeInto(srcNode, destParent, depth = 0, budget = { count: 0 }) {
        if (!srcNode || depth > MAX_SANITIZE_DEPTH || budget.count >= MAX_SANITIZE_NODES) return;
        budget.count++;
        if (srcNode.nodeType === Node.TEXT_NODE) {
            const text = srcNode.nodeValue;
            if (text) {
                destParent.appendChild(document.createTextNode(text));
            }
            return;
        }
        if (srcNode.nodeType !== Node.ELEMENT_NODE) return;

        const tag = srcNode.tagName.toUpperCase();
        if (SKIP_SUBTREE_TAGS.has(tag)) return;

        const cls = typeof srcNode.className === 'string' ? srcNode.className : '';
        const id = srcNode.id || '';
        const marker = `${cls} ${id}`;
        if (UNLIKELY_CANDIDATES.test(marker) && !OK_MAYBE_ITS_CANDIDATE.test(marker)) {
            return;
        }

        if (ALLOWED_TAGS.has(tag)) {
            const cleanEl = document.createElement(tag.toLowerCase());
            if (tag === 'A') {
                const safeUrl = safeHttpHref(srcNode.getAttribute('href'));
                if (safeUrl) {
                    cleanEl.setAttribute('href', safeUrl);
                    cleanEl.setAttribute('rel', 'noopener noreferrer');
                }
            } else if (tag === 'TD' || tag === 'TH') {
                const colspan = parseInt(srcNode.getAttribute('colspan') || '', 10);
                const rowspan = parseInt(srcNode.getAttribute('rowspan') || '', 10);
                if (colspan > 1 && colspan <= 20) cleanEl.setAttribute('colspan', String(colspan));
                if (rowspan > 1 && rowspan <= 20) cleanEl.setAttribute('rowspan', String(rowspan));
            }
            for (let child = srcNode.firstChild; child; child = child.nextSibling) {
                sanitizeNodeInto(child, cleanEl, depth + 1, budget);
            }
            destParent.appendChild(cleanEl);
        } else {
            for (let child = srcNode.firstChild; child; child = child.nextSibling) {
                sanitizeNodeInto(child, destParent, depth + 1, budget);
            }
        }
    }

    function postReaderIpc(payload) {
        try {
            if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.takeReaderMode) {
                window.webkit.messageHandlers.takeReaderMode.postMessage(JSON.stringify(Object.assign({
                    url: window.location.href
                }, payload)));
            }
        } catch (_) {}
    }

    function buildReaderStyles() {
        return `
            :host {
                all: initial;
                position: fixed !important;
                inset: 0 !important;
                z-index: 2147483647 !important;
                display: block !important;
                width: 100vw !important;
                height: 100vh !important;
            }
            .reader-shell {
                --r-bg: #fdfdfd;
                --r-fg: #1c1c1e;
                --r-muted: #6e6e73;
                --r-border: rgba(0, 0, 0, 0.12);
                --r-bar-bg: rgba(255, 255, 255, 0.90);
                --r-card-bg: #f2f2f7;
                --r-link: #1c71d8;
                --r-font: system-ui, -apple-system, "Cantarell", "Adwaita Sans", "Liberation Sans", sans-serif;
                position: fixed;
                inset: 0;
                overflow-y: auto;
                overflow-x: hidden;
                background-color: var(--r-bg);
                color: var(--r-fg);
                font-family: var(--r-font);
                font-size: ${currentFontSize}px;
                line-height: 1.75;
                text-rendering: optimizeLegibility;
                -webkit-font-smoothing: antialiased;
                transition: background-color 0.2s ease, color 0.2s ease;
            }
            .reader-shell[data-reader-theme="sepia"] {
                --r-bg: #fbf0d9;
                --r-fg: #5f4b32;
                --r-muted: #8c7658;
                --r-border: rgba(95, 75, 50, 0.15);
                --r-bar-bg: rgba(251, 240, 217, 0.92);
                --r-card-bg: #f4e3c3;
                --r-link: #a05a2c;
            }
            .reader-shell[data-reader-theme="dark"] {
                --r-bg: #1c1c1e;
                --r-fg: #f2f2f7;
                --r-muted: #98989d;
                --r-border: rgba(255, 255, 255, 0.15);
                --r-bar-bg: rgba(28, 28, 30, 0.92);
                --r-card-bg: #2c2c2e;
                --r-link: #62a0ea;
            }
            @media (prefers-color-scheme: dark) {
                .reader-shell[data-reader-theme="auto"] {
                    --r-bg: #1c1c1e;
                    --r-fg: #f2f2f7;
                    --r-muted: #98989d;
                    --r-border: rgba(255, 255, 255, 0.15);
                    --r-bar-bg: rgba(28, 28, 30, 0.92);
                    --r-card-bg: #2c2c2e;
                    --r-link: #62a0ea;
                }
            }
            #take-reader-bar {
                position: sticky;
                top: 0;
                left: 0;
                right: 0;
                display: flex;
                align-items: center;
                justify-content: space-between;
                padding: 10px 24px;
                background: var(--r-bar-bg);
                backdrop-filter: blur(20px);
                -webkit-backdrop-filter: blur(20px);
                border-bottom: 1px solid var(--r-border);
                z-index: 10;
            }
            .take-bar-group {
                display: flex;
                align-items: center;
                gap: 8px;
            }
            .take-bar-btn {
                background: var(--r-card-bg);
                color: var(--r-fg);
                border: 1px solid var(--r-border);
                border-radius: 8px;
                padding: 6px 12px;
                font-family: inherit;
                font-size: 13px;
                font-weight: 500;
                cursor: pointer;
                transition: opacity 0.15s ease, transform 0.1s ease;
                user-select: none;
            }
            .take-bar-btn:hover { opacity: 0.85; }
            .take-bar-btn:active { transform: scale(0.97); }
            #take-reader-article {
                max-width: 720px;
                margin: 0 auto;
                padding: 40px 20px 80px 20px;
                box-sizing: border-box;
            }
            #take-reader-header {
                margin-bottom: 32px;
                border-bottom: 1px solid var(--r-border);
                padding-bottom: 24px;
            }
            #take-reader-header h1 {
                font-size: 2.1em;
                line-height: 1.25;
                font-weight: 700;
                margin: 0 0 16px 0;
                letter-spacing: -0.02em;
            }
            .take-reader-meta {
                font-size: 0.9em;
                color: var(--r-muted);
                font-weight: 500;
            }
            #take-reader-content p { margin: 0 0 1.4em 0; }
            #take-reader-content h2, #take-reader-content h3, #take-reader-content h4 {
                line-height: 1.35;
                margin: 1.8em 0 0.7em 0;
                font-weight: 600;
            }
            #take-reader-content blockquote {
                margin: 1.5em 0;
                padding-left: 20px;
                border-left: 4px solid var(--r-link);
                font-style: italic;
                color: var(--r-muted);
            }
            #take-reader-content a {
                color: var(--r-link);
                text-decoration: underline;
                text-underline-offset: 3px;
            }
            #take-reader-content pre, #take-reader-content code {
                font-family: ui-monospace, "Liberation Mono", monospace;
                background: var(--r-card-bg);
                border-radius: 6px;
                padding: 2px 6px;
                font-size: 0.9em;
            }
            #take-reader-content pre {
                padding: 16px;
                overflow-x: auto;
            }
            #take-reader-content pre code {
                padding: 0;
                background: transparent;
            }
            #take-reader-content table {
                width: 100%;
                border-collapse: collapse;
                margin: 1.4em 0;
                font-size: 0.92em;
            }
            #take-reader-content th, #take-reader-content td {
                border: 1px solid var(--r-border);
                padding: 8px 10px;
                text-align: left;
            }
        `;
    }

    function enterReaderMode(config) {
        if (readerHost) return;
        applyConfig(config);

        const title = getArticleTitle();
        const byline = getArticleByline();
        const container = findArticleElement();

        const host = document.createElement('div');
        host.id = '__take_reader_host__';
        const shadow = host.attachShadow({ mode: 'closed' });

        const styleEl = document.createElement('style');
        styleEl.textContent = buildReaderStyles();
        shadow.appendChild(styleEl);

        const shell = document.createElement('div');
        shell.className = 'reader-shell';
        shell.setAttribute('data-reader-theme', currentTheme);

        const bar = document.createElement('div');
        bar.id = 'take-reader-bar';

        const leftGroup = document.createElement('div');
        leftGroup.className = 'take-bar-group';
        const exitBtn = document.createElement('button');
        exitBtn.type = 'button';
        exitBtn.className = 'take-bar-btn';
        exitBtn.id = 'take-exit-reader';
        exitBtn.textContent = '✕ ' + uiStrings.exit;
        exitBtn.addEventListener('click', exitReaderMode);
        leftGroup.appendChild(exitBtn);

        const rightGroup = document.createElement('div');
        rightGroup.className = 'take-bar-group';

        const fontDownBtn = document.createElement('button');
        fontDownBtn.type = 'button';
        fontDownBtn.className = 'take-bar-btn';
        fontDownBtn.id = 'take-font-down';
        fontDownBtn.title = uiStrings.fontDown;
        fontDownBtn.textContent = 'A−';
        fontDownBtn.addEventListener('click', () => adjustFontSize(-1));

        const fontUpBtn = document.createElement('button');
        fontUpBtn.type = 'button';
        fontUpBtn.className = 'take-bar-btn';
        fontUpBtn.id = 'take-font-up';
        fontUpBtn.title = uiStrings.fontUp;
        fontUpBtn.textContent = 'A+';
        fontUpBtn.addEventListener('click', () => adjustFontSize(1));

        const themeBtn = document.createElement('button');
        themeBtn.type = 'button';
        themeBtn.className = 'take-bar-btn';
        themeBtn.id = 'take-theme-btn';
        themeBtn.title = uiStrings.theme;
        themeBtn.textContent = uiStrings.theme;
        themeBtn.addEventListener('click', cycleTheme);

        rightGroup.appendChild(fontDownBtn);
        rightGroup.appendChild(fontUpBtn);
        rightGroup.appendChild(themeBtn);

        bar.appendChild(leftGroup);
        bar.appendChild(rightGroup);
        shell.appendChild(bar);

        const article = document.createElement('article');
        article.id = 'take-reader-article';

        const header = document.createElement('header');
        header.id = 'take-reader-header';
        const h1 = document.createElement('h1');
        h1.textContent = title;
        header.appendChild(h1);
        if (byline) {
            const meta = document.createElement('div');
            meta.className = 'take-reader-meta';
            meta.textContent = byline;
            header.appendChild(meta);
        }
        article.appendChild(header);

        const content = document.createElement('div');
        content.id = 'take-reader-content';
        if (container) {
            sanitizeNodeInto(container, content);
        }
        article.appendChild(content);
        shell.appendChild(article);
        shadow.appendChild(shell);

        savedDocOverflow = document.documentElement ? document.documentElement.style.overflow : '';
        savedBodyOverflow = document.body ? document.body.style.overflow : '';
        if (document.documentElement) document.documentElement.style.overflow = 'hidden';
        if (document.body) document.body.style.overflow = 'hidden';

        (document.documentElement || document.body).appendChild(host);
        readerHost = host;
        readerRoot = shell;

        escapeHandler = (e) => {
            if (e.key === 'Escape') {
                exitReaderMode();
            }
        };
        window.addEventListener('keydown', escapeHandler, true);

        postReaderIpc({ active: true });
    }

    function exitReaderMode() {
        if (!readerHost) return;

        if (escapeHandler) {
            window.removeEventListener('keydown', escapeHandler, true);
            escapeHandler = null;
        }
        if (readerHost.parentNode) {
            readerHost.parentNode.removeChild(readerHost);
        }
        readerHost = null;
        readerRoot = null;

        if (document.documentElement) document.documentElement.style.overflow = savedDocOverflow;
        if (document.body) document.body.style.overflow = savedBodyOverflow;

        postReaderIpc({ active: false });
    }

    function adjustFontSize(delta) {
        currentFontSize = Math.max(14, Math.min(26, currentFontSize + delta));
        if (readerRoot) {
            readerRoot.style.fontSize = `${currentFontSize}px`;
        }
        postReaderIpc({ active: true, fontSize: currentFontSize });
    }

    function cycleTheme() {
        const themes = ['auto', 'light', 'sepia', 'dark'];
        const nextIdx = (themes.indexOf(currentTheme) + 1) % themes.length;
        currentTheme = themes[nextIdx];
        if (readerRoot) {
            readerRoot.setAttribute('data-reader-theme', currentTheme);
        }
        postReaderIpc({ active: true, theme: currentTheme });
    }

    window.__TakeReaderMode = {
        isActive() {
            return Boolean(readerHost);
        },
        toggle(config) {
            if (readerHost) {
                exitReaderMode();
            } else {
                enterReaderMode(config);
            }
        }
    };
})();
