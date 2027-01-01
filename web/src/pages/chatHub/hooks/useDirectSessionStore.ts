import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { message } from 'antd';
import { apiFetch } from '../../../api';
import {
  loadOrMigrateHubSessions,
  MAX_HUB_MSGS_PER_SESSION,
  MAX_HUB_SESSIONS,
  saveHubSessions,
} from '../hubStorage';
import type {
  ActiveStreamEntry,
  PersistedDirectTransportKind,
  UnifiedDirectSession,
  UnifiedTurnMessage,
} from '../hubTypes';

export interface CreateDirectSessionOptions {
  title?: string;
  workspace?: string;
  mode?: 'ask' | 'agent';
  model?: string;
  botId?: string;
  presetId?: string;
  temperature?: number;
  sessionKey?: string;
  threadId?: string;
  bridgeMeta?: UnifiedDirectSession['bridgeMeta'];
  messages?: UnifiedTurnMessage[];
}

export function useDirectSessionStore(defaultTransportKind: PersistedDirectTransportKind = 'magpie') {
  const initialLoadedRef = useRef<UnifiedDirectSession[] | null>(null);
  if (initialLoadedRef.current === null) {
    initialLoadedRef.current = loadOrMigrateHubSessions();
  }
  const [sessions, setSessions] = useState<UnifiedDirectSession[]>(
    () => initialLoadedRef.current || []
  );
  const [activeSessionId, setActiveSessionId] = useState<string>(
    () => initialLoadedRef.current?.[0]?.id || `chat_${Date.now()}`
  );
  const [syncingThreads, setSyncingThreads] = useState(false);

  // Per-session stream isolation: switching sessions never cancels or cross-writes active streams
  const activeStreamsRef = useRef<Map<string, ActiveStreamEntry>>(new Map());
  const [streamingBySession, setStreamingBySession] = useState<Record<string, boolean>>({});
  const [streamingToolBySession, setStreamingToolBySession] = useState<
    Record<string, string | null>
  >({});
  const quotaWarnedRef = useRef(false);
  const latestSessionsRef = useRef(sessions);
  latestSessionsRef.current = sessions;

  // Debounced persistence to localStorage v2 (avoids 60Hz JSON.stringify thrashing during SSE streaming)
  const flushSave = useCallback((list: UnifiedDirectSession[]) => {
    const res = saveHubSessions(list);
    if (res.trimmed && !quotaWarnedRef.current) {
      quotaWarnedRef.current = true;
      message.warning('本地存储空间接近上限，已自动裁剪最旧的非置顶会话以保留最新对话');
    }
  }, []);

  useEffect(() => {
    const timer = window.setTimeout(() => {
      flushSave(sessions);
    }, 300);
    return () => window.clearTimeout(timer);
  }, [sessions, flushSave]);

  // Flush latest sessions immediately on pagehide/unmount and abort all active streams
  useEffect(() => {
    const streamsMap = activeStreamsRef.current;
    const onPageHide = () => flushSave(latestSessionsRef.current);
    window.addEventListener('pagehide', onPageHide);
    return () => {
      window.removeEventListener('pagehide', onPageHide);
      flushSave(latestSessionsRef.current);
      for (const entry of streamsMap.values()) {
        entry.controller.abort();
      }
      streamsMap.clear();
    };
  }, [flushSave]);

  const activeSession = useMemo(
    () => sessions.find((s) => s.id === activeSessionId) || null,
    [sessions, activeSessionId]
  );

  const ensureSession = useCallback(
    (
      sessionId: string,
      transportKind: PersistedDirectTransportKind,
      defaults?: CreateDirectSessionOptions
    ) => {
      setSessions((prev) => {
        if (prev.some((s) => s.id === sessionId)) return prev;
        const fresh: UnifiedDirectSession = {
          id: sessionId,
          title: defaults?.title || '新对话',
          transportKind,
          updatedAt: new Date().toISOString(),
          workspace: defaults?.workspace,
          mode: transportKind === 'magpie' ? defaults?.mode || 'agent' : undefined,
          model: defaults?.model,
          botId: defaults?.botId,
          presetId: defaults?.presetId || 'general',
          temperature: typeof defaults?.temperature === 'number' ? defaults.temperature : 0.4,
          sessionKey: defaults?.sessionKey || '',
          threadId: defaults?.threadId || '',
          bridgeMeta: defaults?.bridgeMeta,
          messages: defaults?.messages || [],
        };
        return [fresh, ...prev].slice(0, MAX_HUB_SESSIONS);
      });
    },
    []
  );

  const createSession = useCallback(
    (
      transportKind: PersistedDirectTransportKind = defaultTransportKind,
      opts?: CreateDirectSessionOptions
    ): string => {
      const id =
        transportKind === 'gemini-sidecar'
          ? `sc_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`
          : `chat_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`;
      if (opts && (opts.messages?.length || opts.botId || opts.title)) {
        const fresh: UnifiedDirectSession = {
          id,
          title: opts.title || '新对话',
          transportKind,
          updatedAt: new Date().toISOString(),
          workspace: opts.workspace,
          mode: transportKind === 'magpie' ? opts.mode || 'agent' : undefined,
          model: opts.model,
          botId: opts.botId,
          presetId: opts.presetId || 'general',
          temperature: typeof opts.temperature === 'number' ? opts.temperature : 0.4,
          sessionKey: opts.sessionKey || '',
          threadId: opts.threadId || '',
          bridgeMeta: opts.bridgeMeta,
          messages: opts.messages || [],
        };
        setSessions((prev) => [fresh, ...prev].slice(0, MAX_HUB_SESSIONS));
      }
      setActiveSessionId(id);
      return id;
    },
    [defaultTransportKind]
  );

  const selectSession = useCallback((sessionId: string) => {
    setActiveSessionId(sessionId);
  }, []);

  const updateSession = useCallback(
    (sessionId: string, updater: (session: UnifiedDirectSession) => UnifiedDirectSession) => {
      setSessions((prev) =>
        prev.map((s) => (s.id === sessionId ? updater(s) : s))
      );
    },
    []
  );

  const appendMessage = useCallback(
    (
      sessionId: string,
      msg: UnifiedTurnMessage,
      fallbackKind: PersistedDirectTransportKind,
      defaults?: CreateDirectSessionOptions
    ) => {
      const nowIso = new Date().toISOString();
      setSessions((prev) => {
        const idx = prev.findIndex((s) => s.id === sessionId);
        if (idx === -1) {
          const autoTitle =
            msg.role === 'user'
              ? msg.content.replace(/\s+/g, ' ').trim().slice(0, 28) || '新对话'
              : defaults?.title || '新对话';
          const created: UnifiedDirectSession = {
            id: sessionId,
            title: defaults?.title || autoTitle,
            transportKind: fallbackKind,
            updatedAt: nowIso,
            workspace: defaults?.workspace,
            mode: fallbackKind === 'magpie' ? defaults?.mode || 'agent' : undefined,
            model: defaults?.model,
            botId: defaults?.botId,
            presetId: defaults?.presetId || 'general',
            temperature: typeof defaults?.temperature === 'number' ? defaults.temperature : 0.4,
            sessionKey: defaults?.sessionKey || '',
            threadId: defaults?.threadId || '',
            bridgeMeta: defaults?.bridgeMeta,
            messages: [msg],
          };
          return [created, ...prev].slice(0, MAX_HUB_SESSIONS);
        }
        const existing = prev[idx];
        const nextTitle =
          (existing.title === '新对话' || existing.title === '新会话' || existing.title === '默认会话') &&
          msg.role === 'user'
            ? msg.content.replace(/\s+/g, ' ').trim().slice(0, 28) || existing.title
            : existing.title;
        const updated: UnifiedDirectSession = {
          ...existing,
          title: nextTitle,
          updatedAt: nowIso,
          messages: [...existing.messages, msg].slice(-MAX_HUB_MSGS_PER_SESSION),
        };
        const others = prev.filter((s) => s.id !== sessionId);
        return [updated, ...others].slice(0, MAX_HUB_SESSIONS);
      });
    },
    []
  );

  const updateMessage = useCallback(
    (
      sessionId: string,
      msgId: string,
      updater: (msg: UnifiedTurnMessage) => UnifiedTurnMessage,
      touchTimestamp = false
    ) => {
      setSessions((prev) =>
        prev.map((s) => {
          if (s.id !== sessionId) return s;
          return {
            ...s,
            updatedAt: touchTimestamp ? new Date().toISOString() : s.updatedAt,
            messages: s.messages.map((m) => (m.id === msgId ? updater(m) : m)),
          };
        })
      );
    },
    []
  );

  const removeMessage = useCallback((sessionId: string, msgId: string) => {
    setSessions((prev) =>
      prev.map((s) =>
        s.id === sessionId ? { ...s, messages: s.messages.filter((m) => m.id !== msgId) } : s
      )
    );
  }, []);

  const replaceMessages = useCallback(
    (sessionId: string, updater: (prev: UnifiedTurnMessage[]) => UnifiedTurnMessage[]) => {
      setSessions((prev) =>
        prev.map((s) =>
          s.id === sessionId
            ? {
                ...s,
                updatedAt: new Date().toISOString(),
                messages: updater(s.messages).slice(-MAX_HUB_MSGS_PER_SESSION),
              }
            : s
        )
      );
    },
    []
  );

  const deleteSession = useCallback(
    (sessionId: string) => {
      const running = activeStreamsRef.current.get(sessionId);
      if (running) {
        running.controller.abort();
        activeStreamsRef.current.delete(sessionId);
        setStreamingBySession((prev) => {
          const next = { ...prev };
          delete next[sessionId];
          return next;
        });
      }
      const target = sessions.find((s) => s.id === sessionId);
      if (target?.transportKind === 'magpie' && target.threadId) {
        void apiFetch(`/api/admin/chat/threads/${encodeURIComponent(target.threadId)}`, {
          method: 'DELETE',
        }).catch(() => {});
      }
      setSessions((prev) => prev.filter((s) => s.id !== sessionId));
      if (sessionId === activeSessionId) {
        const nextId = `chat_${Date.now()}`;
        setActiveSessionId(nextId);
      }
      message.success('已删除对话记录');
    },
    [sessions, activeSessionId]
  );

  const renameSession = useCallback(
    (sessionId: string, title: string) => {
      const target = sessions.find((s) => s.id === sessionId);
      if (target?.transportKind === 'magpie' && target.threadId) {
        void apiFetch(`/api/admin/chat/threads/${encodeURIComponent(target.threadId)}`, {
          method: 'PUT',
          body: JSON.stringify({ title }),
        }).catch(() => {});
      }
      setSessions((prev) => prev.map((s) => (s.id === sessionId ? { ...s, title } : s)));
      message.success('已更新对话标题');
    },
    [sessions]
  );

  const togglePinSession = useCallback((sessionId: string) => {
    setSessions((prev) =>
      prev.map((s) => (s.id === sessionId ? { ...s, pinned: !s.pinned } : s))
    );
  }, []);

  const registerStream = useCallback((entry: ActiveStreamEntry) => {
    activeStreamsRef.current.set(entry.sessionId, entry);
    setStreamingBySession((prev) => ({ ...prev, [entry.sessionId]: true }));
    setStreamingToolBySession((prev) => ({ ...prev, [entry.sessionId]: null }));
  }, []);

  const setStreamToolName = useCallback((sessionId: string, toolName: string | null) => {
    const cur = activeStreamsRef.current.get(sessionId);
    if (cur) cur.streamingToolName = toolName;
    setStreamingToolBySession((prev) => ({ ...prev, [sessionId]: toolName }));
  }, []);

  const clearStream = useCallback((sessionId: string, controller?: AbortController) => {
    const cur = activeStreamsRef.current.get(sessionId);
    if (controller && cur && cur.controller !== controller) {
      return;
    }
    activeStreamsRef.current.delete(sessionId);
    setStreamingBySession((prev) => {
      if (!prev[sessionId]) return prev;
      const next = { ...prev };
      delete next[sessionId];
      return next;
    });
    setStreamingToolBySession((prev) => {
      if (prev[sessionId] == null) return prev;
      const next = { ...prev };
      delete next[sessionId];
      return next;
    });
  }, []);

  const abortSessionStream = useCallback(
    (sessionId: string) => {
      const cur = activeStreamsRef.current.get(sessionId);
      if (cur) {
        cur.controller.abort();
        clearStream(sessionId, cur.controller);
      }
    },
    [clearStream]
  );

  const syncServerThreads = useCallback(async (showToast = false) => {
    setSyncingThreads(true);
    try {
      const res = await apiFetch<{
        threads: {
          id: string;
          thread_id: string;
          session_key: string;
          title: string;
          workspace: string;
          mode: 'ask' | 'agent';
          model: string;
          updated_at: string;
          messages: UnifiedTurnMessage[];
        }[];
      }>('/api/admin/chat/threads');
      const serverThreads = res.threads || [];
      if (serverThreads.length > 0) {
        setSessions((prev) => {
          const byThread = new Map<string, UnifiedDirectSession>();
          for (const s of prev) {
            if (s.transportKind === 'magpie' && s.threadId) {
              byThread.set(s.threadId, s);
            }
          }
          const merged = [...prev];
          for (const st of serverThreads) {
            const existing = byThread.get(st.thread_id);
            if (!existing) {
              merged.push({
                id: st.id,
                title: st.title,
                transportKind: 'magpie',
                workspace: st.workspace,
                mode: st.mode === 'agent' ? 'agent' : 'ask',
                model: st.model,
                sessionKey: st.session_key,
                threadId: st.thread_id,
                updatedAt: st.updated_at,
                messages: (st.messages || []).map((m) => ({
                  ...m,
                  createdAt: m.createdAt || st.updated_at,
                })),
              });
            } else if (
              st.updated_at > existing.updatedAt &&
              (st.messages?.length || 0) >= existing.messages.length
            ) {
              const idx = merged.findIndex((s) => s.id === existing.id);
              if (idx !== -1) {
                merged[idx] = {
                  ...existing,
                  title: st.title || existing.title,
                  updatedAt: st.updated_at,
                  messages:
                    st.messages && st.messages.length > existing.messages.length
                      ? st.messages.map((m) => ({ ...m, createdAt: m.createdAt || st.updated_at }))
                      : existing.messages,
                };
              }
            }
          }
          merged.sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
          return merged.slice(0, MAX_HUB_SESSIONS);
        });
      }
      if (showToast) {
        message.success(`已同步本机 SQLite 历史对话（${serverThreads.length} 条）`);
      }
    } catch (e: unknown) {
      if (showToast) {
        message.error(`同步服务端历史失败：${e instanceof Error ? e.message : '未知错误'}`);
      }
    } finally {
      setSyncingThreads(false);
    }
  }, []);

  return {
    sessions,
    activeSessionId,
    activeSession,
    streamingBySession,
    streamingToolBySession,
    syncingThreads,
    ensureSession,
    createSession,
    selectSession,
    updateSession,
    appendMessage,
    updateMessage,
    removeMessage,
    replaceMessages,
    deleteSession,
    renameSession,
    togglePinSession,
    registerStream,
    setStreamToolName,
    clearStream,
    abortSessionStream,
    syncServerThreads,
  };
}
