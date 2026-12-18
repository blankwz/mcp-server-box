import React from 'react';
import { Tag } from 'antd';
import {
  ApiOutlined,
  ArrowRightOutlined,
  CloudServerOutlined,
  FolderOutlined,
  GlobalOutlined,
  LaptopOutlined,
  RobotOutlined,
  SafetyCertificateOutlined,
  WifiOutlined,
} from '@ant-design/icons';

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
  tags?: { label: string; color?: string }[];
}

const FlowNode: React.FC<FlowNodeProps> = ({
  active,
  done,
  icon,
  eyebrow,
  title,
  subtitle,
  tags = [],
}) => {
  const borderColor = active
    ? 'var(--color-primary)'
    : done
      ? '#22c55e'
      : 'var(--border-secondary)';
  const background = active
    ? 'var(--color-primary-bg)'
    : done
      ? 'rgba(34, 197, 94, 0.06)'
      : 'var(--bg-container)';

  return (
    <div
      style={{
        flex: '1 1 180px',
        minWidth: 175,
        padding: '12px 14px',
        borderRadius: 'var(--radius-md)',
        border: `1.5px solid ${borderColor}`,
        background,
        boxShadow: active ? '0 0 0 2px rgba(37, 99, 235, 0.12)' : undefined,
        transition: 'all 180ms ease',
      }}
    >
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          gap: 6,
          marginBottom: 4,
          color: active ? 'var(--color-primary)' : 'var(--text-secondary)',
          fontSize: 11,
          fontWeight: 600,
        }}
      >
        {icon}
        <span>{eyebrow}</span>
      </div>
      <div className="text-13 fw-600 text-primary" style={{ lineHeight: 1.35 }}>
        {title}
      </div>
      <div
        className="text-12 text-secondary font-mono"
        style={{
          marginTop: 4,
          lineHeight: 1.4,
          wordBreak: 'break-all',
        }}
      >
        {subtitle}
      </div>
      {tags.length > 0 && (
        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4, marginTop: 8 }}>
          {tags.map((t) => (
            <Tag
              key={t.label}
              color={t.color}
              style={{ margin: 0, fontSize: 11, lineHeight: '18px', padding: '0 6px' }}
            >
              {t.label}
            </Tag>
          ))}
        </div>
      )}
    </div>
  );
};

