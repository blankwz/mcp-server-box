import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Alert,
  Button,
  Card,
  Checkbox,
  Col,
  Collapse,
  Input,
  Row,
  Segmented,
  Select,
  Space,
  Steps,
  Switch,
  Tag,
  message,
} from 'antd';
import {
  ApiOutlined,
  CheckCircleOutlined,
  CloudServerOutlined,
  CopyOutlined,
  DownloadOutlined,
  FolderAddOutlined,
  FolderOpenOutlined,
  FolderOutlined,
  GlobalOutlined,
  LaptopOutlined,
  LoadingOutlined,
  PlayCircleOutlined,
  ReloadOutlined,
  SafetyCertificateOutlined,
  SettingOutlined,
  StopOutlined,
  WifiOutlined,
} from '@ant-design/icons';
import { AuditRecord, LanInterface, SystemSettings, WorkspaceItem, apiFetch } from '../../api';
import { CodeBlock, StatusDot } from '../../components/ui';
import { useNavigation } from '../../utils/navigation';
import { DirBrowserModal } from '../workspaces/DirBrowserModal';
import {
  CLIENT_OPTIONS,
  ClientKind,
  buildCommandMarkdown,
  buildMcpConfigJson,
  buildSkillMarkdown,
  downloadAgentZip,
  getClientMeta,
} from '../tokens/exportHelpers';
import {
  OnboardingFlowDiagram,
  OnboardingScenario,
  ServerNetworkMode,
} from './OnboardingFlowDiagram';

interface TunnelQuickStatus {
  running: boolean;
  public_url?: string | null;
  tunnel_state?: string | null;
  resolved_bin_path?: string | null;
}

interface MagpieQuickConfig {
  enabled: boolean;
  base_url: string;
  default_model: string;
}

interface MagpieTestResult {
  ok: boolean;
  models?: { id: string }[];
  error?: string;
}

const SCENARIO_CARDS: {
  id: OnboardingScenario;
  badge: string;
  badgeColor: string;
  icon: React.ReactNode;
  title: string;
  subtitle: string;
  highlights: string[];
}[] = [
  {
    id: 'server_ops',
    badge: '远程运维',
    badgeColor: 'blue',
    icon: <LaptopOutlined />,
    title: '服务器运维 / 远程开发',
    subtitle: '把 MCP Box 装在目标服务器或另一台电脑，本地 AI 直接连上去改代码、查日志、排故障。',
    highlights: [
      '局域网直连：绑定具体网卡 IP + IP 白名单，只放行你自己的电脑',
      '互联网连接：仅监听 127.0.0.1 + 内网穿透，不裸露公网端口',
    ],
  },
  {
    id: 'local_web',
    badge: '推荐 · 无缝接力',
    badgeColor: 'green',
    icon: <GlobalOutlined />,
    title: '本机模式 + Web AI 穿透接力',
    subtitle: '自带内网穿透，用 Gemini 网页版等任意支持 MCP 的 Web AI 控制本机代码，额度用完直接换 AI 接力。',
    highlights: [
      'Antigravity / IDE 额度用完？用 Gemini Web 连上继续干完剩下的活',
      '无需把本机完全交给黑盒桌面客户端，权限与审计全程自己掌控',
    ],
  },
  {
    id: 'local_magpie',
    badge: '多模型协同',
    badgeColor: 'purple',
    icon: <CloudServerOutlined />,
    title: '本机模式 + Magpie 多模型池',
    subtitle: '连接本机 Magpie 网关后，只要一个主 AI 经 MCP 连入，就能调度 Magpie 下的所有模型协同干活。',
    highlights: [
      '一个大脑（如 Gemini）指挥多个专长模型编码、审查、总结',
      '自动按会话聚合真实 Token、缓存命中率与预估费用',
    ],
  },
];

const WHY_MCP_BOX_POINTS = [
  {
    title: '连接链路透明可控',
    desc: '桌面 AI 客户端往往内置黑盒守护进程，私下读了什么目录、发了什么请求很难察觉；通过 MCP Box，所有请求必须走你自己的本地网关。',
  },
  {
    title: '目录与工具分级沙箱',
    desc: '严格锁定白名单文件夹，区分「只看 / 可修改 / 完全控制」三档策略与命令白名单，AI 越不了目录边界。',
  },
  {
    title: '快照回滚 + 物理急停',
    desc: 'AI 每次修改文件前自动留存 SQLite 快照支持一键撤销；随时按 Double-Esc 急停掐断失控操作，全程留存审计记录。',
  },
  {
    title: '不绑定单一客户端',
    desc: '本机配好一次，今天连 Gemini 网页版、明天换 Cursor / Claude Code / 内置聊天随时切换，客户端额度用完直接接力。',
  },
];

const PERM_CARDS = [
  {
    id: 'low',
    title: '只看',
    can: ['读取本机项目文件和图片', '全文搜索代码与大纲', '排查本机端口、日志与系统状态'],
    cannot: ['不能修改或删除文件', '不能运行命令', '不能操作桌面'],
  },
  {
    id: 'medium',
    title: '可修改',
    can: ['包含「只看」的全部能力', '修改此本机项目文件夹的代码', '每次改动自动留档，随时撤销'],
    cannot: ['不能改其他只读文件夹', '不能运行危险命令', '不能操作桌面'],
  },
  {
    id: 'full',
    title: '完全控制',
    can: ['包含「可修改」的全部能力', '运行允许列表中的命令与终端', '启动后台程序与桌面截屏'],
    cannot: ['仍受高危命令拦截保护', '仍受全局「暂停所有 AI」约束', '不可越过文件夹边界'],
  },
];

export interface FirstTimeWizardProps {
  existingFolders: WorkspaceItem[];
  mcpUrl: string;
  onDismiss: () => void;
  onCompleted: () => void;
}

