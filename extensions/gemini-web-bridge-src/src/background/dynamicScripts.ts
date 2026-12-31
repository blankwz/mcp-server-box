import type { WebAiSiteProfile } from '../shared/siteProfiles';

const DYNAMIC_SCRIPT_ID = 'mcpbox-dynamic-web-ai';

const STATIC_MANIFEST_HOSTS = new Set<string>([
  'one.google.com',
  'aistudio.google.com',
  'me.developers.google.com',
  'console.cloud.google.com',
  'flow.google.com',
  'labs.google',
  'colab.research.google.com',
  'gemini.google.com',
  'notebooklm.google.com',
  'notebook.google.com',
  'antigravity.google.com',
]);

export function collectDynamicMatchPatterns(profiles: WebAiSiteProfile[]): string[] {
  const matches = new Set<string>();
  for (const p of profiles) {
    if (!p.enabled) continue;
    for (const raw of p.host_patterns || []) {
      const host = raw.trim().toLowerCase().replace(/^https?:\/\//, '').replace(/\/.*$/, '');
      if (!host || STATIC_MANIFEST_HOSTS.has(host)) continue;
      matches.add(`https://${host}/*`);
    }
  }
  return Array.from(matches);
}

/**
 * Synchronizes dynamically registered content scripts for enabled custom Web AI site profiles
 * whose host permissions have already been granted by the user.
 */
export async function syncDynamicSiteScripts(profiles: WebAiSiteProfile[]): Promise<{
  registered: string[];
  ungranted: string[];
}> {
  if (!chrome.scripting || typeof chrome.scripting.registerContentScripts !== 'function') {
    return { registered: [], ungranted: [] };
  }

  const desired = collectDynamicMatchPatterns(profiles);
  const granted: string[] = [];
  const ungranted: string[] = [];

  for (const pattern of desired) {
    try {
      const hasPerm = await chrome.permissions.contains({ origins: [pattern] });
      if (hasPerm) {
        granted.push(pattern);
      } else {
        ungranted.push(pattern);
      }
    } catch {
      ungranted.push(pattern);
    }
  }

  try {
    await chrome.scripting.unregisterContentScripts({ ids: [DYNAMIC_SCRIPT_ID] });
  } catch {
    // Ignore when not previously registered
  }

  if (granted.length > 0) {
    try {
      await chrome.scripting.registerContentScripts([
        {
          id: DYNAMIC_SCRIPT_ID,
          matches: granted,
          js: ['content.js'],
          runAt: 'document_idle',
        },
      ]);
    } catch {
      // Ignore registration conflicts
    }
  }

  return { registered: granted, ungranted };
}
