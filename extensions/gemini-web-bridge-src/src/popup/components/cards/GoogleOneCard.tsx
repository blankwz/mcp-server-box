import { Cloud } from 'lucide-react';
import { localizeMetricText, useLocale } from '../../../shared/i18n';
import { CardShell } from './CardShell';
import { UsageBar } from './UsageBar';
import type { PlatformCardProps } from './types';

export function GoogleOneCard(props: PlatformCardProps) {
  const { planMeta, record, daysUntilReset } = props;
  const locale = useLocale();
  const isEn = locale === 'en';
  const primaryText = localizeMetricText(record.metrics.primaryText, locale) || planMeta.defaultSummary;
  const secondaryText = localizeMetricText(record.metrics.secondaryText, locale) || planMeta.defaultSecondary;
  const resetInfo = localizeMetricText(record.metrics.resetInfo, locale);

  return (
    <CardShell
      {...props}
      icon={<Cloud className="h-4 w-4 text-blue-600 dark:text-blue-400" />}
      collapsedSummary={primaryText}
    >
      <div>
        <p className="text-[13px] font-medium text-slate-800 dark:text-slate-100">
          {primaryText}
        </p>
        {secondaryText && (
          <p className="mt-0.5 text-[11px] text-slate-500 dark:text-slate-400">
            {secondaryText}
          </p>
        )}
      </div>

      {typeof record.metrics.percent === 'number' && (
        <UsageBar
          label={isEn ? 'Storage Usage' : '云盘空间占比'}
          percent={record.metrics.percent}
        />
      )}

      {typeof record.metrics.secondaryPercent === 'number' && (
        <UsageBar
          label={isEn ? 'Monthly AI Credits Used' : '本月 AI Credits 消耗'}
          percent={record.metrics.secondaryPercent}
          monthlyReset
          daysUntilReset={daysUntilReset}
        />
      )}

      {resetInfo && (
        <p className="text-[11px] font-medium text-indigo-600 dark:text-indigo-400">
          {resetInfo}
        </p>
      )}

      {typeof record.metrics.percent !== 'number' && record.source !== 'manual' && (
        <p className="text-[11px] text-slate-400 dark:text-slate-500">
          {isEn
            ? 'Click Sync to fetch Google One storage usage, or Edit to enter manually.'
            : '点击「刷新」从 Google One 存储页同步已用 GB 占比，或点击「校准」手动填入。'}
        </p>
      )}
    </CardShell>
  );
}
