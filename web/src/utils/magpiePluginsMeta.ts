/**
 * Pure metadata helpers for Magpie-dependent plugins (zero browser/API imports for Node unit tests).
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
