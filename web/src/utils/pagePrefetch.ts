const prefetched = new Set<string>();

const PAGE_LOADERS: Record<string, () => Promise<unknown>> = {
  home: () => import('../pages/DashboardPage'),
  folders: () => import('../pages/WorkspacesPage'),
  tasks: () => import('../pages/TasksPage'),
  connections: () => import('../pages/TokensPage'),
  policies: () => import('../pages/ToolsPage'),
  activity: () => import('../pages/AuditPage'),
  plugins: () => import('../pages/PluginsPage'),
  plugin: () => import('../pages/PluginFramePage'),
  settings: () => import('../pages/SettingsPage'),
  cmd: () => import('../components/CommandPalette'),
};

const chatHubLoader = () => import('../pages/chatHub/ChatHubPage');

const PLUGIN_LOADERS: Record<string, () => Promise<unknown>> = {
  'chat-hub': chatHubLoader,
  'ai-chat': chatHubLoader,
  'sessions-usage': () => import('../pages/SessionsPage'),
  'magpie-gateway': () => import('../pages/settings/MagpieSettingsTab'),
  'quick-phrases': () => import('../pages/settings/QuickPhrasesSettingsTab'),
  tunnel: () => import('../pages/settings/TunnelSettingsTab'),
  'protocol-bridge': () => import('../pages/ProtocolBridgePage'),
  rustxng: () => import('../pages/RustXngPage'),
  'ops-toolbox': () => import('../pages/OpsToolboxPage'),
  'bot-factory': chatHubLoader,
  'gemini-api': () => import('../pages/GeminiApiPage'),
  'gemini-web': chatHubLoader,
  'gemini-web-console': () => import('../pages/geminiWeb/GeminiBridgeConsolePage'),
  channels: () => import('../pages/ChannelsPage'),
};

/**
 * Opportunistically warm up a lazy route chunk on hover/focus so clicking feels instantaneous.
 */
export function prefetchPage(key: string): void {
  if (prefetched.has(key)) return;
  const loader = PAGE_LOADERS[key];
  if (!loader) return;
  prefetched.add(key);
  loader().catch(() => {
    prefetched.delete(key);
  });
}

/**
 * Warm up both PluginFramePage and the specific built-in plugin chunk on hover/focus.
 */
export function prefetchPluginPage(pluginId: string): void {
  prefetchPage('plugin');
  const cacheKey = `plugin:${pluginId}`;
  if (prefetched.has(cacheKey)) return;
  const loader = PLUGIN_LOADERS[pluginId];
  if (!loader) return;
  prefetched.add(cacheKey);
  loader().catch(() => {
    prefetched.delete(cacheKey);
  });
}
