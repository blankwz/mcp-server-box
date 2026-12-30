import { BENEFIT_CATALOG, QUICK_SYNC_QUEUE } from '../shared/plans';
import {
  applyParsedSiteResult,
  isSyncProgressStale,
  loadState,
  normalizeState,
  saveState,
  STORAGE_KEY,
  updateSyncProgress,
  withStateLock,
} from '../shared/storage';
import type {
  HubStorageState,
  ParsedSiteResult,
  RuntimeMessage,
  RuntimeResponse,
  SyncableBenefitId,
} from '../shared/types';
import {
  buildAccountUrl,
  computeExponentialBackoffMs,
  detectBenefitIdFromUrl,
  isNavigatorOffline,
  SINGLE_TAB_TIMEOUT_MS,
  SYNC_COOLDOWN_MS,
} from '../shared/utils';

const AUTO_SYNC_ALARM_NAME = 'mcpbox_ai_hub_auto_sync';
const MAX_RECENT_SYNC_TAB_IDS = 8;
const AUTO_SYNC_MAX_BACKOFF_MS = 24 * 60 * 60 * 1000;

let isSyncLocked = false;
let isSyncStarting = false;
let activeSyncGeneration = 0;
let activeSyncTarget: SyncableBenefitId | undefined;
let activeSyncTabId: number | undefined;
const recentSyncTabIds = new Set<number>();

export function isQuotaSyncTab(tabId: number | undefined): boolean {
  if (tabId === undefined) return false;
  return tabId === activeSyncTabId || recentSyncTabIds.has(tabId);
}

function markSyncTabId(tabId: number): void {
  activeSyncTabId = tabId;
  recentSyncTabIds.add(tabId);
  while (recentSyncTabIds.size > MAX_RECENT_SYNC_TAB_IDS) {
    const oldest = recentSyncTabIds.values().next().value;
    if (oldest === undefined) break;
    recentSyncTabIds.delete(oldest);
  }
}

function shouldIgnorePassiveParseResult(
  benefitId: SyncableBenefitId,
  senderTabId: number | undefined
): boolean {
  if (isQuotaSyncTab(senderTabId)) {
    return true;
  }
  return activeSyncTarget === benefitId;
}

async function reconcileStaleSyncProgress(nowMs = Date.now()): Promise<HubStorageState> {
  return withStateLock(async () => {
    const state = await loadState();
    if (
      !isSyncProgressStale(state.syncProgress, {
        inMemoryRunning: isSyncLocked,
        nowMs,
      })
    ) {
      return state;
    }

    if (isSyncLocked) {
      activeSyncGeneration += 1;
      isSyncLocked = false;
      activeSyncTarget = undefined;
      activeSyncTabId = undefined;
    }

    state.syncProgress = {
      ...state.syncProgress,
      running: false,
      mode: null,
      currentTargetId: null,
      currentLabel: '',
      startedAt: null,
      updatedAt: null,
    };
    await saveState(state);
    return state;
  });
}

