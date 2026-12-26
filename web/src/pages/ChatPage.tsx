import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Alert,
  Button,
  Card,
  Col,
  Collapse,
  Drawer,
  Input,
  Modal,
  Popconfirm,
  Popover,
  Row,
  Segmented,
  Select,
  Space,
  Spin,
  Tag,
  Tooltip,
  Typography,
  message,
} from 'antd';
import {
  AppstoreOutlined,
  BulbOutlined,
  CheckCircleOutlined,
  CloseCircleOutlined,
  CopyOutlined,
  DeleteOutlined,
  EditOutlined,
  FileTextOutlined,
  FolderOutlined,
  HistoryOutlined,
  MessageOutlined,
  PlusOutlined,
  RedoOutlined,
  ReloadOutlined,
  RobotOutlined,
  SafetyCertificateOutlined,
  SearchOutlined,
  SendOutlined,
  SettingOutlined,
  StopOutlined,
  ThunderboltOutlined,
  ToolOutlined,
  UserOutlined,
} from '@ant-design/icons';
import { WorkspaceItem, apiFetch, getAdminToken } from '../api';
import { CodeBlock, PageHeader, RelativeTime } from '../components/ui';
import { useNavigation } from '../utils/navigation';
import { useResponsive } from '../utils/responsive';
import { ProjectTaskSummary, ProjectTasksResp } from './workspaces/ProjectTasksTab';
import { ChatMarkdown } from './chat/ChatMarkdown';
import { WorkspaceFileTree } from './chat/WorkspaceFileTree';
import { ChatToolsPanel } from './chat/ChatToolsPanel';
import styles from './devPages.module.css';

interface MagpieModelItem {
  id: string;
  display_name?: string;
  magpie_label?: string;
}

interface CliProviderItem {
  id: string;
  bin: string;
  label: string;
  installed: boolean;
  path?: string | null;
  login_command: string;
}

interface ChatProvidersResp {
  magpie_enabled: boolean;
  magpie_ok: boolean;
  magpie_error?: string | null;
  base_url: string;
  default_model: string;
  custom_instructions: string;
  models: MagpieModelItem[];
  cli_providers: CliProviderItem[];
}

interface ExecutedToolItem {
  tool_name: string;
  arguments: string;
  preview: string;
  auto_approved?: boolean;
}

interface PendingApproval {
  tool_call_id: string;
  tool_name: string;
  arguments: string;
  risk_note: string;
}

interface ChatTurnMessage {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  reasoning?: string;
  mode?: 'ask' | 'agent';
  model?: string;
  mentions?: { files: string[]; task_ids: string[] };
  executed_tools?: ExecutedToolItem[];
  pending_mode_upgrade?: { reason: string; original_prompt: string };
  pending_approval?: PendingApproval;
  usage?: {
    all_tokens?: number;
    hit_rate?: number | null;
    cost_usd?: number;
    duration_ms?: number;
  };
}

interface StoredChatSession {
  id: string;
  title: string;
  workspace: string;
  mode: 'ask' | 'agent';
  model: string;
  sessionKey: string;
  threadId: string;
  updatedAt: string;
  messages: ChatTurnMessage[];
}

const STORAGE_KEY = 'mcp_box_chat_sessions_v1';
const MAX_STORED_SESSIONS = 30;

