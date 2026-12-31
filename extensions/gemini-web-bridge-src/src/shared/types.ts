export type PlanId = 'free' | 'plus' | 'pro' | 'ultra_5x' | 'ultra_20x';

export type BenefitId =
  | 'google_one'
  | 'ai_studio'
  | 'flow'
  | 'colab'
  | 'gemini'
  | 'notebooklm'
  | 'antigravity'
  | 'ecosystem';

export type SyncableBenefitId =
  | 'google_one'
  | 'ai_studio'
  | 'flow'
  | 'colab'
  | 'gemini'
  | 'notebooklm'
  | 'antigravity';

export type DataSource = 'auto' | 'manual' | 'default';

export type SyncItemStatus =
  | 'idle'
  | 'synced'
  | 'unauthenticated'
  | 'fallback'
  | 'error';

export type ThemeMode = 'system' | 'light' | 'dark';

export type LanguageMode = 'system' | 'zh' | 'en';

export type ProgressBarMode = 'used' | 'remaining';

export interface BenefitMetrics {
  primaryText?: string;
  secondaryText?: string;
  percent?: number;
  secondaryPercent?: number;
  extraBars?: Array<{
    label: string;
    percent: number;
  }>;
  usedValue?: number;
  remainingValue?: number;
  totalValue?: number;
  unit?: string;
  resetInfo?: string;
  secondaryResetInfo?: string;
  note?: string;
}

export interface BenefitRecord {
  id: BenefitId;
  status: SyncItemStatus;
  source: DataSource;
  updatedAt: number | null;
  lastAttemptAt?: number | null;
  metrics: BenefitMetrics;
  message?: string;
  debugInfo?: {
    host: string;
    reason: string;
  };
  manualOverride?: BenefitMetrics | null;
}

export interface PlanDetectionState {
  detectedPlanId: PlanId | null;
  detectedPlanRawName?: string;
  detectedAccountLabel?: string;
  detectedResetDay: number | null;
  detectedResetDateText?: string;
  detectedAt: number | null;
}

export interface SyncProgressState {
  running: boolean;
  mode: 'all' | 'single' | null;
  currentStep: number;
  totalSteps: number;
  currentTargetId: SyncableBenefitId | null;
  currentLabel: string;
  startedAt?: number | null;
  updatedAt?: number | null;
  lastSyncedAt: number | null;
  lastCooldownUntil: number | null;
  autoSyncConsecutiveFailures?: number;
  autoSyncNextRetryAt?: number | null;
  lastError?: string;
}

export interface UserSettings {
  manualPlanOverride: PlanId | null;
  manualResetDay: number | null;
  theme: ThemeMode;
  language: LanguageMode;
  progressBarMode: ProgressBarMode;
  showUsagePace: boolean;
  cardOrder: BenefitId[];
  collapsedCards: BenefitId[];
  wasteAlertEnabled: boolean;
  autoSyncIntervalMinutes: number;
}

export interface HubStorageState {
  version: number;
  settings: UserSettings;
  planDetection: PlanDetectionState;
  syncProgress: SyncProgressState;
  benefits: Record<BenefitId, BenefitRecord>;
}

export interface ParsedSiteResult {
  benefitId: SyncableBenefitId;
  status: 'synced' | 'unauthenticated' | 'fallback';
  metrics: BenefitMetrics;
  message?: string;
  accountLabel?: string;
  debugInfo?: {
    host: string;
    reason: string;
  };
  redirectUrl?: string;
  planHint?: {
    planId: PlanId;
    rawName: string;
    resetDay?: number | null;
    resetDateText?: string;
  };
}

export interface BridgeTabInfo {
  tab_id: number;
  url: string;
  title: string;
  model: string;
  busy: boolean;
  site_id?: string;
  queue_depth?: number;
}

export interface BridgeStatusResponse {
  state: 'disconnected' | 'connecting' | 'connected';
  lastError: string;
  wsUrl: string;
  token: string;
  clientId?: string;
  browserLabel?: string;
  tabs: BridgeTabInfo[];
}

export type RuntimeMessage =
  | { type: 'SYNC_ALL'; force?: boolean; automatic?: boolean }
  | { type: 'SYNC_SINGLE'; benefitId: SyncableBenefitId }
  | { type: 'RECONCILE_SYNC_STATE' }
  | { type: 'RESET_AUTO_SYNC_BACKOFF' }
  | { type: 'PASSIVE_PARSE_RESULT'; payload: ParsedSiteResult }
  | { type: 'EXTRACT_PAGE_DATA'; benefitId: SyncableBenefitId }
  | { type: 'popup_status' }
  | { type: 'popup_save_and_connect'; wsUrl: string; token: string; browserLabel?: string }
  | { type: 'content_delta'; request_id: string; text: string };

export interface RuntimeResponse {
  ok: boolean;
  error?: string;
  cooldownRemainingMs?: number;
  updated?: boolean;
  data?: ParsedSiteResult;
}
