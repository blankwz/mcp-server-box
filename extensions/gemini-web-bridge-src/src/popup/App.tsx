import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { BellRing } from 'lucide-react';
import { LocaleContext, resolveLocale } from '../shared/i18n';
import { getBenefitCatalog, getPlanDefinition } from '../shared/plans';
import {
  createInitialState,
  isSyncProgressStale,
  loadState,
  normalizeState,
  saveManualCalibration,
  STORAGE_KEY,
  updateSettings,
} from '../shared/storage';
import type {
  BenefitId,
  BenefitMetrics,
  BridgeStatusResponse,
  HubStorageState,
  RuntimeMessage,
  RuntimeResponse,
  SyncableBenefitId,
  ThemeMode,
  UserSettings,
} from '../shared/types';
import {
  buildAccountUrl,
  formatCooldown,
  getActivePlanId,
  getActiveResetDay,
  getDaysUntilReset,
  WASTE_ALERT_DAYS_THRESHOLD,
} from '../shared/utils';
import { BridgeView } from './components/BridgeView';
import { CalibrateModal } from './components/CalibrateModal';
import { EcosystemCard } from './components/EcosystemCard';
import { Header, type PopupView } from './components/Header';
import { SettingsView } from './components/SettingsView';
import { PLATFORM_CARD_REGISTRY } from './components/cards';
import {
  ProgressBarModeContext,
  ShowUsagePaceContext,
} from './components/cards/UsageBar';

const hasExtensionRuntime =
  typeof chrome !== 'undefined' && Boolean(chrome.storage?.local && chrome.runtime?.sendMessage);

