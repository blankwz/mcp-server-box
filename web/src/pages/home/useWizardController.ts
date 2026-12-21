import { useCallback, useEffect, useMemo, useState } from 'react';
import { message } from 'antd';
import { AuditRecord, LanInterface, SystemSettings, WorkspaceItem, apiFetch } from '../../api';
import { useNavigation } from '../../utils/navigation';
import {
  ClientKind,
  buildCommandMarkdown,
  buildMcpConfigJson,
  buildSkillMarkdown,
  downloadAgentZip,
  getClientMeta,
} from '../tokens/exportHelpers';
import { OnboardingScenario, ServerNetworkMode } from './OnboardingFlowDiagram';
import { PERM_CARDS } from './WizardTargetAndDeploySteps';

interface TunnelQuickStatus {
  running: boolean;
  public_url?: string | null;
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

export function useWizardController(existingFolders: WorkspaceItem[], mcpUrl: string) {
  const { navigate, setGlobalWriteMode } = useNavigation();

  const [step, setStep] = useState(0);
  const [scenario, setScenario] = useState<OnboardingScenario>('local_web');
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

  const [folderPath, setFolderPath] = useState(existingFolders[0]?.path || '');
  const [folderName, setFolderName] = useState(existingFolders[0]?.name || '');
  const [browseControlledOpen, setBrowseControlledOpen] = useState(false);
  const [clientKind, setClientKind] = useState<ClientKind>('gemini_web');
  const [policyId, setPolicyId] = useState('low');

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
      // ignore
    }
  }, []);

  useEffect(() => {
    void loadEnvState();
  }, [loadEnvState]);

  const handleSelectScenario = (next: OnboardingScenario) => {
    setScenario(next);
    setNetworkSavedNotice(null);
    if (next === 'local_web') {
      setClientKind('gemini_web');
      setDeployMode('remote');
    } else if (next === 'server_ops') {
      if (clientKind === 'gemini_web') setClientKind('cursor');
      setDeployMode('remote');
    } else {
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
        // ignore
      }
    };
    void poll();
    const timer = window.setInterval(() => {
      if (!document.hidden) void poll();
    }, 3000);
    const onVisibility = () => {
      if (!document.hidden) void poll();
    };
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, [step, createdConn, firstCallDetected]);

  const handleSaveLanNetwork = async () => {
    if (!selectedLanIp) {
      message.warning('请先选择一个本机局域网 IP');
      return;
    }
    setSavingNetwork(true);
    try {
      const res = await apiFetch<{
        bind: string;
        ip_whitelist: string[];
        restart_required: boolean;
      }>('/api/admin/network', {
        method: 'PUT',
        body: JSON.stringify({ host: selectedLanIp, port, ip_whitelist: ipWhitelist }),
      });
      setIpWhitelist(res.ip_whitelist || []);
      setNetworkSavedNotice(
        res.restart_required
          ? `已保存监听地址 ${res.bind}（重启生效）与允许的来源 IP（立即生效）`
          : `监听地址 ${res.bind} 与来源 IP 限制已生效`
      );
      await loadEnvState();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存失败');
    } finally {
      setSavingNetwork(false);
    }
  };

  const handleClearWhitelist = async () => {
    setSavingNetwork(true);
    try {
      await apiFetch('/api/admin/network', {
        method: 'PUT',
        body: JSON.stringify({ host: settings?.host || '127.0.0.1', port, ip_whitelist: [] }),
      });
      setIpWhitelist([]);
      setNetworkSavedNotice('已清空来源 IP 限制，内网穿透接入不再被拦截');
      await loadEnvState();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '清空失败');
    } finally {
      setSavingNetwork(false);
    }
  };

  const handleLockLoopback = async () => {
    setSavingNetwork(true);
    try {
      const res = await apiFetch<{ bind: string; restart_required: boolean }>('/api/admin/network', {
        method: 'PUT',
        body: JSON.stringify({ host: '127.0.0.1', port }),
      });
      setNetworkSavedNotice(
        res.restart_required
          ? `已切换监听地址为 ${res.bind}（重启生效）`
          : `当前已仅监听 ${res.bind}`
      );
      await loadEnvState();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '切换失败');
    } finally {
      setSavingNetwork(false);
    }
  };

  const handleStartTunnel = async () => {
    setStartingTunnel(true);
    try {
      const snap = await apiFetch<TunnelQuickStatus>('/api/admin/tunnel/start', { method: 'POST' });
      setTunnelStatus(snap);
      message.success('内网穿透已启动');
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '启动失败');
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
      } else {
        setMagpieConnected(false);
        setMagpieError(res.error || '连接 Magpie 失败');
      }
    } catch (e: unknown) {
      setMagpieConnected(false);
      setMagpieError(e instanceof Error ? e.message : '连接失败');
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
      await handleProbeMagpie();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '开启失败');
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
        setCreatedConn({ name: connName, isOAuth: false, secret: res.token });
      }
      setStep(3);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '创建连接失败');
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
      message.success(`已写入 ${res.files.length} 个配置文件到 ${aiSessionDir}`);
      setStep(4);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '写入失败');
    } finally {
      setWriting(false);
    }
  };

  const handleDownloadZip = () => {
    if (!createdConn) return;
    downloadAgentZip(clientKind, effectiveMcpUrl, createdConn.secret);
    setStep(4);
  };

  const clientMeta = getClientMeta(clientKind);
  const policyLabel = PERM_CARDS.find((c) => c.id === policyId)?.title || '只看';
  const configText = createdConn
    ? createdConn.isOAuth
      ? `MCP 地址：${effectiveMcpUrl}\nClient ID：${createdConn.clientId}\nClient Secret：${createdConn.secret}`
      : buildMcpConfigJson(clientKind, effectiveMcpUrl, createdConn.secret)
    : '';

  return {
    navigate,
    step,
    setStep,
    scenario,
    handleSelectScenario,
    settings,
    lanInterfaces,
    networkMode,
    setNetworkMode,
    selectedLanIp,
    setSelectedLanIp,
    port,
    ipWhitelist,
    setIpWhitelist,
    savingNetwork,
    networkSavedNotice,
    setNetworkSavedNotice,
    tunnelStatus,
    startingTunnel,
    useTunnelForMagpie,
    setUseTunnelForMagpie,
    magpieCfg,
    magpieTesting,
    magpieConnected,
    magpieModelCount,
    magpieError,
    enablingMagpie,
    folderPath,
    setFolderPath,
    folderName,
    setFolderName,
    browseControlledOpen,
    setBrowseControlledOpen,
    clientKind,
    setClientKind,
    policyId,
    setPolicyId,
    deployMode,
    setDeployMode,
    aiSessionDir,
    setAiSessionDir,
    browseAiDirOpen,
    setBrowseAiDirOpen,
    includeMcp,
    setIncludeMcp,
    includeSkills,
    setIncludeSkills,
    includeCommand,
    setIncludeCommand,
    creating,
    writing,
    createdConn,
    firstCallDetected,
    loadEnvState,
    handleSaveLanNetwork,
    handleClearWhitelist,
    handleLockLoopback,
    handleStartTunnel,
    handleProbeMagpie,
    handleEnableMagpie,
    handleSelectControlledDir,
    effectiveMcpUrl,
    handleFinishSetup,
    handleWriteToLocalAI,
    handleDownloadZip,
    clientMeta,
    policyLabel,
    configText,
  };
}
