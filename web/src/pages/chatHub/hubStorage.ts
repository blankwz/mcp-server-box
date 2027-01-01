import type {
  PersistedDirectTransportKind,
  UnifiedDirectSession,
  UnifiedTurnMessage,
} from './hubTypes';

export const HUB_SESSIONS_STORAGE_KEY = 'mcp_box_hub_sessions_v2';
export const LEGACY_CHAT_SESSIONS_KEY = 'mcp_box_chat_sessions_v1';
export const LEGACY_GEMINI_THREADS_KEY = 'mcpbox.gemini_web.threads.v2';
export const MAX_HUB_SESSIONS = 80;
export const MAX_HUB_MSGS_PER_SESSION = 120;

export interface StorageLike {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
  removeItem?(key: string): void;
}

function resolveStorage(storage?: StorageLike): StorageLike | null {
  if (storage) return storage;
  if (typeof window !== 'undefined' && window.localStorage) {
    return window.localStorage;
  }
  return null;
}

/**
 * Normalizes ISO timestamps and legacy `HH:mm:ss` clock strings into strict ISO-8601 strings
 * so cross-channel sessions sort deterministically without string-compare corruption.
 */
export function normalizeLegacyTimestamp(
  raw: unknown,
  fallbackNowMs: number,
  offsetSeconds = 0
): string {
  if (typeof raw === 'string') {
    const trimmed = raw.trim();
    if (trimmed) {
      // Full ISO or date-containing string
      if (trimmed.includes('-') || trimmed.includes('T') || trimmed.includes('/')) {
        const parsed = Date.parse(trimmed);
        if (Number.isFinite(parsed)) {
          return new Date(parsed).toISOString();
        }
      }
      // Legacy `formatClock()` format: "HH:mm:ss" or "HH:mm"
      const clockMatch = trimmed.match(/^(\d{1,2}):(\d{2})(?::(\d{2}))?$/);
      if (clockMatch) {
        const h = Number(clockMatch[1]);
        const m = Number(clockMatch[2]);
        const s = clockMatch[3] ? Number(clockMatch[3]) : 0;
        if (h >= 0 && h <= 23 && m >= 0 && m <= 59 && s >= 0 && s <= 59) {
          const base = new Date(fallbackNowMs);
          base.setHours(h, m, s, 0);
          let ts = base.getTime() - offsetSeconds * 1000;
          if (ts > fallbackNowMs + 60_000) {
            ts -= 24 * 60 * 60 * 1000;
          }
          return new Date(ts).toISOString();
        }
      }
    }
  }
  return new Date(fallbackNowMs - offsetSeconds * 1000).toISOString();
}

function sanitizeMessage(
  raw: Record<string, unknown>,
  fallbackNowMs: number,
  idx: number
): UnifiedTurnMessage | null {
  if (!raw || typeof raw !== 'object') return null;
  const roleRaw = raw.role;
  const role: 'user' | 'assistant' | 'system' =
    roleRaw === 'user' || roleRaw === 'assistant' || roleRaw === 'system'
      ? roleRaw
      : 'assistant';
  const id =
    typeof raw.id === 'string' && raw.id.trim()
      ? raw.id
      : `m_${fallbackNowMs}_${idx}`;
  const content = typeof raw.content === 'string' ? raw.content : '';
  const createdAt = normalizeLegacyTimestamp(
    raw.createdAt ?? raw.time,
    fallbackNowMs,
    Math.max(0, 1000 - idx)
  );

  const msg: UnifiedTurnMessage = {
    id,
    role,
    content,
    createdAt,
    streaming: false,
  };

  if (typeof raw.reasoning === 'string') msg.reasoning = raw.reasoning;
  else if (raw.reasoning === null) msg.reasoning = null;
  if (typeof raw.model === 'string' && raw.model) msg.model = raw.model;
  if (raw.mode === 'ask' || raw.mode === 'agent') msg.mode = raw.mode;
  if (raw.mentions && typeof raw.mentions === 'object') {
    const m = raw.mentions as { files?: unknown; task_ids?: unknown };
    msg.mentions = {
      files: Array.isArray(m.files) ? m.files.filter((x): x is string => typeof x === 'string') : [],
      task_ids: Array.isArray(m.task_ids)
        ? m.task_ids.filter((x): x is string => typeof x === 'string')
        : [],
    };
  }
  if (Array.isArray(raw.executed_tools)) {
    msg.executed_tools = raw.executed_tools as UnifiedTurnMessage['executed_tools'];
  }
  if (raw.pending_mode_upgrade && typeof raw.pending_mode_upgrade === 'object') {
    msg.pending_mode_upgrade =
      raw.pending_mode_upgrade as UnifiedTurnMessage['pending_mode_upgrade'];
  }
  if (raw.pending_approval && typeof raw.pending_approval === 'object') {
    msg.pending_approval = raw.pending_approval as UnifiedTurnMessage['pending_approval'];
  }
  if (raw.usage && typeof raw.usage === 'object') {
    msg.usage = raw.usage as UnifiedTurnMessage['usage'];
  }
  if (typeof raw.finishReason === 'string' && raw.finishReason) {
    msg.finishReason = raw.finishReason;
  }
  if (typeof raw.latencyMs === 'number' && Number.isFinite(raw.latencyMs)) {
    msg.latencyMs = raw.latencyMs;
  }
  if (typeof raw.targetLabel === 'string' && raw.targetLabel) {
    msg.targetLabel = raw.targetLabel;
  }
  if (typeof raw.asyncTaskId === 'string' && raw.asyncTaskId) {
    msg.asyncTaskId = raw.asyncTaskId;
  }
  if (typeof raw.sourceTabKey === 'string' && raw.sourceTabKey) {
    msg.sourceTabKey = raw.sourceTabKey;
  }
  return msg;
}

