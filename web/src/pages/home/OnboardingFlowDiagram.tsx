import React from 'react';
import {
  ApiOutlined,
  CloudServerOutlined,
  FolderOutlined,
  GlobalOutlined,
  LaptopOutlined,
  RobotOutlined,
  SafetyCertificateOutlined,
  WifiOutlined,
} from '@ant-design/icons';
import { StatusChip, StatusChipTone } from '../../components/ui';
import styles from './home.module.css';

export type OnboardingScenario = 'server_ops' | 'local_web' | 'local_magpie';
export type ServerNetworkMode = 'lan' | 'internet';

export interface OnboardingFlowDiagramProps {
  scenario: OnboardingScenario;
  networkMode: ServerNetworkMode;
  activeStep: number;
  selectedLanIp: string;
  port: number;
  ipWhitelist: string[];
  tunnelRunning: boolean;
  tunnelPublicUrl?: string | null;
  magpieEnabled: boolean;
  magpieConnected: boolean;
  magpieModelCount: number;
  useTunnelForMagpie?: boolean;
  clientLabel: string;
  policyLabel: string;
  folderName: string;
  firstCallDetected?: boolean;
}

interface FlowNodeProps {
  active?: boolean;
  done?: boolean;
  icon: React.ReactNode;
  eyebrow: string;
  title: string;
  subtitle: string;
  chips?: Array<{ label: string; tone?: StatusChipTone }>;
}

function FlowNode({
  active,
  done,
  icon,
  eyebrow,
  title,
  subtitle,
  chips = [],
}: FlowNodeProps) {
  const cls = [
    styles.flowNode,
    active ? styles.flowNodeActive : '',
    !active && done ? styles.flowNodeDone : '',
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <div className={cls}>
      <div className={active ? `${styles.flowEyebrow} ${styles.flowEyebrowActive}` : styles.flowEyebrow}>
        {icon}
        <span>{eyebrow}</span>
      </div>
      <div className="mb-text-sm mb-fw-600">{title}</div>
      <div className={styles.flowSubtitle}>{subtitle}</div>
      {chips.length > 0 && (
        <div className="mb-row-wrap">
          {chips.map((c) => (
            <StatusChip key={c.label} tone={c.tone || 'neutral'}>
              {c.label}
            </StatusChip>
          ))}
        </div>
      )}
    </div>
  );
}

