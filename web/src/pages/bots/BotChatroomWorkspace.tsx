import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Button, Drawer, Input, Popconfirm, Segmented, Select, Switch, Tag, Tooltip, message } from 'antd';
import type { TextAreaRef } from 'antd/es/input/TextArea';
import {
  BookOutlined,
  CheckOutlined,
  ClockCircleOutlined,
  CodeOutlined,
  CopyOutlined,
  DeleteOutlined,
  EditOutlined,
  ExportOutlined,
  PlusOutlined,
  RedoOutlined,
  ReloadOutlined,
  RobotOutlined,
  SearchOutlined,
  SendOutlined,
  SettingOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import {
  AuditRecord,
  InflightRequestItem,
  InflightResponse,
  SnapshotDiffResponse,
  SnapshotItem,
  WorkspaceItem,
  apiFetch,
} from '../../api';
import type { ActiveDispatchCount } from '../../components/BotControlDiagram';
import { RelativeTime, StatusChip } from '../../components/ui';
import { SnapshotDiffDrawer } from '../audit/SnapshotDiffDrawer';
import { TaskEditorDrawer } from '../workspaces/TaskEditorDrawer';
import type { TaskPriority, TaskStatus } from '../workspaces/taskTypes';
import {
  SIMPLE_TEMPLATE_COPY,
  type AIAccountOption,
  type BotBlueprintItem,
  type BotTemplateItem,
  type CliWorkerItem,
} from './botFactoryTypes';
import {
  BotDispatchDetailDrawer,
  type GroupedBotDispatch,
  formatDurationMs,
  getDispatchStatusMeta,
} from './BotDispatchDetailDrawer';
import styles from './BotChatroomWorkspace.module.css';

export interface BotDispatchMessageItem {
  id: number;
  dispatch_id: string;
  workspace: string;
  bot_id: string;
  bot_name: string;
  stage: string;
  sender: string;
  content: string;
  status: string;
  task_id?: string;
  parent_dispatch_id?: string;
  created_at: string;
}

interface PendingQuestionItem {
  id: string;
  workspace: string;
  task_id: string;
  source_agent: string;
  question: string;
  options: string[];
  status: string;
  created_at: string;
}

const QUICK_PROMPTS_BY_ROLE: Record<string, string[]> = {
  workflow_review_fix: [
    '审查最近变更，修复高优缺陷并跑测试提交',
    '排查核心模块边界漏洞与错误处理缺失',
    '检查编译警告、死代码与类型隐患并清理',
  ],
  workflow_perf: [
    '定位最耗时的渲染或查询瓶颈并重构优化',
    '减少重复请求与大体积依赖，对比验证效果',
  ],
  workflow_ui: [
    '统一排版层级、间距与交互反馈，提升高级感',
    '排查移动端与窄屏布局溢出并优化细节',
  ],
  workflow_root_cause: [
    '结合最新日志与提交定位根因，最小修复并补回归测试',
    '排查偶发超时或状态不同步问题并彻底根治',
  ],
  default: [
    '全面审查核心代码，修复高优问题并跑通测试',
    '排查最近异常根因并做最小干净修复',
    '补齐关键路径单元测试并验证构建通过',
  ],
};

interface Props {
  workspaces: WorkspaceItem[];
  selectedWs: string;
  onSelectWs: (ws: string) => void;
  bots: BotBlueprintItem[];
  templates?: BotTemplateItem[];
  workers: CliWorkerItem[];
  roomActivity?: Record<string, string>;
  roomActiveCounts?: Record<string, ActiveDispatchCount>;
  botActiveCounts?: Record<string, ActiveDispatchCount>;
  accountConnected?: boolean;
  selectedAccount: AIAccountOption | null;
  mcpMention: string;
  onOpenNewBot: (workspaceName: string) => void;
  onEditBot: (bot: BotBlueprintItem) => void;
  onOpenSettings: (tab?: 'bots' | 'schedule' | 'diagnostics' | 'cards') => void;
  onRefreshBots: () => void;
}

function sanitizeWsWakeToken(workspace: string): string {
  const raw = workspace.trim();
  if (!raw || raw === '__global__') {
    return 'McpHomeWake_global';
  }
  const clean = raw.replace(/[^A-Za-z0-9]/g, '_').replace(/^_+|_+$/g, '');
  return clean ? `McpHomeWake_${clean}` : 'McpHomeWake_global';
}

export function BotChatroomWorkspace({
  workspaces,
  selectedWs,
  onSelectWs,
  bots,
  templates = [],
  workers,
  roomActivity = {},
  roomActiveCounts = {},
  botActiveCounts = {},
  accountConnected = false,
  selectedAccount,
  mcpMention,
  onOpenNewBot,
  onEditBot,
  onOpenSettings,
  onRefreshBots,
}: Props) {
  const [viewMode, setViewMode] = useState<'project' | 'bot'>(() => {
    try {
      return window.localStorage.getItem('mcp_bot_chatroom_view_mode') === 'bot'
        ? 'bot'
        : 'project';
    } catch {
      return 'project';
    }
  });
  const handleChangeViewMode = (next: 'project' | 'bot') => {
    setViewMode(next);
    try {
      window.localStorage.setItem('mcp_bot_chatroom_view_mode', next);
    } catch {
      // ignore storage quota errors
    }
  };
  const [sidebarQuery, setSidebarQuery] = useState('');
  const [statusFilter, setStatusFilter] = useState<'all' | 'active' | 'done' | 'failed'>('all');
  const [feedQuery, setFeedQuery] = useState('');
  const [selectedBotId, setSelectedBotId] = useState<string>('');
  const [botModeTargetWsList, setBotModeTargetWsList] = useState<string[]>([]);
  const [replyToTask, setReplyToTask] = useState<{ taskId: string; workspace: string } | null>(null);
  const [localActivity, setLocalActivity] = useState<Record<string, string>>({});
  const [feedFilter, setFeedFilter] = useState<'all' | 'messages' | 'workers'>('all');
  const [messages, setMessages] = useState<BotDispatchMessageItem[]>([]);
  const [loadingMsgs, setLoadingMsgs] = useState(false);
  const [nudging, setNudging] = useState(false);
  const [targetBotId, setTargetBotId] = useState<string>('');
  const [draftMap, setDraftMap] = useState<Record<string, string>>({});
  const activeDraftKey = viewMode === 'bot' ? `bot:${selectedBotId}` : `ws:${selectedWs}`;
  const draft = draftMap[activeDraftKey] || '';
  const setDraft = (val: string) =>
    setDraftMap((prev) => ({ ...prev, [activeDraftKey]: val }));
  const [sendWakeEmail, setSendWakeEmail] = useState(true);
  const [sending, setSending] = useState(false);
  const [copiedRoomPrompt, setCopiedRoomPrompt] = useState(false);
  const composerInputRef = useRef<TextAreaRef | null>(null);
  const focusComposer = useCallback(() => {
    window.setTimeout(() => {
      composerInputRef.current?.focus();
    }, 30);
  }, []);

  // Embedded TaskEditorDrawer + SnapshotDiffDrawer so Bot Factory shows full task details & file diffs
  const [taskDrawerOpen, setTaskDrawerOpen] = useState(false);
  const [editingTask, setEditingTask] = useState<{ workspace: string; id: string } | null>(null);
  const [taskTitle, setTaskTitle] = useState('');
  const [taskStatus, setTaskStatus] = useState<TaskStatus>('todo');
  const [taskPriority, setTaskPriority] = useState<TaskPriority>('medium');
  const [taskBranch, setTaskBranch] = useState('');
  const [taskBody, setTaskBody] = useState('');
  const [taskNote, setTaskNote] = useState('');
  const [savingTask, setSavingTask] = useState(false);
  const [taskSnapshots, setTaskSnapshots] = useState<SnapshotItem[]>([]);
  const [taskSnapshotsLoading, setTaskSnapshotsLoading] = useState(false);
  const [diffOpen, setDiffOpen] = useState(false);
  const [diffLoading, setDiffLoading] = useState(false);
  const [diffData, setDiffData] = useState<SnapshotDiffResponse | null>(null);
  const [liveInflight, setLiveInflight] = useState<InflightRequestItem | null>(null);
  const [recentAudit, setRecentAudit] = useState<AuditRecord | null>(null);
  const [nowTick, setNowTick] = useState(() => Date.now());
  const [detailDispatchId, setDetailDispatchId] = useState<string | null>(null);
  const [resendingId, setResendingId] = useState<string | null>(null);
  const [pendingQuestions, setPendingQuestions] = useState<PendingQuestionItem[]>([]);
  const [questionReplies, setQuestionReplies] = useState<Record<string, string>>({});
  const [answeringQId, setAnsweringQId] = useState<string | null>(null);
  const [memoryDrawerOpen, setMemoryDrawerOpen] = useState(false);
  const [memoryDraft, setMemoryDraft] = useState('');
  const [savingMemory, setSavingMemory] = useState(false);

  const feedRef = useRef<HTMLDivElement | null>(null);
  const didAutoSelectRef = useRef(false);
  const requestSeqRef = useRef(0);
  const shouldScrollBottomRef = useRef(true);

  const openTaskDrawer = async (workspace: string, taskId: string) => {
    if (!workspace || !taskId) return;
    try {
      setTaskSnapshotsLoading(true);
      const [resp, snapRes] = await Promise.all([
        apiFetch<{
          task?: {
            id: string;
            title: string;
            status: string;
            priority: string;
            branch?: string;
            body?: string;
          };
          id?: string;
          title?: string;
          status?: string;
          priority?: string;
          branch?: string;
          body?: string;
        }>(
          `/api/admin/workspaces/${encodeURIComponent(workspace)}/tasks/${encodeURIComponent(taskId)}`
        ),
        apiFetch<{ snapshots?: SnapshotItem[] }>(
          `/api/admin/workspaces/${encodeURIComponent(workspace)}/tasks/${encodeURIComponent(taskId)}/snapshots`
        ).catch(() => ({ snapshots: [] as SnapshotItem[] })),
      ]);
      const detail = resp.task || resp;
      setEditingTask({ workspace, id: detail.id || taskId });
      setTaskTitle(detail.title || '');
      setTaskStatus((detail.status as TaskStatus) || 'todo');
      setTaskPriority((detail.priority as TaskPriority) || 'medium');
      setTaskBranch(detail.branch || '');
      setTaskBody(detail.body || '');
      setTaskNote('');
      setTaskSnapshots(Array.isArray(snapRes.snapshots) ? snapRes.snapshots : []);
      setTaskDrawerOpen(true);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : `读取任务 ${taskId} 失败`);
    } finally {
      setTaskSnapshotsLoading(false);
    }
  };

  const handleOpenSnapshotDiff = async (snapId: number) => {
    setDiffOpen(true);
    setDiffLoading(true);
    setDiffData(null);
    try {
      const res = await apiFetch<SnapshotDiffResponse>(`/api/admin/snapshots/${snapId}/diff`);
      setDiffData(res);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '加载文件 Diff 失败');
    } finally {
      setDiffLoading(false);
    }
  };

  const handleSaveTaskDrawer = async () => {
    if (!editingTask) return;
    setSavingTask(true);
    try {
      await apiFetch(
        `/api/admin/workspaces/${encodeURIComponent(editingTask.workspace)}/tasks/${encodeURIComponent(editingTask.id)}`,
        {
          method: 'PUT',
          body: JSON.stringify({
            title: taskTitle,
            status: taskStatus,
            priority: taskPriority,
            branch: taskBranch,
            body: taskBody,
            progress_note: taskNote.trim() || undefined,
          }),
        }
      );
      message.success(`已保存任务 ${editingTask.id}`);
      setTaskNote('');
      setTaskDrawerOpen(false);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存任务失败');
    } finally {
      setSavingTask(false);
    }
  };

  const mergedActivity = useMemo(
    () => ({ ...roomActivity, ...localActivity }),
    [roomActivity, localActivity]
  );

  const channelOptions = useMemo(() => {
    const wsList = workspaces.map((w) => {
      const counts = roomActiveCounts[w.name];
      const activeScore = counts ? counts.running * 100 + counts.waiting * 10 + counts.queued : 0;
      return {
        key: w.name,
        label: w.name,
        aliases: w.aliases || [],
        wsValue: w.name,
        lastAt: mergedActivity[w.name] || '',
        activeScore,
      };
    });
    wsList.sort((a, b) => {
      if (b.activeScore !== a.activeScore) return b.activeScore - a.activeScore;
      const ta = a.lastAt ? Date.parse(a.lastAt) || 0 : 0;
      const tb = b.lastAt ? Date.parse(b.lastAt) || 0 : 0;
      if (tb !== ta) return tb - ta;
      return 0;
    });
    return [
      {
        key: '__global__',
        label: '全局主机值班室',
        aliases: ['global', '全局'],
        wsValue: '',
        lastAt: mergedActivity.__global__ || '',
        activeScore: 0,
      },
      ...wsList,
    ];
  }, [workspaces, mergedActivity, roomActiveCounts]);

  const filteredChannelOptions = useMemo(() => {
    const q = sidebarQuery.trim().toLowerCase();
    if (!q) return channelOptions;
    return channelOptions.filter(
      (ch) =>
        ch.label.toLowerCase().includes(q) ||
        ch.aliases.some((a) => a.toLowerCase().includes(q))
    );
  }, [channelOptions, sidebarQuery]);

  type SidebarBotEntry =
    | { kind: 'bot'; key: string; bot: BotBlueprintItem }
    | { kind: 'preset'; key: string; tpl: BotTemplateItem; title: string };

  const sidebarBotEntries = useMemo<SidebarBotEntry[]>(() => {
    const existingRoles = new Set(bots.map((b) => b.role));
    const sortedExisting: SidebarBotEntry[] = [...bots]
      .sort((a, b) => {
        const aw = a.bot_kind === 'workflow' ? 0 : 1;
        const bw = b.bot_kind === 'workflow' ? 0 : 1;
        if (aw !== bw) return aw - bw;
        const as = a.status === 'active' ? 0 : 1;
        const bs = b.status === 'active' ? 0 : 1;
        return as - bs;
      })
      .map((bot) => ({ kind: 'bot', key: bot.id, bot }));
    const presetEntries: SidebarBotEntry[] = templates
      .filter((t) => t.bot_kind === 'workflow' && !existingRoles.has(t.role))
      .map((tpl) => ({
        kind: 'preset',
        key: `tpl:${tpl.id}`,
        tpl,
        title: SIMPLE_TEMPLATE_COPY[tpl.id]?.title || tpl.name,
      }));
    return [...sortedExisting, ...presetEntries];
  }, [bots, templates]);

  const filteredSidebarBotEntries = useMemo(() => {
    const q = sidebarQuery.trim().toLowerCase();
    if (!q) return sidebarBotEntries;
    return sidebarBotEntries.filter((entry) => {
      if (entry.kind === 'preset') {
        return (
          entry.title.toLowerCase().includes(q) ||
          entry.tpl.name.toLowerCase().includes(q) ||
          entry.tpl.summary.toLowerCase().includes(q)
        );
      }
      return (
        entry.bot.name.toLowerCase().includes(q) ||
        entry.bot.id.toLowerCase().includes(q) ||
        (entry.bot.workspace || '').toLowerCase().includes(q)
      );
    });
  }, [sidebarBotEntries, sidebarQuery]);

  useEffect(() => {
    if (viewMode === 'bot' && sidebarBotEntries.length > 0) {
      if (!sidebarBotEntries.some((e) => e.key === selectedBotId)) {
        setSelectedBotId(sidebarBotEntries[0].key);
      }
    }
  }, [viewMode, sidebarBotEntries, selectedBotId]);

  const activeBotEntry = useMemo(
    () => sidebarBotEntries.find((e) => e.key === selectedBotId) || null,
    [sidebarBotEntries, selectedBotId]
  );

  const activeBotInBotMode = activeBotEntry?.kind === 'bot' ? activeBotEntry.bot : null;
  const activePresetInBotMode = activeBotEntry?.kind === 'preset' ? activeBotEntry.tpl : null;

  useEffect(() => {
    if (didAutoSelectRef.current || workspaces.length === 0) return;
    didAutoSelectRef.current = true;
    if (selectedWs === '__global__') {
      const hasGlobalBot = bots.some((b) => !b.workspace.trim() && b.status === 'active');
      if (!hasGlobalBot) {
        const firstActiveWs = workspaces.find((w) =>
          bots.some((b) => b.workspace === w.name && b.status === 'active')
        );
        if (firstActiveWs) {
          onSelectWs(firstActiveWs.name);
        }
      }
    }
  }, [workspaces, bots, selectedWs, onSelectWs]);

  const roomBots = useMemo(() => {
    const wantWs = selectedWs === '__global__' ? '' : selectedWs;
    return bots.filter(
      (b) => b.bot_kind === 'workflow' || (b.workspace || '').trim() === wantWs
    );
  }, [bots, selectedWs]);

  const roomPatrolBots = useMemo(() => {
    const wantWs = selectedWs === '__global__' ? '' : selectedWs;
    return bots.filter(
      (b) => b.bot_kind !== 'workflow' && (b.workspace || '').trim() === wantWs
    );
  }, [bots, selectedWs]);

  const activeRoomBots = useMemo(
    () => roomBots.filter((b) => b.status === 'active'),
    [roomBots]
  );

  useEffect(() => {
    if (activeRoomBots.length > 0) {
      if (!activeRoomBots.some((b) => b.id === targetBotId)) {
        setTargetBotId(activeRoomBots[0].id);
      }
    } else if (roomBots.length > 0) {
      if (!roomBots.some((b) => b.id === targetBotId)) {
        setTargetBotId(roomBots[0].id);
      }
    } else {
      setTargetBotId('');
    }
  }, [activeRoomBots, roomBots, targetBotId]);

  const loadMessages = useCallback(
    async (silent = false) => {
      const seq = ++requestSeqRef.current;
      if (!silent) setLoadingMsgs(true);
      try {
        if (viewMode === 'bot' && selectedBotId.startsWith('tpl:')) {
          setMessages([]);
          return;
        }
        const query =
          viewMode === 'bot' && selectedBotId
            ? `/api/admin/bots/messages?workspace=*&bot_id=${encodeURIComponent(selectedBotId)}&limit=100`
            : `/api/admin/bots/messages?workspace=${encodeURIComponent(selectedWs)}&limit=100`;
        const res = await apiFetch<{ items: BotDispatchMessageItem[] }>(query);
        if (seq !== requestSeqRef.current) return;
        const el = feedRef.current;
        if (el) {
          const nearBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 120;
          if (nearBottom) {
            shouldScrollBottomRef.current = true;
          }
        }
        setMessages(Array.isArray(res.items) ? res.items : []);
      } catch {
        // ignore transient polling errors
      } finally {
        if (!silent && seq === requestSeqRef.current) setLoadingMsgs(false);
      }
    },
    [selectedWs, viewMode, selectedBotId]
  );

  const loadPendingQuestions = useCallback(async () => {
    try {
      const res = await apiFetch<{ items?: PendingQuestionItem[] }>(
        '/api/admin/questions?status=pending&limit=20'
      );
      setPendingQuestions(Array.isArray(res.items) ? res.items : []);
    } catch {
      // ignore transient polling errors
    }
  }, []);

  useEffect(() => {
    setMessages([]);
    shouldScrollBottomRef.current = true;
    void loadMessages();
    void loadPendingQuestions();
    const timer = window.setInterval(() => {
      void loadMessages(true);
      void loadPendingQuestions();
    }, 10_000);
    return () => window.clearInterval(timer);
  }, [loadMessages, loadPendingQuestions]);

  const visiblePendingQuestions = useMemo(() => {
    if (viewMode === 'bot' || selectedWs === '__global__') {
      return pendingQuestions;
    }
    return pendingQuestions.filter(
      (q) => !q.workspace || q.workspace === selectedWs
    );
  }, [pendingQuestions, viewMode, selectedWs]);

  const handleAnswerQuestion = async (qId: string, answerText: string) => {
    const trimmed = answerText.trim();
    if (!trimmed) {
      message.warning('请输入回复内容或直接点击选项');
      return;
    }
    setAnsweringQId(qId);
    try {
      await apiFetch(`/api/admin/questions/${encodeURIComponent(qId)}/answer`, {
        method: 'POST',
        body: JSON.stringify({ answer: trimmed }),
      });
      message.success(`已回复 ${qId}，Bot 下次巡检/接单将立即采用你的决定`);
      setQuestionReplies((prev) => {
        const next = { ...prev };
        delete next[qId];
        return next;
      });
      await loadPendingQuestions();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '回复失败');
    } finally {
      setAnsweringQId(null);
    }
  };

  const handleCancelQuestion = async (qId: string) => {
    setAnsweringQId(qId);
    try {
      await apiFetch(`/api/admin/questions/${encodeURIComponent(qId)}/cancel`, {
        method: 'POST',
      });
      message.success(`已忽略提问 ${qId}`);
      await loadPendingQuestions();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '操作失败');
    } finally {
      setAnsweringQId(null);
    }
  };

  const openMemoryDrawer = () => {
    if (!activeBotInBotMode) return;
    setMemoryDraft(activeBotInBotMode.memory_notes || '');
    setMemoryDrawerOpen(true);
  };

  const handleSaveMemory = async () => {
    if (!activeBotInBotMode) return;
    setSavingMemory(true);
    try {
      await apiFetch('/api/admin/bots', {
        method: 'POST',
        body: JSON.stringify({
          bot_id: activeBotInBotMode.id,
          memory_notes: memoryDraft,
        }),
      });
      message.success(`已更新「${activeBotInBotMode.name}」的持久记忆`);
      setMemoryDrawerOpen(false);
      onRefreshBots();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存记忆失败');
    } finally {
      setSavingMemory(false);
    }
  };

  const roomWorkers = useMemo(() => {
    if (viewMode === 'bot') return [];
    const wantWs = selectedWs === '__global__' ? '' : selectedWs;
    return workers.filter((w) => {
      if (!wantWs) return true;
      return (w.workspace || '').trim() === wantWs;
    });
  }, [workers, selectedWs, viewMode]);

  const groupedDispatches = useMemo<GroupedBotDispatch[]>(() => {
    const map = new Map<string, BotDispatchMessageItem[]>();
    for (const m of messages) {
      const key = m.dispatch_id || `msg-${m.id}`;
      const list = map.get(key);
      if (list) {
        list.push(m);
      } else {
        map.set(key, [m]);
      }
    }
    const result: GroupedBotDispatch[] = [];
    for (const [dispatchId, rawEvents] of map.entries()) {
      const events = [...rawEvents].sort((a, b) => {
        const ta = Date.parse(a.created_at) || 0;
        const tb = Date.parse(b.created_at) || 0;
        if (ta !== tb) return ta - tb;
        return a.id - b.id;
      });
      const first = events[0];
      const latest = events[events.length - 1];
      const userEv = events.find((e) => e.stage === 'user_task') || first;
      const taskId = events.find((e) => e.task_id)?.task_id || '';
      const parentDispatchId = events.find((e) => e.parent_dispatch_id)?.parent_dispatch_id || '';
      const botId = events.find((e) => e.bot_id)?.bot_id || first.bot_id || '';
      const botName = events.find((e) => e.bot_name)?.bot_name || first.bot_name || botId;
      const workspace = events.find((e) => e.workspace)?.workspace || '__global__';

      let latestStatus = userEv.status || latest.status || latest.stage;
      if (
        latest.stage === 'done' ||
        latest.stage === 'failed' ||
        latest.stage === 'cancelled' ||
        latest.stage === 'working' ||
        latest.stage === 'received' ||
        latest.stage === 'mail_sent' ||
        latest.stage === 'queued'
      ) {
        latestStatus = latest.stage;
      }
      if (userEv.status === 'cancelled') {
        latestStatus = 'cancelled';
      }

      const terminalEv = [...events]
        .reverse()
        .find((e) => e.stage === 'done' || e.stage === 'failed' || e.stage === 'working');
      const latestSummary = (terminalEv?.content || userEv.content || latest.content || '').trim();

      result.push({
        dispatchId,
        workspace,
        botId,
        botName,
        taskId,
        parentDispatchId,
        promptContent: userEv.content || '',
        latestStage: latest.stage,
        latestStatus,
        latestSummary,
        createdAt: first.created_at,
        updatedAt: latest.created_at,
        events,
      });
    }
    result.sort((a, b) => (Date.parse(b.createdAt) || 0) - (Date.parse(a.createdAt) || 0));
    return result;
  }, [messages]);

  const activeDetailDispatch = useMemo(
    () => (detailDispatchId ? groupedDispatches.find((d) => d.dispatchId === detailDispatchId) || null : null),
    [detailDispatchId, groupedDispatches]
  );

  const dispatchStatusCounts = useMemo(() => {
    let active = 0;
    let done = 0;
    let failed = 0;
    for (const d of groupedDispatches) {
      if (
        d.latestStatus === 'pending' ||
        d.latestStatus === 'mail_sent' ||
        d.latestStatus === 'queued' ||
        d.latestStatus === 'received' ||
        d.latestStatus === 'working'
      ) {
        active += 1;
      } else if (d.latestStatus === 'done') {
        done += 1;
      } else if (d.latestStatus === 'failed' || d.latestStatus === 'cancelled') {
        failed += 1;
      }
    }
    return { all: groupedDispatches.length, active, done, failed };
  }, [groupedDispatches]);

  const filteredDispatches = useMemo(() => {
    const q = feedQuery.trim().toLowerCase();
    return groupedDispatches.filter((d) => {
      if (statusFilter === 'active') {
        if (
          d.latestStatus !== 'pending' &&
          d.latestStatus !== 'mail_sent' &&
          d.latestStatus !== 'queued' &&
          d.latestStatus !== 'received' &&
          d.latestStatus !== 'working'
        ) {
          return false;
        }
      } else if (statusFilter === 'done') {
        if (d.latestStatus !== 'done') return false;
      } else if (statusFilter === 'failed') {
        if (d.latestStatus !== 'failed' && d.latestStatus !== 'cancelled') return false;
      }
      if (!q) return true;
      return (
        d.dispatchId.toLowerCase().includes(q) ||
        d.workspace.toLowerCase().includes(q) ||
        d.botName.toLowerCase().includes(q) ||
        d.taskId.toLowerCase().includes(q) ||
        d.promptContent.toLowerCase().includes(q) ||
        d.latestSummary.toLowerCase().includes(q)
      );
    });
  }, [groupedDispatches, statusFilter, feedQuery]);

  const activeQuickPrompts = useMemo(() => {
    const role =
      viewMode === 'bot'
        ? activeBotInBotMode?.role || activePresetInBotMode?.role || ''
        : roomBots.find((b) => b.id === targetBotId)?.role || '';
    return QUICK_PROMPTS_BY_ROLE[role] || QUICK_PROMPTS_BY_ROLE.default;
  }, [viewMode, activeBotInBotMode, activePresetInBotMode, roomBots, targetBotId]);

  useEffect(() => {
    if (feedRef.current && shouldScrollBottomRef.current) {
      feedRef.current.scrollTop = 0;
      shouldScrollBottomRef.current = false;
    }
  }, [groupedDispatches, roomWorkers, viewMode]);

  const resolveWorkspaceFromInput = (text: string): string => {
    if (botModeTargetWsList.length > 0) return botModeTargetWsList[0];
    const lower = text.trim().toLowerCase();
    if (!lower) return '__global__';
    // 1) Exact match on workspace name or alias first
    for (const w of workspaces) {
      if (lower === w.name.toLowerCase()) return w.name;
      if (w.aliases?.some((a) => lower === a.toLowerCase())) return w.name;
    }
    // 2) Longest-first substring match so shorter aliases never shadow longer workspace names
    const candidates: Array<{ token: string; wsName: string }> = [];
    for (const w of workspaces) {
      candidates.push({ token: w.name.toLowerCase(), wsName: w.name });
      for (const a of w.aliases || []) {
        if (a.trim()) candidates.push({ token: a.trim().toLowerCase(), wsName: w.name });
      }
    }
    candidates.sort((a, b) => b.token.length - a.token.length);
    for (const c of candidates) {
      if (c.token && lower.includes(c.token)) {
        return c.wsName;
      }
    }
    return '__global__';
  };

  const handleDispatch = async () => {
    const rawText = draft.trim();
    const isBotMode = viewMode === 'bot' && Boolean(activeBotEntry);
    if (!rawText && !(isBotMode && botModeTargetWsList.length > 0)) {
      message.warning(
        isBotMode
          ? '请输入项目名或任务内容（或在上方选择目标项目）'
          : '请输入要下发给 Bot 的任务内容'
      );
      return;
    }
    const targetWorkspaces: string[] = replyToTask?.workspace
      ? [replyToTask.workspace]
      : isBotMode
        ? botModeTargetWsList.length > 0
          ? botModeTargetWsList
          : [resolveWorkspaceFromInput(rawText)]
        : [selectedWs];

    const activeName =
      activeBotInBotMode?.name ||
      (activePresetInBotMode
        ? SIMPLE_TEMPLATE_COPY[activePresetInBotMode.id]?.title || activePresetInBotMode.name
        : '预设流程');

    setSending(true);
    try {
      let dispatchBot = isBotMode && activeBotInBotMode ? activeBotInBotMode.id : targetBotId;
      // Zero-friction auto-activation when user dispatches directly to an uncreated workflow preset
      if (isBotMode && activePresetInBotMode) {
        const ownerVal =
          selectedAccount && selectedAccount.key !== '__legacy__' ? selectedAccount.key : '';
        const created = await apiFetch<{ bot: BotBlueprintItem }>('/api/admin/bots', {
          method: 'POST',
          body: JSON.stringify({
            template_id: activePresetInBotMode.id,
            name: activeName,
            workspace: '',
            owner_account: ownerVal,
            bot_kind: 'workflow',
            cooldown_mins: 0,
          }),
        });
        if (created?.bot?.id) {
          dispatchBot = created.bot.id;
          setSelectedBotId(created.bot.id);
        }
      }

      const dispatchedIds: string[] = [];
      const failedWs: string[] = [];
      let queuedCount = 0;
      let lastMailDetail = '';
      let lastTaskId = '';
      const activityUpdates: Record<string, string> = {};
      const nowIso = new Date().toISOString();

      for (const ws of targetWorkspaces) {
        const finalContent =
          rawText || `请对项目「${ws}」执行「${activeName}」全流程。`;
        try {
          const res = await apiFetch<{
            dispatch_id: string;
            task_id?: string;
            queued?: boolean;
            mail_sent: boolean;
            mail_detail: string;
          }>('/api/admin/bots/dispatch', {
            method: 'POST',
            body: JSON.stringify({
              workspace: ws,
              bot_id: dispatchBot,
              content: finalContent,
              task_id: targetWorkspaces.length === 1 ? replyToTask?.taskId || undefined : undefined,
              send_wake_email: sendWakeEmail,
            }),
          });
          dispatchedIds.push(res.dispatch_id);
          if (res.queued) queuedCount += 1;
          lastMailDetail = res.mail_detail;
          if (res.task_id) lastTaskId = res.task_id;
          activityUpdates[ws || '__global__'] = nowIso;
        } catch (err: unknown) {
          if (targetWorkspaces.length === 1) throw err;
          failedWs.push(`${ws}(${err instanceof Error ? err.message : '失败'})`);
        }
      }

      if (dispatchedIds.length > 0) {
        if (failedWs.length === 0) {
          setDraft('');
          setReplyToTask(null);
          if (isBotMode && botModeTargetWsList.length > 1) {
            setBotModeTargetWsList([]);
          }
        }
        setLocalActivity((prev) => ({ ...prev, ...activityUpdates }));
        if (failedWs.length > 0) {
          message.warning(
            `部分派单成功：已下发 ${dispatchedIds.join(', ')}；失败 ${failedWs.join('、')}`
          );
        } else if (dispatchedIds.length > 1) {
          message.success(
            `已批量派单 ${dispatchedIds.length} 个项目（${dispatchedIds.join(', ')}${queuedCount > 0 ? `，其中 ${queuedCount} 个排队中` : ''}）`
          );
        } else {
          const taskHint = lastTaskId ? `（已关联任务 ${lastTaskId}）` : '';
          if (queuedCount > 0) {
            message.info(`已排队 ${dispatchedIds[0]}${taskHint}：${lastMailDetail}`);
          } else {
            message.success(`已下发 ${dispatchedIds[0]}${taskHint}：${lastMailDetail}`);
          }
        }
        await loadMessages(true);
        onRefreshBots();
      } else if (failedWs.length > 0) {
        message.error(`批量派单全部失败：${failedWs.join('、')}`);
      }
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '任务下发失败');
    } finally {
      setSending(false);
    }
  };

  const unackedCount = useMemo(
    () =>
      messages.filter(
        (m) => m.stage === 'user_task' && (m.status === 'pending' || m.status === 'mail_sent')
      ).length,
    [messages]
  );

  const hasActiveDispatch = useMemo(
    () =>
      messages.some(
        (m) =>
          m.stage === 'user_task' &&
          (m.status === 'pending' ||
            m.status === 'mail_sent' ||
            m.status === 'received' ||
            m.status === 'working')
      ),
    [messages]
  );

  useEffect(() => {
    setReplyToTask(null);
    setDetailDispatchId(null);
    setMemoryDrawerOpen(false);
    setStatusFilter('all');
    setFeedQuery('');
  }, [selectedWs, viewMode, selectedBotId]);

  // Poll live MCP tool calls & recent audit activity while tasks are in flight (breaks black-box waiting)
  useEffect(() => {
    if (!hasActiveDispatch) {
      setLiveInflight(null);
      setRecentAudit(null);
      return;
    }
    let cancelled = false;
    const pollLive = async () => {
      if (typeof document !== 'undefined' && document.hidden) return;
      try {
        const [infRes, audRes] = await Promise.all([
          apiFetch<InflightResponse>('/api/admin/inflight').catch(() => null),
          apiFetch<{ items?: AuditRecord[] } | AuditRecord[]>('/api/admin/audits?limit=6').catch(
            () => null
          ),
        ]);
        if (cancelled) return;
        const wantWs = viewMode === 'project' && selectedWs !== '__global__' ? selectedWs : '';
        const infItems = infRes?.items || [];
        const activeInf =
          (wantWs ? infItems.find((i) => i.workspace === wantWs) : null) || infItems[0] || null;
        setLiveInflight(activeInf);
        const auditList = Array.isArray(audRes)
          ? audRes
          : Array.isArray(audRes?.items)
            ? audRes.items
            : [];
        const latestAud =
          (wantWs ? auditList.find((a) => a.workspace === wantWs) : null) || auditList[0] || null;
        if (latestAud && Date.now() - Date.parse(latestAud.timestamp) < 120_000) {
          setRecentAudit(latestAud);
        } else {
          setRecentAudit(null);
        }
      } catch {
        // ignore transient polling errors
      }
    };
    void pollLive();
    const timer = window.setInterval(() => {
      if (typeof document !== 'undefined' && document.hidden) return;
      setNowTick(Date.now());
      void pollLive();
    }, 5000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [hasActiveDispatch, viewMode, selectedWs]);

  const formatWaitDuration = (createdAt: string): string => {
    const secs = Math.max(0, Math.floor((nowTick - (Date.parse(createdAt) || nowTick)) / 1000));
    if (secs < 60) return `${secs}s`;
    const mins = Math.floor(secs / 60);
    const rem = secs % 60;
    return `${mins}m ${rem}s`;
  };

  const handleNudge = async () => {
    setNudging(true);
    try {
      const nudgeWs =
        viewMode === 'bot'
          ? messages.find(
              (m) => m.stage === 'user_task' && (m.status === 'pending' || m.status === 'mail_sent')
            )?.workspace || '__global__'
          : selectedWs;
      const res = await apiFetch<{ sent: boolean; count: number; detail: string }>(
        '/api/admin/bots/nudge',
        {
          method: 'POST',
          body: JSON.stringify({ workspace: nudgeWs }),
        }
      );
      if (res.sent) {
        message.success(res.detail);
      } else {
        message.info(res.detail);
      }
      await loadMessages(true);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '补发唤醒失败');
    } finally {
      setNudging(false);
    }
  };

  const handleCancelDispatch = async (dispatchId: string, force = false) => {
    try {
      const res = await apiFetch<{ promoted_dispatch_id?: string | null }>(
        `/api/admin/bots/dispatch/${encodeURIComponent(dispatchId)}/cancel`,
        {
          method: 'POST',
          body: JSON.stringify({ force }),
        }
      );
      const promoHint = res?.promoted_dispatch_id
        ? `，已自动唤醒排队任务 ${res.promoted_dispatch_id}`
        : '';
      message.success(
        force
          ? `已强制终止 ${dispatchId} 并释放并发锁${promoHint}`
          : `已取消待执行任务 ${dispatchId}${promoHint}`
      );
      await loadMessages(true);
      onRefreshBots();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '取消失败');
    }
  };

  const handleFillEdit = (d: GroupedBotDispatch) => {
    if (viewMode === 'bot' && d.workspace && d.workspace !== '__global__') {
      setBotModeTargetWsList([d.workspace]);
    }
    setDraft(d.promptContent || d.latestSummary || '');
    setReplyToTask(null);
    focusComposer();
  };

  const handleResendDispatch = async (d: GroupedBotDispatch) => {
    setResendingId(d.dispatchId);
    try {
      if (d.latestStatus === 'pending' || d.latestStatus === 'mail_sent') {
        const res = await apiFetch<{ sent: boolean; count: number; detail: string }>(
          '/api/admin/bots/nudge',
          {
            method: 'POST',
            body: JSON.stringify({ workspace: d.workspace || '__global__' }),
          }
        );
        if (res.sent) {
          message.success(`已为 ${d.dispatchId} 重发唤醒邮件：${res.detail}`);
        } else {
          message.info(res.detail);
        }
      } else {
        const res = await apiFetch<{
          dispatch_id: string;
          task_id?: string;
          queued?: boolean;
          mail_detail: string;
        }>('/api/admin/bots/dispatch', {
          method: 'POST',
          body: JSON.stringify({
            workspace: d.workspace || '__global__',
            bot_id: d.botId || selectedBotId,
            content: d.promptContent || d.latestSummary,
            task_id: d.taskId || undefined,
            send_wake_email: sendWakeEmail,
          }),
        });
        if (res.queued) {
          message.info(`已重新排队 ${res.dispatch_id}：${res.mail_detail}`);
        } else {
          message.success(`已重新下发 ${res.dispatch_id}：${res.mail_detail}`);
        }
        if (detailDispatchId === d.dispatchId && res.dispatch_id) {
          setDetailDispatchId(res.dispatch_id);
        }
      }
      await loadMessages(true);
      onRefreshBots();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '重新发送失败');
    } finally {
      setResendingId(null);
    }
  };

  const formatShortClock = (iso: string): string => {
    const ms = Date.parse(iso);
    if (!Number.isFinite(ms)) return '--:--';
    const dt = new Date(ms);
    const hh = String(dt.getHours()).padStart(2, '0');
    const mm = String(dt.getMinutes()).padStart(2, '0');
    const ss = String(dt.getSeconds()).padStart(2, '0');
    return `${hh}:${mm}:${ss}`;
  };

  const handleClearMessages = async () => {
    try {
      const isBotMode = viewMode === 'bot' && Boolean(selectedBotId);
      const url = isBotMode
        ? `/api/admin/bots/messages?bot_id=${encodeURIComponent(selectedBotId)}`
        : `/api/admin/bots/messages?workspace=${encodeURIComponent(selectedWs)}`;
      const res = await apiFetch<{ deleted: number }>(url, { method: 'DELETE' });
      message.success(
        isBotMode
          ? `已清空「${activeBotInBotMode?.name || selectedBotId}」${res.deleted} 条记录`
          : `已清空本值班室 ${res.deleted} 条记录`
      );
      await loadMessages(true);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '清空失败');
    }
  };

  const buildRoomActivationPrompt = () => {
    const mention = mcpMention.trim() || '@McpHome';
    const isGlobalFlow = viewMode === 'bot';
    const effectiveWs = isGlobalFlow ? '__global__' : selectedWs;
    const wakeToken = sanitizeWsWakeToken(effectiveWs);
    const wsArg = `, workspace="${effectiveWs}"`;
    const peerName = selectedAccount ? selectedAccount.name : 'Gemini';
    const ownerArg =
      selectedAccount && selectedAccount.key !== '__legacy__'
        ? `, owner_account="${selectedAccount.key}"`
        : '';
    const titlePrefix = isGlobalFlow
      ? '全局流程 Bot 通用接单'
      : selectedWs === '__global__'
        ? '全局主机'
        : selectedWs;
    return [
      `${mention} 请把当前这个新对话绑定为「${titlePrefix}」值班室，一次性帮我建好以下 2 条自动化：`,
      `1) 【秒级任务接单（邮件触发器）】：过滤条件设置为 subject:"${wakeToken}"${isGlobalFlow ? '（1 次配置即可通用接管所有项目的流程 Bot 派单）' : '（精准隔离本项目，不与其他项目串台）'}。收到后立刻调用 bot_heartbeat(peer_client="${peerName}"${ownerArg}${wsArg}) 领取 pending_dispatches（自动回写「已接单」并附带完整流程提示词），每完成关键步骤调用 bot_record_run(..., dispatch_id="D-xxx", stage="working") 汇报，完成后调用 stage="done" 回写结果（自动同步到任务卡）。`,
      `2) 【每 4 小时零打扰兜底（条件定时）】：每 4 小时左右检查一次，前置 condition 仅当 bot_heartbeat(peer_client="${peerName}"${ownerArg}${wsArg}).needs_attention == true 时才执行并通知我，健康期彻底静默 0 推送。`,
      `3) 建好后调用 bot_schedule_sync 登记状态，并调用 bot_heartbeat(peer_client="${peerName}"${ownerArg}${wsArg}, verify_only=true) 完成握手校验，最后用 1 句话告诉我「${titlePrefix}已就绪」。`,
    ].join('\n');
  };

  const handleCopyRoomPrompt = async () => {
    const text = buildRoomActivationPrompt();
    try {
      await navigator.clipboard.writeText(text);
      setCopiedRoomPrompt(true);
      message.success('已复制本项目专属值班室口令！请在 Gemini 新建空白对话粘贴发送');
      window.setTimeout(() => setCopiedRoomPrompt(false), 2500);
    } catch {
      message.error('复制失败，请检查浏览器剪贴板权限');
    }
  };

  const currentWsLabel = selectedWs === '__global__' ? '全局主机值班室' : selectedWs;
  const currentWsTag = selectedWs === '__global__' ? 'global' : selectedWs;

  return (
    <div className={styles.shell}>
      <aside className={styles.sidebar}>
        <div className={styles.sidebarHeader}>
          <Segmented
            block
            size="small"
            value={viewMode}
            onChange={(v) => {
              handleChangeViewMode(v as 'project' | 'bot');
              setSidebarQuery('');
            }}
            options={[
              { label: `按项目 (${channelOptions.length})`, value: 'project' },
              { label: `按 Bot (${sidebarBotEntries.length})`, value: 'bot' },
            ]}
          />
          <Input
            size="small"
            allowClear
            className={styles.sidebarSearch}
            prefix={<SearchOutlined className="mb-muted" />}
            value={sidebarQuery}
            onChange={(e) => setSidebarQuery(e.target.value)}
            placeholder={viewMode === 'project' ? '搜项目名或别名...' : '搜 Bot 名称...'}
          />
        </div>
        <div className={styles.channelList}>
          {viewMode === 'project' ? (
            filteredChannelOptions.length === 0 ? (
              <div className="mb-p-12 mb-text-xs mb-muted">未找到匹配的项目</div>
            ) : (
              filteredChannelOptions.map((ch) => {
                const patrolActive = bots.filter(
                  (b) =>
                    b.status === 'active' &&
                    b.bot_kind !== 'workflow' &&
                    (b.workspace || '').trim() === ch.wsValue
                ).length;
                const live = roomActiveCounts[ch.key];
                const isSelected = selectedWs === ch.key;
                return (
                  <button
                    key={ch.key}
                    type="button"
                    className={`${styles.channelItem} ${isSelected ? styles.channelItemActive : ''}`}
                    onClick={() => onSelectWs(ch.key)}
                  >
                    <div className={styles.channelMain}>
                      <span className={styles.channelName} title={ch.label}>
                        {ch.label}
                      </span>
                      <span className={styles.channelMeta}>
                        {ch.lastAt ? (
                          <>
                            最近 <RelativeTime value={ch.lastAt} />
                          </>
                        ) : patrolActive > 0 ? (
                          `${patrolActive} 个值守 Bot`
                        ) : (
                          '按需派单'
                        )}
                      </span>
                    </div>
                    <div className={styles.sidebarBadgeGroup}>
                      {live && live.running > 0 ? (
                        <span className={`${styles.liveBadge} ${styles.liveBadgeRunning}`}>
                          <span className={styles.pulseDot} />
                          执行 {live.running}
                        </span>
                      ) : live && live.waiting > 0 ? (
                        <span className={`${styles.liveBadge} ${styles.liveBadgeWaiting}`}>
                          待接 {live.waiting}
                        </span>
                      ) : live && live.queued > 0 ? (
                        <span className={`${styles.liveBadge} ${styles.liveBadgeQueued}`}>
                          排队 {live.queued}
                        </span>
                      ) : patrolActive > 0 ? (
                        <StatusChip tone="success" dot>
                          值班
                        </StatusChip>
                      ) : null}
                    </div>
                  </button>
                );
              })
            )
          ) : filteredSidebarBotEntries.length === 0 ? (
            <div className="mb-p-12 mb-text-xs mb-muted">
              {sidebarQuery.trim()
                ? '未找到匹配的 Bot'
                : '暂无可用的 Bot，请点击「新建自定义 Bot」创建。'}
            </div>
          ) : (
            filteredSidebarBotEntries.map((entry) => {
              const isSelected = selectedBotId === entry.key;
              if (entry.kind === 'preset') {
                return (
                  <button
                    key={entry.key}
                    type="button"
                    className={`${styles.channelItem} ${isSelected ? styles.channelItemActive : ''}`}
                    onClick={() => setSelectedBotId(entry.key)}
                  >
                    <div className={styles.channelMain}>
                      <span className={styles.channelName}>{entry.title}</span>
                      <span className={styles.channelMeta}>发项目名即自动激活</span>
                    </div>
                    <span className={`${styles.softBadge} ${styles.softBadgeCyan}`}>预设</span>
                  </button>
                );
              }
              const b = entry.bot;
              const isWf = b.bot_kind === 'workflow';
              const live = botActiveCounts[b.id];
              return (
                <button
                  key={entry.key}
                  type="button"
                  className={`${styles.channelItem} ${isSelected ? styles.channelItemActive : ''}`}
                  onClick={() => setSelectedBotId(entry.key)}
                >
                  <div className={styles.channelMain}>
                    <span className={styles.channelName}>{b.name}</span>
                    <span className={styles.channelMeta}>
                      {isWf ? '按需流程' : b.workspace ? `值守 · ${b.workspace}` : '全局值守'}
                    </span>
                  </div>
                  <div className={styles.sidebarBadgeGroup}>
                    {live && live.running > 0 ? (
                      <span className={`${styles.liveBadge} ${styles.liveBadgeRunning}`}>
                        <span className={styles.pulseDot} />
                        {live.running}
                      </span>
                    ) : live && live.waiting > 0 ? (
                      <span className={`${styles.liveBadge} ${styles.liveBadgeWaiting}`}>
                        {live.waiting}
                      </span>
                    ) : (
                      <span className={`${styles.softBadge} ${isWf ? styles.softBadgeAccent : ''}`}>
                        {isWf ? '流程' : '值守'}
                      </span>
                    )}
                  </div>
                </button>
              );
            })
          )}
        </div>
      </aside>

      <section className={styles.chatCard}>
        <header className={styles.chatHeader}>
          <div className={styles.chatHeaderLeft}>
            <div className={styles.chatTitle}>
              <RobotOutlined />
              <span>
                {viewMode === 'bot' && activeBotInBotMode
                  ? activeBotInBotMode.name
                  : viewMode === 'bot' && activePresetInBotMode
                    ? SIMPLE_TEMPLATE_COPY[activePresetInBotMode.id]?.title || activePresetInBotMode.name
                    : currentWsLabel}
              </span>
              {viewMode === 'bot' && activeBotInBotMode ? (
                <span
                  className={`${styles.softBadge} ${
                    activeBotInBotMode.bot_kind === 'workflow' ? styles.softBadgeAccent : ''
                  }`}
                >
                  {activeBotInBotMode.bot_kind === 'workflow' ? '流程' : '值守'}
                </span>
              ) : viewMode === 'bot' && activePresetInBotMode ? (
                <span className={`${styles.softBadge} ${styles.softBadgeCyan}`}>预设</span>
              ) : (
                <span className={styles.monoId}>WS:{currentWsTag}</span>
              )}
              <span className={styles.monoId}>· {groupedDispatches.length} 次派单</span>
            </div>
            {viewMode === 'bot' && activeBotInBotMode?.prompt && (
              <div className={styles.headerSubline} title={activeBotInBotMode.prompt}>
                {activeBotInBotMode.prompt}
              </div>
            )}
            {viewMode === 'bot' && activePresetInBotMode?.summary && (
              <div className={styles.headerSubline} title={activePresetInBotMode.summary}>
                {activePresetInBotMode.summary}
              </div>
            )}
            {viewMode === 'project' && roomPatrolBots.length > 0 && (
              <div className={styles.headerSubline}>
                专属值守：{roomPatrolBots.map((b) => `${b.name}(${b.status === 'active' ? '值班' : '暂停'})`).join('、')}
              </div>
            )}
          </div>
          <div className={styles.chatActions}>
            {viewMode === 'project' && roomWorkers.length > 0 && (
              <Segmented
                size="small"
                value={feedFilter}
                onChange={(v) => setFeedFilter(v as 'all' | 'messages' | 'workers')}
                options={[
                  { label: `全部 (${groupedDispatches.length + roomWorkers.length})`, value: 'all' },
                  { label: `派单 (${groupedDispatches.length})`, value: 'messages' },
                  { label: `编码 (${roomWorkers.length})`, value: 'workers' },
                ]}
              />
            )}
            {unackedCount > 0 && (
              <Button
                size="small"
                loading={nudging}
                onClick={() => void handleNudge()}
              >
                补发唤醒 ({unackedCount})
              </Button>
            )}
            {viewMode === 'bot' && activeBotInBotMode ? (
              <>
                <Button
                  size="small"
                  icon={<BookOutlined />}
                  onClick={openMemoryDrawer}
                >
                  记忆
                  {activeBotInBotMode.memory_notes?.trim()
                    ? ` (${activeBotInBotMode.memory_notes.trim().split('\n').filter(Boolean).length})`
                    : ''}
                </Button>
                <Button
                  size="small"
                  icon={<EditOutlined />}
                  onClick={() => onEditBot(activeBotInBotMode)}
                >
                  设置
                </Button>
              </>
            ) : (
              <Button
                size="small"
                icon={<SettingOutlined />}
                onClick={() => onOpenSettings('bots')}
              >
                管理 Bot
              </Button>
            )}
            <Button
              size="small"
              type={accountConnected ? 'default' : 'primary'}
              icon={copiedRoomPrompt ? <CheckOutlined /> : <CopyOutlined />}
              onClick={() => void handleCopyRoomPrompt()}
            >
              {copiedRoomPrompt
                ? '已复制'
                : viewMode === 'bot'
                  ? '复制接单口令'
                  : '复制值班室口令'}
            </Button>
            <Tooltip title="新建自定义 Bot">
              <Button
                size="small"
                icon={<PlusOutlined />}
                onClick={() => onOpenNewBot(selectedWs === '__global__' ? '' : selectedWs)}
              />
            </Tooltip>
            <Tooltip title="刷新">
              <Button
                size="small"
                icon={<ReloadOutlined />}
                loading={loadingMsgs}
                onClick={() => {
                  void loadMessages();
                  void loadPendingQuestions();
                  onRefreshBots();
                }}
              />
            </Tooltip>
            <Popconfirm
              title={
                viewMode === 'bot' && activeBotInBotMode
                  ? `确认清空「${activeBotInBotMode.name}」的全部记录？`
                  : `确认清空「${currentWsLabel}」的全部记录？`
              }
              okText="清空"
              cancelText="取消"
              disabled={messages.length === 0}
              onConfirm={() => void handleClearMessages()}
            >
              <Tooltip title="清空记录">
                <Button
                  size="small"
                  danger
                  icon={<DeleteOutlined />}
                  disabled={messages.length === 0}
                />
              </Tooltip>
            </Popconfirm>
          </div>
        </header>

        {(liveInflight || recentAudit) && (
          <div
            className="mb-row"
            style={{
              padding: '6px 14px',
              borderBottom: '1px solid var(--mb-border)',
              background: liveInflight
                ? 'var(--mb-accent-subtle)'
                : 'var(--mb-bg-subtle)',
              fontSize: 12,
              gap: 8,
            }}
          >
            {liveInflight ? (
              <>
                <StatusChip tone="accent" dot>
                  Gemini 实时执行中
                </StatusChip>
                <span className="mb-mono">{liveInflight.tool_name}</span>
                {liveInflight.args_summary && (
                  <span
                    className="mb-muted"
                    style={{
                      maxWidth: 420,
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                      whiteSpace: 'nowrap',
                    }}
                  >
                    {liveInflight.args_summary}
                  </span>
                )}
                <span className="mb-muted">
                  ({Math.max(1, Math.round(liveInflight.elapsed_ms / 1000))}s)
                </span>
              </>
            ) : recentAudit ? (
              <>
                <StatusChip tone="success" dot>
                  最近 MCP 动作
                </StatusChip>
                <span className="mb-mono">{recentAudit.tool_name}</span>
                {recentAudit.args_summary && (
                  <span
                    className="mb-muted"
                    style={{
                      maxWidth: 420,
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                      whiteSpace: 'nowrap',
                    }}
                  >
                    {recentAudit.args_summary}
                  </span>
                )}
                <RelativeTime value={recentAudit.timestamp} />
              </>
            ) : null}
          </div>
        )}

        {visiblePendingQuestions.length > 0 && (
          <div className={styles.needsYouBar}>
            <div className={styles.needsYouTitleRow}>
              <StatusChip tone="warning" dot>
                待你拍板 ({visiblePendingQuestions.length})
              </StatusChip>
              <span className="mb-text-xs mb-muted">
                Bot 遇到需要你确认的决策，点选即可秒回
              </span>
            </div>
            {visiblePendingQuestions.map((q) => (
              <div key={q.id} className={styles.needsYouCard}>
                <div className={styles.needsYouHeader}>
                  <div className="mb-row" style={{ gap: 6 }}>
                    <span className={styles.monoId}>{q.id}</span>
                    {q.workspace && <Tag style={{ marginInlineEnd: 0 }}>{q.workspace}</Tag>}
                    {q.task_id && (
                      <Tag className="mb-mono" style={{ marginInlineEnd: 0 }}>
                        {q.task_id}
                      </Tag>
                    )}
                    <span className="mb-text-xs mb-muted">
                      {q.source_agent || 'Bot'} · <RelativeTime value={q.created_at} />
                    </span>
                  </div>
                  <Popconfirm
                    title={`忽略提问 ${q.id}？`}
                    okText="忽略"
                    cancelText="取消"
                    onConfirm={() => void handleCancelQuestion(q.id)}
                  >
                    <Button size="small" type="text" danger loading={answeringQId === q.id}>
                      忽略
                    </Button>
                  </Popconfirm>
                </div>
                <div className={styles.needsYouQuestion}>{q.question}</div>
                {q.options && q.options.length > 0 && (
                  <div className={styles.needsYouOptions}>
                    {q.options.map((opt) => (
                      <Button
                        key={opt}
                        size="small"
                        type="primary"
                        ghost
                        loading={answeringQId === q.id}
                        onClick={() => void handleAnswerQuestion(q.id, opt)}
                      >
                        {opt}
                      </Button>
                    ))}
                  </div>
                )}
                <div className={styles.needsYouCustomRow}>
                  <Input
                    size="small"
                    value={questionReplies[q.id] || ''}
                    onChange={(e) =>
                      setQuestionReplies((prev) => ({ ...prev, [q.id]: e.target.value }))
                    }
                    placeholder="或输入自定义回复后回车..."
                    onPressEnter={() =>
                      void handleAnswerQuestion(q.id, questionReplies[q.id] || '')
                    }
                  />
                  <Button
                    size="small"
                    type="primary"
                    loading={answeringQId === q.id}
                    onClick={() =>
                      void handleAnswerQuestion(q.id, questionReplies[q.id] || '')
                    }
                  >
                    回复
                  </Button>
                </div>
              </div>
            ))}
          </div>
        )}

        {groupedDispatches.length > 0 && (
          <div className={styles.feedFilterBar}>
            <div className={styles.filterPills}>
              {(
                [
                  { key: 'all', label: `全部 ${dispatchStatusCounts.all}` },
                  { key: 'active', label: `进行中 ${dispatchStatusCounts.active}` },
                  { key: 'done', label: `已完成 ${dispatchStatusCounts.done}` },
                  { key: 'failed', label: `失败/取消 ${dispatchStatusCounts.failed}` },
                ] as const
              ).map((item) => (
                <button
                  key={item.key}
                  type="button"
                  className={`${styles.filterPill} ${
                    statusFilter === item.key ? styles.filterPillActive : ''
                  }`}
                  onClick={() => setStatusFilter(item.key)}
                >
                  {item.label}
                </button>
              ))}
            </div>
            <Input
              size="small"
              allowClear
              className={styles.feedSearchInput}
              prefix={<SearchOutlined className="mb-muted" />}
              value={feedQuery}
              onChange={(e) => setFeedQuery(e.target.value)}
              placeholder="搜单号 / 任务 / 内容..."
            />
          </div>
        )}

        <div className={styles.feed} ref={feedRef}>
          {(() => {
            const showDispatches = viewMode === 'bot' || feedFilter !== 'workers';
            const showWorkers = viewMode === 'project' && feedFilter !== 'messages';
            const visibleDispatches = showDispatches ? filteredDispatches : [];
            const visibleWorkers = showWorkers ? roomWorkers : [];
            if (visibleDispatches.length === 0 && visibleWorkers.length === 0) {
              const isFilteredEmpty =
                groupedDispatches.length > 0 && (statusFilter !== 'all' || Boolean(feedQuery.trim()));
              return (
                <div className={styles.emptyFeed}>
                  {isFilteredEmpty ? (
                    <>
                      当前筛选条件下无匹配派单记录。
                      <div style={{ marginTop: 8 }}>
                        <Button
                          size="small"
                          onClick={() => {
                            setStatusFilter('all');
                            setFeedQuery('');
                          }}
                        >
                          重置筛选
                        </Button>
                      </div>
                    </>
                  ) : viewMode === 'bot' ? (
                    <>
                      这里是「
                      {activeBotInBotMode?.name ||
                        (activePresetInBotMode
                          ? SIMPLE_TEMPLATE_COPY[activePresetInBotMode.id]?.title ||
                            activePresetInBotMode.name
                          : '流程 Bot')}
                      」的任务列表。
                      <br />
                      点右上角「复制接单口令」在 Gemini 绑定 1 次，之后在下方选项目（支持多选批量派单）或输入要求回车即可。
                    </>
                  ) : (
                    <>
                      「{currentWsLabel}」暂无派单记录。
                      <br />
                      在下方选择 Bot 并输入任务回车，每次派单以单行卡片展示，悬停状态看全流程，点击查看详情与文件 Diff。
                    </>
                  )}
                </div>
              );
            }
            return (
              <div className={styles.dispatchList}>
                {visibleDispatches.map((d) => {
                  const statusMeta = getDispatchStatusMeta(d.latestStatus);
                  const isWaiting =
                    d.latestStatus === 'pending' || d.latestStatus === 'mail_sent';
                  const isRunning =
                    d.latestStatus === 'received' || d.latestStatus === 'working';
                  const isTerminal =
                    d.latestStatus === 'done' ||
                    d.latestStatus === 'failed' ||
                    d.latestStatus === 'cancelled';
                  const canCancel = isWaiting || d.latestStatus === 'queued';
                  const startMs = Date.parse(d.createdAt);
                  const elapsedText = Number.isFinite(startMs)
                    ? formatDurationMs((isTerminal ? Date.parse(d.updatedAt) || nowTick : nowTick) - startMs)
                    : '';
                  const primaryLabel =
                    viewMode === 'bot'
                      ? !d.workspace || d.workspace === '__global__'
                        ? '全局主机'
                        : d.workspace
                      : d.botName || d.botId || '项目 Bot';
                  const tooltipContent = (
                    <div className={styles.tooltipTimeline}>
                      {d.events.map((ev) => {
                        const evMeta = getDispatchStatusMeta(ev.stage);
                        return (
                          <div key={ev.id} className={styles.tooltipStep}>
                            <span className={styles.tooltipStepTime}>
                              {formatShortClock(ev.created_at)}
                            </span>
                            <span className={styles.tooltipStepLabel}>{evMeta.label}</span>
                            {ev.content && (
                              <span className={styles.tooltipStepText}>{ev.content}</span>
                            )}
                          </div>
                        );
                      })}
                      {d.latestStatus === 'cancelled' &&
                        !d.events.some((e) => e.stage === 'cancelled') && (
                          <div className={styles.tooltipStep}>
                            <span className={styles.tooltipStepTime}>
                              {formatShortClock(d.updatedAt)}
                            </span>
                            <span className={styles.tooltipStepLabel}>已取消</span>
                          </div>
                        )}
                    </div>
                  );
                  return (
                    <div
                      key={d.dispatchId}
                      className={styles.dispatchRow}
                      onClick={() => setDetailDispatchId(d.dispatchId)}
                    >
                      <div className={styles.dispatchMain}>
                        <div className={styles.dispatchTopLine}>
                          <span className={styles.dispatchProject} title={primaryLabel}>
                            {primaryLabel}
                          </span>
                          <span className={styles.monoId}>{d.dispatchId}</span>
                          {d.parentDispatchId && (
                            <Tag
                              className="mb-mono"
                              style={{ marginInlineEnd: 0, fontSize: 11 }}
                              title={`由主任务 ${d.parentDispatchId} 委派`}
                            >
                              子任务 ← {d.parentDispatchId}
                            </Tag>
                          )}
                          {d.taskId && d.workspace && d.workspace !== '__global__' && (
                            <Tag
                              className="mb-mono"
                              style={{ marginInlineEnd: 0, cursor: 'pointer', fontSize: 11 }}
                              onClick={(e) => {
                                e.stopPropagation();
                                void openTaskDrawer(d.workspace, d.taskId);
                              }}
                            >
                              {d.taskId}
                            </Tag>
                          )}
                          <Tooltip title={tooltipContent} placement="topLeft">
                            <span
                              style={{ display: 'inline-flex', alignItems: 'center' }}
                              onClick={(e) => e.stopPropagation()}
                            >
                              <StatusChip tone={statusMeta.tone} dot>
                                {isWaiting
                                  ? `${statusMeta.label} · ${formatWaitDuration(d.createdAt)}`
                                  : isRunning && elapsedText
                                    ? `${statusMeta.label} · ${elapsedText}`
                                    : statusMeta.label}
                              </StatusChip>
                            </span>
                          </Tooltip>
                          {isTerminal && elapsedText && (
                            <span className={styles.monoId} title="总耗时" style={{ display: 'inline-flex', alignItems: 'center', gap: 3 }}>
                              <ClockCircleOutlined style={{ fontSize: 11 }} />
                              {elapsedText}
                            </span>
                          )}
                          <span className={styles.monoId}>
                            <RelativeTime value={d.updatedAt} />
                          </span>
                        </div>
                        <div className={styles.dispatchSummary} title={d.latestSummary}>
                          {d.latestSummary || d.promptContent}
                        </div>
                      </div>
                      <div
                        className={styles.dispatchActions}
                        onClick={(e) => e.stopPropagation()}
                      >
                        <Button
                          size="small"
                          type="text"
                          onClick={() => setDetailDispatchId(d.dispatchId)}
                        >
                          详情
                        </Button>
                        <Button
                          size="small"
                          type="text"
                          title="将原指令填入输入框修改后重发"
                          onClick={() => handleFillEdit(d)}
                        >
                          改词
                        </Button>
                        <Button
                          size="small"
                          type="text"
                          icon={<RedoOutlined />}
                          loading={resendingId === d.dispatchId}
                          title={isWaiting ? '重新发送唤醒邮件' : '用相同指令重新派单'}
                          onClick={() => void handleResendDispatch(d)}
                        >
                          重发
                        </Button>
                        {d.taskId && d.workspace && d.workspace !== '__global__' && (
                          <Button
                            size="small"
                            type="text"
                            onClick={() => {
                              setReplyToTask({ taskId: d.taskId, workspace: d.workspace });
                              focusComposer();
                            }}
                          >
                            追问
                          </Button>
                        )}
                        {canCancel && (
                          <Popconfirm
                            title={`确认取消待执行任务 ${d.dispatchId}？`}
                            okText="取消任务"
                            cancelText="保留"
                            onConfirm={() => void handleCancelDispatch(d.dispatchId, false)}
                          >
                            <Button size="small" type="text" danger>
                              取消
                            </Button>
                          </Popconfirm>
                        )}
                        {isRunning && (
                          <Popconfirm
                            title={`强制终止卡住的任务 ${d.dispatchId}？`}
                            description="将释放该项目并发锁并自动启动下一条排队任务。"
                            okText="强制终止"
                            okButtonProps={{ danger: true }}
                            cancelText="保留"
                            onConfirm={() => void handleCancelDispatch(d.dispatchId, true)}
                          >
                            <Button size="small" type="text" danger>
                              强停
                            </Button>
                          </Popconfirm>
                        )}
                      </div>
                    </div>
                  );
                })}
                {visibleWorkers.map((w) => {
                  const workerTone =
                    w.status === 'completed'
                      ? 'success'
                      : w.status === 'running'
                        ? 'accent'
                        : 'danger';
                  const workerLabel =
                    w.status === 'completed'
                      ? '编码完成'
                      : w.status === 'running'
                        ? '编码中'
                        : '编码失败';
                  return (
                    <div key={`w-${w.id}`} className={styles.dispatchRow} style={{ cursor: 'default' }}>
                      <div className={styles.dispatchMain}>
                        <div className={styles.dispatchTopLine}>
                          <CodeOutlined />
                          <span className={styles.dispatchProject}>{w.engine}</span>
                          <Tag className="mb-mono" style={{ marginInlineEnd: 0 }}>
                            {w.id}
                          </Tag>
                          <StatusChip tone={workerTone} dot>
                            {workerLabel}
                          </StatusChip>
                          {w.branch && <Tag style={{ marginInlineEnd: 0 }}>{w.branch}</Tag>}
                          <RelativeTime value={w.created_at} />
                        </div>
                        <div className={styles.dispatchSummary} title={w.prompt}>
                          {w.prompt}
                        </div>
                      </div>
                      {w.preview_url && (
                        <div className={styles.dispatchActions}>
                          <Button
                            size="small"
                            type="link"
                            icon={<ExportOutlined />}
                            href={w.preview_url}
                            target="_blank"
                            rel="noreferrer"
                          >
                            预览
                          </Button>
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            );
          })()}
        </div>

        <div className={styles.composer}>
          {replyToTask && (
            <div
              className="mb-row"
              style={{
                justifyContent: 'space-between',
                padding: '4px 10px',
                marginBottom: 6,
                borderRadius: 6,
                background: 'var(--mb-accent-subtle)',
                fontSize: 12,
              }}
            >
              <span>
                正在续做任务 <strong>{replyToTask.taskId}</strong>（项目：{replyToTask.workspace}，复用此任务卡不新建碎卡）
              </span>
              <Button size="small" type="link" onClick={() => setReplyToTask(null)}>
                取消续做
              </Button>
            </div>
          )}
          <div className={styles.composerBox}>
            <div className={styles.composerTop}>
              <div className={styles.composerControls}>
                {viewMode === 'bot' ? (
                  <>
                    {channelOptions
                      .filter((c) => c.key !== '__global__')
                      .slice(0, 6)
                      .map((c) => {
                        const picked = botModeTargetWsList.includes(c.key);
                        return (
                          <button
                            key={c.key}
                            type="button"
                            className={`${styles.projectPill} ${
                              picked ? styles.projectPillActive : ''
                            }`}
                            onClick={() =>
                              setBotModeTargetWsList((prev) =>
                                prev.includes(c.key)
                                  ? prev.filter((item) => item !== c.key)
                                  : [...prev, c.key]
                              )
                            }
                          >
                            {c.label}
                          </button>
                        );
                      })}
                    <Select
                      size="small"
                      mode="multiple"
                      maxTagCount="responsive"
                      showSearch
                      variant="borderless"
                      style={{ minWidth: 160, maxWidth: 280 }}
                      allowClear
                      value={botModeTargetWsList}
                      onChange={(vals) => setBotModeTargetWsList(vals)}
                      placeholder="搜索/多选项目..."
                      filterOption={(input, opt) => {
                        const q = input.trim().toLowerCase();
                        if (!q) return true;
                        const label = String(opt?.label || '').toLowerCase();
                        const search = String((opt as { search?: string })?.search || '').toLowerCase();
                        return label.includes(q) || search.includes(q);
                      }}
                      options={workspaces.map((w) => ({
                        label: w.name,
                        value: w.name,
                        search: [w.name, ...(w.aliases || [])].join(' '),
                      }))}
                    />
                  </>
                ) : (
                  <Select
                    size="small"
                    variant="borderless"
                    className={styles.botSelect}
                    value={targetBotId || '__auto__'}
                    onChange={(v) => setTargetBotId(v === '__auto__' ? '' : v)}
                    options={[
                      { label: '自动指派 Bot', value: '__auto__' },
                      ...roomBots.map((b) => ({
                        label: `${b.bot_kind === 'workflow' ? '[流程] ' : ''}${b.name}`,
                        value: b.id,
                      })),
                    ]}
                  />
                )}
              </div>
              <Switch
                size="small"
                checked={sendWakeEmail}
                onChange={setSendWakeEmail}
                checkedChildren="唤醒邮件"
                unCheckedChildren="仅入队"
              />
            </div>
            {!draft.trim() && activeQuickPrompts.length > 0 && (
              <div className={styles.quickPromptBar}>
                <ThunderboltOutlined className="mb-muted" style={{ fontSize: 11 }} />
                {activeQuickPrompts.map((qp) => (
                  <button
                    key={qp}
                    type="button"
                    className={styles.quickPromptChip}
                    onClick={() => {
                      setDraft(qp);
                      focusComposer();
                    }}
                  >
                    {qp}
                  </button>
                ))}
              </div>
            )}
            <div className={styles.composerInputRow}>
              <Input.TextArea
                ref={composerInputRef}
                variant="borderless"
                style={{ padding: '2px 0' }}
                value={draft}
                onChange={(e) => setDraft(e.target.value)}
                placeholder={
                  viewMode === 'bot' && activeBotInBotMode
                    ? botModeTargetWsList.length > 1
                      ? `已选 ${botModeTargetWsList.length} 个项目，留空直接批量执行默认流程，或输入统一要求（Ctrl+Enter 派单）`
                      : `输入项目名或任务要求（上方可多选项目，留空直接跑已选项目，Ctrl+Enter 派单）`
                    : `给「${currentWsLabel}」下发任务（Ctrl+Enter 下发，Esc 取消续做）...`
                }
                autoSize={{ minRows: 2, maxRows: 4 }}
                onKeyDown={(e) => {
                  if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
                    e.preventDefault();
                    void handleDispatch();
                  } else if (e.key === 'Escape' && replyToTask) {
                    e.preventDefault();
                    setReplyToTask(null);
                  }
                }}
              />
              <Button
                type="primary"
                size="middle"
                icon={<SendOutlined />}
                loading={sending}
                onClick={() => void handleDispatch()}
              >
                {viewMode === 'bot'
                  ? botModeTargetWsList.length > 1
                    ? `批量派单 (${botModeTargetWsList.length})`
                    : '派单'
                  : '下发'}
              </Button>
            </div>
          </div>
        </div>
      </section>

      <BotDispatchDetailDrawer
        open={Boolean(activeDetailDispatch)}
        dispatch={activeDetailDispatch}
        workspaces={workspaces}
        bots={bots}
        onClose={() => setDetailDispatchId(null)}
        onResend={(d) => void handleResendDispatch(d)}
        onFillEdit={(d) => handleFillEdit(d)}
        onCancel={(dispatchId, force) => void handleCancelDispatch(dispatchId, force)}
        onFollowUp={(d) => {
          if (d.taskId && d.workspace) {
            setReplyToTask({ taskId: d.taskId, workspace: d.workspace });
            focusComposer();
          }
          setDetailDispatchId(null);
        }}
        onOpenTaskCard={(ws, taskId) => void openTaskDrawer(ws, taskId)}
        onOpenSnapshotDiff={(snapId) => void handleOpenSnapshotDiff(snapId)}
        onSelectDispatchId={(targetId, targetWs) => {
          if (groupedDispatches.some((g) => g.dispatchId === targetId)) {
            setDetailDispatchId(targetId);
          } else if (targetWs && targetWs !== selectedWs) {
            handleChangeViewMode('project');
            onSelectWs(targetWs);
            message.info(`已切换至项目「${targetWs}」，点击 ${targetId} 即可查看详情`);
          } else {
            message.info(`目标任务 ${targetId} 位于其他项目/Bot 视图，可切换后查看`);
          }
        }}
        onRefreshMessages={() => {
          void loadMessages(true);
          onRefreshBots();
        }}
      />

      <TaskEditorDrawer
        open={taskDrawerOpen}
        onClose={() => setTaskDrawerOpen(false)}
        editingTask={editingTask}
        workspaces={workspaces}
        lockedWorkspace={editingTask?.workspace}
        formWorkspace={editingTask?.workspace || ''}
        onFormWorkspaceChange={() => {}}
        formTitle={taskTitle}
        onFormTitleChange={setTaskTitle}
        formStatus={taskStatus}
        onFormStatusChange={setTaskStatus}
        formPriority={taskPriority}
        onFormPriorityChange={setTaskPriority}
        formBranch={taskBranch}
        onFormBranchChange={setTaskBranch}
        formBody={taskBody}
        onFormBodyChange={setTaskBody}
        formNote={taskNote}
        onFormNoteChange={setTaskNote}
        saving={savingTask}
        onSave={() => void handleSaveTaskDrawer()}
        snapshots={taskSnapshots}
        snapshotsLoading={taskSnapshotsLoading}
        onOpenSnapshotDiff={(snapId) => void handleOpenSnapshotDiff(snapId)}
      />

      <SnapshotDiffDrawer
        open={diffOpen}
        loading={diffLoading}
        data={diffData}
        onClose={() => setDiffOpen(false)}
      />

      <Drawer
        title={activeBotInBotMode ? `Bot 持久记忆 · ${activeBotInBotMode.name}` : 'Bot 持久记忆'}
        open={memoryDrawerOpen}
        onClose={() => setMemoryDrawerOpen(false)}
        width={520}
        extra={
          <div className="mb-row" style={{ gap: 8 }}>
            {memoryDraft.trim() && (
              <Popconfirm
                title="确认清空该 Bot 的全部记忆？"
                okText="清空"
                cancelText="保留"
                onConfirm={() => setMemoryDraft('')}
              >
                <Button size="small" danger>
                  清空
                </Button>
              </Popconfirm>
            )}
            <Button
              size="small"
              type="primary"
              loading={savingMemory}
              onClick={() => void handleSaveMemory()}
            >
              保存记忆
            </Button>
          </div>
        }
      >
        <div className="mb-stack-12">
          <div className="mb-text-xs mb-muted">
            每次心跳与派单时，McpHome 都会把这里的记忆内容自动注入给 Bot。你可以直接写入长期项目规范、偏好或禁忌，也可以删掉过时的历史记录。
          </div>
          <Input.TextArea
            rows={14}
            value={memoryDraft}
            onChange={(e) => setMemoryDraft(e.target.value)}
            onKeyDown={(e) => {
              if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && !savingMemory) {
                e.preventDefault();
                void handleSaveMemory();
              }
            }}
            placeholder="例如：&#10;- 每次修改代码后必须运行 cargo test --locked 和 npm run build&#10;- 所有 UI 标签与按钮禁止使用 emoji&#10;- 仅做本地 git commit，除非明确要求否则不要 push"
          />
        </div>
      </Drawer>
    </div>
  );
}
