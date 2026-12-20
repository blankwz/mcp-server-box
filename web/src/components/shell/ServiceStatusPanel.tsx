import { useState } from 'react';
import { Button } from 'antd';
import { CheckOutlined, CopyOutlined } from '@ant-design/icons';
import { ServerStatus } from '../../api';
import styles from './shell.module.css';

export function formatUptime(secs?: number): string {
  if (!secs || secs < 60) return '不足 1 分钟';
  const hours = Math.floor(secs / 3600);
  const mins = Math.floor((secs % 3600) / 60);
  if (hours === 0) return `${mins} 分钟`;
  if (hours < 24) return mins > 0 ? `${hours} 小时 ${mins} 分钟` : `${hours} 小时`;
  const days = Math.floor(hours / 24);
  const remHours = hours % 24;
  return remHours > 0 ? `${days} 天 ${remHours} 小时` : `${days} 天`;
}

export function resolveLocalMcpUrl(status: ServerStatus | null): string {
  if (!status?.bind) {
    if (typeof window !== 'undefined') {
      return `${window.location.origin}/mcp`;
    }
    return '/mcp';
  }
  const normalizedBind = status.bind.startsWith('0.0.0.0:')
    ? `127.0.0.1:${status.bind.slice('0.0.0.0:'.length)}`
    : status.bind;
  return `http://${normalizedBind}/mcp`;
}

interface CopyRowProps {
  label: string;
  value: string;
}

function CopyUrlRow({ label, value }: CopyRowProps) {
  const [copied, setCopied] = useState(false);

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(value);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      // silent fallback
    }
  };

  return (
    <div className={styles.statusRow}>
      <span className={styles.statusKey}>{label}</span>
      <div className={styles.urlBox}>
        <span className={styles.urlText} title={value}>
          {value}
        </span>
        <button
          type="button"
          className={copied ? `${styles.copyBtn} ${styles.copyOk}` : styles.copyBtn}
          onClick={handleCopy}
          aria-label={`复制${label}`}
          title={copied ? '已复制' : '复制'}
        >
          {copied ? <CheckOutlined /> : <CopyOutlined />}
        </button>
      </div>
    </div>
  );
}

export interface ServiceStatusPanelProps {
  status: ServerStatus | null;
  version: string;
  tunnelPluginEnabled: boolean;
  isMobile?: boolean;
  onOpenTunnel?: () => void;
}

export function ServiceStatusPanel({
  status,
  version,
  tunnelPluginEnabled,
  isMobile = false,
  onOpenTunnel,
}: ServiceStatusPanelProps) {
  const paused = !!status?.kill_switch;
  const mcpUrl = resolveLocalMcpUrl(status);
  const publicMcpUrl =
    status?.tunnel?.running && status.tunnel.public_url
      ? `${status.tunnel.public_url.replace(/\/$/, '')}/mcp`
      : null;

  return (
    <div className={isMobile ? `${styles.statusPanel} ${styles.statusPanelMobile}` : styles.statusPanel}>
      <div className={styles.statusPanelHead}>
        <span className={styles.statusPanelTitle}>
          <span
            className={`${styles.statusDot} ${
              paused ? styles.statusDotDanger : status ? styles.statusDotOk : styles.statusDotIdle
            }`}
          />
          <span>{paused ? '所有 AI 已暂停' : status ? '服务运行中' : '连接服务中…'}</span>
        </span>
        {version && (
          <span className={styles.statusVersion}>
            v{version}
            {status?.dev_mode ? ' · DEV' : ''}
          </span>
        )}
      </div>

      <div className={styles.statusRows}>
        <CopyUrlRow label="本机 MCP 地址" value={mcpUrl} />

        {publicMcpUrl ? (
          <CopyUrlRow label="外网穿透地址" value={publicMcpUrl} />
        ) : (
          tunnelPluginEnabled && (
            <div className={styles.statusRowInline}>
              <span className={styles.statusKey}>外网穿透</span>
              <span className={styles.statusVal}>
                {status?.tunnel?.running ? '连接建立中' : '未启动'}
                {onOpenTunnel && (
                  <Button type="link" size="small" onClick={onOpenTunnel}>
                    去管理
                  </Button>
                )}
              </span>
            </div>
          )
        )}

        <div className={styles.statusRowInline}>
          <span className={styles.statusKey}>运行时长</span>
          <span className={styles.statusVal}>{formatUptime(status?.uptime_secs)}</span>
        </div>

        {version && (
          <div className={styles.statusRowInline}>
            <span className={styles.statusKey}>当前版本</span>
            <span className={styles.statusVal}>v{version}</span>
          </div>
        )}
      </div>
    </div>
  );
}
