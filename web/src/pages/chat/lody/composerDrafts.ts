/**
 * Inspired by:
 * - lobehub/lobe-chat: src/features/ChatInput/draftStorage.ts & inputHistoryStorage.ts
 * - RooCodeInc/Roo-Code: webview-ui/src/components/chat/hooks/usePromptHistory.ts
 * - open-webui/open-webui: ctrlEnterToSend preference
 */

const DRAFTS_STORAGE_KEY = 'mcp_box_chat_drafts_v1';
const HISTORY_STORAGE_PREFIX = 'mcp_box_chat_input_history_v1';
const SEND_KEY_PREF_STORAGE_KEY = 'mcp_box_chat_ctrl_enter_send_v1';

const MAX_DRAFTS = 50;
const MAX_HISTORY_ITEMS = 50;

interface DraftEntry {
  text: string;
  updatedAt: number;
}

type DraftMap = Record<string, DraftEntry>;

function readDraftMap(): DraftMap {
  if (typeof window === 'undefined') return {};
  try {
    const raw = window.localStorage.getItem(DRAFTS_STORAGE_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object') return {};
    return parsed as DraftMap;
  } catch {
    return {};
  }
}

function writeDraftMap(map: DraftMap) {
  if (typeof window === 'undefined') return;
  try {
    const entries = Object.entries(map)
      .sort((a, b) => (b[1]?.updatedAt || 0) - (a[1]?.updatedAt || 0))
      .slice(0, MAX_DRAFTS);
    window.localStorage.setItem(DRAFTS_STORAGE_KEY, JSON.stringify(Object.fromEntries(entries)));
  } catch {
    // ignore quota errors
  }
}

export function loadChatDraft(chatId: string): string {
  if (!chatId) return '';
  return readDraftMap()[chatId]?.text || '';
}

export function saveChatDraft(chatId: string, text: string) {
  if (!chatId) return;
  const map = readDraftMap();
  if (!text.trim()) {
    if (chatId in map) {
      delete map[chatId];
      writeDraftMap(map);
    }
    return;
  }
  map[chatId] = { text, updatedAt: Date.now() };
  writeDraftMap(map);
}

export function clearChatDraft(chatId: string) {
  if (!chatId) return;
  const map = readDraftMap();
  if (chatId in map) {
    delete map[chatId];
    writeDraftMap(map);
  }
}

function getHistoryKey(scope: { workspace?: string; botId?: string }): string {
  const ws = encodeURIComponent(scope.workspace || 'global');
  const bot = encodeURIComponent(scope.botId || 'default');
  return `${HISTORY_STORAGE_PREFIX}:${ws}:${bot}`;
}

export function loadInputHistory(scope: { workspace?: string; botId?: string }): string[] {
  if (typeof window === 'undefined') return [];
  try {
    const raw = window.localStorage.getItem(getHistoryKey(scope));
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed)
      ? parsed.filter((x): x is string => typeof x === 'string' && x.trim().length > 0)
      : [];
  } catch {
    return [];
  }
}

export function pushInputHistory(
  scope: { workspace?: string; botId?: string },
  prompt: string
): string[] {
  const trimmed = prompt.trim();
  if (!trimmed) return loadInputHistory(scope);
  const existing = loadInputHistory(scope).filter((item) => item.trim() !== trimmed);
  const next = [trimmed, ...existing].slice(0, MAX_HISTORY_ITEMS);
  if (typeof window !== 'undefined') {
    try {
      window.localStorage.setItem(getHistoryKey(scope), JSON.stringify(next));
    } catch {
      // ignore quota errors
    }
  }
  return next;
}

export function loadCtrlEnterToSend(): boolean {
  if (typeof window === 'undefined') return false;
  try {
    return window.localStorage.getItem(SEND_KEY_PREF_STORAGE_KEY) === '1';
  } catch {
    return false;
  }
}

export function saveCtrlEnterToSend(enabled: boolean) {
  if (typeof window === 'undefined') return;
  try {
    window.localStorage.setItem(SEND_KEY_PREF_STORAGE_KEY, enabled ? '1' : '0');
  } catch {
    // ignore quota errors
  }
}
