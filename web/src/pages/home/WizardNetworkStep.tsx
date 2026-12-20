import React from 'react';
import { Button, Segmented, Select, Switch } from 'antd';
import {
  ApiOutlined,
  PlayCircleOutlined,
  ReloadOutlined,
  SettingOutlined,
  WifiOutlined,
} from '@ant-design/icons';
import { LanInterface, SystemSettings } from '../../api';
import { Banner, StatusChip, StatusDot } from '../../components/ui';
import styles from './home.module.css';
import { OnboardingScenario, ServerNetworkMode } from './OnboardingFlowDiagram';

export interface WizardNetworkStepProps {
  scenario: OnboardingScenario;
  networkMode: ServerNetworkMode;
  onNetworkModeChange: (next: ServerNetworkMode) => void;
  settings: SystemSettings | null;
  lanInterfaces: LanInterface[];
  selectedLanIp: string;
  onSelectLanIp: (ip: string) => void;
  port: number;
  ipWhitelist: string[];
  onIpWhitelistChange: (vals: string[]) => void;
  savingNetwork: boolean;
  onSaveLanNetwork: () => void;
  onClearWhitelist: () => void;
  onLockLoopback: () => void;
  onReloadEnv: () => void;
  tunnelRunning: boolean;
  tunnelPublicUrl?: string | null;
  startingTunnel: boolean;
  onStartTunnel: () => void;
  onOpenTunnelSettings: () => void;
  magpieEnabled: boolean;
  magpieBaseUrl: string;
  magpieConnected: boolean;
  magpieModelCount: number;
  magpieError: string | null;
  enablingMagpie: boolean;
  magpieTesting: boolean;
  onEnableMagpie: () => void;
  onProbeMagpie: () => void;
  useTunnelForMagpie: boolean;
  onToggleTunnelForMagpie: (checked: boolean) => void;
  networkSavedNotice: string | null;
  onPrev: () => void;
  onNext: () => void;
}

