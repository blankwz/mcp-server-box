import { apiFetch } from '../api';
export { isMagpieDependentPlugin } from './magpiePluginsMeta';

export const PLUGINS_CHANGED_EVENT = 'mcpbox:plugins-changed';

export function notifyPluginsChanged(): void {
  if (typeof window !== 'undefined') {
    window.dispatchEvent(new Event(PLUGINS_CHANGED_EVENT));
  }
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
