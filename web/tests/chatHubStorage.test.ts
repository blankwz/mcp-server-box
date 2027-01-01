import test from 'node:test';
import assert from 'node:assert/strict';
import {
  HUB_SESSIONS_STORAGE_KEY,
  LEGACY_CHAT_SESSIONS_KEY,
  LEGACY_GEMINI_THREADS_KEY,
  loadOrMigrateHubSessions,
  normalizeLegacyTimestamp,
  saveHubSessions,
  type StorageLike,
} from '../src/pages/chatHub/hubStorage.ts';

function createMemoryStorage(initial: Record<string, string> = {}, maxChars?: number): StorageLike & {
  dump: () => Record<string, string>;
} {
  const map = new Map<string, string>(Object.entries(initial));
  return {
    getItem(key: string) {
      return map.has(key) ? map.get(key)! : null;
    },
    setItem(key: string, value: string) {
      if (typeof maxChars === 'number' && value.length > maxChars) {
        const err = new Error('QuotaExceededError');
        err.name = 'QuotaExceededError';
        throw err;
      }
      map.set(key, value);
    },
    removeItem(key: string) {
      map.delete(key);
    },
    dump() {
      return Object.fromEntries(map.entries());
    },
  };
}

test('normalizeLegacyTimestamp converts HH:mm:ss and ISO strings into valid sortable ISO-8601', () => {
  const nowMs = Date.parse('2026-12-31T12:00:00.000Z');
  const iso = normalizeLegacyTimestamp('2026-12-30T08:15:00Z', nowMs, 0);
  assert.equal(iso, '2026-12-30T08:15:00.000Z');

  const clock1 = normalizeLegacyTimestamp('10:30:00', nowMs, 0);
  const clock2 = normalizeLegacyTimestamp('10:30:00', nowMs, 1);
  assert.ok(clock1.includes('T') && clock1.endsWith('Z'));
  assert.ok(Number.isFinite(Date.parse(clock1)));
  assert.ok(clock1 > clock2, 'offset preserves relative ordering for identical HH:mm:ss');
});

test('loadOrMigrateHubSessions migrates v1 + sidecar threads, drops extension cache, deduplicates, and preserves legacy keys', () => {
  const nowMs = Date.parse('2026-12-31T10:00:00.000Z');
  const v1 = [
    {
      id: 'chat_1',
      title: 'Magpie 会话',
      workspace: 'demo-app',
      mode: 'agent',
      model: 'gemini-2.5-pro',
      pinned: true,
      sessionKey: 'sk_1',
      threadId: 'th_1',
      updatedAt: '2026-12-31T09:00:00.000Z',
      messages: [
        { id: 'u1', role: 'user', content: 'hello', createdAt: '2026-12-31T08:59:00.000Z' },
      ],
    },
    {
      id: 'dup_id',
      title: 'Magpie Wins',
      workspace: 'demo-app',
      mode: 'ask',
      model: 'gpt-4o',
      sessionKey: '',
      threadId: '',
      updatedAt: '2026-12-31T07:00:00.000Z',
      messages: [],
    },
  ];
  const legacyThreads = [
    {
      id: 'th_ext_drop',
      mode: 'extension',
      title: 'Extension Cache Should Drop',
      updatedAt: '09:59:00',
      messages: [{ id: 'e1', role: 'user', content: 'drop me', time: '09:59:00' }],
    },
    {
      id: 'th_sidecar_1',
      mode: 'sidecar',
      title: 'Sidecar 线程',
      updatedAt: '08:30:00',
      messages: [
        {
          id: 's1',
          role: 'assistant',
          content: 'from sidecar',
          streaming: true,
          latencyMs: 1234,
          time: '08:30:00',
        },
      ],
    },
    {
      id: 'dup_id',
      mode: 'sidecar',
      title: 'Sidecar Should Lose On Duplicate ID',
      updatedAt: '09:50:00',
      messages: [],
    },
  ];

  const storage = createMemoryStorage({
    [LEGACY_CHAT_SESSIONS_KEY]: JSON.stringify(v1),
    [LEGACY_GEMINI_THREADS_KEY]: JSON.stringify(legacyThreads),
  });

  const migrated = loadOrMigrateHubSessions(storage, nowMs);
  assert.equal(migrated.length, 3);
  assert.equal(migrated.some((s) => s.id === 'th_ext_drop'), false);

  const dup = migrated.find((s) => s.id === 'dup_id');
  assert.equal(dup?.transportKind, 'magpie');
  assert.equal(dup?.title, 'Magpie Wins');

  const sidecar = migrated.find((s) => s.id === 'th_sidecar_1');
  assert.equal(sidecar?.transportKind, 'gemini-sidecar');
  assert.equal(sidecar?.messages[0].streaming, false);
  assert.equal(sidecar?.messages[0].latencyMs, 1234);
  assert.ok(sidecar?.updatedAt.includes('T'));

  // Legacy keys must remain intact for rollback safety
  assert.ok(storage.getItem(LEGACY_CHAT_SESSIONS_KEY));
  assert.ok(storage.getItem(LEGACY_GEMINI_THREADS_KEY));
  assert.ok(storage.getItem(HUB_SESSIONS_STORAGE_KEY));

  // Idempotent second load must NOT re-import deleted sessions from legacy keys
  const afterDelete = migrated.filter((s) => s.id !== 'th_sidecar_1');
  saveHubSessions(afterDelete, storage);
  const reloaded = loadOrMigrateHubSessions(storage, nowMs);
  assert.equal(reloaded.length, 2);
  assert.equal(reloaded.some((s) => s.id === 'th_sidecar_1'), false);
});