async function syncAutoAlarmSchedule(intervalMinutes: number): Promise<void> {
  await chrome.alarms.clear(AUTO_SYNC_ALARM_NAME);
  if (intervalMinutes >= 60) {
    chrome.alarms.create(AUTO_SYNC_ALARM_NAME, {
      periodInMinutes: intervalMinutes,
    });
  }
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function isNetworkErrorTabUrl(url?: string): boolean {
  if (!url) return false;
  const lower = url.toLowerCase();
  return (
    lower.startsWith('chrome-error://') ||
    lower.startsWith('edge-error://') ||
    lower.startsWith('about:neterror')
  );
}

function isDefiniteNetworkErrorResult(result: ParsedSiteResult): boolean {
  if (result.status !== 'fallback') return false;
  return result.debugInfo?.reason === 'network_unreachable';
}

function isNetworkFailureResult(result: ParsedSiteResult): boolean {
  if (result.status !== 'fallback') return false;
  const reason = result.debugInfo?.reason;
  return (
    reason === 'network_unreachable' ||
    reason === 'network_timeout' ||
    reason === 'content_script_unresponsive' ||
    reason === 'fallback_tab_sync_interrupted'
  );
}

function buildNetworkErrorResult(
  benefitId: SyncableBenefitId,
  targetUrl: string,
  reason: 'network_unreachable' | 'network_timeout'
): ParsedSiteResult {
  let host = 'unknown';
  try {
    host = new URL(targetUrl).hostname;
  } catch {
    // ignore
  }
  return {
    benefitId,
    status: 'fallback',
    metrics: {},
    debugInfo: { host, reason },
    message: '无法连接 Google 服务，请检查网络或代理连接',
  };
}

function waitForTabComplete(tabId: number, timeoutMs: number): Promise<boolean> {
  return new Promise((resolve) => {
    let settled = false;
    const finish = (completed: boolean) => {
      if (settled) return;
      settled = true;
      chrome.tabs.onUpdated.removeListener(onUpdated);
      clearTimeout(timer);
      resolve(completed);
    };

    const onUpdated = (updatedTabId: number, info: chrome.tabs.TabChangeInfo) => {
      if (updatedTabId === tabId && info.status === 'complete') {
        finish(true);
      }
    };

    const timer = setTimeout(() => finish(false), timeoutMs);
    chrome.tabs.onUpdated.addListener(onUpdated);

    chrome.tabs
      .get(tabId)
      .then((tab) => {
        if (tab.status === 'complete') {
          finish(true);
        }
      })
      .catch(() => finish(false));
  });
}

async function requestExtractionFromTab(
  tabId: number,
  benefitId: SyncableBenefitId
): Promise<ParsedSiteResult> {
  const maxAttempts = 4;
  let detectedNetworkUnreachable = false;

  for (let attempt = 1; attempt <= maxAttempts; attempt++) {
    try {
      const response = (await chrome.tabs.sendMessage(tabId, {
        type: 'EXTRACT_PAGE_DATA',
        benefitId,
      } satisfies RuntimeMessage)) as RuntimeResponse | undefined;

      if (response?.ok && response.data) {
        return response.data;
      }
    } catch {
      if (isNavigatorOffline()) {
        detectedNetworkUnreachable = true;
        break;
      }
      try {
        const tab = await chrome.tabs.get(tabId);
        if (isNetworkErrorTabUrl(tab.url)) {
          detectedNetworkUnreachable = true;
          break;
        }
        if (tab.url && tab.url.toLowerCase().includes('accounts.google.com')) {
          return {
            benefitId,
            status: 'unauthenticated',
            metrics: {},
            message: '请先在 Chrome 登录 Google 账号',
          };
        }
      } catch {
        break;
      }
    }
    if (attempt < maxAttempts) {
      await sleep(450 * 2 ** (attempt - 1));
    }
  }

  let finalHost = 'unknown';
  try {
    const tab = await chrome.tabs.get(tabId);
    if (isNetworkErrorTabUrl(tab.url)) {
      detectedNetworkUnreachable = true;
    }
    if (tab.url) finalHost = new URL(tab.url).hostname;
  } catch {
    // ignore
  }

  if (detectedNetworkUnreachable) {
    return {
      benefitId,
      status: 'fallback',
      metrics: {},
      debugInfo: {
        host: finalHost,
        reason: 'network_unreachable',
      },
      message: '无法连接 Google 服务，请检查网络或代理连接',
    };
  }

  return {
    benefitId,
    status: 'fallback',
    metrics: {},
    debugInfo: {
      host: finalHost,
      reason: 'content_script_unresponsive',
    },
    message: '未能从后台标签页读取到内容，可点击直达官网查看',
  };
}

const SYNC_URL_PATTERNS: Record<SyncableBenefitId, string[]> = {
  google_one: ['https://one.google.com/*'],
  ai_studio: [
    'https://console.cloud.google.com/billing*',
    'https://me.developers.google.com/*',
    'https://aistudio.google.com/*',
  ],
  flow: [
    'https://one.google.com/*ai/activity*',
    'https://flow.google.com/*',
    'https://labs.google/*',
  ],
  colab: ['https://colab.research.google.com/*'],
  gemini: ['https://gemini.google.com/*'],
  notebooklm: ['https://notebook.google.com/*', 'https://notebooklm.google.com/*'],
  antigravity: ['https://antigravity.google.com/remote*'],
};

async function tryExtractFromExistingTab(
  benefitId: SyncableBenefitId
): Promise<ParsedSiteResult | null> {
  try {
    const tabs = await chrome.tabs.query({ url: SYNC_URL_PATTERNS[benefitId] });
    const matches = tabs.filter(
      (t) =>
        t.id !== undefined &&
        t.id !== activeSyncTabId &&
        t.url &&
        detectBenefitIdFromUrl(t.url) === benefitId
    );
    if (matches.length === 0) return null;

    matches.sort((a, b) => {
      const score = (url?: string) => {
        if (!url) return 0;
        const lower = url.toLowerCase();
        if (lower.includes('console.cloud.google.com/billing') && lower.includes('credits')) return 3;
        if (lower.includes('console.cloud.google.com/billing')) return 2;
        if (lower.includes('me.developers.google.com')) return 1;
        return 0;
      };
      return score(b.url) - score(a.url);
    });

    for (const match of matches) {
      if (!match.id) continue;
      try {
        const response = (await chrome.tabs.sendMessage(match.id, {
          type: 'EXTRACT_PAGE_DATA',
          benefitId,
        } satisfies RuntimeMessage)) as RuntimeResponse | undefined;

        if (response?.ok && response.data && response.data.status !== 'fallback') {
          return response.data;
        }
      } catch {
        // ignore and try next tab
      }
    }
    return null;
  } catch {
    return null;
  }
}

async function syncSiteInReusableTab(
  benefitId: SyncableBenefitId,
  sharedTabId: number | undefined
): Promise<{ result: ParsedSiteResult; tabId: number | undefined }> {
  const accountUrl = buildAccountUrl(benefitId);
  const url =
    benefitId === 'antigravity' ? `${accountUrl}#mcpbox-ai-hub-background-sync` : accountUrl;
  let tabId = sharedTabId;

  try {
    if (tabId === undefined) {
      const tab = await chrome.tabs.create({ url, active: false });
      tabId = tab.id;
      if (tabId !== undefined) {
        markSyncTabId(tabId);
      }
    } else {
      markSyncTabId(tabId);
      await chrome.tabs.update(tabId, { url, active: false });
    }

    if (tabId === undefined) {
      throw new Error('无法创建后台标签页');
    }

    const tabCompleted = await waitForTabComplete(tabId, Math.floor(SINGLE_TAB_TIMEOUT_MS * 0.65));

    const currentTab = await chrome.tabs.get(tabId);
    if (isNetworkErrorTabUrl(currentTab.url) || isNavigatorOffline()) {
      return {
        tabId,
        result: buildNetworkErrorResult(benefitId, url, 'network_unreachable'),
      };
    }

    if (currentTab.url && currentTab.url.toLowerCase().includes('accounts.google.com')) {
      return {
        tabId,
        result: {
          benefitId,
          status: 'unauthenticated',
          metrics: {},
          message: '请先在 Chrome 登录 Google 账号',
        },
      };
    }

    await sleep(800);
    let result = await requestExtractionFromTab(tabId, benefitId);
    if (
      !tabCompleted &&
      result.status === 'fallback' &&
      result.debugInfo?.reason === 'content_script_unresponsive'
    ) {
      result = buildNetworkErrorResult(benefitId, url, 'network_timeout');
    }

    const reason = result.debugInfo?.reason;
    if (
      !isNavigatorOffline() &&
      !isDefiniteNetworkErrorResult(result) &&
      benefitId === 'antigravity' &&
      result.status === 'fallback' &&
      (reason === 'fallback_quota_rpc_empty' ||
        reason === 'fallback_quota_loading' ||
        reason === 'fallback_app_not_mounted')
    ) {
      await chrome.tabs.reload(tabId);
      const reloadCompleted = await waitForTabComplete(
        tabId,
        Math.floor(SINGLE_TAB_TIMEOUT_MS * 0.65)
      );
      const reloadedTab = await chrome.tabs.get(tabId);
      if (isNetworkErrorTabUrl(reloadedTab.url) || isNavigatorOffline()) {
        return {
          tabId,
          result: buildNetworkErrorResult(benefitId, url, 'network_unreachable'),
        };
      }
      result = await requestExtractionFromTab(tabId, benefitId);
      if (
        !reloadCompleted &&
        result.status === 'fallback' &&
        result.debugInfo?.reason === 'content_script_unresponsive'
      ) {
        result = buildNetworkErrorResult(benefitId, url, 'network_timeout');
      }
    }

    if (result.redirectUrl) {
      await chrome.tabs.update(tabId, { url: result.redirectUrl, active: false });
      const redirectCompleted = await waitForTabComplete(
        tabId,
        Math.floor(SINGLE_TAB_TIMEOUT_MS * 0.75)
      );
      const redirectedTab = await chrome.tabs.get(tabId);
      if (isNetworkErrorTabUrl(redirectedTab.url) || isNavigatorOffline()) {
        return {
          tabId,
          result: buildNetworkErrorResult(benefitId, result.redirectUrl, 'network_unreachable'),
        };
      }
      await sleep(2200);
      const redirectTargetUrl = result.redirectUrl;
      result = await requestExtractionFromTab(tabId, benefitId);
      if (
        !redirectCompleted &&
        result.status === 'fallback' &&
        result.debugInfo?.reason === 'content_script_unresponsive'
      ) {
        result = buildNetworkErrorResult(benefitId, redirectTargetUrl, 'network_timeout');
      }
    }

    return { tabId, result };
  } catch {
    return {
      tabId,
      result: {
        benefitId,
        status: 'fallback',
        metrics: {},
        debugInfo: { host: new URL(url).hostname, reason: 'fallback_tab_sync_interrupted' },
        message: '后台同步中断，可点击直达官网查看',
      },
    };
  }
}

async function computeNextAutoSyncBackoff(
  nowMs = Date.now(),
  existingState?: HubStorageState
): Promise<{ autoSyncConsecutiveFailures: number; autoSyncNextRetryAt: number }> {
  const state = existingState ?? (await loadState());
  const nextFailures = Math.min(16, (state.syncProgress.autoSyncConsecutiveFailures ?? 0) + 1);
  const baseMs = Math.max(60, state.settings.autoSyncIntervalMinutes || 60) * 60_000 * 2;
  const backoffMs = computeExponentialBackoffMs(nextFailures, baseMs, AUTO_SYNC_MAX_BACKOFF_MS);
  return {
    autoSyncConsecutiveFailures: nextFailures,
    autoSyncNextRetryAt: nowMs + backoffMs,
  };
}

async function runSyncQueue(
  targets: SyncableBenefitId[],
  mode: 'all' | 'single',
  trigger: 'manual' | 'auto' = 'manual'
): Promise<void> {
  if (isSyncLocked) return;

  if (trigger === 'auto' && isNavigatorOffline()) {
    const backoff = await computeNextAutoSyncBackoff(Date.now());
    await updateSyncProgress(backoff);
    return;
  }

  const myGeneration = ++activeSyncGeneration;
  isSyncLocked = true;

  let reusableTabId: number | undefined;
  let syncedCount = 0;
  let webAttemptedCount = 0;
  let webSyncedCount = 0;
  let webNetworkFailCount = 0;
  let consecutiveNetworkFailures = 0;
  let abortedDueToNetwork = false;

  try {
    const startedAt = Date.now();

    await updateSyncProgress({
      running: true,
      mode,
      currentStep: 0,
      totalSteps: targets.length,
      currentTargetId: null,
      currentLabel: '准备开始同步…',
      startedAt,
      updatedAt: startedAt,
      lastError: undefined,
    });

    for (let i = 0; i < targets.length; i++) {
      if (activeSyncGeneration !== myGeneration) return;
      if (trigger === 'auto' && isNavigatorOffline()) {
        webAttemptedCount += 1;
        webNetworkFailCount += 1;
        abortedDueToNetwork = true;
        break;
      }
      const targetId = targets[i];
      const meta = BENEFIT_CATALOG[targetId];
      activeSyncTarget = targetId;

      await updateSyncProgress({
        running: true,
        mode,
        currentStep: i + 1,
        totalSteps: targets.length,
        currentTargetId: targetId,
        currentLabel: `正在同步 ${i + 1}/${targets.length}：${meta.title}`,
        updatedAt: Date.now(),
      });

      webAttemptedCount += 1;
      const existingResult =
        targetId === 'antigravity' ? null : await tryExtractFromExistingTab(targetId);
      if (activeSyncGeneration !== myGeneration) return;

      let finalResult: ParsedSiteResult;
      if (existingResult) {
        finalResult = existingResult;
        await applyParsedSiteResult(existingResult);
      } else {
        const { result, tabId } = await syncSiteInReusableTab(targetId, reusableTabId);
        reusableTabId = tabId;
        if (activeSyncGeneration !== myGeneration) return;
        finalResult = result;
        await applyParsedSiteResult(result);
      }

      if (finalResult.status === 'synced') {
        syncedCount += 1;
        webSyncedCount += 1;
        consecutiveNetworkFailures = 0;
      } else if (isNetworkFailureResult(finalResult)) {
        webNetworkFailCount += 1;
        consecutiveNetworkFailures += 1;
        if (isDefiniteNetworkErrorResult(finalResult) || consecutiveNetworkFailures >= 2) {
          abortedDueToNetwork = true;
          if (activeSyncGeneration === myGeneration) {
            activeSyncTarget = undefined;
          }
          break;
        }
      } else {
        consecutiveNetworkFailures = 0;
      }

      if (activeSyncGeneration === myGeneration) {
        activeSyncTarget = undefined;
      }

      if (i < targets.length - 1) {
        await sleep(400);
      }
    }

    if (activeSyncGeneration !== myGeneration) return;

    const finishedAt = Date.now();
    const allWebFailed =
      abortedDueToNetwork ||
      (webAttemptedCount > 0 && webNetworkFailCount === webAttemptedCount);
    let backoffPatch: Partial<HubStorageState['syncProgress']> = {};
    if (webSyncedCount > 0) {
      backoffPatch = {
        autoSyncConsecutiveFailures: 0,
        autoSyncNextRetryAt: null,
      };
    } else if ((trigger === 'auto' || abortedDueToNetwork) && allWebFailed) {
      backoffPatch = await computeNextAutoSyncBackoff(finishedAt);
    }

    await updateSyncProgress({
      running: false,
      mode: null,
      currentStep: targets.length,
      totalSteps: targets.length,
      currentTargetId: null,
      currentLabel: abortedDueToNetwork ? '网络或代理不可达，已暂停本轮同步' : '同步完成',
      startedAt: null,
      updatedAt: finishedAt,
      ...(syncedCount > 0 || !allWebFailed ? { lastSyncedAt: finishedAt } : {}),
      ...(mode === 'all' && trigger === 'manual'
        ? { lastCooldownUntil: finishedAt + SYNC_COOLDOWN_MS }
        : {}),
      ...backoffPatch,
      lastError: abortedDueToNetwork
        ? '无法连接 Google 服务，请检查网络或代理连接'
        : undefined,
    });
  } catch (err) {
    if (activeSyncGeneration === myGeneration) {
      const now = Date.now();
      const backoffPatch = trigger === 'auto' ? await computeNextAutoSyncBackoff(now) : {};
      await updateSyncProgress({
        running: false,
        mode: null,
        currentTargetId: null,
        currentLabel: '',
        startedAt: null,
        updatedAt: now,
        ...backoffPatch,
        lastError: err instanceof Error ? err.message : '同步过程发生异常',
      });
    }
  } finally {
    if (reusableTabId !== undefined) {
      try {
        await chrome.tabs.remove(reusableTabId);
      } catch {
        // ignore if already closed
      }
    }
    if (activeSyncGeneration === myGeneration) {
      if (activeSyncTabId === reusableTabId) {
        activeSyncTabId = undefined;
      }
      isSyncLocked = false;
      activeSyncTarget = undefined;
    }
  }
}

export function initQuotaSync(): void {
  chrome.runtime.onMessage.addListener(
    (message: RuntimeMessage, sender, sendResponse: (res: RuntimeResponse) => void) => {
      if (!message || typeof message !== 'object') {
        return undefined;
      }

      if (message.type === 'PASSIVE_PARSE_RESULT') {
        if (shouldIgnorePassiveParseResult(message.payload.benefitId, sender.tab?.id)) {
          sendResponse({ ok: true });
          return undefined;
        }
        applyParsedSiteResult(message.payload)
          .then(() => sendResponse({ ok: true }))
          .catch(() => sendResponse({ ok: false }));
        return true;
      }

      if (message.type === 'RECONCILE_SYNC_STATE') {
        reconcileStaleSyncProgress()
          .then(() => sendResponse({ ok: true }))
          .catch(() => sendResponse({ ok: false }));
        return true;
      }

      if (message.type === 'RESET_AUTO_SYNC_BACKOFF') {
        updateSyncProgress({
          autoSyncConsecutiveFailures: 0,
          autoSyncNextRetryAt: null,
        })
          .then(() => sendResponse({ ok: true }))
          .catch(() => sendResponse({ ok: false }));
        return true;
      }

      if (message.type === 'SYNC_ALL') {
        if (isSyncStarting) {
          sendResponse({ ok: false, error: '当前正在同步中，请稍候…' });
          return undefined;
        }
        isSyncStarting = true;
        reconcileStaleSyncProgress()
          .then((state) => {
            if (isSyncLocked || state.syncProgress.running) {
              sendResponse({ ok: false, error: '当前正在同步中，请稍候…' });
              return;
            }

            const now = Date.now();
            if (message.automatic && !message.force) {
              const nextRetryAt = state.syncProgress.autoSyncNextRetryAt ?? null;
              if (nextRetryAt !== null && now < nextRetryAt) {
                sendResponse({
                  ok: false,
                  error: '网络或代理异常退避中，请稍后重试或手动点击同步',
                  cooldownRemainingMs: nextRetryAt - now,
                });
                return;
              }
            }

            const cooldownUntil = state.syncProgress.lastCooldownUntil ?? 0;
            if (!message.force && cooldownUntil > now) {
              sendResponse({
                ok: false,
                error: '为避免频繁刷新触发风控，请稍后再试',
                cooldownRemainingMs: cooldownUntil - now,
              });
              return;
            }

            void runSyncQueue(QUICK_SYNC_QUEUE, 'all', message.automatic ? 'auto' : 'manual');
            sendResponse({ ok: true });
          })
          .catch(() => sendResponse({ ok: false, error: '读取本地状态失败' }))
          .finally(() => {
            isSyncStarting = false;
          });
        return true;
      }

      if (message.type === 'SYNC_SINGLE') {
        if (isSyncStarting) {
          sendResponse({ ok: false, error: '当前正在同步中，请稍候…' });
          return undefined;
        }
        isSyncStarting = true;
        reconcileStaleSyncProgress()
          .then((state) => {
            if (isSyncLocked || state.syncProgress.running) {
              sendResponse({ ok: false, error: '当前正在同步中，请稍候…' });
              return;
            }
            void runSyncQueue([message.benefitId], 'single');
            sendResponse({ ok: true });
          })
          .catch(() => sendResponse({ ok: false, error: '读取本地状态失败' }))
          .finally(() => {
            isSyncStarting = false;
          });
        return true;
      }

      return undefined;
    }
  );

  chrome.alarms.onAlarm.addListener((alarm) => {
    if (alarm.name !== AUTO_SYNC_ALARM_NAME) return;
    if (isSyncStarting) return;
    isSyncStarting = true;
    void reconcileStaleSyncProgress()
      .then(async (state) => {
        if (isSyncLocked || state.syncProgress.running) return;
        if (state.settings.autoSyncIntervalMinutes < 60) return;

        const now = Date.now();
        const nextRetryAt = state.syncProgress.autoSyncNextRetryAt ?? null;
        if (nextRetryAt !== null && now < nextRetryAt) {
          return;
        }

        if (isNavigatorOffline()) {
          const backoff = await computeNextAutoSyncBackoff(now, state);
          await updateSyncProgress(backoff);
          return;
        }

        void runSyncQueue(QUICK_SYNC_QUEUE, 'all', 'auto');
      })
      .finally(() => {
        isSyncStarting = false;
      });
  });

  chrome.storage.onChanged.addListener((changes, areaName) => {
    if (areaName !== 'local' || !changes[STORAGE_KEY]) return;
    const next = normalizeState(changes[STORAGE_KEY].newValue);
    const prev = normalizeState(changes[STORAGE_KEY].oldValue);
    if (next.settings.autoSyncIntervalMinutes !== prev.settings.autoSyncIntervalMinutes) {
      void syncAutoAlarmSchedule(next.settings.autoSyncIntervalMinutes);
      if (
        (next.syncProgress.autoSyncConsecutiveFailures ?? 0) > 0 ||
        next.syncProgress.autoSyncNextRetryAt !== null
      ) {
        void updateSyncProgress({
          autoSyncConsecutiveFailures: 0,
          autoSyncNextRetryAt: null,
        }).catch(() => {});
      }
    }
  });

  const initializeBackgroundSchedules = () => {
    void updateSyncProgress({
      running: false,
      mode: null,
      currentTargetId: null,
      startedAt: null,
      updatedAt: null,
    })
      .then((state) => syncAutoAlarmSchedule(state.settings.autoSyncIntervalMinutes))
      .catch(() => {});
  };

  chrome.runtime.onStartup.addListener(initializeBackgroundSchedules);
  chrome.runtime.onInstalled.addListener(initializeBackgroundSchedules);
  chrome.tabs.onRemoved.addListener((tabId) => {
    recentSyncTabIds.delete(tabId);
    if (activeSyncTabId === tabId) {
      activeSyncTabId = undefined;
    }
  });
}
