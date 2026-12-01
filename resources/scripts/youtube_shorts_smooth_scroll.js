(function() {
    'use strict';
    if (window.__take_shorts_smooth_wheel__) return;
    window.__take_shorts_smooth_wheel__ = true;

    let lastStepAt = 0;
    let lastTouchpadAt = 0;
    let wheelAttached = false;

    function isShortsPage() {
        try {
            const h = location.hostname || '';
            const p = location.pathname || '';
            return (h === 'youtube.com' || h === 'www.youtube.com' || h === 'm.youtube.com' || h.endsWith('.youtube.com')) &&
                (p === '/shorts' || p.startsWith('/shorts/'));
        } catch (_) {
            return false;
        }
    }

    function hasInnerScrollable(path, stopAt, dy) {
        for (let i = 0; i < path.length; i++) {
            const node = path[i];
            if (!node || node === stopAt || node === document || node === window) break;
            if (node.nodeType !== 1) continue;
            if (
                node.matches &&
                node.matches(
                    'ytd-engagement-panel-section-list-renderer, ytd-comments, tp-yt-paper-dialog, [role="dialog"]'
                )
            ) {
                return true;
            }
            if (node.scrollHeight <= node.clientHeight + 2) continue;
            const st = getComputedStyle(node);
            if (st.overflowY !== 'auto' && st.overflowY !== 'scroll' && st.overflowY !== 'overlay') continue;
            if (dy > 0 && node.scrollTop + node.clientHeight < node.scrollHeight - 1) return true;
            if (dy < 0 && node.scrollTop > 1) return true;
        }
        return false;
    }

    function onWheel(e) {
        if (!isShortsPage()) {
            syncWheelListener();
            return;
        }
        if (e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
        const dy = e.deltaY;
        const dx = e.deltaX || 0;
        if (!dy || Math.abs(dy) <= Math.abs(dx)) return;

        const now = Date.now();
        if (e.deltaMode === 0) {
            if (dx !== 0 || Math.abs(dy) < 35) {
                lastTouchpadAt = now;
                return;
            }
            if (now - lastTouchpadAt < 350) {
                lastTouchpadAt = now;
                return;
            }
        }

        const scroller = document.querySelector('#shorts-container');
        const carousel = document.querySelector('ytd-shorts-carousel');
        const path = typeof e.composedPath === 'function' ? e.composedPath() : [];
        const activeRoot = (scroller && path.includes(scroller))
            ? scroller
            : (carousel && path.includes(carousel))
            ? carousel
            : null;
        if (!activeRoot) return;
        if (hasInnerScrollable(path, activeRoot, dy)) return;

        if (now - lastStepAt < 260) {
            e.preventDefault();
            return;
        }

        const dir = dy > 0 ? 1 : -1;
        const reducedMotion = typeof window.matchMedia === 'function' &&
            window.matchMedia('(prefers-reduced-motion: reduce)').matches;
        const behavior = reducedMotion ? 'auto' : 'smooth';

        if (activeRoot === scroller) {
            const scStyle = getComputedStyle(scroller);
            const scScrollable = (scStyle.overflowY === 'scroll' || scStyle.overflowY === 'auto') &&
                scroller.scrollHeight > scroller.clientHeight + 20 &&
                (scStyle.scrollSnapType || '').indexOf('y') !== -1;
            if (scScrollable) {
                const nodes = scroller.querySelectorAll('.reel-video-in-sequence-new');
                const measured = [];
                for (let i = 0; i < nodes.length; i++) {
                    const rect = nodes[i].getBoundingClientRect();
                    if (rect.height > 50) {
                        measured.push({ el: nodes[i], top: rect.top });
                    }
                }
                if (measured.length >= 2) {
                    measured.sort((a, b) => a.top - b.top);
                    e.preventDefault();
                    const scTop = scroller.getBoundingClientRect().top;
                    let curIdx = 0;
                    let bestDist = Infinity;
                    for (let i = 0; i < measured.length; i++) {
                        const d = Math.abs(measured[i].top - scTop);
                        if (d < bestDist) {
                            bestDist = d;
                            curIdx = i;
                        }
                    }
                    const nextIdx = Math.max(0, Math.min(measured.length - 1, curIdx + dir));
                    if (nextIdx !== curIdx) {
                        lastStepAt = now;
                        measured[nextIdx].el.scrollIntoView({ behavior: behavior, block: 'nearest', inline: 'center' });
                    }
                    return;
                }
            }
        }

        const btn = document.querySelector(dir > 0 ? '#navigation-button-down button' : '#navigation-button-up button');
        if (btn) {
            e.preventDefault();
            lastStepAt = now;
            btn.click();
        }
    }

    function syncWheelListener() {
        const onShorts = isShortsPage();
        if (onShorts && !wheelAttached) {
            window.addEventListener('wheel', onWheel, { capture: true, passive: false });
            wheelAttached = true;
        } else if (!onShorts && wheelAttached) {
            window.removeEventListener('wheel', onWheel, { capture: true });
            wheelAttached = false;
        }
    }

    syncWheelListener();
    window.addEventListener('yt-navigate-start', syncWheelListener, true);
    window.addEventListener('yt-navigate-finish', syncWheelListener, true);
    window.addEventListener('yt-page-data-updated', syncWheelListener, true);
    window.addEventListener('popstate', syncWheelListener, true);
    if (window.navigation && typeof window.navigation.addEventListener === 'function') {
        window.navigation.addEventListener('navigatesuccess', syncWheelListener);
    }
    if (typeof document !== 'undefined' && document.addEventListener) {
        document.addEventListener('click', function(e) {
            const t = e && e.target;
            if (t && typeof t.closest === 'function' && t.closest('a, ytd-guide-entry-renderer, ytd-mini-guide-entry-renderer, ytd-reel-item-renderer, ytd-rich-item-renderer')) {
                setTimeout(syncWheelListener, 0);
                setTimeout(syncWheelListener, 300);
            }
        }, { capture: true, passive: true });
    }
})();