function sanitizeSession(
  raw: Record<string, unknown>,
  defaultKind: PersistedDirectTransportKind,
  fallbackNowMs: number,
  index: number
): UnifiedDirectSession | null {
  if (!raw || typeof raw !== 'object') return null;
  if (typeof raw.id !== 'string' || !raw.id.trim()) return null;
  const transportKind: PersistedDirectTransportKind =
    raw.transportKind === 'gemini-sidecar'
      ? 'gemini-sidecar'
      : raw.transportKind === 'magpie'
        ? 'magpie'
        : defaultKind;

  const rawMsgs = Array.isArray(raw.messages) ? raw.messages : [];
  const messages: UnifiedTurnMessage[] = [];
  for (let i = 0; i < rawMsgs.length; i += 1) {
    const item = sanitizeMessage(rawMsgs[i] as Record<string, unknown>, fallbackNowMs, i);
    if (item) messages.push(item);
  }

  const session: UnifiedDirectSession = {
    id: raw.id.trim(),
    title: typeof raw.title === 'string' && raw.title.trim() ? raw.title.trim() : '新对话',
    transportKind,
    updatedAt: normalizeLegacyTimestamp(raw.updatedAt, fallbackNowMs, index),
    pinned: Boolean(raw.pinned),
    messages: messages.slice(-MAX_HUB_MSGS_PER_SESSION),
  };

  if (typeof raw.workspace === 'string') session.workspace = raw.workspace;
  if (raw.mode === 'ask' || raw.mode === 'agent') session.mode = raw.mode;
  if (typeof raw.model === 'string') session.model = raw.model;
  if (typeof raw.botId === 'string' && raw.botId) session.botId = raw.botId;
  if (typeof raw.presetId === 'string' && raw.presetId) session.presetId = raw.presetId;
  if (typeof raw.temperature === 'number' && Number.isFinite(raw.temperature)) {
    session.temperature = raw.temperature;
  }
  if (typeof raw.sessionKey === 'string') session.sessionKey = raw.sessionKey;
  if (typeof raw.threadId === 'string') session.threadId = raw.threadId;

  if (raw.bridgeMeta && typeof raw.bridgeMeta === 'object') {
    const bm = raw.bridgeMeta as Record<string, unknown>;
    session.bridgeMeta = {
      accountId: typeof bm.accountId === 'string' ? bm.accountId : undefined,
      thinking: typeof bm.thinking === 'string' ? bm.thinking : undefined,
      gemId: typeof bm.gemId === 'string' ? bm.gemId : undefined,
    };
  }

  return session;
}

export interface SaveHubSessionsResult {
  ok: boolean;
  trimmed: boolean;
  savedCount: number;
}

/**
 * Persists direct sessions to `mcp_box_hub_sessions_v2` with graceful `QuotaExceededError`
 * recovery: progressively trims oldest unpinned sessions so pinned conversations survive.
 */
