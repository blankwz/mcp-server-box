import { useCallback, useEffect, useState } from 'react';
import { Button, Popconfirm, Tag, message } from 'antd';
import {
  CopyOutlined,
  DeleteOutlined,
  ExportOutlined,
  ReloadOutlined,
} from '@ant-design/icons';
import { apiFetch, isSafeNavigableUrl } from '../api';
import { copyTextToClipboard } from '../utils/clipboard';
import { Section, StatusChip } from './ui';

export interface ExposeShareItem {
  id: string;
  token: string;
  mode: 'file' | 'folder' | 'site' | 'port';
  workspace: string;
  path: string;
  port?: number;
  allow_upload: boolean;
  label: string;
  created_by: string;
  created_at: string;
  expires_at: string;
  remaining_secs: number;
  hits: number;
  share_url: string;
  upload_url?: string;
}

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

export function ExposeSharesCard() {
  const [items, setItems] = useState<ExposeShareItem[]>([]);
  const [loading, setLoading] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const res = await apiFetch<{ items: ExposeShareItem[] }>('/api/admin/shares');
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

  const handleClose = async (id: string) => {
    try {
      await apiFetch(`/api/admin/shares/${encodeURIComponent(id)}`, { method: 'DELETE' });
      message.success('已关闭外网分享');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '关闭失败');
    }
  };

  const handleCloseAll = async () => {
    try {
      await apiFetch('/api/admin/shares', { method: 'DELETE' });
      message.success('已关闭全部活跃分享');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '全部关闭失败');
    }
  };

  return (
    <Section
      title="外网与分享（expose_manage）"
      description="统一管理 file / folder / site / port 四形态临时分享与带外上传链接，支持 HTTP 206 视频拖拽与 64KB 流式 ZIP。"
      actions={
        <div className="mb-row-wrap">
          {items.length > 0 && (
            <Popconfirm
              title="确认关闭全部活跃分享？"
              description="所有分享链接及带外上传地址将立即失效。"
              okText="全部关闭"
              cancelText="取消"
              okButtonProps={{ danger: true }}
              onConfirm={() => void handleCloseAll()}
            >
              <Button size="small" danger icon={<DeleteOutlined />}>
                全部关闭
              </Button>
            </Popconfirm>
          )}
          <Button
            size="small"
            icon={<ReloadOutlined />}
            loading={loading}
            onClick={() => void load()}
          >
            刷新
          </Button>
        </div>
      }
    >
      <div className="mb-subtle-box mb-stack-8">
        {items.length === 0 ? (
          <div className="mb-text-xs mb-muted">
            暂无活跃分享。可在对话中调用 <code>expose_manage</code> 创建文件、目录、静态站点或端口分享。
          </div>
        ) : (
          items.map((item) => (
            <div key={item.id} className="mb-row-between mb-row-wrap">
              <div className="mb-row-wrap">
                <Tag color="blue">{item.mode}</Tag>
                <span className="mb-text-sm mb-fw-500">{item.label || item.path}</span>
                {item.allow_upload && <Tag color="green">允许上传</Tag>}
                <StatusChip tone="neutral">{`剩余 ${formatRemaining(item.remaining_secs)}`}</StatusChip>
                <span className="mb-text-xs mb-muted">访问 {item.hits} 次</span>
              </div>
              <div className="mb-row-wrap">
                <Button
                  size="small"
                  icon={<CopyOutlined />}
                  onClick={async () => {
                    const ok = await copyTextToClipboard(item.share_url);
                    if (ok) message.success('已复制分享链接');
                    else message.error('复制失败，请手动选中复制');
                  }}
                >
                  复制链接
                </Button>
                <Button
                  size="small"
                  icon={<ExportOutlined />}
                  href={isSafeNavigableUrl(item.share_url) ? item.share_url : undefined}
                  target="_blank"
                  rel="noopener noreferrer"
                >
                  打开
                </Button>
                <Popconfirm
                  title="确认关闭该分享链接？"
                  description="关闭后外部将无法继续访问此链接。"
                  okText="确认关闭"
                  cancelText="取消"
                  okButtonProps={{ danger: true }}
                  onConfirm={() => void handleClose(item.id)}
                >
                  <Button size="small" danger icon={<DeleteOutlined />}>
                    关闭
                  </Button>
                </Popconfirm>
              </div>
            </div>
          ))
        )}
      </div>
    </Section>
  );
}
