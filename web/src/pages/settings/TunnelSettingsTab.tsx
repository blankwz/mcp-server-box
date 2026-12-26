import { useCallback, useEffect, useRef, useState } from 'react';
import { Button, Collapse, Input, Popconfirm, Select, Switch, Tooltip, message } from 'antd';
import {
  CopyOutlined,
  ExportOutlined,
  PlayCircleOutlined,
  PoweroffOutlined,
  ReloadOutlined,
  SaveOutlined,
  SettingOutlined,
} from '@ant-design/icons';
import { apiFetch, isSafeHttpUrl, isSafeNavigableUrl } from '../../api';
import { ExposeSharesCard } from '../../components/ExposeSharesCard';
import { PortPreviewsCard } from '../../components/PortPreviewsCard';
import {
  Banner,
  CopyText,
  EmptyState,
  ListSkeleton,
  StatusChip,
  StatusDot,
  StickySaveBar,
} from '../../components/ui';
import styles from './settings.module.css';

export interface TunnelBinaryCandidate {
  path: string;
  file_name: string;
  version?: string | null;
  compatible: boolean;
  reason?: string | null;
}

export interface TunnelStatusSnapshot {
  mode?: 'sidecar' | 'external' | 'local_only' | string;
  external_public_url?: string;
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
  configured_protocol?: string;
  effective_protocol?: string;
  fallback_to_http2?: boolean;
  restart_attempts?: number;
}

