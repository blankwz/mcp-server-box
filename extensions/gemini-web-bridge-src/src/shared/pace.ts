import type { Locale } from './i18n';
import type { BenefitRecord } from './types';

export type PaceWindowKind = '5h' | 'daily' | 'weekly';

export interface UsagePaceInfo {
  /** 按线性时间节奏推算（与快照采样时刻对齐）的应剩余百分比（0-100） */
  expectedRemainingPercent: number;
  /** 按线性时间节奏推算（与快照采样时刻对齐）的应已用百分比（0-100） */
  expectedUsedPercent: number;
  /** 实际剩余 - 预期剩余（>0 表示预留，<0 表示透支，保留 1 位小数） */
  deltaPercent: number;
  status: 'reserve' | 'overdraft';
}

export interface ResetWindowState {
  kind: PaceWindowKind;
  /** 按快照采样时刻推算的窗口重置时间戳（毫秒） */
  resetAtMs: number;
  /** 快照采样时刻距离窗口重置的剩余毫秒数 */
  remainingAtRefMs: number;
  /** 当前时刻是否已跨过重置时间点（nowMs >= resetAtMs） */
  expired: boolean;
}

const WINDOW_DURATION_MS: Record<PaceWindowKind, number> = {
  '5h': 5 * 60 * 60 * 1000,
  daily: 24 * 60 * 60 * 1000,
  weekly: 7 * 24 * 60 * 60 * 1000,
};

/** 解析相对倒计时文本（如 "2 小时 13 分后" / "5 天 9 小时后" / "3 hours, 27 minutes"）为毫秒 */
function parseDurationMs(segment: string): number | null {
  let totalMs = 0;
  let matched = false;

  const days = segment.match(/(\d+)\s*(?:天|days?)/i);
  if (days) {
    totalMs += Number(days[1]) * 24 * 60 * 60 * 1000;
    matched = true;
  }
  const hours = segment.match(/(\d+)\s*(?:小时|hours?|hrs?)/i);
  if (hours) {
    totalMs += Number(hours[1]) * 60 * 60 * 1000;
    matched = true;
  }
  const mins = segment.match(/(\d+)\s*(?:分钟?|minutes?|mins?)/i);
  if (mins) {
    totalMs += Number(mins[1]) * 60 * 1000;
    matched = true;
  }
  const secs = segment.match(/(\d+)\s*(?:秒|seconds?|secs?)/i);
  if (secs) {
    totalMs += Number(secs[1]) * 1000;
    matched = true;
  }

  return matched ? totalMs : null;
}

/** 解析具体重置时间点（如 "11月30日17:11" 或 "23:11"）相对于 referenceMs 的剩余毫秒数 */
function parseAbsoluteResetRemainingMs(segment: string, referenceMs: number): number | null {
  const refDate = new Date(referenceMs);

  // 1. M月D日 HH:MM（如 "11月30日17:11"）
  const mdTime = segment.match(/(\d{1,2})\s*月\s*(\d{1,2})\s*日\s*(\d{1,2}):(\d{2})/);
  if (mdTime) {
    const month = Number(mdTime[1]) - 1;
    const day = Number(mdTime[2]);
    const hour = Number(mdTime[3]);
    const minute = Number(mdTime[4]);
    let target = new Date(refDate.getFullYear(), month, day, hour, minute, 0, 0);
    // 跨年处理（如 12 月底看到 1 月初）
    if (target.getTime() < referenceMs - 24 * 60 * 60 * 1000) {
      target = new Date(refDate.getFullYear() + 1, month, day, hour, minute, 0, 0);
    }
    return Math.max(0, target.getTime() - referenceMs);
  }

  // 2. 纯时钟 HH:MM（如 "23:11" / "7:43"）
  const hhmm = segment.match(/(?:^|[:：\s])(\d{1,2}):(\d{2})(?:\b|$)/);
  if (hhmm) {
    const hour = Number(hhmm[1]);
    const minute = Number(hhmm[2]);
    if (hour >= 0 && hour <= 23 && minute >= 0 && minute <= 59) {
      const target = new Date(
        refDate.getFullYear(),
        refDate.getMonth(),
        refDate.getDate(),
        hour,
        minute,
        0,
        0
      );
      if (target.getTime() <= referenceMs) {
        target.setDate(target.getDate() + 1);
      }
      return Math.max(0, target.getTime() - referenceMs);
    }
  }

  return null;
}

