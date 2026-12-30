import { createContext, useContext } from 'react';
import { useLocale, type Locale } from '../../../shared/i18n';
import type { UsagePaceInfo } from '../../../shared/pace';
import type { ProgressBarMode } from '../../../shared/types';

export const ProgressBarModeContext = createContext<ProgressBarMode>('remaining');
export const ShowUsagePaceContext = createContext<boolean>(true);

interface UsageBarProps {
  label: string;
  /** 已用百分比（0-100） */
  percent: number;
  /** 是否属于按月重置、需要防浪费提醒的额度 */
  monthlyReset?: boolean;
  daysUntilReset?: number | null;
  /** 可选：用量节奏（线性时间基准线与预留/透支百分比） */
  pace?: UsagePaceInfo | null;
  /** 可选：该进度条对应的重置窗口已过期（now >= resetAt），隐藏节奏标签并提示待刷新 */
  paceExpired?: boolean;
}

function formatBarLabel(label: string, mode: ProgressBarMode, locale: Locale): string {
  if (locale === 'en') {
    if (mode === 'used') return label;
    return label
      .replace(/\bUsed\b/g, 'Remaining')
      .replace(/\bUsage\b/g, 'Remaining')
      .replace(/\bused\b/g, 'remaining');
  }
  if (mode === 'used') return label;
  return label
    .replace(/已用/g, '剩余')
    .replace(/消耗/g, '剩余')
    .replace(/^云盘空间占比$/, '云盘剩余空间')
    .replace(/用量占比$/, '剩余占比');
}

export function UsageBar({
  label,
  percent,
  monthlyReset = false,
  daysUntilReset = null,
  pace = null,
  paceExpired = false,
}: UsageBarProps) {
  const locale = useLocale();
  const mode = useContext(ProgressBarModeContext);
  const showUsagePace = useContext(ShowUsagePaceContext);
  const clamped = Math.min(100, Math.max(0, Math.round(percent)));
  const remaining = 100 - clamped;
  const displayPercent = mode === 'remaining' ? remaining : clamped;
  const displayLabel = formatBarLabel(label, mode, locale);
  const activePace = showUsagePace ? pace : null;
  const isOverdraft = activePace?.status === 'overdraft';
  const paceTickPercent = activePace
    ? mode === 'remaining'
      ? activePace.expectedRemainingPercent
      : activePace.expectedUsedPercent
    : null;

  const isNearLimit = clamped >= 85;
  const isWasteRisk =
    monthlyReset &&
    daysUntilReset !== null &&
    daysUntilReset <= 7 &&
    clamped <= 20;

  const barClass = isNearLimit
    ? 'from-rose-500 to-orange-500'
    : isOverdraft || isWasteRisk
      ? 'from-amber-400 to-amber-500'
      : mode === 'remaining'
        ? 'from-emerald-500 to-teal-500'
        : 'from-blue-500 to-indigo-500';

  return (
    <div className="space-y-1">
      <div className="flex items-center justify-between gap-2 text-[11px]">
        <span className="truncate text-slate-500 dark:text-slate-400">{displayLabel}</span>
        <div className="flex shrink-0 items-center gap-1.5">
          {isNearLimit && (
            <span className="rounded bg-rose-50 px-1.5 py-0.5 text-[10px] font-semibold text-rose-600 dark:bg-rose-950/70 dark:text-rose-300">
              {locale === 'en' ? 'Near limit' : '即将用完'}
            </span>
          )}
          {isWasteRisk && (
            <span className="rounded bg-amber-50 px-1.5 py-0.5 text-[10px] font-semibold text-amber-700 dark:bg-amber-950/70 dark:text-amber-300">
              {locale === 'en' ? 'Unused · Expiring' : '余量多 · 防浪费'}
            </span>
          )}
          {paceExpired && !activePace && (
            <span
              className="rounded bg-amber-50 px-1.5 py-0.5 text-[10px] font-medium text-amber-700 dark:bg-amber-950/70 dark:text-amber-300"
              title={
                locale === 'en'
                  ? 'Reset window has already passed since last sync; refresh to update'
                  : '该窗口已过上次同步时的重置时间，当前数值可能已过期，请刷新'
              }
            >
              {locale === 'en' ? 'Window reset' : '窗口已重置，待刷新'}
            </span>
          )}
          {activePace && (
            <span
              className={`mr-1 font-medium tabular-nums ${
                isOverdraft
                  ? 'text-amber-600 dark:text-amber-400'
                  : 'text-emerald-600 dark:text-emerald-400'
              }`}
              title={
                locale === 'en'
                  ? `Linear pace: expected ${mode === 'remaining' ? `${activePace.expectedRemainingPercent}% left` : `${activePace.expectedUsedPercent}% used`}`
                  : `线性时间基准：应${mode === 'remaining' ? `剩余 ${activePace.expectedRemainingPercent}%` : `已用 ${activePace.expectedUsedPercent}%`}`
              }
            >
              {Math.abs(activePace.deltaPercent).toFixed(1)}%{' '}
              {isOverdraft
                ? locale === 'en'
                  ? 'ahead'
                  : '透支'
                : locale === 'en'
                  ? 'reserve'
                  : '预留'}
            </span>
          )}
          <span className="font-semibold tabular-nums text-[#1d1d1f] dark:text-[#f5f5f7]">
            {locale === 'en'
              ? mode === 'remaining'
                ? `${remaining}% left · ${clamped}% used`
                : `${clamped}% used · ${remaining}% left`
              : mode === 'remaining'
                ? `剩 ${remaining}% · 已用 ${clamped}%`
                : `已用 ${clamped}% · 剩 ${remaining}%`}
          </span>
        </div>
      </div>
      <div className="relative h-1.5 w-full overflow-hidden rounded-full bg-black/[0.06] dark:bg-white/[0.1]">
        <div
          className={`h-full rounded-full bg-gradient-to-r transition-all duration-500 ease-[cubic-bezier(0.22,1,0.36,1)] ${barClass}`}
          style={{ width: `${Math.max(displayPercent > 0 ? 4 : 0, displayPercent)}%` }}
        />
        {paceTickPercent !== null && paceTickPercent > 1 && paceTickPercent < 99 && (
          <div
            aria-hidden="true"
            className="pointer-events-none absolute top-0 h-full w-[2px] -translate-x-1/2 bg-black/55 dark:bg-white/85"
            style={{ left: `${paceTickPercent}%` }}
          />
        )}
      </div>
    </div>
  );
}
