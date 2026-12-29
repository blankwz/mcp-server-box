import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Button, Input, Popconfirm, Segmented, Select, Switch, Tag, Tooltip, message } from 'antd';
import {
  CheckOutlined,
  CodeOutlined,
  CopyOutlined,
  DeleteOutlined,
  EditOutlined,
  ExportOutlined,
  FileTextOutlined,
  PlusOutlined,
  RedoOutlined,
  ReloadOutlined,
  RobotOutlined,
  SendOutlined,
  SettingOutlined,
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
  created_at: string;
}

type FeedEntry =
  | { kind: 'msg'; key: string; ts: number; data: BotDispatchMessageItem }
  | { kind: 'worker'; key: string; ts: number; data: CliWorkerItem };

interface Props {
  workspaces: WorkspaceItem[];
  selectedWs: string;
  onSelectWs: (ws: string) => void;
  bots: BotBlueprintItem[];
  templates?: BotTemplateItem[];
  workers: CliWorkerItem[];
  roomActivity?: Record<string, string>;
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

const STAGE_LABEL: Record<string, { label: string; tone: 'accent' | 'success' | 'warning' | 'danger' | 'neutral' }> = {
  user_task: { label: '已下发任务', tone: 'accent' },
  mail_sent: { label: '已发唤醒邮件', tone: 'accent' },
  received: { label: '对方已接单', tone: 'warning' },
  working: { label: '执行中', tone: 'warning' },
  queued: { label: '排队防冲突', tone: 'neutral' },
  cancelled: { label: '已取消', tone: 'neutral' },
  done: { label: '已完成', tone: 'success' },
  failed: { label: '执行失败', tone: 'danger' },
  system: { label: '系统记录', tone: 'neutral' },
};

export function BotChatroomWorkspace({
  workspaces,
  selectedWs,
  onSelectWs,
  bots,
  templates = [],
  workers,
  roomActivity = {},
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
  const [selectedBotId, setSelectedBotId] = useState<string>('');
  const [botModeTargetWs, setBotModeTargetWs] = useState<string>('');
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

  const feedRef = useRef<HTMLDivElement | null>(null);
  const didAutoSelectRef = useRef(false);
  const requestSeqRef = useRef(0);
  const shouldScrollBottomRef = useRef(true);

  const openTaskDrawer = async (workspace: string, taskId: string) => {
    if (!workspace || !taskId) return;
    try {
      setTaskSnapshotsLoading(true);
      const [detail, snapRes] = await Promise.all([
        apiFetch<{
          id: string;
          title: string;
          status: string;
          priority: string;
          branch?: string;
          body?: string;
        }>(
          `/api/admin/workspaces/${encodeURIComponent(workspace)}/tasks/${encodeURIComponent(taskId)}`
        ),
        apiFetch<SnapshotItem[] | { items: SnapshotItem[] }>(
          `/api/admin/snapshots?workspace=${encodeURIComponent(workspace)}&limit=30`
        ).catch(() => []),
      ]);
      setEditingTask({ workspace, id: detail.id });
      setTaskTitle(detail.title);
      setTaskStatus((detail.status as TaskStatus) || 'todo');
      setTaskPriority((detail.priority as TaskPriority) || 'medium');
      setTaskBranch(detail.branch || '');
      setTaskBody(detail.body || '');
      setTaskNote('');
      const snaps = Array.isArray(snapRes)
        ? snapRes
        : Array.isArray(snapRes.items)
          ? snapRes.items
          : [];
      setTaskSnapshots(snaps);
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
    const wsList = workspaces.map((w) => ({
      key: w.name,
      label: w.name,
      wsValue: w.name,
      lastAt: mergedActivity[w.name] || '',
    }));
    wsList.sort((a, b) => {
      const ta = a.lastAt ? Date.parse(a.lastAt) || 0 : 0;
      const tb = b.lastAt ? Date.parse(b.lastAt) || 0 : 0;
      if (tb !== ta) return tb - ta;
      return 0;
    });
    return [
      {
        key: '__global__',
        label: '全局主机值班室',
        wsValue: '',
        lastAt: mergedActivity.__global__ || '',
      },
      ...wsList,
    ];
  }, [workspaces, mergedActivity]);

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

  useEffect(() => {
    setMessages([]);
    shouldScrollBottomRef.current = true;
    void loadMessages();
    const timer = window.setInterval(() => void loadMessages(true), 10_000);
    return () => window.clearInterval(timer);
  }, [loadMessages]);

  const roomWorkers = useMemo(() => {
    if (viewMode === 'bot') return [];
    const wantWs = selectedWs === '__global__' ? '' : selectedWs;
    return workers.filter((w) => {
      if (!wantWs) return true;
      return (w.workspace || '').trim() === wantWs;
    });
  }, [workers, selectedWs, viewMode]);

  const feedEntries = useMemo<FeedEntry[]>(() => {
    const items: FeedEntry[] = [];
    if (feedFilter !== 'workers') {
      for (const m of messages) {
        const ts = Date.parse(m.created_at) || 0;
        items.push({ kind: 'msg', key: `m-${m.id}`, ts, data: m });
      }
    }
    if (feedFilter !== 'messages') {
      for (const w of roomWorkers) {
        const ts = Date.parse(w.created_at) || 0;
        items.push({ kind: 'worker', key: `w-${w.id}`, ts, data: w });
      }
    }
    items.sort((a, b) => a.ts - b.ts);
    return items;
  }, [messages, roomWorkers, feedFilter]);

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
        promptContent: userEv.content || '',
        latestStage: latest.stage,
        latestStatus,
        latestSummary,
        createdAt: first.created_at,
        updatedAt: latest.created_at,
        events,
      });
    }
    result.sort((a, b) => (Date.parse(a.createdAt) || 0) - (Date.parse(b.createdAt) || 0));
    return result;
  }, [messages]);

  const activeDetailDispatch = useMemo(
    () => (detailDispatchId ? groupedDispatches.find((d) => d.dispatchId === detailDispatchId) || null : null),
    [detailDispatchId, groupedDispatches]
  );

  useEffect(() => {
    if (feedRef.current && shouldScrollBottomRef.current) {
      feedRef.current.scrollTop = feedRef.current.scrollHeight;
      shouldScrollBottomRef.current = false;
    }
  }, [feedEntries]);

  const resolveWorkspaceFromInput = (text: string): string => {
    if (botModeTargetWs) return botModeTargetWs;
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
    if (!rawText && !(isBotMode && botModeTargetWs)) {
      message.warning(
        isBotMode
          ? '请输入项目名或任务内容（或在上方选择目标项目）'
          : '请输入要下发给 Bot 的任务内容'
      );
      return;
    }
    const dispatchWs =
      replyToTask?.workspace || (isBotMode ? resolveWorkspaceFromInput(rawText) : selectedWs);
    const activeName =
      activeBotInBotMode?.name ||
      (activePresetInBotMode
        ? SIMPLE_TEMPLATE_COPY[activePresetInBotMode.id]?.title || activePresetInBotMode.name
        : '预设流程');
    const finalContent =
      rawText || `请对项目「${dispatchWs}」执行「${activeName}」全流程。`;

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

      const res = await apiFetch<{
        dispatch_id: string;
        task_id?: string;
        queued?: boolean;
        mail_sent: boolean;
        mail_detail: string;
      }>('/api/admin/bots/dispatch', {
        method: 'POST',
        body: JSON.stringify({
          workspace: dispatchWs,
          bot_id: dispatchBot,
          content: finalContent,
          task_id: replyToTask?.taskId || undefined,
          send_wake_email: sendWakeEmail,
        }),
      });
      setDraft('');
      setReplyToTask(null);
      setLocalActivity((prev) => ({
        ...prev,
        [dispatchWs || '__global__']: new Date().toISOString(),
      }));
      const taskHint = res.task_id ? `（已关联任务 ${res.task_id}）` : '';
      if (res.queued) {
        message.info(`已排队 ${res.dispatch_id}${taskHint}：${res.mail_detail}`);
      } else {
        message.success(`已下发 ${res.dispatch_id}${taskHint}：${res.mail_detail}`);
      }
      await loadMessages(true);
      onRefreshBots();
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

  const handleCancelDispatch = async (dispatchId: string) => {
    try {
      await apiFetch(`/api/admin/bots/dispatch/${encodeURIComponent(dispatchId)}/cancel`, {
        method: 'POST',
      });
      message.success(`已取消待执行任务 ${dispatchId}`);
      await loadMessages(true);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '取消失败');
    }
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

  const handleCopyBubbleText = async (text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      message.success('已复制内容');
    } catch {
      message.error('复制失败');
    }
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
            onChange={(v) => handleChangeViewMode(v as 'project' | 'bot')}
            options={[
              { label: `按项目 (${channelOptions.length})`, value: 'project' },
              { label: `按 Bot (${sidebarBotEntries.length})`, value: 'bot' },
            ]}
          />
        </div>
        <div className={styles.channelList}>
          {viewMode === 'project' ? (
            channelOptions.map((ch) => {
              const countActive = bots.filter(
                (b) =>
                  b.status === 'active' &&
                  (b.bot_kind === 'workflow' || (b.workspace || '').trim() === ch.wsValue)
              ).length;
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
                      ) : countActive > 0 ? (
                        `${countActive} 个可用 Bot`
                      ) : (
                        '暂无消息'
                      )}
                    </span>
                  </div>
                  <StatusChip tone={countActive > 0 ? 'success' : 'neutral'} dot>
                    {countActive > 0 ? '值班' : '空闲'}
                  </StatusChip>
                </button>
              );
            })
          ) : sidebarBotEntries.length === 0 ? (
            <div className="mb-p-12 mb-text-xs mb-muted">
              暂无可用的 Bot，请点击「新建自定义 Bot」创建。
            </div>
          ) : (
            sidebarBotEntries.map((entry) => {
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
                      <span className={styles.channelMeta}>流程 Bot · 发项目名即自动激活</span>
                    </div>
                    <Tag color="cyan" style={{ marginInlineEnd: 0 }}>
                      免开即用
                    </Tag>
                  </button>
                );
              }
              const b = entry.bot;
              const isWf = b.bot_kind === 'workflow';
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
                      {isWf ? '流程 Bot · 发项目名即跑' : b.workspace ? `值守 · ${b.workspace}` : '值守 · 全局'}
                    </span>
                  </div>
                  <Tag color={isWf ? 'blue' : undefined} style={{ marginInlineEnd: 0 }}>
                    {isWf ? '流程' : '值守'}
                  </Tag>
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
                <>
                  <Tag className="mb-mono">{activeBotInBotMode.id}</Tag>
                  <Tag color={activeBotInBotMode.bot_kind === 'workflow' ? 'blue' : undefined}>
                    {activeBotInBotMode.bot_kind === 'workflow' ? '流程 Bot' : '值守 Bot'}
                  </Tag>
                </>
              ) : viewMode === 'bot' && activePresetInBotMode ? (
                <Tag color="cyan">预设流程 · 首次发消息自动激活</Tag>
              ) : (
                <Tag className="mb-mono">WS:{currentWsTag}</Tag>
              )}
            </div>
            <div className={styles.chatSub}>
              {viewMode === 'bot' && activeBotInBotMode
                ? activeBotInBotMode.bot_kind === 'workflow'
                  ? '直接选择或发送项目名即可按内置流程自动执行，详情自动写入对应项目的「任务」卡。'
                  : '查看此 Bot 的全部派单与执行记录，详情自动同步至「任务」。'
                : '直接在此下发任务；自动在项目「任务」建卡留档，点击任务 ID 可直接打开完整详情。'}
            </div>
          </div>
          <div className={styles.chatActions}>
            {viewMode === 'bot' && activeBotInBotMode ? (
              <Button
                size="small"
                icon={<EditOutlined />}
                onClick={() => onEditBot(activeBotInBotMode)}
              >
                改提示词
              </Button>
            ) : (
              <Button
                size="small"
                icon={<SettingOutlined />}
                onClick={() => onOpenSettings('bots')}
              >
                管理本室 Bot
              </Button>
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
            <Button
              size="small"
              icon={<PlusOutlined />}
              onClick={() => onOpenNewBot(selectedWs === '__global__' ? '' : selectedWs)}
            >
              新建自定义 Bot
            </Button>
            <Button
              size="small"
              type="primary"
              icon={copiedRoomPrompt ? <CheckOutlined /> : <CopyOutlined />}
              onClick={() => void handleCopyRoomPrompt()}
            >
              {copiedRoomPrompt
                ? '已复制激活口令'
                : viewMode === 'bot'
                  ? '复制全局接单口令'
                  : '复制本项目值班室口令'}
            </Button>
            <Button
              size="small"
              icon={<ReloadOutlined />}
              loading={loadingMsgs}
              onClick={() => {
                void loadMessages();
                onRefreshBots();
              }}
            >
              刷新
            </Button>
            <Popconfirm
              title={
                viewMode === 'bot' && activeBotInBotMode
                  ? `确认清空「${activeBotInBotMode.name}」的全部聊天记录？`
                  : `确认清空「${currentWsLabel}」的全部聊天记录？`
              }
              okText="清空"
              cancelText="取消"
              disabled={messages.length === 0}
              onConfirm={() => void handleClearMessages()}
            >
              <Button
                size="small"
                danger
                icon={<DeleteOutlined />}
                disabled={messages.length === 0}
              >
                清空记录
              </Button>
            </Popconfirm>
          </div>
        </header>

        <div className={styles.botStrip}>
          <div className={styles.botStripLeft}>
            {viewMode === 'bot' && activeBotInBotMode ? (
              <>
                <span className={styles.botStripLabel}>绑定流程提示词：</span>
                <span
                  className="mb-text-xs mb-muted"
                  style={{
                    maxWidth: 520,
                    overflow: 'hidden',
                    textOverflow: 'ellipsis',
                    whiteSpace: 'nowrap',
                    display: 'inline-block',
                  }}
                  title={activeBotInBotMode.prompt}
                >
                  {activeBotInBotMode.prompt}
                </span>
              </>
            ) : viewMode === 'bot' && activePresetInBotMode ? (
              <>
                <span className={styles.botStripLabel}>预设流程说明：</span>
                <span
                  className="mb-text-xs mb-muted"
                  style={{
                    maxWidth: 520,
                    overflow: 'hidden',
                    textOverflow: 'ellipsis',
                    whiteSpace: 'nowrap',
                    display: 'inline-block',
                  }}
                  title={activePresetInBotMode.summary}
                >
                  {activePresetInBotMode.summary}
                </span>
              </>
            ) : (
              <>
                <span className={styles.botStripLabel}>当前值班成员：</span>
                {roomBots.length === 0 ? (
                  <Button
                    size="small"
                    type="link"
                    onClick={() => onOpenSettings('bots')}
                  >
                    去开启预设或新建 Bot
                  </Button>
                ) : (
                  roomBots.map((b) => (
                    <Tag
                      key={b.id}
                      color={targetBotId === b.id ? 'blue' : undefined}
                      onClick={() => setTargetBotId(b.id)}
                    >
                      <span>
                        {b.name} ({b.id}) · {b.status === 'active' ? '在线' : b.status}
                      </span>
                      {' '}
                      <EditOutlined
                        title="编辑此 Bot"
                        onClick={(e) => {
                          e.stopPropagation();
                          onEditBot(b);
                        }}
                      />
                    </Tag>
                  ))
                )}
              </>
            )}
          </div>
          <div className={styles.botStripRight}>
            {viewMode === 'bot' ? (
              <span className="mb-text-xs mb-muted">
                共 {groupedDispatches.length} 次派单 · 悬停状态看流程，点击行看详情
              </span>
            ) : (
              <Segmented
                size="small"
                value={feedFilter}
                onChange={(v) => setFeedFilter(v as 'all' | 'messages' | 'workers')}
                options={[
                  { label: `全部 (${messages.length + roomWorkers.length})`, value: 'all' },
                  { label: `任务 (${messages.length})`, value: 'messages' },
                  { label: `编码 (${roomWorkers.length})`, value: 'workers' },
                ]}
              />
            )}
          </div>
        </div>

        {(liveInflight || recentAudit) && (
          <div
            className="mb-row"
            style={{
              padding: '6px 14px',
              borderBottom: '1px solid var(--mb-border-subtle, rgba(0,0,0,0.06))',
              background: liveInflight
                ? 'var(--mb-accent-soft, rgba(22,119,255,0.07))'
                : 'var(--mb-bg-subtle, rgba(0,0,0,0.02))',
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

        <div className={styles.feed} ref={feedRef}>
          {viewMode === 'bot' ? (
            groupedDispatches.length === 0 ? (
              <div className={styles.emptyFeed}>
                这里是「
                {activeBotInBotMode?.name ||
                  (activePresetInBotMode
                    ? SIMPLE_TEMPLATE_COPY[activePresetInBotMode.id]?.title ||
                      activePresetInBotMode.name
                    : '流程 Bot')}
                」专属任务列表。
                <br />
                首次使用：点右上角「复制全局接单口令」，在 Gemini 配置 1 次即可全项目通用。
                <br />
                之后在下方点选项目或输入项目名回车，每次派单精简为 1 行展示，悬停状态可看全流程，点击查看执行详情与文件变更。
              </div>
            ) : (
              <div className={styles.dispatchList}>
                {groupedDispatches.map((d) => {
                  const statusMeta = getDispatchStatusMeta(d.latestStatus);
                  const isWaiting =
                    d.latestStatus === 'pending' || d.latestStatus === 'mail_sent';
                  const canCancel = isWaiting || d.latestStatus === 'queued';
                  const projectLabel =
                    !d.workspace || d.workspace === '__global__' ? '全局主机' : d.workspace;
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
                          <span className={styles.dispatchProject} title={projectLabel}>
                            {projectLabel}
                          </span>
                          <Tag className="mb-mono" style={{ marginInlineEnd: 0 }}>
                            {d.dispatchId}
                          </Tag>
                          <Tooltip title={tooltipContent} placement="topLeft">
                            <span
                              style={{ display: 'inline-flex', alignItems: 'center' }}
                              onClick={(e) => e.stopPropagation()}
                            >
                              <StatusChip tone={statusMeta.tone} dot>
                                {isWaiting
                                  ? `${statusMeta.label} · ${formatWaitDuration(d.createdAt)}`
                                  : statusMeta.label}
                              </StatusChip>
                            </span>
                          </Tooltip>
                          <RelativeTime value={d.updatedAt} />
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
                          icon={<RedoOutlined />}
                          loading={resendingId === d.dispatchId}
                          title={isWaiting ? '重新发送唤醒邮件' : '用相同指令重新派单'}
                          onClick={() => void handleResendDispatch(d)}
                        >
                          重发
                        </Button>
                        {d.taskId && d.workspace && (
                          <Button
                            size="small"
                            type="text"
                            onClick={() =>
                              setReplyToTask({ taskId: d.taskId, workspace: d.workspace })
                            }
                          >
                            追问
                          </Button>
                        )}
                        {canCancel && (
                          <Popconfirm
                            title={`确认取消待执行任务 ${d.dispatchId}？`}
                            okText="取消任务"
                            cancelText="保留"
                            onConfirm={() => void handleCancelDispatch(d.dispatchId)}
                          >
                            <Button size="small" type="text" danger>
                              取消
                            </Button>
                          </Popconfirm>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            )
          ) : feedEntries.length === 0 ? (
            <div className={styles.emptyFeed}>
              这里是「{currentWsLabel}」专属任务聊天室。
              <br />
              首次使用：点右上角「复制本项目值班室口令」，在 Gemini 新开一个空白对话粘贴发送。
              <br />
              之后直接在下方输入任务回车，发邮件、Gemini 接单、完成回执与后台自动编码记录都会出现在这里。
            </div>
          ) : (
            feedEntries.map((entry) => {
              if (entry.kind === 'worker') {
                const w = entry.data;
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
                      ? '自动编码中'
                      : '编码失败';
                return (
                  <div key={entry.key} className={styles.rowAgent}>
                    <div className={styles.bubbleWorker}>
                      <div className={styles.bubbleMeta}>
                        <CodeOutlined />
                        <Tag className="mb-mono">{w.id}</Tag>
                        <StatusChip tone={workerTone} dot>
                          {workerLabel}
                        </StatusChip>
                        <span>{w.engine}</span>
                        {w.workspace && <Tag>{w.workspace}</Tag>}
                        {w.branch && <Tag>{w.branch}</Tag>}
                        <RelativeTime value={w.created_at} />
                      </div>
                      <div className={styles.bubbleText}>{w.prompt}</div>
                      {w.preview_url && (
                        <div className={styles.workerFooter}>
                          <Button
                            size="small"
                            type="link"
                            icon={<ExportOutlined />}
                            href={w.preview_url}
                            target="_blank"
                            rel="noreferrer"
                          >
                            打开预览
                          </Button>
                        </div>
                      )}
                    </div>
                  </div>
                );
              }
              const m = entry.data;
              const meta = STAGE_LABEL[m.stage] || STAGE_LABEL.system;
              if (m.stage === 'mail_sent' || m.stage === 'system') {
                return (
                  <div key={entry.key} className={styles.rowSystem}>
                    <div className={styles.bubbleSystem}>
                      <StatusChip tone={meta.tone} dot>
                        {meta.label}
                      </StatusChip>
                      <span className="mb-mono">{m.dispatch_id}</span>
                      <span>{m.content}</span>
                      <RelativeTime value={m.created_at} />
                    </div>
                  </div>
                );
              }
              const isUser = m.stage === 'user_task';
              return (
                <div key={entry.key} className={isUser ? styles.rowUser : styles.rowAgent}>
                  <div className={isUser ? styles.bubbleUser : styles.bubbleAgent}>
                    <div className={styles.bubbleMeta}>
                      <Tag className="mb-mono">{m.dispatch_id}</Tag>
                      {m.task_id && m.workspace && (
                        <>
                          <Tag
                            color="geekblue"
                            icon={<FileTextOutlined />}
                            style={{ cursor: 'pointer' }}
                            onClick={() => void openTaskDrawer(m.workspace, m.task_id!)}
                          >
                            {m.task_id} 详情
                          </Tag>
                          <Button
                            size="small"
                            type="link"
                            style={{ padding: 0, height: 'auto', fontSize: 12 }}
                            onClick={() =>
                              setReplyToTask({ taskId: m.task_id!, workspace: m.workspace })
                            }
                          >
                            追问/续做
                          </Button>
                        </>
                      )}
                      <StatusChip tone={meta.tone} dot>
                        {meta.label}
                      </StatusChip>
                      {isUser && (m.status === 'pending' || m.status === 'mail_sent') && (
                        <Tag color="gold" style={{ marginInlineEnd: 0 }}>
                          已等待 {formatWaitDuration(m.created_at)} · 满 5 分钟自动补发
                        </Tag>
                      )}
                      {isUser && m.status === 'queued' && (
                        <Tag color="default" style={{ marginInlineEnd: 0 }}>
                          排队防冲突中
                        </Tag>
                      )}
                      {isUser &&
                        (m.status === 'pending' ||
                          m.status === 'mail_sent' ||
                          m.status === 'queued') && (
                          <Popconfirm
                            title={`确认取消待执行任务 ${m.dispatch_id}？`}
                            okText="取消任务"
                            cancelText="保留"
                            onConfirm={() => void handleCancelDispatch(m.dispatch_id)}
                          >
                            <Button
                              size="small"
                              type="link"
                              danger
                              style={{ padding: 0, height: 'auto', fontSize: 12 }}
                            >
                              取消
                            </Button>
                          </Popconfirm>
                        )}
                      {!isUser && (
                        <Button
                          size="small"
                          type="text"
                          icon={<CopyOutlined />}
                          title="复制回复内容"
                          onClick={() => void handleCopyBubbleText(m.content)}
                        />
                      )}
                      <span>{isUser ? `你 → ${m.bot_name || '项目 Bot'}` : `${m.sender} · ${m.bot_name || m.bot_id}`}</span>
                      <RelativeTime value={m.created_at} />
                    </div>
                    <div className={styles.bubbleText}>{m.content}</div>
                  </div>
                </div>
              );
            })
          )}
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
                background: 'var(--mb-accent-soft, rgba(22,119,255,0.08))',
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
          {viewMode === 'bot' && channelOptions.length > 1 && (
            <div className="mb-row-wrap" style={{ marginBottom: 6, gap: 6 }}>
              <span className="mb-text-xs mb-muted">快捷选项目：</span>
              {channelOptions
                .filter((c) => c.key !== '__global__')
                .slice(0, 5)
                .map((c) => (
                  <Tag
                    key={c.key}
                    color={botModeTargetWs === c.key ? 'blue' : undefined}
                    style={{ cursor: 'pointer', marginInlineEnd: 0 }}
                    onClick={() =>
                      setBotModeTargetWs((prev) => (prev === c.key ? '' : c.key))
                    }
                  >
                    {c.label}
                  </Tag>
                ))}
            </div>
          )}
          <div className={styles.composerTop}>
            <div className={styles.composerControls}>
              {viewMode === 'bot' ? (
                <Select
                  size="small"
                  className={styles.botSelect}
                  allowClear
                  value={botModeTargetWs || undefined}
                  onChange={(v) => setBotModeTargetWs(v || '')}
                  placeholder="目标项目（也可直接打项目名）"
                  options={workspaces.map((w) => ({ label: `项目: ${w.name}`, value: w.name }))}
                />
              ) : (
                <Select
                  size="small"
                  className={styles.botSelect}
                  value={targetBotId || '__auto__'}
                  onChange={(v) => setTargetBotId(v === '__auto__' ? '' : v)}
                  options={[
                    { label: '自动指派本项目 Bot', value: '__auto__' },
                    ...roomBots.map((b) => ({
                      label: `${b.bot_kind === 'workflow' ? '[流程] ' : ''}@${b.name} (${b.id})`,
                      value: b.id,
                    })),
                  ]}
                />
              )}
              <Switch
                size="small"
                checked={sendWakeEmail}
                onChange={setSendWakeEmail}
                checkedChildren="发秒级唤醒邮件"
                unCheckedChildren="仅入队等定时"
              />
            </div>
            <span className={styles.chatSub}>Ctrl + Enter 快速下发</span>
          </div>
          <div className={styles.composerInputRow}>
            <Input.TextArea
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              placeholder={
                viewMode === 'bot' && activeBotInBotMode
                  ? `发项目名给「${activeBotInBotMode.name}」（如：fav），或补充简短要求，留空直接按上方选中的项目开跑...`
                  : `给「${currentWsLabel}」下发任务，例如：检查最近报错并给出修复方案...`
              }
              autoSize={{ minRows: 2, maxRows: 4 }}
              onKeyDown={(e) => {
                if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
                  e.preventDefault();
                  void handleDispatch();
                }
              }}
            />
            <Button
              type="primary"
              icon={<SendOutlined />}
              loading={sending}
              onClick={() => void handleDispatch()}
            >
              {viewMode === 'bot' ? '派给此 Bot' : '下发任务'}
            </Button>
          </div>
        </div>
      </section>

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

      <BotDispatchDetailDrawer
        open={Boolean(activeDetailDispatch)}
        dispatch={activeDetailDispatch}
        onClose={() => setDetailDispatchId(null)}
        onResend={(d) => void handleResendDispatch(d)}
        onCancel={(dispatchId) => void handleCancelDispatch(dispatchId)}
        onFollowUp={(d) => {
          if (d.taskId && d.workspace) {
            setReplyToTask({ taskId: d.taskId, workspace: d.workspace });
          }
          setDetailDispatchId(null);
        }}
        onOpenTaskCard={(ws, taskId) => void openTaskDrawer(ws, taskId)}
        onOpenSnapshotDiff={(snapId) => void handleOpenSnapshotDiff(snapId)}
      />

      <SnapshotDiffDrawer
        open={diffOpen}
        loading={diffLoading}
        data={diffData}
        onClose={() => setDiffOpen(false)}
      />
    </div>
  );
}
