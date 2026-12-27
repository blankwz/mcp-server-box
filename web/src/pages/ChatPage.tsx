import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { XProvider } from '@ant-design/x';
import {
  Alert,
  Button,
  Dropdown,
  Popconfirm,
  Popover,
  Segmented,
  Select,
  Slider,
  Space,
  Tag,
  Tooltip,
  message,
} from 'antd';
import {
  AppstoreOutlined,
  CloudSyncOutlined,
  ControlOutlined,
  CopyOutlined,
  DeleteOutlined,
  DownloadOutlined,
  EditOutlined,
  FolderOutlined,
  HistoryOutlined,
  PlusOutlined,
  ReloadOutlined,
  SettingOutlined,
  SplitCellsOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import { WorkspaceItem, apiFetch, getAdminToken } from '../api';
import { PageHeader } from '../components/ui';
import { useNavigation } from '../utils/navigation';
import { useResponsive } from '../utils/responsive';
import { ProjectTaskSummary, ProjectTasksResp } from './workspaces/ProjectTasksTab';
import { WorkspaceFileTree } from './chat/WorkspaceFileTree';
import { ChatOverlays } from './chat/ChatOverlays';
import { ChatToolsPanel } from './chat/ChatToolsPanel';
import { ChatSidebar } from './chat/ChatSidebar';
import { ChatMessageList } from './chat/ChatMessageList';
import { ChatComposer } from './chat/ChatComposer';
import { ChatCompareView, type CompareModelRun } from './chat/ChatCompareView';
import {
  ASSISTANT_PRESETS,
  exportSessionMarkdown,
  fmtTokens,
  loadStoredSessions,
  MAX_STORED_SESSIONS,
  saveStoredSessions,
  triggerTextDownload,
  type ChatProvidersResp,
  type ChatTurnMessage,
  type CliProviderItem,
  type MagpieModelItem,
  type PendingApproval,
  type StoredChatSession,
} from './chat/chatTypes';
import styles from './chat/chatWorkspace.module.css';

export function ChatPage() {
  const { navigate } = useNavigation();
  const { isMobile } = useResponsive();

  const [sessions, setSessions] = useState<StoredChatSession[]>(() => loadStoredSessions());
  const initialSession = useMemo(() => loadStoredSessions()[0] || null, []);

  const [activeChatId, setActiveChatId] = useState<string>(
    () => initialSession?.id || `chat_${Date.now()}`
  );
  const [historySearch, setHistorySearch] = useState('');
  const [historyDrawerOpen, setHistoryDrawerOpen] = useState(false);
  const [leftTab, setLeftTab] = useState<'files' | 'history'>('history');
  const [showRightPanel, setShowRightPanel] = useState(true);
  const [rightDrawerOpen, setRightDrawerOpen] = useState(false);
  const [streamingToolName, setStreamingToolName] = useState<string | null>(null);

  const [mode, setMode] = useState<'ask' | 'agent'>(initialSession?.mode || 'agent');
  const [compareMode, setCompareMode] = useState(false);
  const [compareModels, setCompareModels] = useState<string[]>([]);
  const [comparePrompt, setComparePrompt] = useState('');
  const [compareRuns, setCompareRuns] = useState<CompareModelRun[]>([]);
  const [syncingThreads, setSyncingThreads] = useState(false);
  const [presetId, setPresetId] = useState<string>(initialSession?.presetId || 'general');
  const [temperature, setTemperature] = useState<number>(
    typeof initialSession?.temperature === 'number' ? initialSession.temperature : 0.4
  );

  const [workspaces, setWorkspaces] = useState<WorkspaceItem[]>([]);
  const [workspace, setWorkspace] = useState<string>(initialSession?.workspace || '');
  const [models, setModels] = useState<MagpieModelItem[]>([]);
  const [cliProviders, setCliProviders] = useState<CliProviderItem[]>([]);
  const [selectedModel, setSelectedModel] = useState<string>(initialSession?.model || '');
  const [magpieOk, setMagpieOk] = useState<boolean>(true);
  const [magpieError, setMagpieError] = useState<string | null>(null);
  const [refreshingModels, setRefreshingModels] = useState(false);

  const [customInstructions, setCustomInstructions] = useState('');
  const [instModalOpen, setInstModalOpen] = useState(false);
  const [instDraft, setInstDraft] = useState('');
  const [savingInst, setSavingInst] = useState(false);

  const [sessionKey, setSessionKey] = useState<string>(initialSession?.sessionKey || '');
  const [threadId, setThreadId] = useState<string>(initialSession?.threadId || '');
  const [messages, setMessages] = useState<ChatTurnMessage[]>(initialSession?.messages || []);
  const [inputText, setInputText] = useState('');
  const [sending, setSending] = useState(false);

  const [mentionFiles, setMentionFiles] = useState<string[]>([]);
  const [mentionTasks, setMentionTasks] = useState<string[]>([]);
  const [fileInput, setFileInput] = useState('');
  const [inlineAtQuery, setInlineAtQuery] = useState<string | null>(null);
  const [wsTasks, setWsTasks] = useState<ProjectTaskSummary[]>([]);
  const [wsFiles, setWsFiles] = useState<{ path: string; size: number }[]>([]);
  const [loadingFiles, setLoadingFiles] = useState(false);

  const abortRef = useRef<AbortController | null>(null);
  const compareAbortRefs = useRef<AbortController[]>([]);

  const activePreset = useMemo(
    () => ASSISTANT_PRESETS.find((p) => p.id === presetId) || ASSISTANT_PRESETS[0],
    [presetId]
  );

  // Persist active conversation to localStorage
  useEffect(() => {
    if (messages.length === 0) return;
    const nowIso = new Date().toISOString();
    setSessions((prev) => {
      const existing = prev.find((s) => s.id === activeChatId);
      const firstUserMsg = messages.find((m) => m.role === 'user')?.content || '新对话';
      const autoTitle = firstUserMsg.replace(/\s+/g, ' ').trim().slice(0, 28) || '新对话';
      const updated: StoredChatSession = {
        id: activeChatId,
        title: existing?.title || autoTitle,
        workspace,
        mode,
        model: selectedModel,
        presetId,
        temperature,
        pinned: existing?.pinned || false,
        sessionKey,
        threadId,
        updatedAt: nowIso,
        messages,
      };
      const others = prev.filter((s) => s.id !== activeChatId);
      const next = [updated, ...others].slice(0, MAX_STORED_SESSIONS);
      saveStoredSessions(next);
      return next;
    });
  }, [activeChatId, messages, sessionKey, threadId, workspace, mode, selectedModel, presetId, temperature]);

  const loadProviders = useCallback(async () => {
    setRefreshingModels(true);
    try {
      const res = await apiFetch<ChatProvidersResp>('/api/admin/chat/providers');
      setMagpieOk(res.magpie_ok);
      setMagpieError(res.magpie_error || null);
      setCliProviders(res.cli_providers || []);
      setCustomInstructions(res.custom_instructions || '');
      if (res.models && res.models.length > 0) {
        setModels(res.models);
      }
      setSelectedModel((prev) => {
        if (prev) return prev;
        if (res.default_model) return res.default_model;
        return res.models?.[0]?.id || '';
      });
    } catch (e: any) {
      setMagpieOk(false);
      setMagpieError(e.message);
    } finally {
      setRefreshingModels(false);
    }
  }, []);

  const syncServerThreads = useCallback(async (showToast?: boolean) => {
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
          messages: ChatTurnMessage[];
        }[];
      }>('/api/admin/chat/threads');
      const serverThreads = res.threads || [];
      if (serverThreads.length > 0) {
        setSessions((prev) => {
          const byThread = new Map<string, StoredChatSession>();
          for (const s of prev) {
            if (s.threadId) byThread.set(s.threadId, s);
          }
          const merged: StoredChatSession[] = [...prev];
          for (const st of serverThreads) {
            const existing = byThread.get(st.thread_id);
            if (!existing) {
              merged.push({
                id: st.id,
                title: st.title,
                workspace: st.workspace,
                mode: st.mode === 'agent' ? 'agent' : 'ask',
                model: st.model,
                sessionKey: st.session_key,
                threadId: st.thread_id,
                updatedAt: st.updated_at,
                messages: st.messages || [],
              });
            } else if (
              st.updated_at > existing.updatedAt &&
              (st.messages?.length || 0) >= existing.messages.length
            ) {
              existing.title = st.title || existing.title;
              existing.updatedAt = st.updated_at;
              if (st.messages && st.messages.length > existing.messages.length) {
                existing.messages = st.messages;
              }
            }
          }
          merged.sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
          const sliced = merged.slice(0, MAX_STORED_SESSIONS);
          saveStoredSessions(sliced);
          return sliced;
        });
      }
      if (showToast) {
        message.success(`已同步本机 SQLite 历史对话（${serverThreads.length} 条）`);
      }
    } catch (e: any) {
      if (showToast) message.error(`同步服务端历史失败：${e.message}`);
    } finally {
      setSyncingThreads(false);
    }
  }, []);

  useEffect(() => {
    void loadProviders();
    void syncServerThreads(false);
    apiFetch<WorkspaceItem[]>('/api/admin/workspaces')
      .then((list) => {
        setWorkspaces(list || []);
        if (list && list.length > 0) {
          setWorkspace((prev) => prev || list[0].name);
        }
      })
      .catch(() => {});
  }, [loadProviders, syncServerThreads]);

  useEffect(() => {
    if (!workspace) {
      setWsTasks([]);
      setWsFiles([]);
      return;
    }
    apiFetch<ProjectTasksResp>(`/api/admin/workspaces/${encodeURIComponent(workspace)}/tasks`)
      .then((r) => setWsTasks(r.tasks || []))
      .catch(() => setWsTasks([]));
  }, [workspace]);

  const activeFileQuery = inlineAtQuery !== null ? inlineAtQuery : fileInput;
  useEffect(() => {
    if (!workspace) {
      setWsFiles([]);
      return;
    }
    let cancelled = false;
    const timer = window.setTimeout(async () => {
      setLoadingFiles(true);
      try {
        const res = await apiFetch<{ files: { path: string; size: number }[] }>(
          `/api/admin/workspaces/${encodeURIComponent(workspace)}/files?q=${encodeURIComponent(activeFileQuery.trim())}&limit=30`
        );
        if (!cancelled) setWsFiles(res.files || []);
      } catch {
        if (!cancelled) setWsFiles([]);
      } finally {
        if (!cancelled) setLoadingFiles(false);
      }
    }, 150);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [workspace, activeFileQuery]);

  const startNewChat = () => {
    abortRef.current?.abort();
    setSending(false);
    setActiveChatId(`chat_${Date.now()}`);
    setSessionKey('');
    setThreadId('');
    setMessages([]);
    setMentionFiles([]);
    setMentionTasks([]);
    setHistoryDrawerOpen(false);
  };

  const selectSession = (s: StoredChatSession) => {
    abortRef.current?.abort();
    setSending(false);
    setActiveChatId(s.id);
    setSessionKey(s.sessionKey || '');
    setThreadId(s.threadId || '');
    setMessages(s.messages || []);
    if (s.workspace) setWorkspace(s.workspace);
    if (s.mode) setMode(s.mode);
    if (s.model) setSelectedModel(s.model);
    setPresetId(s.presetId || 'general');
    setTemperature(typeof s.temperature === 'number' ? s.temperature : 0.4);
    setMentionFiles([]);
    setMentionTasks([]);
    setHistoryDrawerOpen(false);
  };

  const deleteSession = (id: string) => {
    const target = sessions.find((s) => s.id === id);
    if (target?.threadId) {
      void apiFetch(`/api/admin/chat/threads/${encodeURIComponent(target.threadId)}`, {
        method: 'DELETE',
      }).catch(() => {});
    }
    setSessions((prev) => {
      const next = prev.filter((s) => s.id !== id);
      saveStoredSessions(next);
      return next;
    });
    if (id === activeChatId) startNewChat();
    message.success('已删除对话记录');
  };

  const renameSession = (id: string, title: string) => {
    const target = sessions.find((s) => s.id === id);
    if (target?.threadId) {
      void apiFetch(`/api/admin/chat/threads/${encodeURIComponent(target.threadId)}`, {
        method: 'PUT',
        body: JSON.stringify({ title }),
      }).catch(() => {});
    }
    setSessions((prev) => {
      const next = prev.map((s) => (s.id === id ? { ...s, title } : s));
      saveStoredSessions(next);
      return next;
    });
    message.success('已更新对话标题');
  };

  const togglePinSession = (id: string) => {
    setSessions((prev) => {
      const next = prev.map((s) => (s.id === id ? { ...s, pinned: !s.pinned } : s));
      saveStoredSessions(next);
      return next;
    });
  };

  const handleStopSending = () => {
    abortRef.current?.abort();
    abortRef.current = null;
    compareAbortRefs.current.forEach((c) => c.abort());
    compareAbortRefs.current = [];
    setSending(false);
    setCompareRuns((prev) =>
      prev.map((r) => (r.status === 'streaming' ? { ...r, status: 'done' } : r))
    );
    message.info('已中止当前生成');
  };

  const runCompareMessage = async (overridePrompt?: string) => {
    const prompt = (overridePrompt ?? inputText).trim();
    if (!prompt || sending) return;
    const targets =
      compareModels.length >= 2
        ? compareModels.slice(0, 4)
        : models.slice(0, 2).map((m) => m.id);
    if (targets.length < 2) {
      message.warning('请至少选择 2 个 Magpie 模型进行同屏对比');
      return;
    }
    if (compareModels.length < 2) setCompareModels(targets);
    if (!overridePrompt) setInputText('');

    const filesCopy = [...mentionFiles];
    const tasksCopy = [...mentionTasks];
    setMentionFiles([]);
    setMentionTasks([]);
    setComparePrompt(prompt);
    setSending(true);
    setCompareRuns(
      targets.map((m) => ({
        model: m,
        status: 'streaming',
        content: '',
        reasoning: '',
      }))
    );

    const headers: Record<string, string> = {
      'Content-Type': 'application/json',
      Accept: 'text/event-stream',
    };
    const tok = getAdminToken();
    if (tok) {
      headers['Authorization'] = `Bearer ${tok}`;
      headers['x-admin-token'] = tok;
    }

    const controllers = targets.map(() => new AbortController());
    compareAbortRefs.current = controllers;

    await Promise.all(
      targets.map(async (modelId, idx) => {
        try {
          const resp = await fetch('/api/admin/chat/stream', {
            method: 'POST',
            headers,
            signal: controllers[idx].signal,
            body: JSON.stringify({
              session_key: '',
              thread_id: '',
              mode: 'ask',
              model: modelId,
              workspace,
              prompt,
              mentions: { files: filesCopy, task_ids: tasksCopy },
              system_prompt: activePreset.systemPrompt || undefined,
              temperature,
            }),
          });
          if (!resp.ok || !resp.body) {
            throw new Error(`HTTP ${resp.status}`);
          }
          const reader = resp.body.getReader();
          const decoder = new TextDecoder('utf-8');
          let buffer = '';
          let evt = 'message';
          while (true) {
            const { value, done } = await reader.read();
            if (done) break;
            buffer += decoder.decode(value, { stream: true });
            let sep = buffer.indexOf('\n\n');
            while (sep !== -1) {
              const block = buffer.slice(0, sep);
              buffer = buffer.slice(sep + 2);
              evt = 'message';
              const lines: string[] = [];
              for (const rl of block.split('\n')) {
                const l = rl.replace(/\r$/, '');
                if (l.startsWith('event:')) evt = l.slice(6).trim();
                else if (l.startsWith('data:')) lines.push(l.slice(5).trim());
              }
              if (lines.length > 0) {
                try {
                  const data = JSON.parse(lines.join('\n'));
                  if (evt === 'meta') {
                    setCompareRuns((prev) =>
                      prev.map((r) =>
                        r.model === modelId
                          ? {
                              ...r,
                              sessionKey: data.session_key || r.sessionKey,
                              threadId: data.thread_id || r.threadId,
                            }
                          : r
                      )
                    );
                  } else if (evt === 'reasoning' && typeof data.delta === 'string') {
                    setCompareRuns((prev) =>
                      prev.map((r) =>
                        r.model === modelId ? { ...r, reasoning: r.reasoning + data.delta } : r
                      )
                    );
                  } else if (evt === 'delta' && typeof data.delta === 'string') {
                    setCompareRuns((prev) =>
                      prev.map((r) =>
                        r.model === modelId ? { ...r, content: r.content + data.delta } : r
                      )
                    );
                  } else if (evt === 'done') {
                    setCompareRuns((prev) =>
                      prev.map((r) =>
                        r.model === modelId
                          ? {
                              ...r,
                              status: 'done',
                              content: data.content || r.content,
                              reasoning: data.reasoning_content || r.reasoning,
                              sessionKey: data.session_key || r.sessionKey,
                              threadId: data.thread_id || r.threadId,
                              usage: data.usage,
                            }
                          : r
                      )
                    );
                  } else if (evt === 'error') {
                    setCompareRuns((prev) =>
                      prev.map((r) =>
                        r.model === modelId
                          ? { ...r, status: 'error', error: data.error || '生成失败' }
                          : r
                      )
                    );
                  }
                } catch {
                  // ignore malformed JSON chunk
                }
              }
              sep = buffer.indexOf('\n\n');
            }
          }
          setCompareRuns((prev) =>
            prev.map((r) => (r.model === modelId && r.status === 'streaming' ? { ...r, status: 'done' } : r))
          );
        } catch (e: any) {
          if (e?.name !== 'AbortError') {
            setCompareRuns((prev) =>
              prev.map((r) =>
                r.model === modelId
                  ? { ...r, status: 'error', error: e?.message || '请求失败' }
                  : r
              )
            );
          }
        }
      })
    );

    compareAbortRefs.current = [];
    setSending(false);
  };

  const handleAdoptCompareRun = (run: CompareModelRun) => {
    setCompareMode(false);
    setSelectedModel(run.model);
    setActiveChatId(`chat_${Date.now()}`);
    setSessionKey(run.sessionKey || '');
    setThreadId(run.threadId || '');
    setMessages([
      {
        id: `u_${Date.now()}`,
        role: 'user',
        content: comparePrompt,
        mode: 'ask',
        createdAt: new Date().toISOString(),
      },
      {
        id: `a_${Date.now() + 1}`,
        role: 'assistant',
        content: run.content,
        reasoning: run.reasoning || undefined,
        mode: 'ask',
        model: run.model,
        createdAt: new Date().toISOString(),
        usage: run.usage,
      },
    ]);
    message.success(`已采纳 ${run.model} 的回答并切回单模型对话`);
  };

  const handleSaveInstructions = async () => {
    setSavingInst(true);
    try {
      const res = await apiFetch<{ saved: boolean; custom_instructions: string }>(
        '/api/admin/chat/instructions',
        {
          method: 'PUT',
          body: JSON.stringify({ custom_instructions: instDraft }),
        }
      );
      setCustomInstructions(res.custom_instructions || '');
      setInstModalOpen(false);
      message.success('自定义指令已保存到本机');
    } catch (e: any) {
      message.error(`保存失败：${e.message}`);
    } finally {
      setSavingInst(false);
    }
  };

  const sendMessage = async (
    overridePrompt?: string,
    overrideMode?: 'ask' | 'agent',
    skipAppendUser?: boolean,
    resetThread?: boolean
  ) => {
    const prompt = (overridePrompt ?? inputText).trim();
    if (!prompt || sending) return;
    if (!selectedModel) {
      message.warning('请先选择一个 Magpie 模型');
      return;
    }
    const activeMode = overrideMode ?? mode;
    if (overrideMode && overrideMode !== mode) setMode(overrideMode);
    const filesCopy = [...mentionFiles];
    const tasksCopy = [...mentionTasks];

    if (!skipAppendUser) {
      if (!overridePrompt) setInputText('');
      setMentionFiles([]);
      setMentionTasks([]);
      setMessages((prev) => [
        ...prev,
        {
          id: `u_${Date.now()}`,
          role: 'user',
          content: prompt,
          mode: activeMode,
          createdAt: new Date().toISOString(),
          mentions: { files: filesCopy, task_ids: tasksCopy },
        },
      ]);
    }

    const effectiveSessionKey = resetThread ? '' : sessionKey;
    const effectiveThreadId = resetThread ? '' : threadId;
    if (resetThread) {
      setSessionKey('');
      setThreadId('');
    }

    const controller = new AbortController();
    abortRef.current = controller;
    setSending(true);
    setStreamingToolName(null);

    const assistantMsgId = `a_${Date.now()}`;
    setMessages((prev) => [
      ...prev,
      {
        id: assistantMsgId,
        role: 'assistant',
        content: '',
        reasoning: '',
        mode: activeMode,
        model: selectedModel,
        createdAt: new Date().toISOString(),
        executed_tools: [],
      },
    ]);

    try {
      const headers: Record<string, string> = {
        'Content-Type': 'application/json',
        Accept: 'text/event-stream',
      };
      const tok = getAdminToken();
      if (tok) {
        headers['Authorization'] = `Bearer ${tok}`;
        headers['x-admin-token'] = tok;
      }

      const resp = await fetch('/api/admin/chat/stream', {
        method: 'POST',
        headers,
        signal: controller.signal,
        body: JSON.stringify({
          session_key: effectiveSessionKey,
          thread_id: effectiveThreadId,
          mode: activeMode,
          model: selectedModel,
          workspace,
          prompt,
          mentions: { files: filesCopy, task_ids: tasksCopy },
          system_prompt: activePreset.systemPrompt || undefined,
          temperature,
        }),
      });

      if (!resp.ok || !resp.body) {
        const errText = await resp.text().catch(() => '');
        let errMsg = `HTTP ${resp.status}`;
        try {
          const parsed = JSON.parse(errText);
          if (parsed?.error) errMsg = parsed.error;
        } catch {
          if (errText) errMsg = errText.slice(0, 200);
        }
        throw new Error(errMsg);
      }

      const reader = resp.body.getReader();
      const decoder = new TextDecoder('utf-8');
      let buffer = '';
      let currentEvent = 'message';
      let gotDone = false;

      const handleSseEvent = (evtName: string, rawData: string) => {
        let data: any = {};
        try {
          data = JSON.parse(rawData);
        } catch {
          return;
        }
        if (evtName === 'meta') {
          if (data.session_key) setSessionKey(data.session_key);
          if (data.thread_id) setThreadId(data.thread_id);
          return;
        }
        if (evtName === 'reasoning' && typeof data.delta === 'string') {
          setMessages((prev) =>
            prev.map((m) =>
              m.id === assistantMsgId ? { ...m, reasoning: (m.reasoning || '') + data.delta } : m
            )
          );
          return;
        }
        if (evtName === 'delta' && typeof data.delta === 'string') {
          setStreamingToolName(null);
          setMessages((prev) =>
            prev.map((m) =>
              m.id === assistantMsgId ? { ...m, content: (m.content || '') + data.delta } : m
            )
          );
          return;
        }
        if (evtName === 'tool_start') {
          setStreamingToolName(data.tool_name || 'tool');
          return;
        }
        if (evtName === 'tool_done') {
          setStreamingToolName(null);
          setMessages((prev) =>
            prev.map((m) =>
              m.id === assistantMsgId
                ? { ...m, executed_tools: [...(m.executed_tools || []), data] }
                : m
            )
          );
          return;
        }
        if (evtName === 'done') {
          gotDone = true;
          setStreamingToolName(null);
          if (data.session_key) setSessionKey(data.session_key);
          if (data.thread_id) setThreadId(data.thread_id);
          setMessages((prev) =>
            prev.map((m) =>
              m.id === assistantMsgId
                ? {
                    ...m,
                    content: data.content || m.content || '',
                    reasoning: data.reasoning_content || m.reasoning || undefined,
                    model: data.model || m.model || selectedModel,
                    executed_tools: data.executed_tools || m.executed_tools || [],
                    pending_mode_upgrade: data.pending_mode_upgrade
                      ? { reason: data.pending_mode_upgrade.reason, original_prompt: prompt }
                      : undefined,
                    pending_approval: data.pending_approval || undefined,
                    usage: data.usage,
                  }
                : m
            )
          );
          return;
        }
        if (evtName === 'error') {
          setStreamingToolName(null);
          message.error(`发送失败：${data.error || '未知错误'}`);
          setMessages((prev) =>
            prev.filter((m) => !(m.id === assistantMsgId && !m.content && !m.reasoning))
          );
        }
      };

      while (true) {
        const { value, done } = await reader.read();
        if (done) break;
        buffer += decoder.decode(value, { stream: true });
        let sepIdx = buffer.indexOf('\n\n');
        while (sepIdx !== -1) {
          const rawBlock = buffer.slice(0, sepIdx);
          buffer = buffer.slice(sepIdx + 2);
          currentEvent = 'message';
          const dataLines: string[] = [];
          for (const rawLine of rawBlock.split('\n')) {
            const line = rawLine.replace(/\r$/, '');
            if (line.startsWith('event:')) {
              currentEvent = line.slice(6).trim();
            } else if (line.startsWith('data:')) {
              dataLines.push(line.slice(5).trim());
            }
          }
          if (dataLines.length > 0) handleSseEvent(currentEvent, dataLines.join('\n'));
          sepIdx = buffer.indexOf('\n\n');
        }
      }
      if (!gotDone) {
        setMessages((prev) =>
          prev.filter((m) => !(m.id === assistantMsgId && !m.content && !m.reasoning))
        );
      }
    } catch (e: any) {
      if (e?.name !== 'AbortError') {
        message.error(`发送失败：${e.message}`);
        setMessages((prev) =>
          prev.filter((m) => !(m.id === assistantMsgId && !m.content && !m.reasoning))
        );
      }
    } finally {
      if (abortRef.current === controller) abortRef.current = null;
      setStreamingToolName(null);
      setSending(false);
    }
  };

  const handleEditAndResend = (msgId: string, newContent: string) => {
    const idx = messages.findIndex((m) => m.id === msgId);
    if (idx === -1) return;
    const target = messages[idx];
    const kept = messages.slice(0, idx);
    setMessages([
      ...kept,
      { ...target, content: newContent, createdAt: new Date().toISOString() },
    ]);
    void sendMessage(newContent, target.mode || mode, true, idx === 0);
  };

  const handleRegenerateAssistant = (assistantMsgId: string) => {
    const idx = messages.findIndex((m) => m.id === assistantMsgId);
    if (idx === -1) return;
    let prevUser: ChatTurnMessage | null = null;
    for (let i = idx - 1; i >= 0; i -= 1) {
      if (messages[i].role === 'user') {
        prevUser = messages[i];
        break;
      }
    }
    if (!prevUser) {
      message.warning('未找到对应的用户提问');
      return;
    }
    setMessages((prev) => prev.filter((m) => m.id !== assistantMsgId));
    void sendMessage(prevUser.content, prevUser.mode || mode, true);
  };

  const handleDeleteMessage = (msgId: string) => {
    setMessages((prev) => prev.filter((m) => m.id !== msgId));
  };

  const handleApproveTool = async (msgId: string, approval: PendingApproval, approved: boolean) => {
    if (!threadId || sending) return;
    const controller = new AbortController();
    abortRef.current = controller;
    setSending(true);
    setMessages((prev) =>
      prev.map((m) => (m.id === msgId ? { ...m, pending_approval: undefined } : m))
    );
    try {
      const res = await apiFetch<any>('/api/admin/chat/approve', {
        method: 'POST',
        signal: controller.signal,
        body: JSON.stringify({
          thread_id: threadId,
          tool_call_id: approval.tool_call_id,
          tool_name: approval.tool_name,
          arguments: approval.arguments,
          approved,
          model: selectedModel,
          workspace,
        }),
      });
      setMessages((prev) => [
        ...prev,
        {
          id: `a_${Date.now()}`,
          role: 'assistant',
          content: res.content || '',
          reasoning: res.reasoning_content || undefined,
          mode: 'agent',
          model: res.model || selectedModel,
          createdAt: new Date().toISOString(),
          executed_tools: [
            ...(res.approval_result
              ? [
                  {
                    tool_name: `${res.approval_result.tool_name} (${approved ? '已批准' : '已拒绝'})`,
                    arguments: approval.arguments,
                    preview: res.approval_result.preview || '',
                  },
                ]
              : []),
            ...(res.executed_tools || []),
          ],
          pending_approval: res.pending_approval || undefined,
          usage: res.usage,
        },
      ]);
    } catch (e: any) {
      if (e?.name !== 'AbortError') message.error(`审批执行失败：${e.message}`);
    } finally {
      if (abortRef.current === controller) abortRef.current = null;
      setSending(false);
    }
  };

  const sessionStats = useMemo(() => {
    let totalTokens = 0;
    let totalCost = 0;
    const hitRates: number[] = [];
    for (const m of messages) {
      if (m.usage?.all_tokens) totalTokens += m.usage.all_tokens;
      if (m.usage?.cost_usd) totalCost += m.usage.cost_usd;
      if (m.usage?.hit_rate !== null && m.usage?.hit_rate !== undefined) {
        hitRates.push(m.usage.hit_rate);
      }
    }
    const avgHitRate =
      hitRates.length > 0 ? hitRates.reduce((a, b) => a + b, 0) / hitRates.length : null;
    return { totalTokens, totalCost, avgHitRate };
  }, [messages]);

  const toolCallCounts = useMemo(() => {
    const counts: Record<string, number> = {};
    for (const m of messages) {
      for (const et of m.executed_tools || []) {
        const baseName = et.tool_name.split(' ')[0];
        counts[baseName] = (counts[baseName] || 0) + 1;
      }
    }
    return counts;
  }, [messages]);

  const currentWorkspaceObj = useMemo(
    () => workspaces.find((w) => w.name === workspace),
    [workspaces, workspace]
  );

  const modelOptions = useMemo(() => {
    const opts = models.map((m) => ({
      value: m.id,
      label: m.magpie_label ? `${m.id} (${m.magpie_label})` : m.id,
    }));
    if (selectedModel && !opts.some((o) => o.value === selectedModel)) {
      opts.unshift({ value: selectedModel, label: `${selectedModel} (当前选中)` });
    }
    return opts;
  }, [models, selectedModel]);

  const toggleWorkspaceFile = (relPath: string) => {
    setMentionFiles((prev) =>
      prev.includes(relPath) ? prev.filter((x) => x !== relPath) : [...prev, relPath]
    );
  };

  const toggleWorkspaceTask = (taskId: string) => {
    setMentionTasks((prev) =>
      prev.includes(taskId) ? prev.filter((x) => x !== taskId) : [...prev, taskId]
    );
  };

  const activeSessionTitle =
    sessions.find((s) => s.id === activeChatId)?.title || 'AI 对话记录';

  const historyListNode = (
    <ChatSidebar
      sessions={sessions}
      activeChatId={activeChatId}
      searchQuery={historySearch}
      onSearchChange={setHistorySearch}
      onNewChat={startNewChat}
      onSelectSession={selectSession}
      onDeleteSession={deleteSession}
      onRenameSession={renameSession}
      onTogglePin={togglePinSession}
    />
  );

  const presetPopoverContent = (
    <div className={`mb-stack-12 ${styles.presetPopover}`}>
      <div>
        <div className="mb-text-xs mb-fw-600 mb-mb4">助手角色预设</div>
        <Select
          size="small"
          className="mb-w-full"
          value={presetId}
          onChange={(val) => {
            setPresetId(val);
            const found = ASSISTANT_PRESETS.find((p) => p.id === val);
            if (found) {
              setTemperature(found.temperature);
              setMode(found.defaultMode);
            }
          }}
          options={ASSISTANT_PRESETS.map((p) => ({
            value: p.id,
            label: `${p.name}（${p.badge}）`,
          }))}
        />
        <div className={`mb-text-xs mb-muted ${styles.mt8}`}>{activePreset.description}</div>
      </div>

      <div>
        <div className="mb-row-between">
          <span className="mb-text-xs mb-fw-600">采样温度（Temperature）</span>
          <Tag className={styles.compactTag}>{temperature.toFixed(1)}</Tag>
        </div>
        <Slider
          min={0}
          max={1.2}
          step={0.1}
          value={temperature}
          onChange={(v) => setTemperature(v)}
        />
        <div className="mb-row-between mb-text-xs mb-tertiary">
          <span>严谨精确 (0.0)</span>
          <span>发散创意 (1.2)</span>
        </div>
      </div>
    </div>
  );

  return (
    <XProvider>
      <div className="mb-stack-12">
        <PageHeader
          title="AI 聊天"
          description="基于 Ant Design X + Markdown 代码高亮重构 · ThoughtChain 思考与工具链 · @文件/任务与 / 快捷指令"
          extra={
            <Space wrap size={8}>
              {isMobile && (
                <>
                  <Button icon={<FolderOutlined />} onClick={() => setHistoryDrawerOpen(true)}>
                    文件 / 历史
                  </Button>
                  <Button icon={<AppstoreOutlined />} onClick={() => setRightDrawerOpen(true)}>
                    工具面板
                  </Button>
                </>
              )}
              <Button type="primary" icon={<PlusOutlined />} onClick={startNewChat}>
                新对话
              </Button>
              {messages.length > 0 && (
                <>
                  <Dropdown
                    menu={{
                      items: [
                        { key: 'copy-md', label: '复制全文 Markdown', icon: <CopyOutlined /> },
                        { key: 'dl-md', label: '下载 .md 文件', icon: <DownloadOutlined /> },
                        { key: 'dl-json', label: '下载 .json 记录', icon: <DownloadOutlined /> },
                      ],
                      onClick: ({ key }) => {
                        const md = exportSessionMarkdown({
                          title: activeSessionTitle,
                          workspace,
                          model: selectedModel,
                          messages,
                        });
                        const safeName =
                          activeSessionTitle.replace(/[\\/:*?"<>|]+/g, '_').slice(0, 32) || 'chat';
                        if (key === 'copy-md') {
                          void navigator.clipboard?.writeText(md);
                          message.success(`已复制当前对话 Markdown（${messages.length} 条消息）`);
                        } else if (key === 'dl-md') {
                          triggerTextDownload(`${safeName}.md`, md);
                        } else if (key === 'dl-json') {
                          triggerTextDownload(
                            `${safeName}.json`,
                            JSON.stringify(
                              { title: activeSessionTitle, workspace, model: selectedModel, messages },
                              null,
                              2
                            ),
                            'application/json;charset=utf-8'
                          );
                        }
                      },
                    }}
                  >
                    <Button icon={<DownloadOutlined />}>导出</Button>
                  </Dropdown>
                  <Popconfirm
                    title="清空当前对话并开启新会话？"
                    okText="确认清空"
                    cancelText="取消"
                    onConfirm={startNewChat}
                  >
                    <Button icon={<DeleteOutlined />}>清空</Button>
                  </Popconfirm>
                </>
              )}
              {!isMobile && (
                <Button
                  icon={<AppstoreOutlined />}
                  type={showRightPanel ? 'default' : 'dashed'}
                  onClick={() => setShowRightPanel((v) => !v)}
                >
                  {showRightPanel ? '收起工具栏' : '展开工具栏'}
                </Button>
              )}
              <Button
                icon={<CloudSyncOutlined />}
                loading={syncingThreads}
                onClick={() => void syncServerThreads(true)}
              >
                同步历史
              </Button>
              <Button
                icon={<EditOutlined />}
                onClick={() => {
                  setInstDraft(customInstructions);
                  setInstModalOpen(true);
                }}
              >
                自定义指令
              </Button>
              <Button
                icon={<SettingOutlined />}
                onClick={() => navigate('settings', { tab: 'magpie' })}
              >
                Magpie 设置
              </Button>
            </Space>
          }
        />

        {!magpieOk && (
          <Alert
            type="warning"
            showIcon
            message="当前未能连接到本机 Magpie 网关（已保留上次模型列表）"
            description={
              magpieError ||
              '请确认本机 Magpie 已启动并在「系统设置 → Magpie 网关」配置正确地址。'
            }
          />
        )}

        <div className={styles.workspaceShell}>
          {!isMobile && (
            <aside className={styles.sidebarCol}>
              <Segmented
                block
                size="small"
                value={leftTab}
                onChange={(v) => setLeftTab(v as 'files' | 'history')}
                options={[
                  {
                    label: (
                      <Space size={4}>
                        <HistoryOutlined />
                        <span>对话 ({sessions.length})</span>
                      </Space>
                    ),
                    value: 'history',
                  },
                  {
                    label: (
                      <Space size={4}>
                        <FolderOutlined />
                        <span>文件树</span>
                      </Space>
                    ),
                    value: 'files',
                  },
                ]}
              />
              <div className={styles.sidebarBody}>
                {leftTab === 'files' ? (
                  <WorkspaceFileTree
                    workspace={workspace}
                    selectedFiles={mentionFiles}
                    onToggleFile={toggleWorkspaceFile}
                  />
                ) : (
                  historyListNode
                )}
              </div>
            </aside>
          )}

          <main className={styles.mainCol}>
            <div className={styles.controlBar}>
              <Space wrap size={8}>
                <Segmented
                  size="small"
                  value={compareMode ? 'compare' : mode}
                  onChange={(v) => {
                    if (v === 'compare') {
                      setCompareMode(true);
                      if (compareModels.length < 2 && models.length >= 2) {
                        const first = selectedModel || models[0].id;
                        const second = models.find((m) => m.id !== first)?.id || models[1].id;
                        setCompareModels([first, second]);
                      }
                    } else {
                      setCompareMode(false);
                      setMode(v as 'ask' | 'agent');
                    }
                  }}
                  options={[
                    { label: 'Ask 问答', value: 'ask' },
                    { label: 'Agent 工具', value: 'agent' },
                    {
                      label: (
                        <Space size={4}>
                          <SplitCellsOutlined />
                          <span>多模型对比</span>
                        </Space>
                      ),
                      value: 'compare',
                    },
                  ]}
                />
                <Select
                  size="small"
                  placeholder="选择项目空间"
                  className={styles.w150}
                  value={workspace || undefined}
                  onChange={(v) => {
                    setWorkspace(v || '');
                    setMentionFiles([]);
                    setMentionTasks([]);
                  }}
                  suffixIcon={<FolderOutlined />}
                  options={workspaces.map((w) => ({ label: w.name, value: w.name }))}
                />
                {compareMode ? (
                  <Select
                    size="small"
                    mode="multiple"
                    maxCount={4}
                    maxTagCount="responsive"
                    placeholder="选择 2~4 个对比模型"
                    className={styles.w280}
                    value={compareModels}
                    onChange={(vals) => setCompareModels(vals)}
                    options={modelOptions}
                  />
                ) : (
                  <Select
                    size="small"
                    showSearch
                    placeholder="选择 Magpie 模型"
                    className={styles.w220}
                    value={selectedModel || undefined}
                    onChange={setSelectedModel}
                    options={modelOptions}
                  />
                )}
                <Tooltip title="刷新 Magpie 模型列表">
                  <Button
                    size="small"
                    icon={<ReloadOutlined />}
                    loading={refreshingModels}
                    onClick={() => void loadProviders()}
                  />
                </Tooltip>
                <Popover
                  content={presetPopoverContent}
                  trigger="click"
                  placement="bottomLeft"
                  title="助手预设与参数"
                >
                  <Button size="small" icon={<ControlOutlined />}>
                    {activePreset.badge} · T={temperature.toFixed(1)}
                  </Button>
                </Popover>
              </Space>

              <Space size={6} wrap>
                {sessionStats.totalTokens > 0 && (
                  <Tooltip title="当前对话累计消耗（点击前往会话与用量详情）">
                    <Tag
                      color="geekblue"
                      icon={<ThunderboltOutlined />}
                      className={styles.pointerTag}
                      onClick={() => navigate('sessions')}
                    >
                      {fmtTokens(sessionStats.totalTokens)} tok
                      {sessionStats.avgHitRate !== null
                        ? ` · 命中 ${(sessionStats.avgHitRate * 100).toFixed(0)}%`
                        : ''}
                      {sessionStats.totalCost > 0
                        ? ` · $${sessionStats.totalCost.toFixed(4)}`
                        : ''}
                    </Tag>
                  </Tooltip>
                )}
              </Space>
            </div>

            {compareMode ? (
              <ChatCompareView
                prompt={comparePrompt}
                runs={compareRuns}
                onAdoptRun={handleAdoptCompareRun}
              />
            ) : (
              <ChatMessageList
                messages={messages}
                sending={sending}
                streamingToolName={streamingToolName}
                mode={mode}
                onQuickPrompt={(p, m) => void sendMessage(p, m)}
                onResendUser={(p, m) => void sendMessage(p, m, true)}
                onEditAndResend={handleEditAndResend}
                onRegenerateAssistant={handleRegenerateAssistant}
                onDeleteMessage={handleDeleteMessage}
                onApproveTool={(msgId, approval, ok) => void handleApproveTool(msgId, approval, ok)}
                onApproveModeUpgrade={(origPrompt) => {
                  setMode('agent');
                  void sendMessage(origPrompt, 'agent', true);
                }}
              />
            )}

            <ChatComposer
              value={inputText}
              onChange={setInputText}
              sending={sending}
              onSubmit={(msg, overrideMode) => {
                if (compareMode) {
                  void runCompareMessage(msg);
                } else {
                  void sendMessage(msg, overrideMode);
                }
              }}
              onCancel={handleStopSending}
              onNewChat={startNewChat}
              mentionFiles={mentionFiles}
              mentionTasks={mentionTasks}
              onToggleFile={toggleWorkspaceFile}
              onToggleTask={toggleWorkspaceTask}
              onClearMentions={() => {
                setMentionFiles([]);
                setMentionTasks([]);
              }}
              wsFiles={wsFiles}
              wsTasks={wsTasks}
              loadingFiles={loadingFiles}
              fileSearchQuery={fileInput}
              onFileSearchChange={setFileInput}
              onInlineAtQueryChange={setInlineAtQuery}
            />
          </main>

          {!isMobile && showRightPanel && (
            <aside className={styles.rightCol}>
              <ChatToolsPanel
                mode={mode}
                workspaceObj={currentWorkspaceObj}
                mentionFiles={mentionFiles}
                mentionTasks={mentionTasks}
                onRemoveFile={(f) => setMentionFiles((p) => p.filter((x) => x !== f))}
                onRemoveTask={(t) => setMentionTasks((p) => p.filter((x) => x !== t))}
                onClearMentions={() => {
                  setMentionFiles([]);
                  setMentionTasks([]);
                }}
                toolCallCounts={toolCallCounts}
                sessionStats={sessionStats}
                cliProviders={cliProviders}
                onQuickPrompt={(p, targetMode) => void sendMessage(p, targetMode)}
                onOpenInstructions={() => {
                  setInstDraft(customInstructions);
                  setInstModalOpen(true);
                }}
                onNavigate={(page, navParams) => navigate(page, navParams)}
              />
            </aside>
          )}
        </div>

        <ChatOverlays
          historyDrawerOpen={historyDrawerOpen}
          onCloseHistoryDrawer={() => setHistoryDrawerOpen(false)}
          leftTab={leftTab}
          onLeftTabChange={setLeftTab}
          sessionsCount={sessions.length}
          workspace={workspace}
          mentionFiles={mentionFiles}
          onToggleWorkspaceFile={toggleWorkspaceFile}
          historyListNode={historyListNode}
          rightDrawerOpen={rightDrawerOpen}
          onCloseRightDrawer={() => setRightDrawerOpen(false)}
          mode={mode}
          workspaceObj={currentWorkspaceObj}
          mentionTasks={mentionTasks}
          onRemoveFile={(f) => setMentionFiles((p) => p.filter((x) => x !== f))}
          onRemoveTask={(t) => setMentionTasks((p) => p.filter((x) => x !== t))}
          onClearMentions={() => {
            setMentionFiles([]);
            setMentionTasks([]);
          }}
          toolCallCounts={toolCallCounts}
          sessionStats={sessionStats}
          cliProviders={cliProviders}
          onQuickPrompt={(p, targetMode) => {
            setRightDrawerOpen(false);
            void sendMessage(p, targetMode);
          }}
          onOpenInstructions={() => {
            setRightDrawerOpen(false);
            setInstDraft(customInstructions);
            setInstModalOpen(true);
          }}
          onNavigate={(page, navParams) => {
            setRightDrawerOpen(false);
            navigate(page, navParams);
          }}
          instModalOpen={instModalOpen}
          onCloseInstModal={() => setInstModalOpen(false)}
          onSaveInstructions={() => void handleSaveInstructions()}
          savingInst={savingInst}
          instDraft={instDraft}
          onChangeInstDraft={setInstDraft}
        />
      </div>
    </XProvider>
  );
}