/** 从 resetInfo 文本中按窗口类型拆分对应重置片段 */
function extractResetSegment(resetInfo: string, kind: PaceWindowKind): string | null {
  const parts = resetInfo
    .split(/[·•\n]/)
    .map((s) => s.trim())
    .filter(Boolean);

  if (kind === 'weekly') {
    return parts.find((p) => /每周|weekly/i.test(p)) ?? null;
  }
  if (kind === '5h') {
    return (
      parts.find((p) => /5\s*h|5\s*小时|当前窗口|current/i.test(p)) ??
      (parts.length === 1 && !/每周|weekly/i.test(parts[0]) ? parts[0] : null)
    );
  }
  return (
    parts.find((p) => /每日|今日|本日|当前|daily/i.test(p)) ??
    (parts.length === 1 && !/每周|weekly/i.test(parts[0]) ? parts[0] : null)
  );
}

/**
 * 检查 resetInfo 中指定窗口的重置时间状态：
 * - remainingAtRefMs 为快照采样时刻（referenceMs）距离重置的剩余时长；
 * - resetAtMs = refTime + remainingAtRefMs；
 * - expired 表示当前时刻 nowMs 已跨过重置时间点（nowMs >= resetAtMs）。
 */
export function inspectResetWindow(
  resetInfo: string | undefined,
  kind: PaceWindowKind,
  referenceMs?: number | null,
  nowMs = Date.now()
): ResetWindowState | null {
  if (!resetInfo) return null;

  const segment = extractResetSegment(resetInfo, kind);
  if (!segment) return null;

  const refTime = referenceMs && referenceMs > 0 ? referenceMs : nowMs;
  const rawRemainingAtRef =
    parseDurationMs(segment) ?? parseAbsoluteResetRemainingMs(segment, refTime);
  if (rawRemainingAtRef === null) return null;

  const resetAtMs = refTime + rawRemainingAtRef;
  return {
    kind,
    resetAtMs,
    remainingAtRefMs: rawRemainingAtRef,
    expired: nowMs >= resetAtMs,
  };
}

/**
 * 根据已用百分比、resetInfo 文本与窗口周期计算用量节奏（预留 / 透支）。
 * - 若当前时刻已跨过该窗口的重置点（nowMs >= resetAtMs），直接返回 null，避免 0% 钳位算出虚假「预留」；
 * - 未跨过重置点时，以快照采样时刻（referenceMs）对齐计算线性时间基准，避免用历史余量对比当前时间产生错位透支/预留。
 * - 实际剩余 > 线性时间剩余 => 预留（用得比时间慢，有余量）
 * - 实际剩余 < 线性时间剩余 => 透支（用得比时间快，需要注意节奏）
 */
export function computeUsagePace(
  usedPercent: number | undefined,
  resetInfo: string | undefined,
  kind: PaceWindowKind,
  referenceMs?: number | null,
  nowMs = Date.now()
): UsagePaceInfo | null {
  if (typeof usedPercent !== 'number' || !Number.isFinite(usedPercent) || !resetInfo) {
    return null;
  }

  const windowState = inspectResetWindow(resetInfo, kind, referenceMs, nowMs);
  if (!windowState || windowState.expired) {
    return null;
  }

  const windowMs = WINDOW_DURATION_MS[kind];
  const clampedRemainingAtRefMs = Math.max(0, Math.min(windowMs, windowState.remainingAtRefMs));

  const expectedRemaining = (clampedRemainingAtRefMs / windowMs) * 100;
  const expectedUsed = 100 - expectedRemaining;
  const actualRemaining = Math.max(0, Math.min(100, 100 - usedPercent));
  const rawDelta = actualRemaining - expectedRemaining;
  const roundedDelta = Math.round(rawDelta * 10) / 10;

  return {
    expectedRemainingPercent: Math.round(expectedRemaining * 10) / 10,
    expectedUsedPercent: Math.round(expectedUsed * 10) / 10,
    deltaPercent: roundedDelta,
    status: roundedDelta >= 0 ? 'reserve' : 'overdraft',
  };
}

/** 判断某条平台快照是否存在已跨过重置时间点的滚动窗口（仅针对有明确周期窗口的平台） */
export function hasExpiredResetWindow(
  record: Pick<BenefitRecord, 'id' | 'updatedAt' | 'metrics'>,
  nowMs = Date.now()
): boolean {
  if (!record.updatedAt || record.updatedAt <= 0) return false;
  const { resetInfo, secondaryResetInfo } = record.metrics;

  if (record.id === 'antigravity') {
    return Boolean(
      inspectResetWindow(resetInfo, '5h', record.updatedAt, nowMs)?.expired ||
        inspectResetWindow(resetInfo, 'weekly', record.updatedAt, nowMs)?.expired ||
        inspectResetWindow(secondaryResetInfo, '5h', record.updatedAt, nowMs)?.expired ||
        inspectResetWindow(secondaryResetInfo, 'weekly', record.updatedAt, nowMs)?.expired
    );
  }
  if (record.id === 'gemini') {
    return Boolean(
      inspectResetWindow(resetInfo, '5h', record.updatedAt, nowMs)?.expired ||
        inspectResetWindow(resetInfo, 'weekly', record.updatedAt, nowMs)?.expired
    );
  }
  if (record.id === 'notebooklm') {
    return Boolean(
      inspectResetWindow(resetInfo, 'daily', record.updatedAt, nowMs)?.expired ||
        inspectResetWindow(resetInfo, 'weekly', record.updatedAt, nowMs)?.expired
    );
  }
  return false;
}

