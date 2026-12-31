import type { BridgeTabInfo } from '../shared/types';
import {
  DEFAULT_GEMINI_PROFILE,
  loadStoredSiteProfiles,
  matchSiteProfile,
  type WebAiSiteProfile,
} from '../shared/siteProfiles';
import { isQuotaSyncTab } from './quotaSync';
import { getTabQueueDepth } from './tabQueue';

let cachedSiteProfiles: WebAiSiteProfile[] = [DEFAULT_GEMINI_PROFILE];
let activeTabs = new Map<number, BridgeTabInfo>();

export function getCachedSiteProfiles(): WebAiSiteProfile[] {
  return cachedSiteProfiles;
}

export function setCachedSiteProfiles(profiles: WebAiSiteProfile[]): void {
  if (Array.isArray(profiles) && profiles.length > 0) {
    cachedSiteProfiles = profiles;
  }
}

export function getActiveTabsMap(): Map<number, BridgeTabInfo> {
  return activeTabs;
}

export function isGeminiUsageUrl(url?: string): boolean {
  if (!url) return false;
  try {
    const parsed = new URL(url);
    return parsed.hostname === 'gemini.google.com' && /\/usage(?:\/|$)/i.test(parsed.pathname);
  } catch {
    return false;
  }
}

export async function ensureProfilesLoaded(): Promise<WebAiSiteProfile[]> {
  cachedSiteProfiles = await loadStoredSiteProfiles();
  return cachedSiteProfiles;
}

export function isAllowedTargetUrl(u: string): boolean {
  return (
    u.startsWith('https://gemini.google.com/') ||
    Boolean(matchSiteProfile(u, cachedSiteProfiles))
  );
}

export async function scanWebAiTabs(): Promise<BridgeTabInfo[]> {
  const profiles = await ensureProfilesLoaded();
  const urlPatterns = new Set<string>(['https://gemini.google.com/*']);
  for (const p of profiles) {
    if (!p.enabled) continue;
    for (const h of p.host_patterns || []) {
      const clean = String(h || '').trim().toLowerCase();
      if (clean) urlPatterns.add(`https://${clean}/*`);
    }
  }
  const tabs = await chrome.tabs.query({ url: Array.from(urlPatterns) });
  const next = new Map<number, BridgeTabInfo>();
  for (const tab of tabs) {
    if (!tab.id) continue;
    if (isQuotaSyncTab(tab.id)) continue;
    if (isGeminiUsageUrl(tab.url)) continue;
    const matchedProfile = matchSiteProfile(tab.url || '', profiles);
    if (!matchedProfile) continue;

    let model = matchedProfile.id === 'gemini' ? 'gemini-web' : matchedProfile.id;
    let busy = false;
    try {
      const info = await chrome.tabs.sendMessage(tab.id, { type: 'probe' });
      if (info && typeof info === 'object') {
        if (info.model) model = String(info.model);
        busy = Boolean(info.busy);
      }
    } catch {
      // Content script may still be loading
    }
    next.set(tab.id, {
      tab_id: tab.id,
      url: tab.url || '',
      title: tab.title || matchedProfile.name || 'Web AI',
      model,
      busy,
      site_id: matchedProfile.id,
      queue_depth: getTabQueueDepth(tab.id),
    });
  }
  activeTabs = next;
  return Array.from(activeTabs.values());
}
