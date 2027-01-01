import { createContext, useContext } from 'react';
import { LoadedPlugin, ServerStatus } from '../api';

export type PageKey =
  | 'home'
  | 'tasks'
  | 'connections'
  | 'folders'
  | 'policies'
  | 'activity'
  | 'plugins'
  | 'plugin'
  | 'settings'
  | '__ui';

export type NavParams = Record<string, string | undefined>;

const VALID_PAGES: Set<string> = new Set([
  'home',
  'tasks',
  'connections',
  'folders',
  'policies',
  'activity',
  'plugins',
  'plugin',
  'settings',
  '__ui',
]);

const LEGACY_MAP: Record<string, { page: PageKey; params?: NavParams }> = {
  dashboard: { page: 'home' },
  tokens: { page: 'connections' },
  workspaces: { page: 'folders' },
  tools: { page: 'policies' },
  audit: { page: 'activity' },
  settings: { page: 'settings' },
  chat: { page: 'plugin', params: { id: 'chat-hub', section: 'direct', channel: 'magpie' } },
  sessions: { page: 'plugin', params: { id: 'sessions-usage' } },
};

export function normalizePageKey(raw?: string): PageKey {
  if (!raw) return 'home';
  if (VALID_PAGES.has(raw)) return raw as PageKey;
  if (LEGACY_MAP[raw]) return LEGACY_MAP[raw].page;
  return 'home';
}

export function normalizeNavTarget(
  raw?: string,
  extraParams?: NavParams
): { page: PageKey; params: NavParams } {
  if (!raw) return { page: 'home', params: extraParams || {} };
  if (VALID_PAGES.has(raw)) return { page: raw as PageKey, params: extraParams || {} };
  const leg = LEGACY_MAP[raw];
  if (leg) {
    return {
      page: leg.page,
      params: { ...(leg.params || {}), ...(extraParams || {}) },
    };
  }
  return { page: 'home', params: extraParams || {} };
}

export function parseHash(hashStr: string): { page: PageKey; params: NavParams } {
  const cleaned = hashStr.replace(/^#\/?/, '');
  if (!cleaned) return { page: 'home', params: {} };
  const [pathPart, queryPart] = cleaned.split('?');
  const params: NavParams = {};
  if (queryPart) {
    const sp = new URLSearchParams(queryPart);
    sp.forEach((v, k) => {
      if (v) params[k] = v;
    });
  }
  return normalizeNavTarget(pathPart, params);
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
      window.setTimeout(() => el.classList.remove('focus-highlight'), 2000);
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
  plugins: LoadedPlugin[];
  restartRequiredBind: string | null;
  refreshStatus: () => void;
  refreshPlugins: () => Promise<void>;
  setGlobalWriteMode: (mode: 'readonly' | 'readwrite') => Promise<void>;
  resumeAllAI: () => Promise<void>;
  requestPauseAllAI: () => void;
}

export const NavigationContext = createContext<NavigationContextValue>({
  page: 'home',
  params: {},
  navigate: () => {},
  status: null,
  plugins: [],
  restartRequiredBind: null,
  refreshStatus: () => {},
  refreshPlugins: async () => {},
  setGlobalWriteMode: async () => {},
  resumeAllAI: async () => {},
  requestPauseAllAI: () => {},
});

export function useNavigation(): NavigationContextValue {
  return useContext(NavigationContext);
}
