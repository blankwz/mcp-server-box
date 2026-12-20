import React from 'react';
import { Button, Collapse, Steps } from 'antd';
import {
  CheckCircleOutlined,
  CloudServerOutlined,
  GlobalOutlined,
  LaptopOutlined,
  SafetyCertificateOutlined,
} from '@ant-design/icons';
import { WorkspaceItem } from '../../api';
import { StatusChip } from '../../components/ui';
import { DirBrowserModal } from '../workspaces/DirBrowserModal';
import styles from './home.module.css';
import { OnboardingFlowDiagram, OnboardingScenario } from './OnboardingFlowDiagram';
import { useWizardController } from './useWizardController';
import { WizardNetworkStep } from './WizardNetworkStep';
import { WizardDeployVerifyStep, WizardTargetStep } from './WizardTargetAndDeploySteps';

const SCENARIO_CARDS: Array<{
  id: OnboardingScenario;
  badge: string;
  icon: React.ReactNode;
  title: string;
  subtitle: string;
  highlights: string[];
}> = [
  {
    id: 'local_web',
    badge: '推荐',
    icon: <GlobalOutlined />,
    title: '本机 + 网页版 AI 接入',
    subtitle: '自带内网穿透，用 Gemini 网页版等支持 MCP 的 AI 控制本机项目，额度用完随时换 AI 接力。',
    highlights: ['无需把整个电脑交给黑盒客户端', '权限、记录与一键撤销全程自己掌控'],
  },
  {
    id: 'server_ops',
    badge: '远程开发',
    icon: <LaptopOutlined />,
    title: '服务器运维 / 跨电脑开发',
    subtitle: '把 MCP Box 装在目标机器，本地 Cursor / Claude Code 连上去改代码、查日志。',
    highlights: ['局域网直连：绑定具体网卡 IP 并限制来源 IP', '互联网连接：仅监听 127.0.0.1 + 加密内网穿透'],
  },
  {
    id: 'local_magpie',
    badge: '多模型',
    icon: <CloudServerOutlined />,
    title: '本机 + Magpie 多模型池',
    subtitle: '联动本机 Magpie 网关后，一个主 AI 连入即可调度多模型协同编码与审查。',
    highlights: ['一个主 AI 指挥多个专长模型分工', '自动按会话汇总用量与费用'],
  },
];

const WHY_POINTS = [
  { title: 'AI 只能看你允许的文件夹', desc: '未添加的目录 AI 完全看不到，支持只看、可修改、完全控制三档权限方案。' },
  { title: '每个操作都有记录', desc: '每一次读取、修改、命令执行与被拦下的尝试都会按时间线清晰留档。' },
  { title: '改错了一键撤销', desc: 'AI 修改文件前自动保留改动前版本，随时查看差异并一键恢复。' },
  { title: '不绑定单一 AI 应用', desc: '配好一次，Cursor、Claude Code、Gemini 网页版随时切换接力。' },
];

export interface FirstTimeWizardProps {
  existingFolders: WorkspaceItem[];
  mcpUrl: string;
  onDismiss: () => void;
  onCompleted: () => void;
}

