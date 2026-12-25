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
