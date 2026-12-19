import React, { useCallback, useEffect, useState } from 'react';
import { Alert, Button, Space, Tag, Typography, message } from 'antd';
import { CheckOutlined, CloseOutlined, ExclamationCircleOutlined } from '@ant-design/icons';
import { apiFetch } from '../api';
import type { PendingApprovalItem } from './SecurityGuardsSection';

interface ApprovalsListResponse {
  enabled: boolean;
  pending: PendingApprovalItem[];
}

export const GlobalApprovalBanner: React.FC = () => {
  const [pending, setPending] = useState<PendingApprovalItem[]>([]);
  const [decidingId, setDecidingId] = useState<string | null>(null);

  const poll = useCallback(async () => {
    try {
      const res = await apiFetch<ApprovalsListResponse>('/api/admin/approvals');
      setPending(res.pending || []);
    } catch {
      // ignore polling errors
    }
  }, []);

  useEffect(() => {
    poll();
    const timer = window.setInterval(() => {
      if (!document.hidden) {
        poll();
      }
    }, 2500);
    const onVisibility = () => {
      if (!document.hidden) {
        poll();
      }
    };
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, [poll]);

  const decide = async (id: string, decision: 'approve_once' | 'approve_session' | 'deny') => {
    if (decidingId === id) return;
    setDecidingId(id);
    try {
      await apiFetch(`/api/admin/approvals/${encodeURIComponent(id)}/decide`, {
        method: 'POST',
        body: JSON.stringify({ decision }),
      });
      message.success(decision === 'deny' ? '已拒绝该高危调用' : '已放行该高危调用');
      poll();
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setDecidingId((cur) => (cur === id ? null : cur));
    }
  };

  if (pending.length === 0) return null;

  return (
    <Space direction="vertical" size={8} style={{ width: '100%', marginBottom: 16 }}>
      {pending.map((item) => (
        <Alert
          key={item.id}
          type="warning"
          banner
          showIcon
          icon={<ExclamationCircleOutlined />}
          style={{ borderRadius: 8, border: '1px solid #faad14' }}
          message={
            <Space wrap size={6}>
              <strong>高危 MCP 调用待人工审批：</strong>
              <Tag color="volcano">{item.tool_name}</Tag>
              <Tag>{item.token_name}</Tag>
              {item.workspace && <Tag color="blue">{item.workspace}</Tag>}
              <span className="text-12 text-secondary">{item.reason}</span>
            </Space>
          }
          description={
            <Typography.Text code style={{ fontSize: 12, wordBreak: 'break-all' }}>
              {item.args_summary}
            </Typography.Text>
          }
          action={
            <Space size={6} wrap>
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
            </Space>
          }
        />
      ))}
    </Space>
  );
};
