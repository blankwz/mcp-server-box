import { useCallback, useEffect, useRef, useState } from 'react';
import { Button, Spin } from 'antd';
import { LoadedPlugin, apiFetch } from '../../api';
import { Banner } from '../../components/ui';
import { useThemeMode } from '../../theme/ThemeContext';
import { useNavigation } from '../../utils/navigation';
import styles from './plugins.module.css';

const HELLO_TIMEOUT_MS = 10000;

export interface MagpieSandboxFrameProps {
  plugin: LoadedPlugin;
  src: string;
  title?: string;
  isPanel?: boolean;
  reloadNonce?: number;
  onRetry?: () => void;
}

export function MagpieSandboxFrame({
  plugin,
  src,
  title,
  isPanel = false,
  reloadNonce = 0,
  onRetry,
}: MagpieSandboxFrameProps) {
  const { navigate } = useNavigation();
  const { resolved: resolvedTheme, cssVars } = useThemeMode();
  const iframeRef = useRef<HTMLIFrameElement | null>(null);
  const [frameReady, setFrameReady] = useState(false);
  const [frameError, setFrameError] = useState<string | null>(null);
  const [panelHeight, setPanelHeight] = useState<number>(220);

  const buildThemePayload = useCallback(() => {
    const dark = resolvedTheme === 'dark';
    return {
      dark,
      lang: 'zh',
      tokens: {
        ...cssVars,
        bg: cssVars['--mb-bg-app'],
        fg: cssVars['--mb-text'],
        surface: cssVars['--mb-bg-surface'],
        'surface-2': cssVars['--mb-bg-subtle'],
        border: cssVars['--mb-border'],
        accent: cssVars['--mb-accent'],
        muted: cssVars['--mb-text-secondary'],
        danger: cssVars['--mb-danger'],
        ok: cssVars['--mb-success'],
      },
    };
  }, [resolvedTheme, cssVars]);

  useEffect(() => {
    if (!plugin.enabled || !src || !plugin.page_token) return;
    setFrameReady(false);
    setFrameError(null);
    let answered = false;
    const expectedToken = plugin.page_token;

    const timer = window.setTimeout(() => {
      if (!answered) {
        setFrameError(`「${title || plugin.name}」在 10 秒内未响应 _magpie/bridge.js 握手信号。`);
      }
    }, HELLO_TIMEOUT_MS);

    const onMessage = async (ev: MessageEvent) => {
      const win = iframeRef.current?.contentWindow;
      if (!win || ev.source !== win) return;
      const msg = ev.data;
      if (!msg || typeof msg !== 'object' || msg.token !== expectedToken) return;

      if (msg.type === 'magpie:hello') {
        answered = true;
        window.clearTimeout(timer);
        setFrameReady(true);
        setFrameError(null);
        win.postMessage({ type: 'magpie:theme', theme: buildThemePayload() }, '*');
        return;
      }

      if (msg.type === 'magpie:resize' && isPanel) {
        const h = Number(msg.height);
        if (Number.isFinite(h) && h >= 60) {
          setPanelHeight(Math.min(2400, Math.ceil(h)));
        }
        return;
      }

      if (msg.type === 'magpie:error') {
        setFrameError(String(msg.message || '插件页面发生未捕获脚本错误'));
        return;
      }

      if (msg.type === 'magpie:openPlugin') {
        navigate('plugins', { tab: 'discover', q: String(msg.name || '') });
        return;
      }

      if (msg.type === 'magpie:read') {
        try {
          const res = await apiFetch<{ result: unknown }>('/api/plugin-pages/read', {
            method: 'POST',
            body: JSON.stringify({
              plugin_id: plugin.id,
              name: msg.name,
              params: msg.params || {},
            }),
          });
          win.postMessage({ type: 'magpie:reply', id: msg.id, result: res.result }, '*');
        } catch (e: unknown) {
          win.postMessage(
            {
              type: 'magpie:reply',
              id: msg.id,
              error: e instanceof Error ? e.message : '读取失败',
            },
            '*'
          );
        }
        return;
      }

      if (msg.type === 'magpie:options:get') {
        try {
          const res = await apiFetch<{ options: unknown }>('/api/plugin-pages/options', {
            method: 'POST',
            body: JSON.stringify({ plugin_id: plugin.id, action: 'get' }),
          });
          win.postMessage({ type: 'magpie:reply', id: msg.id, result: res.options }, '*');
        } catch (e: unknown) {
          win.postMessage(
            {
              type: 'magpie:reply',
              id: msg.id,
              error: e instanceof Error ? e.message : '获取选项失败',
            },
            '*'
          );
        }
        return;
      }

      if (msg.type === 'magpie:options:set') {
        try {
          const res = await apiFetch<{ options: unknown }>('/api/plugin-pages/options', {
            method: 'POST',
            body: JSON.stringify({
              plugin_id: plugin.id,
              action: 'set',
              options: msg.options || {},
            }),
          });
          win.postMessage({ type: 'magpie:reply', id: msg.id, result: res.options }, '*');
        } catch (e: unknown) {
          win.postMessage(
            {
              type: 'magpie:reply',
              id: msg.id,
              error: e instanceof Error ? e.message : '保存选项失败',
            },
            '*'
          );
        }
      }
    };

    window.addEventListener('message', onMessage);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener('message', onMessage);
    };
  }, [
    plugin.id,
    plugin.enabled,
    plugin.page_token,
    src,
    isPanel,
    title,
    reloadNonce,
    buildThemePayload,
    navigate,
  ]);

  useEffect(() => {
    if (!frameReady || !iframeRef.current?.contentWindow) return;
    iframeRef.current.contentWindow.postMessage(
      { type: 'magpie:theme', theme: buildThemePayload() },
      '*'
    );
  }, [frameReady, buildThemePayload]);

  if (frameError) {
    return (
      <Banner
        tone="danger"
        actions={
          onRetry ? (
            <Button size="small" onClick={onRetry}>
              重试
            </Button>
          ) : undefined
        }
      >
        <strong>{isPanel ? `${title || plugin.name} 面板停止工作` : '此插件页面停止工作'}：</strong>
        {frameError}
      </Banner>
    );
  }

  return (
    <div className={styles.sandboxHost}>
      {!frameReady && (
        <div className={styles.sandboxLoadingOverlay}>
          <Spin size="small" />
          <span>正在连接「{title || plugin.name}」沙箱…</span>
        </div>
      )}
      <iframe
        key={`${plugin.id}-${src}-${plugin.page_token}-${reloadNonce}`}
        ref={iframeRef}
        title={title || plugin.name}
        src={src}
        sandbox="allow-scripts"
        referrerPolicy="no-referrer"
        className={isPanel ? styles.panelIframe : styles.pageIframe}
        style={isPanel ? { height: panelHeight } : undefined}
      />
    </div>
  );
}
