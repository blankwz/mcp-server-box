import { useEffect, useRef, useState } from 'react';
import {
  CheckCircle2,
  ExternalLink,
  Eye,
  EyeOff,
  Loader2,
  Plug,
  RefreshCw,
  WifiOff,
} from 'lucide-react';
import { useLocale } from '../../shared/i18n';
import type { BridgeStatusResponse } from '../../shared/types';

interface BridgeViewProps {
  status: BridgeStatusResponse | null;
  onRefresh: () => void;
  onSaveAndConnect: (wsUrl: string, token: string, browserLabel: string) => Promise<void>;
}

const DEFAULT_WS_URL = 'ws://127.0.0.1:18787/ws/gemini-web-ext';

export function BridgeView({ status, onRefresh, onSaveAndConnect }: BridgeViewProps) {
  const locale = useLocale();
  const isEn = locale === 'en';
  const [wsUrl, setWsUrl] = useState(status?.wsUrl || DEFAULT_WS_URL);
  const [token, setToken] = useState(status?.token || '');
  const [browserLabel, setBrowserLabel] = useState(status?.browserLabel || '');
  const [showToken, setShowToken] = useState(false);
  const [saving, setSaving] = useState(false);
  const dirtyRef = useRef(false);

  useEffect(() => {
    if (status && !dirtyRef.current) {
      setWsUrl(status.wsUrl || DEFAULT_WS_URL);
      setToken(status.token || '');
      setBrowserLabel(status.browserLabel || '');
    }
  }, [status?.wsUrl, status?.token, status?.browserLabel]);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    try {
      await onSaveAndConnect(
        wsUrl.trim() || DEFAULT_WS_URL,
        token.trim(),
        browserLabel.trim()
      );
      dirtyRef.current = false;
    } finally {
      setSaving(false);
    }
  };

  const stateBadge = (() => {
    if (status?.state === 'connected') {
      return {
        label: isEn ? 'Connected' : '已连接',
        cls: 'bg-emerald-500/15 text-emerald-700 dark:bg-emerald-500/20 dark:text-emerald-300',
        icon: <CheckCircle2 className="h-3.5 w-3.5" />,
      };
    }
    if (status?.state === 'connecting') {
      return {
        label: isEn ? 'Connecting' : '连接中',
        cls: 'bg-amber-500/15 text-amber-700 dark:bg-amber-500/20 dark:text-amber-300',
        icon: <Loader2 className="h-3.5 w-3.5 animate-spin" />,
      };
    }
    return {
      label: isEn ? 'Disconnected' : '未连接',
      cls: 'bg-rose-500/15 text-rose-700 dark:bg-rose-500/20 dark:text-rose-300',
      icon: <WifiOff className="h-3.5 w-3.5" />,
    };
  })();

  const tabs = status?.tabs ?? [];

  return (
    <div className="space-y-3 p-3.5 pb-6">
      {/* 连接配置卡片 */}
      <form
        onSubmit={(e) => void handleSubmit(e)}
        className="space-y-3 rounded-2xl border border-black/[0.06] bg-white p-3.5 shadow-[0_1px_3px_rgba(0,0,0,0.03)] dark:border-white/[0.09] dark:bg-[#161618] dark:shadow-none"
      >
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-1.5">
            <Plug className="h-4 w-4 text-[#0071e3] dark:text-[#2997ff]" />
            <h2 className="text-xs font-semibold text-[#1d1d1f] dark:text-[#f5f5f7]">
              {isEn ? 'mcp-server-box WebSocket Bridge' : 'mcp-server-box 环回桥接'}
            </h2>
          </div>
          <span
            className={`inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-semibold ${stateBadge.cls}`}
          >
            {stateBadge.icon}
            {stateBadge.label}
          </span>
        </div>

        <div className="space-y-1">
          <label className="block text-[11px] font-medium text-[#6e6e73] dark:text-[#98989d]">
            {isEn ? 'Loopback WebSocket URL' : 'mcp-server-box WebSocket 地址'}
          </label>
          <input
            type="text"
            value={wsUrl}
            onChange={(e) => {
              dirtyRef.current = true;
              setWsUrl(e.target.value);
            }}
            placeholder={DEFAULT_WS_URL}
            className="w-full rounded-xl border border-black/[0.1] bg-[#f5f5f7] px-2.5 py-2 font-mono text-[11.5px] text-[#1d1d1f] outline-none focus:border-[#0071e3] dark:border-white/[0.12] dark:bg-[#2c2c2e] dark:text-[#f5f5f7] dark:focus:border-[#2997ff]"
          />
        </div>

        <div className="space-y-1">
          <label className="block text-[11px] font-medium text-[#6e6e73] dark:text-[#98989d]">
            {isEn ? 'Pairing Token (copied from mcpbox Web UI)' : '配对 Token（从 mcpbox 页面复制）'}
          </label>
          <div className="relative">
            <input
              type={showToken ? 'text' : 'password'}
              value={token}
              onChange={(e) => {
                dirtyRef.current = true;
                setToken(e.target.value);
              }}
              placeholder={isEn ? 'Paste pairing token' : '粘贴配对 Token'}
              className="w-full rounded-xl border border-black/[0.1] bg-[#f5f5f7] py-2 pl-2.5 pr-9 font-mono text-[11.5px] text-[#1d1d1f] outline-none focus:border-[#0071e3] dark:border-white/[0.12] dark:bg-[#2c2c2e] dark:text-[#f5f5f7] dark:focus:border-[#2997ff]"
            />
            <button
              type="button"
              onClick={() => setShowToken((v) => !v)}
              title={showToken ? (isEn ? 'Hide' : '隐藏') : isEn ? 'Show' : '显示'}
              className="absolute right-2 top-1/2 -translate-y-1/2 rounded-md p-1 text-[#6e6e73] hover:text-[#1d1d1f] dark:text-[#98989d] dark:hover:text-[#f5f5f7]"
            >
              {showToken ? <EyeOff className="h-3.5 w-3.5" /> : <Eye className="h-3.5 w-3.5" />}
            </button>
          </div>
        </div>

        <div className="space-y-1">
          <label className="block text-[11px] font-medium text-[#6e6e73] dark:text-[#98989d]">
            {isEn ? 'Browser Label (for multi-browser isolation)' : '浏览器实例名称（多开浏览器区分用，可留空自动生成）'}
          </label>
          <input
            type="text"
            maxLength={32}
            value={browserLabel}
            onChange={(e) => {
              dirtyRef.current = true;
              setBrowserLabel(e.target.value);
            }}
            placeholder={isEn ? 'e.g. Chrome-Main / Edge-Work' : '如 Chrome-主号 / Edge-工作号'}
            className="w-full rounded-xl border border-black/[0.1] bg-[#f5f5f7] px-2.5 py-2 text-[11.5px] text-[#1d1d1f] outline-none focus:border-[#0071e3] dark:border-white/[0.12] dark:bg-[#2c2c2e] dark:text-[#f5f5f7] dark:focus:border-[#2997ff]"
          />
        </div>

        <div className="flex items-center gap-2 pt-0.5">
          <button
            type="submit"
            disabled={saving}
            className="flex-1 cursor-pointer rounded-xl bg-[#0071e3] py-2 text-xs font-semibold text-white transition hover:bg-[#0077ed] active:scale-[0.98] disabled:cursor-wait disabled:opacity-60 dark:bg-[#2997ff] dark:hover:bg-[#40a9ff]"
          >
            {saving
              ? isEn
                ? 'Connecting…'
                : '连接中…'
              : isEn
                ? 'Save & Connect'
                : '保存并连接'}
          </button>
          <button
            type="button"
            onClick={onRefresh}
            title={isEn ? 'Refresh status' : '刷新状态'}
            className="flex h-[34px] w-9 shrink-0 cursor-pointer items-center justify-center rounded-xl border border-black/[0.08] bg-[#f5f5f7] text-[#515154] transition hover:bg-black/[0.06] dark:border-white/[0.1] dark:bg-[#2c2c2e] dark:text-[#d1d1d6] dark:hover:bg-white/[0.12]"
          >
            <RefreshCw className="h-3.5 w-3.5" />
          </button>
        </div>

        {status?.lastError && (
          <p className="rounded-xl bg-rose-500/10 px-2.5 py-2 text-[11px] leading-relaxed text-rose-700 break-all dark:bg-rose-500/15 dark:text-rose-300">
            {status.lastError}
          </p>
        )}
      </form>

      {/* 已发现的 Gemini 标签页 */}
      <section className="space-y-2 rounded-2xl border border-black/[0.06] bg-white p-3.5 shadow-[0_1px_3px_rgba(0,0,0,0.03)] dark:border-white/[0.09] dark:bg-[#161618] dark:shadow-none">
        <div className="flex items-center justify-between">
          <h3 className="text-xs font-semibold text-[#1d1d1f] dark:text-[#f5f5f7]">
            {isEn
              ? `Discovered Gemini Tabs (${tabs.length})`
              : `已发现的 Gemini 标签页（${tabs.length}）`}
          </h3>
          <button
            type="button"
            onClick={() => void chrome.tabs.create({ url: 'https://gemini.google.com/' })}
            className="inline-flex cursor-pointer items-center gap-1 rounded-full bg-black/[0.045] px-2 py-0.5 text-[11px] font-medium text-[#0071e3] transition hover:bg-black/[0.08] dark:bg-white/[0.08] dark:text-[#2997ff] dark:hover:bg-white/[0.14]"
          >
            {isEn ? 'Open Gemini' : '打开 Gemini'}
            <ExternalLink className="h-2.5 w-2.5" />
          </button>
        </div>

        {tabs.length === 0 ? (
          <p className="py-2 text-[11.5px] text-[#6e6e73] dark:text-[#98989d]">
            {isEn
              ? 'No open supported Web AI chat tabs found. Open Gemini or another enabled Web AI site and sign in.'
              : '暂未检测到已打开的受支持 Web AI 对话标签页，请先打开并登录。'}
          </p>
        ) : (
          <div className="divide-y divide-black/[0.06] dark:divide-white/[0.08]">
            {tabs.map((t) => (
              <div key={t.tab_id} className="flex items-center justify-between gap-2 py-2 first:pt-0.5 last:pb-0">
                <div className="min-w-0 flex-1">
                  <p className="truncate text-xs font-medium text-[#1d1d1f] dark:text-[#f5f5f7]">
                    #{t.tab_id} {t.title || 'Gemini'}
                  </p>
                  <p className="mt-0.5 text-[11px] text-[#6e6e73] dark:text-[#98989d]">
                    {isEn ? 'Model' : '模型'}: {t.model || 'gemini-web'}
                  </p>
                </div>
                <span
                  className={`shrink-0 rounded-full px-2 py-0.5 text-[10.5px] font-semibold ${
                    t.busy
                      ? 'bg-amber-500/15 text-amber-700 dark:bg-amber-500/20 dark:text-amber-300'
                      : 'bg-emerald-500/15 text-emerald-700 dark:bg-emerald-500/20 dark:text-emerald-300'
                  }`}
                >
                  {t.busy ? (isEn ? 'Busy' : '忙碌') : isEn ? 'Idle' : '空闲'}
                </span>
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  );
}
