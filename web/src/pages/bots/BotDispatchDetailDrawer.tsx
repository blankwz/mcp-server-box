import { useEffect, useMemo, useRef, useState } from 'react';
import { Button, Input, Popconfirm, Select, Steps, Tag, message } from 'antd';
import {
  BranchesOutlined,
  ClockCircleOutlined,
  CopyOutlined,
  DiffOutlined,
  EditOutlined,
  FileTextOutlined,
  RedoOutlined,
  RollbackOutlined,
  StopOutlined,
} from '@ant-design/icons';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { AuditRecord, SnapshotItem, WorkspaceItem, apiFetch } from '../../api';
import { DetailDrawer, ListSkeleton, RelativeTime, Section, StatusChip } from '../../components/ui';
import type { BotDispatchMessageItem } from './BotChatroomWorkspace';
import type { BotBlueprintItem } from './botFactoryTypes';

export interface GroupedBotDispatch {
  dispatchId: string;
  workspace: string;
  botId: string;
  botName: string;
  taskId: string;
  parentDispatchId?: string;
  promptContent: string;
  latestStage: string;
  latestStatus: string;
  latestSummary: string;
  createdAt: string;
  updatedAt: string;
  events: BotDispatchMessageItem[];
}

const STAGE_META: Record<
  string,
  { label: string; tone: 'accent' | 'success' | 'warning' | 'danger' | 'neutral' }
> = {
  user_task: { label: '已下发', tone: 'accent' },
  pending: { label: '待发邮件', tone: 'accent' },
  mail_sent: { label: '已发邮件', tone: 'accent' },
  queued: { label: '排队中', tone: 'neutral' },
  received: { label: '已接单', tone: 'warning' },
  working: { label: '执行中', tone: 'warning' },
  done: { label: '已完成', tone: 'success' },
  failed: { label: '失败', tone: 'danger' },
  cancelled: { label: '已取消', tone: 'neutral' },
  system: { label: '系统', tone: 'neutral' },
};

export function getDispatchStatusMeta(status: string) {
  return STAGE_META[status] || STAGE_META.system;
}

export function formatDurationMs(ms: number): string {
  const secs = Math.max(0, Math.floor(ms / 1000));
  if (secs < 60) return `${secs}s`;
  const mins = Math.floor(secs / 60);
  const rem = secs % 60;
  if (mins < 60) return `${mins}m ${rem}s`;
  const hrs = Math.floor(mins / 60);
  const remMins = mins % 60;
  return `${hrs}h ${remMins}m`;
}

function computeStepProgress(dispatch: GroupedBotDispatch): {
  current: number;
  status: 'process' | 'finish' | 'error' | 'wait';
  finalTitle: string;
} {
  const s = dispatch.latestStatus;
  if (s === 'done') return { current: 4, status: 'finish', finalTitle: '已完成' };
  if (s === 'failed') return { current: 4, status: 'error', finalTitle: '执行失败' };
  if (s === 'cancelled') return { current: 4, status: 'error', finalTitle: '已取消' };
  if (s === 'working') return { current: 3, status: 'process', finalTitle: '完成' };
  if (s === 'received') return { current: 2, status: 'process', finalTitle: '完成' };
  if (s === 'mail_sent') return { current: 1, status: 'process', finalTitle: '完成' };
  return { current: 0, status: 'process', finalTitle: '完成' };
}

interface Props {
  open: boolean;
  dispatch: GroupedBotDispatch | null;
  workspaces?: WorkspaceItem[];
  bots?: BotBlueprintItem[];
  onClose: () => void;
  onResend: (d: GroupedBotDispatch) => void;
  onFillEdit?: (d: GroupedBotDispatch) => void;
  onCancel: (dispatchId: string, force?: boolean) => void;
  onFollowUp: (d: GroupedBotDispatch) => void;
  onOpenTaskCard: (workspace: string, taskId: string) => void;
  onOpenSnapshotDiff?: (snapshotId: number) => void;
  onSelectDispatchId?: (dispatchId: string, workspace?: string) => void;
  onRefreshMessages?: () => void;
}

