import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Button, Input, InputNumber, Popconfirm, Segmented, Select, Switch, Table, message } from 'antd';
import {
  CheckOutlined,
  DeleteOutlined,
  ImportOutlined,
  PlayCircleOutlined,
  ReloadOutlined,
  SafetyCertificateOutlined,
  SaveOutlined,
  SendOutlined,
  StopOutlined,
  SyncOutlined,
  ToolOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../api';
import { useVisibilityPolling } from '../utils/useVisibilityPolling';
import {
  Banner,
  CodeBlock,
  CopyText,
  FilterBar,
  MetricInline,
  MetricRow,
  PageHeader,
  Section,
  StatusChip,
  StatusDot,
  StickySaveBar,
} from '../components/ui';
import styles from './plugins/pluginWorkbench.module.css';

interface ExtTabInfo {
  tab_id: number;
  url: string;
  title: string;
  model: string;
  busy: boolean;
}

interface GeminiWebStatus {
  installed: boolean;
  running: boolean;
  managed_by_sidecar: boolean;
  mode: string;
  backend_mode?: 'sidecar' | 'extension';
  extension_connected?: boolean;
  extension_tabs?: ExtTabInfo[];
  extension_token?: string;
  extension_ws_url?: string;
  base_url: string;
  admin_ui_url: string;
  bridge_base_path: string;
  bin_path: string | null;
  configured_bin_path: string;
  auth_dir: string;
  port: number;
  external_url: string;
  default_model: string;
  default_thinking_level: string;
  context_limit: number | null;
  continue_session: boolean;
  auto_start: boolean;
  cdp_address: string;
  timeout_secs: number;
  pid: number | null;
  reachable: boolean;
  total_models: number;
  available_models: number;
  unavailable_models: number;
  last_error: string | null;
}

interface GeminiWebModel {
  id: string;
  display_name: string;
  thinking_levels: string[];
  input_modalities: string[];
  context_window: number | null;
  max_tokens: number | null;
  available_account_count: number | null;
}

interface GeminiWebCatalog {
  models: GeminiWebModel[];
  unavailable: string[];
  excluded_by_limit: string[];
}

interface BridgeAccountItem {
  account_id: string;
  email?: string;
  tier?: string;
  state: string;
  enabled?: boolean;
  models?: string[];
  error?: string;
  usage?: Record<string, unknown> | null;
}

interface BridgeGemItem {
  id: string;
  display_name: string;
  gem_id?: string;
  kind: 'gem' | 'deep_research';
  predefined?: boolean;
  account_id: string;
}

interface BridgeAccountsResponse {
  version?: string;
  total: number;
  available: number;
  accounts: BridgeAccountItem[];
}

const THINKING_OPTIONS = [
  { value: '', label: '默认（跟随模型）' },
  { value: 'off', label: 'off' },
  { value: 'minimal', label: 'minimal' },
  { value: 'low', label: 'low' },
  { value: 'medium', label: 'medium' },
  { value: 'high', label: 'high' },
  { value: 'max', label: 'max' },
];

const QUICK_PROMPTS = [
  '用一句话验证当前模型连通性与身份',
  '列出 3 个提升 Rust 异步性能的关键技巧',
  '返回一段合法 JSON：{"status":"ok","engine":"gemini-web"}',
];

export function GeminiWebPage() {
  const [status, setStatus] = useState<GeminiWebStatus | null>(null);
  const [catalog, setCatalog] = useState<GeminiWebCatalog | null>(null);
  const [accounts, setAccounts] = useState<BridgeAccountItem[]>([]);
  const [gems, setGems] = useState<BridgeGemItem[]>([]);
  const [testAccountId, setTestAccountId] = useState('');
  const [testNewChat, setTestNewChat] = useState(false);
  const [cookieInput, setCookieInput] = useState('');
  const [accountBusy, setAccountBusy] = useState(false);
  const [loading, setLoading] = useState(false);
  const [installing, setInstalling] = useState(false);
  const [saving, setSaving] = useState(false);
  const [actionBusy, setActionBusy] = useState(false);
  const [chatBusy, setChatBusy] = useState(false);

  const [portInput, setPortInput] = useState<number>(18007);
  const [externalUrlInput, setExternalUrlInput] = useState('');
  const [binPathInput, setBinPathInput] = useState('');
  const [defaultModelInput, setDefaultModelInput] = useState('');
  const [defaultThinkingInput, setDefaultThinkingInput] = useState('');
  const [contextLimitInput, setContextLimitInput] = useState<number | null>(null);
  const [continueSessionInput, setContinueSessionInput] = useState(true);
  const [autoStartInput, setAutoStartInput] = useState(false);
  const [cdpAddressInput, setCdpAddressInput] = useState('127.0.0.1:9222');
  const [timeoutInput, setTimeoutInput] = useState<number>(180);

  const [modelSearch, setModelSearch] = useState('');
  const [modelFilter, setModelFilter] = useState<'all' | 'thinking' | 'multimodal'>('all');

  const [testModel, setTestModel] = useState('');
  const [testThinking, setTestThinking] = useState('');
  const [testPrompt, setTestPrompt] = useState('');
  const [testReply, setTestReply] = useState<string>('');
  const [testLatencyMs, setTestLatencyMs] = useState<number | null>(null);
  const playgroundRef = useRef<HTMLDivElement | null>(null);

  const syncFromStatus = useCallback((data: GeminiWebStatus) => {
    setPortInput(data.port || 18007);
    setExternalUrlInput(data.external_url || '');
    setBinPathInput(data.configured_bin_path || '');
    setDefaultModelInput(data.default_model || '');
    setDefaultThinkingInput(data.default_thinking_level || '');
    setContextLimitInput(data.context_limit ?? null);
    setContinueSessionInput(data.continue_session);
    setAutoStartInput(data.auto_start);
    setCdpAddressInput(data.cdp_address || '127.0.0.1:9222');
    setTimeoutInput(data.timeout_secs || 180);
  }, []);

  const isDirty = useMemo(() => {
    if (!status) return false;
    return (
      portInput !== (status.port || 18007) ||
      externalUrlInput.trim() !== (status.external_url || '') ||
      binPathInput.trim() !== (status.configured_bin_path || '') ||
      defaultModelInput.trim() !== (status.default_model || '') ||
      defaultThinkingInput.trim() !== (status.default_thinking_level || '') ||
      (contextLimitInput ?? null) !== (status.context_limit ?? null) ||
      continueSessionInput !== status.continue_session ||
      autoStartInput !== status.auto_start ||
      cdpAddressInput.trim() !== (status.cdp_address || '127.0.0.1:9222') ||
      timeoutInput !== (status.timeout_secs || 180)
    );
  }, [
    status,
    portInput,
    externalUrlInput,
    binPathInput,
    defaultModelInput,
    defaultThinkingInput,
    contextLimitInput,
    continueSessionInput,
    autoStartInput,
    cdpAddressInput,
    timeoutInput,
  ]);

  const load = useCallback(async (silent = false) => {
    if (!silent) setLoading(true);
    try {
      const data = await apiFetch<GeminiWebStatus>('/api/admin/gemini-web/status');
      setStatus(data);
      if (!silent) {
        syncFromStatus(data);
      }

      if (data.reachable || data.running) {
        const isExt = data.backend_mode === 'extension';
        const [cat, accRes, gemRes] = await Promise.all([
          data.reachable
            ? apiFetch<GeminiWebCatalog>('/api/admin/gemini-web/models').catch(() => null)
            : Promise.resolve(null),
          !isExt
            ? apiFetch<BridgeAccountsResponse>('/api/admin/gemini-web/accounts').catch(() => null)
            : Promise.resolve(null),
          !isExt
            ? apiFetch<{ items?: BridgeGemItem[] }>('/api/admin/gemini-web/gems').catch(() => null)
            : Promise.resolve(null),
        ]);
        setCatalog(cat);
        setAccounts(accRes?.accounts || []);
        setGems(gemRes?.items || []);
      } else {
        setCatalog(null);
        setAccounts([]);
        setGems([]);
      }
    } catch (e: unknown) {
      if (!silent) {
        message.error(e instanceof Error ? e.message : '加载 Gemini Web 桥接状态失败');
      }
    } finally {
      if (!silent) setLoading(false);
    }
  }, [syncFromStatus]);

  useEffect(() => {
    void load();
  }, [load]);

  useVisibilityPolling(() => load(true), 20_000, !isDirty);

  const handleInstall = async () => {
    setInstalling(true);
    try {
      const res = await apiFetch<{ ok: boolean; tag_name: string; asset_name: string }>(
        '/api/admin/gemini-web/install',
        { method: 'POST' }
      );
      message.success(`本地桥接引擎编译完成：${res.asset_name}（${res.tag_name}）`);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '编译本地桥接引擎失败');
    } finally {
      setInstalling(false);
    }
  };

  const handleImportChrome = async () => {
    setAccountBusy(true);
    try {
      const res = await apiFetch<{ ok: boolean; imported?: string[]; errors?: string[] }>(
        '/api/admin/gemini-web/accounts/import/chrome',
        { method: 'POST', body: JSON.stringify({}) }
      );
      if (res.imported && res.imported.length > 0) {
        message.success(`已从本机 Chrome 导入 ${res.imported.length} 个账号`);
      } else {
        message.warning(res.errors?.join('；') || '未发现可导入的 Chrome 账号');
      }
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '从 Chrome 导入账号失败');
    } finally {
      setAccountBusy(false);
    }
  };

  const handleImportCdp = async () => {
    setAccountBusy(true);
    try {
      const res = await apiFetch<{ ok: boolean; imported?: string[]; errors?: string[] }>(
        '/api/admin/gemini-web/accounts/import/cdp',
        { method: 'POST', body: JSON.stringify({ address: cdpAddressInput.trim() || '127.0.0.1:9222' }) }
      );
      if (res.imported && res.imported.length > 0) {
        message.success(`已从 CDP 导入 ${res.imported.length} 个账号`);
      } else {
        message.warning(res.errors?.join('；') || 'CDP 导入未发现账号');
      }
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '从 CDP 导入账号失败');
    } finally {
      setAccountBusy(false);
    }
  };

  const handleImportCookie = async () => {
    const raw = cookieInput.trim();
    if (!raw) {
      message.warning('请先粘贴 Google Cookie 或 cURL 命令');
      return;
    }
    setAccountBusy(true);
    try {
      const res = await apiFetch<{ ok: boolean; id?: string }>(
        '/api/admin/gemini-web/accounts/import/cookie',
        { method: 'POST', body: JSON.stringify({ cookies: raw }) }
      );
      message.success(`已导入账号：${res.id || '成功'}`);
      setCookieInput('');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '导入 Cookie 失败');
    } finally {
      setAccountBusy(false);
    }
  };

  const handleVerifyAccount = async (id: string) => {
    setAccountBusy(true);
    try {
      await apiFetch(`/api/admin/gemini-web/accounts/${encodeURIComponent(id)}/verify`, {
        method: 'POST',
      });
      message.success(`已触发账号 ${id} 重新核验`);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '重新核验账号失败');
    } finally {
      setAccountBusy(false);
    }
  };

  const handleFetchAccountUsage = async (id: string) => {
    setAccountBusy(true);
    try {
      const res = await apiFetch<{ ok?: boolean; usage?: Record<string, unknown> | null; note?: string }>(
        `/api/admin/gemini-web/accounts/${encodeURIComponent(id)}/usage`,
        { method: 'POST' }
      );
      if (res.usage) {
        message.success(`已刷新账号 ${id} 官网额度`);
      } else {
        message.info(res.note || `账号 ${id} 暂无可展示的额度数据`);
      }
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '查询账号额度失败');
    } finally {
      setAccountBusy(false);
    }
  };

  const handleToggleAccount = async (id: string, enabled: boolean) => {
    setAccountBusy(true);
    try {
      await apiFetch(`/api/admin/gemini-web/accounts/${encodeURIComponent(id)}/toggle`, {
        method: 'POST',
        body: JSON.stringify({ enabled }),
      });
      message.success(enabled ? `已启用账号 ${id}` : `已停用账号 ${id}`);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '切换账号启停状态失败');
    } finally {
      setAccountBusy(false);
    }
  };

  const handleExtTabAction = async (tabId: number, action: 'stop' | 'new-chat') => {
    setActionBusy(true);
    try {
      await apiFetch(`/api/admin/gemini-web/extension/tabs/${tabId}/${action}`, {
        method: 'POST',
      });
      message.success(action === 'stop' ? `已中止标签页 #${tabId} 生成` : `已让标签页 #${tabId} 新开对话`);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '执行标签页控制失败');
    } finally {
      setActionBusy(false);
    }
  };

  const handleDeleteAccount = async (id: string) => {
    setAccountBusy(true);
    try {
      await apiFetch(`/api/admin/gemini-web/accounts/${encodeURIComponent(id)}`, {
        method: 'DELETE',
      });
      message.success(`已删除账号 ${id}`);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '删除账号失败');
    } finally {
      setAccountBusy(false);
    }
  };

  const handleSwitchBackendMode = async (nextMode: 'sidecar' | 'extension') => {
    setActionBusy(true);
    try {
      await apiFetch('/api/admin/gemini-web/config', {
        method: 'PUT',
        body: JSON.stringify({ backend_mode: nextMode }),
      });
      message.success(
        nextMode === 'extension'
          ? '已切换为 Chrome 插件直控模式'
          : '已切换为内置 Go 边车模式'
      );
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '切换运行模式失败');
    } finally {
      setActionBusy(false);
    }
  };

  const handleRotateExtensionToken = async () => {
    setActionBusy(true);
    try {
      await apiFetch('/api/admin/gemini-web/extension/rotate-token', { method: 'POST' });
      message.success('已重新生成 Chrome 扩展配对 Token，请在浏览器扩展弹窗中更新');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '重置配对 Token 失败');
    } finally {
      setActionBusy(false);
    }
  };

  const handleStart = async () => {
    setActionBusy(true);
    try {
      const res = await apiFetch<{ ok: boolean; pid: number }>('/api/admin/gemini-web/start', {
        method: 'POST',
      });
      message.success(`gemini-web-bridge 边车已启动（PID ${res.pid}）`);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '启动边车失败');
    } finally {
      setActionBusy(false);
    }
  };

  const handleStop = async () => {
    setActionBusy(true);
    try {
      await apiFetch('/api/admin/gemini-web/stop', { method: 'POST' });
      message.success('已停止 gemini-web-bridge 边车');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '停止边车失败');
    } finally {
      setActionBusy(false);
    }
  };

  const handleKeepalive = async (force: boolean) => {
    setActionBusy(true);
    try {
      const res = await apiFetch<{
        ok: boolean;
        action: string;
        usable_models_before: number;
        usable_models_after: number;
        stderr: string;
      }>('/api/admin/gemini-web/keepalive', {
        method: 'POST',
        body: JSON.stringify({ force }),
      });
      if (res.action === 'healthy') {
        message.info(`当前已有 ${res.usable_models_after} 个可用模型，无需刷新`);
      } else if (res.ok) {
        message.success(
          `CDP 会话刷新完成（可用模型：${res.usable_models_before} -> ${res.usable_models_after}）`
        );
      } else {
        message.warning(`CDP 刷新返回异常：${res.stderr || '请确认本机 Chrome 已开启远程调试端口'}`);
      }
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : 'CDP 保活刷新失败');
    } finally {
      setActionBusy(false);
    }
  };

  const handleDoctor = async () => {
    setActionBusy(true);
    try {
      const res = await apiFetch<{
        ok: boolean;
        drift_detected?: boolean;
        live_models?: number;
        unavailable_models?: number;
        error?: string;
      }>('/api/admin/gemini-web/doctor');
      if (res.ok) {
        message.success(
          `目录核验通过：在线 ${res.live_models ?? 0} 个可用模型，${res.unavailable_models ?? 0} 个无账号模型${
            res.drift_detected ? '（检测到目录变更，已刷新缓存）' : ''
          }`
        );
      } else {
        message.error(`目录核验失败：${res.error || '未知错误'}`);
      }
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : 'Doctor 核验失败');
    } finally {
      setActionBusy(false);
    }
  };

  const handleSaveConfig = async () => {
    setSaving(true);
    try {
      await apiFetch('/api/admin/gemini-web/config', {
        method: 'PUT',
        body: JSON.stringify({
          port: portInput,
          external_url: externalUrlInput.trim(),
          bin_path: binPathInput.trim(),
          default_model: defaultModelInput.trim(),
          default_thinking_level: defaultThinkingInput.trim(),
          context_limit: contextLimitInput ?? undefined,
          clear_context_limit: contextLimitInput == null,
          continue_session: continueSessionInput,
          auto_start: autoStartInput,
          cdp_address: cdpAddressInput.trim(),
          timeout_secs: timeoutInput,
        }),
      });
      message.success('Gemini Web 插件配置已保存');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存配置失败');
    } finally {
      setSaving(false);
    }
  };

  const handleQuickChat = async (overridePrompt?: string) => {
    const promptToSend = (overridePrompt ?? testPrompt).trim();
    if (!promptToSend) {
      message.warning('请输入测试提示词');
      return;
    }
    setChatBusy(true);
    setTestReply('');
    setTestLatencyMs(null);
    const t0 = performance.now();
    try {
      const res = await apiFetch<{
        model: string;
        finish_reason: string;
        content: string;
        reasoning_content?: string | null;
      }>('/api/admin/gemini-web/chat', {
        method: 'POST',
        body: JSON.stringify({
          prompt: promptToSend,
          model: testModel.trim() || undefined,
          reasoning_effort: testThinking.trim() || undefined,
          account_id: !isExtMode && testAccountId.trim() ? testAccountId.trim() : undefined,
          new_chat: isExtMode ? testNewChat : undefined,
        }),
      });
      setTestLatencyMs(Math.max(1, Math.round(performance.now() - t0)));
      const out = res.reasoning_content
        ? `[Thinking]\n${res.reasoning_content}\n\n[Reply · ${res.model} · ${res.finish_reason}]\n${res.content}`
        : `[${res.model} · ${res.finish_reason}]\n${res.content}`;
      setTestReply(out);
    } catch (e: unknown) {
      setTestLatencyMs(Math.max(1, Math.round(performance.now() - t0)));
      message.error(e instanceof Error ? e.message : '直控测试调用失败');
    } finally {
      setChatBusy(false);
    }
  };

  const filteredModels = useMemo(() => {
    const list = catalog?.models || [];
    const q = modelSearch.trim().toLowerCase();
    return list.filter((m) => {
      if (modelFilter === 'thinking' && (!m.thinking_levels || m.thinking_levels.length === 0)) {
        return false;
      }
      if (
        modelFilter === 'multimodal' &&
        (!m.input_modalities || m.input_modalities.length <= 1)
      ) {
        return false;
      }
      if (!q) return true;
      return (
        m.id.toLowerCase().includes(q) || (m.display_name || '').toLowerCase().includes(q)
      );
    });
  }, [catalog?.models, modelSearch, modelFilter]);

  const bridgePath = status?.bridge_base_path || '/v1/gemini-web';
  const backendMode: 'sidecar' | 'extension' =
    status?.backend_mode === 'extension' ? 'extension' : 'sidecar';
  const isExtMode = backendMode === 'extension';
  const extTabs = status?.extension_tabs || [];
  const bridgeAlive = Boolean(status?.reachable || status?.running);

  return (
    <div className="mb-stack-16">
      <PageHeader
        title="Gemini Web 逆向桥接"
        description="支持「内置 Go 边车（纯协议逆向）」与「Chrome 插件直控（零风控真浏览器）」双模式自由切换，统一暴露 MCP 工具与 /v1/gemini-web OpenAI 端点。"
        actions={
          <>
            <Segmented
              size="small"
              disabled={actionBusy}
              value={backendMode}
              options={[
                { label: 'Go 边车模式', value: 'sidecar' },
                { label: 'Chrome 插件模式', value: 'extension' },
              ]}
              onChange={(val) => void handleSwitchBackendMode(val as 'sidecar' | 'extension')}
            />
            <Button
              size="small"
              icon={<SafetyCertificateOutlined />}
              loading={actionBusy}
              onClick={() => void handleDoctor()}
            >
              目录核验
            </Button>
            <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={() => void load()}>
              刷新
            </Button>
            {!isExtMode && (
              <Button
                size="small"
                type="primary"
                icon={<ToolOutlined />}
                loading={installing}
                onClick={() => void handleInstall()}
              >
                {status?.installed ? '重新编译引擎' : '编译本地引擎'}
              </Button>
            )}
          </>
        }
      />

      <Banner tone="warning">
        非官方网页协议提示：Cookie 仅保存在本机认证目录，不写入 mcp-server-box 配置文件；请仅在受信任的单用户设备上使用。
      </Banner>

      <div className={styles.telemetryStrip}>
        <div className={styles.telemetryLeft}>
          <div className={styles.statusHero}>
            <StatusDot
              status={status?.reachable ? 'ok' : status?.running ? 'warn' : 'idle'}
            />
            <span>
              {isExtMode
                ? status?.reachable
                  ? `Chrome 插件在线（${extTabs.length} 个标签页）`
                  : status?.extension_connected
                    ? '插件已连接（等待打开 gemini.google.com）'
                    : 'Chrome 插件未连接'
                : status?.reachable
                  ? status.mode === 'external'
                    ? '外部实例在线'
                    : `边车在线 (PID ${status.pid ?? '-'})`
                  : status?.running
                    ? '边车启动中'
                    : '未运行'}
            </span>
          </div>
          <MetricRow>
            <MetricInline
              label="可用模型"
              value={`${status?.available_models ?? 0}/${status?.total_models ?? 0}`}
            />
            <MetricInline
              label={isExtMode ? '已连标签页' : '已导账号'}
              value={String(isExtMode ? extTabs.length : accounts.length)}
            />
            <MetricInline
              label="运行模式"
              value={
                isExtMode
                  ? 'Chrome 插件直控'
                  : status?.mode === 'external'
                    ? '外部环回'
                    : '内置 Go 边车'
              }
            />
          </MetricRow>
        </div>
        <div className={styles.telemetryRight}>
          <CopyText text={bridgePath} mono />
          {!isExtMode && status?.mode !== 'external' &&
            (status?.managed_by_sidecar ? (
              <Popconfirm
                title="确认停止 gemini-web-bridge 边车进程？"
                onConfirm={() => void handleStop()}
                okText="确认停止"
                cancelText="取消"
                okButtonProps={{ danger: true }}
              >
                <Button size="small" danger icon={<StopOutlined />} loading={actionBusy}>
                  停止
                </Button>
              </Popconfirm>
            ) : (
              <Button
                size="small"
                icon={<PlayCircleOutlined />}
                loading={actionBusy}
                disabled={!status?.installed}
                onClick={() => void handleStart()}
              >
                启动边车
              </Button>
            ))}
          {!isExtMode && (
            <>
              <Button
                size="small"
                icon={<SyncOutlined />}
                loading={actionBusy}
                disabled={!status?.installed}
                onClick={() => void handleKeepalive(false)}
              >
                CDP 保活
              </Button>
              <Popconfirm
                title="强制通过本机 Chrome CDP 刷新会话 Cookie？"
                description="仅当账号掉线或可用模型数为 0 时建议强制刷新。"
                okText="强制刷新"
                cancelText="取消"
                onConfirm={() => void handleKeepalive(true)}
              >
                <Button
                  size="small"
                  loading={actionBusy}
                  disabled={!status?.installed}
                >
                  强制刷新
                </Button>
              </Popconfirm>
            </>
          )}
        </div>
      </div>

      {status?.last_error && !status.reachable && (
        <Banner tone="danger">状态说明：{status.last_error}</Banner>
      )}

      {isExtMode ? (
        <Section
          title="Chrome 插件直控（零风控真浏览器）"
          description="复用你平时登录的 Chrome 标签页直接对话，免抓 Cookie、免 TLS 伪装、天然兼容网页端所有新模型与 Gem。"
          actions={
            <Popconfirm
              title="确认重新生成 Chrome 扩展配对 Token？"
              description="重置后需在 Chrome 扩展弹窗里重新粘贴新 Token。"
              okText="确认重置"
              cancelText="取消"
              onConfirm={() => void handleRotateExtensionToken()}
            >
              <Button size="small" loading={actionBusy}>
                重置配对 Token
              </Button>
            </Popconfirm>
          }
        >
          <div className={styles.surfaceCard}>
            <div className={styles.formGrid2}>
              <div className={styles.formField}>
                <span className={styles.fieldLabel}>1. 本机 WebSocket 地址（填入插件）</span>
                <CopyText text={status?.extension_ws_url || 'ws://127.0.0.1:18787/ws/gemini-web-ext'} mono />
              </div>
              <div className={styles.formField}>
                <span className={styles.fieldLabel}>2. 插件配对 Token（仅限本机环回）</span>
                <CopyText text={status?.extension_token || ''} mono />
              </div>
            </div>

            <div className={styles.formField}>
              <span className={styles.fieldLabel}>3. 扩展加载步骤</span>
              <CodeBlock
                code={
                  '1. Chrome 打开 chrome://extensions/ 并开启右上角「开发者模式」\n' +
                  '2. 点击「加载已解压的扩展程序」，选择仓库内 extensions/gemini-web-bridge 目录\n' +
                  '3. 点开扩展弹窗粘贴上方 WebSocket 地址与配对 Token，再打开 https://gemini.google.com 登录即可'
                }
              />
            </div>

            <Table<ExtTabInfo>
              size="small"
              rowKey="tab_id"
              pagination={false}
              dataSource={extTabs}
              locale={{ emptyText: status?.extension_connected ? '扩展已连接，请打开 https://gemini.google.com 标签页' : '等待 Chrome 扩展连接...' }}
              columns={[
                { title: 'Tab ID', dataIndex: 'tab_id', key: 'tab_id', width: 90 },
                { title: '标签页标题', dataIndex: 'title', key: 'title' },
                { title: '当前网页模型', dataIndex: 'model', key: 'model' },
                {
                  title: '状态',
                  dataIndex: 'busy',
                  key: 'busy',
                  render: (busy: boolean) => (
                    <StatusChip tone={busy ? 'warning' : 'success'}>{busy ? '生成中' : '空闲'}</StatusChip>
                  ),
                },
                {
                  title: '反控操作',
                  key: 'actions',
                  render: (_, row) => (
                    <>
                      <Button
                        size="small"
                        type="link"
                        disabled={actionBusy}
                        onClick={() => void handleExtTabAction(row.tab_id, 'new-chat')}
                      >
                        新开对话
                      </Button>
                      <Button
                        size="small"
                        type="link"
                        danger
                        disabled={actionBusy || !row.busy}
                        onClick={() => void handleExtTabAction(row.tab_id, 'stop')}
                      >
                        中止生成
                      </Button>
                      <Button
                        size="small"
                        type="link"
                        onClick={() => {
                          setTestModel(`gemini-ext-tab-${row.tab_id}`);
                          playgroundRef.current?.scrollIntoView({ behavior: 'smooth' });
                        }}
                      >
                        定向测试
                      </Button>
                    </>
                  ),
                },
              ]}
            />
          </div>
        </Section>
      ) : (
        <Section
        title="账号管理（内置直管）"
        description="直接在 mcp-server-box 内管理 Google 会话 Cookie，无需打开第三方管理页。"
        actions={
          <>
            <Button
              size="small"
              icon={<ImportOutlined />}
              loading={accountBusy}
              disabled={!bridgeAlive}
              onClick={() => void handleImportChrome()}
            >
              从本机 Chrome 导入
            </Button>
            <Button
              size="small"
              icon={<SyncOutlined />}
              loading={accountBusy}
              disabled={!bridgeAlive}
              onClick={() => void handleImportCdp()}
            >
              从 CDP 导入
            </Button>
          </>
        }
      >
        <div className={styles.surfaceCard}>
          <div className={styles.formGrid2}>
            <div className={styles.formField}>
              <span className={styles.fieldLabel}>粘贴 Cookie / cURL 快速导入</span>
              <Input.TextArea
                rows={2}
                value={cookieInput}
                onChange={(e) => setCookieInput(e.target.value)}
                placeholder="支持 __Secure-1PSID=...; __Secure-1PSIDTS=... 或浏览器 Copy as cURL"
                disabled={!bridgeAlive}
              />
            </div>
            <div className={styles.formField}>
              <span className={styles.fieldLabel}>操作</span>
              <Button
                type="primary"
                size="small"
                icon={<ImportOutlined />}
                loading={accountBusy}
                disabled={!bridgeAlive || !cookieInput.trim()}
                onClick={() => void handleImportCookie()}
              >
                导入 Cookie
              </Button>
            </div>
          </div>

          <Table<BridgeAccountItem>
            size="small"
            rowKey="account_id"
            pagination={false}
            dataSource={accounts}
            locale={{ emptyText: bridgeAlive ? '暂无已导入账号，请点击上方按钮导入' : '请先启动本地桥接引擎' }}
            columns={[
              { title: '账号 ID', dataIndex: 'account_id', key: 'account_id' },
              { title: '邮箱', dataIndex: 'email', key: 'email', render: (v?: string) => v || '-' },
              { title: '套餐', dataIndex: 'tier', key: 'tier', render: (v?: string) => v || '-' },
              {
                title: '额度',
                dataIndex: 'usage',
                key: 'usage',
                render: (u?: Record<string, unknown> | null) => {
                  if (!u) return '-';
                  const pct = typeof u.remaining_percent === 'number' ? `${u.remaining_percent}%` : null;
                  const rem = u.remaining != null ? String(u.remaining) : null;
                  const lim = u.limit != null ? String(u.limit) : null;
                  if (rem && lim) return `${rem}/${lim}`;
                  if (pct) return `剩余 ${pct}`;
                  return '已获取';
                },
              },
              {
                title: '状态',
                dataIndex: 'state',
                key: 'state',
                render: (v: string, row: BridgeAccountItem) => (
                  <>
                    <StatusChip tone={v === 'ready' || v === 'available' ? 'success' : 'warning'}>{v}</StatusChip>
                    {row.error ? ` ${row.error}` : ''}
                  </>
                ),
              },
              {
                title: '启用',
                key: 'enabled',
                width: 72,
                render: (_, row) => (
                  <Switch
                    size="small"
                    checked={row.state !== 'disabled' && row.enabled !== false}
                    disabled={accountBusy}
                    onChange={(checked) => void handleToggleAccount(row.account_id, checked)}
                  />
                ),
              },
              {
                title: '操作',
                key: 'actions',
                render: (_, row) => (
                  <>
                    <Button
                      size="small"
                      type="link"
                      disabled={accountBusy}
                      onClick={() => void handleFetchAccountUsage(row.account_id)}
                    >
                      查额度
                    </Button>
                    <Button
                      size="small"
                      type="link"
                      disabled={accountBusy}
                      onClick={() => void handleVerifyAccount(row.account_id)}
                    >
                      核验
                    </Button>
                    <Button
                      size="small"
                      type="link"
                      onClick={() => {
                        setTestAccountId(row.account_id);
                        playgroundRef.current?.scrollIntoView({ behavior: 'smooth' });
                      }}
                    >
                      定向测
                    </Button>
                    <Popconfirm
                      title={`确认移除账号 ${row.account_id}？`}
                      okText="确认删除"
                      cancelText="取消"
                      okButtonProps={{ danger: true }}
                      onConfirm={() => void handleDeleteAccount(row.account_id)}
                    >
                      <Button size="small" type="link" danger icon={<DeleteOutlined />} disabled={accountBusy}>
                        删除
                      </Button>
                    </Popconfirm>
                  </>
                ),
              },
            ]}
          />

          {gems.length > 0 && (
            <div className={styles.formField}>
              <span className={styles.fieldLabel}>Gem 与 Deep Research 快捷反控（点击直接选中测试）</span>
              <div className={styles.chipWrap}>
                {gems.map((g) => (
                  <Button
                    key={g.id}
                    size="small"
                    type={testModel === g.id ? 'primary' : 'default'}
                    onClick={() => {
                      setTestModel(g.id);
                      setTestAccountId(g.account_id);
                      playgroundRef.current?.scrollIntoView({ behavior: 'smooth' });
                    }}
                  >
                    {g.kind === 'deep_research' ? 'Deep Research' : 'Gem'} · {g.display_name}
                  </Button>
                ))}
              </div>
            </div>
          )}
        </div>
      </Section>
      )}

      <Section
        title="桥接与边车配置"
        description="支持按 Ctrl/Cmd+S 快速保存并应用。"
        actions={
          <Button
            size="small"
            type="primary"
            icon={<SaveOutlined />}
            disabled={!isDirty}
            loading={saving}
            onClick={() => void handleSaveConfig()}
          >
            保存配置
          </Button>
        }
      >
        <div className={styles.surfaceCard}>
          <div className={styles.formGrid3}>
            <div className={styles.formField}>
              <span className={styles.fieldLabel}>边车监听端口 (127.0.0.1)</span>
              <InputNumber
                className={styles.fullWidth}
                min={1024}
                max={65535}
                value={portInput}
                onChange={(v) => setPortInput(Number(v) || 18007)}
              />
            </div>
            <div className={styles.formField}>
              <span className={styles.fieldLabel}>默认模型 ID</span>
              <Input
                value={defaultModelInput}
                onChange={(e) => setDefaultModelInput(e.target.value)}
                placeholder="gemini-auto"
              />
            </div>
            <div className={styles.formField}>
              <span className={styles.fieldLabel}>默认思考强度</span>
              <Select
                className={styles.fullWidth}
                value={defaultThinkingInput}
                options={THINKING_OPTIONS}
                onChange={setDefaultThinkingInput}
              />
            </div>
          </div>

          <div className={styles.formGrid2}>
            <div className={styles.formField}>
              <span className={styles.fieldLabel}>外部环回地址（留空使用内置边车）</span>
              <Input
                value={externalUrlInput}
                onChange={(e) => setExternalUrlInput(e.target.value)}
                placeholder="例如 http://127.0.0.1:8007/v1"
              />
            </div>
            <div className={styles.formField}>
              <span className={styles.fieldLabel}>自定义二进制路径（留空自动探测）</span>
              <Input
                value={binPathInput}
                onChange={(e) => setBinPathInput(e.target.value)}
                placeholder="自动探测 <config_dir>/bin/gemini-web-bridge"
              />
            </div>
          </div>

          <div className={styles.formGrid3}>
            <div className={styles.formField}>
              <span className={styles.fieldLabel}>上下文窗口上限（留空不限流）</span>
              <InputNumber
                className={styles.fullWidth}
                min={8192}
                max={2000000}
                value={contextLimitInput}
                onChange={(v) => setContextLimitInput(v == null ? null : Number(v))}
                placeholder="例如 131072"
              />
            </div>
            <div className={styles.formField}>
              <span className={styles.fieldLabel}>CDP 保活地址</span>
              <Input
                value={cdpAddressInput}
                onChange={(e) => setCdpAddressInput(e.target.value)}
                placeholder="127.0.0.1:9222"
              />
            </div>
            <div className={styles.formField}>
              <span className={styles.fieldLabel}>请求超时 (15-600 秒)</span>
              <InputNumber
                className={styles.fullWidth}
                min={15}
                max={600}
                value={timeoutInput}
                onChange={(v) => setTimeoutInput(Number(v) || 180)}
              />
            </div>
          </div>

          <div className={styles.toggleGrid}>
            <div className={styles.toggleCard}>
              <div className={styles.toggleCardText}>
                <span className={styles.toggleCardTitle}>增量会话续传 (GEMINI_CONTINUE_SESSION)</span>
                <span className={styles.toggleCardDesc}>多轮对话复用网页端上下文，降低重复发送开销</span>
              </div>
              <Switch size="small" checked={continueSessionInput} onChange={setContinueSessionInput} />
            </div>
            <div className={styles.toggleCard}>
              <div className={styles.toggleCardText}>
                <span className={styles.toggleCardTitle}>随 mcp-server-box 自动启动边车</span>
                <span className={styles.toggleCardDesc}>主服务启动后自动拉起本地 gemini-web-bridge</span>
              </div>
              <Switch size="small" checked={autoStartInput} onChange={setAutoStartInput} />
            </div>
          </div>
        </div>
      </Section>

      {catalog && catalog.models.length > 0 && (
        <Section
          title={`实时可用模型目录 (${catalog.models.length})`}
          description="点击「设为默认」快速填入上方配置，点击「去测试」直接载入下方演练场。"
        >
          <div className="mb-stack-12">
            <FilterBar
              searchValue={modelSearch}
              searchPlaceholder="筛选模型 ID 或名称…"
              onSearchChange={setModelSearch}
              chips={[
                { key: 'all', label: '全部', count: catalog.models.length },
                {
                  key: 'thinking',
                  label: '支持思考',
                  count: catalog.models.filter((m) => m.thinking_levels?.length > 0).length,
                },
                {
                  key: 'multimodal',
                  label: '多模态',
                  count: catalog.models.filter((m) => (m.input_modalities?.length ?? 0) > 1).length,
                },
              ]}
              activeChip={modelFilter}
              onChipChange={(k) => setModelFilter(k as 'all' | 'thinking' | 'multimodal')}
              hasActiveFilter={modelFilter !== 'all' || Boolean(modelSearch.trim())}
              onClear={() => {
                setModelFilter('all');
                setModelSearch('');
              }}
              resultCount={filteredModels.length}
              resultUnit="个模型"
            />
            <div className="mb-surface">
              <Table
                size="small"
                rowKey="id"
                pagination={false}
                dataSource={filteredModels}
                columns={[
                  {
                    title: '模型 ID',
                    dataIndex: 'id',
                    key: 'id',
                    render: (id: string) => <CopyText text={id} mono />,
                  },
                  { title: '显示名称', dataIndex: 'display_name', key: 'display_name' },
                  {
                    title: '思考强度',
                    dataIndex: 'thinking_levels',
                    key: 'thinking_levels',
                    render: (levels: string[]) =>
                      levels?.length ? (
                        <div className="mb-row-wrap">
                          {levels.map((l) => (
                            <StatusChip key={l} tone="neutral">
                              {l}
                            </StatusChip>
                          ))}
                        </div>
                      ) : (
                        <span className="mb-muted">-</span>
                      ),
                  },
                  {
                    title: '上下文',
                    dataIndex: 'context_window',
                    key: 'context_window',
                    render: (v: number | null) => (v ? v.toLocaleString() : '默认'),
                  },
                  {
                    title: '账号',
                    dataIndex: 'available_account_count',
                    key: 'available_account_count',
                    render: (v: number | null) =>
                      v != null ? <StatusChip tone="success">{v}</StatusChip> : '-',
                  },
                  {
                    title: '快捷操作',
                    key: 'actions',
                    render: (_: unknown, row: GeminiWebModel) => {
                      const isDef = defaultModelInput === row.id;
                      return (
                        <div className="mb-row">
                          <Button
                            size="small"
                            type="text"
                            icon={isDef ? <CheckOutlined /> : undefined}
                            disabled={isDef}
                            onClick={() => {
                              setDefaultModelInput(row.id);
                              message.info(`已填入默认模型：${row.id}（请保存配置生效）`);
                            }}
                          >
                            {isDef ? '当前默认' : '设为默认'}
                          </Button>
                          <Button
                            size="small"
                            type="link"
                            onClick={() => {
                              setTestModel(row.id);
                              playgroundRef.current?.scrollIntoView({ behavior: 'smooth', block: 'center' });
                            }}
                          >
                            去测试
                          </Button>
                        </div>
                      );
                    },
                  },
                ]}
              />
            </div>
            {((catalog.unavailable?.length ?? 0) > 0 || (catalog.excluded_by_limit?.length ?? 0) > 0) && (
              <div className={styles.endpointRow}>
                {(catalog.unavailable?.length ?? 0) > 0 && (
                  <StatusChip tone="warning">
                    无可用账号模型: {catalog.unavailable.length} 个
                  </StatusChip>
                )}
                {(catalog.excluded_by_limit?.length ?? 0) > 0 && (
                  <StatusChip tone="neutral">
                    超上下文上限已过滤: {catalog.excluded_by_limit.length} 个
                  </StatusChip>
                )}
              </div>
            )}
          </div>
        </Section>
      )}

      <div ref={playgroundRef}>
        <Section
          title="直控模型演练场"
          description="走内置协议校验网关直测模型连通性，按 Ctrl/Cmd+Enter 快速发送。"
          actions={
            testLatencyMs !== null ? (
              <StatusChip tone="accent">耗时 {testLatencyMs} ms</StatusChip>
            ) : undefined
          }
        >
          <div className={styles.surfaceCard}>
            <div className={styles.playgroundBar}>
              <div className="mb-row-wrap">
                <Input
                  value={testModel}
                  onChange={(e) => setTestModel(e.target.value)}
                  placeholder={isExtMode ? 'gemini-web-ext 或 gemini-ext-tab-<id>' : '模型 ID（留空使用默认）'}
                />
                {!isExtMode && (
                  <>
                    <Select
                      value={testThinking}
                      options={THINKING_OPTIONS}
                      onChange={setTestThinking}
                    />
                    <Input
                      value={testAccountId}
                      onChange={(e) => setTestAccountId(e.target.value)}
                      placeholder="指定账号 ID（留空自动轮换）"
                    />
                  </>
                )}
                {isExtMode && (
                  <div className="mb-row">
                    <span className={styles.fieldHint}>每次新开对话</span>
                    <Switch size="small" checked={testNewChat} onChange={setTestNewChat} />
                  </div>
                )}
              </div>
              <Button
                type="primary"
                size="small"
                icon={<SendOutlined />}
                loading={chatBusy}
                disabled={!status?.reachable}
                onClick={() => void handleQuickChat()}
              >
                发送测试
              </Button>
            </div>

            <div className={styles.quickChipsRow}>
              <span className={styles.fieldHint}>快捷提示词：</span>
              {QUICK_PROMPTS.map((p) => (
                <button
                  key={p}
                  type="button"
                  className={styles.quickChip}
                  disabled={!status?.reachable || chatBusy}
                  onClick={() => {
                    setTestPrompt(p);
                    void handleQuickChat(p);
                  }}
                >
                  {p}
                </button>
              ))}
            </div>

            <Input.TextArea
              rows={3}
              value={testPrompt}
              onChange={(e) => setTestPrompt(e.target.value)}
              onKeyDown={(e) => {
                if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && status?.reachable) {
                  e.preventDefault();
                  void handleQuickChat();
                }
              }}
              placeholder="输入一段测试提示词（Ctrl/Cmd+Enter 立即发送）…"
            />

            {testReply && (
              <div className="mb-stack-8">
                <div className="mb-row-between">
                  <span className={styles.fieldHint}>模型回复</span>
                  <Button
                    size="small"
                    type="text"
                    onClick={() => {
                      setTestReply('');
                      setTestLatencyMs(null);
                    }}
                  >
                    清空回复
                  </Button>
                </div>
                <CodeBlock code={testReply} language="markdown" />
              </div>
            )}

            <div className={styles.endpointRow}>
              <span className={styles.fieldHint}>OpenAI 兼容 Base URL：</span>
              <CopyText text={`${window.location.origin}${bridgePath}`} mono />
              <Button
                size="small"
                type="text"
                onClick={() => {
                  const m = testModel.trim() || defaultModelInput.trim() || 'gemini-auto';
                  const cmd = `curl -X POST '${window.location.origin}${bridgePath}/chat/completions' -H 'Content-Type: application/json' -H 'Authorization: Bearer <YOUR_MCP_TOKEN>' -d '{"model":"${m}","messages":[{"role":"user","content":"hello"}]}'`;
                  void navigator.clipboard?.writeText(cmd);
                  message.success('已复制 OpenAI 兼容 cURL 示例');
                }}
              >
                复制 cURL 示例
              </Button>
            </div>
          </div>
        </Section>
      </div>

      <StickySaveBar
        open={isDirty}
        saving={saving}
        summary="Gemini Web 配置有未保存的更改"
        onSave={() => void handleSaveConfig()}
        onDiscard={() => status && syncFromStatus(status)}
      />
    </div>
  );
}
