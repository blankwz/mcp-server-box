import { DEFAULT_CARD_ORDER } from './plans';
import type {
  BenefitId,
  BenefitMetrics,
  BenefitRecord,
  HubStorageState,
  ParsedSiteResult,
  SyncProgressState,
  UserSettings,
} from './types';

export const STORAGE_KEY = 'mcpbox_ai_hub_state_v1';
const SCHEMA_VERSION = 1;

/** 单轮同步超过该时长无进展即视为异常中断或脏状态，触发死锁自愈 */
export const SYNC_STALE_TIMEOUT_MS = 5 * 60 * 1000;

let stateWriteQueue: Promise<void> = Promise.resolve();

async function runWithCrossContextLock<T>(task: () => Promise<T>): Promise<T> {
  const locks = typeof navigator !== 'undefined' ? navigator.locks : undefined;
  if (locks && typeof locks.request === 'function') {
    let entered = false;
    try {
      return await locks.request(STORAGE_KEY, () => {
        entered = true;
        return task();
      });
    } catch (err) {
      if (
        !entered &&
        typeof DOMException !== 'undefined' &&
        err instanceof DOMException &&
        err.name === 'SecurityError'
      ) {
        return task();
      }
      throw err;
    }
  }
  return task();
}

export function withStateLock<T>(task: () => Promise<T>): Promise<T> {
  const run = stateWriteQueue.then(
    () => runWithCrossContextLock(task),
    () => runWithCrossContextLock(task)
  );
  stateWriteQueue = run.then(
    () => undefined,
    () => undefined
  );
  return run;
}

export async function mutateState<T>(
  updater: (state: HubStorageState) => T | Promise<T>
): Promise<{ state: HubStorageState; result: T }> {
  return withStateLock(async () => {
    const state = await loadState();
    const result = await updater(state);
    await saveState(state);
    return { state, result };
  });
}

export function isSyncProgressStale(
  syncProgress: SyncProgressState,
  options: { inMemoryRunning?: boolean; nowMs?: number; timeoutMs?: number } = {}
): boolean {
  if (!syncProgress.running) return false;
  if (options.inMemoryRunning === false) return true;
  const nowMs = options.nowMs ?? Date.now();
  const timeoutMs = options.timeoutMs ?? SYNC_STALE_TIMEOUT_MS;
  const lastActiveAt = syncProgress.updatedAt ?? syncProgress.startedAt;
  if (typeof lastActiveAt !== 'number' || !Number.isFinite(lastActiveAt) || lastActiveAt <= 0) {
    return true;
  }
  return nowMs - lastActiveAt >= timeoutMs;
}

function createEmptyBenefit(id: BenefitId): BenefitRecord {
  return {
    id,
    status: 'idle',
    source: 'default',
    updatedAt: null,
    lastAttemptAt: null,
    metrics: {},
    manualOverride: null,
  };
}

export function createInitialState(): HubStorageState {
  const benefits = {} as Record<BenefitId, BenefitRecord>;
  for (const id of DEFAULT_CARD_ORDER) {
    benefits[id] = createEmptyBenefit(id);
  }

  return {
    version: SCHEMA_VERSION,
    settings: {
      manualPlanOverride: null,
      manualResetDay: null,
      theme: 'system',
      language: 'system',
      progressBarMode: 'remaining',
      showUsagePace: true,
      cardOrder: [...DEFAULT_CARD_ORDER],
      collapsedCards: ['ecosystem'],
      wasteAlertEnabled: true,
      autoSyncIntervalMinutes: 60,
    },
    planDetection: {
      detectedPlanId: null,
      detectedResetDay: null,
      detectedAt: null,
    },
    syncProgress: {
      running: false,
      mode: null,
      currentStep: 0,
      totalSteps: 0,
      currentTargetId: null,
      currentLabel: '',
      startedAt: null,
      updatedAt: null,
      lastSyncedAt: null,
      lastCooldownUntil: null,
      autoSyncConsecutiveFailures: 0,
      autoSyncNextRetryAt: null,
    },
    benefits,
  };
}