export function saveHubSessions(
  list: UnifiedDirectSession[],
  storage?: StorageLike
): SaveHubSessionsResult {
  const store = resolveStorage(storage);
  if (!store) return { ok: false, trimmed: false, savedCount: 0 };

  const normalized = list
    .filter((s) => s.transportKind === 'magpie' || s.transportKind === 'gemini-sidecar')
    .slice(0, MAX_HUB_SESSIONS)
    .map((s) => ({
      ...s,
      messages: s.messages
        .slice(-MAX_HUB_MSGS_PER_SESSION)
        .map((m) => ({ ...m, streaming: false })),
    }));

  const tryWrite = (candidate: UnifiedDirectSession[]): boolean => {
    try {
      store.setItem(HUB_SESSIONS_STORAGE_KEY, JSON.stringify(candidate));
      return true;
    } catch {
      return false;
    }
  };

  if (tryWrite(normalized)) {
    return { ok: true, trimmed: false, savedCount: normalized.length };
  }

  // Progressively trim oldest unpinned sessions on quota overflow
  const pinned = normalized.filter((s) => s.pinned);
  const unpinned = normalized
    .filter((s) => !s.pinned)
    .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));

  let keepUnpinned = Math.floor(unpinned.length / 2);
  while (keepUnpinned >= 0) {
    const candidate = [...pinned, ...unpinned.slice(0, keepUnpinned)].sort((a, b) =>
      b.updatedAt.localeCompare(a.updatedAt)
    );
    if (tryWrite(candidate)) {
      return { ok: true, trimmed: true, savedCount: candidate.length };
    }
    if (keepUnpinned === 0) break;
    keepUnpinned = Math.floor(keepUnpinned / 2);
  }

  // Last resort: trim message payloads on pinned sessions too
  const compactPinned = pinned.map((s) => ({ ...s, messages: s.messages.slice(-20) }));
  if (tryWrite(compactPinned)) {
    return { ok: true, trimmed: true, savedCount: compactPinned.length };
  }

  return { ok: false, trimmed: true, savedCount: 0 };
}

/**
 * Loads `mcp_box_hub_sessions_v2` or performs an idempotent one-time migration from:
 *   1. `mcp_box_chat_sessions_v1` (tagged `magpie`)
 *   2. `mcpbox.gemini_web.threads.v2` (ONLY `mode === 'sidecar'`, filtering out legacy `extension` cache)
 * Legacy storage keys are intentionally preserved read-only for rollback safety.
 */
export function loadOrMigrateHubSessions(
  storage?: StorageLike,
  nowMs: number = Date.now()
): UnifiedDirectSession[] {
  const store = resolveStorage(storage);
  if (!store) return [];

  const existingRaw = store.getItem(HUB_SESSIONS_STORAGE_KEY);
  if (existingRaw !== null) {
    try {
      const parsed = JSON.parse(existingRaw);
      if (Array.isArray(parsed)) {
        const sanitized: UnifiedDirectSession[] = [];
        for (let i = 0; i < parsed.length; i += 1) {
          const item = sanitizeSession(
            parsed[i] as Record<string, unknown>,
            'magpie',
            nowMs,
            i
          );
          if (item) sanitized.push(item);
        }
        return sanitized
          .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt))
          .slice(0, MAX_HUB_SESSIONS);
      }
    } catch {
      // Fall through to legacy migration if v2 JSON is corrupted
    }
  }

  const byId = new Map<string, UnifiedDirectSession>();

  // 1. Migrate legacy AI Chat v1 sessions (priority on duplicate IDs)
  const v1Raw = store.getItem(LEGACY_CHAT_SESSIONS_KEY);
  if (v1Raw) {
    try {
      const parsed = JSON.parse(v1Raw);
      if (Array.isArray(parsed)) {
        for (let i = 0; i < parsed.length; i += 1) {
          const s = sanitizeSession(parsed[i] as Record<string, unknown>, 'magpie', nowMs, i);
          if (s && !byId.has(s.id)) {
            byId.set(s.id, s);
          }
        }
      }
    } catch {
      // ignore corrupted legacy v1 payload
    }
  }

  // 2. Migrate legacy Gemini Web Sidecar threads ONLY (ignore extension threads)
  const geminiRaw = store.getItem(LEGACY_GEMINI_THREADS_KEY);
  if (geminiRaw) {
    try {
      const parsed = JSON.parse(geminiRaw);
      if (Array.isArray(parsed)) {
        for (let i = 0; i < parsed.length; i += 1) {
          const entry = parsed[i] as Record<string, unknown>;
          if (!entry || entry.mode !== 'sidecar') continue;
          const s = sanitizeSession(entry, 'gemini-sidecar', nowMs, i);
          if (s && !byId.has(s.id)) {
            // Sidecar legacy threads do not carry Magpie ask/agent mode
            delete s.mode;
            byId.set(s.id, s);
          }
        }
      }
    } catch {
      // ignore corrupted legacy gemini threads payload
    }
  }

  const merged = Array.from(byId.values())
    .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt))
    .slice(0, MAX_HUB_SESSIONS);

  saveHubSessions(merged, store);
  return merged;
}
