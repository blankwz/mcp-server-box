import { useEffect, useMemo, useRef, useState } from 'react';
import { Button, Popconfirm, Tag, message } from 'antd';
import {
  CopyOutlined,
  DiffOutlined,
  FileTextOutlined,
  RedoOutlined,
  StopOutlined,
} from '@ant-design/icons';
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

interface Props {
  open: boolean;
  dispatch: GroupedBotDispatch | null;
  onClose: () => void;
  onResend: (d: GroupedBotDispatch) => void;
  onCancel: (dispatchId: string) => void;
  onFollowUp: (d: GroupedBotDispatch) => void;
  onOpenTaskCard: (workspace: string, taskId: string) => void;
  onOpenSnapshotDiff: (snapId: number) => void;
}

export function BotDispatchDetailDrawer({
  open,
  dispatch,
  onClose,
  onResend,
  onCancel,
  onFollowUp,
  onOpenTaskCard,
  onOpenSnapshotDiff,
}: Props) {
  const [loadingTrace, setLoadingTrace] = useState(false);
  const [audits, setAudits] = useState<AuditRecord[]>([]);
  const [snapshots, setSnapshots] = useState<SnapshotItem[]>([]);

  const dispatchId = dispatch?.dispatchId || '';
  const dispatchWs = dispatch?.workspace || '';
  const dispatchCreatedAt = dispatch?.createdAt || '';
  const dispatchUpdatedAt = dispatch?.updatedAt || '';
  const dispatchLatestStatus = dispatch?.latestStatus || '';
  const prevDispatchIdRef = useRef('');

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
    const isTerminal =
      dispatchLatestStatus === 'done' ||
      dispatchLatestStatus === 'failed' ||
      dispatchLatestStatus === 'cancelled';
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
          ws
            ? apiFetch<SnapshotItem[] | { items?: SnapshotItem[] }>(
                `/api/admin/snapshots?workspace=${encodeURIComponent(ws)}&limit=20`
              ).catch(() => [])
            : Promise.resolve([]),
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
        const rawSnaps = Array.isArray(snapRes)
          ? snapRes
          : Array.isArray(snapRes?.items)
            ? snapRes.items
            : [];
        setSnapshots(rawSnaps.filter((s) => inWindow(s.timestamp)).slice(0, 12));
      } finally {
        if (!cancelled) setLoadingTrace(false);
      }
    };
    void loadTrace(isNewTarget);
    const timer = !isTerminal ? window.setInterval(() => void loadTrace(false), 5_000) : undefined;
    return () => {
      cancelled = true;
      if (timer !== undefined) window.clearInterval(timer);
    };
  }, [open, dispatchId, dispatchWs, dispatchCreatedAt, dispatchUpdatedAt, dispatchLatestStatus]);

  const canCancel = Boolean(
    dispatch &&
      (dispatch.latestStatus === 'pending' ||
        dispatch.latestStatus === 'mail_sent' ||
        dispatch.latestStatus === 'queued')
  );

  const meta = useMemo(
    () => (dispatch ? getDispatchStatusMeta(dispatch.latestStatus) : STAGE_META.system),
    [dispatch]
  );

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
          ? `${dispatch.workspace || '全局主机'} · ${dispatch.dispatchId}`
          : '执行详情'
      }
      subtitle={dispatch ? `${dispatch.botName || dispatch.botId}` : undefined}
      statusChip={
        dispatch ? (
          <StatusChip tone={meta.tone} dot>
            {meta.label}
          </StatusChip>
        ) : undefined
      }
      headerExtra={
        dispatch ? (
          <div className="mb-row">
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
                  onCancel(dispatch.dispatchId);
                  onClose();
                }}
              >
                <Button size="small" danger icon={<StopOutlined />}>
                  取消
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
          <Section title="流程与回执">
            <div className="mb-stack-8">
              {dispatch.events.map((ev) => {
                const evMeta = getDispatchStatusMeta(ev.stage);
                return (
                  <div
                    key={ev.id}
                    style={{
                      padding: '8px 12px',
                      borderRadius: 8,
                      border: '1px solid var(--mb-border)',
                      background: 'var(--mb-bg-subtle)',
                    }}
                  >
                    <div
                      className="mb-row"
                      style={{ justifyContent: 'space-between', marginBottom: 4 }}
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
                        whiteSpace: 'pre-wrap',
                        wordBreak: 'break-word',
                        color: 'var(--mb-text)',
                      }}
                    >
                      {ev.content}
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

          <Section title={`文件改动 (${snapshots.length})`}>
            {loadingTrace ? (
              <ListSkeleton rows={2} />
            ) : snapshots.length === 0 ? (
              <div className="mb-text-xs mb-muted">暂无文件修改记录（任务可能尚未改动代码或仍在排队中）。</div>
            ) : (
              <div className="mb-stack-8">
                {snapshots.map((snap) => (
                  <div
                    key={snap.id}
                    className="mb-row"
                    style={{
                      justifyContent: 'space-between',
                      padding: '6px 10px',
                      borderRadius: 8,
                      border: '1px solid var(--mb-border)',
                    }}
                  >
                    <div className="mb-row" style={{ gap: 8, minWidth: 0 }}>
                      <Tag>{snap.operation}</Tag>
                      <span
                        className="mb-mono mb-text-xs"
                        style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}
                        title={snap.rel_path}
                      >
                        {snap.rel_path}
                      </span>
                    </div>
                    <div className="mb-row" style={{ gap: 8, flexShrink: 0 }}>
                      <span className="mb-text-xs mb-muted">
                        <RelativeTime value={snap.timestamp} />
                      </span>
                      <Button
                        size="small"
                        type="link"
                        icon={<DiffOutlined />}
                        onClick={() => onOpenSnapshotDiff(snap.id)}
                      >
                        看 Diff
                      </Button>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </Section>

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
