import { Suspense, lazy, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { XProvider } from '@ant-design/x';
import { Alert, Button, Input, Modal, Space, message } from 'antd';
import { AppstoreOutlined, PoweroffOutlined } from '@ant-design/icons';
import { apiFetch } from '../../api';
import { EmptyState, ListSkeleton } from '../../components/ui';
import { useNavigation } from '../../utils/navigation';
import { useResponsive } from '../../utils/responsive';
import {
  computeChatHubAvailability,
  resolveChatHubRouteIntent,
  type ChatHubChannel,
  type ChatHubPluginId,
  type ChatHubSection,
} from '../../utils/chatHubPluginsMeta';
import type { BotBlueprintItem } from '../bots/botFactoryTypes';
import { ASSISTANT_PRESETS } from '../chat/chatTypes';
import { buildExtTabModelId } from '../geminiWeb/geminiWebTypes';
import { ChatHubContext } from './ChatHubContext';
import { useDirectChatController } from './hooks/useDirectChatController';
import { useGeminiBridgeRuntime, type BridgeModalName } from './hooks/useGeminiBridgeRuntime';
import { useBotFactoryController } from './hooks/useBotFactoryController';
import { HubLeftSidebar } from './components/HubLeftSidebar';
import { HubTopToolbar } from './components/HubTopToolbar';
import { DirectChatPane } from './components/DirectChatPane';
import { HubModalsHost } from './components/HubModalsHost';
import { BotSettingsDrawerHost } from './components/BotSettingsDrawerHost';
import { HubQuickGuideModal } from './components/HubQuickGuideModal';
import type { HubRouteIconDockProps } from './components/HubRouteIconDock';
import {
  resolveActiveHubRoute,
  type HubRouteId,
  type HubTopologyGraphProps,
} from './components/HubTopologyGraph';
import styles from './chatHub.module.css';

const BotCollabPane = lazy(() =>
  import('./components/BotCollabPane').then((m) => ({ default: m.BotCollabPane }))
);

const PLUGIN_LABELS: Record<ChatHubPluginId, string> = {
  'ai-chat': 'AI 对话',
  'gemini-web': 'Gemini Web 逆向桥接',
  'bot-factory': 'Bot 工厂',
};

export function ChatHubPage() {
  const { plugins, params, navigate, refreshPlugins, refreshStatus } = useNavigation();
  const { isMobile } = useResponsive();

  const availability = useMemo(() => computeChatHubAvailability(plugins), [plugins]);
  const initialIntent = useMemo(
    () =>
      resolveChatHubRouteIntent(
        {
          id: params.id,
          section: params.section,
          channel: params.channel,
          open: params.open,
        },
        availability
      ),
    // Initial computation only; subsequent param updates synced via effect below
    // eslint-disable-next-line react-hooks/exhaustive-deps
    []
  );

  const [section, setSection] = useState<ChatHubSection>(initialIntent.section);
  const [activeChannel, setActiveChannel] = useState<ChatHubChannel>(initialIntent.channel);
  const [degradedFrom, setDegradedFrom] = useState<ChatHubPluginId | undefined>(
    initialIntent.degradedFrom
  );
  const [leftSidebarOpen, setLeftSidebarOpen] = useState<boolean>(() => !isMobile);
  const [rightPanelOpen, setRightPanelOpen] = useState<boolean>(false);
  const [quickGuideOpen, setQuickGuideOpen] = useState<boolean>(false);
  const [topologyFocusedRoute, setTopologyFocusedRoute] = useState<HubRouteId>('magpie');
  const [enablingPluginId, setEnablingPluginId] = useState<string | null>(null);
  const [botSidebarHostEl, setBotSidebarHostEl] = useState<HTMLDivElement | null>(null);

  const handleBotSidebarHostRef = useCallback((el: HTMLDivElement | null) => {
    setBotSidebarHostEl(el);
  }, []);

  // Bridge runtime: polls ONLY when gemini-web is enabled AND (active channel is gemini-web OR a bridge modal is open)
  const bridge = useGeminiBridgeRuntime({
    enabled: availability.geminiWebEnabled,
    pollingActive:
      availability.geminiWebEnabled && section === 'direct' && activeChannel === 'gemini-web',
  });

  // Direct chat controller (Magpie + Sidecar + Chrome Extension)
  const directController = useDirectChatController({
    aiChatEnabled: availability.aiChatEnabled,
    geminiWebEnabled: availability.geminiWebEnabled,
    activeChannel,
    onChangeChannel: setActiveChannel,
    bridge,
  });

  // Bot Factory controller (full poll when in bot section, lightweight 30s NeedsYou poll when in direct section)
  const botController = useBotFactoryController({
    enabled: availability.botFactoryEnabled,
    pollingActive: availability.botFactoryEnabled && section === 'bot',
    initialWs: params.ws,
  });

  // Sync deep-link route params cleanly without remounting ChatHubPage
  const lastIntentSigRef = useRef<string>('');
  const userPickedChannelRef = useRef<boolean>(false);
  useEffect(() => {
    const sig = `${params.id || ''}|${params.section || ''}|${params.channel || ''}|${params.open || ''}|${params.tab || ''}|${availability.enabledPluginIds.join(',')}`;
    if (sig === lastIntentSigRef.current) return;
    lastIntentSigRef.current = sig;

    const resolved = resolveChatHubRouteIntent(
      {
        id: params.id,
        section: params.section,
        channel: params.channel,
        open: params.open,
      },
      availability,
      { magpieGatewayEnabled: directController.magpieEnabled }
    );
    setSection(resolved.section);
    if (resolved.section === 'direct') {
      setActiveChannel(resolved.channel);
    }
    setDegradedFrom(resolved.degradedFrom);

    if (resolved.openModal && availability.geminiWebEnabled) {
      const m = resolved.openModal;
      if (m === 'settings' || m === 'connection' || m === 'profiles' || m === 'models' || m === 'guide') {
        bridge.modals.openModal(m);
      }
    }
    if (params.tab && availability.botFactoryEnabled) {
      const t = params.tab;
      if (t === 'bots' || t === 'schedule' || t === 'diagnostics' || t === 'cards') {
        botController.setSettingsTab(t);
        botController.setSettingsOpen(true);
      }
    }
  }, [
    params.id,
    params.section,
    params.channel,
    params.open,
    params.tab,
    availability,
    directController.magpieEnabled,
    bridge.modals,
    botController,
  ]);

  // Matrix Case 9: on generic chat-hub route, if Magpie gateway is off and gemini-web is available, auto-prefer gemini-web once
  const magpieAutoFallbackDoneRef = useRef<boolean>(false);
  useEffect(() => {
    if (
      magpieAutoFallbackDoneRef.current ||
      userPickedChannelRef.current ||
      !directController.magpieLoaded ||
      directController.magpieEnabled ||
      !availability.geminiWebEnabled ||
      params.channel === 'magpie' ||
      params.id === 'ai-chat'
    ) {
      return;
    }
    magpieAutoFallbackDoneRef.current = true;
    setActiveChannel('gemini-web');
  }, [
    directController.magpieLoaded,
    directController.magpieEnabled,
    availability.geminiWebEnabled,
    params.channel,
    params.id,
  ]);

  // Keep mobile sidebar closed by default when resizing down to mobile
  useEffect(() => {
    setLeftSidebarOpen(!isMobile);
  }, [isMobile]);

  const handleEnableSubPlugin = useCallback(
    async (pluginId: ChatHubPluginId) => {
      setEnablingPluginId(pluginId);
      try {
        await apiFetch(`/api/admin/plugins/${encodeURIComponent(pluginId)}/enabled`, {
          method: 'PUT',
          body: JSON.stringify({ enabled: true }),
        });
        message.success(`已启用「${PLUGIN_LABELS[pluginId]}」`);
        await refreshPlugins();
        await refreshStatus();
      } catch (e: unknown) {
        message.error(e instanceof Error ? e.message : '启用失败');
      } finally {
        setEnablingPluginId(null);
      }
    },
    [refreshPlugins, refreshStatus]
  );

  const openBridgeModal = useCallback(
    (name: BridgeModalName) => {
      if (!availability.geminiWebEnabled) return;
      bridge.modals.openModal(name);
    },
    [availability.geminiWebEnabled, bridge.modals]
  );

  const openBotSettings = useCallback(
    (tab?: 'bots' | 'schedule' | 'diagnostics' | 'cards') => {
      if (!availability.botFactoryEnabled) return;
      if (tab) botController.setSettingsTab(tab);
      botController.setSettingsOpen(true);
      if (botController.accounts.length === 0) {
        void botController.load(true);
      }
    },
    [availability.botFactoryEnabled, botController]
  );

  // Sync section switches to URL hash cleanly (zero remount via AppShell transitionKey normalization)
  const handleSelectSection = useCallback(
    (next: ChatHubSection) => {
      setSection(next);
      navigate('plugin', {
        id: 'chat-hub',
        section: next,
        ...(next === 'direct' ? { channel: activeChannel } : {}),
      });
    },
    [navigate, activeChannel]
  );

  // Unified interactive topology route switcher (1 click to switch section, channel, and bridge backend)
  const handleSelectHubRoute = useCallback(
    async (route: HubRouteId) => {
      if (route === 'bot') {
        if (!availability.botFactoryEnabled) return;
        handleSelectSection('bot');
        return;
      }
      userPickedChannelRef.current = true;
      if (route === 'magpie') {
        if (!availability.aiChatEnabled) return;
        setSection('direct');
        setActiveChannel('magpie');
        navigate('plugin', { id: 'chat-hub', section: 'direct', channel: 'magpie' });
        return;
      }
      if (!availability.geminiWebEnabled) return;
      const desiredBackend: 'extension' | 'sidecar' =
        route === 'gemini-ext' ? 'extension' : 'sidecar';
      setSection('direct');
      setActiveChannel('gemini-web');
      navigate('plugin', { id: 'chat-hub', section: 'direct', channel: 'gemini-web' });
      if (bridge.backendMode !== desiredBackend) {
        await bridge.handleSwitchBackendMode(desiredBackend);
      }
    },
    [
      availability.aiChatEnabled,
      availability.geminiWebEnabled,
      availability.botFactoryEnabled,
      handleSelectSection,
      navigate,
      bridge,
    ]
  );

  const activeHubRoute = resolveActiveHubRoute(section, directController.activeTransportKind);

  const openTopologyModal = useCallback(
    (focusRoute?: HubRouteId) => {
      setTopologyFocusedRoute(focusRoute ?? activeHubRoute);
      setQuickGuideOpen(true);
    },
    [activeHubRoute]
  );

  const routeDockProps: Omit<HubRouteIconDockProps, 'variant'> = useMemo(
    () => ({
      activeRoute: activeHubRoute,
      aiChatEnabled: availability.aiChatEnabled,
      geminiWebEnabled: availability.geminiWebEnabled,
      botFactoryEnabled: availability.botFactoryEnabled,
      magpieEnabled: directController.magpieEnabled,
      magpieOk: directController.magpieOk,
      magpieModelCount: directController.models.length,
      bridgeReachable: Boolean(bridge.status?.reachable),
      bridgeIsExtMode: bridge.isExtMode,
      extTabCount: bridge.extTabs.length,
      sidecarAccountCount: bridge.accounts.length,
      botCount: botController.activeAccountBots.length,
      needsYouCount: botController.needsYouCount,
      onOpenTopology: openTopologyModal,
    }),
    [
      activeHubRoute,
      availability.aiChatEnabled,
      availability.geminiWebEnabled,
      availability.botFactoryEnabled,
      directController.magpieEnabled,
      directController.magpieOk,
      directController.models.length,
      bridge.status?.reachable,
      bridge.isExtMode,
      bridge.extTabs.length,
      bridge.accounts.length,
      botController.activeAccountBots.length,
      botController.needsYouCount,
      openTopologyModal,
    ]
  );

  const topologyProps: HubTopologyGraphProps = useMemo(
    () => ({
      activeRoute: activeHubRoute,
      focusedRoute: topologyFocusedRoute,
      onFocusRoute: setTopologyFocusedRoute,
      aiChatEnabled: availability.aiChatEnabled,
      geminiWebEnabled: availability.geminiWebEnabled,
      botFactoryEnabled: availability.botFactoryEnabled,
      enablingPluginId,
      magpieEnabled: directController.magpieEnabled,
      magpieOk: directController.magpieOk,
      magpieModelCount: directController.models.length,
      enablingMagpie: directController.enablingMagpie,
      presetId: directController.presetId,
      presetName: directController.activePreset.name,
      presetDescription: directController.activePreset.description,
      temperature: directController.temperature,
      onChangePreset: (val) => {
        directController.setPresetId(val);
        const found = ASSISTANT_PRESETS.find((p) => p.id === val);
        if (found) {
          directController.setTemperature(found.temperature);
          directController.setMode(found.defaultMode);
        }
      },
      onChangeTemperature: (v) => directController.setTemperature(v),
      bridgeReachable: Boolean(bridge.status?.reachable),
      bridgeRunning: Boolean(bridge.status?.running),
      bridgeIsExtMode: bridge.isExtMode,
      bridgeActionBusy: bridge.actionBusy,
      extTabCount: bridge.extTabs.length,
      sidecarAccountCount: bridge.accounts.length,
      botCount: botController.activeAccountBots.length,
      needsYouCount: botController.needsYouCount,
      onSelectRoute: handleSelectHubRoute,
      onEnableSubPlugin: (pid) => void handleEnableSubPlugin(pid),
      onEnableMagpie: () => void directController.handleQuickEnableMagpie(),
      onOpenMagpieSettings: () => {
        setQuickGuideOpen(false);
        navigate('plugin', { id: 'magpie-gateway' });
      },
      onOpenCustomInstructions: () => {
        setQuickGuideOpen(false);
        directController.setInstDraft(directController.customInstructions);
        directController.setInstModalOpen(true);
      },
      onSyncServerThreads: () => {
        setQuickGuideOpen(false);
        void directController.store.syncServerThreads(true);
      },
      onStartSidecar: () => void bridge.sidecarActions.handleStart(),
      onStopSidecar: () => void bridge.sidecarActions.handleStop(),
      onOpenBridgeModal: (name, modeOverride) => {
        setQuickGuideOpen(false);
        bridge.modals.openModal(name, modeOverride);
      },
      onOpenBridgeConsole: (tab) => {
        setQuickGuideOpen(false);
        navigate('plugin', { id: 'gemini-web-console', ...(tab ? { tab } : {}) });
      },
      onRunBridgeDoctor: () => void bridge.handleDoctor(),
      onRefreshBridge: () => {
        void (async () => {
          try {
            await bridge.load();
            message.success('已刷新桥接状态');
          } catch (e: unknown) {
            message.error(e instanceof Error ? e.message : '刷新桥接状态失败');
          }
        })();
      },
      onOpenBotSettings: (tab) => {
        setQuickGuideOpen(false);
        openBotSettings(tab);
      },
      onOpenBotConnections: () => {
        setQuickGuideOpen(false);
        navigate('connections');
      },
    }),
    [
      activeHubRoute,
      topologyFocusedRoute,
      availability.aiChatEnabled,
      availability.geminiWebEnabled,
      availability.botFactoryEnabled,
      enablingPluginId,
      directController,
      bridge,
      botController.activeAccountBots.length,
      botController.needsYouCount,
      handleSelectHubRoute,
      handleEnableSubPlugin,
      navigate,
      openBotSettings,
    ]
  );

  // Phase 3: Bot channel -> "Sync Try Chat" in Direct Chat
  const startBotSyncChat = useCallback(
    (bot: BotBlueprintItem) => {
      if (!availability.directEnabled) {
        message.warning('请先启用「AI 对话」或「Gemini Web 逆向桥接」插件以使用同步试聊');
        return;
      }
      setSection('direct');
      navigate('plugin', {
        id: 'chat-hub',
        section: 'direct',
        channel: availability.aiChatEnabled ? 'magpie' : 'gemini-web',
      });
      directController.startSyncChatWithBot(bot);
    },
    [availability.directEnabled, availability.aiChatEnabled, navigate, directController]
  );

  // Phase 3: Bot dispatch -> push directly to Gemini Web Bridge (/api/admin/gemini-web/chat)
  const handlePushDispatchToBridge = useCallback(
    async (payload: {
      prompt: string;
      workspace: string;
      botName: string;
      dispatchIds: string[];
    }) => {
      if (!availability.geminiWebEnabled || !bridge.status?.reachable) {
        throw new Error('逆向桥接当前未在线');
      }
      const isExt = bridge.isExtMode;
      const model = isExt
        ? bridge.activeExtTab
          ? buildExtTabModelId(bridge.activeExtTab)
          : 'gemini-web-ext'
        : bridge.sidecarModel || bridge.status.default_model || undefined;
      await apiFetch('/api/admin/gemini-web/chat', {
        method: 'POST',
        body: JSON.stringify({
          prompt: payload.prompt,
          model,
          ...(isExt ? { stream: false, async_mode: true } : {}),
        }),
      });
      message.success(
        `已通过${isExt ? 'Chrome 扩展异步队列' : 'Sidecar'}直推派发单 ${payload.dispatchIds.join(', ')}`
      );
    },
    [
      availability.geminiWebEnabled,
      bridge.status?.reachable,
      bridge.status?.default_model,
      bridge.isExtMode,
      bridge.activeExtTab,
      bridge.sidecarModel,
    ]
  );

  const hubContextValue = useMemo(
    () => ({
      availability,
      section,
      setSection,
      activeChannel,
      setActiveChannel,
      needsYouCount: botController.needsYouCount,
      leftSidebarOpen,
      setLeftSidebarOpen,
      openBridgeModal,
      openBotSettings,
      startBotSyncChat,
    }),
    [
      availability,
      section,
      activeChannel,
      botController.needsYouCount,
      leftSidebarOpen,
      openBridgeModal,
      openBotSettings,
      startBotSyncChat,
    ]
  );

  // Case 8: all 3 sub-plugins are disabled -> unified onboarding empty state
  if (!availability.anyEnabled) {
    return (
      <div className="mb-surface">
        <EmptyState
          title="对话工作台未启用"
          description="请至少启用「AI 对话」「Gemini Web 逆向桥接」或「Bot 工厂」中的任意 1 个内置插件即可开启统一对话工作台。"
          action={
            <Space wrap>
              {(['ai-chat', 'gemini-web', 'bot-factory'] as const).map((pid) => (
                <Button
                  key={pid}
                  type={pid === 'ai-chat' ? 'primary' : 'default'}
                  icon={<PoweroffOutlined />}
                  loading={enablingPluginId === pid}
                  onClick={() => void handleEnableSubPlugin(pid)}
                >
                  启用 {PLUGIN_LABELS[pid]}
                </Button>
              ))}
              <Button icon={<AppstoreOutlined />} onClick={() => navigate('plugins')}>
                插件中心
              </Button>
            </Space>
          }
        />
      </div>
    );
  }

  return (
    <XProvider>
      <ChatHubContext.Provider value={hubContextValue}>
        <div
          className={
            isMobile ? `${styles.hubShell} ${styles.hubShellMobile}` : styles.hubShell
          }
        >
          <HubLeftSidebar
            isMobile={isMobile}
            open={leftSidebarOpen}
            onCloseMobile={() => setLeftSidebarOpen(false)}
            showSectionSwitcher={availability.showSectionSwitcher}
            section={section}
            onChangeSection={(next) => {
              handleSelectSection(next);
              if (isMobile) setLeftSidebarOpen(false);
            }}
            needsYouCount={botController.needsYouCount}
            hasActiveDirectStream={directController.hasActiveDirectStream}
            directController={directController}
            bridge={bridge}
            onBotSidebarHostRef={handleBotSidebarHostRef}
          />

          <main className={styles.mainWorkspace}>
            <HubTopToolbar
              isMobile={isMobile}
              section={section}
              leftSidebarOpen={leftSidebarOpen}
              onToggleLeftSidebar={() => setLeftSidebarOpen((v) => !v)}
              rightPanelOpen={rightPanelOpen}
              onToggleRightPanel={() => setRightPanelOpen((v) => !v)}
              directController={directController}
              bridge={bridge}
              botController={botController}
              routeDockProps={routeDockProps}
            />

            {degradedFrom && (
              <div className={styles.degradedBanner}>
                <Alert
                  type="info"
                  showIcon
                  closable
                  onClose={() => setDegradedFrom(undefined)}
                  message={`插件「${PLUGIN_LABELS[degradedFrom]}」当前已停用，已自动为你切换至可用通道`}
                  action={
                    <Space size={6}>
                      <Button
                        size="small"
                        type="primary"
                        loading={enablingPluginId === degradedFrom}
                        onClick={() => void handleEnableSubPlugin(degradedFrom)}
                      >
                        立即启用
                      </Button>
                      <Button size="small" onClick={() => navigate('plugins')}>
                        插件中心
                      </Button>
                    </Space>
                  }
                />
              </div>
            )}

            <div className={styles.paneBody}>
              {section === 'direct' && availability.directEnabled ? (
                <DirectChatPane
                  controller={directController}
                  bridge={bridge}
                  isMobile={isMobile}
                  rightPanelOpen={rightPanelOpen}
                  onCloseRightPanel={() => setRightPanelOpen(false)}
                  aiChatEnabled={availability.aiChatEnabled}
                  geminiWebEnabled={availability.geminiWebEnabled}
                  routeDockProps={routeDockProps}
                  onSwitchToGeminiWeb={() => {
                    userPickedChannelRef.current = true;
                    setActiveChannel('gemini-web');
                  }}
                  onOpenBotSection={() => void handleSelectHubRoute('bot')}
                  onPickMagpieModel={(modelId) => {
                    userPickedChannelRef.current = true;
                    setActiveChannel('magpie');
                    directController.setSelectedModel(modelId);
                  }}
                  onPickSidecarModel={(modelId, accountId) => {
                    userPickedChannelRef.current = true;
                    setActiveChannel('gemini-web');
                    bridge.setSidecarModel(modelId);
                    if (accountId !== undefined) bridge.setSelectedAccountId(accountId);
                  }}
                  onPickExtTab={(tabKey) => {
                    userPickedChannelRef.current = true;
                    setActiveChannel('gemini-web');
                    bridge.setSelectedExtTabKey(tabKey);
                  }}
                />
              ) : availability.botFactoryEnabled ? (
                <Suspense fallback={<ListSkeleton rows={6} />}>
                  <BotCollabPane
                    controller={botController}
                    pollingActive={section === 'bot'}
                    sidebarPortalTarget={botSidebarHostEl}
                    initialBotId={params.bot}
                    onSyncTryChat={availability.directEnabled ? startBotSyncChat : undefined}
                    geminiWebReachable={
                      availability.geminiWebEnabled && Boolean(bridge.status?.reachable)
                    }
                    onPushDispatchToBridge={handlePushDispatchToBridge}
                  />
                </Suspense>
              ) : null}
            </div>
          </main>

          <HubModalsHost
            geminiWebEnabled={availability.geminiWebEnabled}
            bridge={bridge}
            onSelectExtTab={() => setActiveChannel('gemini-web')}
            onSelectSidecarModel={() => setActiveChannel('gemini-web')}
          />

          <BotSettingsDrawerHost
            enabled={availability.botFactoryEnabled}
            controller={botController}
          />

          <Modal
            title="本机自定义指令（Custom Instructions）"
            open={directController.instModalOpen}
            onCancel={() => directController.setInstModalOpen(false)}
            onOk={() => void directController.handleSaveInstructions()}
            confirmLoading={directController.savingInst}
            okText="保存"
            cancelText="取消"
          >
            <div className="mb-stack-8">
              <Alert
                type="info"
                showIcon
                message="指令仅保存在本机并附带在 Ask / Agent 系统提示词中，不会改变工具权限或审批门规则，请勿填写密钥或密码。"
              />
              <Input.TextArea
                rows={4}
                maxLength={512}
                showCount
                placeholder="例如：优先用中文简洁回答，先给结论再列要点；修改代码前先说明影响范围。"
                value={directController.instDraft}
                onChange={(e) => directController.setInstDraft(e.target.value)}
                onKeyDown={(e) => {
                  if (
                    (e.ctrlKey || e.metaKey) &&
                    e.key === 'Enter' &&
                    !directController.savingInst
                  ) {
                    e.preventDefault();
                    void directController.handleSaveInstructions();
                  }
                }}
              />
            </div>
          </Modal>

          <HubQuickGuideModal
            open={quickGuideOpen}
            onClose={() => setQuickGuideOpen(false)}
            topologyProps={topologyProps}
            onOpenPlugins={() => navigate('plugins')}
          />
        </div>
      </ChatHubContext.Provider>
    </XProvider>
  );
}