export const OnboardingFlowDiagram: React.FC<OnboardingFlowDiagramProps> = ({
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
}) => {
  const isLan = scenario === 'server_ops' && networkMode === 'lan';
  const usesTunnel =
    (scenario === 'server_ops' && networkMode === 'internet') ||
    scenario === 'local_web' ||
    (scenario === 'local_magpie' && Boolean(useTunnelForMagpie));

  // Node 1: Controller AI
  const aiTitle =
    scenario === 'local_web'
      ? `网页端 AI（${clientLabel}）`
      : scenario === 'local_magpie'
        ? `主控 AI（${clientLabel}）`
        : `远程控制端（${clientLabel}）`;
  const aiSubtitle =
    scenario === 'local_web'
      ? '浏览器直接连 MCP · 额度用完随时换 AI 接力'
      : scenario === 'local_magpie'
        ? '一个大脑经 MCP 统筹多模型分工协作'
        : '本地电脑 / IDE 发起远程开发与运维指令';

  // Node 2: Network Link
  let netIcon: React.ReactNode = <ApiOutlined />;
  let netTitle = '本机回环直连';
  let netSubtitle = `127.0.0.1:${port}`;
  let netTags: { label: string; color?: string }[] = [{ label: '仅本机可见', color: 'green' }];

  if (isLan) {
    netIcon = <WifiOutlined />;
    netTitle = '局域网网卡直连';
    netSubtitle = selectedLanIp ? `${selectedLanIp}:${port}` : `待选择本机局域网 IP:${port}`;
    netTags = [
      { label: '绑定具体网卡 IP', color: 'blue' },
      ipWhitelist.length > 0
        ? { label: `白名单 ${ipWhitelist.length} 个 IP`, color: 'green' }
        : { label: '建议添加 IP 白名单', color: 'orange' },
    ];
  } else if (usesTunnel) {
    netIcon = <GlobalOutlined />;
    netTitle = '127.0.0.1 + 内网穿透';
    netSubtitle =
      tunnelRunning && tunnelPublicUrl
        ? tunnelPublicUrl
        : `127.0.0.1:${port} → 加密 HTTPS 隧道`;
    netTags = [
      { label: '不裸露公网端口', color: 'green' },
      tunnelRunning
        ? { label: '穿透已连通', color: 'green' }
        : { label: '待开启内网穿透', color: 'orange' },
    ];
  }

  // Node 3: MCP Box Security Gate
  const gateTags: { label: string; color?: string }[] = [
    { label: `权限：${policyLabel}`, color: policyLabel === '只看' ? 'green' : policyLabel === '可修改' ? 'orange' : 'blue' },
    { label: '快照可撤销', color: 'default' },
    { label: 'Double-Esc 急停', color: 'default' },
  ];

  // Node 4: Controlled Targets
  const showMagpieBranch = scenario === 'local_magpie' || magpieEnabled;
  const targetTitle = showMagpieBranch
    ? '受控目录 + Magpie 模型池'
    : scenario === 'server_ops'
      ? '目标服务器受控目录'
      : '本机受控项目目录';
  const targetSubtitle = folderName
    ? `工作区：${folderName}${showMagpieBranch ? ' ｜ 网关：127.0.0.1:3425' : ''}`
    : showMagpieBranch
      ? '待选项目文件夹 ｜ Magpie 本地模型网关'
      : '待选择允许 AI 访问的文件夹';
  const targetTags: { label: string; color?: string }[] = [
    { label: folderName ? `目录：${folderName}` : '待选目录', color: folderName ? 'green' : 'default' },
  ];
  if (showMagpieBranch) {
    targetTags.push({
      label: magpieConnected
        ? `Magpie ${magpieModelCount} 个模型就绪`
        : magpieEnabled
          ? 'Magpie 已开启'
          : '待连接 Magpie',
      color: magpieConnected ? 'green' : magpieEnabled ? 'blue' : 'orange',
    });
  }

  return (
    <div
      className="surface-subtle"
      style={{
        padding: '14px 16px',
        borderRadius: 'var(--radius-md)',
      }}
    >
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 8,
          marginBottom: 10,
          flexWrap: 'wrap',
        }}
      >
        <span className="text-12 fw-600 text-primary">
          实时连接架构流程图（随下方选择动态更新）
        </span>
        <span className="text-11 text-secondary">
          {isLan
            ? '局域网直连：仅指定网卡与白名单 IP 可接入'
            : usesTunnel
              ? '穿透模式：本机仅监听 127.0.0.1，通过安全隧道对外提供 HTTPS'
              : '本机隔离模式：流量完全不出本机'}
        </span>
      </div>

      <div
        style={{
          display: 'flex',
          alignItems: 'stretch',
          gap: 8,
          flexWrap: 'wrap',
        }}
      >
        <FlowNode
          active={activeStep === 0 || activeStep === 3}
          done={Boolean(firstCallDetected)}
          icon={scenario === 'local_web' ? <GlobalOutlined /> : <RobotOutlined />}
          eyebrow="1. 控制端 AI"
          title={aiTitle}
          subtitle={aiSubtitle}
          tags={[
            {
              label:
                scenario === 'local_web'
                  ? '免装黑盒客户端'
                  : scenario === 'local_magpie'
                    ? '多模型指挥官'
                    : '远程开发/运维',
              color: 'geekblue',
            },
          ]}
        />

        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            color: 'var(--text-tertiary)',
            padding: '0 2px',
          }}
        >
          <ArrowRightOutlined />
        </div>

        <FlowNode
          active={activeStep === 1}
          done={activeStep > 1 && (!usesTunnel || tunnelRunning)}
          icon={netIcon}
          eyebrow="2. 网络通道"
          title={netTitle}
          subtitle={netSubtitle}
          tags={netTags}
        />

        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            color: 'var(--text-tertiary)',
            padding: '0 2px',
          }}
        >
          <ArrowRightOutlined />
        </div>

        <FlowNode
          active={activeStep === 2}
          done={activeStep > 2}
          icon={<SafetyCertificateOutlined />}
          eyebrow="3. MCP Box 安全闸门"
          title="鉴权 · 沙箱 · 审计"
          subtitle="所有读写与命令均经透明白名单与审计留痕"
          tags={gateTags}
        />

        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            color: 'var(--text-tertiary)',
            padding: '0 2px',
          }}
        >
          <ArrowRightOutlined />
        </div>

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
          eyebrow="4. 受控目标"
          title={targetTitle}
          subtitle={targetSubtitle}
          tags={targetTags}
        />
      </div>
    </div>
  );
};
