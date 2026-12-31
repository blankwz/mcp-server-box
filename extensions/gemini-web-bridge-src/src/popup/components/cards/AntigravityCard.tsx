import { Terminal } from 'lucide-react';
import { localizeMetricText, useLocale, type Locale } from '../../../shared/i18n';
import {
  computeUsagePace,
  formatResetInfoWithExpiry,
  getWindowResetDisplay,
  inspectResetWindow,
} from '../../../shared/pace';
import { CardShell } from './CardShell';
import { QuotaRingGrid, type QuotaRingTileProps } from './UsageBar';
import type { PlatformCardProps } from './types';

function formatAntigravityReset(raw: string, locale: Locale): string {
  if (locale === 'en') {
    return (localizeMetricText(raw, 'en') ?? raw)
      .replace(/\b(\d+)\s*days?\b/gi, '$1d')
      .replace(/\b(\d+)\s*hours?\b/gi, '$1h')
      .replace(/\b(\d+)\s*minutes?\b/gi, '$1m')
      .replace(/\b(\d+)\s*seconds?\b/gi, '$1s')
      .replace(/\s*,\s*/g, ' ')
      .replace(/\s+/g, ' ')
      .trim();
  }
  return raw
    .replace(/5h\s*窗口\s*/g, '5h 重置：')
    .replace(/每周限额\s*/g, '每周重置：')
    .replace(/\s*后恢复/g, '后')
    .replace(/\b(\d+)\s*days?\b/gi, '$1 天')
    .replace(/\b(\d+)\s*hours?\b/gi, '$1 小时')
    .replace(/\b(\d+)\s*minutes?\b/gi, '$1 分')
    .replace(/\b(\d+)\s*seconds?\b/gi, '$1 秒')
    .replace(/\s*,\s*/g, ' ')
    .replace(/\s+/g, ' ')
    .trim();
}

function parseClaudeBarsFallback(
  secondaryText?: string
): Array<{ label: string; percent: number }> {
  if (!secondaryText || !/Claude/i.test(secondaryText)) return [];
  const bars: Array<{ label: string; percent: number }> = [];
  const fiveHour = secondaryText.match(/5h\s*剩\s*(\d{1,3})\s*%/i);
  if (fiveHour) {
    bars.push({
      label: '5 小时窗口已用',
      percent: Math.min(100, Math.max(0, 100 - Number(fiveHour[1]))),
    });
  }
  const weekly = secondaryText.match(/每周剩\s*(\d{1,3})\s*%/i);
  if (weekly) {
    bars.push({
      label: '每周限额已用',
      percent: Math.min(100, Math.max(0, 100 - Number(weekly[1]))),
    });
  }
  return bars;
}

function stripGroupPrefix(label: string): string {
  return label.replace(/^(?:Gemini|Claude\s*\/\s*GPT)\s+/i, '');
}

