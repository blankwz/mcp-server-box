import React, { createContext, useContext } from 'react';
import { ServerStatus } from '../api';

export type PageKey = 'home' | 'chat' | 'tasks' | 'sessions' | 'connections' | 'folders' | 'policies' | 'activity' | 'settings';

export type NavParams = Record<string, string | undefined>;

const VALID_PAGES: Set<string> = new Set([
  'home',
  'chat',
  'tasks',
  'sessions',
  'connections',
  'folders',
  'policies',
  'activity',
  'settings',
]);

const LEGACY_MAP: Record<string, PageKey> = {
  dashboard: 'home',
  tokens: 'connections',
  workspaces: 'folders',
  tools: 'policies',
  audit: 'activity',
  settings: 'settings',
};

export function normalizePageKey(raw?: string): PageKey {
  if (!raw) return 'home';
  if (VALID_PAGES.has(raw)) return raw as PageKey;
  if (LEGACY_MAP[raw]) return LEGACY_MAP[raw];
  return 'home';
}

export function parseHash(hashStr: string): { page: PageKey; params: NavParams } {
  const cleaned = hashStr.replace(/^#\/?/, '');
  if (!cleaned) return { page: 'home', params: {} };
  const [pathPart, queryPart] = cleaned.split('?');
  const page = normalizePageKey(pathPart);
  const params: NavParams = {};
  if (queryPart) {
    const sp = new URLSearchParams(queryPart);
    sp.forEach((v, k) => {
      if (v) params[k] = v;
    });
  }
  return { page, params };
}

export function buildHash(page: PageKey, params?: NavParams): string {
  const sp = new URLSearchParams();
  if (params) {
    for (const [k, v] of Object.entries(params)) {
      if (v !== undefined && v !== '') {
        sp.set(k, v);
      }
    }
  }
  const qs = sp.toString();
  return qs ? `#/${page}?${qs}` : `#/${page}`;
}

export function focusElementById(focusId?: string) {
  if (!focusId || typeof document === 'undefined') return;
  let attempts = 0;
  const tryFocus = () => {
    const el = document.querySelector(`[data-focus-id="${CSS.escape(focusId)}"]`);
    if (el instanceof HTMLElement) {
      el.scrollIntoView({ behavior: 'smooth', block: 'center' });
      el.classList.remove('focus-highlight');
      void el.offsetWidth;
      el.classList.add('focus-highlight');
      window.setTimeout(() => el.classList.remove('focus-highlight'), 2100);
      return;
    }
    attempts += 1;
    if (attempts < 8) {
      window.setTimeout(tryFocus, 120);
    }
  };
  window.setTimeout(tryFocus, 60);
}

export interface NavigationContextValue {
  page: PageKey;
  params: NavParams;
  navigate: (target: string, params?: NavParams) => void;
  status: ServerStatus | null;
  refreshStatus: () => void;
  setGlobalWriteMode: (mode: 'readonly' | 'readwrite') => Promise<void>;
  resumeAllAI: () => Promise<void>;
}

export const NavigationContext = createContext<NavigationContextValue>({
  page: 'home',
  params: {},
  navigate: () => {},
  status: null,
  refreshStatus: () => {},
  setGlobalWriteMode: async () => {},
  resumeAllAI: async () => {},
});

export function useNavigation(): NavigationContextValue {
  return useContext(NavigationContext);
}