export function normalizeState(raw: unknown): HubStorageState {
  const base = createInitialState();
  if (!raw || typeof raw !== 'object') return base;
  const data = raw as Partial<HubStorageState>;

  const mergedSettings: UserSettings = {
    ...base.settings,
    ...(data.settings ?? {}),
  };

  const validSet = new Set<BenefitId>(DEFAULT_CARD_ORDER);
  const dedupedOrder = (mergedSettings.cardOrder ?? []).filter((id): id is BenefitId =>
    validSet.has(id)
  );
  for (const id of DEFAULT_CARD_ORDER) {
    if (!dedupedOrder.includes(id)) dedupedOrder.push(id);
  }
  mergedSettings.cardOrder = Array.from(new Set(dedupedOrder));
  const rawInterval = mergedSettings.autoSyncIntervalMinutes;
  mergedSettings.autoSyncIntervalMinutes =
    typeof rawInterval === 'number' && rawInterval >= 60 ? Math.floor(rawInterval) : 0;
  mergedSettings.progressBarMode =
    mergedSettings.progressBarMode === 'used' ? 'used' : 'remaining';
  mergedSettings.language =
    mergedSettings.language === 'zh' || mergedSettings.language === 'en'
      ? mergedSettings.language
      : 'system';
  mergedSettings.showUsagePace = mergedSettings.showUsagePace !== false;

  const mergedBenefits = { ...base.benefits };
  if (data.benefits && typeof data.benefits === 'object') {
    for (const id of DEFAULT_CARD_ORDER) {
      if (data.benefits[id]) {
        const rawDebug = data.benefits[id].debugInfo as
          | { host?: string; reason?: string }
          | undefined;
        const cleanDebug =
          rawDebug && typeof rawDebug.host === 'string' && typeof rawDebug.reason === 'string'
            ? { host: rawDebug.host, reason: rawDebug.reason }
            : undefined;
        const stored = data.benefits[id];
        const wasFailedRefresh =
          stored.status === 'synced' &&
          cleanDebug &&
          (cleanDebug.reason === 'fallback' ||
            cleanDebug.reason.startsWith('fallback_') ||
            cleanDebug.reason === 'content_script_unresponsive');
        mergedBenefits[id] = {
          ...base.benefits[id],
          ...stored,
          id,
          status: wasFailedRefresh ? 'fallback' : (stored.status ?? base.benefits[id].status),
          debugInfo: cleanDebug,
          metrics: { ...(stored.metrics ?? {}) },
        };
      }
    }
  }

  const rawSync = data.syncProgress;
  const mergedSyncProgress: SyncProgressState = {
    ...base.syncProgress,
    ...(rawSync ?? {}),
    startedAt:
      typeof rawSync?.startedAt === 'number' && Number.isFinite(rawSync.startedAt)
        ? rawSync.startedAt
        : null,
    updatedAt:
      typeof rawSync?.updatedAt === 'number' && Number.isFinite(rawSync.updatedAt)
        ? rawSync.updatedAt
        : null,
    autoSyncConsecutiveFailures:
      typeof rawSync?.autoSyncConsecutiveFailures === 'number' &&
      Number.isFinite(rawSync.autoSyncConsecutiveFailures) &&
      rawSync.autoSyncConsecutiveFailures > 0
        ? Math.floor(rawSync.autoSyncConsecutiveFailures)
        : 0,
    autoSyncNextRetryAt:
      typeof rawSync?.autoSyncNextRetryAt === 'number' &&
      Number.isFinite(rawSync.autoSyncNextRetryAt) &&
      rawSync.autoSyncNextRetryAt > 0
        ? rawSync.autoSyncNextRetryAt
        : null,
  };

  return {
    version: SCHEMA_VERSION,
    settings: mergedSettings,
    planDetection: {
      ...base.planDetection,
      ...(data.planDetection ?? {}),
    },
    syncProgress: mergedSyncProgress,
    benefits: mergedBenefits,
  };
}

export async function loadState(): Promise<HubStorageState> {
  const result = await chrome.storage.local.get(STORAGE_KEY);
  return normalizeState(result[STORAGE_KEY]);
}

export async function saveState(state: HubStorageState): Promise<void> {
  await chrome.storage.local.set({ [STORAGE_KEY]: state });
}

export async function updateSettings(patch: Partial<UserSettings>): Promise<HubStorageState> {
  const { state } = await mutateState((current) => {
    current.settings = { ...current.settings, ...patch };
  });
  return state;
}

export async function updateSyncProgress(
  patch: Partial<SyncProgressState>
): Promise<HubStorageState> {
  const { state } = await mutateState((current) => {
    current.syncProgress = { ...current.syncProgress, ...patch };
  });
  return state;
}

