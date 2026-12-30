import { Terminal } from 'lucide-react';
import { localizeMetricText, useLocale, type Locale } from '../../../shared/i18n';
import {
  computeUsagePace,
  formatResetInfoWithExpiry,
  inspectResetWindow,
} from '../../../shared/pace';
import { CardShell } from './CardShell';
import { UsageBar } from './UsageBar';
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
  const primaryText = localizeMetricText(record.metrics.primaryText, locale) || planMeta.defaultSummary;
  const secondaryText = localizeMetricText(record.metrics.secondaryText, locale) || planMeta.defaultSecondary;
  const extraBars =
    record.metrics.extraBars && record.metrics.extraBars.length > 0
      ? record.metrics.extraBars
      : parseClaudeBarsFallback(record.metrics.secondaryText);
  const hasGeminiBars =
    typeof record.metrics.percent === 'number' ||
    typeof record.metrics.secondaryPercent === 'number';
  const hasGroupedBars = hasGeminiBars || extraBars.length > 0;
  const nowMs = Date.now();
  const gemini5hWindow = inspectResetWindow(record.metrics.resetInfo, '5h', record.updatedAt, nowMs);
  const geminiWeeklyWindow = inspectResetWindow(
    record.metrics.resetInfo,
    'weekly',
    record.updatedAt,
    nowMs
  );
  const geminiResetDisplay = record.metrics.resetInfo
    ? formatResetInfoWithExpiry(
        record.metrics.resetInfo,
        ['5h', 'weekly'],
        record.updatedAt,
        (seg) => formatAntigravityReset(seg, locale),
        nowMs,
        locale
      )
    : null;
  const claudeResetDisplay = record.metrics.secondaryResetInfo
    ? formatResetInfoWithExpiry(
        record.metrics.secondaryResetInfo,
        ['5h', 'weekly'],
        record.updatedAt,
        (seg) => formatAntigravityReset(seg, locale),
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
          <p className="text-[13px] font-medium text-slate-800 dark:text-slate-100">
            {primaryText}
          </p>
          {secondaryText && (
            <p className="mt-0.5 text-[11px] text-slate-500 dark:text-slate-400">
              {secondaryText}
            </p>
          )}
        </div>
      )}

      {/* Gemini 自有模型分组：标题 + 进度条 + 对应重置倒计时 */}
      {hasGeminiBars && (
        <div className="space-y-1.5">
          <p className="text-xs font-semibold text-slate-800 dark:text-slate-100">
            {isEn ? 'Gemini Models' : 'Gemini 模型'}
          </p>
          {typeof record.metrics.percent === 'number' && (
            <UsageBar
              label={isEn ? '5h Window Used' : '5 小时窗口已用'}
              percent={record.metrics.percent}
              pace={computeUsagePace(
                record.metrics.percent,
                record.metrics.resetInfo,
                '5h',
                record.updatedAt,
                nowMs
              )}
              paceExpired={Boolean(gemini5hWindow?.expired)}
            />
          )}
          {typeof record.metrics.secondaryPercent === 'number' && (
            <UsageBar
              label={isEn ? 'Weekly Limit Used' : '每周限额已用'}
              percent={record.metrics.secondaryPercent}
              pace={computeUsagePace(
                record.metrics.secondaryPercent,
                record.metrics.resetInfo,
                'weekly',
                record.updatedAt,
                nowMs
              )}
              paceExpired={Boolean(geminiWeeklyWindow?.expired)}
            />
          )}
          {geminiResetDisplay && (
            <p
              className={`pt-0.5 text-[11px] font-medium ${
                geminiResetDisplay.hasExpired
                  ? 'text-amber-600 dark:text-amber-400'
                  : 'text-indigo-600 dark:text-indigo-400'
              }`}
            >
              {geminiResetDisplay.text}
            </p>
          )}
        </div>
      )}

      {/* Claude / GPT 第三方模型分组：标题 + 进度条 + 对应重置倒计时 */}
      {extraBars.length > 0 && (
        <div
          className={`space-y-1.5 ${hasGeminiBars ? 'border-t border-slate-100 pt-2.5 dark:border-slate-800/80' : ''}`}
        >
          <p className="text-xs font-semibold text-slate-800 dark:text-slate-100">
            {isEn ? 'Claude / GPT Models' : 'Claude / GPT 模型'}
          </p>
          {extraBars.map((bar) => {
            const clean = stripGroupPrefix(bar.label);
            const kind = /每周|weekly/i.test(clean) ? 'weekly' : '5h';
            const displayBarLabel = isEn
              ? kind === 'weekly'
                ? 'Weekly Limit Used'
                : '5h Window Used'
              : clean;
            const barWindow = inspectResetWindow(
              record.metrics.secondaryResetInfo,
              kind,
              record.updatedAt,
              nowMs
            );
            return (
              <UsageBar
                key={bar.label}
                label={displayBarLabel}
                percent={bar.percent}
                pace={computeUsagePace(
                  bar.percent,
                  record.metrics.secondaryResetInfo,
                  kind,
                  record.updatedAt,
                  nowMs
                )}
                paceExpired={Boolean(barWindow?.expired)}
              />
            );
          })}
          {claudeResetDisplay && (
            <p
              className={`pt-0.5 text-[11px] font-medium ${
                claudeResetDisplay.hasExpired
                  ? 'text-amber-600 dark:text-amber-400'
                  : 'text-indigo-600 dark:text-indigo-400'
              }`}
            >
              {claudeResetDisplay.text}
            </p>
          )}
        </div>
      )}
    </CardShell>
  );
}