export function BotDispatchDetailDrawer({
  open,
  dispatch,
  workspaces = [],
  bots = [],
  onClose,
  onResend,
  onFillEdit,
  onCancel,
  onFollowUp,
  onOpenTaskCard,
  onOpenSnapshotDiff,
  onSelectDispatchId,
  onRefreshMessages,
}: Props) {
  const [loadingTrace, setLoadingTrace] = useState(false);
  const [audits, setAudits] = useState<AuditRecord[]>([]);
  const [snapshots, setSnapshots] = useState<SnapshotItem[]>([]);
  const [children, setChildren] = useState<BotDispatchMessageItem[]>([]);
  const [parentId, setParentId] = useState<string>('');
  const [delegateOpen, setDelegateOpen] = useState(false);
  const [delegateWs, setDelegateWs] = useState<string>('');
  const [delegateBotId, setDelegateBotId] = useState<string>('');
  const [delegateContent, setDelegateContent] = useState<string>('');
  const [delegating, setDelegating] = useState(false);
  const [rollingBackId, setRollingBackId] = useState<number | 'all' | null>(null);
  const [nowTick, setNowTick] = useState(() => Date.now());

  const dispatchId = dispatch?.dispatchId || '';
  const dispatchWs = dispatch?.workspace || '';
  const dispatchTaskId = dispatch?.taskId || '';
  const dispatchCreatedAt = dispatch?.createdAt || '';
  const dispatchUpdatedAt = dispatch?.updatedAt || '';
  const dispatchLatestStatus = dispatch?.latestStatus || '';
  const prevDispatchIdRef = useRef('');

  const isTerminal =
    dispatchLatestStatus === 'done' ||
    dispatchLatestStatus === 'failed' ||
    dispatchLatestStatus === 'cancelled';

  useEffect(() => {
    if (!open || !dispatchId) {
      prevDispatchIdRef.current = '';
      setAudits([]);
      setSnapshots([]);
      setChildren([]);
      setParentId('');
      setDelegateOpen(false);
      return;
    }
    let cancelled = false;
    const isNewTarget = prevDispatchIdRef.current !== dispatchId;
    prevDispatchIdRef.current = dispatchId;

    const loadTrace = async (showSkeleton: boolean) => {
      if (showSkeleton) {
        setAudits([]);
        setSnapshots([]);
        setChildren([]);
        setParentId('');
        setDelegateOpen(false);
        setDelegateContent('');
        setDelegateBotId('');
        setLoadingTrace(true);
      }
      try {
        const ws = dispatchWs && dispatchWs !== '__global__' ? dispatchWs : '';
        const [audRes, snapRes, childRes] = await Promise.all([
          apiFetch<{ items?: AuditRecord[] } | AuditRecord[]>(
            `/api/admin/audits?limit=30${ws ? `&workspace=${encodeURIComponent(ws)}` : ''}`
          ).catch(() => []),
          ws && dispatchTaskId
            ? apiFetch<{ snapshots?: SnapshotItem[] }>(
                `/api/admin/workspaces/${encodeURIComponent(ws)}/tasks/${encodeURIComponent(dispatchTaskId)}/snapshots`
              ).catch(() => ({ snapshots: [] as SnapshotItem[] }))
            : Promise.resolve({ snapshots: [] as SnapshotItem[] }),
          apiFetch<{ parent_dispatch_id?: string; children?: BotDispatchMessageItem[] }>(
            `/api/admin/bots/dispatch/${encodeURIComponent(dispatchId)}/children`
          ).catch(() => ({ parent_dispatch_id: '', children: [] as BotDispatchMessageItem[] })),
        ]);
        if (cancelled) return;
        const parsedStart = Date.parse(dispatchCreatedAt);
        const hasValidStart = Number.isFinite(parsedStart) && parsedStart > 0;
        const startMs = parsedStart - 5_000;
        const parsedEnd = Date.parse(dispatchUpdatedAt);
        const endMs = isTerminal
          ? (Number.isFinite(parsedEnd) && parsedEnd > 0 ? parsedEnd : Date.now()) + 60_000
          : Number.POSITIVE_INFINITY;
        const inWindow = (iso: string) => {
          if (!hasValidStart) return false;
          const t = Date.parse(iso);
          return Number.isFinite(t) && t >= startMs && t <= endMs;
        };
        const rawAudits = Array.isArray(audRes)
          ? audRes
          : Array.isArray(audRes?.items)
            ? audRes.items
            : [];
        setAudits(rawAudits.filter((a) => inWindow(a.timestamp)).slice(0, 15));
        setSnapshots(Array.isArray(snapRes?.snapshots) ? snapRes.snapshots : []);
        setChildren(Array.isArray(childRes?.children) ? childRes.children : []);
        setParentId(childRes?.parent_dispatch_id || dispatch?.parentDispatchId || '');
      } finally {
        if (!cancelled) setLoadingTrace(false);
      }
    };
    void loadTrace(isNewTarget);
    const timer = !isTerminal
      ? window.setInterval(() => {
          setNowTick(Date.now());
          void loadTrace(false);
        }, 5_000)
      : undefined;
    return () => {
      cancelled = true;
      if (timer !== undefined) window.clearInterval(timer);
    };
  }, [
    open,
    dispatchId,
    dispatchWs,
    dispatchTaskId,
    dispatchCreatedAt,
    dispatchUpdatedAt,
    dispatchLatestStatus,
    isTerminal,
  ]);

  const canCancel = Boolean(
    dispatch &&
      (dispatch.latestStatus === 'pending' ||
        dispatch.latestStatus === 'mail_sent' ||
        dispatch.latestStatus === 'queued')
  );
  const canForceCancel = Boolean(
    dispatch &&
      (dispatch.latestStatus === 'received' || dispatch.latestStatus === 'working')
  );

  const meta = useMemo(
    () => (dispatch ? getDispatchStatusMeta(dispatch.latestStatus) : STAGE_META.system),
    [dispatch]
  );

  const stepProgress = useMemo(
    () => (dispatch ? computeStepProgress(dispatch) : null),
    [dispatch]
  );

  const durationText = useMemo(() => {
    if (!dispatch) return '';
    const startMs = Date.parse(dispatch.createdAt);
    if (!Number.isFinite(startMs)) return '';
    const endMs = isTerminal ? Date.parse(dispatch.updatedAt) || nowTick : nowTick;
    return formatDurationMs(endMs - startMs);
  }, [dispatch, isTerminal, nowTick]);

  const handleCopy = async (text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      message.success('已复制');
    } catch {
      message.error('复制失败');
    }
  };

  const unrolledSnapshots = useMemo(
    () => snapshots.filter((s) => !s.rolled_back),
    [snapshots]
  );

  const handleRollbackSingle = async (snap: SnapshotItem) => {
    setRollingBackId(snap.id);
    try {
      await apiFetch(`/api/admin/snapshots/${snap.id}/rollback`, { method: 'POST' });
      message.success(`已回滚文件：${snap.rel_path}`);
      setSnapshots((prev) =>
        prev.map((s) => (s.id === snap.id ? { ...s, rolled_back: true } : s))
      );
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '回滚失败');
    } finally {
      setRollingBackId(null);
    }
  };

  const handleRollbackAll = async () => {
    const ids = unrolledSnapshots.map((s) => s.id);
    if (ids.length === 0) return;
    setRollingBackId('all');
    try {
      const res = await apiFetch<{ succeeded?: number; failed?: number }>(
        '/api/admin/snapshots/batch-rollback',
        {
          method: 'POST',
          body: JSON.stringify({ ids }),
        }
      );
      message.success(
        `已回滚本单 ${res.succeeded ?? ids.length} 处文件变更${res.failed ? `（${res.failed} 处失败）` : ''}`
      );
      setSnapshots((prev) =>
        prev.map((s) => (ids.includes(s.id) ? { ...s, rolled_back: true } : s))
      );
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '批量回滚失败');
    } finally {
      setRollingBackId(null);
    }
  };

  const handleDelegateSubtask = async () => {
    if (!dispatchId || !delegateContent.trim()) {
      message.warning('请输入委派给子 Bot 的任务内容');
      return;
    }
    setDelegating(true);
    try {
      const res = await apiFetch<{ dispatch_id?: string; queued?: boolean }>(
        `/api/admin/bots/dispatch/${encodeURIComponent(dispatchId)}/delegate`,
        {
          method: 'POST',
          body: JSON.stringify({
            workspace: delegateWs || (dispatchWs !== '__global__' ? dispatchWs : ''),
            bot_id: delegateBotId,
            content: delegateContent.trim(),
            send_wake_email: true,
          }),
        }
      );
      message.success(
        `已拆分委派子任务 ${res.dispatch_id || ''}${res.queued ? '（已加入项目队列）' : ''}`
      );
      setDelegateContent('');
      setDelegateOpen(false);
      const childRes = await apiFetch<{ children?: BotDispatchMessageItem[] }>(
        `/api/admin/bots/dispatch/${encodeURIComponent(dispatchId)}/children`
      ).catch(() => ({ children: [] as BotDispatchMessageItem[] }));
      setChildren(Array.isArray(childRes.children) ? childRes.children : []);
      onRefreshMessages?.();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '委派子任务失败');
    } finally {
      setDelegating(false);
    }
  };

  return (
    <DetailDrawer
      open={open}
      onClose={onClose}
      size="lg"
      title={
        dispatch
          ? `${dispatch.workspace && dispatch.workspace !== '__global__' ? dispatch.workspace : '全局主机'} · ${dispatch.dispatchId}`
          : '执行详情'
      }
      subtitle={
        dispatch
          ? `${dispatch.botName || dispatch.botId}${durationText ? ` · ${isTerminal ? '总耗时' : '已耗时'} ${durationText}` : ''}`
          : undefined
      }
      statusChip={
        dispatch ? (
          <StatusChip tone={meta.tone} dot>
            {meta.label}
          </StatusChip>
        ) : undefined
      }
      headerExtra={
        dispatch ? (
          <div className="mb-row" style={{ gap: 6 }}>
            {onFillEdit && (
              <Button
                size="small"
                icon={<EditOutlined />}
                onClick={() => {
                  onFillEdit(dispatch);
                  onClose();
                }}
              >
                填入修改
              </Button>
            )}
            <Button
              size="small"
              icon={<RedoOutlined />}
              onClick={() => onResend(dispatch)}
            >
              重新发送
            </Button>
            {dispatch.taskId && dispatch.workspace && dispatch.workspace !== '__global__' && (
              <Button
                size="small"
                icon={<FileTextOutlined />}
                onClick={() => onOpenTaskCard(dispatch.workspace, dispatch.taskId)}
              >
                任务卡 {dispatch.taskId}
              </Button>
            )}
            {canCancel && (
              <Popconfirm
                title={`确认取消待执行任务 ${dispatch.dispatchId}？`}
                okText="取消任务"
                cancelText="保留"
                onConfirm={() => {
                  onCancel(dispatch.dispatchId, false);
                  onClose();
                }}
              >
                <Button size="small" danger icon={<StopOutlined />}>
                  取消
                </Button>
              </Popconfirm>
            )}
            {canForceCancel && (
              <Popconfirm
                title={`强制终止执行中任务 ${dispatch.dispatchId}？`}
                description="将立即释放该项目并发锁，并自动启动队列中的下一条任务。"
                okText="强制终止"
                okButtonProps={{ danger: true }}
                cancelText="保留"
                onConfirm={() => {
                  onCancel(dispatch.dispatchId, true);
                  onClose();
                }}
              >
                <Button size="small" danger icon={<StopOutlined />}>
                  强停
                </Button>
              </Popconfirm>
            )}
          </div>
        ) : undefined
      }
      footer={
        dispatch ? (
          <>
            {dispatch.taskId && dispatch.workspace && dispatch.workspace !== '__global__' && (
              <Button
                onClick={() => {
                  onFollowUp(dispatch);
                  onClose();
                }}
              >
                追问 / 续做此任务
              </Button>
            )}
            <Button type="primary" onClick={onClose}>
              关闭
            </Button>
          </>
        ) : undefined
      }
    >
      {dispatch && (
        <div className="mb-stack-16">
          {stepProgress && (
            <div
              style={{
                padding: '12px 14px',
                borderRadius: 10,
                border: '1px solid var(--mb-border)',
                background: 'var(--mb-bg-subtle)',
              }}
            >
              <div
                className="mb-row"
                style={{ justifyContent: 'space-between', marginBottom: 10, fontSize: 12 }}
              >
                <div className="mb-row" style={{ gap: 8 }}>
                  <span className="mb-muted">执行阶段</span>
                  {parentId && (
                    <Tag
                      className="mb-mono"
                      style={{ marginInlineEnd: 0, cursor: onSelectDispatchId ? 'pointer' : 'default' }}
                      onClick={() => onSelectDispatchId?.(parentId)}
                    >
                      由主任务 {parentId} 委派
                    </Tag>
                  )}
                </div>
                {durationText && (
                  <span className="mb-mono mb-muted" style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
                    <ClockCircleOutlined />
                    {isTerminal ? `总耗时 ${durationText}` : `已耗时 ${durationText}`}
                  </span>
                )}
              </div>
              <Steps
                size="small"
                current={stepProgress.current}
                status={stepProgress.status}
                items={[
                  { title: dispatch.latestStatus === 'queued' ? '排队中' : '已下发' },
                  { title: '唤醒邮件' },
                  { title: '已接单' },
                  { title: '执行中' },
                  { title: stepProgress.finalTitle },
                ]}
              />
            </div>
          )}

          <Section title={`委派子任务 (${children.filter((c) => c.status === 'done').length}/${children.length})`}>
            <div className="mb-stack-8">
              <div className="mb-row" style={{ justifyContent: 'space-between' }}>
                <span className="mb-text-xs mb-muted">
                  可拆分任务并行委派给其他 Bot 或项目，子任务完成后自动汇总回本单
                </span>
                <Button
                  size="small"
                  icon={<BranchesOutlined />}
                  onClick={() => {
                    setDelegateWs(dispatchWs && dispatchWs !== '__global__' ? dispatchWs : '');
                    setDelegateOpen((v) => !v);
                  }}
                >
                  {delegateOpen ? '收起' : '拆分委派'}
                </Button>
              </div>
              {delegateOpen && (
                <div
                  className="mb-stack-8"
                  style={{
                    padding: '10px 12px',
                    borderRadius: 8,
                    border: '1px solid var(--mb-border)',
                    background: 'var(--mb-bg-subtle)',
                  }}
                >
                  <div className="mb-row" style={{ gap: 8 }}>
                    <Select
                      size="small"
                      allowClear
                      showSearch
                      style={{ flex: 1 }}
                      placeholder="目标项目（留空沿用当前）"
                      value={delegateWs || undefined}
                      onChange={(v) => setDelegateWs(v || '')}
                      options={workspaces.map((w) => ({ label: w.name, value: w.name }))}
                    />
                    <Select
                      size="small"
                      allowClear
                      style={{ flex: 1 }}
                      placeholder="目标 Bot（留空自动指派）"
                      value={delegateBotId || undefined}
                      onChange={(v) => setDelegateBotId(v || '')}
                      options={bots.map((b) => ({ label: b.name, value: b.id }))}
                    />
                  </div>
                  <div className="mb-row" style={{ gap: 8 }}>
                    <Input
                      size="small"
                      value={delegateContent}
                      onChange={(e) => setDelegateContent(e.target.value)}
                      placeholder="输入委派子任务要求（回车下发）..."
                      onPressEnter={() => void handleDelegateSubtask()}
                    />
                    <Button
                      size="small"
                      type="primary"
                      loading={delegating}
                      onClick={() => void handleDelegateSubtask()}
                    >
                      委派
                    </Button>
                  </div>
                </div>
              )}
              {children.length > 0 && (
                <div className="mb-stack-8">
                  {children.map((ch) => {
                    const chMeta = getDispatchStatusMeta(ch.status);
                    return (
                      <div
                        key={ch.dispatch_id}
                        className="mb-row"
                        style={{
                          justifyContent: 'space-between',
                          padding: '8px 10px',
                          borderRadius: 8,
                          border: '1px solid var(--mb-border)',
                          cursor: onSelectDispatchId ? 'pointer' : 'default',
                          gap: 8,
                        }}
                        onClick={() => onSelectDispatchId?.(ch.dispatch_id, ch.workspace)}
                      >
                        <div className="mb-row" style={{ gap: 6, minWidth: 0 }}>
                          <span className="mb-mono mb-text-xs">{ch.dispatch_id}</span>
                          <StatusChip tone={chMeta.tone} dot>
                            {chMeta.label}
                          </StatusChip>
                          <Tag style={{ marginInlineEnd: 0 }}>
                            {ch.workspace || '全局主机'}
                          </Tag>
                          <span
                            className="mb-text-xs mb-muted"
                            style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}
                            title={ch.content}
                          >
                            {ch.bot_name}: {ch.content}
                          </span>
                        </div>
                        <span className="mb-text-xs mb-muted" style={{ flexShrink: 0 }}>
                          <RelativeTime value={ch.created_at} />
                        </span>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          </Section>

          <Section title="流程与回执">
            <div className="mb-stack-8">
              {dispatch.events.map((ev) => {
                const evMeta = getDispatchStatusMeta(ev.stage);
                return (
                  <div
                    key={ev.id}
                    style={{
                      padding: '10px 12px',
                      borderRadius: 8,
                      border: '1px solid var(--mb-border)',
                      background: 'var(--mb-bg-subtle)',
                    }}
                  >
                    <div
                      className="mb-row"
                      style={{ justifyContent: 'space-between', marginBottom: 6 }}
                    >
                      <div className="mb-row" style={{ gap: 6 }}>
                        <StatusChip tone={evMeta.tone} dot>
                          {evMeta.label}
                        </StatusChip>
                        <span className="mb-text-xs mb-muted">{ev.sender}</span>
                        <span className="mb-text-xs mb-muted">
                          <RelativeTime value={ev.created_at} />
                        </span>
                      </div>
                      <Button
                        size="small"
                        type="text"
                        icon={<CopyOutlined />}
                        title="复制内容"
                        onClick={() => void handleCopy(ev.content)}
                      />
                    </div>
                    <div
                      style={{
                        fontSize: 13,
                        lineHeight: 1.6,
                        wordBreak: 'break-word',
                        color: 'var(--mb-text)',
                      }}
                    >
                      <ReactMarkdown remarkPlugins={[remarkGfm]}>
                        {ev.content}
                      </ReactMarkdown>
                    </div>
                  </div>
                );
              })}
              {dispatch.latestStatus === 'cancelled' &&
                !dispatch.events.some((e) => e.stage === 'cancelled') && (
                  <div
                    style={{
                      padding: '8px 12px',
                      borderRadius: 8,
                      border: '1px solid var(--mb-border)',
                      background: 'var(--mb-bg-subtle)',
                    }}
                  >
                    <StatusChip tone="neutral" dot>
                      已取消
                    </StatusChip>
                  </div>
                )}
            </div>
          </Section>

          {snapshots.length > 0 && (
            <Section title={`文件变更快照 (${snapshots.length})`}>
              {unrolledSnapshots.length > 0 && (
                <div className="mb-row" style={{ justifyContent: 'space-between', marginBottom: 8 }}>
                  <span className="mb-text-xs mb-muted">
                    发现 {unrolledSnapshots.length} 处未回滚的文件修改，可随时一键撤销恢复
                  </span>
                  <Popconfirm
                    title={`确认回滚本单全部 ${unrolledSnapshots.length} 处文件修改？`}
                    description="将按逆序恢复本任务修改的所有文件至修改前状态。"
                    okText="全部回滚"
                    okButtonProps={{ danger: true }}
                    cancelText="取消"
                    onConfirm={() => void handleRollbackAll()}
                  >
                    <Button
                      size="small"
                      danger
                      icon={<RollbackOutlined />}
                      loading={rollingBackId === 'all'}
                    >
                      回滚全部 ({unrolledSnapshots.length})
                    </Button>
                  </Popconfirm>
                </div>
              )}
              <div className="mb-stack-8">
                {snapshots.slice(0, 15).map((snap) => (
                  <div
                    key={snap.id}
                    className="mb-row"
                    style={{
                      justifyContent: 'space-between',
                      padding: '6px 10px',
                      borderRadius: 8,
                      border: '1px solid var(--mb-border)',
                      gap: 8,
                    }}
                  >
                    <div className="mb-row" style={{ gap: 6, minWidth: 0 }}>
                      <StatusChip tone={snap.rolled_back ? 'neutral' : 'accent'} dot>
                        {snap.rolled_back ? '已回滚' : snap.operation || 'edit'}
                      </StatusChip>
                      <span
                        className="mb-mono mb-text-xs"
                        style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}
                        title={snap.rel_path}
                      >
                        {snap.rel_path}
                      </span>
                    </div>
                    <div className="mb-row" style={{ gap: 6, flexShrink: 0 }}>
                      <span className="mb-text-xs mb-muted">
                        <RelativeTime value={snap.timestamp} />
                      </span>
                      {onOpenSnapshotDiff && (
                        <Button
                          size="small"
                          type="link"
                          icon={<DiffOutlined />}
                          style={{ padding: 0 }}
                          onClick={() => onOpenSnapshotDiff(snap.id)}
                        >
                          看 Diff
                        </Button>
                      )}
                      {!snap.rolled_back && (
                        <Popconfirm
                          title={`回滚文件 ${snap.rel_path}？`}
                          okText="回滚"
                          okButtonProps={{ danger: true }}
                          cancelText="取消"
                          onConfirm={() => void handleRollbackSingle(snap)}
                        >
                          <Button
                            size="small"
                            type="link"
                            danger
                            icon={<RollbackOutlined />}
                            loading={rollingBackId === snap.id}
                            style={{ padding: 0 }}
                          >
                            回滚
                          </Button>
                        </Popconfirm>
                      )}
                    </div>
                  </div>
                ))}
                {snapshots.length > 15 && (
                  <div className="mb-text-xs mb-muted">
                    仅展示前 15 项（共 {snapshots.length} 项；「回滚全部」会覆盖全部未回滚快照）
                  </div>
                )}
              </div>
            </Section>
          )}

          <Section title={`工具调用 (${audits.length})`}>
            {loadingTrace ? (
              <ListSkeleton rows={2} />
            ) : audits.length === 0 ? (
              <div className="mb-text-xs mb-muted">暂无工具调用记录（可能尚未被 Gemini 唤醒接单）。</div>
            ) : (
              <div className="mb-stack-8">
                {audits.map((a) => (
                  <div
                    key={a.id}
                    className="mb-row"
                    style={{
                      justifyContent: 'space-between',
                      padding: '6px 10px',
                      borderRadius: 8,
                      border: '1px solid var(--mb-border)',
                      gap: 8,
                    }}
                  >
                    <div className="mb-row" style={{ gap: 6, minWidth: 0 }}>
                      <StatusChip tone={a.status === 'ok' ? 'success' : 'danger'} dot>
                        {a.tool_name}
                      </StatusChip>
                      <span
                        className="mb-text-xs mb-muted"
                        style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}
                        title={a.args_summary}
                      >
                        {a.args_summary}
                      </span>
                    </div>
                    <span className="mb-text-xs mb-muted" style={{ flexShrink: 0 }}>
                      {a.duration_ms}ms · <RelativeTime value={a.timestamp} />
                    </span>
                  </div>
                ))}
              </div>
            )}
          </Section>
        </div>
      )}
    </DetailDrawer>
  );
}