export async function applyParsedSiteResult(
  parsed: ParsedSiteResult
): Promise<{ state: HubStorageState; accountChanged: boolean }> {
  const { state, result: accountChanged } = await mutateState((current) => {
    const now = Date.now();
    const prev = current.benefits[parsed.benefitId] ?? createEmptyBenefit(parsed.benefitId);
    const prevAccountLabel = current.planDetection.detectedAccountLabel;

    const keepManual = parsed.status === 'fallback' && Boolean(prev.manualOverride);
    const keepPreviousMetrics =
      parsed.status === 'fallback' &&
      !keepManual &&
      prev.source === 'auto' &&
      (prev.status === 'synced' || prev.status === 'fallback') &&
      Boolean(prev.metrics.primaryText);

    current.benefits[parsed.benefitId] = {
      ...prev,
      id: parsed.benefitId,
      status: parsed.status,
      source: keepManual
        ? 'manual'
        : parsed.status === 'synced' || keepPreviousMetrics
          ? 'auto'
          : 'default',
      updatedAt:
        keepManual || keepPreviousMetrics ? prev.updatedAt : parsed.status === 'fallback' ? null : now,
      lastAttemptAt: now,
      metrics: keepManual || keepPreviousMetrics ? prev.metrics : parsed.metrics,
      message: parsed.message,
      debugInfo: parsed.debugInfo,
    };

    const changed = Boolean(
      prevAccountLabel && parsed.accountLabel && prevAccountLabel !== parsed.accountLabel
    );
    if (parsed.accountLabel) {
      current.planDetection.detectedAccountLabel = parsed.accountLabel;
    }

    if (parsed.planHint) {
      const isAuthoritative = parsed.benefitId === 'google_one';
      const shouldUpdatePlan =
        isAuthoritative ||
        current.planDetection.detectedPlanId === null ||
        current.planDetection.detectedPlanId === 'free';

      if (shouldUpdatePlan) {
        current.planDetection = {
          ...current.planDetection,
          detectedPlanId: parsed.planHint.planId,
          detectedPlanRawName: parsed.planHint.rawName,
          detectedResetDay: parsed.planHint.resetDay ?? current.planDetection.detectedResetDay,
          detectedResetDateText:
            parsed.planHint.resetDateText ?? current.planDetection.detectedResetDateText,
          detectedAt: now,
        };
      }
    }

    return changed;
  });

  return { state, accountChanged };
}

export async function saveManualCalibration(
  benefitId: BenefitId,
  metrics: BenefitMetrics | null
): Promise<HubStorageState> {
  const { state } = await mutateState((current) => {
    const prev = current.benefits[benefitId] ?? createEmptyBenefit(benefitId);

    if (metrics === null) {
      current.benefits[benefitId] = {
        ...prev,
        manualOverride: null,
        source: prev.status === 'synced' ? 'auto' : 'default',
      };
    } else {
      current.benefits[benefitId] = {
        ...prev,
        source: 'manual',
        updatedAt: Date.now(),
        manualOverride: metrics,
        metrics,
        message: undefined,
      };
    }
  });
  return state;
}

export async function clearAllCache(): Promise<HubStorageState> {
  return withStateLock(async () => {
    const fresh = createInitialState();
    await saveState(fresh);
    return fresh;
  });
}

export async function exportBackupJson(): Promise<string> {
  const state = await loadState();
  const sanitizedBenefits = { ...state.benefits };
  for (const key of Object.keys(sanitizedBenefits) as BenefitId[]) {
    sanitizedBenefits[key] = { ...sanitizedBenefits[key], debugInfo: undefined };
  }
  const payload = {
    app: 'mcp-server-box AI Hub',
    exportedAt: new Date().toISOString(),
    data: {
      ...state,
      benefits: sanitizedBenefits,
      planDetection: {
        ...state.planDetection,
        detectedAccountLabel: undefined,
      },
      syncProgress: {
        ...state.syncProgress,
        running: false,
        mode: null,
        currentStep: 0,
        totalSteps: 0,
        currentTargetId: null,
        currentLabel: '',
        startedAt: null,
        updatedAt: null,
      },
    },
  };
  return JSON.stringify(payload, null, 2);
}

export async function importBackupJson(jsonText: string): Promise<HubStorageState> {
  const parsed = JSON.parse(jsonText) as { data?: unknown } | HubStorageState;
  const candidate =
    parsed && typeof parsed === 'object' && 'data' in parsed && parsed.data
      ? parsed.data
      : parsed;
  const normalized = normalizeState(candidate);
  normalized.syncProgress.running = false;
  normalized.syncProgress.startedAt = null;
  normalized.syncProgress.updatedAt = null;
  return withStateLock(async () => {
    await saveState(normalized);
    return normalized;
  });
}