export const FirstTimeWizard: React.FC<FirstTimeWizardProps> = ({
  existingFolders,
  mcpUrl,
  onDismiss,
  onCompleted,
}) => {
  const { navigate, setGlobalWriteMode } = useNavigation();

  const [step, setStep] = useState(0);
  // Step 0: Scenario
  const [scenario, setScenario] = useState<OnboardingScenario>('local_web');

  // Step 1: Network / Tunnel / Magpie live state
  const [settings, setSettings] = useState<SystemSettings | null>(null);
  const [lanInterfaces, setLanInterfaces] = useState<LanInterface[]>([]);
  const [networkMode, setNetworkMode] = useState<ServerNetworkMode>('lan');
  const [selectedLanIp, setSelectedLanIp] = useState('');
  const [port, setPort] = useState(8787);
  const [ipWhitelist, setIpWhitelist] = useState<string[]>([]);
  const [savingNetwork, setSavingNetwork] = useState(false);
  const [networkSavedNotice, setNetworkSavedNotice] = useState<string | null>(null);

  const [tunnelStatus, setTunnelStatus] = useState<TunnelQuickStatus | null>(null);
  const [startingTunnel, setStartingTunnel] = useState(false);
  const [useTunnelForMagpie, setUseTunnelForMagpie] = useState(false);

  const [magpieCfg, setMagpieCfg] = useState<MagpieQuickConfig | null>(null);
  const [magpieTesting, setMagpieTesting] = useState(false);
  const [magpieConnected, setMagpieConnected] = useState(false);
  const [magpieModelCount, setMagpieModelCount] = useState(0);
  const [magpieError, setMagpieError] = useState<string | null>(null);
  const [enablingMagpie, setEnablingMagpie] = useState(false);

  // Step 2: Controlled folder, AI client & policy
  const [folderPath, setFolderPath] = useState(existingFolders[0]?.path || '');
  const [folderName, setFolderName] = useState(existingFolders[0]?.name || '');
  const [browseControlledOpen, setBrowseControlledOpen] = useState(false);

  const [clientKind, setClientKind] = useState<ClientKind>('gemini_web');
  const [policyId, setPolicyId] = useState('low');

  // Step 3: Deploy config
  const [deployMode, setDeployMode] = useState<'remote' | 'local'>('remote');
  const [aiSessionDir, setAiSessionDir] = useState('~');
  const [browseAiDirOpen, setBrowseAiDirOpen] = useState(false);

  const [includeMcp, setIncludeMcp] = useState(true);
  const [includeSkills, setIncludeSkills] = useState(true);
  const [includeCommand, setIncludeCommand] = useState(true);
  const [creating, setCreating] = useState(false);
  const [writing, setWriting] = useState(false);

  const [createdConn, setCreatedConn] = useState<{
    name: string;
    isOAuth: boolean;
    secret: string;
    clientId?: string;
  } | null>(null);
  const [firstCallDetected, setFirstCallDetected] = useState(false);

  const loadEnvState = useCallback(async () => {
    try {
      const [s, t, m] = await Promise.all([
        apiFetch<SystemSettings>('/api/admin/settings'),
        apiFetch<TunnelQuickStatus>('/api/admin/tunnel/status').catch(() => null),
        apiFetch<MagpieQuickConfig>('/api/admin/magpie/config').catch(() => null),
      ]);
      setSettings(s);
      const nics = s.lan_interfaces || [];
      setLanInterfaces(nics);
      setPort(s.port || 8787);
      setIpWhitelist(s.ip_whitelist || []);
      if (s.host && s.host !== '127.0.0.1' && s.host !== '0.0.0.0') {
        setSelectedLanIp(s.host);
      } else if (nics.length > 0) {
        setSelectedLanIp(nics[0].ip);
      }
      if (t) setTunnelStatus(t);
      if (m) setMagpieCfg(m);
    } catch {
      // ignore initial load errors
    }
  }, []);

  useEffect(() => {
    loadEnvState();
  }, [loadEnvState]);

  // Adjust smart defaults when scenario changes
  const handleSelectScenario = (next: OnboardingScenario) => {
    setScenario(next);
    setNetworkSavedNotice(null);
    if (next === 'local_web') {
      setClientKind('gemini_web');
      setDeployMode('remote');
    } else if (next === 'server_ops') {
      if (clientKind === 'gemini_web') setClientKind('cursor');
      setDeployMode('remote');
    } else if (next === 'local_magpie') {
      setClientKind('gemini_web');
      setDeployMode('local');
    }
  };

  useEffect(() => {
    if (step !== 4 || !createdConn || firstCallDetected) return;
    const poll = async () => {
      try {
        const list = await apiFetch<AuditRecord[]>('/api/admin/audits?limit=20');
        if (list.some((a) => a.token_name === createdConn.name)) {
          setFirstCallDetected(true);
        }
      } catch {
        // ignore polling errors
      }
    };
    poll();
    const timer = window.setInterval(poll, 3000);
    return () => window.clearInterval(timer);
  }, [step, createdConn, firstCallDetected]);

  const handleSaveLanNetwork = async () => {
    if (!selectedLanIp) {
      message.warning('请先选择一个本机局域网网卡 IP');
      return;
    }
    setSavingNetwork(true);
    try {
      const res = await apiFetch<{
        saved: boolean;
        bind: string;
        ip_whitelist: string[];
        port_available: boolean;
        restart_required: boolean;
      }>('/api/admin/network', {
        method: 'PUT',
        body: JSON.stringify({
          host: selectedLanIp,
          port,
          ip_whitelist: ipWhitelist,
        }),
      });
      setIpWhitelist(res.ip_whitelist || []);
      const notice = res.restart_required
        ? `已保存监听地址 ${res.bind}（重启 MCP Box 后生效）与全局 IP 白名单（立即生效）`
        : `监听地址 ${res.bind} 与全局 IP 白名单已生效`;
      setNetworkSavedNotice(notice);
      message.success(notice);
      await loadEnvState();
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setSavingNetwork(false);
    }
  };

  const handleClearWhitelist = async () => {
    setSavingNetwork(true);
    try {
      await apiFetch('/api/admin/network', {
        method: 'PUT',
        body: JSON.stringify({
          host: settings?.host || '127.0.0.1',
          port,
          ip_whitelist: [],
        }),
      });
      setIpWhitelist([]);
      const notice = '已清空全局 IP 白名单（立即生效），公网穿透接入不再被局域网白名单拦截';
      setNetworkSavedNotice(notice);
      message.success(notice);
      await loadEnvState();
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setSavingNetwork(false);
    }
  };

  const handleLockLoopback = async () => {
    setSavingNetwork(true);
    try {
      const res = await apiFetch<{
        saved: boolean;
        bind: string;
        restart_required: boolean;
      }>('/api/admin/network', {
        method: 'PUT',
        body: JSON.stringify({
          host: '127.0.0.1',
          port,
        }),
      });
      const notice = res.restart_required
        ? `已切换监听地址为 ${res.bind}（重启 MCP Box 后生效），公网访问将仅通过内网穿透加密通道进行`
        : `当前已仅监听 ${res.bind}，不会对外裸露端口`;
      setNetworkSavedNotice(notice);
      message.success(notice);
      await loadEnvState();
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setSavingNetwork(false);
    }
  };

  const handleStartTunnel = async () => {
    setStartingTunnel(true);
    try {
      const snap = await apiFetch<TunnelQuickStatus>('/api/admin/tunnel/start', {
        method: 'POST',
      });
      setTunnelStatus(snap);
      message.success('内网穿透边车已启动');
    } catch (e: any) {
      message.error(`启动失败：${e.message}（可点右侧前往内网穿透设置检查程序路径）`);
    } finally {
      setStartingTunnel(false);
    }
  };

  const handleProbeMagpie = async () => {
    setMagpieTesting(true);
    setMagpieError(null);
    try {
      const res = await apiFetch<MagpieTestResult>('/api/admin/magpie/test', {
        method: 'POST',
        body: JSON.stringify({}),
      });
      if (res.ok) {
        setMagpieConnected(true);
        setMagpieModelCount(res.models?.length || 0);
        message.success(`Magpie 连通成功，检测到 ${res.models?.length || 0} 个可用模型`);
      } else {
        setMagpieConnected(false);
        setMagpieError(res.error || '连接 Magpie 失败');
      }
    } catch (e: any) {
      setMagpieConnected(false);
      setMagpieError(e.message);
    } finally {
      setMagpieTesting(false);
    }
  };

  const handleEnableMagpie = async () => {
    setEnablingMagpie(true);
    try {
      const baseUrl = magpieCfg?.base_url || 'http://127.0.0.1:3425';
      await apiFetch('/api/admin/magpie/config', {
        method: 'PUT',
        body: JSON.stringify({
          enabled: true,
          base_url: baseUrl,
          default_model: magpieCfg?.default_model || '',
        }),
      });
      setMagpieCfg((prev) => ({
        enabled: true,
        base_url: prev?.base_url || baseUrl,
        default_model: prev?.default_model || '',
      }));
      message.success('已开启 Magpie 多模型池联动');
      await handleProbeMagpie();
    } catch (e: any) {
      message.error(`开启失败：${e.message}`);
    } finally {
      setEnablingMagpie(false);
    }
  };

  const handleSelectControlledDir = (dirPath: string) => {
    setFolderPath(dirPath);
    const existing = existingFolders.find((w) => w.path === dirPath);
    if (existing) {
      setFolderName(existing.name);
    } else {
      const base = dirPath.replace(/[\\/]+$/, '').split(/[\\/]/).filter(Boolean).pop() || 'project';
      setFolderName(base);
    }
    setBrowseControlledOpen(false);
  };

  const effectiveMcpUrl = useMemo(() => {
    const usesTunnel =
      (scenario === 'server_ops' && networkMode === 'internet') ||
      scenario === 'local_web' ||
      (scenario === 'local_magpie' && useTunnelForMagpie);
    if (usesTunnel && tunnelStatus?.running && tunnelStatus.public_url) {
      return `${tunnelStatus.public_url.replace(/\/+$/, '')}/mcp`;
    }
    if (scenario === 'server_ops' && networkMode === 'lan' && selectedLanIp) {
      return `http://${selectedLanIp}:${port}/mcp`;
    }
    return mcpUrl;
  }, [scenario, networkMode, useTunnelForMagpie, tunnelStatus, selectedLanIp, port, mcpUrl]);

  const handleFinishSetup = async () => {
    setCreating(true);
    try {
      const wantWrite = policyId === 'medium' || policyId === 'full';
      let targetWsName = folderName.trim();

      if (folderPath.trim()) {
        if (!targetWsName) {
          targetWsName =
            folderPath.replace(/[\\/]+$/, '').split(/[\\/]/).filter(Boolean).pop() || 'project';
        }
        const already = existingFolders.find((w) => w.name === targetWsName);
        if (!already) {
          await apiFetch('/api/admin/workspaces', {
            method: 'POST',
            body: JSON.stringify({
              name: targetWsName,
              path: folderPath.trim(),
              permission: wantWrite ? 'RW' : 'RO',
              description: '',
              aliases: [],
            }),
          });
        } else if (wantWrite && already.permission !== 'RW') {
          await apiFetch(`/api/admin/workspaces/${encodeURIComponent(already.name)}`, {
            method: 'PUT',
            body: JSON.stringify({ permission: 'RW' }),
          });
        }
      }

      if (wantWrite) {
        await setGlobalWriteMode('readwrite');
      }

      const connName = getClientMeta(clientKind).defaultConnName;
      const allowedWs = targetWsName ? [targetWsName] : [];

      if (clientKind === 'gemini_web') {
        const res = await apiFetch<{
          name: string;
          client_id: string;
          client_secret: string;
        }>('/api/admin/oauth-clients', {
          method: 'POST',
          body: JSON.stringify({
            name: connName,
            default_policy_id: policyId,
            allowed_workspaces: allowedWs,
            redirect_uris: [],
          }),
        });
        setCreatedConn({
          name: res.name,
          isOAuth: true,
          clientId: res.client_id,
          secret: res.client_secret,
        });
      } else {
        const res = await apiFetch<{ id: string; token: string }>('/api/admin/tokens', {
          method: 'POST',
          body: JSON.stringify({
            name: connName,
            policy_id: policyId,
            allowed_workspaces: allowedWs,
            expires_in_days: null,
            ip_whitelist: scenario === 'server_ops' && networkMode === 'lan' ? ipWhitelist : [],
          }),
        });
        setCreatedConn({
          name: connName,
          isOAuth: false,
          secret: res.token,
        });
      }

      setStep(3);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setCreating(false);
    }
  };

  const handleWriteToLocalAI = async () => {
    if (!createdConn || !aiSessionDir.trim()) return;
    if (!includeMcp && !includeSkills && !includeCommand) {
      message.warning('请至少勾选一项要写入的文件');
      return;
    }
    setWriting(true);
    try {
      const res = await apiFetch<{ files: { path: string }[] }>('/api/admin/export-agent-bundle', {
        method: 'POST',
        body: JSON.stringify({
          agent: clientKind,
          target_dir: aiSessionDir.trim(),
          mcp_json_content: buildMcpConfigJson(clientKind, effectiveMcpUrl, createdConn.secret),
          skill_content: buildSkillMarkdown(clientKind),
          command_content: buildCommandMarkdown(),
          include_mcp: includeMcp,
          include_skills: includeSkills,
          include_command: includeCommand,
          mcp_conflict_mode: 'merge',
          dry_run: false,
        }),
      });
      message.success(`已写入 ${res.files.length} 个文件到本机 AI 目录 ${aiSessionDir}`);
      setStep(4);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setWriting(false);
    }
  };

  const clientMeta = getClientMeta(clientKind);
  const policyLabel = PERM_CARDS.find((c) => c.id === policyId)?.title || '只看';
  const configText = createdConn
    ? createdConn.isOAuth
      ? `MCP 地址：${effectiveMcpUrl}\nClient ID：${createdConn.clientId}\nClient Secret：${createdConn.secret}`
      : buildMcpConfigJson(clientKind, effectiveMcpUrl, createdConn.secret)
    : '';

  return (
    <Card>
      <Space direction="vertical" size={20} style={{ width: '100%' }}>
        {/* Header */}
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', gap: 12 }}>
          <div>
            <div className="text-20 fw-600 text-primary">使用引导与可视化配置向导</div>
            <div className="text-13 text-secondary" style={{ marginTop: 4 }}>
              先选你想怎么用 MCP Box，再按流程图一步步配好网络通道、权限护栏与 AI 连接。
            </div>
          </div>
          <Button type="text" onClick={onDismiss}>
            退出向导
          </Button>
        </div>

        {/* Live Visual Architecture Flowchart */}
        <OnboardingFlowDiagram
          scenario={scenario}
          networkMode={networkMode}
          activeStep={step}
          selectedLanIp={selectedLanIp}
          port={port}
          ipWhitelist={ipWhitelist}
          tunnelRunning={Boolean(tunnelStatus?.running)}
          tunnelPublicUrl={tunnelStatus?.public_url}
          magpieEnabled={Boolean(magpieCfg?.enabled)}
          magpieConnected={magpieConnected}
          magpieModelCount={magpieModelCount}
          useTunnelForMagpie={useTunnelForMagpie}
          clientLabel={clientMeta.name}
          policyLabel={policyLabel}
          folderName={folderName}
          firstCallDetected={firstCallDetected}
        />

        <Steps
          size="small"
          current={step}
          items={[
            { title: '1. 选使用场景' },
            { title: '2. 配网络与通道' },
            { title: '3. 选目录与权限' },
            { title: '4. 在 AI 端接入' },
            { title: '5. 验证连上' },
          ]}
        />

        {/* STEP 0: What can mcp-server-box do? Scenario Picker + Transparent Control Comparison */}
        {step === 0 && (
          <Space direction="vertical" size={16} style={{ width: '100%' }}>
            <Row gutter={[12, 12]}>
              {SCENARIO_CARDS.map((card) => {
                const active = scenario === card.id;
                return (
                  <Col xs={24} md={8} key={card.id}>
                    <Card
                      size="small"
                      className="clickable-card"
                      onClick={() => handleSelectScenario(card.id)}
                      style={{
                        height: '100%',
                        borderColor: active ? 'var(--color-primary)' : undefined,
                        background: active ? 'var(--color-primary-bg)' : undefined,
                      }}
                    >
                      <Space direction="vertical" size={8} style={{ width: '100%' }}>
                        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 6 }}>
                          <Space size={6} className="text-14 fw-600 text-primary">
                            <span className="text-accent">{card.icon}</span>
                            <span>{card.title}</span>
                          </Space>
                          <Tag color={card.badgeColor} style={{ margin: 0, fontSize: 11 }}>
                            {card.badge}
                          </Tag>
                        </div>
                        <div className="text-12 text-secondary" style={{ lineHeight: 1.5 }}>
                          {card.subtitle}
                        </div>
                        <Space direction="vertical" size={4} style={{ width: '100%', marginTop: 2 }}>
                          {card.highlights.map((h) => (
                            <div key={h} className="text-12 text-primary" style={{ lineHeight: 1.45 }}>
                              <CheckCircleOutlined className="text-success" /> {h}
                            </div>
                          ))}
                        </Space>
                      </Space>
                    </Card>
                  </Col>
                );
              })}
            </Row>

            {/* Why MCP Box + Web AI vs opaque desktop AI clients */}
            <Collapse
              size="small"
              defaultActiveKey={['why']}
              items={[
                {
                  key: 'why',
                  label: (
                    <Space size={6}>
                      <SafetyCertificateOutlined className="text-accent" />
                      <span className="text-13 fw-600 text-primary">
                        为什么推荐「MCP Box + 任意 Web AI」，而不是直接把权限交给桌面 AI 客户端？
                      </span>
                    </Space>
                  ),
                  children: (
                    <Row gutter={[12, 12]}>
                      {WHY_MCP_BOX_POINTS.map((pt) => (
                        <Col xs={24} sm={12} key={pt.title}>
                          <div
                            className="surface-subtle"
                            style={{ padding: '10px 12px', height: '100%', borderRadius: 'var(--radius-sm)' }}
                          >
                            <div className="text-13 fw-600 text-primary">{pt.title}</div>
                            <div className="text-12 text-secondary" style={{ marginTop: 4, lineHeight: 1.5 }}>
                              {pt.desc}
                            </div>
                          </div>
                        </Col>
                      ))}
                    </Row>
                  ),
                },
              ]}
            />

            <Space size={8}>
              <Button type="primary" onClick={() => setStep(1)}>
                下一步：配置网络与通道
              </Button>
            </Space>
          </Space>
        )}

        {/* STEP 1: Network / Tunnel / Magpie Configuration */}
        {step === 1 && (
          <Space direction="vertical" size={16} style={{ width: '100%' }}>
            {/* Scenario 1: Server Ops -> LAN vs Internet */}
            {scenario === 'server_ops' && (
              <>
                <div>
                  <div className="text-13 fw-600 text-primary" style={{ marginBottom: 8 }}>
                    你准备怎么连接到这台机器？
                  </div>
                  <Segmented
                    block
                    value={networkMode}
                    onChange={(v) => {
                      setNetworkMode(v as ServerNetworkMode);
                      setNetworkSavedNotice(null);
                    }}
                    options={[
                      {
                        label: (
                          <Space size={6}>
                            <WifiOutlined />
                            <span>局域网直连（绑定网卡 IP + 白名单）</span>
                          </Space>
                        ),
                        value: 'lan',
                      },
                      {
                        label: (
                          <Space size={6}>
                            <GlobalOutlined />
                            <span>互联网远程连接（127.0.0.1 + 内网穿透）</span>
                          </Space>
                        ),
                        value: 'internet',
                      },
                    ]}
                  />
                </div>

                {networkMode === 'lan' ? (
                  <Card size="small" title="局域网网卡 IP 与全局 IP 白名单">
                    <Space direction="vertical" size={14} style={{ width: '100%' }}>
                      <div className="text-12 text-secondary">
                        推荐直接绑定本机具体的<strong>局域网网卡 IP</strong>，并配合下方 IP 白名单，确保只有你的电脑能连接。
                        如确需监听 <code className="font-mono">0.0.0.0</code>（全网卡），请前往{' '}
                        <Button
                          type="link"
                          size="small"
                          style={{ padding: 0, height: 'auto', fontSize: 12 }}
                          onClick={() => navigate('settings', { tab: 'network' })}
                        >
                          设置 → 服务地址
                        </Button>{' '}
                        配置。
                      </div>

                      {lanInterfaces.length > 0 ? (
                        <div>
                          <div className="text-12 fw-600 text-primary" style={{ marginBottom: 8 }}>
                            点击选择本机局域网网卡 IP（端口 <code className="font-mono">{port}</code>）：
                          </div>
                          <Row gutter={[10, 10]}>
                            {lanInterfaces.map((nic) => {
                              const active = selectedLanIp === nic.ip;
                              return (
                                <Col xs={24} sm={12} md={8} key={nic.ip}>
                                  <Card
                                    size="small"
                                    className="clickable-card"
                                    onClick={() => setSelectedLanIp(nic.ip)}
                                    style={{
                                      borderColor: active ? 'var(--color-primary)' : undefined,
                                      background: active ? 'var(--color-primary-bg)' : undefined,
                                    }}
                                  >
                                    <Space size={6}>
                                      <WifiOutlined className="text-accent" />
                                      <span className="font-mono text-13 fw-600 text-primary">
                                        {nic.ip}
                                      </span>
                                      {nic.is_private && (
                                        <Tag color="green" style={{ margin: 0, fontSize: 11 }}>
                                          局域网
                                        </Tag>
                                      )}
                                    </Space>
                                    <div className="text-11 text-secondary" style={{ marginTop: 4 }}>
                                      网卡：{nic.interface} (/{nic.prefix})
                                    </div>
                                  </Card>
                                </Col>
                              );
                            })}
                          </Row>
                        </div>
                      ) : (
                        <Alert
                          type="warning"
                          showIcon
                          message="未自动探测到非回环局域网网卡 IP"
                          description="你可以直接前往「设置 → 服务地址」手动核对监听地址，或改用「互联网远程连接（内网穿透）」。"
                        />
                      )}

                      <div>
                        <div className="text-12 fw-600 text-primary" style={{ marginBottom: 6 }}>
                          全局 IP 白名单（强烈建议填写你本地控制端电脑的局域网 IP）：
                        </div>
                        <Select
                          mode="tags"
                          style={{ width: '100%' }}
                          tokenSeparators={[',', ' ', '\n']}
                          value={ipWhitelist}
                          onChange={(vals) => setIpWhitelist(vals)}
                          placeholder="输入允许连接的客户端 IP 后按回车，例如 192.168.1.50（留空则不限制来源 IP）"
                          open={false}
                        />
                        <div className="text-11 text-secondary" style={{ marginTop: 4 }}>
                          白名单保存后立即生效，也可随时在「设置 → 服务地址」中修改。
                        </div>
                      </div>

                      <Space size={8} wrap>
                        <Button
                          type="primary"
                          loading={savingNetwork}
                          disabled={!selectedLanIp}
                          onClick={handleSaveLanNetwork}
                        >
                          保存网卡 IP 与白名单
                        </Button>
                        <Button icon={<ReloadOutlined />} onClick={loadEnvState}>
                          重新探测网卡
                        </Button>
                      </Space>
                    </Space>
                  </Card>
                ) : (
                  <Card size="small" title="互联网安全通道：127.0.0.1 + 内置内网穿透">
                    <Space direction="vertical" size={14} style={{ width: '100%' }}>
                      <div className="surface-subtle text-12 text-secondary" style={{ padding: '10px 12px' }}>
                        互联网远程访问时，<strong>不要</strong>把端口直接暴露在公网。只需让 MCP Box 监听{' '}
                        <code className="font-mono">127.0.0.1:{port}</code>，再通过内置内网穿透生成加密 HTTPS 地址即可。
                      </div>

                      {ipWhitelist.length > 0 && (
                        <Alert
                          type="warning"
                          showIcon
                          message={`检测到全局 IP 白名单（${ipWhitelist.join(', ')}）`}
                          description="经内网穿透接入的云端 AI 来源 IP 为公网 IP，残留的局域网 IP 白名单可能会拦截连接。"
                          action={
                            <Button size="small" loading={savingNetwork} onClick={handleClearWhitelist}>
                              一键清空
                            </Button>
                          }
                        />
                      )}

                      <div
                        style={{
                          display: 'flex',
                          alignItems: 'center',
                          justifyContent: 'space-between',
                          gap: 12,
                          flexWrap: 'wrap',
                        }}
                      >
                        <Space size={8} wrap>
                          <Tag color={settings?.host === '127.0.0.1' ? 'green' : 'orange'}>
                            当前监听：{settings?.bind || `127.0.0.1:${port}`}
                          </Tag>
                          <StatusDot
                            status={tunnelStatus?.running ? 'ok' : 'idle'}
                            label={tunnelStatus?.running ? '内网穿透运行中' : '内网穿透未启动'}
                          />
                          {tunnelStatus?.public_url && (
                            <code className="font-mono text-12 text-primary">
                              {tunnelStatus.public_url}
                            </code>
                          )}
                        </Space>
                        <Space size={8} wrap>
                          {settings?.host !== '127.0.0.1' && (
                            <Button size="small" loading={savingNetwork} onClick={handleLockLoopback}>
                              一键切回 127.0.0.1
                            </Button>
                          )}
                          {!tunnelStatus?.running && (
                            <Button
                              type="primary"
                              size="small"
                              icon={<PlayCircleOutlined />}
                              loading={startingTunnel}
                              onClick={handleStartTunnel}
                            >
                              启动内网穿透
                            </Button>
                          )}
                          <Button
                            size="small"
                            icon={<SettingOutlined />}
                            onClick={() => navigate('settings', { tab: 'tunnel' })}
                          >
                            打开内网穿透配置
                          </Button>
                        </Space>
                      </div>
                    </Space>
                  </Card>
                )}
              </>
            )}

            {/* Scenario 2: Local + Web AI Tunnel */}
            {scenario === 'local_web' && (
              <Card size="small" title="本机模式 + 内置内网穿透（供 Gemini Web 等网页端 AI 接入）">
                <Space direction="vertical" size={14} style={{ width: '100%' }}>
                  <div className="surface-subtle text-12 text-secondary" style={{ padding: '10px 12px' }}>
                    本机仅监听 <code className="font-mono">127.0.0.1:{port}</code>，通过内置内网穿透生成加密 HTTPS 入口，
                    即可把任意支持 MCP 的网页端 AI（如 Gemini 网页版）连到你本机项目目录。
                  </div>
                  {ipWhitelist.length > 0 && (
                    <Alert
                      type="warning"
                      showIcon
                      message={`检测到全局 IP 白名单（${ipWhitelist.join(', ')}）`}
                      description="经内网穿透接入的云端 AI 来源 IP 为公网 IP，残留的局域网 IP 白名单可能会拦截连接。"
                      action={
                        <Button size="small" loading={savingNetwork} onClick={handleClearWhitelist}>
                          一键清空
                        </Button>
                      }
                    />
                  )}
                  <div
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      gap: 12,
                      flexWrap: 'wrap',
                    }}
                  >
                    <Space size={8} wrap>
                      <Tag color={settings?.host === '127.0.0.1' ? 'green' : 'orange'}>
                        监听：{settings?.bind || `127.0.0.1:${port}`}
                      </Tag>
                      <StatusDot
                        status={tunnelStatus?.running ? 'ok' : 'idle'}
                        label={tunnelStatus?.running ? '内网穿透已连通' : '内网穿透未启动'}
                      />
                      {tunnelStatus?.public_url && (
                        <code className="font-mono text-12 text-primary">
                          {tunnelStatus.public_url}
                        </code>
                      )}
                    </Space>
                    <Space size={8} wrap>
                      {settings?.host !== '127.0.0.1' && (
                        <Button size="small" loading={savingNetwork} onClick={handleLockLoopback}>
                          切回 127.0.0.1
                        </Button>
                      )}
                      {!tunnelStatus?.running && (
                        <Button
                          type="primary"
                          size="small"
                          icon={<PlayCircleOutlined />}
                          loading={startingTunnel}
                          onClick={handleStartTunnel}
                        >
                          一键启动内网穿透
                        </Button>
                      )}
                      <Button
                        size="small"
                        icon={<SettingOutlined />}
                        onClick={() => navigate('settings', { tab: 'tunnel' })}
                      >
                        内网穿透详细配置
                      </Button>
                      <Button size="small" icon={<ReloadOutlined />} onClick={loadEnvState}>
                        刷新状态
                      </Button>
                    </Space>
                  </div>
                </Space>
              </Card>
            )}

            {/* Scenario 3: Local + Magpie Multi-Model Pool */}
            {scenario === 'local_magpie' && (
              <Card size="small" title="联动本机 Magpie 多模型网关">
                <Space direction="vertical" size={14} style={{ width: '100%' }}>
                  <div className="surface-subtle text-12 text-secondary" style={{ padding: '10px 12px' }}>
                    启用后，任何连入 MCP Box 的主 AI 都将自动获得 <code className="font-mono">model_list</code>、
                    <code className="font-mono">model_ask</code> 与 <code className="font-mono">session_list</code> 工具，
                    直接调用本机 Magpie 下的所有模型，并实时统计真实 Token 与缓存命中率。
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
                    <Space size={8} wrap>
                      <StatusDot
                        status={magpieConnected ? 'ok' : magpieCfg?.enabled ? 'ok' : 'idle'}
                        label={
                          magpieConnected
                            ? `Magpie 已连通（${magpieModelCount} 个可用模型）`
                            : magpieCfg?.enabled
                              ? 'Magpie 联动已开启'
                              : 'Magpie 联动未开启'
                        }
                      />
                      <code className="font-mono text-12 text-secondary">
                        {magpieCfg?.base_url || 'http://127.0.0.1:3425'}
                      </code>
                    </Space>
                    <Space size={8} wrap>
                      {!magpieCfg?.enabled && (
                        <Button
                          type="primary"
                          size="small"
                          loading={enablingMagpie}
                          onClick={handleEnableMagpie}
                        >
                          一键启用 Magpie 联动
                        </Button>
                      )}
                      <Button
                        size="small"
                        icon={<ApiOutlined />}
                        loading={magpieTesting}
                        onClick={handleProbeMagpie}
                      >
                        探测本机 Magpie
                      </Button>
                      <Button
                        size="small"
                        icon={<SettingOutlined />}
                        onClick={() => navigate('settings', { tab: 'magpie' })}
                      >
                        Magpie 详细配置
                      </Button>
                    </Space>
                  </div>

                  {magpieError && (
                    <Alert
                      type="warning"
                      showIcon
                      message="暂未探测到本机 Magpie 服务"
                      description={`${magpieError}（请确认 Magpie 已启动，或稍后在「设置 → Magpie 网关」调整地址）`}
                    />
                  )}

                  <div
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      gap: 12,
                      paddingTop: 6,
                      borderTop: '1px solid var(--border-secondary)',
                      flexWrap: 'wrap',
                    }}
                  >
                    <Space size={8}>
                      <Switch
                        size="small"
                        checked={useTunnelForMagpie}
                        onChange={(checked) => setUseTunnelForMagpie(checked)}
                      />
                      <span className="text-12 text-primary">
                        同时开启内网穿透，让网页端 AI（如 Gemini Web）远程指挥本机 Magpie 模型池
                      </span>
                    </Space>
                    {useTunnelForMagpie && (
                      <Space size={8}>
                        <StatusDot
                          status={tunnelStatus?.running ? 'ok' : 'idle'}
                          label={tunnelStatus?.running ? '穿透已连通' : '穿透未启动'}
                        />
                        {!tunnelStatus?.running && (
                          <Button size="small" loading={startingTunnel} onClick={handleStartTunnel}>
                            启动穿透
                          </Button>
                        )}
                      </Space>
                    )}
                  </div>
                </Space>
              </Card>
            )}

            {networkSavedNotice && (
              <Alert type="success" showIcon message={networkSavedNotice} />
            )}

            <Space size={8}>
              <Button onClick={() => setStep(0)}>上一步</Button>
              <Button type="primary" onClick={() => setStep(2)}>
                下一步：选目录与权限
              </Button>
            </Space>
          </Space>
        )}

        {/* STEP 2: Controlled Folder + AI Client + Permission Policy */}
        {step === 2 && (
          <Space direction="vertical" size={16} style={{ width: '100%' }}>
            {/* 2.1 Folder */}
            <div>
              <div className="text-13 fw-600 text-primary" style={{ marginBottom: 8 }}>
                ① 选择本机（被控端）要开放的项目文件夹
              </div>
              {existingFolders.length > 0 && (
                <Row gutter={[10, 10]} style={{ marginBottom: 10 }}>
                  {existingFolders.map((w) => {
                    const active = folderPath === w.path;
                    return (
                      <Col xs={24} sm={12} md={8} key={w.name}>
                        <Card
                          size="small"
                          className="clickable-card"
                          onClick={() => {
                            setFolderPath(w.path);
                            setFolderName(w.name);
                          }}
                          style={{
                            borderColor: active ? 'var(--color-primary)' : undefined,
                            background: active ? 'var(--color-primary-bg)' : undefined,
                          }}
                        >
                          <Space size={6}>
                            <FolderOutlined className="text-accent" />
                            <span className="text-13 fw-600 text-primary">{w.name}</span>
                            <Tag color={w.permission === 'RW' ? 'orange' : 'green'} style={{ margin: 0 }}>
                              {w.permission === 'RW' ? '可修改' : '只读'}
                            </Tag>
                          </Space>
                          <div className="font-mono text-12 text-secondary" style={{ marginTop: 4 }}>
                            {w.path}
                          </div>
                        </Card>
                      </Col>
                    );
                  })}
                </Row>
              )}
              <div style={{ maxWidth: 560 }}>
                <Input
                  value={folderPath}
                  onChange={(e) => {
                    setFolderPath(e.target.value);
                    const base =
                      e.target.value.replace(/[\\/]+$/, '').split(/[\\/]/).filter(Boolean).pop() || '';
                    setFolderName(base);
                  }}
                  placeholder="点击右侧「浏览」选择本机（被控端）目录"
                  addonAfter={
                    <span
                      style={{ cursor: 'pointer', display: 'inline-flex', alignItems: 'center', gap: 4 }}
                      onClick={() => setBrowseControlledOpen(true)}
                    >
                      <FolderOpenOutlined />
                      浏览
                    </span>
                  }
                />
              </div>
            </div>

            {/* 2.2 AI Client */}
            <div>
              <div className="text-13 fw-600 text-primary" style={{ marginBottom: 8 }}>
                ② 选择要接入的 AI 客户端
              </div>
              <Row gutter={[10, 10]}>
                {CLIENT_OPTIONS.map((c) => {
                  const active = clientKind === c.key;
                  return (
                    <Col xs={24} sm={12} md={6} key={c.key}>
                      <Card
                        size="small"
                        className="clickable-card"
                        onClick={() => setClientKind(c.key)}
                        style={{
                          height: '100%',
                          borderColor: active ? 'var(--color-primary)' : undefined,
                          background: active ? 'var(--color-primary-bg)' : undefined,
                        }}
                      >
                        <div className="text-13 fw-600 text-primary">{c.name}</div>
                        <div className="text-11 text-secondary" style={{ marginTop: 4 }}>
                          {c.desc}
                        </div>
                      </Card>
                    </Col>
                  );
                })}
              </Row>
            </div>

            {/* 2.3 Permission Policy */}
            <div>
              <div className="text-13 fw-600 text-primary" style={{ marginBottom: 8 }}>
                ③ 选择允许 AI 执行的操作权限
              </div>
              <Row gutter={[12, 12]}>
                {PERM_CARDS.map((card) => {
                  const active = policyId === card.id;
                  return (
                    <Col xs={24} md={8} key={card.id}>
                      <Card
                        size="small"
                        className="clickable-card"
                        onClick={() => setPolicyId(card.id)}
                        style={{
                          height: '100%',
                          borderColor: active ? 'var(--color-primary)' : undefined,
                          background: active ? 'var(--color-primary-bg)' : undefined,
                        }}
                      >
                        <div className="text-15 fw-600 text-primary" style={{ marginBottom: 8 }}>
                          {card.title}
                        </div>
                        <Space direction="vertical" size={4}>
                          {card.can.map((item) => (
                            <div key={item} className="text-12 text-primary">
                              <CheckCircleOutlined className="text-success" /> {item}
                            </div>
                          ))}
                          {card.cannot.map((item) => (
                            <div key={item} className="text-12 text-secondary">
                              <StopOutlined className="text-tertiary" /> {item}
                            </div>
                          ))}
                        </Space>
                      </Card>
                    </Col>
                  );
                })}
              </Row>
            </div>

            {(policyId === 'medium' || policyId === 'full') && (
              <div className="surface-warn text-12 text-primary">
                选择「{policyId === 'medium' ? '可修改' : '完全控制'}」后，将自动把本机文件夹「{folderName || folderPath || '待选目录'}」设为可修改，并打开左侧「允许 AI 修改」总开关。
              </div>
            )}

            <Space size={8}>
              <Button onClick={() => setStep(1)}>上一步</Button>
              <Button
                type="primary"
                disabled={!folderPath.trim()}
                loading={creating}
                onClick={handleFinishSetup}
              >
                生成连接配置
              </Button>
            </Space>
          </Space>
        )}

        {/* STEP 3: Connect on AI Client */}
        {step === 3 && createdConn && (
          <Space direction="vertical" size={16} style={{ width: '100%' }}>
            <div className="surface-success text-13 text-primary">
              已创建连接「{createdConn.name}」，目标接入地址为{' '}
              <code className="font-mono">{effectiveMcpUrl}</code>。把下方配置填入 AI 端即可开启会话。
            </div>

            {!createdConn.isOAuth && (
              <Segmented
                block
                value={deployMode}
                onChange={(v) => setDeployMode(v as 'remote' | 'local')}
                options={[
                  { label: 'AI 在另一台电脑（下载配置包传过去）', value: 'remote' },
                  { label: 'AI 就在本机运行（直接写入本机 AI 目录）', value: 'local' },
                ]}
              />
            )}

            <CodeBlock
              code={configText}
              language={createdConn.isOAuth ? 'text' : 'json'}
              title={createdConn.isOAuth ? 'Gemini 网页版 OAuth 连接信息' : clientMeta.mcpPath}
              maxHeight={200}
            />

            {!createdConn.isOAuth && (
              <div className="surface-subtle">
                <Space direction="vertical" size={10} style={{ width: '100%' }}>
                  <div className="text-12 text-secondary">
                    {deployMode === 'remote'
                      ? '下载 ZIP 后，在 AI 所在电脑新建或选择一个文件夹解压（或解压到 ~），用 AI 客户端打开该文件夹即可远程控制本机。'
                      : '仅当 AI 客户端和 MCP Box 在同一台电脑时使用，选择本机用于开启 AI 会话的目录（如 ~ 或专门的控机目录）：'}
                  </div>

                  {deployMode === 'local' && (
                    <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
                      <Input
                        value={aiSessionDir}
                        onChange={(e) => setAiSessionDir(e.target.value)}
                        style={{ flex: 1, minWidth: 240 }}
                        placeholder="例如 ~（用户主目录）"
                      />
                      <Button size="small" onClick={() => setAiSessionDir('~')}>
                        用户主目录 (~)
                      </Button>
                      <Button size="small" icon={<FolderOpenOutlined />} onClick={() => setBrowseAiDirOpen(true)}>
                        浏览目录
                      </Button>
                    </div>
                  )}

                  <Space direction="vertical" size={4}>
                    <Checkbox checked={includeMcp} onChange={(e) => setIncludeMcp(e.target.checked)}>
                      <span className="text-12">
                        MCP 接入配置 <code className="font-mono text-secondary">({clientMeta.mcpPath})</code>
                      </span>
                    </Checkbox>
                    <Checkbox checked={includeSkills} onChange={(e) => setIncludeSkills(e.target.checked)}>
                      <span className="text-12">
                        AI 协作规范 Skill <code className="font-mono text-secondary">({clientMeta.skillPath})</code>
                      </span>
                    </Checkbox>
                    {clientMeta.cmdPath && (
                      <Checkbox checked={includeCommand} onChange={(e) => setIncludeCommand(e.target.checked)}>
                        <span className="text-12">
                          /box 快捷斜杠命令 <code className="font-mono text-secondary">({clientMeta.cmdPath})</code>
                        </span>
                      </Checkbox>
                    )}
                  </Space>
                </Space>
              </div>
            )}

            <Space size={8} wrap>
              {!createdConn.isOAuth && deployMode === 'local' ? (
                <Button
                  type="primary"
                  icon={<FolderAddOutlined />}
                  loading={writing}
                  onClick={handleWriteToLocalAI}
                >
                  写入到本机 AI 目录
                </Button>
              ) : (
                <Button
                  type="primary"
                  icon={<DownloadOutlined />}
                  onClick={() => {
                    downloadAgentZip(clientKind, effectiveMcpUrl, createdConn.secret);
                    setStep(4);
                  }}
                >
                  下载配置包 ZIP（给 AI 所在电脑）
                </Button>
              )}
              <Button
                icon={<CopyOutlined />}
                onClick={async () => {
                  await navigator.clipboard?.writeText(configText);
                  message.success('已复制配置');
                  setStep(4);
                }}
              >
                复制并下一步
              </Button>
              <Button type="text" onClick={() => setStep(4)}>
                我已配置好，去验证 →
              </Button>
            </Space>
          </Space>
        )}

        {/* STEP 4: Verify First Call */}
        {step === 4 && createdConn && (
          <div className="surface-subtle" style={{ padding: 24, textAlign: 'center' }}>
            {firstCallDetected ? (
              <Space direction="vertical" size={12}>
                <CheckCircleOutlined className="text-success text-30" />
                <div className="text-16 fw-600 text-primary">已连上「{createdConn.name}」</div>
                <div className="text-13 text-secondary">
                  已收到来自 AI 的第一次调用，现在可以开始使用了。
                </div>
                <Space size={8} wrap>
                  <Button type="primary" onClick={onCompleted}>
                    进入首页
                  </Button>
                  {scenario === 'local_magpie' && (
                    <Button onClick={() => navigate('sessions')}>查看 Magpie 会话统计</Button>
                  )}
                </Space>
              </Space>
            ) : (
              <Space direction="vertical" size={12}>
                <LoadingOutlined className="text-accent text-24" />
                <div className="text-16 fw-600 text-primary">等待 AI 的第一次调用…</div>
                <div className="text-13 text-secondary">
                  在 AI 端连接好刚才的配置后，对 AI 说：
                  <code className="font-mono">
                    {scenario === 'local_magpie'
                      ? '「列出可用模型和我的工作空间」'
                      : '「列出我的工作空间」'}
                  </code>
                </div>
                <Space size={8} wrap>
                  <Button onClick={() => setStep(3)}>返回查看配置</Button>
                  <Button type="primary" onClick={onCompleted}>
                    先进入首页
                  </Button>
                </Space>
              </Space>
            )}
          </div>
        )}
      </Space>

      <DirBrowserModal
        open={browseControlledOpen}
        initialPath={folderPath}
        onCancel={() => setBrowseControlledOpen(false)}
        onConfirm={handleSelectControlledDir}
      />

      <DirBrowserModal
        open={browseAiDirOpen}
        initialPath={aiSessionDir === '~' ? undefined : aiSessionDir}
        onCancel={() => setBrowseAiDirOpen(false)}
        onConfirm={(dir) => {
          setAiSessionDir(dir);
          setBrowseAiDirOpen(false);
        }}
      />
    </Card>
  );
};
