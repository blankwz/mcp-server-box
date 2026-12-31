import { useCallback } from 'react';
import { message } from 'antd';
import { apiFetch } from '../../api';
import { formatAccountUsage } from './GeminiWebModals';

interface UseSidecarActionsParams {
  cdpAddressInput: string;
  cookieInput: string;
  selectedAccountId: string;
  setInstalling: (v: boolean) => void;
  setActionBusy: (v: boolean) => void;
  setAccountBusy: (v: boolean) => void;
  setCookieInput: (v: string) => void;
  setSelectedAccountId: (v: string) => void;
  load: (silent?: boolean) => Promise<void>;
}

export function useGeminiWebSidecarActions({
  cdpAddressInput,
  cookieInput,
  selectedAccountId,
  setInstalling,
  setActionBusy,
  setAccountBusy,
  setCookieInput,
  setSelectedAccountId,
  load,
}: UseSidecarActionsParams) {
  const handleInstall = useCallback(async () => {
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
  }, [setInstalling, load]);

  const handleStart = useCallback(async () => {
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
  }, [setActionBusy, load]);

  const handleStop = useCallback(async () => {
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
  }, [setActionBusy, load]);

  const handleKeepalive = useCallback(
    async (force: boolean) => {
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
          message.warning(
            `CDP 刷新返回异常：${res.stderr || '请确认本机 Chrome 已开启远程调试端口'}`
          );
        }
        await load();
      } catch (e: unknown) {
        message.error(e instanceof Error ? e.message : 'CDP 保活刷新失败');
      } finally {
        setActionBusy(false);
      }
    },
    [setActionBusy, load]
  );

  const handleImportChrome = useCallback(async () => {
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
  }, [setAccountBusy, load]);

  const handleImportCdp = useCallback(async () => {
    setAccountBusy(true);
    try {
      const res = await apiFetch<{ ok: boolean; imported?: string[]; errors?: string[] }>(
        '/api/admin/gemini-web/accounts/import/cdp',
        {
          method: 'POST',
          body: JSON.stringify({ address: cdpAddressInput.trim() || '127.0.0.1:9222' }),
        }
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
  }, [cdpAddressInput, setAccountBusy, load]);

  const handleImportCookie = useCallback(async () => {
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
  }, [cookieInput, setAccountBusy, setCookieInput, load]);

  const handleVerifyAccount = useCallback(
    async (id: string) => {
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
    },
    [setAccountBusy, load]
  );

  const handleFetchAccountUsage = useCallback(
    async (id: string) => {
      setAccountBusy(true);
      try {
        const res = await apiFetch<{
          ok?: boolean;
          usage?: Record<string, unknown> | null;
          note?: string;
        }>(`/api/admin/gemini-web/accounts/${encodeURIComponent(id)}/usage`, { method: 'POST' });
        if (res.usage) {
          message.success(`账号 ${id} 额度：${formatAccountUsage(res.usage)}`);
        } else {
          message.info(
            res.note || `账号 ${id} 官网未下发限流窗口（免费版账号通常不返回具体配额）`
          );
        }
        await load();
      } catch (e: unknown) {
        message.error(e instanceof Error ? e.message : '查询账号额度失败');
      } finally {
        setAccountBusy(false);
      }
    },
    [setAccountBusy, load]
  );

  const handleToggleAccount = useCallback(
    async (id: string, enabled: boolean) => {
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
    },
    [setAccountBusy, load]
  );

  const handleDeleteAccount = useCallback(
    async (id: string) => {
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
    },
    [selectedAccountId, setAccountBusy, setSelectedAccountId, load]
  );

  return {
    handleInstall,
    handleStart,
    handleStop,
    handleKeepalive,
    handleImportChrome,
    handleImportCdp,
    handleImportCookie,
    handleVerifyAccount,
    handleFetchAccountUsage,
    handleToggleAccount,
    handleDeleteAccount,
  };
}