function matchSegmentKind(
  part: string,
  totalParts: number,
  kinds: readonly PaceWindowKind[]
): PaceWindowKind | null {
  if (kinds.includes('weekly') && /每周|weekly/i.test(part)) {
    return 'weekly';
  }
  if (kinds.includes('5h') && /5\s*h|5\s*小时|当前窗口|current/i.test(part)) {
    return '5h';
  }
  if (kinds.includes('daily') && /每日|今日|本日|当前|daily/i.test(part)) {
    return 'daily';
  }
  if (totalParts === 1 && !/每周|weekly/i.test(part)) {
    return kinds.find((k) => k !== 'weekly') ?? null;
  }
  return null;
}

function getExpiredSegmentText(kind: PaceWindowKind, locale: Locale): string {
  if (locale === 'en') {
    if (kind === '5h') return '5h window reset (refresh)';
    if (kind === 'daily') return 'Daily window reset (refresh)';
    return 'Weekly limit reset (refresh)';
  }
  if (kind === '5h') return '5h 窗口已重置（待刷新）';
  if (kind === 'daily') return '每日窗口已重置（待刷新）';
  return '每周限额已重置（待刷新）';
}

export interface WindowResetDisplay {
  text: string;
  expired: boolean;
}

function stripWindowResetPrefix(text: string): string {
  return text
    .replace(
      /^(?:当前窗口重置|每周限额重置|当前重置|每日重置|每周重置|5\s*h\s*重置|5\s*小时重置|5\s*h\s*窗口|每周限额|重置时间|下次重置|5h\s+reset|weekly\s+reset|daily\s+reset|current\s+reset|next\s+reset|resets?)\s*[:：]?\s*/i,
      ''
    )
    .trim();
}

/**
 * 提取单个滚动窗口（5h / daily / weekly）的精简重置倒计时文案，供双圆环各自独立展示。
 */
export function getWindowResetDisplay(
  rawResetInfo: string | undefined,
  kind: PaceWindowKind,
  referenceMs: number | null | undefined,
  formatSegment: (segment: string) => string,
  nowMs = Date.now(),
  locale: Locale = 'zh'
): WindowResetDisplay | null {
  if (!rawResetInfo) return null;
  const segment = extractResetSegment(rawResetInfo, kind);
  if (!segment) return null;

  if (referenceMs && referenceMs > 0) {
    const state = inspectResetWindow(segment, kind, referenceMs, nowMs);
    if (state?.expired) {
      return {
        text: locale === 'en' ? 'Window reset' : '已重置 · 待刷新',
        expired: true,
      };
    }
  }

  const formatted = formatSegment(segment);
  const cleaned = stripWindowResetPrefix(formatted);
  return {
    text: cleaned || formatted,
    expired: false,
  };
}

/**
 * 格式化展示重置时间文案：若某个滚动窗口已过重置时间点，替换其静态倒计时为「窗口已重置（待刷新）」，
 * 避免过期快照继续展示「5h 重置：10 分后」等误导性文案。
 */
export function formatResetInfoWithExpiry(
  rawResetInfo: string,
  kinds: readonly PaceWindowKind[],
  referenceMs: number | null | undefined,
  formatSegment: (segment: string) => string,
  nowMs = Date.now(),
  locale: Locale = 'zh'
): { text: string; hasExpired: boolean } {
  const parts = rawResetInfo
    .split(/[·•\n]/)
    .map((s) => s.trim())
    .filter(Boolean);

  if (parts.length === 0) {
    return { text: formatSegment(rawResetInfo), hasExpired: false };
  }

  let hasExpired = false;
  const rendered = parts.map((part) => {
    const kind = matchSegmentKind(part, parts.length, kinds);
    if (kind && referenceMs && referenceMs > 0) {
      const state = inspectResetWindow(part, kind, referenceMs, nowMs);
      if (state?.expired) {
        hasExpired = true;
        return getExpiredSegmentText(kind, locale);
      }
    }
    return formatSegment(part);
  });

  return { text: rendered.join(' · '), hasExpired };
}
