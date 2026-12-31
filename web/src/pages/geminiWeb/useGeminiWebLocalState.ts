import { useCallback, useEffect, useMemo, useState } from 'react';
import { message } from 'antd';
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
import type { ExtChatAttachment } from './useGeminiWebChatTransport';

const AUTO_PULL_ASYNC_KEY = 'mcpbox_gemini_web_auto_pull_async';
const MAX_ATTACHMENTS = 4;
const MAX_ATTACHMENT_BYTES = 5 * 1024 * 1024;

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
  const [autoPullAsync, setAutoPullAsync] = useState<boolean>(() => {
    try {
      const saved = localStorage.getItem(AUTO_PULL_ASYNC_KEY);
      return saved === null ? true : saved === 'true';
    } catch {
      return true;
    }
  });
  const [attachments, setAttachments] = useState<ExtChatAttachment[]>([]);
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
    try {
      localStorage.setItem(AUTO_PULL_ASYNC_KEY, String(autoPullAsync));
    } catch {
      // ignore
    }
  }, [autoPullAsync]);

  const handleAddAttachments = useCallback((filesLike: FileList | File[]) => {
    const incoming = Array.from(filesLike || []);
    if (incoming.length === 0) return;
    for (const file of incoming) {
      if (file.size > MAX_ATTACHMENT_BYTES) {
        message.warning(`附件「${file.name}」超过 5MB 限制，已跳过`);
        continue;
      }
      const reader = new FileReader();
      reader.onload = () => {
        const result = typeof reader.result === 'string' ? reader.result : '';
        const base64 = result.includes(',') ? result.split(',')[1] : result;
        if (!base64) return;
        setAttachments((prev) => {
          if (prev.length >= MAX_ATTACHMENTS) {
            message.warning(`单次最多附带 ${MAX_ATTACHMENTS} 个附件`);
            return prev;
          }
          return [
            ...prev,
            {
              name: file.name || `paste_${Date.now()}.png`,
              mime_type: file.type || 'application/octet-stream',
              data_base64: base64,
            },
          ];
        });
      };
      reader.readAsDataURL(file);
    }
  }, []);

  const handleRemoveAttachment = useCallback((index: number) => {
    setAttachments((prev) => prev.filter((_, i) => i !== index));
  }, []);

  const clearAttachments = useCallback(() => {
    setAttachments([]);
  }, []);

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
    autoPullAsync,
    setAutoPullAsync,
    attachments,
    handleAddAttachments,
    handleRemoveAttachment,
    clearAttachments,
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
