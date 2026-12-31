import { apiFetch } from '../api';

export const PLUGINS_CHANGED_EVENT = 'mcpbox:plugins-changed';

export function notifyPluginsChanged(): void {
  if (typeof window !== 'undefined') {
    window.dispatchEvent(new Event(PLUGINS_CHANGED_EVENT));
  }
}

/**
 * Plugins whose core functionality completely depends on the local Magpie LLM gateway.
 */
const MAGPIE_DEPENDENT_IDS = new Set([
  'ai-chat',
  'builtin:ai-chat',
  'sessions-usage',
  'builtin:sessions-usage',
]);

export function isMagpieDependentPlugin(
  plugin: { id?: string; spec?: string } | string | null | undefined
): boolean {
  if (!plugin) return false;
  if (typeof plugin === 'string') {
    return MAGPIE_DEPENDENT_IDS.has(plugin.trim());
  }
  return Boolean(
    (plugin.id && MAGPIE_DEPENDENT_IDS.has(plugin.id.trim())) ||
      (plugin.spec && MAGPIE_DEPENDENT_IDS.has(plugin.spec.trim()))
  );
}

export interface ToggleMagpieResp {
  saved: boolean;
  enabled: boolean;
  base_url: string;
}

export async function toggleMagpieGateway(enabled: boolean): Promise<ToggleMagpieResp> {
  const res = await apiFetch<ToggleMagpieResp>('/api/admin/magpie/toggle', {
    method: 'POST',
    body: JSON.stringify({ enabled }),
  });
  notifyPluginsChanged();
  return res;
}
