import { useCallback, useEffect, useRef, useState } from 'react';
import { Button, message } from 'antd';
import { BellOutlined, CheckOutlined, CloseOutlined, ExclamationCircleOutlined } from '@ant-design/icons';
import { apiFetch, isDemoMode } from '../api';
import type { PendingApprovalItem } from './SecurityGuardsSection';
import styles from './shell/shell.module.css';

interface ApprovalsListResponse {
  enabled: boolean;
  pending: PendingApprovalItem[];
}

export function usePendingApprovals(enabled = true) {
  const [pending, setPending] = useState<PendingApprovalItem[]>([]);
  const [decidingId, setDecidingId] = useState<string | null>(null);
  const inFlightRef = useRef(false);
  const serverEnabledRef = useRef(true);

  const poll = useCallback(async () => {
    if (isDemoMode() || inFlightRef.current) return;
    inFlightRef.current = true;
    try {
      const res = await apiFetch<ApprovalsListResponse>('/api/admin/approvals');
      serverEnabledRef.current = res.enabled !== false;
      setPending(res.pending || []);
    } catch {
      // ignore background polling errors
    } finally {
      inFlightRef.current = false;
    }
  }, []);

  useEffect(() => {
    if (!enabled || isDemoMode()) return;
    let cancelled = false;
    let timerId: number | undefined;

    const scheduleNext = () => {
      if (cancelled) return;
      const delayMs = serverEnabledRef.current ? 3000 : 30000;
      timerId = window.setTimeout(async () => {
        if (cancelled) return;
        if (!document.hidden) {
          await poll();
        }
        scheduleNext();
      }, delayMs);
    };

    void poll().then(scheduleNext);
    const onVisibility = () => {
      if (!document.hidden) {
        void poll();
      }
    };
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      cancelled = true;
      if (timerId !== undefined) window.clearTimeout(timerId);
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, [enabled, poll]);

  const decide = useCallback(
    async (id: string, decision: 'approve_once' | 'approve_session' | 'deny') => {
      if (decidingId === id) return;
      setDecidingId(id);
      try {
        await apiFetch(`/api/admin/approvals/${encodeURIComponent(id)}/decide`, {
          method: 'POST',
          body: JSON.stringify({ decision }),
        });
        message.success(decision === 'deny' ? '已拒绝该高危调用' : '已放行该高危调用');
        await poll();
      } catch (e: unknown) {
        const msg = e instanceof Error ? e.message : '操作失败';
        message.error(msg);
      } finally {
        setDecidingId((cur) => (cur === id ? null : cur));
      }
    },
    [decidingId, poll]
  );

  return { pending, decidingId, decide };
}

export interface GlobalApprovalBannerProps {
  pending?: PendingApprovalItem[];
  decidingId?: string | null;
  onDecide?: (id: string, decision: 'approve_once' | 'approve_session' | 'deny') => void;
}

export function GlobalApprovalBanner(props: GlobalApprovalBannerProps) {
  const internal = usePendingApprovals(props.pending === undefined);
  const pending = props.pending ?? internal.pending;
  const decidingId = props.decidingId ?? internal.decidingId;
  const decide = props.onDecide ?? internal.decide;
  const [nowMs, setNowMs] = useState(() => Date.now());
  const notifiedIdsRef = useRef<Set<string>>(new Set());
  const [notifPerm, setNotifPerm] = useState<NotificationPermission | 'unsupported'>(() =>
    typeof window !== 'undefined' && 'Notification' in window ? Notification.permission : 'unsupported'
  );

  useEffect(() => {
    if (pending.length === 0 || notifPerm !== 'granted') return;
    if (typeof window === 'undefined' || !('Notification' in window)) return;
    for (const item of pending) {
      if (notifiedIdsRef.current.has(item.id)) continue;
      notifiedIdsRef.current.add(item.id);
      if (document.hidden) {
        try {
          const n = new Notification('MCP Box 待你授权', {
            body: `${item.token_name} 请求执行 ${item.tool_name}${item.workspace ? `（${item.workspace}）` : ''}`,
            tag: `mcpbox-approval-${item.id}`,
          });
          n.onclick = () => {
            window.focus();
            n.close();
          };
        } catch {
          // ignore notification errors on restricted browsers
        }
      }
    }
  }, [pending, notifPerm]);

  const handleEnableNotifications = async () => {
    if (typeof window === 'undefined' || !('Notification' in window)) return;
    try {
      const perm = await Notification.requestPermission();
      setNotifPerm(perm);
      if (perm === 'granted') {
        message.success('已开启桌面弹窗提醒，后台收到 AI 审批请求将第一时间通知你');
      } else {
        message.info('未开启桌面通知，可随时在浏览器地址栏重新开启');
      }
    } catch {
      // ignore
    }
  };

  useEffect(() => {
    if (pending.length === 0) return;
    setNowMs(Date.now());
    const syncNow = () => {
      if (document.visibilityState === 'visible') {
        setNowMs(Date.now());
      }
    };
    const id = window.setInterval(syncNow, 1000);
    document.addEventListener('visibilitychange', syncNow);
    return () => {
      window.clearInterval(id);
      document.removeEventListener('visibilitychange', syncNow);
    };
  }, [pending.length]);

  if (pending.length === 0) return null;
  const item = pending[0];
  const extraCount = pending.length - 1;
  const expiresMs = item.expires_at ? Date.parse(item.expires_at) : NaN;
  const remainingSecs = Number.isFinite(expiresMs)
    ? Math.max(0, Math.ceil((expiresMs - nowMs) / 1000))
    : null;
  const urgent = remainingSecs !== null && remainingSecs <= 15;

  return (
    <div
      className={`${styles.globalBanner} ${urgent ? styles.globalBannerDanger : styles.globalBannerWarn}`}
      role="region"
      aria-label="待人工审批提醒"
      aria-live="polite"
    >
      <div className={styles.bannerMain}>
        <ExclamationCircleOutlined />
        <span className="mb-fw-600">
          待审批操作{extraCount > 0 ? `（共 ${pending.length} 项）` : ''}：
        </span>
        <span>
          {item.token_name} 请求执行 {item.tool_name}
          {item.workspace ? `（${item.workspace}）` : ''}
        </span>
        {remainingSecs !== null && (
          <span className="mb-mono mb-fw-600 mb-tabular">剩余 {remainingSecs}s</span>
        )}
        {item.args_summary && <code className={styles.bannerCode}>{item.args_summary}</code>}
      </div>
      <div className={styles.bannerActions}>
        {notifPerm === 'default' && (
          <Button
            size="small"
            icon={<BellOutlined />}
            onClick={() => void handleEnableNotifications()}
          >
            桌面提醒
          </Button>
        )}
        <Button
          size="small"
          type="primary"
          icon={<CheckOutlined />}
          loading={decidingId === item.id}
          disabled={decidingId === item.id}
          onClick={() => decide(item.id, 'approve_once')}
        >
          放行本次
        </Button>
        <Button
          size="small"
          disabled={decidingId === item.id}
          onClick={() => decide(item.id, 'approve_session')}
        >
          本会话放行
        </Button>
        <Button
          size="small"
          danger
          icon={<CloseOutlined />}
          disabled={decidingId === item.id}
          onClick={() => decide(item.id, 'deny')}
        >
          拒绝
        </Button>
      </div>
    </div>
  );
}
