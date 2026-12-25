import { useEffect, useRef, useState } from 'react';

export interface UseListKeyboardNavOptions<T> {
  items: readonly T[];
  enabled?: boolean;
  onOpen: (item: T, index: number) => void;
}

function isEditableTarget(el: Element | null): boolean {
  if (!el) return false;
  const tag = el.tagName;
  if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return true;
  if ((el as HTMLElement).isContentEditable) return true;
  if (el.closest('.ant-select-focused, .ant-picker-focused')) return true;
  return false;
}

function hasOpenOverlay(): boolean {
  if (typeof document === 'undefined') return false;
  if (document.querySelector('.ant-drawer-open')) return true;
  const wraps = document.querySelectorAll('.ant-modal-wrap');
  for (let i = 0; i < wraps.length; i += 1) {
    const node = wraps[i] as HTMLElement;
    if (node.style.display !== 'none' && node.offsetParent !== null) {
      return true;
    }
  }
  return false;
}

export function useListKeyboardNav<T>({
  items,
  enabled = true,
  onOpen,
}: UseListKeyboardNavOptions<T>) {
  const [activeIndex, setActiveIndex] = useState<number>(-1);
  const itemsRef = useRef(items);
  const onOpenRef = useRef(onOpen);
  const activeRef = useRef(activeIndex);

  itemsRef.current = items;
  onOpenRef.current = onOpen;
  activeRef.current = activeIndex;

  useEffect(() => {
    if (activeIndex >= items.length) {
      setActiveIndex(items.length > 0 ? items.length - 1 : -1);
    }
  }, [items.length, activeIndex]);

  useEffect(() => {
    if (!enabled) return;

    const onKeyDown = (e: KeyboardEvent) => {
      const list = itemsRef.current;
      if (list.length === 0) return;
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      if (isEditableTarget(document.activeElement)) return;
      if (hasOpenOverlay()) return;

      if (e.key === 'ArrowDown' || e.key === 'j') {
        e.preventDefault();
        if (document.activeElement instanceof HTMLElement) {
          document.activeElement.blur();
        }
        setActiveIndex((prev) => (prev < 0 ? 0 : Math.min(list.length - 1, prev + 1)));
      } else if (e.key === 'ArrowUp' || e.key === 'k') {
        e.preventDefault();
        if (document.activeElement instanceof HTMLElement) {
          document.activeElement.blur();
        }
        setActiveIndex((prev) => (prev <= 0 ? 0 : prev - 1));
      } else if (e.key === 'Home') {
        e.preventDefault();
        setActiveIndex(0);
      } else if (e.key === 'End') {
        e.preventDefault();
        setActiveIndex(list.length - 1);
      } else if (e.key === 'Enter') {
        const idx = activeRef.current;
        const activeTag = document.activeElement?.tagName;
        if (activeTag === 'BUTTON' || activeTag === 'A') return;
        if (idx >= 0 && idx < list.length) {
          e.preventDefault();
          onOpenRef.current(list[idx], idx);
        }
      } else if (e.key === 'Escape' && activeRef.current >= 0) {
        setActiveIndex(-1);
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [enabled]);

  useEffect(() => {
    if (activeIndex < 0) return;
    const el = document.querySelector('.mb-kbd-active');
    if (el instanceof HTMLElement) {
      el.scrollIntoView({ block: 'nearest' });
    }
  }, [activeIndex]);

  return { activeIndex, setActiveIndex };
}
