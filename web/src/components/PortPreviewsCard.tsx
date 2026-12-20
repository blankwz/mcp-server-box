import React, { useCallback, useEffect, useState } from 'react';
import { Button, Card, Input, InputNumber, Popconfirm, Space, Tag, Typography, message } from 'antd';
import { CopyOutlined, DeleteOutlined, ExportOutlined, PlusOutlined, ReloadOutlined } from '@ant-design/icons';
import { PortPreviewItem, apiFetch } from '../api';

function formatRemaining(secs: number): string {
  if (secs <= 0) return '已过期';
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  if (m >= 60) {
    const h = Math.floor(m / 60);
    return `${h} 小时 ${m % 60} 分`;
  }
  return m > 0 ? `${m} 分 ${s} 秒` : `${s} 秒`;
}

export const PortPreviewsCard: React.FC = () => {
  const [items, setItems] = useState<PortPreviewItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [port, setPort] = useState<number | null>(5173);
  const [label, setLabel] = useState('');
  const [creating, setCreating] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const res = await apiFetch<{ items: PortPreviewItem[] }>('/api/admin/previews');
      setItems(res.items || []);
    } catch {
      // ignore transient errors
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  const handleExpose = async () => {
    if (!port || port < 1 || port > 65535) {
      message.warning('请输入有效的本机端口号（1-65535）');
      return;
    }
    setCreating(true);
    try {
      await apiFetch('/api/admin/previews', {
        method: 'POST',
        body: JSON.stringify({ port, label: label.trim() || undefined }),
      });
      message.success(`已暴露本地端口 ${port}`);
      setLabel('');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '创建端口预览失败');
    } finally {
      setCreating(false);
    }
  };

  const handleRevoke = async (id: string) => {
    try {
      await apiFetch(`/api/admin/previews/${encodeURIComponent(id)}`, { method: 'DELETE' });
      message.success('已撤销端口预览');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '撤销失败');
    }
  };

  return (
    <Card
      size="small"
      title="活跃本地端口预览（expose_port）"
      extra={
        <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={load}>
          刷新
        </Button>
      }
    >
      <Space direction="vertical" style={{ width: '100%' }} size={12}>
        <Space wrap>
          <InputNumber
            min={1}
            max={65535}
            value={port}
            onChange={(v) => setPort(v)}
            placeholder="本地端口"
            style={{ width: 120 }}
          />
          <Input
            value={label}
            onChange={(e) => setLabel(e.target.value)}
            placeholder="备注（如 Vite 前端）"
            style={{ width: 200 }}
          />
          <Button type="primary" icon={<PlusOutlined />} loading={creating} onClick={handleExpose}>
            临时暴露端口
          </Button>
        </Space>

        {items.length === 0 ? (
          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
            暂无活跃的临时端口预览（仅限 127.0.0.1，默认 30 分钟后自动过期）。
          </Typography.Text>
        ) : (
          <Space direction="vertical" style={{ width: '100%' }} size={8}>
            {items.map((item) => (
              <div
                key={item.id}
                style={{
                  display: 'flex',
                  justifyContent: 'space-between',
                  alignItems: 'center',
                  flexWrap: 'wrap',
                  gap: 8,
                  padding: '8px 12px',
                  borderRadius: 8,
                  border: '1px solid var(--border-secondary)',
                }}
              >
                <Space wrap size={8}>
                  <Tag color="blue">:{item.port}</Tag>
                  <Typography.Text strong>{item.label}</Typography.Text>
                  <Tag>{formatRemaining(item.remaining_secs)}</Tag>
                </Space>
                <Space size={6}>
                  <Button
                    size="small"
                    icon={<CopyOutlined />}
                    onClick={() => {
                      navigator.clipboard?.writeText(item.preview_url);
                      message.success('已复制预览链接');
                    }}
                  >
                    复制链接
                  </Button>
                  <Button
                    size="small"
                    icon={<ExportOutlined />}
                    href={item.preview_url}
                    target="_blank"
                    rel="noreferrer"
                  >
                    打开
                  </Button>
                  <Popconfirm
                    title="确认立即撤销该端口预览？"
                    okText="撤销"
                    cancelText="取消"
                    onConfirm={() => handleRevoke(item.id)}
                  >
                    <Button size="small" danger icon={<DeleteOutlined />}>
                      撤销
                    </Button>
                  </Popconfirm>
                </Space>
              </div>
            ))}
          </Space>
        )}
      </Space>
    </Card>
  );
};
