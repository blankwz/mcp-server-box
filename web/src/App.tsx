import { AuthScreen } from './components/AuthScreen';
import { CommandPalette } from './components/CommandPalette';
import { AppShell } from './components/shell';
import { useAppController } from './components/shell/useAppController';
import { ConfirmDanger } from './components/ui';
import { AuditPage } from './pages/AuditPage';
import { DashboardPage } from './pages/DashboardPage';
import { PluginFramePage } from './pages/PluginFramePage';
import { PluginsPage } from './pages/PluginsPage';
import { SettingsPage } from './pages/SettingsPage';
import { TasksPage } from './pages/TasksPage';
import { TokensPage } from './pages/TokensPage';
import { ToolsPage } from './pages/ToolsPage';
import { WorkspacesPage } from './pages/WorkspacesPage';
import { UiShowcasePage } from './pages/__ui/UiShowcasePage';
import { NavigationContext } from './utils/navigation';

export default function App() {
  const {
    authed,
    authChecked,
    needsSetup,
    defaultUsername,
    serverVersion,
    page,
    params,
    status,
    plugins,
    recentBlockedCount,
    restartRequiredBind,
    loginLoading,
    pauseModalOpen,
    setPauseModalOpen,
    pauseSubmitting,
    modeSwitching,
    cmdOpen,
    setCmdOpen,
    navigate,
    loadStatus,
    handleInitialSetup,
    handleLogin,
    handleModeChange,
    executePauseAll,
    handleLogout,
    navCtxValue,
  } = useAppController();

  if (!authChecked) return null;

  if (needsSetup || !authed) {
    return (
      <AuthScreen
        mode={needsSetup ? 'setup' : 'login'}
        defaultUsername={defaultUsername}
        version={serverVersion || status?.version}
        loading={loginLoading}
        onSetup={handleInitialSetup}
        onLogin={handleLogin}
      />
    );
  }

  return (
    <NavigationContext.Provider value={navCtxValue}>
      <AppShell
        page={page}
        params={params}
        status={status}
        version={status?.version || serverVersion}
        username={defaultUsername}
        plugins={plugins}
        recentBlockedCount={recentBlockedCount}
        restartRequiredBind={restartRequiredBind}
        modeSwitching={modeSwitching}
        pauseSubmitting={pauseSubmitting}
        onNavigate={navigate}
        onOpenSearch={() => setCmdOpen(true)}
        onToggleWriteMode={(checked) => void handleModeChange(checked ? 'readwrite' : 'readonly')}
        onPauseClick={() => setPauseModalOpen(true)}
        onResumeClick={() => void executePauseAll(false)}
        onLogout={handleLogout}
      >
        {(page === 'home' || (page === '__ui' && !status?.dev_mode)) && (
          <DashboardPage
            status={status}
            onRefreshStatus={loadStatus}
            onNavigate={(target) => navigate(target)}
          />
        )}
        {page === '__ui' && status?.dev_mode && <UiShowcasePage />}
        {page === 'tasks' && <TasksPage />}
        {page === 'folders' && <WorkspacesPage />}
        {page === 'policies' && <ToolsPage />}
        {page === 'connections' && <TokensPage />}
        {page === 'activity' && <AuditPage />}
        {page === 'plugins' && <PluginsPage />}
        {page === 'plugin' && <PluginFramePage pluginId={params.id || ''} />}
        {page === 'settings' && (
          <SettingsPage onRefreshStatus={loadStatus} onRequireRelogin={handleLogout} />
        )}
      </AppShell>

      <CommandPalette open={cmdOpen} onClose={() => setCmdOpen(false)} />

      <ConfirmDanger
        open={pauseModalOpen}
        title="暂停所有 AI"
        description="确认后将立即断开所有 AI 的调用权限，并结束 AI 启动的全部后台程序与持久终端。"
        confirmWord="暂停"
        okText="确认暂停"
        loading={pauseSubmitting}
        onCancel={() => setPauseModalOpen(false)}
        onConfirm={() => void executePauseAll(true)}
      />
    </NavigationContext.Provider>
  );
}
