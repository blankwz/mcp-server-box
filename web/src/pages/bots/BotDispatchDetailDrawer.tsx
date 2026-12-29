import { useEffect, useMemo, useRef, useState } from 'react';
import { Button, Popconfirm, Steps, message } from 'antd';
import {
  ClockCircleOutlined,
  CopyOutlined,
  DiffOutlined,
  EditOutlined,
  FileTextOutlined,
  RedoOutlined,
  StopOutlined,
} from '@ant-design/icons';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { AuditRecord, SnapshotItem, apiFetch } from '../../api';
import { DetailDrawer, ListSkeleton, RelativeTime, Section, StatusChip } from '../../components/ui';
import type { BotDispatchMessageItem } from './BotChatroomWorkspace';

export interface GroupedBotDispatch {
  dispatchId: string;
  workspace: string;
  botId: string;
  botName: string;
  taskId: string;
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
  onClose: () => void;
  onResend: (d: GroupedBotDispatch) => void;
  onFillEdit?: (d: GroupedBotDispatch) => void;
  onCancel: (dispatchId: string, force?: boolean) => void;
  onFollowUp: (d: GroupedBotDispatch) => void;
  onOpenTaskCard: (workspace: string, taskId: string) => void;
  onOpenSnapshotDiff?: (snapshotId: number) => void;
}

export function BotDispatchDetailDrawer({
  open,
  dispatch,
  onClose,
  onResend,
  onFillEdit,
  onCancel,
  onFollowUp,
  onOpenTaskCard,
  onOpenSnapshotDiff,
}: Props) {
  const [loadingTrace, setLoadingTrace] = useState(false);
  const [audits, setAudits] = useState<AuditRecord[]>([]);
  const [snapshots, setSnapshots] = useState<SnapshotItem[]>([]);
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
      return;
    }
    let cancelled = false;
    const isNewTarget = prevDispatchIdRef.current !== dispatchId;
    prevDispatchIdRef.current = dispatchId;

    const loadTrace = async (showSkeleton: boolean) => {
      if (showSkeleton) {
        setAudits([]);
        setSnapshots([]);
        setLoadingTrace(true);
      }
      try {
        const ws = dispatchWs && dispatchWs !== '__global__' ? dispatchWs : '';
        const [audRes, snapRes] = await Promise.all([
          apiFetch<{ items?: AuditRecord[] } | AuditRecord[]>(
            `/api/admin/audits?limit=30${ws ? `&workspace=${encodeURIComponent(ws)}` : ''}`
          ).catch(() => []),
          ws && dispatchTaskId
            ? apiFetch<{ snapshots?: SnapshotItem[] }>(
                `/api/admin/workspaces/${encodeURIComponent(ws)}/tasks/${encodeURIComponent(dispatchTaskId)}/snapshots`
              ).catch(() => ({ snapshots: [] as SnapshotItem[] }))
            : Promise.resolve({ snapshots: [] as SnapshotItem[] }),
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
                <span className="mb-muted">执行阶段</span>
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
                      <StatusChip tone="accent" dot>
                        {snap.operation || 'edit'}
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
                    </div>
                  </div>
                ))}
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
