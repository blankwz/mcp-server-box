import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Button, Input, Popconfirm, Segmented, Select, Switch, Tooltip, message } from 'antd';
import {
  ApiOutlined,
  AppstoreOutlined,
  ChromeOutlined,
  CopyOutlined,
  DeleteOutlined,
  LinkOutlined,
  PlayCircleOutlined,
  PlusOutlined,
  ReloadOutlined,
  SafetyCertificateOutlined,
  SendOutlined,
  SettingOutlined,
  StopOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../api';
import { useVisibilityPolling } from '../utils/useVisibilityPolling';
import { PageHeader, StatusChip, StatusDot } from '../components/ui';
import {
  GeminiWebConnectionModal,
  GeminiWebModelsModal,
  GeminiWebSettingsModal,
  THINKING_OPTIONS,
  type BridgeAccountItem,
  type BridgeGemItem,
  type GeminiWebCatalog,
  type GeminiWebStatus,
} from './geminiWeb/GeminiWebModals';
import botStyles from './bots/BotChatroomWorkspace.module.css';

interface BridgeAccountsResponse {
  version?: string;
  total: number;
  available: number;
  accounts: BridgeAccountItem[];
}

interface ChatMessageItem {
  id: string;
  role: 'user' | 'assistant' | 'system';
  content: string;
  reasoning?: string | null;
  model?: string;
  finishReason?: string;
  latencyMs?: number;
  targetLabel?: string;
  time: string;
}

const QUICK_PROMPTS = [
  '用一句话验证当前模型连通性与身份',
  '列出 3 个提升 Rust 异步性能的关键技巧',
  '返回一段合法 JSON：{"status":"ok","engine":"gemini-web"}',
];

function formatClock(date = new Date()): string {
  return date.toLocaleTimeString('zh-CN', { hour12: false });
}

export function GeminiWebPage() {
  const [status, setStatus] = useState<GeminiWebStatus | null>(null);
  const [catalog, setCatalog] = useState<GeminiWebCatalog | null>(null);
  const [accounts, setAccounts] = useState<BridgeAccountItem[]>([]);
  const [gems, setGems] = useState<BridgeGemItem[]>([]);

  // Modal visibility
  const [connModalOpen, setConnModalOpen] = useState(false);
  const [settingsModalOpen, setSettingsModalOpen] = useState(false);
  const [modelsModalOpen, setModelsModalOpen] = useState(false);

  // Busy states
  const [loading, setLoading] = useState(false);
  const [installing, setInstalling] = useState(false);
  const [saving, setSaving] = useState(false);
  const [actionBusy, setActionBusy] = useState(false);
  const [accountBusy, setAccountBusy] = useState(false);
  const [chatBusy, setChatBusy] = useState(false);

  // Config form state (inside Settings Modal)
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
  const [cookieInput, setCookieInput] = useState('');

  // Models modal filter
  const [modelSearch, setModelSearch] = useState('');
  const [modelFilter, setModelFilter] = useState<'all' | 'thinking' | 'multimodal'>('all');

  // Chatroom state
  const [selectedExtTabId, setSelectedExtTabId] = useState<number | null>(null);
  const [selectedAccountId, setSelectedAccountId] = useState<string>('');
  const [chatModel, setChatModel] = useState<string>('');
  const [chatThinking, setChatThinking] = useState<string>('');
  const [chatNewTabSession, setChatNewTabSession] = useState<boolean>(false);
  const [draft, setDraft] = useState<string>('');
  const [messages, setMessages] = useState<ChatMessageItem[]>([]);
  const feedRef = useRef<HTMLDivElement | null>(null);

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

  const load = useCallback(
    async (silent = false) => {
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
    },
    [syncFromStatus]
  );

  useEffect(() => {
    void load();
  }, [load]);

  useVisibilityPolling(() => load(true), 15_000, !isDirty);

  useEffect(() => {
    if (feedRef.current) {
      feedRef.current.scrollTop = feedRef.current.scrollHeight;
    }
  }, [messages.length, chatBusy]);

  const backendMode: 'sidecar' | 'extension' =
    status?.backend_mode === 'extension' ? 'extension' : 'sidecar';
  const isExtMode = backendMode === 'extension';
  const extTabs = status?.extension_tabs || [];
  const bridgeAlive = Boolean(status?.reachable || status?.running);
  const bridgePath = status?.bridge_base_path || '/v1/gemini-web';

  const activeExtTab = useMemo(
    () => (selectedExtTabId != null ? extTabs.find((t) => t.tab_id === selectedExtTabId) || null : null),
    [extTabs, selectedExtTabId]
  );

  const appendSystemNote = (text: string) => {
    setMessages((prev) => [
      ...prev,
      {
        id: `sys_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
        role: 'system',
        content: text,
        time: formatClock(),
      },
    ]);
  };

  const handleSwitchBackendMode = async (nextMode: 'sidecar' | 'extension') => {
    setActionBusy(true);
    try {
      await apiFetch('/api/admin/gemini-web/config', {
        method: 'PUT',
        body: JSON.stringify({ backend_mode: nextMode }),
      });
      message.success(
        nextMode === 'extension' ? '已切换为 Chrome 插件直控模式' : '已切换为内置 Go 边车模式'
      );
      setSelectedExtTabId(null);
      setSelectedAccountId('');
      setChatModel('');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '切换运行模式失败');
    } finally {
      setActionBusy(false);
    }
  };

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
          `目录核验通过：在线 ${res.live_models ?? 0} 个可用模型${
            res.drift_detected ? '（已刷新缓存）' : ''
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

  const handleExtTabAction = async (tabId: number, action: 'stop' | 'new-chat') => {
    setActionBusy(true);
    try {
      await apiFetch(`/api/admin/gemini-web/extension/tabs/${tabId}/${action}`, {
        method: 'POST',
      });
      const tip = action === 'stop' ? `已中止标签页 #${tabId} 生成` : `已让标签页 #${tabId} 新开对话`;
      message.success(tip);
      appendSystemNote(tip);
      await load(true);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '执行标签页控制失败');
    } finally {
      setActionBusy(false);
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

  const handleDeleteAccount = async (id: string) => {
    setAccountBusy(true);
    try {
      await apiFetch(`/api/admin/gemini-web/accounts/${encodeURIComponent(id)}`, {
        method: 'DELETE',
      });
      message.success(`已删除账号 ${id}`);
      if (selectedAccountId === id) setSelectedAccountId('');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '删除账号失败');
    } finally {
      setAccountBusy(false);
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
      message.success('Gemini Web 配置已保存');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存配置失败');
    } finally {
      setSaving(false);
    }
  };

  const handleSendChat = async (overridePrompt?: string) => {
    const promptToSend = (overridePrompt ?? draft).trim();
    if (!promptToSend) {
      message.warning('请输入要发送的内容');
      return;
    }
    if (!status?.reachable) {
      message.warning(
        isExtMode
          ? '请先在 Chrome 加载扩展并打开 gemini.google.com'
          : '请先启动本地 Go 边车并导入至少 1 个账号'
      );
      return;
    }

    const effectiveModel = isExtMode
      ? selectedExtTabId != null
        ? `gemini-ext-tab-${selectedExtTabId}`
        : 'gemini-web-ext'
      : chatModel.trim() || undefined;

    const targetLabel = isExtMode
      ? activeExtTab
        ? `#${activeExtTab.tab_id} ${activeExtTab.title || 'Gemini'}`
        : 'Chrome 自动调度'
      : selectedAccountId
        ? `账号 ${selectedAccountId}`
        : '边车自动轮换';

    setMessages((prev) => [
      ...prev,
      {
        id: `u_${Date.now()}`,
        role: 'user',
        content: promptToSend,
        targetLabel,
        model: effectiveModel,
        time: formatClock(),
      },
    ]);
    if (!overridePrompt) setDraft('');
    setChatBusy(true);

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
          model: effectiveModel,
          reasoning_effort: !isExtMode && chatThinking.trim() ? chatThinking.trim() : undefined,
          account_id: !isExtMode && selectedAccountId.trim() ? selectedAccountId.trim() : undefined,
          new_chat: isExtMode ? chatNewTabSession : undefined,
        }),
      });
      const latencyMs = Math.max(1, Math.round(performance.now() - t0));
      setMessages((prev) => [
        ...prev,
        {
          id: `a_${Date.now()}`,
          role: 'assistant',
          content: res.content,
          reasoning: res.reasoning_content,
          model: res.model,
          finishReason: res.finish_reason,
          latencyMs,
          time: formatClock(),
        },
      ]);
      void load(true);
    } catch (e: unknown) {
      const errText = e instanceof Error ? e.message : '调用失败';
      appendSystemNote(`调用失败：${errText}`);
      message.error(errText);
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

  const currentHeaderTitle = isExtMode
    ? activeExtTab
      ? `#${activeExtTab.tab_id} ${activeExtTab.title || 'Gemini'}`
      : 'Chrome 插件自动调度'
    : selectedAccountId
      ? `指定账号 · ${selectedAccountId}`
      : 'Go 边车自动轮换';

  const currentHeaderSubline = isExtMode
    ? activeExtTab
      ? `网页模型：${activeExtTab.model || 'gemini-web'} · ${activeExtTab.url}`
      : `当前已连 ${extTabs.length} 个 Gemini 标签页 · 端点 ${bridgePath}`
    : `可用模型 ${status?.available_models ?? 0}/${status?.total_models ?? 0} · 端点 ${bridgePath}`;

  const modelSelectOptions = useMemo(() => {
    const base = [{ value: '', label: `默认模型 (${defaultModelInput || 'gemini-auto'})` }];
    const items = (catalog?.models || []).map((m) => ({
      value: m.id,
      label: m.display_name ? `${m.display_name} (${m.id})` : m.id,
    }));
    return [...base, ...items];
  }, [catalog?.models, defaultModelInput]);

  return (
    <div className="mb-stack-12">
      <PageHeader
        title="Gemini Web 逆向桥接"
        description="Bot 聊天室式直控工作台：左侧切换目标标签页 / 账号，右侧实时对话，配对与设置收纳在右上角弹窗。"
        actions={
          <>
            <Segmented
              size="small"
              disabled={actionBusy}
              value={backendMode}
              options={[
                { label: 'Go 边车', value: 'sidecar' },
                { label: 'Chrome 插件', value: 'extension' },
              ]}
              onChange={(val) => void handleSwitchBackendMode(val as 'sidecar' | 'extension')}
            />
            <Button
              size="small"
              type={status?.reachable ? 'default' : 'primary'}
              icon={isExtMode ? <ChromeOutlined /> : <LinkOutlined />}
              onClick={() => setConnModalOpen(true)}
            >
              {isExtMode ? `配对 (${extTabs.length})` : `账号与引擎 (${accounts.length})`}
            </Button>
            <Button
              size="small"
              icon={<AppstoreOutlined />}
              onClick={() => setModelsModalOpen(true)}
            >
              模型 ({catalog?.models.length ?? status?.available_models ?? 0})
            </Button>
            <Button
              size="small"
              icon={<SettingOutlined />}
              onClick={() => setSettingsModalOpen(true)}
            >
              {isDirty ? '设置 *' : '设置'}
            </Button>
            <Tooltip title="刷新状态">
              <Button
                size="small"
                icon={<ReloadOutlined />}
                loading={loading}
                onClick={() => void load()}
              />
            </Tooltip>
          </>
        }
      />

      <div className={botStyles.shell}>
        {/* Left Sidebar: Live Tabs (Extension mode) or Accounts & Gems (Sidecar mode) */}
        <aside className={botStyles.sidebar}>
          <div className={botStyles.sidebarHeader}>
            <div className="mb-row-between">
              <div className="mb-row">
                <StatusDot
                  status={status?.reachable ? 'ok' : status?.running ? 'warn' : 'idle'}
                />
                <span className={botStyles.channelName}>
                  {isExtMode
                    ? status?.reachable
                      ? '插件在线'
                      : status?.extension_connected
                        ? '等待标签页'
                        : '插件未连接'
                    : status?.reachable
                      ? '边车在线'
                      : status?.running
                        ? '边车启动中'
                        : '边车未运行'}
                </span>
              </div>
              <Button
                size="small"
                type="link"
                onClick={() => setConnModalOpen(true)}
              >
                {isExtMode ? '配对' : '管理'}
              </Button>
            </div>
            {!isExtMode && !status?.reachable && status?.installed && (
              <Button
                size="small"
                type="primary"
                icon={<PlayCircleOutlined />}
                loading={actionBusy}
                onClick={() => void handleStart()}
              >
                启动本地边车
              </Button>
            )}
          </div>

          <div className={botStyles.channelList}>
            {isExtMode ? (
              <>
                <button
                  type="button"
                  className={`${botStyles.channelItem} ${
                    selectedExtTabId === null ? botStyles.channelItemActive : ''
                  }`}
                  onClick={() => setSelectedExtTabId(null)}
                >
                  <div className={botStyles.channelMain}>
                    <span className={botStyles.channelName}>自动调度（全部标签页）</span>
                    <span className={botStyles.channelMeta}>优先挑选空闲 Gemini 标签页</span>
                  </div>
                  <span className={botStyles.softBadge}>{extTabs.length}</span>
                </button>

                {extTabs.map((tab) => {
                  const active = selectedExtTabId === tab.tab_id;
                  return (
                    <button
                      key={tab.tab_id}
                      type="button"
                      className={`${botStyles.channelItem} ${
                        active ? botStyles.channelItemActive : ''
                      }`}
                      onClick={() => setSelectedExtTabId(tab.tab_id)}
                    >
                      <div className={botStyles.channelMain}>
                        <span className={botStyles.channelName} title={tab.title || 'Gemini'}>
                          #{tab.tab_id} {tab.title || 'Gemini'}
                        </span>
                        <span className={botStyles.channelMeta}>{tab.model || 'gemini-web'}</span>
                      </div>
                      <div className={botStyles.sidebarBadgeGroup}>
                        {tab.busy ? (
                          <span className={`${botStyles.liveBadge} ${botStyles.liveBadgeRunning}`}>
                            <span className={botStyles.pulseDot} />
                            生成中
                          </span>
                        ) : (
                          <span className={`${botStyles.softBadge} ${botStyles.softBadgeCyan}`}>
                            空闲
                          </span>
                        )}
                      </div>
                    </button>
                  );
                })}
              </>
            ) : (
              <>
                <button
                  type="button"
                  className={`${botStyles.channelItem} ${
                    selectedAccountId === '' ? botStyles.channelItemActive : ''
                  }`}
                  onClick={() => setSelectedAccountId('')}
                >
                  <div className={botStyles.channelMain}>
                    <span className={botStyles.channelName}>自动轮换（全部账号）</span>
                    <span className={botStyles.channelMeta}>均衡调度所有就绪账号</span>
                  </div>
                  <span className={botStyles.softBadge}>{accounts.length}</span>
                </button>

                {accounts.map((acc) => {
                  const active = selectedAccountId === acc.account_id;
                  const ready = acc.state === 'ready' || acc.state === 'available';
                  return (
                    <button
                      key={acc.account_id}
                      type="button"
                      className={`${botStyles.channelItem} ${
                        active ? botStyles.channelItemActive : ''
                      }`}
                      onClick={() => setSelectedAccountId(acc.account_id)}
                    >
                      <div className={botStyles.channelMain}>
                        <span className={botStyles.channelName} title={acc.email || acc.account_id}>
                          {acc.email || acc.account_id}
                        </span>
                        <span className={botStyles.channelMeta}>{acc.tier || acc.account_id}</span>
                      </div>
                      <span
                        className={`${botStyles.softBadge} ${
                          ready ? botStyles.softBadgeCyan : ''
                        }`}
                      >
                        {acc.state}
                      </span>
                    </button>
                  );
                })}

                {gems.length > 0 && (
                  <>
                    <div className={botStyles.sidebarHeader}>
                      <span className={botStyles.channelMeta}>Gem / Deep Research 快捷切换</span>
                    </div>
                    {gems.map((g) => (
                      <button
                        key={g.id}
                        type="button"
                        className={`${botStyles.channelItem} ${
                          chatModel === g.id ? botStyles.channelItemActive : ''
                        }`}
                        onClick={() => {
                          setChatModel(g.id);
                          setSelectedAccountId(g.account_id);
                        }}
                      >
                        <div className={botStyles.channelMain}>
                          <span className={botStyles.channelName}>{g.display_name}</span>
                          <span className={botStyles.channelMeta}>
                            {g.kind === 'deep_research' ? 'Deep Research' : 'Gem'}
                          </span>
                        </div>
                      </button>
                    ))}
                  </>
                )}
              </>
            )}
          </div>
        </aside>

        {/* Right Main Chatroom Pane */}
        <section className={botStyles.chatCard}>
          <header className={botStyles.chatHeader}>
            <div className={botStyles.chatHeaderLeft}>
              <div className={botStyles.chatTitle}>
                <span>{currentHeaderTitle}</span>
                <span className={`${botStyles.softBadge} ${botStyles.softBadgeAccent}`}>
                  {isExtMode ? 'Chrome 插件直控' : 'Go 边车协议'}
                </span>
                {status?.last_error && !status.reachable && (
                  <StatusChip tone="danger">异常</StatusChip>
                )}
              </div>
              <div className={botStyles.headerSubline} title={currentHeaderSubline}>
                {currentHeaderSubline}
              </div>
            </div>

            <div className={botStyles.chatActions}>
              {isExtMode && activeExtTab && (
                <>
                  <Button
                    size="small"
                    icon={<PlusOutlined />}
                    loading={actionBusy}
                    onClick={() => void handleExtTabAction(activeExtTab.tab_id, 'new-chat')}
                  >
                    新开对话
                  </Button>
                  <Button
                    size="small"
                    danger
                    icon={<StopOutlined />}
                    loading={actionBusy}
                    disabled={!activeExtTab.busy}
                    onClick={() => void handleExtTabAction(activeExtTab.tab_id, 'stop')}
                  >
                    中止生成
                  </Button>
                </>
              )}
              <Button
                size="small"
                icon={<SafetyCertificateOutlined />}
                loading={actionBusy}
                onClick={() => void handleDoctor()}
              >
                核验
              </Button>
              <Popconfirm
                title="确认清空当前聊天室的本地对话记录？"
                okText="清空"
                cancelText="取消"
                disabled={messages.length === 0}
                onConfirm={() => setMessages([])}
              >
                <Tooltip title="清空对话">
                  <Button
                    size="small"
                    danger
                    icon={<DeleteOutlined />}
                    disabled={messages.length === 0}
                  />
                </Tooltip>
              </Popconfirm>
            </div>
          </header>

          {/* Chat Feed */}
          <div className={botStyles.feed} ref={feedRef}>
            {messages.length === 0 ? (
              <div className={botStyles.emptyFeed}>
                {status?.reachable ? (
                  <>
                    已就绪：当前为 <strong>{currentHeaderTitle}</strong>。
                    <br />
                    在下方输入框输入内容按 <kbd>Ctrl+Enter</kbd> 发送，即可直接反控 Gemini Web。
                  </>
                ) : (
                  <>
                    {isExtMode
                      ? '尚未检测到已连接的 Chrome Gemini 标签页。点击右上角「配对」查看 WS 地址与配对 Token，在 Chrome 加载扩展并打开 gemini.google.com 即可。'
                      : 'Go 边车尚未在线或未导入账号。点击右上角「账号与引擎」编译启动并导入 Google Cookie。'}
                    {status?.last_error && (
                      <>
                        <br />
                        状态说明：{status.last_error}
                      </>
                    )}
                  </>
                )}
              </div>
            ) : (
              messages.map((msg) => {
                if (msg.role === 'system') {
                  return (
                    <div key={msg.id} className={botStyles.rowSystem}>
                      <div className={botStyles.bubbleSystem}>
                        <span>{msg.content}</span>
                        <span className={botStyles.monoId}>{msg.time}</span>
                      </div>
                    </div>
                  );
                }
                if (msg.role === 'user') {
                  return (
                    <div key={msg.id} className={botStyles.rowUser}>
                      <div className={botStyles.bubbleUser}>
                        <div className={botStyles.bubbleMeta}>
                          <span>你</span>
                          {msg.targetLabel && <span>→ {msg.targetLabel}</span>}
                          <span className={botStyles.monoId}>{msg.time}</span>
                        </div>
                        <div className={botStyles.bubbleText}>{msg.content}</div>
                      </div>
                    </div>
                  );
                }
                return (
                  <div key={msg.id} className={botStyles.rowAgent}>
                    <div className={botStyles.bubbleAgent}>
                      <div className={botStyles.bubbleMeta}>
                        <ApiOutlined />
                        <span>{msg.model || 'Gemini'}</span>
                        {msg.latencyMs != null && (
                          <span className={botStyles.monoId}>{msg.latencyMs}ms</span>
                        )}
                        <span className={botStyles.monoId}>{msg.time}</span>
                        <Button
                          size="small"
                          type="text"
                          icon={<CopyOutlined />}
                          onClick={() => {
                            void navigator.clipboard?.writeText(msg.content);
                            message.success('已复制回复');
                          }}
                        />
                      </div>
                      {msg.reasoning && (
                        <div className={botStyles.bubbleSystem}>
                          <span>Thinking: {msg.reasoning}</span>
                        </div>
                      )}
                      <div className={botStyles.bubbleText}>{msg.content}</div>
                    </div>
                  </div>
                );
              })
            )}
            {chatBusy && (
              <div className={botStyles.rowSystem}>
                <div className={botStyles.bubbleSystem}>
                  <span className={botStyles.pulseDot} />
                  <span>Gemini 正在生成回复…</span>
                </div>
              </div>
            )}
          </div>

          {/* Bottom Composer (mirrors BotDispatchComposer) */}
          <div className={botStyles.composer}>
            <div className={botStyles.composerBox}>
              <div className={botStyles.composerTop}>
                <div className={botStyles.composerControls}>
                  {isExtMode ? (
                    <span className={botStyles.monoId}>
                      目标：{activeExtTab ? `gemini-ext-tab-${activeExtTab.tab_id}` : 'gemini-web-ext（自动）'}
                    </span>
                  ) : (
                    <>
                      <Select
                        size="small"
                        variant="borderless"
                        value={chatModel}
                        onChange={setChatModel}
                        options={modelSelectOptions}
                      />
                      <Select
                        size="small"
                        variant="borderless"
                        value={chatThinking}
                        onChange={setChatThinking}
                        options={THINKING_OPTIONS}
                      />
                    </>
                  )}
                </div>
                {isExtMode && (
                  <Switch
                    size="small"
                    checked={chatNewTabSession}
                    onChange={setChatNewTabSession}
                    checkedChildren="每次新开对话"
                    unCheckedChildren="续接当前对话"
                  />
                )}
              </div>

              {!draft.trim() && (
                <div className={botStyles.quickPromptBar}>
                  <ThunderboltOutlined className="mb-muted" />
                  {QUICK_PROMPTS.map((qp) => (
                    <button
                      key={qp}
                      type="button"
                      className={botStyles.quickPromptChip}
                      disabled={!status?.reachable || chatBusy}
                      onClick={() => {
                        setDraft(qp);
                      }}
                    >
                      {qp}
                    </button>
                  ))}
                </div>
              )}

              <div className={botStyles.composerInputRow}>
                <Input.TextArea
                  variant="borderless"
                  className={botStyles.composerTextarea}
                  value={draft}
                  onChange={(e) => setDraft(e.target.value)}
                  placeholder={
                    status?.reachable
                      ? `向「${currentHeaderTitle}」发消息（Ctrl+Enter 发送）…`
                      : '请先在右上角完成配对或启动边车…'
                  }
                  autoSize={{ minRows: 2, maxRows: 5 }}
                  onKeyDown={(e) => {
                    if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && status?.reachable && !chatBusy) {
                      e.preventDefault();
                      void handleSendChat();
                    }
                  }}
                />
                <Button
                  type="primary"
                  size="middle"
                  icon={<SendOutlined />}
                  loading={chatBusy}
                  disabled={!status?.reachable}
                  onClick={() => void handleSendChat()}
                >
                  发送
                </Button>
              </div>
            </div>
          </div>
        </section>
      </div>

      {/* Modals for Connection/Accounts, Settings, and Models */}
      <GeminiWebConnectionModal
        open={connModalOpen}
        onClose={() => setConnModalOpen(false)}
        isExtMode={isExtMode}
        status={status}
        bridgeAlive={bridgeAlive}
        extTabs={extTabs}
        accounts={accounts}
        cookieInput={cookieInput}
        onChangeCookieInput={setCookieInput}
        accountBusy={accountBusy}
        actionBusy={actionBusy}
        installing={installing}
        onRotateExtensionToken={() => void handleRotateExtensionToken()}
        onExtTabAction={(tabId, act) => void handleExtTabAction(tabId, act)}
        onSelectExtTab={(tabId) => setSelectedExtTabId(tabId)}
        onImportChrome={() => void handleImportChrome()}
        onImportCdp={() => void handleImportCdp()}
        onImportCookie={() => void handleImportCookie()}
        onToggleAccount={(id, en) => void handleToggleAccount(id, en)}
        onFetchAccountUsage={(id) => void handleFetchAccountUsage(id)}
        onVerifyAccount={(id) => void handleVerifyAccount(id)}
        onDeleteAccount={(id) => void handleDeleteAccount(id)}
        onSelectAccount={(id) => setSelectedAccountId(id)}
        onInstall={() => void handleInstall()}
        onStart={() => void handleStart()}
        onStop={() => void handleStop()}
        onKeepalive={(force) => void handleKeepalive(force)}
      />

      <GeminiWebSettingsModal
        open={settingsModalOpen}
        onClose={() => setSettingsModalOpen(false)}
        bridgePath={bridgePath}
        isDirty={isDirty}
        saving={saving}
        portInput={portInput}
        externalUrlInput={externalUrlInput}
        binPathInput={binPathInput}
        defaultModelInput={defaultModelInput}
        defaultThinkingInput={defaultThinkingInput}
        contextLimitInput={contextLimitInput}
        continueSessionInput={continueSessionInput}
        autoStartInput={autoStartInput}
        cdpAddressInput={cdpAddressInput}
        timeoutInput={timeoutInput}
        onChangePort={setPortInput}
        onChangeExternalUrl={setExternalUrlInput}
        onChangeBinPath={setBinPathInput}
        onChangeDefaultModel={setDefaultModelInput}
        onChangeDefaultThinking={setDefaultThinkingInput}
        onChangeContextLimit={setContextLimitInput}
        onChangeContinueSession={setContinueSessionInput}
        onChangeAutoStart={setAutoStartInput}
        onChangeCdpAddress={setCdpAddressInput}
        onChangeTimeout={setTimeoutInput}
        onSave={() => void handleSaveConfig()}
        onDiscard={() => status && syncFromStatus(status)}
      />

      <GeminiWebModelsModal
        open={modelsModalOpen}
        onClose={() => setModelsModalOpen(false)}
        catalog={catalog}
        filteredModels={filteredModels}
        modelSearch={modelSearch}
        modelFilter={modelFilter}
        defaultModelInput={defaultModelInput}
        onChangeSearch={setModelSearch}
        onChangeFilter={setModelFilter}
        onSetDefaultModel={(id) => {
          setDefaultModelInput(id);
          message.info(`已填入默认模型：${id}（请在「设置」弹窗中保存生效）`);
        }}
        onPickModelForChat={(id) => {
          if (isExtMode && id.startsWith('gemini-ext-tab-')) {
            const parsed = Number(id.replace('gemini-ext-tab-', ''));
            if (Number.isFinite(parsed)) setSelectedExtTabId(parsed);
          } else {
            setChatModel(id);
          }
        }}
      />
    </div>
  );
}