test('saveHubSessions trims oldest unpinned sessions on QuotaExceededError while keeping pinned ones', () => {
  const sessions = [
    {
      id: 'pinned_1',
      title: 'Pinned Important',
      transportKind: 'magpie' as const,
      updatedAt: '2026-12-01T00:00:00.000Z',
      pinned: true,
      messages: [],
    },
    ...Array.from({ length: 12 }, (_, idx) => ({
      id: `unpinned_${idx}`,
      title: `Unpinned Session ${idx}`,
      transportKind: 'magpie' as const,
      updatedAt: `2026-12-${String(10 + idx).padStart(2, '0')}T00:00:00.000Z`,
      pinned: false,
      messages: [{ id: `m_${idx}`, role: 'user' as const, content: 'x'.repeat(120), createdAt: '2026-12-10T00:00:00.000Z' }],
    })),
  ];

  // Tight quota that cannot fit all 13 sessions, but can fit pinned + a few newest unpinned
  const storage = createMemoryStorage({}, 1200);
  const res = saveHubSessions(sessions, storage);
  assert.equal(res.ok, true);
  assert.equal(res.trimmed, true);
  assert.ok(res.savedCount < sessions.length);

  const loaded = loadOrMigrateHubSessions(storage);
  assert.equal(loaded.some((s) => s.id === 'pinned_1'), true);
});

test('saveHubSessions and loadOrMigrateHubSessions preserve bridgeMeta, botId, and system messages', () => {
  const storage = createMemoryStorage();
  const sample = [
    {
      id: 'sc_meta_1',
      title: 'Sidecar Thinking Session',
      transportKind: 'gemini-sidecar' as const,
      updatedAt: '2026-12-31T11:00:00.000Z',
      model: 'gemini-2.5-pro',
      bridgeMeta: { accountId: 'acc_1', thinking: 'high', gemId: 'gem_x' },
      messages: [
        { id: 'u1', role: 'user' as const, content: 'hi', createdAt: '2026-12-31T10:59:00.000Z' },
        { id: 'sys1', role: 'system' as const, content: '已手动中止', createdAt: '2026-12-31T10:59:30.000Z' },
      ],
    },
    {
      id: 'mg_bot_1',
      title: 'Bot Sync Try Chat',
      transportKind: 'magpie' as const,
      updatedAt: '2026-12-31T11:05:00.000Z',
      workspace: 'demo-app',
      mode: 'agent' as const,
      botId: 'BOT-DEMO-1',
      messages: [],
    },
  ];
  const res = saveHubSessions(sample, storage);
  assert.equal(res.ok, true);
  assert.equal(res.trimmed, false);

  const loaded = loadOrMigrateHubSessions(storage);
  assert.equal(loaded.length, 2);
  assert.equal(loaded[0].id, 'mg_bot_1');
  assert.equal(loaded[0].botId, 'BOT-DEMO-1');
  assert.equal(loaded[1].bridgeMeta?.accountId, 'acc_1');
  assert.equal(loaded[1].bridgeMeta?.thinking, 'high');
  assert.equal(loaded[1].messages[1].role, 'system');
});