export function FirstTimeWizard({
  existingFolders,
  mcpUrl,
  onDismiss,
  onCompleted,
}: FirstTimeWizardProps) {
  const ctl = useWizardController(existingFolders, mcpUrl);

  return (
    <div className={styles.wizardRoot}>
      <div className="mb-row-between">
        <div className="mb-stack-4">
          <h1 className="mb-title">首次使用向导</h1>
          <p className="mb-text-sm mb-muted">
            按步骤选好项目文件夹与权限方案，1 分钟完成第一次 AI 接入。
          </p>
        </div>
        <Button type="text" onClick={onDismiss}>
          稍后再说
        </Button>
      </div>

      <OnboardingFlowDiagram
        scenario={ctl.scenario}
        networkMode={ctl.networkMode}
        activeStep={ctl.step}
        selectedLanIp={ctl.selectedLanIp}
        port={ctl.port}
        ipWhitelist={ctl.ipWhitelist}
        tunnelRunning={Boolean(ctl.tunnelStatus?.running)}
        tunnelPublicUrl={ctl.tunnelStatus?.public_url}
        magpieEnabled={Boolean(ctl.magpieCfg?.enabled)}
        magpieConnected={ctl.magpieConnected}
        magpieModelCount={ctl.magpieModelCount}
        useTunnelForMagpie={ctl.useTunnelForMagpie}
        clientLabel={ctl.clientMeta.name}
        policyLabel={ctl.policyLabel}
        folderName={ctl.folderName}
        firstCallDetected={ctl.firstCallDetected}
      />

      <Steps
        size="small"
        current={ctl.step}
        items={[
          { title: '1. 使用方式' },
          { title: '2. 网络通道' },
          { title: '3. 目录与权限' },
          { title: '4. 完成接入' },
          { title: '5. 验证调用' },
        ]}
      />

      {ctl.step === 0 && (
        <div className="mb-stack-16">
          <div className={styles.cardGrid3}>
            {SCENARIO_CARDS.map((card) => {
              const active = ctl.scenario === card.id;
              return (
                <button
                  key={card.id}
                  type="button"
                  className={
                    active ? `${styles.optionCard} ${styles.optionCardActive}` : styles.optionCard
                  }
                  onClick={() => ctl.handleSelectScenario(card.id)}
                >
                  <div className="mb-row-between">
                    <span className="mb-row mb-text-sm mb-fw-600">
                      <span className="mb-accent">{card.icon}</span>
                      <span>{card.title}</span>
                    </span>
                    <StatusChip tone={active ? 'accent' : 'neutral'}>{card.badge}</StatusChip>
                  </div>
                  <span className="mb-text-xs mb-muted">{card.subtitle}</span>
                  <div className="mb-stack-4">
                    {card.highlights.map((h) => (
                      <span key={h} className="mb-text-xs">
                        <CheckCircleOutlined className="mb-success" /> {h}
                      </span>
                    ))}
                  </div>
                </button>
              );
            })}
          </div>

          <Collapse
            size="small"
            items={[
              {
                key: 'why',
                label: (
                  <span className="mb-row mb-text-sm mb-fw-500">
                    <SafetyCertificateOutlined className="mb-accent" />
                    <span>工作原理：MCP Box 如何保护你的项目目录？</span>
                  </span>
                ),
                children: (
                  <div className={styles.cardGrid2}>
                    {WHY_POINTS.map((pt) => (
                      <div key={pt.title} className="mb-subtle-box mb-stack-4">
                        <span className="mb-text-sm mb-fw-600">{pt.title}</span>
                        <span className="mb-text-xs mb-muted">{pt.desc}</span>
                      </div>
                    ))}
                  </div>
                ),
              },
            ]}
          />

          <div className="mb-row">
            <Button type="primary" onClick={() => ctl.setStep(1)}>
              下一步：确认网络通道
            </Button>
          </div>
        </div>
      )}

      {ctl.step === 1 && (
        <WizardNetworkStep
          scenario={ctl.scenario}
          networkMode={ctl.networkMode}
          onNetworkModeChange={(v) => {
            ctl.setNetworkMode(v);
            ctl.setNetworkSavedNotice(null);
          }}
          settings={ctl.settings}
          lanInterfaces={ctl.lanInterfaces}
          selectedLanIp={ctl.selectedLanIp}
          onSelectLanIp={ctl.setSelectedLanIp}
          port={ctl.port}
          ipWhitelist={ctl.ipWhitelist}
          onIpWhitelistChange={ctl.setIpWhitelist}
          savingNetwork={ctl.savingNetwork}
          onSaveLanNetwork={() => void ctl.handleSaveLanNetwork()}
          onClearWhitelist={() => void ctl.handleClearWhitelist()}
          onLockLoopback={() => void ctl.handleLockLoopback()}
          onReloadEnv={() => void ctl.loadEnvState()}
          tunnelRunning={Boolean(ctl.tunnelStatus?.running)}
          tunnelPublicUrl={ctl.tunnelStatus?.public_url}
          startingTunnel={ctl.startingTunnel}
          onStartTunnel={() => void ctl.handleStartTunnel()}
          onOpenTunnelSettings={() => ctl.navigate('plugin', { id: 'tunnel' })}
          magpieEnabled={Boolean(ctl.magpieCfg?.enabled)}
          magpieBaseUrl={ctl.magpieCfg?.base_url || 'http://127.0.0.1:3425'}
          magpieConnected={ctl.magpieConnected}
          magpieModelCount={ctl.magpieModelCount}
          magpieError={ctl.magpieError}
          enablingMagpie={ctl.enablingMagpie}
          magpieTesting={ctl.magpieTesting}
          onEnableMagpie={() => void ctl.handleEnableMagpie()}
          onProbeMagpie={() => void ctl.handleProbeMagpie()}
          useTunnelForMagpie={ctl.useTunnelForMagpie}
          onToggleTunnelForMagpie={ctl.setUseTunnelForMagpie}
          networkSavedNotice={ctl.networkSavedNotice}
          onPrev={() => ctl.setStep(0)}
          onNext={() => ctl.setStep(2)}
        />
      )}

      {ctl.step === 2 && (
        <WizardTargetStep
          existingFolders={existingFolders}
          folderPath={ctl.folderPath}
          folderName={ctl.folderName}
          onChangeFolder={(p, n) => {
            ctl.setFolderPath(p);
            ctl.setFolderName(n);
          }}
          onOpenBrowse={() => ctl.setBrowseControlledOpen(true)}
          clientKind={ctl.clientKind}
          onSelectClient={ctl.setClientKind}
          policyId={ctl.policyId}
          onSelectPolicy={ctl.setPolicyId}
          creating={ctl.creating}
          onPrev={() => ctl.setStep(1)}
          onSubmit={() => void ctl.handleFinishSetup()}
        />
      )}

      {(ctl.step === 3 || ctl.step === 4) && ctl.createdConn && (
        <WizardDeployVerifyStep
          step={ctl.step as 3 | 4}
          createdConn={ctl.createdConn}
          effectiveMcpUrl={ctl.effectiveMcpUrl}
          configText={ctl.configText}
          clientMeta={ctl.clientMeta}
          deployMode={ctl.deployMode}
          onDeployModeChange={ctl.setDeployMode}
          aiSessionDir={ctl.aiSessionDir}
          onAiSessionDirChange={ctl.setAiSessionDir}
          onOpenBrowseAiDir={() => ctl.setBrowseAiDirOpen(true)}
          includeMcp={ctl.includeMcp}
          onIncludeMcpChange={ctl.setIncludeMcp}
          includeSkills={ctl.includeSkills}
          onIncludeSkillsChange={ctl.setIncludeSkills}
          includeCommand={ctl.includeCommand}
          onIncludeCommandChange={ctl.setIncludeCommand}
          writing={ctl.writing}
          onWriteLocal={() => void ctl.handleWriteToLocalAI()}
          onDownloadZip={ctl.handleDownloadZip}
          onAdvanceToVerify={() => ctl.setStep(4)}
          onBackToDeploy={() => ctl.setStep(3)}
          firstCallDetected={ctl.firstCallDetected}
          onCompleted={onCompleted}
        />
      )}

      <DirBrowserModal
        open={ctl.browseControlledOpen}
        initialPath={ctl.folderPath}
        onCancel={() => ctl.setBrowseControlledOpen(false)}
        onConfirm={ctl.handleSelectControlledDir}
      />

      <DirBrowserModal
        open={ctl.browseAiDirOpen}
        initialPath={ctl.aiSessionDir === '~' ? undefined : ctl.aiSessionDir}
        onCancel={() => ctl.setBrowseAiDirOpen(false)}
        onConfirm={(dir) => {
          ctl.setAiSessionDir(dir);
          ctl.setBrowseAiDirOpen(false);
        }}
      />
    </div>
  );
}