export function OnboardingFlowDiagram({
  scenario,
  networkMode,
  activeStep,
  selectedLanIp,
  port,
  ipWhitelist,
  tunnelRunning,
  tunnelPublicUrl,
  magpieEnabled,
  magpieConnected,
  magpieModelCount,
  useTunnelForMagpie,
  clientLabel,
  policyLabel,
  folderName,
  firstCallDetected,
}: OnboardingFlowDiagramProps) {
  const isLan = scenario === 'server_ops' && networkMode === 'lan';
  const usesTunnel =
    (scenario === 'server_ops' && networkMode === 'internet') ||
    scenario === 'local_web' ||
    (scenario === 'local_magpie' && Boolean(useTunnelForMagpie));

  const aiTitle =
    scenario === 'local_web'
      ? `网页端 AI（${clientLabel}）`
      : scenario === 'local_magpie'
        ? `主控 AI（${clientLabel}）`
        : `远程控制端（${clientLabel}）`;
  const aiSubtitle =
    scenario === 'local_web'
      ? '浏览器连接 · 随时换 AI 接力'
      : scenario === 'local_magpie'
        ? '统筹多模型分工协作'
        : '开发机发起远程开发与排查指令';

  let netIcon: React.ReactNode = <ApiOutlined />;
  let netTitle = '本机回环直连';
  let netSubtitle = `127.0.0.1:${port}`;
  let netChips: Array<{ label: string; tone?: StatusChipTone }> = [
    { label: '仅本机可见', tone: 'success' },
  ];

  if (isLan) {
    netIcon = <WifiOutlined />;
    netTitle = '局域网直连';
    netSubtitle = selectedLanIp ? `${selectedLanIp}:${port}` : `待选局域网 IP:${port}`;
    netChips = [
      ipWhitelist.length > 0
        ? { label: `已限制 ${ipWhitelist.length} 个来源 IP`, tone: 'success' }
        : { label: '建议限制来源 IP', tone: 'warning' },
    ];
  } else if (usesTunnel) {
    netIcon = <GlobalOutlined />;
    netTitle = '127.0.0.1 + 内网穿透';
    netSubtitle =
      tunnelRunning && tunnelPublicUrl
        ? tunnelPublicUrl
        : `127.0.0.1:${port} → 加密 HTTPS 隧道`;
    netChips = [
      tunnelRunning
        ? { label: '穿透已连通', tone: 'success' }
        : { label: '待开启内网穿透', tone: 'warning' },
    ];
  }

  const showMagpieBranch = scenario === 'local_magpie' || magpieEnabled;
  const targetTitle = showMagpieBranch
    ? '受控目录 + Magpie 模型池'
    : scenario === 'server_ops'
      ? '目标机器受控目录'
      : '本机受控项目目录';
  const targetSubtitle = folderName
    ? `项目：${folderName}${showMagpieBranch ? ' · Magpie 3425' : ''}`
    : '待选择允许 AI 访问的文件夹';
  const targetChips: Array<{ label: string; tone?: StatusChipTone }> = [
    { label: folderName ? `目录：${folderName}` : '待选目录', tone: folderName ? 'success' : 'neutral' },
  ];
  if (showMagpieBranch) {
    targetChips.push({
      label: magpieConnected
        ? `Magpie ${magpieModelCount} 个模型`
        : magpieEnabled
          ? 'Magpie 已开启'
          : '待连接 Magpie',
      tone: magpieConnected ? 'success' : magpieEnabled ? 'accent' : 'warning',
    });
  }

  return (
    <div className={styles.flowWrap}>
      <div className="mb-row-between">
        <span className="mb-text-xs mb-fw-600">工作原理与当前连接链路</span>
        <span className="mb-text-xs mb-muted">
          AI 应用 → 连接 → 权限方案（{policyLabel}）→ 项目文件夹 → 活动记录（改动可撤销）
        </span>
      </div>

      <div className={styles.flowGrid}>
        <FlowNode
          active={activeStep === 0 || activeStep === 3}
          done={Boolean(firstCallDetected)}
          icon={scenario === 'local_web' ? <GlobalOutlined /> : <RobotOutlined />}
          eyebrow="1. AI 应用"
          title={aiTitle}
          subtitle={aiSubtitle}
          chips={[{ label: scenario === 'local_web' ? '网页直连' : '受控接入', tone: 'accent' }]}
        />

        <FlowNode
          active={activeStep === 1}
          done={activeStep > 1 && (!usesTunnel || tunnelRunning)}
          icon={netIcon}
          eyebrow="2. 连接通道"
          title={netTitle}
          subtitle={netSubtitle}
          chips={netChips}
        />

        <FlowNode
          active={activeStep === 2}
          done={activeStep > 2}
          icon={<SafetyCertificateOutlined />}
          eyebrow="3. 权限方案与记录"
          title={`方案：${policyLabel}`}
          subtitle="每次操作均有记录，文件改动可一键撤销"
          chips={[{ label: '改动可撤销', tone: 'neutral' }]}
        />

        <FlowNode
          active={activeStep === 4}
          done={Boolean(firstCallDetected)}
          icon={
            showMagpieBranch ? (
              <CloudServerOutlined />
            ) : scenario === 'server_ops' ? (
              <LaptopOutlined />
            ) : (
              <FolderOutlined />
            )
          }
          eyebrow="4. 项目文件夹"
          title={targetTitle}
          subtitle={targetSubtitle}
          chips={targetChips}
        />
      </div>
    </div>
  );
}
