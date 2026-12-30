import type { ReactNode } from 'react';
import {
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  ChevronDown,
  ChevronRight,
  ExternalLink,
  Pencil,
  RefreshCw,
} from 'lucide-react';
import { localizeMetricText, useLocale } from '../../../shared/i18n';
import { hasExpiredResetWindow } from '../../../shared/pace';
import type { BenefitCatalogItem } from '../../../shared/plans';
import type { BenefitRecord } from '../../../shared/types';
import { formatRelativeTime } from '../../../shared/utils';

interface CardShellProps {
  icon: ReactNode;
  catalog: BenefitCatalogItem;
  record: BenefitRecord;
  collapsedSummary: string;
  collapsed: boolean;
  isSyncingThis: boolean;
  isGlobalSyncing: boolean;
  canMoveUp: boolean;
  canMoveDown: boolean;
  onToggleCollapse: () => void;
  onMoveUp: () => void;
  onMoveDown: () => void;
  onOpenSite: () => void;
  onRefreshSingle?: () => void;
  onCalibrate: () => void;
  children: ReactNode;
}

export function CardShell({
  icon,
  catalog,
  record,
  collapsedSummary,
  collapsed,
  isSyncingThis,
  isGlobalSyncing,
  canMoveUp,
  canMoveDown,
  onToggleCollapse,
  onMoveUp,
  onMoveDown,
  onOpenSite,
  onRefreshSingle,
  onCalibrate,
  children,
}: CardShellProps) {
  const locale = useLocale();
  const isEn = locale === 'en';
  const isUnauth = record.status === 'unauthenticated';
  const refreshFailed = record.status === 'fallback';
  const showingCachedMetrics = refreshFailed && record.source === 'auto';
  const nowMs = Date.now();
  const isSnapshotExpired =
    record.source === 'auto' &&
    record.status === 'synced' &&
    hasExpiredResetWindow(record, nowMs);

  const sourceBadge = isUnauth
    ? {
        text: isEn ? 'Signed out' : '未登录',
        cls: 'bg-rose-50 text-rose-700 dark:bg-rose-950/70 dark:text-rose-300',
      }
    : record.source === 'manual'
      ? {
          text: isEn ? 'Manual' : '手动校准',
          cls: 'bg-amber-50 text-amber-700 dark:bg-amber-950/70 dark:text-amber-300',
        }
      : refreshFailed
        ? {
            text: showingCachedMetrics
              ? isEn
                ? 'Failed · Cached'
                : '刷新失败 · 缓存'
              : isEn
                ? 'Sync failed'
                : '刷新失败',
            cls: 'bg-amber-50 text-amber-700 dark:bg-amber-950/70 dark:text-amber-300',
          }
        : record.source === 'auto' && record.status === 'synced'
          ? isSnapshotExpired
            ? {
                text: isEn ? 'Stale · Refresh' : '已过期 · 待刷新',
                cls: 'bg-amber-50 text-amber-700 dark:bg-amber-950/70 dark:text-amber-300',
              }
            : {
                text: isEn ? 'Synced' : '已同步',
                cls: 'bg-emerald-50 text-emerald-700 dark:bg-emerald-950/70 dark:text-emerald-300',
              }
          : {
              text: isEn ? 'Plan ref' : '套餐参考',
              cls: 'bg-slate-100 text-slate-600 dark:bg-slate-800 dark:text-slate-400',
            };

  return (
    <article className="group rounded-2xl border border-black/[0.06] bg-white p-3.5 shadow-[0_1px_3px_rgba(0,0,0,0.03)] transition duration-200 hover:border-black/[0.12] dark:border-white/[0.09] dark:bg-[#161618] dark:shadow-none dark:hover:border-white/[0.16]">
      <div className="flex items-start justify-between gap-2">
        <button
          type="button"
          onClick={onToggleCollapse}
          className="flex min-w-0 flex-1 items-center gap-2 text-left"
        >
          <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-black/[0.045] dark:bg-white/[0.08]">
            {icon}
          </span>
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-1.5">
              <h2 className="truncate text-[13px] font-semibold tracking-[-0.01em] text-[#1d1d1f] dark:text-[#f5f5f7]">
                {catalog.title}
              </h2>
              <span
                className={`shrink-0 rounded-full px-2 py-0.5 text-[10px] font-semibold ${sourceBadge.cls}`}
              >
                {sourceBadge.text}
              </span>
            </div>
            {collapsed && (
              <p className="mt-0.5 truncate text-[11px] text-[#6e6e73] dark:text-[#8e8e93]">
                {collapsedSummary}
              </p>
            )}
          </div>
          <span className="shrink-0 text-[#8e8e93]">
            {collapsed ? (
              <ChevronRight className="h-4 w-4" />
            ) : (
              <ChevronDown className="h-4 w-4" />
            )}
          </span>
        </button>

        <div className="flex shrink-0 items-center opacity-50 transition group-hover:opacity-100">
          <button
            type="button"
            disabled={!canMoveUp}
            onClick={onMoveUp}
            title={isEn ? 'Move card up' : '上移卡片'}
            className="rounded-md p-1 text-[#8e8e93] hover:bg-black/[0.05] hover:text-[#1d1d1f] active:scale-[0.94] disabled:opacity-25 dark:hover:bg-white/[0.08] dark:hover:text-[#f5f5f7]"
          >
            <ArrowUp className="h-3 w-3" />
          </button>
          <button
            type="button"
            disabled={!canMoveDown}
            onClick={onMoveDown}
            title={isEn ? 'Move card down' : '下移卡片'}
            className="rounded-md p-1 text-[#8e8e93] hover:bg-black/[0.05] hover:text-[#1d1d1f] active:scale-[0.94] disabled:opacity-25 dark:hover:bg-white/[0.08] dark:hover:text-[#f5f5f7]"
          >
            <ArrowDown className="h-3 w-3" />
          </button>
        </div>
      </div>

      {!collapsed && (
        <div className="mt-2.5 space-y-2 border-t border-black/[0.05] pt-2.5 dark:border-white/[0.07]">
          {isUnauth ? (
            <div className="flex items-start gap-2 rounded-lg bg-rose-50 px-2.5 py-2 text-xs text-rose-700 dark:bg-rose-950/50 dark:text-rose-300">
              <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
              <span>
                {localizeMetricText(record.message, locale) ||
                  (isEn ? 'Please sign in to Google in Chrome first' : '请先在 Chrome 登录 Google 账号')}
              </span>
            </div>
          ) : (
            <>
              {children}
              {refreshFailed && (
                <p className="text-[11px] text-amber-700 dark:text-amber-300">
                  {showingCachedMetrics &&
                    (isEn
                      ? 'Could not refresh; showing last synced result. '
                      : '本次未能更新，当前为上次同步结果。')}
                  {localizeMetricText(record.message, locale) || (isEn ? 'Please try again later.' : '请稍后重试。')}
                </p>
              )}
              {record.metrics.note && (
                <p className="rounded-md bg-slate-50 px-2 py-1 text-[11px] text-slate-600 dark:bg-slate-800/70 dark:text-slate-300">
                  {isEn ? 'Note: ' : '备注：'}
                  {record.metrics.note}
                </p>
              )}
            </>
          )}

          <div className="flex items-center justify-between pt-1">
            <span
              className={`text-[10px] ${
                isSnapshotExpired
                  ? 'font-medium text-amber-600 dark:text-amber-400'
                  : 'text-slate-400 dark:text-slate-500'
              }`}
            >
              {showingCachedMetrics
                ? isEn
                  ? 'Last synced: '
                  : '上次更新：'
                : isEn
                  ? 'Updated: '
                  : '更新：'}
              {formatRelativeTime(record.updatedAt, nowMs, locale)}
            </span>

            <div className="flex items-center gap-1">
              <button
                type="button"
                onClick={onCalibrate}
                title={isEn ? 'Manually calibrate or record usage' : '手动校准 / 记录用量'}
                className="inline-flex items-center gap-1 rounded-full px-2 py-1 text-[11px] text-[#6e6e73] transition duration-150 hover:bg-black/[0.05] hover:text-[#1d1d1f] active:scale-[0.95] dark:text-[#a1a1a6] dark:hover:bg-white/[0.08] dark:hover:text-[#f5f5f7]"
              >
                <Pencil className="h-3 w-3" />
                {isEn ? 'Edit' : '校准'}
              </button>

              {catalog.syncable && onRefreshSingle && (
                <button
                  type="button"
                  onClick={onRefreshSingle}
                  disabled={isGlobalSyncing}
                  title={isEn ? 'Silently refresh this platform' : '单独静默刷新此平台'}
                  className="inline-flex items-center gap-1 rounded-full px-2 py-1 text-[11px] text-[#6e6e73] transition duration-150 hover:bg-black/[0.05] hover:text-[#0071e3] active:scale-[0.95] disabled:opacity-40 dark:text-[#a1a1a6] dark:hover:bg-white/[0.08] dark:hover:text-[#2997ff]"
                >
                  <RefreshCw className={`h-3 w-3 ${isSyncingThis ? 'animate-spin' : ''}`} />
                  {isEn ? 'Sync' : '刷新'}
                </button>
              )}

              <button
                type="button"
                onClick={onOpenSite}
                className="inline-flex items-center gap-1 rounded-full bg-black/[0.05] px-2.5 py-1 text-[11px] font-medium text-[#1d1d1f] transition duration-150 hover:bg-[#0071e3]/10 hover:text-[#0071e3] active:scale-[0.95] dark:bg-white/[0.09] dark:text-[#f5f5f7] dark:hover:bg-[#2997ff]/15 dark:hover:text-[#2997ff]"
              >
                {isEn ? 'Open' : '直达'}
                <ExternalLink className="h-3 w-3" />
              </button>
            </div>
          </div>
        </div>
      )}
    </article>
  );
}
