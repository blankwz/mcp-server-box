import { useEffect } from 'react';

const FOLD_STORAGE_PREFIX = 'mb-ux-fold:';

/**
 * Magpie UX §6: Full-Row Disclosure guard.
 * Returns true when the user has dragged to select text, so clicking/releasing
 * on an expandable or navigable row will not accidentally toggle or navigate.
 */
export function hasActiveTextSelection(): boolean {
  if (typeof window === 'undefined') return false;
  const sel = window.getSelection();
  return Boolean(sel && !sel.isCollapsed && sel.toString().trim().length > 0);
}

/**
 * Read a persisted collapsible section state from localStorage.
 */
export function readFoldPref(key: string, defaultOpen = false): boolean {
  if (typeof window === 'undefined') return defaultOpen;
  try {
    const raw = window.localStorage.getItem(`${FOLD_STORAGE_PREFIX}${key}`);
    if (raw === '1') return true;
    if (raw === '0') return false;
  } catch {
    // ignore storage errors
  }
  return defaultOpen;
}

/**
 * Persist a collapsible section state to localStorage.
 */
export function writeFoldPref(key: string, open: boolean): void {
  if (typeof window === 'undefined') return;
  try {
    window.localStorage.setItem(`${FOLD_STORAGE_PREFIX}${key}`, open ? '1' : '0');
  } catch {
    // ignore storage errors
  }
}

/**
 * Magpie UX §3.4: List truncation helper.
 * When total items > threshold (default 7), show first `previewCount` (default 5)
 * unless expanded.
 */
export function sliceWithThreshold<T>(
  items: T[],
  expanded: boolean,
  threshold = 7,
  previewCount = 5
): { visible: T[]; hiddenCount: number; isTruncated: boolean } {
  if (expanded || items.length <= threshold) {
    return { visible: items, hiddenCount: 0, isTruncated: false };
  }
  return {
    visible: items.slice(0, previewCount),
    hiddenCount: items.length - previewCount,
    isTruncated: true,
  };
}

const POPUP_SELECTORS = [
  '.ant-select-dropdown:not(.ant-select-dropdown-hidden)',
  '.ant-popover:not(.ant-popover-hidden)',
  '.ant-dropdown:not(.ant-dropdown-hidden)',
  '.ant-picker-dropdown:not(.ant-picker-dropdown-hidden)',
].join(', ');

const OVERLAY_SELECTORS = '.ant-modal-wrap:not([style*="display: none"]), .ant-drawer-open';

function isElementVisible(el: Element): boolean {
  if (!(el instanceof HTMLElement)) return false;
  const rect = el.getBoundingClientRect();
  return rect.width > 0 && rect.height > 0;
}

/**
 * Global Magpie UX behavioral layer (pure UX, zero visual theme changes):
 * 1. Auto truncation tooltips (§4.2 #3): hover any ellipsis-clipped element to see full text,
 *    strictly avoiding duplicate native/custom tooltips.
 * 2. Escape key layering (§6): if a dropdown/popover is open inside a Modal/Drawer,
 *    first Escape closes only the popup and preserves the underlying Modal/Drawer.
 */
export function useMagpieGlobalUx(): void {
  useEffect(() => {
    if (typeof document === 'undefined' || typeof window === 'undefined') return;

    const handleMouseOver = (e: MouseEvent) => {
      const target = e.target;
      if (!(target instanceof HTMLElement)) return;
      // Fast-bail on non-leaf containers to avoid forcing synchronous layout reflow on every hover
      if (target.childElementCount > 0) return;
      if (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA') return;
      if (target.hasAttribute('title') && !target.dataset.mbAutoTip) return;
      if (target.closest('[aria-describedby]')) return;

      if (target.scrollWidth <= target.clientWidth + 1) return;
      const cs = window.getComputedStyle(target);
      if (cs.textOverflow !== 'ellipsis') return;

      const text = (target.textContent || '').trim();
      if (!text) return;
      target.setAttribute('title', text);
      target.dataset.mbAutoTip = '1';
    };

    const handleMouseOut = (e: MouseEvent) => {
      const target = e.target;
      if (!(target instanceof HTMLElement)) return;
      if (target.dataset.mbAutoTip === '1') {
        target.removeAttribute('title');
        delete target.dataset.mbAutoTip;
      }
    };

    const handleKeyDownCapture = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      const openOverlay = Array.from(document.querySelectorAll(OVERLAY_SELECTORS)).some(
        isElementVisible
      );
      if (!openOverlay) return;

      const openPopups = Array.from(document.querySelectorAll(POPUP_SELECTORS)).filter(
        isElementVisible
      );
      if (openPopups.length === 0) return;

      // Dismiss active popup/select without letting Escape also close the Modal/Drawer
      const activeEl = document.activeElement;
      if (activeEl instanceof HTMLElement) {
        activeEl.blur();
      }
      // Dispatch synthetic outside click on modal body to cleanly close AntD popups
      const modalContent = document.querySelector('.ant-modal-content, .ant-drawer-content');
      if (modalContent instanceof HTMLElement) {
        modalContent.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }));
      }
      e.stopPropagation();
    };

    document.addEventListener('mouseover', handleMouseOver, true);
    document.addEventListener('mouseout', handleMouseOut, true);
    document.addEventListener('keydown', handleKeyDownCapture, true);

    return () => {
      document.removeEventListener('mouseover', handleMouseOver, true);
      document.removeEventListener('mouseout', handleMouseOut, true);
      document.removeEventListener('keydown', handleKeyDownCapture, true);
    };
  }, []);
}
