import { useCallback, useEffect, useState } from 'react';
import { Button, Input, InputNumber, Popconfirm, message } from 'antd';
import {
  CopyOutlined,
  DeleteOutlined,
  ExportOutlined,
  PlusOutlined,
  ReloadOutlined,
} from '@ant-design/icons';
import { PortPreviewItem, apiFetch, isSafeNavigableUrl } from '../api';
import { copyTextToClipboard } from '../utils/clipboard';
import { Section, StatusChip } from './ui';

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

export function PortPreviewsCard() {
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
    void load();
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
    <Section
      title="活跃本地端口预览（expose_port）"
      description="仅限 127.0.0.1 端口临时预览，默认 30 分钟后自动过期。"
      actions={
        <Button
          size="small"
          icon={<ReloadOutlined />}
          loading={loading}
          onClick={() => void load()}
        >
          刷新
        </Button>
      }
    >
      <div className="mb-subtle-box mb-stack-12">
        <div className="mb-row-wrap">
          <InputNumber
            min={1}
            max={65535}
            value={port}
            onChange={(v) => setPort(v)}
            placeholder="本地端口"
          />
          <Input
            value={label}
            onChange={(e) => setLabel(e.target.value)}
            onPressEnter={() => void handleExpose()}
            placeholder="备注（如 Vite 前端，按 Enter 立即暴露）"
          />
          <Button
            icon={<PlusOutlined />}
            loading={creating}
            onClick={() => void handleExpose()}
          >
            临时暴露端口
          </Button>
        </div>

        {items.length === 0 ? (
          <div className="mb-text-xs mb-muted">暂无活跃的临时端口预览。</div>
        ) : (
          <div className="mb-stack-8">
            {items.map((item) => (
              <div key={item.id} className="mb-surface mb-row-between mb-pad-12">
                <div className="mb-row-wrap">
                  <StatusChip tone="accent">:{item.port}</StatusChip>
                  <span className="mb-text-sm mb-fw-500">{item.label}</span>
                  <StatusChip tone="neutral">{formatRemaining(item.remaining_secs)}</StatusChip>
                </div>
                <div className="mb-row">
                  <Button
                    size="small"
                    icon={<CopyOutlined />}
                    onClick={async () => {
                      const ok = await copyTextToClipboard(item.preview_url);
                      if (ok) message.success('已复制预览链接');
                      else message.error('复制失败，请手动选中复制');
                    }}
                  >
                    复制链接
                  </Button>
                  <Button
                    size="small"
                    icon={<ExportOutlined />}
                    href={isSafeNavigableUrl(item.preview_url) ? item.preview_url : undefined}
                    target="_blank"
                    rel="noopener noreferrer"
                  >
                    打开
                  </Button>
                  <Popconfirm
                    title="确认立即撤销该端口预览？"
                    okText="撤销"
                    cancelText="取消"
                    onConfirm={() => void handleRevoke(item.id)}
                  >
                    <Button size="small" danger icon={<DeleteOutlined />}>
                      撤销
                    </Button>
                  </Popconfirm>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </Section>
  );
}