export function AntigravityCard(props: PlatformCardProps) {
  const { planMeta, record } = props;
  const locale = useLocale();
  const isEn = locale === 'en';
  const primaryText =
    localizeMetricText(record.metrics.primaryText, locale) || planMeta.defaultSummary;
  const secondaryText =
    localizeMetricText(record.metrics.secondaryText, locale) || planMeta.defaultSecondary;
  const extraBars =
    record.metrics.extraBars && record.metrics.extraBars.length > 0
      ? record.metrics.extraBars
      : parseClaudeBarsFallback(record.metrics.secondaryText);
  const hasGeminiBars =
    typeof record.metrics.percent === 'number' ||
    typeof record.metrics.secondaryPercent === 'number';
  const hasGroupedBars = hasGeminiBars || extraBars.length > 0;
  const nowMs = Date.now();
  const formatSegment = (seg: string) => formatAntigravityReset(seg, locale);

  // 构建 Gemini 模型分组双环数据
  const geminiRings: QuotaRingTileProps[] = [];
  if (typeof record.metrics.percent === 'number') {
    const win5h = inspectResetWindow(record.metrics.resetInfo, '5h', record.updatedAt, nowMs);
    const rst5h = getWindowResetDisplay(
      record.metrics.resetInfo,
      '5h',
      record.updatedAt,
      formatSegment,
      nowMs,
      locale
    );
    geminiRings.push({
      title: isEn ? '5h Window' : '5h 窗口',
      percent: record.metrics.percent,
      pace: computeUsagePace(
        record.metrics.percent,
        record.metrics.resetInfo,
        '5h',
        record.updatedAt,
        nowMs
      ),
      paceExpired: Boolean(win5h?.expired),
      resetText: rst5h?.text ?? null,
      resetExpired: Boolean(rst5h?.expired),
    });
  }
  if (typeof record.metrics.secondaryPercent === 'number') {
    const winWeekly = inspectResetWindow(
      record.metrics.resetInfo,
      'weekly',
      record.updatedAt,
      nowMs
    );
    const rstWeekly = getWindowResetDisplay(
      record.metrics.resetInfo,
      'weekly',
      record.updatedAt,
      formatSegment,
      nowMs,
      locale
    );
    geminiRings.push({
      title: isEn ? 'Weekly Limit' : '每周限额',
      percent: record.metrics.secondaryPercent,
      pace: computeUsagePace(
        record.metrics.secondaryPercent,
        record.metrics.resetInfo,
        'weekly',
        record.updatedAt,
        nowMs
      ),
      paceExpired: Boolean(winWeekly?.expired),
      resetText: rstWeekly?.text ?? null,
      resetExpired: Boolean(rstWeekly?.expired),
    });
  }

  // 构建 Claude / GPT 模型分组双环数据
  const claudeRings: QuotaRingTileProps[] = extraBars.map((bar) => {
    const clean = stripGroupPrefix(bar.label);
    const kind = /每周|weekly/i.test(clean) ? 'weekly' : '5h';
    const barWindow = inspectResetWindow(
      record.metrics.secondaryResetInfo,
      kind,
      record.updatedAt,
      nowMs
    );
    const barReset = getWindowResetDisplay(
      record.metrics.secondaryResetInfo,
      kind,
      record.updatedAt,
      formatSegment,
      nowMs,
      locale
    );
    return {
      title:
        kind === 'weekly'
          ? isEn
            ? 'Weekly Limit'
            : '每周限额'
          : isEn
            ? '5h Window'
            : '5h 窗口',
      percent: bar.percent,
      pace: computeUsagePace(
        bar.percent,
        record.metrics.secondaryResetInfo,
        kind,
        record.updatedAt,
        nowMs
      ),
      paceExpired: Boolean(barWindow?.expired),
      resetText: barReset?.text ?? null,
      resetExpired: Boolean(barReset?.expired),
    };
  });

  // 兜底：若存在非标 resetInfo 未被任一圆环解析消费，则保留底部单行展示
  const geminiHasInlineReset = geminiRings.some((r) => Boolean(r.resetText));
  const geminiFallbackReset =
    !geminiHasInlineReset && record.metrics.resetInfo
      ? formatResetInfoWithExpiry(
          record.metrics.resetInfo,
          ['5h', 'weekly'],
          record.updatedAt,
          formatSegment,
          nowMs,
          locale
        )
      : null;

  const claudeHasInlineReset = claudeRings.some((r) => Boolean(r.resetText));
  const claudeFallbackReset =
    !claudeHasInlineReset && record.metrics.secondaryResetInfo
      ? formatResetInfoWithExpiry(
          record.metrics.secondaryResetInfo,
          ['5h', 'weekly'],
          record.updatedAt,
          formatSegment,
          nowMs,
          locale
        )
      : null;

  return (
    <CardShell
      {...props}
      icon={<Terminal className="h-4 w-4 text-violet-600 dark:text-violet-400" />}
      collapsedSummary={primaryText}
    >
      {/* 未同步 / 兜底 / 纯手动文本时展示摘要文案 */}
      {!hasGroupedBars && (
        <div>
          <p className="text-[13px] font-medium text-[#1d1d1f] dark:text-[#f5f5f7]">
            {primaryText}
          </p>
          {secondaryText && (
            <p className="mt-0.5 text-[11px] text-[#6e6e73] dark:text-[#8e8e93]">
              {secondaryText}
            </p>
          )}
        </div>
      )}

      {/* Gemini 自有模型分组：标题 + 精密双环仪表 */}
      {geminiRings.length > 0 && (
        <div className="space-y-2">
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-1.5">
              <span className="h-1.5 w-1.5 rounded-full bg-sky-500 dark:bg-sky-400" />
              <p className="text-[11.5px] font-semibold tracking-[-0.01em] text-[#1d1d1f] dark:text-[#f5f5f7]">
                {isEn ? 'Gemini Models' : 'Gemini 模型'}
              </p>
            </div>
            <span className="text-[10px] font-medium text-[#8e8e93] dark:text-[#636366]">
              {geminiRings.length === 2
                ? isEn
                  ? '5h · Weekly'
                  : '5h + 每周'
                : geminiRings[0].title}
            </span>
          </div>
          <QuotaRingGrid items={geminiRings} />
          {geminiFallbackReset && (
            <p
              className={`text-[11px] font-medium ${
                geminiFallbackReset.hasExpired
                  ? 'text-amber-600 dark:text-amber-400'
                  : 'text-indigo-600 dark:text-indigo-400'
              }`}
            >
              {geminiFallbackReset.text}
            </p>
          )}
        </div>
      )}

      {/* Claude / GPT 第三方模型分组：标题 + 精密双环仪表 */}
      {claudeRings.length > 0 && (
        <div
          className={`space-y-2 ${
            geminiRings.length > 0
              ? 'border-t border-black/[0.05] pt-2.5 dark:border-white/[0.07]'
              : ''
          }`}
        >
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-1.5">
              <span className="h-1.5 w-1.5 rounded-full bg-violet-500 dark:bg-violet-400" />
              <p className="text-[11.5px] font-semibold tracking-[-0.01em] text-[#1d1d1f] dark:text-[#f5f5f7]">
                {isEn ? 'Claude / GPT Models' : 'Claude / GPT 模型'}
              </p>
            </div>
            <span className="text-[10px] font-medium text-[#8e8e93] dark:text-[#636366]">
              {claudeRings.length === 2
                ? isEn
                  ? '5h · Weekly'
                  : '5h + 每周'
                : claudeRings[0].title}
            </span>
          </div>
          <QuotaRingGrid items={claudeRings} />
          {claudeFallbackReset && (
            <p
              className={`text-[11px] font-medium ${
                claudeFallbackReset.hasExpired
                  ? 'text-amber-600 dark:text-amber-400'
                  : 'text-indigo-600 dark:text-indigo-400'
              }`}
            >
              {claudeFallbackReset.text}
            </p>
          )}
        </div>
      )}
    </CardShell>
  );
}
