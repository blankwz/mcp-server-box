import { Sparkles } from 'lucide-react';
import { localizeMetricText, useLocale } from '../../../shared/i18n';
import {
  computeUsagePace,
  formatResetInfoWithExpiry,
  getWindowResetDisplay,
  inspectResetWindow,
} from '../../../shared/pace';
import { CardShell } from './CardShell';
import { QuotaRingGrid, UsageBar, type QuotaRingTileProps } from './UsageBar';
import type { PlatformCardProps } from './types';

function stripRedundantPercentSuffix(text: string): string {
  return text
    .replace(/\s*[·•]\s*(?:当前已用|Current)\s*\d{1,3}%.*$/i, '')
    .trim();
}

export function GeminiCard(props: PlatformCardProps) {
  const { planMeta, record } = props;
  const locale = useLocale();
  const isEn = locale === 'en';
  const primaryText =
    localizeMetricText(record.metrics.primaryText, locale) || planMeta.defaultSummary;
  const secondaryText =
    localizeMetricText(record.metrics.secondaryText, locale) || planMeta.defaultSecondary;
  const nowMs = Date.now();
  const formatSeg = (seg: string) => localizeMetricText(seg, locale) ?? seg;

  const isManualSingle =
    record.source === 'manual' &&
    typeof record.metrics.percent === 'number' &&
    typeof record.metrics.secondaryPercent !== 'number';

  const rings: QuotaRingTileProps[] = [];
  if (!isManualSingle) {
    if (typeof record.metrics.percent === 'number') {
      const fiveHourWindow = inspectResetWindow(
        record.metrics.resetInfo,
        '5h',
        record.updatedAt,
        nowMs
      );
      const fiveHourReset = getWindowResetDisplay(
        record.metrics.resetInfo,
        '5h',
        record.updatedAt,
        formatSeg,
        nowMs,
        locale
      );
      rings.push({
        title: isEn ? '5h Window' : '5h 窗口',
        percent: record.metrics.percent,
        pace: computeUsagePace(
          record.metrics.percent,
          record.metrics.resetInfo,
          '5h',
          record.updatedAt,
          nowMs
        ),
        paceExpired: Boolean(fiveHourWindow?.expired),
        resetText: fiveHourReset?.text ?? null,
        resetExpired: Boolean(fiveHourReset?.expired),
      });
    }
    if (typeof record.metrics.secondaryPercent === 'number') {
      const weeklyWindow = inspectResetWindow(
        record.metrics.resetInfo,
        'weekly',
        record.updatedAt,
        nowMs
      );
      const weeklyReset = getWindowResetDisplay(
        record.metrics.resetInfo,
        'weekly',
        record.updatedAt,
        formatSeg,
        nowMs,
        locale
      );
      rings.push({
        title: isEn ? 'Weekly Limit' : '每周限额',
        percent: record.metrics.secondaryPercent,
        pace: computeUsagePace(
          record.metrics.secondaryPercent,
          record.metrics.resetInfo,
          'weekly',
          record.updatedAt,
          nowMs
        ),
        paceExpired: Boolean(weeklyWindow?.expired),
        resetText: weeklyReset?.text ?? null,
        resetExpired: Boolean(weeklyReset?.expired),
      });
    }
  }

  const hasInlineReset = rings.some((r) => Boolean(r.resetText));
  const fallbackReset =
    !hasInlineReset && record.metrics.resetInfo
      ? formatResetInfoWithExpiry(
          record.metrics.resetInfo,
          ['5h', 'weekly'],
          record.updatedAt,
          formatSeg,
          nowMs,
          locale
        )
      : null;

  const expandedTitle =
    rings.length > 0 ? stripRedundantPercentSuffix(primaryText) || primaryText : primaryText;

  return (
    <CardShell
      {...props}
      icon={<Sparkles className="h-4 w-4 text-sky-600 dark:text-sky-400" />}
      collapsedSummary={primaryText}
    >
      <div>
        <p className="text-[12.5px] font-medium text-[#1d1d1f] dark:text-[#f5f5f7]">
          {expandedTitle}
        </p>
        {secondaryText && (
          <p className="mt-0.5 text-[11px] text-[#6e6e73] dark:text-[#8e8e93]">
            {secondaryText}
          </p>
        )}
      </div>

      {rings.length > 0 && <QuotaRingGrid items={rings} />}

      {isManualSingle && typeof record.metrics.percent === 'number' && (
        <UsageBar
          label={isEn ? 'Manual Usage' : '手动记录用量占比'}
          percent={record.metrics.percent}
        />
      )}

      {fallbackReset && (
        <p
          className={`text-[11px] font-medium ${
            fallbackReset.hasExpired
              ? 'text-amber-600 dark:text-amber-400'
              : 'text-indigo-600 dark:text-indigo-400'
          }`}
        >
          {fallbackReset.text}
        </p>
      )}
    </CardShell>
  );
}
