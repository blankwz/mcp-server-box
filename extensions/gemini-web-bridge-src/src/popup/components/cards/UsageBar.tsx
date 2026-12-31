import { createContext, useContext } from 'react';
import { Clock } from 'lucide-react';
import { useLocale, type Locale } from '../../../shared/i18n';
import type { UsagePaceInfo } from '../../../shared/pace';
import type { ProgressBarMode } from '../../../shared/types';

export const ProgressBarModeContext = createContext<ProgressBarMode>('remaining');
export const ShowUsagePaceContext = createContext<boolean>(true);

const SEGMENT_COUNT = 20;
const SEGMENT_INDICES = Array.from({ length: SEGMENT_COUNT }, (_, idx) => idx);

export interface UsageBarProps {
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

export interface QuotaRingTileProps {
  /** 窗口短标题，如 "5h 窗口" / "每周限额" / "每日用量" */
  title: string;
  /** 已用百分比（0-100） */
  percent: number;
  /** 可选：线性时间节奏信息 */
  pace?: UsagePaceInfo | null;
  /** 可选：该窗口重置时间是否已过期 */
  paceExpired?: boolean;
  /** 可选：精简后的单窗口重置倒计时文案 */
  resetText?: string | null;
  /** 可选：倒计时文本是否已过期 */
  resetExpired?: boolean;
  /** 单栏铺满模式（当仅有一个窗口时自动横排更舒展） */
  single?: boolean;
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

interface QuotaTone {
  stroke: string;
  segBg: string;
  text: string;
}

function resolveQuotaTone(opts: {
  isNearLimit: boolean;
  isOverdraft: boolean;
  isWasteRisk: boolean;
  mode: ProgressBarMode;
}): QuotaTone {
  if (opts.isNearLimit) {
    return {
      stroke: '#f43f5e',
      segBg: 'bg-rose-500 dark:bg-rose-400',
      text: 'text-rose-600 dark:text-rose-400',
    };
  }
  if (opts.isOverdraft || opts.isWasteRisk) {
    return {
      stroke: '#f59e0b',
      segBg: 'bg-amber-500 dark:bg-amber-400',
      text: 'text-amber-600 dark:text-amber-400',
    };
  }
  if (opts.mode === 'remaining') {
    return {
      stroke: '#10b981',
      segBg: 'bg-emerald-500 dark:bg-emerald-400',
      text: 'text-emerald-600 dark:text-emerald-400',
    };
  }
  return {
    stroke: '#0071e3',
    segBg: 'bg-[#0071e3] dark:bg-[#2997ff]',
    text: 'text-[#0071e3] dark:text-[#2997ff]',
  };
}

/**
 * 方案 B：精密圆环仪表子卡（用于 5h 滚动窗口 / 每日用量 / 每周限额）
 * - 52×52px SVG 圆环 + 圆周线性时间基准点 + 中心大号百分比
 * - 右侧紧凑三层：窗口标题 / 节奏或状态徽章 / 独立重置倒计时
 */
export function QuotaRingTile({
  title,
  percent,
  pace = null,
  paceExpired = false,
  resetText = null,
  resetExpired = false,
  single = false,
}: QuotaRingTileProps) {
  const locale = useLocale();
  const isEn = locale === 'en';
  const mode = useContext(ProgressBarModeContext);
  const showUsagePace = useContext(ShowUsagePaceContext);

  const clamped = Math.min(100, Math.max(0, Math.round(percent)));
  const remaining = 100 - clamped;
  const displayPercent = mode === 'remaining' ? remaining : clamped;
  const activePace = showUsagePace ? pace : null;
  const isOverdraft = activePace?.status === 'overdraft';
  const isNearLimit = clamped >= 85;
  const isExpired = paceExpired || resetExpired;

  const tone = resolveQuotaTone({
    isNearLimit,
    isOverdraft,
    isWasteRisk: false,
    mode,
  });

  // SVG 圆环几何参数（viewBox 56×56）
  const size = 56;
  const center = size / 2;
  const radius = 22;
  const circumference = 2 * Math.PI * radius;
  const visiblePct = displayPercent > 0 ? Math.max(3, displayPercent) : 0;
  const dashOffset = circumference * (1 - visiblePct / 100);

  // 线性时间基准点坐标（顺时针从 12 点钟方向起算）
  const paceTickPercent = activePace
    ? mode === 'remaining'
      ? activePace.expectedRemainingPercent
      : activePace.expectedUsedPercent
    : null;
  const showPaceDot =
    paceTickPercent !== null && paceTickPercent > 1 && paceTickPercent < 99;
  const paceAngleRad =
    paceTickPercent !== null ? (paceTickPercent / 100) * 2 * Math.PI - Math.PI / 2 : 0;
  const paceDotX = center + radius * Math.cos(paceAngleRad);
  const paceDotY = center + radius * Math.sin(paceAngleRad);

  const paceTitle = activePace
    ? isEn
      ? `Linear pace: expected ${mode === 'remaining' ? `${activePace.expectedRemainingPercent}% left` : `${activePace.expectedUsedPercent}% used`}`
      : `线性时间基准：应${mode === 'remaining' ? `剩余 ${activePace.expectedRemainingPercent}%` : `已用 ${activePace.expectedUsedPercent}%`}`
    : undefined;

  const subRatioText = isEn
    ? mode === 'remaining'
      ? `${clamped}% used`
      : `${remaining}% left`
    : mode === 'remaining'
      ? `已用 ${clamped}%`
      : `剩 ${remaining}%`;

  const modeMiniLabel = isEn
    ? mode === 'remaining'
      ? 'left'
      : 'used'
    : mode === 'remaining'
      ? '剩'
      : '用';

  const hasStatusBadge = isNearLimit || (isExpired && !activePace) || Boolean(activePace);

  return (
    <div
      className={`flex items-center gap-2 rounded-xl border border-black/[0.06] bg-[#f5f5f7]/80 px-2 py-2 transition-colors dark:border-white/[0.08] dark:bg-white/[0.04] ${
        single ? 'justify-between px-2.5' : ''
      }`}
    >
      <div className="relative h-[52px] w-[52px] shrink-0" title={paceTitle}>
        <svg viewBox={`0 0 ${size} ${size}`} className="h-full w-full overflow-visible">
          {/* 底层轨道 */}
          <circle
            cx={center}
            cy={center}
            r={radius}
            fill="none"
            strokeWidth="5"
            className="stroke-black/[0.08] dark:stroke-white/[0.12]"
          />
          {/* 进度弧 */}
          <circle
            cx={center}
            cy={center}
            r={radius}
            fill="none"
            stroke={tone.stroke}
            strokeWidth="5"
            strokeLinecap="round"
            strokeDasharray={circumference}
            strokeDashoffset={dashOffset}
            transform={`rotate(-90 ${center} ${center})`}
            className="transition-[stroke-dashoffset,stroke] duration-500 ease-[cubic-bezier(0.22,1,0.36,1)]"
          />
          {/* 线性时间基准点 */}
          {showPaceDot && (
            <circle
              cx={paceDotX}
              cy={paceDotY}
              r="3.2"
              className="fill-[#1d1d1f] stroke-white dark:fill-white dark:stroke-[#161618]"
              strokeWidth="1.6"
            />
          )}
        </svg>

        {/* 中心百分比 */}
        <div className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center leading-none">
          <span className="text-[12.5px] font-bold tracking-[-0.02em] tabular-nums text-[#1d1d1f] dark:text-[#f5f5f7]">
            {displayPercent}
            <span className="text-[9px] font-semibold opacity-75">%</span>
          </span>
          <span className="mt-0.5 text-[8.5px] font-medium text-[#6e6e73] dark:text-[#8e8e93]">
            {modeMiniLabel}
          </span>
        </div>
      </div>

      {/* 右侧紧凑指标列 */}
      <div className={`min-w-0 flex-1 ${single ? 'flex items-center justify-between gap-2' : 'space-y-1'}`}>
        <div className="min-w-0 space-y-1">
          <div className="flex items-center justify-between gap-1">
            <span className="truncate text-[11px] font-semibold text-[#1d1d1f] dark:text-[#f5f5f7]">
              {title}
            </span>
          </div>

          {/* 节奏 / 状态徽章 */}
          <div className="flex flex-wrap items-center gap-1">
            {isNearLimit ? (
              <span className="inline-flex items-center rounded-md bg-rose-500/[0.12] px-1.5 py-0.5 text-[9.5px] font-semibold leading-none text-rose-600 dark:bg-rose-400/15 dark:text-rose-300">
                {isEn ? 'Near limit' : '即将用完'}
              </span>
            ) : isExpired && !activePace ? (
              <span
                className="inline-flex items-center rounded-md bg-amber-500/[0.12] px-1.5 py-0.5 text-[9.5px] font-semibold leading-none text-amber-700 dark:bg-amber-400/15 dark:text-amber-300"
                title={
                  isEn
                    ? 'Reset window has passed since last sync; refresh to update'
                    : '该窗口已过上次同步的重置时间，请刷新获取最新额度'
                }
              >
                {isEn ? 'Refresh' : '待刷新'}
              </span>
            ) : activePace ? (
              <span
                title={paceTitle}
                className={`inline-flex items-center rounded-md px-1.5 py-0.5 text-[9.5px] font-semibold leading-none tabular-nums ${
                  isOverdraft
                    ? 'bg-amber-500/[0.12] text-amber-700 dark:bg-amber-400/15 dark:text-amber-300'
                    : 'bg-emerald-500/[0.12] text-emerald-700 dark:bg-emerald-400/15 dark:text-emerald-300'
                }`}
              >
                {isOverdraft ? '-' : '+'}
                {Math.abs(activePace.deltaPercent).toFixed(1)}%{' '}
                {isOverdraft ? (isEn ? 'ahead' : '透支') : isEn ? 'res.' : '预留'}
              </span>
            ) : (
              <span className="text-[10px] font-medium tabular-nums text-[#6e6e73] dark:text-[#8e8e93]">
                {subRatioText}
              </span>
            )}
          </div>
        </div>

        {/* 重置倒计时 */}
        {resetText ? (
          <div
            className={`flex items-center gap-1 text-[10px] font-medium leading-tight ${
              isExpired
                ? 'text-amber-600 dark:text-amber-400'
                : 'text-[#6e6e73] dark:text-[#98989d]'
            }`}
            title={resetText}
          >
            <Clock className="h-2.5 w-2.5 shrink-0 opacity-75" />
            <span className="truncate">{resetText}</span>
          </div>
        ) : hasStatusBadge ? (
          <div className="text-[10px] tabular-nums text-[#8e8e93] dark:text-[#636366]">
            {subRatioText}
          </div>
        ) : null}
      </div>
    </div>
  );
}

/**
 * 精密双环网格容器：2 个窗口自动并排，1 个窗口自动铺满
 */
export function QuotaRingGrid({ items }: { items: QuotaRingTileProps[] }) {
  if (items.length === 0) return null;
  const isSingle = items.length === 1;
  return (
    <div className={isSingle ? 'grid grid-cols-1' : 'grid grid-cols-2 gap-2'}>
      {items.map((item, idx) => (
        <QuotaRingTile key={`${item.title}-${idx}`} {...item} single={isSingle} />
      ))}
    </div>
  );
}

/**
 * 方案 B：20 格精密分段刻度仪（用于点数 / 云盘空间 / 赠金 / 计算单元及兜底单条展示）
 */
export function UsageBar({
  label,
  percent,
  monthlyReset = false,
  daysUntilReset = null,
  pace = null,
  paceExpired = false,
}: UsageBarProps) {
  const locale = useLocale();
  const isEn = locale === 'en';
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

  const tone = resolveQuotaTone({
    isNearLimit,
    isOverdraft,
    isWasteRisk,
    mode,
  });

  const primaryStat = isEn
    ? mode === 'remaining'
      ? `${remaining}% left`
      : `${clamped}% used`
    : mode === 'remaining'
      ? `剩 ${remaining}%`
      : `已用 ${clamped}%`;

  const secondaryStat = isEn
    ? mode === 'remaining'
      ? `${clamped}% used`
      : `${remaining}% left`
    : mode === 'remaining'
      ? `已用 ${clamped}%`
      : `剩 ${remaining}%`;

  return (
    <div className="space-y-1.5 rounded-xl border border-black/[0.05] bg-[#f5f5f7]/65 px-2.5 py-2 dark:border-white/[0.07] dark:bg-white/[0.035]">
      <div className="flex items-center justify-between gap-2 text-[11px]">
        <span className="truncate font-medium text-[#515154] dark:text-[#a1a1a6]">
          {displayLabel}
        </span>
        <div className="flex shrink-0 items-center gap-1.5">
          {isNearLimit && (
            <span className="rounded-md bg-rose-500/[0.12] px-1.5 py-0.5 text-[9.5px] font-semibold leading-none text-rose-600 dark:bg-rose-400/15 dark:text-rose-300">
              {isEn ? 'Near limit' : '即将用完'}
            </span>
          )}
          {isWasteRisk && (
            <span className="rounded-md bg-amber-500/[0.12] px-1.5 py-0.5 text-[9.5px] font-semibold leading-none text-amber-700 dark:bg-amber-400/15 dark:text-amber-300">
              {isEn ? 'Unused · Expiring' : '余量多 · 防浪费'}
            </span>
          )}
          {paceExpired && !activePace && (
            <span
              className="rounded-md bg-amber-500/[0.12] px-1.5 py-0.5 text-[9.5px] font-semibold leading-none text-amber-700 dark:bg-amber-400/15 dark:text-amber-300"
              title={
                isEn
                  ? 'Reset window has already passed since last sync; refresh to update'
                  : '该窗口已过上次同步时的重置时间，当前数值可能已过期，请刷新'
              }
            >
              {isEn ? 'Window reset' : '待刷新'}
            </span>
          )}
          {activePace && (
            <span
              className={`rounded-md px-1.5 py-0.5 text-[9.5px] font-semibold leading-none tabular-nums ${
                isOverdraft
                  ? 'bg-amber-500/[0.12] text-amber-700 dark:bg-amber-400/15 dark:text-amber-300'
                  : 'bg-emerald-500/[0.12] text-emerald-700 dark:bg-emerald-400/15 dark:text-emerald-300'
              }`}
              title={
                isEn
                  ? `Linear pace: expected ${mode === 'remaining' ? `${activePace.expectedRemainingPercent}% left` : `${activePace.expectedUsedPercent}% used`}`
                  : `线性时间基准：应${mode === 'remaining' ? `剩余 ${activePace.expectedRemainingPercent}%` : `已用 ${activePace.expectedUsedPercent}%`}`
              }
            >
              {isOverdraft ? '-' : '+'}
              {Math.abs(activePace.deltaPercent).toFixed(1)}%{' '}
              {isOverdraft ? (isEn ? 'ahead' : '透支') : isEn ? 'reserve' : '预留'}
            </span>
          )}
          <span className="flex items-baseline gap-1 tabular-nums">
            <span className={`text-[11.5px] font-bold ${tone.text}`}>{primaryStat}</span>
            <span className="text-[10px] text-[#8e8e93] dark:text-[#6e6e73]">
              · {secondaryStat}
            </span>
          </span>
        </div>
      </div>

      {/* 20 格精密分段刻度轨道 */}
      <div className="relative flex h-2 w-full items-center gap-[2px]">
        {SEGMENT_INDICES.map((idx) => {
          const segStart = idx * 5;
          const fillRatio = Math.max(0, Math.min(1, (displayPercent - segStart) / 5));
          return (
            <div
              key={idx}
              className="relative h-full flex-1 overflow-hidden rounded-[2px] bg-black/[0.08] dark:bg-white/[0.11]"
            >
              {fillRatio > 0 && (
                <div
                  className={`h-full transition-all duration-500 ease-[cubic-bezier(0.22,1,0.36,1)] ${tone.segBg}`}
                  style={{ width: `${Math.round(fillRatio * 100)}%` }}
                />
              )}
            </div>
          );
        })}

        {paceTickPercent !== null && paceTickPercent > 1 && paceTickPercent < 99 && (
          <div
            aria-hidden="true"
            className="pointer-events-none absolute -top-0.5 h-3 w-[2px] -translate-x-1/2 rounded-full bg-[#1d1d1f] shadow-sm dark:bg-white"
            style={{ left: `${paceTickPercent}%` }}
          />
        )}
      </div>
    </div>
  );
}
