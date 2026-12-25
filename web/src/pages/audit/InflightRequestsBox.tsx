import { useEffect, useRef, useState } from 'react';
import { Button, Popconfirm, Tag, message } from 'antd';
import { CodeOutlined, StopOutlined } from '@ant-design/icons';
import { apiFetch, CooldownStatusItem, InflightRequestItem, InflightResponse } from '../../api';
import { StatusDot } from '../../components/ui';
import styles from './audit.module.css';

interface TerminalSessionItem {
  session_id: string;
  workspace: string;
  shell: string;
  pid?: number | null;
  cwd: string;
  status: string;
  created_at: string;
}

export function InflightRequestsBox() {
  const [items, setItems] = useState<InflightRequestItem[]>([]);
  const [cooldowns, setCooldowns] = useState<CooldownStatusItem[]>([]);
  const [terminals, setTerminals] = useState<TerminalSessionItem[]>([]);
  const [cancellingId, setCancellingId] = useState<string | null>(null);
  const [closingTermId, setClosingTermId] = useState<string | null>(null);
  const batchTimerRef = useRef<number | null>(null);
  const inFlightRef = useRef(false);
  const unmountedRef = useRef(false);

  const load = async () => {
    if (inFlightRef.current || unmountedRef.current) return;
    inFlightRef.current = true;
    try {
      const [res, termRes] = await Promise.all([
        apiFetch<InflightResponse>('/api/admin/inflight'),
        apiFetch<{ sessions: TerminalSessionItem[] }>('/api/admin/terminals').catch(() => ({
          sessions: [],
        })),
      ]);
      if (unmountedRef.current) return;
      // 150ms batched UI commit to prevent high-frequency live updates from causing table jank
      if (batchTimerRef.current !== null) {
        window.clearTimeout(batchTimerRef.current);
      }
      batchTimerRef.current = window.setTimeout(() => {
        if (unmountedRef.current) return;
        setItems(res.items ?? []);
        setCooldowns(res.cooldowns ?? []);
        setTerminals(termRes.sessions ?? []);
        batchTimerRef.current = null;
      }, 150);
    } catch {
      // Ignore transient polling errors
    } finally {
      inFlightRef.current = false;
    }
  };

  useEffect(() => {
    unmountedRef.current = false;
    let timerId: number | undefined;

    const scheduleNext = () => {
      if (unmountedRef.current) return;
      timerId = window.setTimeout(async () => {
        if (unmountedRef.current) return;
        if (!document.hidden) {
          await load();
        }
        scheduleNext();
      }, 2500);
    };

    void load().then(scheduleNext);
    const onVis = () => {
      if (!document.hidden) {
        void load();
      }
    };
    document.addEventListener('visibilitychange', onVis);
    return () => {
      unmountedRef.current = true;
      if (timerId !== undefined) window.clearTimeout(timerId);
      if (batchTimerRef.current !== null) {
        window.clearTimeout(batchTimerRef.current);
      }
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

  const handleCloseTerminal = async (sessionId: string) => {
    setClosingTermId(sessionId);
    try {
      await apiFetch(`/api/admin/terminals/${encodeURIComponent(sessionId)}`, {
        method: 'DELETE',
      });
      message.success('已关闭持久终端会话');
      await load();
    } catch (err) {
      message.error(err instanceof Error ? err.message : '关闭失败');
    } finally {
      setClosingTermId(null);
    }
  };

  if (items.length === 0 && cooldowns.length === 0 && terminals.length === 0) {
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

      {terminals.length > 0 && (
        <>
          <div className="mb-text-sm mb-fw-600">
            活跃持久终端 ({terminals.length})
          </div>
          {terminals.map((t) => (
            <div key={t.session_id} className={styles.procRow}>
              <div className="mb-row-wrap">
                <CodeOutlined />
                <span className="mb-text-sm mb-fw-500">{t.shell}</span>
                <Tag>{t.workspace}</Tag>
                <code className="mb-mono mb-text-xs mb-muted">{t.session_id}</code>
                {t.pid && <span className="mb-text-xs mb-muted">PID {t.pid}</span>}
                <span className="mb-text-xs mb-muted">{t.cwd}</span>
              </div>
              <Popconfirm
                title="确认强制关闭该持久终端？"
                description="将终止该终端及其子进程树。"
                okText="确认关闭"
                cancelText="保留"
                onConfirm={() => void handleCloseTerminal(t.session_id)}
              >
                <Button
                  size="small"
                  danger
                  icon={<StopOutlined />}
                  loading={closingTermId === t.session_id}
                >
                  关闭终端
                </Button>
              </Popconfirm>
            </div>
          ))}
        </>
      )}
    </div>
  );
}
