import React, { useCallback, useEffect, useState } from 'react';
import {
  Alert,
  Button,
  Collapse,
  Empty,
  Input,
  Select,
  Skeleton,
  Space,
  Switch,
  Tag,
  Tooltip,
  Typography,
  message,
} from 'antd';
import {
  CopyOutlined,
  ExportOutlined,
  GlobalOutlined,
  PlayCircleOutlined,
  PoweroffOutlined,
  ReloadOutlined,
  SaveOutlined,
  SettingOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../../api';
import { PortPreviewsCard } from '../../components/PortPreviewsCard';
import { StatusDot } from '../../components/ui';
import { useResponsive } from '../../utils/responsive';

export interface TunnelBinaryCandidate {
  path: string;
  file_name: string;
  version?: string | null;
  compatible: boolean;
  reason?: string | null;
}

export interface TunnelStatusSnapshot {
  running: boolean;
  configured_bin_path: string;
  resolved_bin_path?: string | null;
  candidates?: TunnelBinaryCandidate[];
  data_dir: string;
  allow_origin: string;
  auto_start: boolean;
  local_port: number;
  pid?: number | null;
  embed_url?: string | null;
  sidecar_url?: string | null;
  public_url?: string | null;
  tunnel_state?: string | null;
  last_error?: string | null;
}

export const TunnelSettingsTab: React.FC = () => {
  const { isMobile } = useResponsive();
  const [status, setStatus] = useState<TunnelStatusSnapshot | null>(null);
  const [loading, setLoading] = useState(true);
  const [busyAction, setBusyAction] = useState<'start' | 'stop' | 'save' | null>(null);

  const [livePublicUrl, setLivePublicUrl] = useState<string>('');
  const [liveTunnelState, setLiveTunnelState] = useState<string>('');

  const [binPath, setBinPath] = useState('');
  const [dataDir, setDataDir] = useState('');
  const [allowOrigin, setAllowOrigin] = useState('*');
  const [autoStart, setAutoStart] = useState(false);

  const loadStatus = useCallback(async (syncForm = false) => {
    try {
      const snap = await apiFetch<TunnelStatusSnapshot>('/api/admin/tunnel/status');
      setStatus(snap);
      if (snap.public_url) {
        setLivePublicUrl(snap.public_url);
      } else if (!snap.running) {
        setLivePublicUrl('');
      }
      if (snap.tunnel_state) {
        setLiveTunnelState(snap.tunnel_state);
      } else if (!snap.running) {
        setLiveTunnelState('');
      }
      if (syncForm) {
        setBinPath(snap.configured_bin_path || '');
        setDataDir(snap.data_dir || '');
        setAllowOrigin(snap.allow_origin || '*');
        setAutoStart(Boolean(snap.auto_start));
      }
    } catch (e: any) {
      message.error(`获取内网穿透状态失败：${e.message}`);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    loadStatus(true);
  }, [loadStatus]);

  // Listen to postMessage events pushed from the embedded tunnel-gui iframe
  useEffect(() => {
    const onMessage = (e: MessageEvent) => {
      const payload = e.data;
      if (!payload || typeof payload !== 'object' || payload.source !== 'tunnel-gui') {
        return;
      }
      const { event, data } = payload as { event?: string; data?: any };
      if (event === 'tunnel:url') {
        const url =
          typeof data === 'string'
            ? data
            : typeof data?.publicUrl === 'string'
              ? data.publicUrl
              : typeof data?.url === 'string'
                ? data.url
                : '';
        setLivePublicUrl(url);
      } else if (event === 'tunnel:status') {
        if (typeof data?.state === 'string') {
          setLiveTunnelState(data.state);
        }
        if (typeof data?.publicUrl === 'string') {
          setLivePublicUrl(data.publicUrl);
        }
      } else if (event === 'config:updated') {
        loadStatus(false);
      }
    };
    window.addEventListener('message', onMessage);
    return () => window.removeEventListener('message', onMessage);
  }, [loadStatus]);

  const handleSaveConfig = async () => {
    setBusyAction('save');
    try {
      const snap = await apiFetch<TunnelStatusSnapshot>('/api/admin/tunnel/config', {
        method: 'PUT',
        body: JSON.stringify({
          bin_path: binPath,
          data_dir: dataDir,
          allow_origin: allowOrigin || '*',
          auto_start: autoStart,
        }),
      });
      setStatus(snap);
      message.success('内网穿透配置已保存');
    } catch (e: any) {
      message.error(`保存失败：${e.message}`);
    } finally {
      setBusyAction(null);
    }
  };

  const handleStart = async () => {
    setBusyAction('start');
    try {
      // Save any pending path/origin edits first before launching sidecar
      await apiFetch<TunnelStatusSnapshot>('/api/admin/tunnel/config', {
        method: 'PUT',
        body: JSON.stringify({
          bin_path: binPath,
          data_dir: dataDir,
          allow_origin: allowOrigin || '*',
          auto_start: autoStart,
        }),
      });
      const snap = await apiFetch<TunnelStatusSnapshot>('/api/admin/tunnel/start', {
        method: 'POST',
      });
      setStatus(snap);
      if (snap.public_url) setLivePublicUrl(snap.public_url);
      if (snap.tunnel_state) setLiveTunnelState(snap.tunnel_state);
      message.success('tunnel-gui 边车服务已启动');
    } catch (e: any) {
      message.error(e.message);
      loadStatus(false);
    } finally {
      setBusyAction(null);
    }
  };

  const handleStop = async () => {
    setBusyAction('stop');
    try {
      const snap = await apiFetch<TunnelStatusSnapshot>('/api/admin/tunnel/stop', {
        method: 'POST',
      });
      setStatus(snap);
      setLivePublicUrl('');
      setLiveTunnelState('');
      message.success('已优雅停止 tunnel-gui 边车服务');
    } catch (e: any) {
      message.error(`停止失败：${e.message}`);
    } finally {
      setBusyAction(null);
    }
  };

  if (loading && !status) {
    return <Skeleton active paragraph={{ rows: 5 }} />;
  }

  const effectivePublicUrl = (livePublicUrl || status?.public_url || '').replace(/\/+$/, '');
  const mcpPublicEndpoint = effectivePublicUrl ? `${effectivePublicUrl}/mcp` : '';

  return (
    <Space direction="vertical" size={16} style={{ width: '100%' }}>
      {/* Top Status & Controls Bar */}
      <div
        className="surface-subtle"
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 12,
          flexWrap: 'wrap',
          padding: '14px 16px',
        }}
      >
        <Space direction="vertical" size={4} style={{ minWidth: 0 }}>
          <Space size={8} wrap>
            <StatusDot
              status={status?.running ? 'ok' : 'idle'}
              label={status?.running ? 'Tunnel Sidecar 运行中' : 'Tunnel Sidecar 未启动'}
            />
            {status?.running && status.pid && (
              <Tag color="geekblue" style={{ margin: 0, fontSize: 11 }}>
                PID {status.pid}
              </Tag>
            )}
            {liveTunnelState && (
              <Tag color="cyan" style={{ margin: 0, fontSize: 11 }}>
                {liveTunnelState}
              </Tag>
            )}
            <Tag style={{ margin: 0, fontSize: 11 }}>
              本机目标 127.0.0.1:{status?.local_port ?? 8787}
            </Tag>
          </Space>
          <div className="text-12 text-secondary">
            {status?.resolved_bin_path ? (
              <>
                已识别程序：<code className="font-mono">{status.resolved_bin_path}</code>
              </>
            ) : (
              '尚未检测到 tunnel-gui 可执行文件，请在下方配置路径（或放到程序同目录 / bin 目录）。'
            )}
          </div>
        </Space>

        <Space size={10} wrap>
          <Tooltip title="开启后，每次启动 mcp-server-box 时自动拉起边车并启动已配置的穿透隧道">
            <Space size={6}>
              <span className="text-12 text-secondary">随 Box 自启</span>
              <Switch
                size="small"
                checked={autoStart}
                onChange={(checked) => {
                  setAutoStart(checked);
                  apiFetch<TunnelStatusSnapshot>('/api/admin/tunnel/config', {
                    method: 'PUT',
                    body: JSON.stringify({ auto_start: checked }),
                  })
                    .then((snap) => {
                      setStatus(snap);
                      message.success(
                        checked
                          ? '已开启：下次启动 mcp-server-box 时将自动启动已有穿透配置'
                          : '已关闭随 Box 自动启动穿透'
                      );
                    })
                    .catch((e: any) => message.error(e.message));
                }}
              />
            </Space>
          </Tooltip>
          <Button
            size="small"
            icon={<ReloadOutlined />}
            onClick={() => loadStatus(false)}
          >
            刷新
          </Button>
          {status?.running ? (
            <Button
              size="small"
              danger
              icon={<PoweroffOutlined />}
              loading={busyAction === 'stop'}
              onClick={handleStop}
            >
              停止边车
            </Button>
          ) : (
            <Button
              size="small"
              type="primary"
              icon={<PlayCircleOutlined />}
              loading={busyAction === 'start'}
              onClick={handleStart}
            >
              启动内网穿透
            </Button>
          )}
        </Space>
      </div>

      {/* Live Public URL Banner */}
      {effectivePublicUrl && (
        <div
          className="surface-success"
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 12,
            flexWrap: 'wrap',
          }}
        >
          <Space direction="vertical" size={2} style={{ minWidth: 0 }}>
            <Space size={6}>
              <GlobalOutlined className="text-success" />
              <span className="text-13 fw-600 text-primary">当前公网访问地址</span>
            </Space>
            <Typography.Text code className="font-mono text-12" style={{ wordBreak: 'break-all' }}>
              {effectivePublicUrl}
            </Typography.Text>
          </Space>
          <Space size={6} wrap>
            <Tooltip title={`复制公网 MCP 接入地址：${mcpPublicEndpoint}`}>
              <Button
                size="small"
                type="primary"
                icon={<CopyOutlined />}
                onClick={() => {
                  navigator.clipboard?.writeText(mcpPublicEndpoint);
                  message.success('已复制公网 MCP 地址 (/mcp)');
                }}
              >
                复制 MCP 地址
              </Button>
            </Tooltip>
            <Button
              size="small"
              icon={<ExportOutlined />}
              onClick={() => window.open(effectivePublicUrl, '_blank', 'noopener,noreferrer')}
            >
              打开
            </Button>
          </Space>
        </div>
      )}

      {status?.last_error && !status.running && (
        <Alert type="warning" showIcon message="上次启动异常" description={status.last_error} />
      )}

      {/* Multi-version binary picker when multiple tunnel-gui binaries are detected */}
      {status?.candidates && status.candidates.length > 0 && (
        <div
          className="surface-subtle"
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 12,
            flexWrap: 'wrap',
            padding: '10px 14px',
          }}
        >
          <Space direction="vertical" size={2} style={{ minWidth: 200, flex: 1 }}>
            <span className="text-13 fw-500 text-primary">
              已自动检测到 {status.candidates.length} 个 Tunnel-GUI 程序（仅 v1.2.0 及以上可用）
            </span>
            <span className="text-12 text-secondary">
              支持自动识别如 Tunnel-GUI-v1.2.0-Windows-amd64.exe 等版本化文件名；如有多个版本请直接选择：
            </span>
          </Space>
          <Select
            size="small"
            style={{ width: isMobile ? '100%' : 340 }}
            value={binPath || status.resolved_bin_path || undefined}
            placeholder="选择兼容的 Tunnel-GUI (>= v1.2.0)"
            onChange={(val) => {
              setBinPath(val);
              apiFetch<TunnelStatusSnapshot>('/api/admin/tunnel/config', {
                method: 'PUT',
                body: JSON.stringify({ bin_path: val }),
              })
                .then((snap) => {
                  setStatus(snap);
                  message.success('已切换所选 Tunnel-GUI 版本');
                })
                .catch((e: any) => message.error(e.message));
            }}
            options={status.candidates.map((c) => ({
              value: c.path,
              disabled: !c.compatible,
              label: (
                <Space size={6}>
                  <span>{c.file_name}</span>
                  {c.version && (
                    <Tag
                      color={c.compatible ? 'green' : 'red'}
                      style={{ margin: 0, fontSize: 11 }}
                    >
                      {c.version}
                    </Tag>
                  )}
                  {!c.compatible && (
                    <span className="text-12 text-error">（需 &gt;= v1.2.0）</span>
                  )}
                </Space>
              ),
            }))}
          />
        </div>
      )}

      {/* Sidecar Configuration */}
      <Collapse
        size="small"
        defaultActiveKey={status?.running ? [] : ['cfg']}
        items={[
          {
            key: 'cfg',
            label: (
              <Space size={6}>
                <SettingOutlined />
                <span>Sidecar 启动参数与路径配置</span>
              </Space>
            ),
            children: (
              <Space direction="vertical" size={12} style={{ width: '100%', maxWidth: 620 }}>
                <div>
                  <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                    tunnel-gui 可执行文件路径（留空则自动探测同目录 / bin / PATH）
                  </div>
                  <Input
                    value={binPath}
                    onChange={(e) => setBinPath(e.target.value)}
                    placeholder="例如：G:\Tools\tunnel-gui.exe 或 ./bin/tunnel-gui.exe"
                  />
                </div>
                <div>
                  <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                    独立配置数据目录（--data-dir，留空默认配置目录下的 tunnel-data）
                  </div>
                  <Input
                    value={dataDir}
                    onChange={(e) => setDataDir(e.target.value)}
                    placeholder="./tunnel-data"
                  />
                </div>
                <div>
                  <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                    允许 iframe 嵌套的宿主来源（--allow-origin）
                  </div>
                  <Input
                    value={allowOrigin}
                    onChange={(e) => setAllowOrigin(e.target.value)}
                    placeholder="默认 *（也可填 http://127.0.0.1:8787）"
                  />
                </div>
                <div
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: 12,
                    flexWrap: 'wrap',
                  }}
                >
                  <Space size={8}>
                    <Switch checked={autoStart} onChange={setAutoStart} size="small" />
                    <span className="text-13 text-primary">随 MCP Box 启动时自动拉起穿透边车</span>
                  </Space>
                  <Button
                    size="small"
                    type="primary"
                    icon={<SaveOutlined />}
                    loading={busyAction === 'save'}
                    onClick={handleSaveConfig}
                  >
                    保存配置
                  </Button>
                </div>
              </Space>
            ),
          },
        ]}
      />

      {/* Embedded Tunnel GUI iframe */}
      {status?.running && status.embed_url ? (
        <div
          style={{
            border: '1px solid var(--border-secondary)',
            borderRadius: 12,
            overflow: 'hidden',
            background: 'var(--bg-container)',
          }}
        >
          <iframe
            title="Tunnel GUI 内网穿透设置"
            src={status.embed_url}
            allow="clipboard-write"
            style={{
              width: '100%',
              height: isMobile ? '72vh' : 660,
              border: 'none',
              display: 'block',
            }}
          />
        </div>
      ) : (
        <div
          style={{
            border: '1px dashed var(--border-primary)',
            borderRadius: 12,
            padding: '36px 16px',
          }}
        >
          <Empty
            image={Empty.PRESENTED_IMAGE_SIMPLE}
            description={
              <Space direction="vertical" size={4}>
                <span className="text-13 fw-500 text-primary">
                  内网穿透边车尚未启动
                </span>
                <span className="text-12 text-secondary">
                  点击上方「启动内网穿透」后，将自动预填本机端口 {status?.local_port ?? 8787} 并在此处嵌入完整的 Tunnel GUI 可视化设置界面。
                </span>
              </Space>
            }
          >
            <Button
              type="primary"
              icon={<PlayCircleOutlined />}
              loading={busyAction === 'start'}
              onClick={handleStart}
            >
              立即启动并加载界面
            </Button>
          </Empty>
        </div>
      )}
      <PortPreviewsCard />
    </Space>
  );
};
