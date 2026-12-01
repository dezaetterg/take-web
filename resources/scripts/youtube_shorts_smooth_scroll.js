(function() {
    'use strict';
    if (window.__take_shorts_smooth_wheel__) return;
    window.__take_shorts_smooth_wheel__ = true;

    let lastStepAt = 0;
    let lastTouchpadAt = 0;

    function isShortsPage() {
        try {
            const h = location.hostname || '';
            const p = location.pathname || '';
            return (h === 'www.youtube.com' || h === 'm.youtube.com' || h.endsWith('.youtube.com')) &&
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

    window.addEventListener('wheel', function(e) {
        if (!isShortsPage()) return;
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
                const reels = Array.from(scroller.querySelectorAll('.reel-video-in-sequence-new'))
                    .filter((el) => el.offsetHeight > 50)
                    .sort((a, b) => a.getBoundingClientRect().top - b.getBoundingClientRect().top);
                if (reels.length >= 2) {
                    e.preventDefault();
                    if (now - lastStepAt < 260) return;
                    const scTop = scroller.getBoundingClientRect().top;
                    let curIdx = 0;
                    let bestDist = Infinity;
                    for (let i = 0; i < reels.length; i++) {
                        const d = Math.abs(reels[i].getBoundingClientRect().top - scTop);
                        if (d < bestDist) {
                            bestDist = d;
                            curIdx = i;
                        }
                    }
                    const nextIdx = Math.max(0, Math.min(reels.length - 1, curIdx + dir));
                    if (nextIdx !== curIdx) {
                        lastStepAt = now;
                        reels[nextIdx].scrollIntoView({ behavior: behavior, block: 'nearest', inline: 'center' });
                    }
                    return;
                }
            }
        }

        const btn = document.querySelector(dir > 0 ? '#navigation-button-down button' : '#navigation-button-up button');
        if (btn) {
            e.preventDefault();
            if (now - lastStepAt < 260) return;
            lastStepAt = now;
            btn.click();
        }
    }, { capture: true, passive: false });
})();
