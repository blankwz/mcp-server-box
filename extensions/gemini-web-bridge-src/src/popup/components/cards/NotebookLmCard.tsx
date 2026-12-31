import { BookOpen } from 'lucide-react';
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

export function NotebookLmCard(props: PlatformCardProps) {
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
      const dailyWindow = inspectResetWindow(
        record.metrics.resetInfo,
        'daily',
        record.updatedAt,
        nowMs
      );
      const dailyReset = getWindowResetDisplay(
        record.metrics.resetInfo,
        'daily',
        record.updatedAt,
        formatSeg,
        nowMs,
        locale
      );
      rings.push({
        title: isEn ? 'Daily Quota' : '每日用量',
        percent: record.metrics.percent,
        pace: computeUsagePace(
          record.metrics.percent,
          record.metrics.resetInfo,
          'daily',
          record.updatedAt,
          nowMs
        ),
        paceExpired: Boolean(dailyWindow?.expired),
        resetText: dailyReset?.text ?? null,
        resetExpired: Boolean(dailyReset?.expired),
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
          ['daily', 'weekly'],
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
      icon={<BookOpen className="h-4 w-4 text-emerald-600 dark:text-emerald-400" />}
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
          label={isEn ? 'Manual Usage' : '手动记录占比'}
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
