import { useEffect, useState } from 'react';
import {
  ArrowLeft,
  CalendarClock,
  LayoutGrid,
  Moon,
  Plug,
  RefreshCw,
  Settings,
  ShieldCheck,
  Sun,
} from 'lucide-react';
import { localizeMetricText, useLocale } from '../../shared/i18n';
import type { PlanDefinition } from '../../shared/plans';
import { isSyncProgressStale } from '../../shared/storage';
import type { BridgeStatusResponse, SyncProgressState, ThemeMode } from '../../shared/types';
import { formatCooldown, formatRelativeTime } from '../../shared/utils';

export type PopupView = 'dashboard' | 'bridge' | 'settings';

interface HeaderProps {
  plan: PlanDefinition;
  planSource: 'manual' | 'detected' | 'pending';
  daysUntilReset: number | null;
  resetDay: number | null;
  syncProgress: SyncProgressState;
  bridgeStatus: BridgeStatusResponse | null;
  theme: ThemeMode;
  isDark: boolean;
  view: PopupView;
  onChangeView: (view: PopupView) => void;
  onToggleTheme: () => void;
  onSyncAll: () => void;
}

const PLAN_BADGE_STYLES: Record<string, string> = {
  slate:
    'bg-black/[0.05] text-[#1d1d1f] border-black/[0.08] dark:bg-white/[0.08] dark:text-[#f5f5f7] dark:border-white/[0.12]',
  sky: 'bg-sky-500/10 text-sky-700 border-sky-500/20 dark:bg-sky-400/15 dark:text-sky-300 dark:border-sky-400/25',
  indigo:
    'bg-[#0071e3]/10 text-[#0071e3] border-[#0071e3]/20 dark:bg-[#2997ff]/15 dark:text-[#2997ff] dark:border-[#2997ff]/25',
  violet:
    'bg-violet-500/10 text-violet-700 border-violet-500/20 dark:bg-violet-400/15 dark:text-violet-300 dark:border-violet-400/25',
  amber:
    'bg-amber-500/10 text-amber-700 border-amber-500/20 dark:bg-amber-400/15 dark:text-amber-300 dark:border-amber-400/25',
};

