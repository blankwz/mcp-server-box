import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Button, Space, message } from 'antd';
import {
  ADMIN_UNAUTHORIZED_EVENT,
  LoadedPlugin,
  ServerStatus,
  apiFetch,
  getAdminToken,
  isDemoMode,
  setAdminToken,
} from '../../api';
import {
  NavParams,
  PageKey,
  buildHash,
  focusElementById,
  normalizeNavTarget,
  parseHash,
} from '../../utils/navigation';
import { PLUGINS_CHANGED_EVENT } from '../../utils/magpiePlugins';

export function useAppController() {
  const [authed, setAuthed] = useState<boolean>(!!getAdminToken());
  const [authChecked, setAuthChecked] = useState<boolean>(false);
  const [needsSetup, setNeedsSetup] = useState<boolean>(false);
  const [defaultUsername, setDefaultUsername] = useState<string>('admin');
  const [serverVersion, setServerVersion] = useState<string>('');

  const initialRoute = useMemo(
    () => parseHash(typeof window !== 'undefined' ? window.location.hash : ''),
    []
  );
  const [page, setPage] = useState<PageKey>(initialRoute.page);
  const [params, setParams] = useState<NavParams>(initialRoute.params);

  const [status, setStatus] = useState<ServerStatus | null>(null);
  const [plugins, setPlugins] = useState<LoadedPlugin[]>([]);
  const [recentBlockedCount, setRecentBlockedCount] = useState<number>(0);
  const [restartRequiredBind, setRestartRequiredBind] = useState<string | null>(null);
  const [loginLoading, setLoginLoading] = useState(false);
  const [loginError, setLoginError] = useState<string | null>(null);
  const [lockoutUntil, setLockoutUntil] = useState<number | null>(null);
  const [pauseModalOpen, setPauseModalOpen] = useState(false);
  const [pauseSubmitting, setPauseSubmitting] = useState(false);
  const [modeSwitching, setModeSwitching] = useState(false);
  const [cmdOpen, setCmdOpen] = useState(false);
  const statusInFlightRef = useRef(false);

  const navigate = useCallback((target: string, nextParams?: NavParams) => {
    if (target === 'settings' && nextParams?.tab) {
      if (nextParams.tab === 'tunnel') {
        target = 'plugin';
        nextParams = { id: 'tunnel' };
      } else if (nextParams.tab === 'magpie') {
        target = 'plugin';
        nextParams = { id: 'magpie-gateway' };
      } else if (nextParams.tab === 'quick_phrases') {
        target = 'plugin';
        nextParams = { id: 'quick-phrases' };
      }
    }
    const { page: normalized, params: mergedParams } = normalizeNavTarget(target, nextParams);
    const nextHash = buildHash(normalized, mergedParams);
    if (window.location.hash !== nextHash) {
      window.location.hash = nextHash;
    }
    setPage(normalized);
    setParams(mergedParams);
    if (mergedParams?.focus) {
      focusElementById(mergedParams.focus);
    }
  }, []);

  useEffect(() => {
    const onHashChange = () => {
      const parsed = parseHash(window.location.hash);
      setPage(parsed.page);
      setParams(parsed.params);
      if (parsed.params.focus) {
        focusElementById(parsed.params.focus);
      }
    };
    window.addEventListener('hashchange', onHashChange);
    return () => window.removeEventListener('hashchange', onHashChange);
  }, []);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setCmdOpen((prev) => !prev);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  const checkAuthStatus = useCallback(async () => {
    if (isDemoMode()) {
      setNeedsSetup(false);
      setDefaultUsername('demo-admin');
      setServerVersion('0.35.0-demo');
      setAuthed(true);
      setAuthChecked(true);
      return;
    }
    try {
      const res = await fetch('/api/admin/auth-status');
      if (res.ok) {
        const data = await res.json().catch(() => null);
        if (!data) return;
        setNeedsSetup(!data.initialized);
        if (data.username) setDefaultUsername(data.username);
        if (data.version) setServerVersion(String(data.version));
        if (!data.initialized) {
          setAdminToken(null);
          setAuthed(false);
        }
      }
    } catch {
      // ignore transient probe errors
    } finally {
      setAuthChecked(true);
    }
  }, []);

  const loadStatus = useCallback(async () => {
    if (statusInFlightRef.current) return;
    statusInFlightRef.current = true;
    try {
      const s = await apiFetch<ServerStatus>('/api/admin/status');
      setStatus((prev) => {
        if (
          prev &&
          prev.version === s.version &&
          prev.bind === s.bind &&
          prev.mode === s.mode &&
          prev.kill_switch === s.kill_switch &&
          prev.workspace_count === s.workspace_count &&
          prev.active_token_count === s.active_token_count &&
          prev.running_processes === s.running_processes &&
          prev.plugin_count === s.plugin_count &&
          prev.restart_required === s.restart_required &&
          prev.tunnel?.running === s.tunnel?.running &&
          prev.tunnel?.public_url === s.tunnel?.public_url &&
          prev.tunnel?.tunnel_state === s.tunnel?.tunnel_state &&
          (prev.enabled_plugins || []).join(',') === (s.enabled_plugins || []).join(',')
        ) {
          return prev;
        }
        return s;
      });
      setRestartRequiredBind(s.restart_required ? s.bind : null);
      if (typeof s.recent_blocked_count === 'number') {
        setRecentBlockedCount(s.recent_blocked_count);
      }
    } catch (e: unknown) {
      if (e instanceof Error && e.message === 'UNAUTHORIZED') {
        setAuthed(false);
        void checkAuthStatus();
      }
    } finally {
      statusInFlightRef.current = false;
    }
  }, [checkAuthStatus]);

  const loadPlugins = useCallback(async () => {
    try {
      const res = await apiFetch<{ plugins: LoadedPlugin[] }>('/api/admin/plugins');
      setPlugins(res.plugins || []);
    } catch {
      // ignore
    }
  }, []);

  useEffect(() => {
    void checkAuthStatus();
  }, [checkAuthStatus]);

  useEffect(() => {
    const onUnauthorized = () => {
      setAuthed(false);
      void checkAuthStatus();
    };
    window.addEventListener(ADMIN_UNAUTHORIZED_EVENT, onUnauthorized);
    return () => window.removeEventListener(ADMIN_UNAUTHORIZED_EVENT, onUnauthorized);
  }, [checkAuthStatus]);

  useEffect(() => {
    if (!authed) return;
    let cancelled = false;
    let timerId: number | undefined;

    const scheduleNext = () => {
      if (cancelled) return;
      timerId = window.setTimeout(async () => {
        if (cancelled) return;
        if (document.visibilityState === 'visible') {
          await loadStatus();
        }
        scheduleNext();
      }, 10000);
    };

    void loadStatus().then(scheduleNext);
    void loadPlugins();

    const onVisible = () => {
      if (document.visibilityState === 'visible') {
        void loadStatus();
      }
    };
    const onPluginsChanged = () => {
      void loadPlugins();
    };
    window.addEventListener(PLUGINS_CHANGED_EVENT, onPluginsChanged);
    document.addEventListener('visibilitychange', onVisible);
    return () => {
      cancelled = true;
      if (timerId !== undefined) window.clearTimeout(timerId);
      window.removeEventListener(PLUGINS_CHANGED_EVENT, onPluginsChanged);
      document.removeEventListener('visibilitychange', onVisible);
    };
  }, [authed, loadStatus, loadPlugins]);

  const handleInitialSetup = async (vals: {
    username: string;
    password: string;
    confirm_password: string;
  }) => {
    if (vals.password !== vals.confirm_password) {
      setLoginError('两次输入的密码不一致');
      return;
    }
    setLoginLoading(true);
    setLoginError(null);
    try {
      const res = await fetch('/api/admin/setup', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ username: vals.username, password: vals.password }),
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) {
        throw new Error(data.error || `无法连接后端服务（HTTP ${res.status}）`);
      }
      setAdminToken(data.token);
      setNeedsSetup(false);
      setDefaultUsername(data.username || vals.username);
      setAuthed(true);
      setLoginError(null);
      setLockoutUntil(null);
      navigate('home', { wizard: '1' });
      message.success('管理员账号已创建');
    } catch (e: unknown) {
      const msg = e instanceof Error ? e.message : '初始化失败';
      setLoginError(msg);
      message.error(msg);
    } finally {
      setLoginLoading(false);
    }
  };

  const handleLogin = async (vals: { username?: string; password: string; totp_code?: string }) => {
    setLoginLoading(true);
    setLoginError(null);
    try {
      const res = await fetch('/api/admin/login', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          username: vals.username,
          password: vals.password,
          totp_code: vals.totp_code?.trim() || undefined,
        }),
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) {
        if (res.status === 429 && typeof data.retry_after_secs === 'number') {
          setLockoutUntil(Date.now() + data.retry_after_secs * 1000);
        }
        throw new Error(data.error || `无法连接后端服务（HTTP ${res.status}）`);
      }
      setAdminToken(data.token);
      if (vals.username) setDefaultUsername(vals.username);
      setLoginError(null);
      setLockoutUntil(null);
      setAuthed(true);
    } catch (e: unknown) {
      const msg = e instanceof Error ? e.message : '登录失败';
      setLoginError(msg);
      message.error(msg);
    } finally {
      setLoginLoading(false);
    }
  };

  const handleModeChange = useCallback(
    async (mode: 'readonly' | 'readwrite', isUndo = false) => {
      const prevMode: 'readonly' | 'readwrite' = mode === 'readwrite' ? 'readonly' : 'readwrite';
      setModeSwitching(true);
      try {
        await apiFetch('/api/admin/mode', {
          method: 'PUT',
          body: JSON.stringify({ mode }),
        });
        await loadStatus();
        const key = 'global_mode_toast';
        if (isUndo) {
          message.info({ key, content: mode === 'readwrite' ? '已恢复开启修改权限' : '已恢复只读状态' });
        } else {
          message.success({
            key,
            duration: 5,
            content: (
              <Space size={8}>
                <span>
                  {mode === 'readwrite'
                    ? '已开启「允许 AI 修改」，AI 无需重新连接'
                    : '已关闭「允许 AI 修改」，当前所有文件夹均为只读'}
                </span>
                <Button
                  type="link"
                  size="small"
                  onClick={() => {
                    message.destroy(key);
                    void handleModeChange(prevMode, true);
                  }}
                >
                  撤销
                </Button>
              </Space>
            ),
          });
        }
      } catch (e: unknown) {
        message.error(e instanceof Error ? e.message : '模式切换失败');
      } finally {
        setModeSwitching(false);
      }
    },
    [loadStatus]
  );

  const executePauseAll = useCallback(
    async (enabled: boolean) => {
      setPauseSubmitting(true);
      try {
        const res = await apiFetch<{ kill_switch: boolean; killed_processes: number }>(
          '/api/admin/kill-switch',
          {
            method: 'POST',
            body: JSON.stringify({ enabled }),
          }
        );
        if (res.kill_switch) {
          message.warning(`已暂停所有 AI，并结束了 ${res.killed_processes} 个运行中的后台程序`);
        } else {
          message.success('已恢复服务，AI 可以重新调用');
        }
        setPauseModalOpen(false);
        await loadStatus();
      } catch (e: unknown) {
        message.error(e instanceof Error ? e.message : '操作失败');
      } finally {
        setPauseSubmitting(false);
      }
    },
    [loadStatus]
  );

  const handleLogout = useCallback(() => {
    const token = getAdminToken();
    if (token && !isDemoMode()) {
      void fetch('/api/admin/logout', {
        method: 'POST',
        headers: { 'x-admin-token': token },
      }).catch(() => {});
    }
    setAdminToken(null);
    setAuthed(false);
  }, []);

  const navCtxValue = useMemo(
    () => ({
      page,
      params,
      navigate,
      status,
      plugins,
      restartRequiredBind,
      refreshStatus: loadStatus,
      refreshPlugins: loadPlugins,
      setGlobalWriteMode: (mode: 'readonly' | 'readwrite') => handleModeChange(mode, false),
      resumeAllAI: () => executePauseAll(false),
      requestPauseAllAI: () => setPauseModalOpen(true),
    }),
    [
      page,
      params,
      navigate,
      status,
      plugins,
      restartRequiredBind,
      loadStatus,
      loadPlugins,
      handleModeChange,
      executePauseAll,
    ]
  );

  return {
    authed,
    authChecked,
    needsSetup,
    defaultUsername,
    serverVersion,
    page,
    params,
    status,
    plugins,
    recentBlockedCount,
    restartRequiredBind,
    loginLoading,
    loginError,
    lockoutUntil,
    pauseModalOpen,
    setPauseModalOpen,
    pauseSubmitting,
    modeSwitching,
    cmdOpen,
    setCmdOpen,
    navigate,
    loadStatus,
    handleInitialSetup,
    handleLogin,
    handleModeChange,
    executePauseAll,
    handleLogout,
    navCtxValue,
  };
}
