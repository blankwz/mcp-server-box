import { useEffect, useState } from 'react';
import { Button, Popconfirm, Tag, message } from 'antd';
import { StopOutlined } from '@ant-design/icons';
import { apiFetch, CooldownStatusItem, InflightRequestItem, InflightResponse } from '../../api';
import { StatusDot } from '../../components/ui';
import styles from './audit.module.css';

export function InflightRequestsBox() {
  const [items, setItems] = useState<InflightRequestItem[]>([]);
  const [cooldowns, setCooldowns] = useState<CooldownStatusItem[]>([]);
  const [cancellingId, setCancellingId] = useState<string | null>(null);

  const load = async () => {
    try {
      const res = await apiFetch<InflightResponse>('/api/admin/inflight');
      setItems(res.items ?? []);
      setCooldowns(res.cooldowns ?? []);
    } catch {
      // Ignore transient polling errors
    }
  };

  useEffect(() => {
    void load();
    const timer = window.setInterval(() => {
      if (!document.hidden) {
        void load();
      }
    }, 2000);
    const onVis = () => {
      if (!document.hidden) {
        void load();
      }
    };
    document.addEventListener('visibilitychange', onVis);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', onVis);
    };
  }, []);

  const handleCancel = async (id: string) => {
    setCancellingId(id);
    try {
      await apiFetch(`/api/admin/inflight/${encodeURIComponent(id)}/cancel`, {
        method: 'POST',
      });
      message.success('已发送取消信号');
      await load();
    } catch (err) {
      message.error(err instanceof Error ? err.message : '取消失败');
    } finally {
      setCancellingId(null);
    }
  };

  if (items.length === 0 && cooldowns.length === 0) {
    return null;
  }

  return (
    <div className={styles.procBox}>
      {items.length > 0 && (
        <>
          <div className="mb-text-sm mb-fw-600">
            进行中的工具请求 ({items.length})
          </div>
          {items.map((req) => (
            <div key={req.id} className={styles.procRow}>
              <div className="mb-row-wrap">
                <StatusDot
                  status={req.cancelling ? 'warn' : 'ok'}
                  label={req.cancelling ? '取消中' : '执行中'}
                  muted
                />
                <span className="mb-text-sm mb-fw-500">{req.tool_name}</span>
                {req.alias_of && <Tag>alias: {req.alias_of}</Tag>}
                <span className="mb-text-xs mb-muted">{req.workspace}</span>
                <span className="mb-text-xs mb-muted">{req.client_name}</span>
                <code className="mb-mono mb-text-xs mb-muted">
                  {(req.elapsed_ms / 1000).toFixed(1)}s
                </code>
              </div>
              <Popconfirm
                title="确认取消该进行中的请求？"
                description="将立即向该工具调用发送中止信号。"
                okText="确认取消"
                cancelText="保留"
                onConfirm={() => void handleCancel(req.id)}
              >
                <Button
                  size="small"
                  danger
                  icon={<StopOutlined />}
                  loading={cancellingId === req.id}
                  disabled={!req.cancellable || req.cancelling}
                >
                  取消
                </Button>
              </Popconfirm>
            </div>
          ))}
        </>
      )}

      {cooldowns.length > 0 && (
        <>
          <div className="mb-text-sm mb-fw-600">
            模型/网关冷却中 ({cooldowns.length})
          </div>
          {cooldowns.map((cd) => (
            <div key={cd.key} className={styles.procRow}>
              <div className="mb-row-wrap">
                <Tag color={cd.scope === 'gateway' ? 'red' : 'orange'}>
                  {cd.scope === 'gateway' ? '网关冷却' : '单模型冷却'}
                </Tag>
                <code className="mb-mono mb-text-xs">{cd.key}</code>
                <span className="mb-text-xs mb-muted">{cd.reason}</span>
              </div>
              <span className="mb-text-xs mb-tabular">剩余 {cd.remaining_secs}s</span>
            </div>
          ))}
        </>
      )}
    </div>
  );
}