export function Header({
  plan,
  planSource,
  daysUntilReset,
  resetDay,
  syncProgress,
  bridgeStatus,
  theme,
  isDark,
  view,
  onChangeView,
  onToggleTheme,
  onSyncAll,
}: HeaderProps) {
  const locale = useLocale();
  const isEn = locale === 'en';
  const badgeStyle =
    planSource === 'pending'
      ? PLAN_BADGE_STYLES.slate
      : PLAN_BADGE_STYLES[plan.badgeColor] ?? PLAN_BADGE_STYLES.indigo;
  const [nowMs, setNowMs] = useState(() => Date.now());
  const effectiveNowMs = Math.max(nowMs, Date.now());
  const isRunning =
    syncProgress.running && !isSyncProgressStale(syncProgress, { nowMs: effectiveNowMs });
  const cooldownUntil =
    view === 'dashboard' && !isRunning ? syncProgress.lastCooldownUntil : null;
  const cooldownRemainingMs = Math.max(0, (cooldownUntil ?? 0) - effectiveNowMs);
  const inCooldown = cooldownRemainingMs > 0;

  useEffect(() => {
    if (!cooldownUntil || cooldownUntil <= Date.now()) return;
    setNowMs(Date.now());
    const timer = window.setInterval(() => {
      const now = Date.now();
      setNowMs(now);
      if (now >= cooldownUntil) window.clearInterval(timer);
    }, 1000);
    return () => window.clearInterval(timer);
  }, [cooldownUntil]);

  const progressPercent =
    isRunning && syncProgress.totalSteps > 0
      ? Math.round((syncProgress.currentStep / syncProgress.totalSteps) * 100)
      : 0;

  const bridgeDotClass =
    bridgeStatus?.state === 'connected'
      ? 'bg-emerald-500'
      : bridgeStatus?.state === 'connecting'
        ? 'bg-amber-500 animate-pulse'
        : 'bg-slate-400 dark:bg-slate-500';

  return (
    <header className="shrink-0 border-b border-black/[0.06] bg-white/85 px-4 pb-3 pt-3.5 backdrop-blur-xl dark:border-white/[0.08] dark:bg-[#161618]/85">
      {/* 顶部标题与操作栏 */}
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2.5">
          <img
            src="icons/icon-128.png"
            alt="mcp-server-box"
            className="h-8 w-8 rounded-[10px] shadow-sm"
          />
          <div>
            <div className="flex items-center gap-1.5">
              <h1 className="text-[14px] font-semibold tracking-[-0.015em] text-[#1d1d1f] dark:text-[#f5f5f7]">
                mcpbox AI Hub
              </h1>
              <span
                title={isEn ? '100% local — zero external uploads' : '纯本地运行，零外发请求'}
                className="inline-flex items-center gap-0.5 rounded-full bg-emerald-500/10 px-2 py-0.5 text-[10px] font-semibold text-emerald-700 dark:bg-emerald-500/15 dark:text-emerald-300"
              >
                <ShieldCheck className="h-2.5 w-2.5" />
                {isEn ? 'Local' : '本地'}
              </span>
            </div>
            <p className="text-[11px] text-[#6e6e73] dark:text-[#8e8e93]">
              {isEn ? 'Last sync: ' : '最近同步：'}
              {formatRelativeTime(syncProgress.lastSyncedAt, effectiveNowMs, locale)}
            </p>
          </div>
        </div>

        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={onToggleTheme}
            title={
              isEn
                ? `Switch to ${isDark ? 'Light' : 'Dark'} (current: ${theme === 'system' ? 'System' : isDark ? 'Dark' : 'Light'})`
                : `切换到${isDark ? '浅色' : '深色'}（当前：${theme === 'system' ? '跟随系统' : isDark ? '深色' : '浅色'}）`
            }
            className="flex h-8 w-8 items-center justify-center rounded-full text-[#6e6e73] transition duration-150 hover:bg-black/[0.05] hover:text-[#1d1d1f] active:scale-[0.93] dark:text-[#8e8e93] dark:hover:bg-white/[0.08] dark:hover:text-[#f5f5f7]"
          >
            {isDark ? <Moon className="h-4 w-4" /> : <Sun className="h-4 w-4" />}
          </button>
          <button
            type="button"
            onClick={() => onChangeView(view === 'settings' ? 'dashboard' : 'settings')}
            title={
              view === 'settings'
                ? isEn
                  ? 'Back to Dashboard'
                  : '返回看板'
                : isEn
                  ? 'Settings & Backup'
                  : '设置与备份'
            }
            className="flex h-8 w-8 items-center justify-center rounded-full text-[#6e6e73] transition duration-150 hover:bg-black/[0.05] hover:text-[#1d1d1f] active:scale-[0.93] dark:text-[#8e8e93] dark:hover:bg-white/[0.08] dark:hover:text-[#f5f5f7]"
          >
            {view === 'settings' ? (
              <ArrowLeft className="h-4 w-4" />
            ) : (
              <Settings className="h-4 w-4" />
            )}
          </button>
        </div>
      </div>

      {/* 主导航分段切换（权益看板 / Web Bridge） */}
      {view !== 'settings' && (
        <div className="mt-2.5 grid grid-cols-2 gap-1 rounded-xl bg-black/[0.045] p-0.5 dark:bg-white/[0.07]">
          <button
            type="button"
            onClick={() => onChangeView('dashboard')}
            className={`inline-flex cursor-pointer items-center justify-center gap-1.5 rounded-[10px] py-1.5 text-[11.5px] font-semibold transition ${
              view === 'dashboard'
                ? 'bg-white text-[#1d1d1f] shadow-xs dark:bg-[#2c2c2e] dark:text-[#f5f5f7]'
                : 'text-[#6e6e73] hover:text-[#1d1d1f] dark:text-[#98989d] dark:hover:text-[#f5f5f7]'
            }`}
          >
            <LayoutGrid className="h-3.5 w-3.5" />
            {isEn ? 'AI Quotas' : 'AI 权益看板'}
          </button>
          <button
            type="button"
            onClick={() => onChangeView('bridge')}
            className={`inline-flex cursor-pointer items-center justify-center gap-1.5 rounded-[10px] py-1.5 text-[11.5px] font-semibold transition ${
              view === 'bridge'
                ? 'bg-white text-[#1d1d1f] shadow-xs dark:bg-[#2c2c2e] dark:text-[#f5f5f7]'
                : 'text-[#6e6e73] hover:text-[#1d1d1f] dark:text-[#98989d] dark:hover:text-[#f5f5f7]'
            }`}
          >
            <Plug className="h-3.5 w-3.5" />
            <span>Web Bridge</span>
            <span className={`h-2 w-2 rounded-full ${bridgeDotClass}`} />
          </button>
        </div>
      )}

      {/* 看板模式下展示套餐总览与一键同步按钮 */}
      {view === 'dashboard' && (
        <div className="mt-2.5 space-y-2">
          <div className="flex items-center justify-between gap-2">
            <div className="flex min-w-0 flex-wrap items-center gap-1.5">
              <span
                className={`inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 text-[11.5px] font-semibold ${badgeStyle}`}
              >
                {planSource === 'pending'
                  ? isEn
                    ? 'Pending Sync'
                    : '待同步识别套餐'
                  : plan.name}
              </span>
              <span className="text-[10.5px] text-[#6e6e73] dark:text-[#8e8e93]">
                {planSource === 'manual'
                  ? isEn
                    ? 'Manual'
                    : '手动兜底'
                  : planSource === 'detected'
                    ? isEn
                      ? 'Auto'
                      : '自动识别'
                    : isEn
                      ? 'Click Sync'
                      : '点击右侧同步'}
              </span>
              {daysUntilReset !== null && resetDay !== null && (
                <span className="inline-flex items-center gap-1 rounded-full bg-black/[0.045] px-2 py-0.5 text-[11px] font-medium text-[#515154] dark:bg-white/[0.08] dark:text-[#d1d1d6]">
                  <CalendarClock className="h-3 w-3 text-[#0071e3] dark:text-[#2997ff]" />
                  {daysUntilReset === 0
                    ? isEn
                      ? 'Resets today'
                      : '今日重置'
                    : isEn
                      ? `Resets in ${daysUntilReset}d`
                      : `${daysUntilReset} 天后重置`}
                </span>
              )}
            </div>

            <button
              type="button"
              disabled={isRunning || inCooldown}
              onClick={onSyncAll}
              className={`inline-flex shrink-0 items-center gap-1.5 rounded-full px-3 py-1.5 text-[11.5px] font-semibold transition active:scale-[0.97] ${
                isRunning
                  ? 'cursor-wait bg-[#0071e3]/80 text-white dark:bg-[#2997ff]/80'
                  : inCooldown
                    ? 'cursor-not-allowed bg-black/[0.05] text-[#8e8e93] dark:bg-white/[0.08] dark:text-[#636366]'
                    : 'cursor-pointer bg-[#0071e3] text-white shadow-xs hover:bg-[#0077ed] dark:bg-[#2997ff] dark:hover:bg-[#40a9ff]'
              }`}
            >
              <RefreshCw className={`h-3.5 w-3.5 ${isRunning ? 'animate-spin' : ''}`} />
              {isRunning
                ? isEn
                  ? 'Syncing…'
                  : '同步中…'
                : inCooldown
                  ? formatCooldown(cooldownRemainingMs, locale)
                  : isEn
                    ? 'Sync All'
                    : '一键同步'}
            </button>
          </div>

          {isRunning && (
            <div className="space-y-1">
              <div className="flex items-center justify-between text-[11px] text-[#6e6e73] dark:text-[#98989d]">
                <span className="truncate">
                  {localizeMetricText(syncProgress.currentLabel, locale) ||
                    (isEn ? 'Syncing…' : '同步中…')}
                </span>
                <span className="shrink-0 font-mono text-[10.5px]">{progressPercent}%</span>
              </div>
              <div className="h-1.5 w-full overflow-hidden rounded-full bg-black/[0.06] dark:bg-white/[0.1]">
                <div
                  className="h-full rounded-full bg-[#0071e3] transition-all duration-300 dark:bg-[#2997ff]"
                  style={{ width: `${Math.max(8, progressPercent)}%` }}
                />
              </div>
            </div>
          )}

          {!isRunning && syncProgress.lastError && (
            <p className="rounded-lg bg-amber-500/10 px-2.5 py-1.5 text-[11px] text-amber-800 dark:bg-amber-400/15 dark:text-amber-200">
              {localizeMetricText(syncProgress.lastError, locale)}
            </p>
          )}
        </div>
      )}
    </header>
  );
}
