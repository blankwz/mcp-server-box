import { Suspense, lazy } from 'react';
import { AuthScreen } from './components/AuthScreen';
import { AppShell } from './components/shell';
import { useAppController } from './components/shell/useAppController';
import { ConfirmDanger, ErrorBoundary, ListSkeleton } from './components/ui';
import { NavigationContext } from './utils/navigation';

const CommandPalette = lazy(() =>
  import('./components/CommandPalette').then((m) => ({ default: m.CommandPalette }))
);
const AuditPage = lazy(() =>
  import('./pages/AuditPage').then((m) => ({ default: m.AuditPage }))
);
const DashboardPage = lazy(() =>
  import('./pages/DashboardPage').then((m) => ({ default: m.DashboardPage }))
);
const PluginFramePage = lazy(() =>
  import('./pages/PluginFramePage').then((m) => ({ default: m.PluginFramePage }))
);
const PluginsPage = lazy(() =>
  import('./pages/PluginsPage').then((m) => ({ default: m.PluginsPage }))
);
const SettingsPage = lazy(() =>
  import('./pages/SettingsPage').then((m) => ({ default: m.SettingsPage }))
);
const TasksPage = lazy(() =>
  import('./pages/TasksPage').then((m) => ({ default: m.TasksPage }))
);
const TokensPage = lazy(() =>
  import('./pages/TokensPage').then((m) => ({ default: m.TokensPage }))
);
const ToolsPage = lazy(() =>
  import('./pages/ToolsPage').then((m) => ({ default: m.ToolsPage }))
);
const WorkspacesPage = lazy(() =>
  import('./pages/WorkspacesPage').then((m) => ({ default: m.WorkspacesPage }))
);
const UiShowcasePage = lazy(() =>
  import('./pages/__ui/UiShowcasePage').then((m) => ({ default: m.UiShowcasePage }))
);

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
    loginError,
    lockoutUntil,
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
        errorMessage={loginError}
        lockoutUntil={lockoutUntil}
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
        <ErrorBoundary
          resetKey={`${page}:${params.folder || ''}:${params.id || ''}`}
          onGoHome={() => navigate('home')}
        >
          <Suspense fallback={<ListSkeleton rows={6} />}>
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
          </Suspense>
        </ErrorBoundary>
      </AppShell>

      {cmdOpen && (
        <Suspense fallback={null}>
          <CommandPalette open={cmdOpen} onClose={() => setCmdOpen(false)} />
        </Suspense>
      )}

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