export function TunnelSettingsTab() {
  const [status, setStatus] = useState<TunnelStatusSnapshot | null>(null);
  const [loading, setLoading] = useState(true);
  const [busyAction, setBusyAction] = useState<'start' | 'stop' | 'save' | null>(null);

  const [livePublicUrl, setLivePublicUrl] = useState<string>('');
  const [liveTunnelState, setLiveTunnelState] = useState<string>('');

  const [mode, setMode] = useState<'sidecar' | 'external' | 'local_only'>('sidecar');
  const [externalPublicUrl, setExternalPublicUrl] = useState('');
  const [binPath, setBinPath] = useState('');
  const [dataDir, setDataDir] = useState('');
  const [allowOrigin, setAllowOrigin] = useState('*');
  const [autoStart, setAutoStart] = useState(false);
  const [protocol, setProtocol] = useState<'auto' | 'quic' | 'http2'>('auto');
  const [formDirty, setFormDirty] = useState(false);

  const loadStatus = useCallback(async (syncForm = false) => {
    try {
      const snap = await apiFetch<TunnelStatusSnapshot>('/api/admin/tunnel/status');
      setStatus(snap);
      if (snap.public_url) setLivePublicUrl(snap.public_url);
      else if (!snap.running) setLivePublicUrl('');

      if (snap.tunnel_state) setLiveTunnelState(snap.tunnel_state);
      else if (!snap.running) setLiveTunnelState('');

      if (syncForm && !formDirty) {
        const m = (snap.mode || 'sidecar') as 'sidecar' | 'external' | 'local_only';
        setMode(m);
        setExternalPublicUrl(snap.external_public_url || '');
        setBinPath(snap.configured_bin_path || '');
        setDataDir(snap.data_dir || '');
        setAllowOrigin(snap.allow_origin || '*');
        setAutoStart(Boolean(snap.auto_start));
        const p = (snap.configured_protocol || 'auto') as 'auto' | 'quic' | 'http2';
        setProtocol(p);
      }
    } catch (e: unknown) {
      message.error(`获取内网穿透状态失败：${e instanceof Error ? e.message : '未知错误'}`);
    } finally {
      setLoading(false);
    }
  }, [formDirty]);

  const tunnelIframeRef = useRef<HTMLIFrameElement | null>(null);
  const [iframeNonce, setIframeNonce] = useState(0);

  useEffect(() => {
    void loadStatus(true);
  }, [loadStatus]);

  useEffect(() => {
    const onMessage = (e: MessageEvent) => {
      if (!tunnelIframeRef.current || e.source !== tunnelIframeRef.current.contentWindow) return;
      const payload = e.data;
      if (!payload || typeof payload !== 'object' || payload.source !== 'tunnel-gui') return;
      const { event, data } = payload as {
        event?: string;
        data?: { publicUrl?: string; url?: string; state?: string } | string;
      };
      if (event === 'tunnel:url') {
        const url =
          typeof data === 'string'
            ? data
            : typeof data?.publicUrl === 'string'
              ? data.publicUrl
              : typeof data?.url === 'string'
                ? data.url
                : '';
        if (!url || isSafeHttpUrl(url)) {
          setLivePublicUrl(url);
        }
      } else if (event === 'tunnel:status' && typeof data === 'object' && data) {
        if (typeof data.state === 'string') setLiveTunnelState(data.state);
        if (typeof data.publicUrl === 'string' && (!data.publicUrl || isSafeHttpUrl(data.publicUrl))) {
          setLivePublicUrl(data.publicUrl);
        }
      } else if (event === 'config:updated') {
        void loadStatus(false);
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
          mode,
          external_public_url: externalPublicUrl.trim(),
          bin_path: binPath,
          data_dir: dataDir,
          allow_origin: allowOrigin || '*',
          auto_start: autoStart,
          protocol,
        }),
      });
      setStatus(snap);
      setFormDirty(false);
      message.success('内网穿透配置已保存');
    } catch (e: unknown) {
      message.error(`保存失败：${e instanceof Error ? e.message : '未知错误'}`);
    } finally {
      setBusyAction(null);
    }
  };

  const handleStart = async () => {
    setBusyAction('start');
    try {
      await apiFetch<TunnelStatusSnapshot>('/api/admin/tunnel/config', {
        method: 'PUT',
        body: JSON.stringify({
          mode,
          external_public_url: externalPublicUrl.trim(),
          bin_path: binPath,
          data_dir: dataDir,
          allow_origin: allowOrigin || '*',
          auto_start: autoStart,
          protocol,
        }),
      });
      const snap = await apiFetch<TunnelStatusSnapshot>('/api/admin/tunnel/start', {
        method: 'POST',
      });
      setStatus(snap);
      if (snap.public_url) setLivePublicUrl(snap.public_url);
      if (snap.tunnel_state) setLiveTunnelState(snap.tunnel_state);
      message.success('tunnel-gui 边车服务已启动');
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '启动失败');
      await loadStatus(false);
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
    } catch (e: unknown) {
      message.error(`停止失败：${e instanceof Error ? e.message : '未知错误'}`);
    } finally {
      setBusyAction(null);
    }
  };

  if (loading && !status) {
    return <ListSkeleton rows={4} />;
  }

  const effectivePublicUrl = (livePublicUrl || status?.public_url || '').replace(/\/+$/, '');
  const mcpPublicEndpoint = effectivePublicUrl ? `${effectivePublicUrl}/mcp` : '';

  return (
    <div className={styles.tunnelTabWrap}>
      <div className={styles.sectionCard}>
        <div className="mb-row-between">
          <div className="mb-stack-4">
            <div className="mb-row-wrap">
              <StatusDot
                status={status?.running ? 'ok' : 'idle'}
                label={status?.running ? 'Tunnel Sidecar 运行中' : 'Tunnel Sidecar 未启动'}
              />
              {status?.running && status.pid && (
                <StatusChip tone="accent">PID {status.pid}</StatusChip>
              )}
              {liveTunnelState && <StatusChip tone="success">{liveTunnelState}</StatusChip>}
              <StatusChip tone="neutral">
                本机目标 127.0.0.1:{status?.local_port ?? 8787}
              </StatusChip>
            </div>
            <div className="mb-text-xs mb-muted">
              {status?.resolved_bin_path ? (
                <>
                  已识别程序：<code className="mb-mono">{status.resolved_bin_path}</code>
                </>
              ) : (
                '尚未检测到 tunnel-gui 可执行文件，请在下方配置路径。'
              )}
            </div>
          </div>

          <div className="mb-row-wrap">
            <Tooltip title="开启后，每次启动 mcp-server-box 时自动拉起边车并启动穿透隧道">
              <div className="mb-row">
                <span className="mb-text-xs mb-muted">随 Box 自启</span>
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
                          checked ? '已开启随 Box 自动启动穿透' : '已关闭随 Box 自动启动穿透'
                        );
                      })
                      .catch((e: unknown) =>
                        message.error(e instanceof Error ? e.message : '保存失败')
                      );
                  }}
                />
              </div>
            </Tooltip>
            <Button size="small" icon={<ReloadOutlined />} onClick={() => void loadStatus(false)}>
              刷新
            </Button>
            {status?.running ? (
              <Popconfirm
                title="确认停止内网穿透边车？"
                description="停止后公网 MCP 接入地址将立即断开，本地局域网不受影响。"
                okText="确认停止"
                cancelText="取消"
                okButtonProps={{ danger: true }}
                onConfirm={() => void handleStop()}
              >
                <Button
                  size="small"
                  danger
                  icon={<PoweroffOutlined />}
                  loading={busyAction === 'stop'}
                >
                  停止边车
                </Button>
              </Popconfirm>
            ) : (
              <Button
                size="small"
                type="primary"
                icon={<PlayCircleOutlined />}
                loading={busyAction === 'start'}
                onClick={() => void handleStart()}
              >
                启动内网穿透
              </Button>
            )}
          </div>
        </div>
      </div>

      {effectivePublicUrl && (
        <Banner
          tone="info"
          actions={
            <div className="mb-row">
              <Button
                size="small"
                icon={<CopyOutlined />}
                onClick={() => {
                  void navigator.clipboard?.writeText(mcpPublicEndpoint);
                  message.success('已复制公网 MCP 地址 (/mcp)');
                }}
              >
                复制 MCP 地址
              </Button>
              <Button
                size="small"
                icon={<ExportOutlined />}
                onClick={() => window.open(effectivePublicUrl, '_blank', 'noopener,noreferrer')}
              >
                打开
              </Button>
            </div>
          }
        >
          <strong>当前公网访问地址：</strong> <CopyText text={effectivePublicUrl} />
        </Banner>
      )}

      {status?.last_error && !status.running && (
        <Banner tone="warning">
          <strong>上次启动异常：</strong> {status.last_error}
        </Banner>
      )}

      {status?.candidates && status.candidates.length > 0 && (
        <div className="mb-subtle-box mb-row-between">
          <div className="mb-stack-4">
            <span className="mb-text-sm mb-fw-500">
              已检测到 {status.candidates.length} 个 Tunnel-GUI 程序（需 v1.2.0 及以上）
            </span>
            <span className="mb-text-xs mb-muted">如有多个版本可直接切换：</span>
          </div>
          <Select
            size="small"
            value={binPath || status.resolved_bin_path || undefined}
            placeholder="选择兼容的 Tunnel-GUI"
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
                .catch((e: unknown) =>
                  message.error(e instanceof Error ? e.message : '切换失败')
                );
            }}
            options={status.candidates.map((c) => ({
              value: c.path,
              disabled: !c.compatible,
              label: `${c.file_name}${c.version ? ` (${c.version})` : ''}${!c.compatible ? ' [需 >= v1.2.0]' : ''}`,
            }))}
          />
        </div>
      )}

      <Collapse
        size="small"
        defaultActiveKey={status?.running ? [] : ['cfg']}
        items={[
          {
            key: 'cfg',
            label: (
              <span className="mb-row">
                <SettingOutlined />
                <span>Sidecar 启动参数与路径配置</span>
              </span>
            ),
            children: (
              <div className="mb-stack-12">
                <div>
                  <div className={styles.fieldLabel}>远程接入模式</div>
                  <Select
                    size="small"
                    value={mode}
                    onChange={(val) => {
                      setMode(val);
                      setFormDirty(true);
                    }}
                    options={[
                      { value: 'sidecar', label: '内置 Tunnel-GUI 边车（Cloudflare Tunnel）' },
                      { value: 'external', label: '外部反代 / 自建 FRP（仅复用公网域名）' },
                      { value: 'local_only', label: '仅本地回环（不暴露公网）' },
                    ]}
                  />
                </div>
                {mode === 'external' && (
                  <div>
                    <div className={styles.fieldLabel}>
                      外部公网 HTTPS 地址（FRP / Nginx / Caddy，不含尾部 /mcp）
                    </div>
                    <Input
                      value={externalPublicUrl}
                      onChange={(e) => {
                        setExternalPublicUrl(e.target.value);
                        setFormDirty(true);
                      }}
                      placeholder="例如：https://mcp.example.com"
                    />
                  </div>
                )}
                <div>
                  <div className={styles.fieldLabel}>
                    tunnel-gui 可执行文件路径（留空自动探测同目录 / bin / PATH）
                  </div>
                  <Input
                    value={binPath}
                    onChange={(e) => {
                      setBinPath(e.target.value);
                      setFormDirty(true);
                    }}
                    placeholder="例如：./bin/tunnel-gui.exe"
                  />
                </div>
                <div>
                  <div className={styles.fieldLabel}>独立配置数据目录（--data-dir）</div>
                  <Input
                    value={dataDir}
                    onChange={(e) => {
                      setDataDir(e.target.value);
                      setFormDirty(true);
                    }}
                    placeholder="./tunnel-data"
                  />
                </div>
                <div>
                  <div className={styles.fieldLabel}>允许 iframe 嵌套的宿主来源（--allow-origin）</div>
                  <Input
                    value={allowOrigin}
                    onChange={(e) => {
                      setAllowOrigin(e.target.value);
                      setFormDirty(true);
                    }}
                    placeholder="默认 *"
                  />
                </div>
                <div>
                  <div className={styles.fieldLabel}>
                    传输协议（QUIC 阻断/TUN 代理环境建议选自动回退或 HTTP2）
                  </div>
                  <div className="mb-row-wrap">
                    <Select
                      size="small"
                      value={protocol}
                      onChange={(val) => {
                        setProtocol(val);
                        setFormDirty(true);
                      }}
                      options={[
                        { value: 'auto', label: '自动（QUIC 失败自动回退 HTTP2）' },
                        { value: 'http2', label: '强制 HTTP2（防 UDP 阻断）' },
                        { value: 'quic', label: '强制 QUIC' },
                      ]}
                    />
                    {status?.fallback_to_http2 && (
                      <StatusChip tone="accent">已自动回退 HTTP2</StatusChip>
                    )}
                    {!status?.fallback_to_http2 && status?.effective_protocol && (
                      <StatusChip tone="neutral">{`当前协议: ${status.effective_protocol}`}</StatusChip>
                    )}
                  </div>
                </div>
                <div className="mb-row-between">
                  <div className="mb-row">
                    <Switch
                      checked={autoStart}
                      onChange={(val) => {
                        setAutoStart(val);
                        setFormDirty(true);
                      }}
                      size="small"
                    />
                    <span className="mb-text-sm">随 MCP Box 启动时自动拉起穿透边车</span>
                  </div>
                  <Button
                    size="small"
                    icon={<SaveOutlined />}
                    loading={busyAction === 'save'}
                    onClick={() => void handleSaveConfig()}
                  >
                    保存配置
                  </Button>
                </div>
              </div>
            ),
          },
        ]}
      />

      {status?.running && status.embed_url ? (
        <div className={styles.tunnelFrameBox}>
          <div className="mb-row-between mb-pad-12">
            <div className="mb-row">
              <StatusDot
                status="ok"
                label={
                  status.embed_url.startsWith('/_tunnel')
                    ? '同源代理已启用（支持局域网 / 手机 / HTTPS 远程访问）'
                    : 'Tunnel GUI 本地嵌入'
                }
              />
            </div>
            <div className="mb-row">
              <Button
                size="small"
                icon={<ReloadOutlined />}
                onClick={() => setIframeNonce((n) => n + 1)}
              >
                重载面板
              </Button>
              <Button
                size="small"
                icon={<ExportOutlined />}
                disabled={!isSafeNavigableUrl(status.embed_url)}
                onClick={() => {
                  if (isSafeNavigableUrl(status.embed_url)) {
                    window.open(status.embed_url!, '_blank', 'noopener,noreferrer');
                  }
                }}
              >
                新标签页打开
              </Button>
            </div>
          </div>
          <iframe
            key={iframeNonce}
            ref={tunnelIframeRef}
            title="Tunnel GUI 内网穿透设置"
            src={status.embed_url}
            allow="clipboard-write"
            referrerPolicy="no-referrer"
            className={styles.tunnelIframe}
          />
        </div>
      ) : (
        <div className="mb-surface">
          <EmptyState
            title="内网穿透边车尚未启动"
            description={`点击「启动内网穿透」后将自动预填本机端口 ${status?.local_port ?? 8787} 并在此处嵌入 Tunnel GUI 设置界面。`}
            action={
              <Button
                icon={<PlayCircleOutlined />}
                loading={busyAction === 'start'}
                onClick={() => void handleStart()}
              >
                立即启动并加载界面
              </Button>
            }
          />
        </div>
      )}

      <PortPreviewsCard />
      <ExposeSharesCard />

      <StickySaveBar
        open={formDirty}
        saving={busyAction === 'save'}
        summary="内网穿透配置有未保存的更改"
        onSave={() => void handleSaveConfig()}
        onDiscard={() => {
          setFormDirty(false);
          void loadStatus(true);
        }}
      />
    </div>
  );
}
