import { useCallback, useEffect, useState } from 'react';
import { Button, message } from 'antd';
import { CheckOutlined, CloseOutlined, ExclamationCircleOutlined } from '@ant-design/icons';
import { apiFetch } from '../api';
import type { PendingApprovalItem } from './SecurityGuardsSection';
import styles from './shell/shell.module.css';

interface ApprovalsListResponse {
  enabled: boolean;
  pending: PendingApprovalItem[];
}

export function usePendingApprovals(enabled = true) {
  const [pending, setPending] = useState<PendingApprovalItem[]>([]);
  const [decidingId, setDecidingId] = useState<string | null>(null);

  const poll = useCallback(async () => {
    try {
      const res = await apiFetch<ApprovalsListResponse>('/api/admin/approvals');
      setPending(res.pending || []);
    } catch {
      // ignore background polling errors
    }
  }, []);

  useEffect(() => {
    if (!enabled) return;
    void poll();
    const timer = window.setInterval(() => {
      if (!document.hidden) {
        void poll();
      }
    }, 2500);
    const onVisibility = () => {
      if (!document.hidden) {
        void poll();
      }
    };
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      window.clearInterval(timer);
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

  if (pending.length === 0) return null;
  const item = pending[0];
  const extraCount = pending.length - 1;

  return (
    <div className={`${styles.globalBanner} ${styles.globalBannerWarn}`} role="region" aria-label="待人工审批提醒">
      <div className={styles.bannerMain}>
        <ExclamationCircleOutlined />
        <span className="mb-fw-600">
          待审批操作{extraCount > 0 ? `（共 ${pending.length} 项）` : ''}：
        </span>
        <span>
          {item.token_name} 请求执行 {item.tool_name}
          {item.workspace ? `（${item.workspace}）` : ''}
        </span>
        {item.args_summary && <code className={styles.bannerCode}>{item.args_summary}</code>}
      </div>
      <div className={styles.bannerActions}>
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
