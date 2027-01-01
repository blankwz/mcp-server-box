import { useCallback, useEffect, useMemo, useState } from 'react';
import { message } from 'antd';
import { apiFetch } from '../../api';
import { useVisibilityPolling } from '../../utils/useVisibilityPolling';
import type {
  BridgeAccountItem,
  BridgeGemItem,
  GeminiWebCatalog,
  GeminiWebStatus,
} from './geminiWebTypes';

interface BridgeAccountsResponse {
  version?: string;
  total: number;
  available: number;
  accounts: BridgeAccountItem[];
}

interface UseGeminiWebConfigParams {
  enabled?: boolean;
  pollingActive?: boolean;
  alwaysFetchSidecar?: boolean;
  setActionBusy: (busy: boolean) => void;
  setChatNewTabSession: (val: boolean) => void;
  setSelectedExtTabKey: (key: string | null) => void;
  setSelectedAccountId: (id: string) => void;
  setChatModel: (model: string) => void;
}

export function useGeminiWebConfig({
  enabled = true,
  pollingActive = true,
  alwaysFetchSidecar = false,
  setActionBusy,
  setChatNewTabSession,
  setSelectedExtTabKey,
  setSelectedAccountId,
  setChatModel,
}: UseGeminiWebConfigParams) {
  const [status, setStatus] = useState<GeminiWebStatus | null>(null);
  const [catalog, setCatalog] = useState<GeminiWebCatalog | null>(null);
  const [sidecarCatalog, setSidecarCatalog] = useState<GeminiWebCatalog | null>(null);
  const [accounts, setAccounts] = useState<BridgeAccountItem[]>([]);
  const [gems, setGems] = useState<BridgeGemItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [saving, setSaving] = useState(false);

  // Config form state (inside Settings Modal & Standalone Console)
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
  const [toApiEnabledInput, setToApiEnabledInput] = useState<boolean>(true);
  const [toApiLoopbackNoAuthInput, setToApiLoopbackNoAuthInput] = useState<boolean>(false);
  const [toApiSessionModeInput, setToApiSessionModeInput] = useState<string>('stateless');

  const syncFromStatus = useCallback(
    (data: GeminiWebStatus) => {
      setPortInput(data.port || 18007);
      setExternalUrlInput(data.external_url || '');
      setBinPathInput(data.configured_bin_path || '');
      setDefaultModelInput(data.default_model || '');
      setDefaultThinkingInput(data.default_thinking_level || '');
      setContextLimitInput(data.context_limit ?? null);
      setContinueSessionInput(data.continue_session);
      setChatNewTabSession(!data.continue_session);
      setAutoStartInput(data.auto_start);
      setCdpAddressInput(data.cdp_address || '127.0.0.1:9222');
      setTimeoutInput(data.timeout_secs || 180);
      setToApiEnabledInput(data.to_api_enabled ?? true);
      setToApiLoopbackNoAuthInput(Boolean(data.to_api_allow_loopback_no_auth));
      setToApiSessionModeInput(data.to_api_session_mode || 'stateless');
    },
    [setChatNewTabSession]
  );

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
      timeoutInput !== (status.timeout_secs || 180) ||
      toApiEnabledInput !== (status.to_api_enabled ?? true) ||
      toApiLoopbackNoAuthInput !== Boolean(status.to_api_allow_loopback_no_auth) ||
      toApiSessionModeInput !== (status.to_api_session_mode || 'stateless')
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
    toApiEnabledInput,
    toApiLoopbackNoAuthInput,
    toApiSessionModeInput,
  ]);

  const load = useCallback(
    async (silent = false) => {
      if (!silent) setLoading(true);
      try {
        const data = await apiFetch<GeminiWebStatus>('/api/admin/gemini-web/status');
        setStatus(data);
        if (!silent) syncFromStatus(data);

        const isExt = data.backend_mode !== 'sidecar';
        const sidecarUp = Boolean(
          data.sidecar_reachable ?? (!isExt ? data.reachable : false)
        );
        const sidecarAlive = Boolean(
          data.sidecar_running ?? (!isExt ? data.running : false)
        );
        const shouldFetchSidecar = !isExt ? data.reachable || data.running : alwaysFetchSidecar && (sidecarUp || sidecarAlive);

        const [cat, scCat, accRes, gemRes] = await Promise.all([
          data.reachable
            ? apiFetch<GeminiWebCatalog>('/api/admin/gemini-web/models').catch(() => null)
            : Promise.resolve(null),
          alwaysFetchSidecar && sidecarUp
            ? apiFetch<GeminiWebCatalog>('/api/admin/gemini-web/models?engine=sidecar').catch(() => null)
            : Promise.resolve(null),
          shouldFetchSidecar
            ? apiFetch<BridgeAccountsResponse>('/api/admin/gemini-web/accounts').catch(() => null)
            : Promise.resolve(null),
          !isExt && (data.reachable || data.running)
            ? apiFetch<{ items?: BridgeGemItem[] }>('/api/admin/gemini-web/gems').catch(() => null)
            : Promise.resolve(null),
        ]);
        setCatalog(cat);
        if (alwaysFetchSidecar) {
          setSidecarCatalog(scCat || (!isExt ? cat : null));
        }
        setAccounts(accRes?.accounts || []);
        setGems(gemRes?.items || []);
      } catch (e: unknown) {
        if (!silent) {
          message.error(e instanceof Error ? e.message : '加载 Gemini Web 桥接状态失败');
        }
      } finally {
        if (!silent) setLoading(false);
      }
    },
    [syncFromStatus, alwaysFetchSidecar]
  );

  useEffect(() => {
    if (!enabled) return;
    void load();
  }, [enabled, load]);

  useVisibilityPolling(() => load(true), 15_000, enabled && pollingActive && !isDirty);

  const handleSwitchBackendMode = async (nextMode: 'extension' | 'sidecar') => {
    setActionBusy(true);
    try {
      await apiFetch('/api/admin/gemini-web/config', {
        method: 'PUT',
        body: JSON.stringify({ backend_mode: nextMode }),
      });
      message.success(
        nextMode === 'extension' ? '已切换为 Chrome 插件直控模式' : '已切换为内置 Go 边车模式'
      );
      setSelectedExtTabKey(null);
      setSelectedAccountId('');
      setChatModel('');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '切换运行模式失败');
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
          `核验通过：在线 ${res.live_models ?? 0} 个可用模型${
            res.drift_detected ? '（已刷新缓存）' : ''
          }`
        );
      } else {
        message.error(`核验失败：${res.error || '未知错误'}`);
      }
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '核验失败');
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

  const handleRotateToApiKey = async () => {
    setActionBusy(true);
    try {
      await apiFetch('/api/admin/gemini-web/to-api/rotate-key', { method: 'POST' });
      message.success('已重置 OpenAI To-API 密钥，请同步更新 Magpie 中的 API Key');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '重置 To-API 密钥失败');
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
          to_api_enabled: toApiEnabledInput,
          to_api_allow_loopback_no_auth: toApiLoopbackNoAuthInput,
          to_api_session_mode: toApiSessionModeInput,
        }),
      });
      message.success('配置已保存');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存配置失败');
    } finally {
      setSaving(false);
    }
  };

  return {
    status,
    catalog,
    sidecarCatalog,
    accounts,
    gems,
    loading,
    saving,
    isDirty,
    syncFromStatus,
    load,
    portInput,
    setPortInput,
    externalUrlInput,
    setExternalUrlInput,
    binPathInput,
    setBinPathInput,
    defaultModelInput,
    setDefaultModelInput,
    defaultThinkingInput,
    setDefaultThinkingInput,
    contextLimitInput,
    setContextLimitInput,
    continueSessionInput,
    setContinueSessionInput,
    autoStartInput,
    setAutoStartInput,
    cdpAddressInput,
    setCdpAddressInput,
    timeoutInput,
    setTimeoutInput,
    cookieInput,
    setCookieInput,
    toApiEnabledInput,
    setToApiEnabledInput,
    toApiLoopbackNoAuthInput,
    setToApiLoopbackNoAuthInput,
    toApiSessionModeInput,
    setToApiSessionModeInput,
    handleSwitchBackendMode,
    handleDoctor,
    handleRotateExtensionToken,
    handleRotateToApiKey,
    handleSaveConfig,
  };
}