function loadStoredSessions(): StoredChatSession[] {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

function saveStoredSessions(list: StoredChatSession[]) {
  try {
    window.localStorage.setItem(
      STORAGE_KEY,
      JSON.stringify(list.slice(0, MAX_STORED_SESSIONS))
    );
  } catch {
    // ignore quota errors
  }
}

function fmtTokens(n?: number): string {
  if (!n || n <= 0) return '0';
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return String(n);
}

const QUICK_PROMPTS: { title: string; mode: 'ask' | 'agent'; prompt: string }[] = [
  {
    title: '梳理项目结构与核心模块',
    mode: 'agent',
    prompt: '请先查看当前项目空间的目录结构，帮我简要梳理核心模块和入口文件。',
  },
  {
    title: '查看待办任务并给实现建议',
    mode: 'agent',
    prompt: '请列出当前项目空间里状态为 todo 或 in_progress 的任务，并给出优先级建议。',
  },
  {
    title: '排查最近错误与潜在风险',
    mode: 'agent',
    prompt: '请检查当前项目最近的改动或常见配置，帮我指出可能存在的风险点。',
  },
  {
    title: '纯问答：设计方案讨论',
    mode: 'ask',
    prompt: '我想给当前项目加一个新功能，请先和我讨论架构方案和权衡点。',
  },
];

export function ChatPage() {
  const { navigate } = useNavigation();
  const { isMobile } = useResponsive();

  const [sessions, setSessions] = useState<StoredChatSession[]>(() => loadStoredSessions());
  const [activeChatId, setActiveChatId] = useState<string>(() => {
    const existing = loadStoredSessions();
    return existing[0]?.id || `chat_${Date.now()}`;
  });
  const [historySearch, setHistorySearch] = useState('');
  const [historyDrawerOpen, setHistoryDrawerOpen] = useState(false);
  const [leftTab, setLeftTab] = useState<'files' | 'history'>('files');
  const [showRightPanel, setShowRightPanel] = useState(true);
  const [rightDrawerOpen, setRightDrawerOpen] = useState(false);
  const [streamingToolName, setStreamingToolName] = useState<string | null>(null);

  const initialSession = useMemo(
    () => loadStoredSessions()[0] || null,
    []
  );

  const [mode, setMode] = useState<'ask' | 'agent'>(initialSession?.mode || 'ask');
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
  const [wsTasks, setWsTasks] = useState<ProjectTaskSummary[]>([]);
  const [wsFiles, setWsFiles] = useState<{ path: string; size: number }[]>([]);
  const [loadingFiles, setLoadingFiles] = useState(false);

  // Inline `@` trigger autocomplete state in the chat textarea
  const [inlineAtRange, setInlineAtRange] = useState<{ start: number; end: number; query: string } | null>(null);
  const [inlineAtIndex, setInlineAtIndex] = useState(0);

  const bottomRef = useRef<HTMLDivElement | null>(null);
  const abortRef = useRef<AbortController | null>(null);
  const textareaRef = useRef<any>(null);

  // Persist current session whenever messages / keys change
  useEffect(() => {
    if (messages.length === 0) return;
    const firstUserMsg = messages.find((m) => m.role === 'user')?.content || '新对话';
    const title = firstUserMsg.replace(/\s+/g, ' ').trim().slice(0, 28) || '新对话';
    const nowIso = new Date().toISOString();
    setSessions((prev) => {
      const updated: StoredChatSession = {
        id: activeChatId,
        title,
        workspace,
        mode,
        model: selectedModel,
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
  }, [activeChatId, messages, sessionKey, threadId, workspace, mode, selectedModel]);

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

  useEffect(() => {
    loadProviders();
    apiFetch<WorkspaceItem[]>('/api/admin/workspaces')
      .then((list) => {
        setWorkspaces(list || []);
        if (list && list.length > 0) {
          setWorkspace((prev) => prev || list[0].name);
        }
      })
      .catch(() => {});
  }, [loadProviders]);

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

  // Debounced workspace file tree search for both inline `@` and `@提及` popover
  const activeFileQuery = inlineAtRange ? inlineAtRange.query : fileInput;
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
        if (!cancelled) {
          setWsFiles(res.files || []);
        }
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

  type InlineMentionCandidate =
    | { kind: 'file'; value: string; label: string; sub?: string }
    | { kind: 'task'; value: string; label: string; sub?: string };

  const inlineCandidates = useMemo<InlineMentionCandidate[]>(() => {
    if (!inlineAtRange) return [];
    const q = inlineAtRange.query.trim().toLowerCase();
    const taskHits: InlineMentionCandidate[] = wsTasks
      .filter(
        (t) =>
          !q ||
          t.id.toLowerCase().includes(q) ||
          t.title.toLowerCase().includes(q)
      )
      .slice(0, 6)
      .map((t) => ({
        kind: 'task',
        value: t.id,
        label: `@${t.id}`,
        sub: t.title,
      }));
    const fileHits: InlineMentionCandidate[] = wsFiles.slice(0, 14).map((f) => ({
      kind: 'file',
      value: f.path,
      label: f.path,
      sub: f.size > 0 ? `${(f.size / 1024).toFixed(1)} KB` : undefined,
    }));
    return [...fileHits, ...taskHits];
  }, [inlineAtRange, wsFiles, wsTasks]);

  useEffect(() => {
    setInlineAtIndex(0);
  }, [inlineAtRange?.query, inlineCandidates.length]);

  const applyInlineCandidate = (item: InlineMentionCandidate) => {
    if (item.kind === 'file') {
      setMentionFiles((prev) => (prev.includes(item.value) ? prev : [...prev, item.value]));
    } else {
      setMentionTasks((prev) => (prev.includes(item.value) ? prev : [...prev, item.value]));
    }
    if (inlineAtRange) {
      const before = inputText.slice(0, inlineAtRange.start);
      const after = inputText.slice(inlineAtRange.end);
      setInputText(`${before}${after}`);
      setInlineAtRange(null);
      window.setTimeout(() => {
        const el = textareaRef.current?.resizableTextArea?.textArea as HTMLTextAreaElement | undefined;
        if (el) {
          el.focus();
          el.setSelectionRange(before.length, before.length);
        }
      }, 0);
    }
  };

  const detectInlineAt = (val: string, cursorPos: number | null) => {
    if (cursorPos === null || cursorPos === undefined) {
      setInlineAtRange(null);
      return;
    }
    const prefix = val.slice(0, cursorPos);
    const m = prefix.match(/(?:^|\s)(@([^\s@]*))$/);
    if (!m) {
      setInlineAtRange(null);
      return;
    }
    const tokenLen = m[1].length;
    setInlineAtRange({
      start: cursorPos - tokenLen,
      end: cursorPos,
      query: m[2] || '',
    });
  };

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: 'smooth' });
  }, [messages, sending]);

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
    setMentionFiles([]);
    setMentionTasks([]);
    setHistoryDrawerOpen(false);
  };

  const deleteSession = (id: string) => {
    setSessions((prev) => {
      const next = prev.filter((s) => s.id !== id);
      saveStoredSessions(next);
      return next;
    });
    if (id === activeChatId) {
      startNewChat();
    }
    message.success('已删除该本地对话记录');
  };

  const handleStopSending = () => {
    abortRef.current?.abort();
    abortRef.current = null;
    setSending(false);
    message.info('已中止当前等待');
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
    skipAppendUser?: boolean
  ) => {
    const prompt = (overridePrompt ?? inputText).trim();
    if (!prompt || sending) return;
    if (!selectedModel) {
      message.warning('请先选择一个 Magpie 模型');
      return;
    }
    const activeMode = overrideMode ?? mode;
    if (overrideMode && overrideMode !== mode) {
      setMode(overrideMode);
    }
    const filesCopy = [...mentionFiles];
    const tasksCopy = [...mentionTasks];

    if (!skipAppendUser) {
      if (!overridePrompt) {
        setInputText('');
      }
      setMentionFiles([]);
      setMentionTasks([]);
      setMessages((prev) => [
        ...prev,
        {
          id: `u_${Date.now()}`,
          role: 'user',
          content: prompt,
          mode: activeMode,
          mentions: { files: filesCopy, task_ids: tasksCopy },
        },
      ]);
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
          session_key: sessionKey,
          thread_id: threadId,
          mode: activeMode,
          model: selectedModel,
          workspace,
          prompt,
          mentions: { files: filesCopy, task_ids: tasksCopy },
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
              m.id === assistantMsgId
                ? { ...m, reasoning: (m.reasoning || '') + data.delta }
                : m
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
          if (dataLines.length > 0) {
            handleSseEvent(currentEvent, dataLines.join('\n'));
          }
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
      if (abortRef.current === controller) {
        abortRef.current = null;
      }
      setStreamingToolName(null);
      setSending(false);
    }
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
      if (e?.name !== 'AbortError') {
        message.error(`审批执行失败：${e.message}`);
      }
    } finally {
      if (abortRef.current === controller) {
        abortRef.current = null;
      }
      setSending(false);
    }
  };

  const sessionStats = useMemo(() => {
    let totalTokens = 0;
    let totalCost = 0;
    let hitRates: number[] = [];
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

  const filteredSessions = useMemo(() => {
    const kw = historySearch.trim().toLowerCase();
    if (!kw) return sessions;
    return sessions.filter(
      (s) =>
        s.title.toLowerCase().includes(kw) ||
        s.workspace.toLowerCase().includes(kw) ||
        s.model.toLowerCase().includes(kw)
    );
  }, [sessions, historySearch]);

  const modelOptions = models.map((m) => ({
    value: m.id,
    label: m.magpie_label ? `${m.id} (${m.magpie_label})` : m.id,
  }));
  if (selectedModel && !modelOptions.some((o) => o.value === selectedModel)) {
    modelOptions.unshift({ value: selectedModel, label: `${selectedModel} (当前选中)` });
  }

  const mentionPopover = (
    <div className={`mb-stack-8 ${styles.w380}`}>
      <span className="mb-text-xs mb-fw-600">
        @提及项目文件或任务（也可在输入框直接键入 @ 触发补全）
      </span>
      <Input
        size="small"
        allowClear
        prefix={<SearchOutlined className="mb-tertiary" />}
        placeholder="搜索项目文件（支持路径/文件名模糊匹配）..."
        value={fileInput}
        onChange={(e) => setFileInput(e.target.value)}
        onPressEnter={() => {
          const v = fileInput.trim();
          if (wsFiles.length > 0) {
            const first = wsFiles[0].path;
            setMentionFiles((p) => (p.includes(first) ? p : [...p, first]));
            setFileInput('');
          } else if (v && !mentionFiles.includes(v)) {
            setMentionFiles((p) => [...p, v]);
            setFileInput('');
          }
        }}
      />
      <div>
        <div className={`mb-row-between ${styles.mb4}`}>
          <span className="mb-text-xs mb-muted">项目文件树（点击勾选加入上下文）：</span>
          {loadingFiles && <Spin size="small" />}
        </div>
        <div className={styles.filePickList}>
          {wsFiles.length === 0 ? (
            <div className={`mb-text-xs mb-muted ${styles.centerPad}`}>
              {loadingFiles ? '搜索中...' : '未匹配到文件'}
            </div>
          ) : (
            wsFiles.map((f) => {
              const selected = mentionFiles.includes(f.path);
              return (
                <div
                  key={f.path}
                  onClick={() =>
                    setMentionFiles((prev) =>
                      prev.includes(f.path) ? prev.filter((x) => x !== f.path) : [...prev, f.path]
                    )
                  }
                  className={
                    selected ? `${styles.atItem} ${styles.atItemActive}` : styles.atItem
                  }
                >
                  <div className={`mb-row ${styles.flex1}`}>
                    <FileTextOutlined className={selected ? 'mb-accent' : 'mb-muted'} />
                    <span className="mb-mono mb-text-xs mb-text mb-truncate">{f.path}</span>
                  </div>
                  {selected ? (
                    <Tag color="geekblue" className={styles.m0}>
                      已选
                    </Tag>
                  ) : (
                    <span className="mb-text-xs mb-tertiary">
                      {f.size > 0 ? `${(f.size / 1024).toFixed(1)}K` : ''}
                    </span>
                  )}
                </div>
              );
            })
          )}
        </div>
      </div>
      {wsTasks.length > 0 && (
        <div>
          <span className="mb-text-xs mb-muted">挂载项目任务：</span>
          <div className={styles.taskTagWrap}>
            {wsTasks.slice(0, 16).map((t) => {
              const active = mentionTasks.includes(t.id);
              return (
                <Tag
                  key={t.id}
                  color={active ? 'blue' : undefined}
                  className={styles.pointerTag}
                  onClick={() =>
                    setMentionTasks((prev) =>
                      prev.includes(t.id) ? prev.filter((x) => x !== t.id) : [...prev, t.id]
                    )
                  }
                >
                  @{t.id} {t.title.slice(0, 14)}
                </Tag>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );

  const historyListNode = (
    <div className="mb-stack-8">
      <Button block icon={<PlusOutlined />} onClick={startNewChat}>
        新建对话
      </Button>
      <Input
        size="small"
        allowClear
        prefix={<SearchOutlined className="mb-tertiary" />}
        placeholder="搜索历史对话..."
        value={historySearch}
        onChange={(e) => setHistorySearch(e.target.value)}
      />
      {filteredSessions.length === 0 ? (
        <div className={`mb-text-xs mb-muted ${styles.centerPad}`}>暂无历史对话</div>
      ) : (
        <div className={styles.historyScroll}>
          {filteredSessions.map((s) => {
            const active = s.id === activeChatId;
            return (
              <div
                key={s.id}
                onClick={() => selectSession(s)}
                className={
                  active ? `${styles.historyItem} ${styles.historyItemActive}` : styles.historyItem
                }
              >
                <div className="mb-row-between">
                  <span className="mb-text-xs mb-fw-600 mb-text mb-truncate">{s.title}</span>
                  <Popconfirm
                    title="删除这条本地对话记录？"
                    okText="删除"
                    cancelText="取消"
                    onConfirm={(e) => {
                      e?.stopPropagation();
                      deleteSession(s.id);
                    }}
                  >
                    <Button
                      size="small"
                      type="text"
                      danger
                      icon={<DeleteOutlined />}
                      onClick={(e) => e.stopPropagation()}
                    />
                  </Popconfirm>
                </div>
                <div className={`mb-row-between ${styles.mt4}`}>
                  <Space size={4}>
                    <Tag color={s.mode === 'agent' ? 'purple' : 'blue'} className={styles.m0}>
                      {s.mode.toUpperCase()}
                    </Tag>
                    {s.workspace && (
                      <span className="mb-text-xs mb-muted">{s.workspace}</span>
                    )}
                  </Space>
                  <RelativeTime value={s.updatedAt} />
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );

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

  const toggleWorkspaceFile = (relPath: string) => {
    setMentionFiles((prev) =>
      prev.includes(relPath) ? prev.filter((x) => x !== relPath) : [...prev, relPath]
    );
  };

  return (
    <div className="mb-stack-16">
      <PageHeader
        title="AI 聊天"
        description="SSE 实时流式输出 · 左侧项目文件树一键挂载 · 右侧功能工具卡片工作台"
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
            <Button icon={<PlusOutlined />} onClick={startNewChat}>
              新对话
            </Button>
            {messages.length > 0 && (
              <>
                <Button
                  icon={<CopyOutlined />}
                  onClick={() => {
                    const md = messages
                      .map(
                        (m) =>
                          `### ${m.role === 'user' ? 'User' : m.model || 'Assistant'}\n\n${m.content || ''}`
                      )
                      .join('\n\n---\n\n');
                    void navigator.clipboard?.writeText(md);
                    message.success(`已复制当前对话 Markdown（${messages.length} 条消息）`);
                  }}
                >
                  复制对话
                </Button>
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
          description={magpieError || '请确认本机 Magpie 已启动并在「系统设置 → Magpie 网关」配置正确地址。'}
        />
      )}

      <div className={styles.chatLayout}>
        {!isMobile && (
          <Card size="small" className={styles.w256Col}>
            <div className="mb-stack-8">
              <Segmented
                block
                size="small"
                value={leftTab}
                onChange={(v) => setLeftTab(v as 'files' | 'history')}
                options={[
                  {
                    label: (
                      <Space size={4}>
                        <FolderOutlined />
                        <span>项目文件</span>
                      </Space>
                    ),
                    value: 'files',
                  },
                  {
                    label: (
                      <Space size={4}>
                        <HistoryOutlined />
                        <span>历史 ({sessions.length})</span>
                      </Space>
                    ),
                    value: 'history',
                  },
                ]}
              />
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
          </Card>
        )}

        <div className={`mb-stack-12 ${styles.flex1}`}>
          <Card size="small">
            <div className="mb-row-between">
              <Space wrap size={8}>
                <Segmented
                  value={mode}
                  onChange={(v) => setMode(v as 'ask' | 'agent')}
                  options={[
                    { label: 'Ask（只读问答）', value: 'ask' },
                    { label: 'Agent（工具执行 + 审批门）', value: 'agent' },
                  ]}
                />
                <Select
                  placeholder="选择项目空间"
                  className={styles.w160}
                  value={workspace || undefined}
                  onChange={(v) => {
                    setWorkspace(v || '');
                    setMentionFiles([]);
                    setMentionTasks([]);
                  }}
                  suffixIcon={<FolderOutlined />}
                  options={workspaces.map((w) => ({ label: w.name, value: w.name }))}
                />
                <Select
                  showSearch
                  placeholder="选择 Magpie 模型 / 路由组"
                  className={styles.w240}
                  value={selectedModel || undefined}
                  onChange={setSelectedModel}
                  options={modelOptions}
                />
                <Tooltip title="后台刷新 Magpie 模型列表（失败保留旧列表，不覆盖当前已选模型）">
                  <Button
                    icon={<ReloadOutlined />}
                    loading={refreshingModels}
                    onClick={loadProviders}
                  />
                </Tooltip>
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
                      累计 {fmtTokens(sessionStats.totalTokens)} tok
                      {sessionStats.avgHitRate !== null
                        ? ` · 命中 ${(sessionStats.avgHitRate * 100).toFixed(0)}%`
                        : ''}
                      {sessionStats.totalCost > 0 ? ` · $${sessionStats.totalCost.toFixed(4)}` : ''}
                    </Tag>
                  </Tooltip>
                )}
              </Space>
            </div>
          </Card>

          <Card>
            <div className={styles.chatMessagesBody}>
              {messages.length === 0 ? (
                <div className={styles.chatWelcome}>
                  <div className={styles.chatWelcomeHead}>
                    <MessageOutlined className={styles.chatWelcomeIcon} />
                    <div className={`mb-section-title ${styles.mt8}`}>
                      开始新的 AI 协作对话
                    </div>
                    <div className={`mb-text-xs mb-muted ${styles.mt4}`}>
                      Ask 模式纯问答；Agent 模式自动执行只读工具，并在写文件或运行命令前弹出审批门。
                    </div>
                  </div>
                  <Row gutter={[12, 12]}>
                    {QUICK_PROMPTS.map((qp) => (
                      <Col xs={24} sm={12} key={qp.title}>
                        <Card
                          size="small"
                          className={styles.quickCard}
                          onClick={() => void sendMessage(qp.prompt, qp.mode)}
                        >
                          <div className={`mb-row ${styles.mb4}`}>
                            <Tag
                              color={qp.mode === 'agent' ? 'purple' : 'blue'}
                              className={styles.m0}
                            >
                              {qp.mode.toUpperCase()}
                            </Tag>
                            <span className="mb-text-sm mb-fw-600 mb-text">{qp.title}</span>
                          </div>
                          <div className="mb-text-xs mb-muted">{qp.prompt}</div>
                        </Card>
                      </Col>
                    ))}
                  </Row>
                </div>
              ) : (
                messages.map((m) => (
                  <div
                    key={m.id}
                    className={
                      m.role === 'user' ? styles.msgWrapUser : styles.msgWrapAssistant
                    }
                  >
                    <Card
                      size="small"
                      type={m.role === 'user' ? undefined : 'inner'}
                      title={
                        <Space size={6}>
                          {m.role === 'user' ? <UserOutlined /> : <RobotOutlined />}
                          <span>{m.role === 'user' ? '你' : m.model || 'AI 助手'}</span>
                          {m.mode && (
                            <Tag
                              color={m.mode === 'agent' ? 'purple' : 'blue'}
                              className={styles.m0}
                            >
                              {m.mode.toUpperCase()}
                            </Tag>
                          )}
                        </Space>
                      }
                      extra={
                        <Space size={4}>
                          {m.usage && (
                            <>
                              <Tag icon={<ThunderboltOutlined />} className={styles.m0}>
                                {fmtTokens(m.usage.all_tokens)} tok
                              </Tag>
                              {m.usage.hit_rate !== null && m.usage.hit_rate !== undefined && (
                                <Tag color="green" className={styles.m0}>
                                  命中 {(m.usage.hit_rate * 100).toFixed(1)}%
                                </Tag>
                              )}
                              {m.usage.duration_ms ? (
                                <span className="mb-text-xs mb-tertiary">
                                  {(m.usage.duration_ms / 1000).toFixed(1)}s
                                </span>
                              ) : null}
                            </>
                          )}
                          {m.role === 'assistant' && m.content && (
                            <Tooltip title="复制回复全文">
                              <Button
                                size="small"
                                type="text"
                                icon={<CopyOutlined />}
                                onClick={() => {
                                  navigator.clipboard?.writeText(m.content);
                                  message.success('已复制回复');
                                }}
                              />
                            </Tooltip>
                          )}
                          {m.role === 'user' && (
                            <Tooltip title="重新发送此消息">
                              <Button
                                size="small"
                                type="text"
                                disabled={sending}
                                icon={<RedoOutlined />}
                                onClick={() => void sendMessage(m.content, m.mode || mode, true)}
                              />
                            </Tooltip>
                          )}
                        </Space>
                      }
                    >
                      {m.mentions &&
                        (m.mentions.files.length > 0 || m.mentions.task_ids.length > 0) && (
                          <Space size={4} wrap className={styles.mb8}>
                            {m.mentions.files.map((f) => (
                              <Tag key={f} icon={<FileTextOutlined />} color="geekblue">
                                @{f}
                              </Tag>
                            ))}
                            {m.mentions.task_ids.map((t) => (
                              <Tag key={t} color="purple">
                                @{t}
                              </Tag>
                            ))}
                          </Space>
                        )}

                      {m.reasoning && (
                        <Collapse
                          size="small"
                          className={styles.mb8}
                          items={[
                            {
                              key: 'reasoning',
                              label: (
                                <Space size={6} className="mb-text-xs mb-muted">
                                  <BulbOutlined />
                                  <span>思考过程（{m.reasoning.length} 字）</span>
                                </Space>
                              ),
                              children: (
                                <div className={`mb-text-xs mb-muted ${styles.preWrapNoMargin}`}>
                                  {m.reasoning}
                                </div>
                              ),
                            },
                          ]}
                        />
                      )}

                      {m.executed_tools && m.executed_tools.length > 0 && (
                        <Collapse
                          size="small"
                          className={styles.mb8}
                          items={m.executed_tools.map((et, idx) => ({
                            key: `tool-${idx}`,
                            label: (
                              <Space size={6}>
                                <ToolOutlined className="mb-accent" />
                                <span className="mb-mono mb-text-xs">{et.tool_name}</span>
                                {et.auto_approved && (
                                  <Tag color="cyan" className={styles.m0}>
                                    只读自动放行
                                  </Tag>
                                )}
                              </Space>
                            ),
                            children: (
                              <div className="mb-stack-8">
                                {et.arguments && (
                                  <div>
                                    <div className="mb-text-xs mb-muted">参数：</div>
                                    <CodeBlock code={et.arguments} language="json" />
                                  </div>
                                )}
                                {et.preview && (
                                  <div>
                                    <div className="mb-text-xs mb-muted">返回预览：</div>
                                    <CodeBlock code={et.preview} language="text" />
                                  </div>
                                )}
                              </div>
                            ),
                          }))}
                        />
                      )}

                      {m.content &&
                        (m.role === 'assistant' ? (
                          <ChatMarkdown content={m.content} />
                        ) : (
                          <Typography.Paragraph className={styles.preWrapNoMargin}>
                            {m.content}
                          </Typography.Paragraph>
                        ))}

                      {m.pending_mode_upgrade && (
                        <Alert
                          className={styles.mt8}
                          type="info"
                          showIcon
                          message="助手请求切换到 Agent 模式"
                          description={m.pending_mode_upgrade.reason}
                          action={
                            <Button
                              size="small"
                              onClick={() => {
                                setMode('agent');
                                void sendMessage(
                                  m.pending_mode_upgrade!.original_prompt,
                                  'agent',
                                  true
                                );
                              }}
                            >
                              批准并切换重试
                            </Button>
                          }
                        />
                      )}

                      {m.pending_approval && (
                        <Alert
                          className={styles.mt8}
                          type="warning"
                          showIcon
                          icon={<SafetyCertificateOutlined />}
                          message={`审批门：助手请求执行 ${m.pending_approval.tool_name}`}
                          description={
                            <div className="mb-stack-8">
                              <div>{m.pending_approval.risk_note}</div>
                              <CodeBlock code={m.pending_approval.arguments} language="json" />
                              <Space>
                                <Button
                                  size="small"
                                  type="primary"
                                  icon={<CheckCircleOutlined />}
                                  onClick={() =>
                                    void handleApproveTool(m.id, m.pending_approval!, true)
                                  }
                                >
                                  批准执行
                                </Button>
                                <Button
                                  size="small"
                                  danger
                                  icon={<CloseCircleOutlined />}
                                  onClick={() =>
                                    void handleApproveTool(m.id, m.pending_approval!, false)
                                  }
                                >
                                  拒绝
                                </Button>
                              </Space>
                            </div>
                          }
                        />
                      )}
                    </Card>
                  </div>
                ))
              )}
              {sending && (
                <Space>
                  <Spin size="small" />
                  <Typography.Text type="secondary">
                    {streamingToolName
                      ? `正在执行只读工具 ${streamingToolName}...`
                      : '流式生成中...'}
                  </Typography.Text>
                </Space>
              )}
              <div ref={bottomRef} />
            </div>
          </Card>

          <Card size="small" className={styles.composerCard}>
            {inlineAtRange && (
              <div className={styles.atDropdown}>
                <div className={styles.atDropdownHead}>
                  <span className="mb-text-xs mb-muted">
                    @提及补全（↑↓ 切换，Enter / Tab 选中，Esc 关闭）
                  </span>
                  {loadingFiles && <Spin size="small" />}
                </div>
                {inlineCandidates.length === 0 ? (
                  <div className="mb-text-xs mb-muted">
                    {loadingFiles
                      ? '正在检索项目文件...'
                      : `未找到匹配「${inlineAtRange.query}」的文件或任务`}
                  </div>
                ) : (
                  inlineCandidates.map((item, idx) => {
                    const active = idx === inlineAtIndex;
                    return (
                      <div
                        key={`${item.kind}:${item.value}`}
                        onMouseEnter={() => setInlineAtIndex(idx)}
                        onMouseDown={(e) => {
                          e.preventDefault();
                          applyInlineCandidate(item);
                        }}
                        className={
                          active ? `${styles.atItem} ${styles.atItemActive}` : styles.atItem
                        }
                      >
                        <div className={`mb-row ${styles.flex1}`}>
                          <Tag
                            color={item.kind === 'file' ? 'geekblue' : 'purple'}
                            className={styles.m0}
                          >
                            {item.kind === 'file' ? '文件' : '任务'}
                          </Tag>
                          <span className="mb-mono mb-text-xs mb-text mb-truncate">
                            {item.label}
                          </span>
                        </div>
                        {item.sub && (
                          <span className={`mb-text-xs mb-tertiary mb-truncate ${styles.maxW180}`}>
                            {item.sub}
                          </span>
                        )}
                      </div>
                    );
                  })
                )}
              </div>
            )}

            <div className="mb-stack-8">
              {(mentionFiles.length > 0 || mentionTasks.length > 0) && (
                <Space size={4} wrap>
                  {mentionFiles.map((f) => (
                    <Tag
                      key={f}
                      closable
                      color="geekblue"
                      onClose={() => setMentionFiles((p) => p.filter((x) => x !== f))}
                    >
                      @{f}
                    </Tag>
                  ))}
                  {mentionTasks.map((t) => (
                    <Tag
                      key={t}
                      closable
                      color="purple"
                      onClose={() => setMentionTasks((p) => p.filter((x) => x !== t))}
                    >
                      @{t}
                    </Tag>
                  ))}
                </Space>
              )}
              <Space.Compact className={styles.fullWidth}>
                <Popover content={mentionPopover} trigger="click" placement="topLeft">
                  <Button icon={<FileTextOutlined />}>@提及</Button>
                </Popover>
                <Input.TextArea
                  ref={textareaRef}
                  autoSize={{ minRows: 1, maxRows: 5 }}
                  placeholder="输入消息（键入 @ 自动搜索补全项目文件/任务；Enter 发送，Shift+Enter 换行）"
                  value={inputText}
                  onChange={(e) => {
                    const val = e.target.value;
                    setInputText(val);
                    detectInlineAt(val, e.target.selectionStart);
                  }}
                  onClick={(e) => {
                    const target = e.target as HTMLTextAreaElement;
                    detectInlineAt(target.value, target.selectionStart);
                  }}
                  onKeyDown={(e) => {
                    if (inlineAtRange && inlineCandidates.length > 0) {
                      if (e.key === 'ArrowDown') {
                        e.preventDefault();
                        setInlineAtIndex((i) => (i + 1) % inlineCandidates.length);
                        return;
                      }
                      if (e.key === 'ArrowUp') {
                        e.preventDefault();
                        setInlineAtIndex(
                          (i) => (i - 1 + inlineCandidates.length) % inlineCandidates.length
                        );
                        return;
                      }
                      if (
                        (e.key === 'Enter' || e.key === 'Tab') &&
                        !e.nativeEvent.isComposing &&
                        e.keyCode !== 229
                      ) {
                        e.preventDefault();
                        applyInlineCandidate(
                          inlineCandidates[inlineAtIndex] || inlineCandidates[0]
                        );
                        return;
                      }
                      if (e.key === 'Escape') {
                        e.preventDefault();
                        setInlineAtRange(null);
                        return;
                      }
                    }
                    if (
                      e.key === 'Enter' &&
                      !e.shiftKey &&
                      !e.nativeEvent.isComposing &&
                      e.keyCode !== 229
                    ) {
                      e.preventDefault();
                      setInlineAtRange(null);
                      void sendMessage();
                    }
                  }}
                />
                {sending ? (
                  <Button danger icon={<StopOutlined />} onClick={handleStopSending}>
                    停止
                  </Button>
                ) : (
                  <Button
                    type="primary"
                    icon={<SendOutlined />}
                    onClick={() => void sendMessage()}
                  >
                    发送
                  </Button>
                )}
              </Space.Compact>
              <div className="mb-row-between">
                <span className="mb-text-xs mb-muted">
                  Enter 发送 · Shift+Enter 换行 · 键入 @ 提及项目文件或任务
                </span>
                <div className="mb-row">
                  {inputText.length > 0 && (
                    <span className="mb-text-xs mb-muted mb-mono">{inputText.length} 字</span>
                  )}
                  {messages.length > 3 && (
                    <Button
                      size="small"
                      type="text"
                      onClick={() => bottomRef.current?.scrollIntoView({ behavior: 'smooth' })}
                    >
                      滚动到底部
                    </Button>
                  )}
                </div>
              </div>
            </div>
          </Card>
        </div>

        {!isMobile && showRightPanel && (
          <div className={styles.w268Col}>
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
          </div>
        )}
      </div>

      <Drawer
        title="项目文件与历史对话"
        open={historyDrawerOpen}
        onClose={() => setHistoryDrawerOpen(false)}
        placement="left"
        width={300}
      >
        <div className="mb-stack-8">
          <Segmented
            block
            size="small"
            value={leftTab}
            onChange={(v) => setLeftTab(v as 'files' | 'history')}
            options={[
              { label: '项目文件', value: 'files' },
              { label: `历史 (${sessions.length})`, value: 'history' },
            ]}
          />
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
      </Drawer>

      <Drawer
        title="功能工具与上下文"
        open={rightDrawerOpen}
        onClose={() => setRightDrawerOpen(false)}
        placement="right"
        width={300}
      >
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
        />
      </Drawer>

      <Modal
        title="本机自定义指令（Custom Instructions）"
        open={instModalOpen}
        onCancel={() => setInstModalOpen(false)}
        onOk={handleSaveInstructions}
        confirmLoading={savingInst}
        okText="保存"
        cancelText="取消"
      >
        <div className="mb-stack-8">
          <Alert
            type="info"
            showIcon
            message="指令仅保存在本机并附带在 Ask / Agent 系统提示词中，不会改变工具权限或审批门规则，请勿填写密钥或密码。"
          />
          <Input.TextArea
            rows={4}
            maxLength={512}
            showCount
            placeholder="例如：优先用中文简洁回答，先给结论再列要点；修改代码前先说明影响范围。（Ctrl/Cmd+Enter 保存）"
            value={instDraft}
            onChange={(e) => setInstDraft(e.target.value)}
            onKeyDown={(e) => {
              if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && !savingInst) {
                e.preventDefault();
                void handleSaveInstructions();
              }
            }}
          />
        </div>
      </Modal>
    </div>
  );
}