export function WizardNetworkStep({
  scenario,
  networkMode,
  onNetworkModeChange,
  settings,
  lanInterfaces,
  selectedLanIp,
  onSelectLanIp,
  port,
  ipWhitelist,
  onIpWhitelistChange,
  savingNetwork,
  onSaveLanNetwork,
  onClearWhitelist,
  onLockLoopback,
  onReloadEnv,
  tunnelRunning,
  tunnelPublicUrl,
  startingTunnel,
  onStartTunnel,
  onOpenTunnelSettings,
  magpieEnabled,
  magpieBaseUrl,
  magpieConnected,
  magpieModelCount,
  magpieError,
  enablingMagpie,
  magpieTesting,
  onEnableMagpie,
  onProbeMagpie,
  useTunnelForMagpie,
  onToggleTunnelForMagpie,
  networkSavedNotice,
  onPrev,
  onNext,
}: WizardNetworkStepProps) {
  const renderTunnelPanel = (desc: React.ReactNode) => (
    <div className={styles.panelBox}>
      <span className="mb-text-xs mb-muted">{desc}</span>
      {ipWhitelist.length > 0 && (
        <Banner
          tone="warning"
          actions={
            <Button size="small" loading={savingNetwork} onClick={onClearWhitelist}>
              清空限制
            </Button>
          }
        >
          检测到来源 IP 限制（{ipWhitelist.join(', ')}），可能拦下穿透请求。
        </Banner>
      )}
      <div className="mb-row-between">
        <div className="mb-row-wrap">
          <StatusChip tone={settings?.host === '127.0.0.1' ? 'success' : 'warning'}>
            监听：{settings?.bind || `127.0.0.1:${port}`}
          </StatusChip>
          <StatusDot
            status={tunnelRunning ? 'ok' : 'idle'}
            label={tunnelRunning ? '内网穿透已连通' : '内网穿透未启动'}
          />
          {tunnelPublicUrl && <code className="mb-mono mb-text-xs">{tunnelPublicUrl}</code>}
        </div>
        <div className="mb-row-wrap">
          {settings?.host !== '127.0.0.1' && (
            <Button size="small" loading={savingNetwork} onClick={onLockLoopback}>
              切回 127.0.0.1
            </Button>
          )}
          {!tunnelRunning && (
            <Button
              size="small"
              icon={<PlayCircleOutlined />}
              loading={startingTunnel}
              onClick={onStartTunnel}
            >
              启动内网穿透
            </Button>
          )}
          <Button size="small" icon={<SettingOutlined />} onClick={onOpenTunnelSettings}>
            穿透设置
          </Button>
        </div>
      </div>
    </div>
  );

  return (
    <div className="mb-stack-16">
      {scenario === 'server_ops' && (
        <>
          <Segmented
            block
            value={networkMode}
            onChange={(v) => onNetworkModeChange(v as ServerNetworkMode)}
            options={[
              { label: '局域网直连（绑定网卡 IP）', value: 'lan' },
              { label: '互联网连接（127.0.0.1 + 内网穿透）', value: 'internet' },
            ]}
          />

          {networkMode === 'lan' ? (
            <div className={styles.panelBox}>
              <span className="mb-text-sm mb-fw-600">选择本机局域网 IP（端口 {port}）</span>
              {lanInterfaces.length > 0 ? (
                <div className={styles.cardGrid3}>
                  {lanInterfaces.map((nic) => {
                    const active = selectedLanIp === nic.ip;
                    return (
                      <button
                        key={nic.ip}
                        type="button"
                        className={
                          active
                            ? `${styles.optionCard} ${styles.optionCardActive}`
                            : styles.optionCard
                        }
                        onClick={() => onSelectLanIp(nic.ip)}
                      >
                        <span className="mb-row mb-mono mb-text-sm mb-fw-600">
                          <WifiOutlined className="mb-accent" />
                          <span>{nic.ip}</span>
                        </span>
                        <span className="mb-text-xs mb-muted">
                          {nic.interface} (/{nic.prefix})
                        </span>
                      </button>
                    );
                  })}
                </div>
              ) : (
                <Banner tone="warning">
                  未探测到局域网网卡 IP，可前往「设置 → 服务地址」核对，或改用内网穿透模式。
                </Banner>
              )}

              <div className="mb-stack-4">
                <span className="mb-text-xs mb-fw-500">允许连接的客户端 IP（可选，回车添加）</span>
                <Select
                  mode="tags"
                  className={styles.fullSelect}
                  tokenSeparators={[',', ' ', '\n']}
                  value={ipWhitelist}
                  onChange={onIpWhitelistChange}
                  placeholder="例如 192.168.1.50（留空则不限制来源 IP）"
                  open={false}
                />
              </div>

              <div className="mb-row">
                <Button
                  loading={savingNetwork}
                  disabled={!selectedLanIp}
                  onClick={onSaveLanNetwork}
                >
                  保存网卡与 IP 限制
                </Button>
                <Button icon={<ReloadOutlined />} onClick={onReloadEnv}>
                  重新探测
                </Button>
              </div>
            </div>
          ) : (
            renderTunnelPanel(
              <>
                本机仅监听 <code className="mb-mono">127.0.0.1:{port}</code>，通过内网穿透生成加密 HTTPS 入口。
              </>
            )
          )}
        </>
      )}

      {scenario === 'local_web' &&
        renderTunnelPanel(
          <>
            本机监听 <code className="mb-mono">127.0.0.1:{port}</code>，通过内置内网穿透生成 HTTPS 地址供网页版 AI 连接。
          </>
        )}

      {scenario === 'local_magpie' && (
        <div className={styles.panelBox}>
          <div className="mb-row-between">
            <div className="mb-row-wrap">
              <StatusDot
                status={magpieConnected || magpieEnabled ? 'ok' : 'idle'}
                label={
                  magpieConnected
                    ? `Magpie 已连通（${magpieModelCount} 个模型）`
                    : magpieEnabled
                      ? 'Magpie 已开启'
                      : 'Magpie 未开启'
                }
              />
              <code className="mb-mono mb-text-xs mb-muted">{magpieBaseUrl}</code>
            </div>
            <div className="mb-row-wrap">
              {!magpieEnabled && (
                <Button size="small" loading={enablingMagpie} onClick={onEnableMagpie}>
                  启用联动
                </Button>
              )}
              <Button
                size="small"
                icon={<ApiOutlined />}
                loading={magpieTesting}
                onClick={onProbeMagpie}
              >
                探测连接
              </Button>
            </div>
          </div>
          {magpieError && <Banner tone="warning">暂未探测到 Magpie 服务：{magpieError}</Banner>}
          <div className="mb-row-between">
            <span className="mb-row mb-text-xs">
              <Switch size="small" checked={useTunnelForMagpie} onChange={onToggleTunnelForMagpie} />
              <span>同时开启内网穿透供网页端 AI 远程调度</span>
            </span>
            {useTunnelForMagpie && !tunnelRunning && (
              <Button size="small" loading={startingTunnel} onClick={onStartTunnel}>
                启动穿透
              </Button>
            )}
          </div>
        </div>
      )}

      {networkSavedNotice && <Banner tone="success">{networkSavedNotice}</Banner>}

      <div className="mb-row">
        <Button onClick={onPrev}>上一步</Button>
        <Button type="primary" onClick={onNext}>
          下一步：选目录与权限
        </Button>
      </div>
    </div>
  );
}