export function App() {
  const [state, setState] = useState<HubStorageState>(() => createInitialState());
  const [bridgeStatus, setBridgeStatus] = useState<BridgeStatusResponse | null>(null);
  const [view, setView] = useState<PopupView>('dashboard');
  const [calibratingId, setCalibratingId] = useState<BenefitId | null>(null);
  const [toast, setToast] = useState<string | null>(null);
  const [, setRelativeTime] = useState(() => Date.now());
  const [systemDark, setSystemDark] = useState(
    () => window.matchMedia('(prefers-color-scheme: dark)').matches
  );
  const [pendingTheme, setPendingTheme] = useState<ThemeMode | null>(null);
  const theme = pendingTheme ?? state.settings.theme;
  const isDark = theme === 'dark' || (theme === 'system' && systemDark);
  const locale = resolveLocale(state.settings.language);
  const isEn = locale === 'en';
  const hasAutoSyncedRef = useRef(false);
  const toastTimerRef = useRef<number | null>(null);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    if (toastTimerRef.current !== null) {
      window.clearTimeout(toastTimerRef.current);
    }
    toastTimerRef.current = window.setTimeout(() => {
      toastTimerRef.current = null;
      setToast(null);
    }, 3200);
  }, []);

  useEffect(() => {
    return () => {
      if (toastTimerRef.current !== null) {
        window.clearTimeout(toastTimerRef.current);
      }
    };
  }, []);

  const refreshBridgeStatus = useCallback(() => {
    if (!hasExtensionRuntime) return;
    chrome.runtime.sendMessage({ type: 'popup_status' }, (res: BridgeStatusResponse | undefined) => {
      if (chrome.runtime.lastError) return;
      if (res) setBridgeStatus(res);
    });
  }, []);

  useEffect(() => {
    if (!hasExtensionRuntime) return;

    refreshBridgeStatus();

    void loadState().then((loaded) => {
      setState(loaded);
      if (loaded.syncProgress.running) {
        void chrome.runtime
          .sendMessage({ type: 'RECONCILE_SYNC_STATE' } satisfies RuntimeMessage)
          .catch(() => {});
      } else if (!hasAutoSyncedRef.current && loaded.syncProgress.lastSyncedAt === null) {
        hasAutoSyncedRef.current = true;
        void chrome.runtime
          .sendMessage({ type: 'SYNC_ALL', automatic: true } satisfies RuntimeMessage)
          .catch(() => {});
      }
    });

    const onChanged = (
      changes: Record<string, chrome.storage.StorageChange>,
      areaName: string
    ) => {
      if (areaName === 'local' && changes[STORAGE_KEY]) {
        setState(normalizeState(changes[STORAGE_KEY].newValue));
      }
    };
    chrome.storage.onChanged.addListener(onChanged);
    const onOnline = () => {
      void chrome.runtime
        .sendMessage({ type: 'RESET_AUTO_SYNC_BACKOFF' } satisfies RuntimeMessage)
        .catch(() => {});
    };
    window.addEventListener('online', onOnline);
    return () => {
      chrome.storage.onChanged.removeListener(onChanged);
      window.removeEventListener('online', onOnline);
    };
  }, [refreshBridgeStatus]);

  useEffect(() => {
    const timer = window.setInterval(() => setRelativeTime(Date.now()), 60_000);
    return () => window.clearInterval(timer);
  }, []);

  useEffect(() => {
    const media = window.matchMedia('(prefers-color-scheme: dark)');
    const updateSystemTheme = () => setSystemDark(media.matches);
    updateSystemTheme();
    media.addEventListener('change', updateSystemTheme);
    return () => media.removeEventListener('change', updateSystemTheme);
  }, []);

  useLayoutEffect(() => {
    document.documentElement.classList.toggle('dark', isDark);
    document.documentElement.lang = isEn ? 'en' : 'zh-CN';
  }, [isDark, isEn]);

  const activePlanId = getActivePlanId(state);
  const activePlan = getPlanDefinition(activePlanId, locale);
  const benefitCatalog = useMemo(() => getBenefitCatalog(locale), [locale]);
  const planSource: 'manual' | 'detected' | 'pending' =
    state.settings.manualPlanOverride !== null
      ? 'manual'
      : state.planDetection.detectedPlanId !== null
        ? 'detected'
        : 'pending';
  const activeResetDay = getActiveResetDay(state);
  const daysUntilReset = getDaysUntilReset(activeResetDay);

  const wasteAlertItems = useMemo(() => {
    if (!state.settings.wasteAlertEnabled) return [];
    if (daysUntilReset === null || daysUntilReset > WASTE_ALERT_DAYS_THRESHOLD) {
      return [];
    }
    const candidates: string[] = [];
    for (const id of ['google_one', 'ai_studio', 'flow', 'colab'] as const) {
      const meta = activePlan.benefits[id];
      if (!meta.monthlyReset) continue;
      const rec = state.benefits[id];
      if (rec.metrics.remainingValue === undefined || rec.metrics.remainingValue > 0) {
        candidates.push(benefitCatalog[id].title.split(' ')[0]);
      }
    }
    return candidates;
  }, [activePlan, benefitCatalog, daysUntilReset, state.benefits, state.settings.wasteAlertEnabled]);

  const handleUpdateSettings = async (patch: Partial<UserSettings>) => {
    if (!hasExtensionRuntime) {
      setState((prev) => ({ ...prev, settings: { ...prev.settings, ...patch } }));
      return;
    }
    const next = await updateSettings(patch);
    setState(next);
  };

  const handleToggleTheme = () => {
    if (pendingTheme) return;
    const nextTheme = isDark ? 'light' : 'dark';
    setPendingTheme(nextTheme);
    void handleUpdateSettings({ theme: nextTheme })
      .catch(() => showToast(isEn ? 'Failed to save theme. Please retry.' : '主题保存失败，请重试'))
      .finally(() => setPendingTheme(null));
  };

  const handleSyncAll = async () => {
    if (!hasExtensionRuntime) return;
    try {
      const res = (await chrome.runtime.sendMessage({
        type: 'SYNC_ALL',
      } satisfies RuntimeMessage)) as RuntimeResponse | undefined;
      if (!res?.ok) {
        if (res?.cooldownRemainingMs) {
          showToast(
            isEn
              ? `Cooling down — retry in ${formatCooldown(res.cooldownRemainingMs, locale)}`
              : `冷却中，请 ${formatCooldown(res.cooldownRemainingMs, locale)} 后再试`
          );
        } else if (res?.error) {
          showToast(res.error);
        }
      }
    } catch {
      showToast(
        isEn ? 'Cannot reach background sync service. Please retry.' : '无法连接后台同步服务，请重试'
      );
    }
  };

  const handleSyncSingle = async (benefitId: SyncableBenefitId) => {
    if (!hasExtensionRuntime) return;
    try {
      const res = (await chrome.runtime.sendMessage({
        type: 'SYNC_SINGLE',
        benefitId,
      } satisfies RuntimeMessage)) as RuntimeResponse | undefined;
      if (!res?.ok && res?.error) {
        showToast(res.error);
      }
    } catch {
      showToast(isEn ? 'Single refresh failed. Please retry.' : '触发单项刷新失败，请重试');
    }
  };

  const handleSaveBridge = async (wsUrl: string, token: string, browserLabel: string) => {
    if (!hasExtensionRuntime) return;
    await new Promise<void>((resolve) => {
      chrome.runtime.sendMessage(
        { type: 'popup_save_and_connect', wsUrl, token, browserLabel },
        () => {
          window.setTimeout(() => {
            refreshBridgeStatus();
            resolve();
          }, 600);
        }
      );
    });
  };

  const handleOpenSite = (benefitId: BenefitId) => {
    const url = buildAccountUrl(benefitId);
    if (!hasExtensionRuntime) {
      window.open(url, '_blank', 'noopener');
      return;
    }
    void chrome.tabs.create({ url });
  };

  const handleToggleCollapse = (benefitId: BenefitId) => {
    const set = new Set(state.settings.collapsedCards);
    if (set.has(benefitId)) {
      set.delete(benefitId);
    } else {
      set.add(benefitId);
    }
    void handleUpdateSettings({ collapsedCards: Array.from(set) });
  };

  const handleMoveCard = (benefitId: BenefitId, delta: -1 | 1) => {
    const order = [...state.settings.cardOrder];
    const index = order.indexOf(benefitId);
    const target = index + delta;
    if (index < 0 || target < 0 || target >= order.length) return;
    [order[index], order[target]] = [order[target], order[index]];
    void handleUpdateSettings({ cardOrder: order });
  };

  const handleSaveCalibration = async (metrics: BenefitMetrics) => {
    if (!calibratingId) return;
    const next = await saveManualCalibration(calibratingId, metrics);
    setState(next);
    setCalibratingId(null);
    showToast(isEn ? 'Manual calibration saved' : '已保存手动校准');
  };

  const handleClearCalibration = async () => {
    if (!calibratingId) return;
    const next = await saveManualCalibration(calibratingId, null);
    setState(next);
    setCalibratingId(null);
    showToast(isEn ? 'Restored auto/default display' : '已恢复自动/默认展示');
  };

  const isEffectiveSyncRunning =
    state.syncProgress.running && !isSyncProgressStale(state.syncProgress);

  const visibleCardOrder = state.settings.cardOrder.filter((id) => {
    if (id === 'ecosystem') return true;
    return activePlan.benefits[id].included || Boolean(state.benefits[id].manualOverride);
  });

  return (
    <LocaleContext.Provider value={locale}>
      <div className="flex min-h-[520px] max-h-[600px] w-[400px] flex-col bg-[#f5f5f7] text-[#1d1d1f] transition-colors duration-200 dark:bg-black dark:text-[#f5f5f7]">
        <Header
          plan={activePlan}
          planSource={planSource}
          daysUntilReset={daysUntilReset}
          resetDay={activeResetDay}
          syncProgress={state.syncProgress}
          bridgeStatus={bridgeStatus}
          theme={theme}
          isDark={isDark}
          view={view}
          onChangeView={(nextView) => {
            setView(nextView);
            if (nextView === 'bridge') refreshBridgeStatus();
          }}
          onToggleTheme={handleToggleTheme}
          onSyncAll={() => void handleSyncAll()}
        />

        {toast && (
          <div className="mx-3.5 mt-2.5 rounded-full bg-[#1d1d1f] px-3.5 py-2 text-center text-xs font-medium text-white shadow-md dark:bg-[#2997ff]">
            {toast}
          </div>
        )}

        <main className="min-h-0 flex-1 overflow-y-auto overscroll-contain">
          {view === 'settings' ? (
            <SettingsView
              state={state}
              onUpdateSettings={handleUpdateSettings}
              onStateReplaced={setState}
            />
          ) : view === 'bridge' ? (
            <BridgeView
              status={bridgeStatus}
              onRefresh={refreshBridgeStatus}
              onSaveAndConnect={handleSaveBridge}
            />
          ) : (
            <div className="space-y-2.5 p-3.5">
              {planSource === 'pending' && !isEffectiveSyncRunning && (
                <div className="flex items-start justify-between gap-2 rounded-xl border border-indigo-200 bg-indigo-50/90 px-3 py-2.5 text-xs text-indigo-900 dark:border-indigo-900/80 dark:bg-indigo-950/50 dark:text-indigo-200">
                  <div>
                    <p className="font-semibold">
                      {isEn
                        ? 'Your Google AI account is not synced yet'
                        : '尚未同步您的 Google AI 账号数据'}
                    </p>
                    <p className="mt-0.5 text-[11px] opacity-90">
                      {isEn
                        ? 'Showing default plan references below. Click "Sync All" above to silently read your real plan and quotas.'
                        : '下方当前仅展示默认参考项。点击右上角「一键同步」即可静默读取您的真实订阅套餐与各平台余量。'}
                    </p>
                  </div>
                </div>
              )}

              {wasteAlertItems.length > 0 && (
                <div className="flex items-start gap-2 rounded-xl border border-amber-200 bg-amber-50/90 px-3 py-2.5 text-xs text-amber-900 dark:border-amber-900/80 dark:bg-amber-950/50 dark:text-amber-200">
                  <BellRing className="mt-0.5 h-4 w-4 shrink-0 text-amber-600 dark:text-amber-400" />
                  <div>
                    <p className="font-semibold">
                      {isEn
                        ? `Monthly Reset Reminder: ${daysUntilReset}d left`
                        : `月度防浪费提醒：距离额度重置还有 ${daysUntilReset} 天`}
                    </p>
                    <p className="mt-0.5 text-[11px] opacity-90">
                      {isEn
                        ? `Check remaining monthly quotas before reset: ${wasteAlertItems.join(', ')}.`
                        : `建议在重置前检查以下按月清零的权益余量：${wasteAlertItems.join('、')}。`}
                    </p>
                  </div>
                </div>
              )}

              <ProgressBarModeContext.Provider value={state.settings.progressBarMode}>
                <ShowUsagePaceContext.Provider value={state.settings.showUsagePace}>
                  {visibleCardOrder.map((id, idx) => {
                    const collapsed = state.settings.collapsedCards.includes(id);
                    const canMoveUp = idx > 0;
                    const canMoveDown = idx < visibleCardOrder.length - 1;

                    if (id === 'ecosystem') {
                      return (
                        <EcosystemCard
                          key={id}
                          perks={activePlan.ecosystemPerks}
                          collapsed={collapsed}
                          canMoveUp={canMoveUp}
                          canMoveDown={canMoveDown}
                          onToggleCollapse={() => handleToggleCollapse(id)}
                          onMoveUp={() => handleMoveCard(id, -1)}
                          onMoveDown={() => handleMoveCard(id, 1)}
                          onOpenBenefits={() => handleOpenSite('ecosystem')}
                        />
                      );
                    }

                    const catalog = benefitCatalog[id];
                    const CardComponent = PLATFORM_CARD_REGISTRY[id];
                    return (
                      <CardComponent
                        key={id}
                        catalog={catalog}
                        plan={activePlan}
                        planMeta={activePlan.benefits[id]}
                        record={state.benefits[id]}
                        daysUntilReset={daysUntilReset}
                        collapsed={collapsed}
                        isSyncingThis={
                          isEffectiveSyncRunning && state.syncProgress.currentTargetId === id
                        }
                        isGlobalSyncing={isEffectiveSyncRunning}
                        canMoveUp={canMoveUp}
                        canMoveDown={canMoveDown}
                        onToggleCollapse={() => handleToggleCollapse(id)}
                        onMoveUp={() => handleMoveCard(id, -1)}
                        onMoveDown={() => handleMoveCard(id, 1)}
                        onOpenSite={() => handleOpenSite(id)}
                        onRefreshSingle={
                          catalog.syncable
                            ? () => void handleSyncSingle(id as SyncableBenefitId)
                            : undefined
                        }
                        onCalibrate={() => setCalibratingId(id)}
                      />
                    );
                  })}
                </ShowUsagePaceContext.Provider>
              </ProgressBarModeContext.Provider>

              <footer className="pb-1 pt-2 text-center text-[10px] text-slate-400 dark:text-slate-500">
                {state.planDetection.detectedAccountLabel
                  ? isEn
                    ? `Signed in as: ${state.planDetection.detectedAccountLabel}`
                    : `当前账号：${state.planDetection.detectedAccountLabel}`
                  : isEn
                    ? 'Reuses your Chrome Google session · 100% local'
                    : '复用 Chrome 当前本地 Google 登录态 · 纯本地运行'}
              </footer>
            </div>
          )}
        </main>

        {calibratingId && calibratingId !== 'ecosystem' && (
          <CalibrateModal
            catalog={benefitCatalog[calibratingId]}
            record={state.benefits[calibratingId]}
            onSave={(m) => void handleSaveCalibration(m)}
            onClearManual={() => void handleClearCalibration()}
            onClose={() => setCalibratingId(null)}
          />
        )}
      </div>
    </LocaleContext.Provider>
  );
}
