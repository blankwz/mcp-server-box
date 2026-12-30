import { useEffect, useRef, useState } from 'react';
import {
  Bug,
  Check,
  Download,
  RotateCcw,
  ShieldCheck,
  Trash2,
  Upload,
} from 'lucide-react';
import { localizeMetricText, useLocale } from '../../shared/i18n';
import { DEFAULT_CARD_ORDER, getPlanList } from '../../shared/plans';
import {
  clearAllCache,
  exportBackupJson,
  importBackupJson,
} from '../../shared/storage';
import type {
  HubStorageState,
  LanguageMode,
  PlanId,
  ProgressBarMode,
  ThemeMode,
  UserSettings,
} from '../../shared/types';

interface SettingsViewProps {
  state: HubStorageState;
  onUpdateSettings: (patch: Partial<UserSettings>) => Promise<void>;
  onStateReplaced: (next: HubStorageState) => void;
}

export function SettingsView({
  state,
  onUpdateSettings,
  onStateReplaced,
}: SettingsViewProps) {
  const locale = useLocale();
  const isEn = locale === 'en';
  const planList = getPlanList(locale);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const noticeTimerRef = useRef<number | null>(null);
  const feedbackTimerRef = useRef<number | null>(null);
  const confirmTimerRef = useRef<number | null>(null);
  const [notice, setNotice] = useState<{ type: 'ok' | 'err'; text: string } | null>(null);
  const [doneAction, setDoneAction] = useState<string | null>(null);
  const [confirmClear, setConfirmClear] = useState(false);

  useEffect(() => {
    return () => {
      if (noticeTimerRef.current !== null) window.clearTimeout(noticeTimerRef.current);
      if (feedbackTimerRef.current !== null) window.clearTimeout(feedbackTimerRef.current);
      if (confirmTimerRef.current !== null) window.clearTimeout(confirmTimerRef.current);
    };
  }, []);

  const flashDone = (key: string) => {
    setDoneAction(key);
    if (feedbackTimerRef.current !== null) {
      window.clearTimeout(feedbackTimerRef.current);
    }
    feedbackTimerRef.current = window.setTimeout(() => {
      setDoneAction((curr) => (curr === key ? null : curr));
    }, 2000);
  };

  const showNotice = (type: 'ok' | 'err', text: string) => {
    setNotice({ type, text });
    if (noticeTimerRef.current !== null) {
      window.clearTimeout(noticeTimerRef.current);
    }
    noticeTimerRef.current = window.setTimeout(() => setNotice(null), 3200);
  };

  const handleExport = async () => {
    try {
      const json = await exportBackupJson();
      const blob = new Blob([json], { type: 'application/json;charset=utf-8' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      const today = new Date().toISOString().slice(0, 10);
      a.href = url;
      a.download = `mcpbox-ai-hub-backup-${today}.json`;
      a.click();
      URL.revokeObjectURL(url);
      flashDone('export_json');
      showNotice(
        'ok',
        isEn
          ? 'Exported local JSON backup (excludes credentials & account labels)'
          : '已导出本地 JSON 备份（不含凭据与账号信息）'
      );
    } catch {
      showNotice('err', isEn ? 'Failed to export backup' : '导出备份失败');
    }
  };

  const handleImportFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    try {
      const text = await file.text();
      const next = await importBackupJson(text);
      onStateReplaced(next);
      showNotice('ok', isEn ? 'Backup imported and restored' : '备份已导入并恢复');
    } catch {
      showNotice(
        'err',
        isEn
          ? 'Import failed: please select a valid JSON backup'
          : '导入失败：请确认选择的是合法的 JSON 备份文件'
      );
    } finally {
      e.target.value = '';
    }
  };

  const handleClearCache = async () => {
    if (!confirmClear) {
      setConfirmClear(true);
      if (confirmTimerRef.current !== null) window.clearTimeout(confirmTimerRef.current);
      confirmTimerRef.current = window.setTimeout(() => {
        confirmTimerRef.current = null;
        setConfirmClear(false);
      }, 5000);
      return;
    }
    const fresh = await clearAllCache();
    onStateReplaced(fresh);
    setConfirmClear(false);
    showNotice(
      'ok',
      isEn
        ? 'Cleared all local quota cache and reset settings'
        : '已清空全部本地额度缓存并重置设置'
    );
  };

  const handleCopyDiagnostics = async () => {
    try {
      const report = Object.values(state.benefits)
        .filter((b) => b.debugInfo)
        .map((b) => ({
          id: b.id,
          status: b.status,
          host: b.debugInfo?.host,
          reason: b.debugInfo?.reason,
        }));
      await navigator.clipboard.writeText(JSON.stringify(report, null, 2));
      flashDone('copy_diag');
      showNotice(
        'ok',
        isEn
          ? 'Copied sanitized diagnostics (hosts & status codes only)'
          : '已复制脱敏诊断摘要（仅含站点域名与状态码，不含个人信息）'
      );
    } catch {
      showNotice('err', isEn ? 'Failed to copy diagnostics' : '复制诊断信息失败');
    }
  };

  return (
    <div className="space-y-3 p-4 pb-12">
      {notice && (
        <div
          role="status"
          aria-live="polite"
          className={`fixed bottom-3 left-3 right-3 z-50 flex items-center gap-2 rounded-xl border px-3 py-2 text-xs font-medium shadow-lg backdrop-blur-md transition-all ${
            notice.type === 'ok'
              ? 'border-emerald-200 bg-emerald-50/95 text-emerald-800 dark:border-emerald-800 dark:bg-emerald-950/95 dark:text-emerald-200'
              : 'border-rose-200 bg-rose-50/95 text-rose-800 dark:border-rose-800 dark:bg-rose-950/95 dark:text-rose-200'
          }`}
        >
          <span className="min-w-0 flex-1 break-all">{notice.text}</span>
        </div>
      )}

      {/* 当前已识别账号（只读展示） */}
      {state.planDetection.detectedAccountLabel && (
        <section className="rounded-xl border border-slate-200/90 bg-white p-3.5 dark:border-slate-800 dark:bg-slate-900">
          <h2 className="text-xs font-semibold text-slate-900 dark:text-slate-100">
            {isEn ? 'Signed-in Google Account' : '当前已登录 Google 账号'}
          </h2>
          <p className="mt-1 text-xs font-medium text-indigo-600 dark:text-indigo-400">
            {state.planDetection.detectedAccountLabel}
          </p>
        </section>
      )}

      {/* 低频定时自动同步 */}
      <section className="rounded-xl border border-slate-200/90 bg-white p-3.5 dark:border-slate-800 dark:bg-slate-900">
        <div className="flex items-center justify-between gap-2">
          <div>
            <h2 className="text-xs font-semibold text-slate-900 dark:text-slate-100">
              {isEn ? 'Scheduled Background Sync' : '定时后台自动同步'}
            </h2>
            <p className="mt-0.5 text-[11px] text-slate-500 dark:text-slate-400">
              {isEn
                ? 'Low-frequency cache refresh (min 1h) for instant popup load'
                : '低频自动刷新缓存（最低 1 小时，打开面板即可秒看数据）'}
            </p>
          </div>
          <select
            value={state.settings.autoSyncIntervalMinutes}
            onChange={(e) =>
              void onUpdateSettings({ autoSyncIntervalMinutes: Number(e.target.value) })
            }
            className="shrink-0 rounded-lg border border-slate-200 bg-slate-50 px-2 py-1 text-xs text-slate-900 outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-100"
          >
            <option value={0}>{isEn ? 'Off (manual only)' : '关闭（仅手动）'}</option>
            <option value={60}>{isEn ? 'Every 1h (rec.)' : '每 1 小时（推荐）'}</option>
            <option value={120}>{isEn ? 'Every 2h' : '每 2 小时'}</option>
            <option value={240}>{isEn ? 'Every 4h' : '每 4 小时'}</option>
            <option value={360}>{isEn ? 'Every 6h' : '每 6 小时'}</option>
            <option value={720}>{isEn ? 'Every 12h' : '每 12 小时'}</option>
          </select>
        </div>
      </section>

      {/* 套餐与重置日兜底 */}
      <section className="space-y-3 rounded-xl border border-slate-200/90 bg-white p-3.5 dark:border-slate-800 dark:bg-slate-900">
        <div>
          <h2 className="text-xs font-semibold text-slate-900 dark:text-slate-100">
            {isEn ? 'Subscription Plan Override' : '订阅套餐手动兜底'}
          </h2>
          <p className="mt-0.5 text-[11px] text-slate-500 dark:text-slate-400">
            {isEn ? (
              <>
                Auto-detected from Google One (detected:{' '}
                {localizeMetricText(state.planDetection.detectedPlanRawName, locale) || 'none'}).
                Override manually if needed:
              </>
            ) : (
              <>
                默认从 Google One 自动识别（当前识别结果：
                {state.planDetection.detectedPlanRawName || '尚未识别'}）。若识别不准可手动指定：
              </>
            )}
          </p>
          <select
            value={state.settings.manualPlanOverride ?? 'auto'}
            onChange={(e) => {
              const val = e.target.value;
              void onUpdateSettings({
                manualPlanOverride: val === 'auto' ? null : (val as PlanId),
              });
            }}
            className="mt-2 w-full rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs text-slate-900 outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-100"
          >
            <option value="auto">{isEn ? 'Auto-detect (Recommended)' : '跟随自动识别（推荐）'}</option>
            {planList.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name} — {p.monthlyPriceHint}
              </option>
            ))}
          </select>
        </div>

        <div className="border-t border-slate-100 pt-3 dark:border-slate-800">
          <div className="flex items-center justify-between">
            <label className="text-xs font-semibold text-slate-900 dark:text-slate-100">
              {isEn ? 'Monthly Reset Day (Override)' : '每月额度重置日（兜底）'}
            </label>
            <select
              value={state.settings.manualResetDay ?? 'auto'}
              onChange={(e) => {
                const val = e.target.value;
                void onUpdateSettings({
                  manualResetDay: val === 'auto' ? null : Number(val),
                });
              }}
              className="rounded-lg border border-slate-200 bg-slate-50 px-2 py-1 text-xs text-slate-900 outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-100"
            >
              <option value="auto">{isEn ? 'Auto' : '自动识别'}</option>
              {Array.from({ length: 31 }, (_, i) => i + 1).map((d) => (
                <option key={d} value={d}>
                  {isEn ? `Day ${d}` : `每月 ${d} 日`}
                </option>
              ))}
            </select>
          </div>

          <label className="mt-2.5 flex cursor-pointer items-center justify-between text-xs text-slate-700 dark:text-slate-300">
            <span>
              {isEn
                ? 'Monthly anti-waste alert (≤ 5d before reset)'
                : '开启月度防浪费提醒（距重置 ≤ 5 天）'}
            </span>
            <input
              type="checkbox"
              checked={state.settings.wasteAlertEnabled}
              onChange={(e) =>
                void onUpdateSettings({ wasteAlertEnabled: e.target.checked })
              }
              className="h-4 w-4 rounded border-slate-300 text-indigo-600 focus:ring-indigo-500"
            />
          </label>
        </div>
      </section>

      {/* 外观与语言设置 */}
      <section className="space-y-2.5 rounded-xl border border-slate-200/90 bg-white p-3.5 dark:border-slate-800 dark:bg-slate-900">
        <div className="flex items-center justify-between">
          <span className="text-xs font-semibold text-slate-900 dark:text-slate-100">
            {isEn ? 'Language' : '界面语言'}
          </span>
          <div className="inline-flex rounded-lg bg-slate-100 p-0.5 dark:bg-slate-800">
            {(
              [
                ['system', isEn ? 'Auto' : '跟随系统'],
                ['zh', '中文'],
                ['en', 'EN'],
              ] as [LanguageMode, string][]
            ).map(([mode, label]) => (
              <button
                key={mode}
                type="button"
                onClick={() => void onUpdateSettings({ language: mode })}
                className={`rounded-md px-2.5 py-1 text-[11px] font-medium transition ${
                  state.settings.language === mode
                    ? 'bg-white text-indigo-600 shadow-sm dark:bg-slate-700 dark:text-indigo-300'
                    : 'text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-slate-200'
                }`}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        <div className="flex items-center justify-between border-t border-slate-100 pt-2.5 dark:border-slate-800">
          <span className="text-xs font-semibold text-slate-900 dark:text-slate-100">
            {isEn ? 'Theme' : '外观主题'}
          </span>
          <div className="inline-flex rounded-lg bg-slate-100 p-0.5 dark:bg-slate-800">
            {(
              [
                ['system', isEn ? 'System' : '跟随系统'],
                ['light', isEn ? 'Light' : '浅色'],
                ['dark', isEn ? 'Dark' : '深色'],
              ] as [ThemeMode, string][]
            ).map(([mode, label]) => (
              <button
                key={mode}
                type="button"
                onClick={() => void onUpdateSettings({ theme: mode })}
                className={`rounded-md px-2.5 py-1 text-[11px] font-medium transition ${
                  state.settings.theme === mode
                    ? 'bg-white text-indigo-600 shadow-sm dark:bg-slate-700 dark:text-indigo-300'
                    : 'text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-slate-200'
                }`}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        <div className="flex items-center justify-between border-t border-slate-100 pt-2.5 dark:border-slate-800">
          <span className="text-xs font-semibold text-slate-900 dark:text-slate-100">
            {isEn ? 'Progress Bar' : '进度条展示'}
          </span>
          <div className="inline-flex rounded-lg bg-slate-100 p-0.5 dark:bg-slate-800">
            {(
              [
                ['remaining', isEn ? 'Remaining' : '按剩余量'],
                ['used', isEn ? 'Used' : '按使用量'],
              ] as [ProgressBarMode, string][]
            ).map(([mode, label]) => (
              <button
                key={mode}
                type="button"
                onClick={() => void onUpdateSettings({ progressBarMode: mode })}
                className={`rounded-md px-2.5 py-1 text-[11px] font-medium transition ${
                  state.settings.progressBarMode === mode
                    ? 'bg-white text-indigo-600 shadow-sm dark:bg-slate-700 dark:text-indigo-300'
                    : 'text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-slate-200'
                }`}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        <div className="flex items-center justify-between border-t border-slate-100 pt-2.5 dark:border-slate-800">
          <div>
            <span className="text-xs font-semibold text-slate-900 dark:text-slate-100">
              {isEn ? 'Usage Pace Marker' : '显示用量节奏'}
            </span>
            <p className="mt-0.5 text-[11px] text-slate-500 dark:text-slate-400">
              {isEn
                ? 'Compare usage against linear time pace to highlight reserve or ahead'
                : '按重置周期对比线性消耗进度，标记预留与透支比例'}
            </p>
          </div>
          <input
            type="checkbox"
            checked={state.settings.showUsagePace}
            onChange={(e) =>
              void onUpdateSettings({ showUsagePace: e.target.checked })
            }
            className="h-4 w-4 shrink-0 cursor-pointer rounded border-slate-300 text-indigo-600 focus:ring-indigo-500"
          />
        </div>

        <div className="flex items-center justify-between border-t border-slate-100 pt-2.5 dark:border-slate-800">
          <span className="text-xs text-slate-600 dark:text-slate-400">
            {isEn ? 'Card order & collapse' : '卡片顺序与折叠状态'}
          </span>
          <button
            type="button"
            onClick={() => {
              void onUpdateSettings({
                cardOrder: [...DEFAULT_CARD_ORDER],
                collapsedCards: ['ecosystem'],
              });
              flashDone('reset_order');
              showNotice('ok', isEn ? 'Default card order restored' : '已恢复默认卡片顺序');
            }}
            className={`inline-flex cursor-pointer items-center gap-1 rounded-md px-2 py-1 text-[11px] font-medium transition active:scale-[0.97] ${
              doneAction === 'reset_order'
                ? 'bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300'
                : 'text-slate-600 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800'
            }`}
          >
            {doneAction === 'reset_order' ? (
              <>
                <Check className="h-3 w-3" />
                {isEn ? 'Restored' : '已恢复默认'}
              </>
            ) : (
              <>
                <RotateCcw className="h-3 w-3" />
                {isEn ? 'Reset' : '恢复默认'}
              </>
            )}
          </button>
        </div>
      </section>

      {/* 数据备份与清理 */}
      <section className="space-y-2.5 rounded-xl border border-slate-200/90 bg-white p-3.5 dark:border-slate-800 dark:bg-slate-900">
        <h2 className="text-xs font-semibold text-slate-900 dark:text-slate-100">
          {isEn ? 'Local Backup & Cleanup' : '本地数据备份与清理'}
        </h2>
        <div className="grid grid-cols-2 gap-2">
          <button
            type="button"
            onClick={() => void handleExport()}
            className={`inline-flex cursor-pointer items-center justify-center gap-1.5 rounded-lg border px-3 py-2 text-xs font-medium transition active:scale-[0.98] ${
              doneAction === 'export_json'
                ? 'border-emerald-300 bg-emerald-50 text-emerald-700 dark:border-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300'
                : 'border-slate-200 bg-slate-50 text-slate-700 hover:border-indigo-300 hover:bg-indigo-50/60 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200'
            }`}
          >
            {doneAction === 'export_json' ? (
              <>
                <Check className="h-3.5 w-3.5" />
                {isEn ? 'Exported' : '已导出'}
              </>
            ) : (
              <>
                <Download className="h-3.5 w-3.5" />
                {isEn ? 'Export JSON' : '导出 JSON'}
              </>
            )}
          </button>
          <button
            type="button"
            onClick={() => fileInputRef.current?.click()}
            className="inline-flex cursor-pointer items-center justify-center gap-1.5 rounded-lg border border-slate-200 bg-slate-50 px-3 py-2 text-xs font-medium text-slate-700 transition hover:border-indigo-300 hover:bg-indigo-50/60 active:scale-[0.98] dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200"
          >
            <Upload className="h-3.5 w-3.5" />
            {isEn ? 'Import JSON' : '导入 JSON'}
          </button>
          <input
            ref={fileInputRef}
            type="file"
            accept="application/json,.json"
            onChange={(e) => void handleImportFile(e)}
            className="hidden"
          />
        </div>

        <button
          type="button"
          onClick={() => void handleCopyDiagnostics()}
          className={`flex w-full cursor-pointer items-center justify-center gap-1.5 rounded-lg border px-3 py-2 text-xs font-medium transition active:scale-[0.98] ${
            doneAction === 'copy_diag'
              ? 'border-emerald-300 bg-emerald-50 text-emerald-700 dark:border-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300'
              : 'border-slate-200 bg-slate-50 text-slate-700 hover:border-indigo-300 hover:bg-indigo-50/60 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200'
          }`}
        >
          {doneAction === 'copy_diag' ? (
            <>
              <Check className="h-3.5 w-3.5" />
              {isEn ? 'Copied Sanitized Diagnostics' : '已复制脱敏诊断摘要'}
            </>
          ) : (
            <>
              <Bug className="h-3.5 w-3.5" />
              {isEn
                ? 'Copy Sanitized Sync Diagnostics'
                : '复制脱敏同步诊断摘要（排查未抓到数值）'}
            </>
          )}
        </button>

        <button
          type="button"
          onClick={() => void handleClearCache()}
          className={`flex w-full items-center justify-center gap-1.5 rounded-lg px-3 py-2 text-xs font-medium transition ${
            confirmClear
              ? 'bg-rose-600 text-white hover:bg-rose-700'
              : 'border border-rose-200 bg-rose-50/60 text-rose-700 hover:bg-rose-100/70 dark:border-rose-900 dark:bg-rose-950/40 dark:text-rose-300'
          }`}
        >
          <Trash2 className="h-3.5 w-3.5" />
          {confirmClear
            ? isEn
              ? 'Click again to confirm: clear all local cache'
              : '再次点击确认：清空全部本地缓存'
            : isEn
              ? 'Clear All Local Cache'
              : '一键清空全部本地缓存'}
        </button>
      </section>

      {/* 隐私声明 */}
      <div className="flex items-start gap-2 rounded-xl bg-emerald-50/70 p-3 text-[11px] leading-relaxed text-emerald-800 dark:bg-emerald-950/30 dark:text-emerald-300">
        <ShieldCheck className="mt-0.5 h-4 w-4 shrink-0" />
        <p>
          {isEn ? (
            <>
              mcp-server-box Gemini Bridge &amp; AI Hub runs 100% locally in your browser. It only
              connects to your loopback mcp-server-box instance and never uploads account or quota
              data to any third-party server. All data stays in{' '}
              <code className="mx-0.5 rounded bg-emerald-100 px-1 py-0.5 dark:bg-emerald-900/60">
                chrome.storage.local
              </code>
              .
            </>
          ) : (
            <>
              mcp-server-box 插件完全在您的浏览器本地运行，仅与本机环回 mcp-server-box 通信，绝不上传任何账号、Cookie 或用量数据至第三方服务器，所有缓存仅保存在{' '}
              <code className="mx-0.5 rounded bg-emerald-100 px-1 py-0.5 dark:bg-emerald-900/60">
                chrome.storage.local
              </code>
              。
            </>
          )}
        </p>
      </div>
    </div>
  );
}
