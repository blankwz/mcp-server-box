import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  ASYNC_MODE_KEY,
  AUTO_MCP_ENABLED_KEY,
  AUTO_MCP_NAME_KEY,
  formatClock,
  loadStoredThreads,
  makeThread,
  MAX_MSGS_PER_THREAD,
  saveStoredThreads,
  type ChatMessageItem,
  type ChatThread,
} from './geminiWebUtils';

export function useGeminiWebLocalState() {
  const [autoMcpEnabled, setAutoMcpEnabled] = useState<boolean>(() => {
    try {
      const saved = localStorage.getItem(AUTO_MCP_ENABLED_KEY);
      return saved === null ? true : saved === 'true';
    } catch {
      return true;
    }
  });
  const [autoMcpName, setAutoMcpName] = useState<string>(() => {
    try {
      return localStorage.getItem(AUTO_MCP_NAME_KEY) || 'McpHome';
    } catch {
      return 'McpHome';
    }
  });
  const [asyncQueueMode, setAsyncQueueMode] = useState<boolean>(() => {
    try {
      return localStorage.getItem(ASYNC_MODE_KEY) === 'true';
    } catch {
      return false;
    }
  });
  const [threads, setThreads] = useState<ChatThread[]>(() => {
    const stored = loadStoredThreads();
    return stored.length > 0 ? stored : [makeThread('sidecar', '默认会话')];
  });
  const [activeThreadId, setActiveThreadId] = useState<string>(() => {
    const stored = loadStoredThreads();
    return stored[0]?.id || '';
  });

  useEffect(() => {
    try {
      localStorage.setItem(AUTO_MCP_ENABLED_KEY, String(autoMcpEnabled));
    } catch {
      // ignore
    }
  }, [autoMcpEnabled]);

  useEffect(() => {
    try {
      localStorage.setItem(AUTO_MCP_NAME_KEY, autoMcpName);
    } catch {
      // ignore
    }
  }, [autoMcpName]);

  useEffect(() => {
    try {
      localStorage.setItem(ASYNC_MODE_KEY, String(asyncQueueMode));
    } catch {
      // ignore
    }
  }, [asyncQueueMode]);

  useEffect(() => {
    saveStoredThreads(threads);
  }, [threads]);

  const modeThreads = useMemo(() => threads.filter((t) => t.mode === 'sidecar'), [threads]);

  useEffect(() => {
    if (modeThreads.length === 0) {
      const fresh = makeThread('sidecar', '新会话');
      setThreads((prev) => [fresh, ...prev]);
      setActiveThreadId(fresh.id);
    } else if (!modeThreads.some((t) => t.id === activeThreadId)) {
      setActiveThreadId(modeThreads[0].id);
    }
  }, [modeThreads, activeThreadId]);

  const activeThread = useMemo(
    () => modeThreads.find((t) => t.id === activeThreadId) || modeThreads[0] || null,
    [modeThreads, activeThreadId]
  );

  const updateThreadMessages = useCallback(
    (
      threadId: string,
      updater: (prev: ChatMessageItem[]) => ChatMessageItem[],
      nextTitle?: string
    ) => {
      setThreads((prev) =>
        prev.map((t) => {
          if (t.id !== threadId) return t;
          const updatedMsgs = updater(t.messages).slice(-MAX_MSGS_PER_THREAD);
          const autoTitle =
            nextTitle && (t.title === '新会话' || t.title === '默认会话')
              ? nextTitle.slice(0, 20)
              : t.title;
          return {
            ...t,
            title: autoTitle,
            updatedAt: formatClock(),
            messages: updatedMsgs,
          };
        })
      );
    },
    []
  );

  const handleDeleteThread = useCallback((threadId: string) => {
    setThreads((prev) => prev.filter((t) => t.id !== threadId));
  }, []);

  return {
    autoMcpEnabled,
    setAutoMcpEnabled,
    autoMcpName,
    setAutoMcpName,
    asyncQueueMode,
    setAsyncQueueMode,
    threads,
    setThreads,
    activeThreadId,
    setActiveThreadId,
    modeThreads,
    activeThread,
    updateThreadMessages,
    handleDeleteThread,
  };
}
