import { Suspense, lazy } from 'react';
import type { GeminiBridgeRuntime } from '../hooks/useGeminiBridgeRuntime';

const GeminiWebModalsHost = lazy(() =>
  import('../../geminiWeb/GeminiWebModalsHost').then((m) => ({
    default: m.GeminiWebModalsHost,
  }))
);

export interface HubModalsHostProps {
  geminiWebEnabled: boolean;
  bridge: GeminiBridgeRuntime;
  onSelectExtTab?: (tabKey: string | null) => void;
  onSelectSidecarModel?: (modelId: string) => void;
}

export function HubModalsHost({
  geminiWebEnabled,
  bridge,
  onSelectExtTab,
  onSelectSidecarModel,
}: HubModalsHostProps) {
  if (!geminiWebEnabled || !bridge.modals.anyModalOpen) {
    return null;
  }

  const effectiveIsExtMode =
    bridge.modals.modalModeOverride != null
      ? bridge.modals.modalModeOverride === 'extension'
      : bridge.isExtMode;

  const closeModal = (setter: (v: boolean) => void) => () => {
    setter(false);
    bridge.modals.setModalModeOverride(null);
  };

  return (
    <Suspense fallback={null}>
      <GeminiWebModalsHost
        isExtMode={effectiveIsExtMode}
        status={bridge.status}
        bridgeAlive={bridge.bridgeAlive}
        bridgePath={bridge.bridgePath}
        extTabs={bridge.extTabs}
        accounts={bridge.accounts}
        catalog={bridge.catalog}
        filteredModels={bridge.modals.filteredModels}
        profilesModalOpen={bridge.modals.profilesModalOpen}
        onCloseProfiles={closeModal(bridge.modals.setProfilesModalOpen)}
        guideModalOpen={bridge.modals.guideModalOpen}
        guideDefaultTab={bridge.modals.guideDefaultTab}
        onCloseGuide={closeModal(bridge.modals.setGuideModalOpen)}
        connModalOpen={bridge.modals.connModalOpen}
        onCloseConn={closeModal(bridge.modals.setConnModalOpen)}
        settingsModalOpen={bridge.modals.settingsModalOpen}
        onCloseSettings={closeModal(bridge.modals.setSettingsModalOpen)}
        modelsModalOpen={bridge.modals.modelsModalOpen}
        onCloseModels={closeModal(bridge.modals.setModelsModalOpen)}
        cookieInput={bridge.configInputs.cookieInput}
        onChangeCookieInput={bridge.configInputs.setCookieInput}
        accountBusy={bridge.accountBusy}
        actionBusy={bridge.actionBusy}
        installing={bridge.installing}
        isDirty={bridge.isDirty}
        saving={bridge.saving}
        portInput={bridge.configInputs.portInput}
        externalUrlInput={bridge.configInputs.externalUrlInput}
        binPathInput={bridge.configInputs.binPathInput}
        defaultModelInput={bridge.configInputs.defaultModelInput}
        defaultThinkingInput={bridge.configInputs.defaultThinkingInput}
        contextLimitInput={bridge.configInputs.contextLimitInput}
        continueSessionInput={bridge.configInputs.continueSessionInput}
        autoStartInput={bridge.configInputs.autoStartInput}
        cdpAddressInput={bridge.configInputs.cdpAddressInput}
        timeoutInput={bridge.configInputs.timeoutInput}
        onChangePort={bridge.configInputs.setPortInput}
        onChangeExternalUrl={bridge.configInputs.setExternalUrlInput}
        onChangeBinPath={bridge.configInputs.setBinPathInput}
        onChangeDefaultModel={bridge.configInputs.setDefaultModelInput}
        onChangeDefaultThinking={bridge.configInputs.setDefaultThinkingInput}
        onChangeContextLimit={bridge.configInputs.setContextLimitInput}
        onChangeContinueSession={bridge.configInputs.setContinueSessionInput}
        onChangeAutoStart={bridge.configInputs.setAutoStartInput}
        onChangeCdpAddress={bridge.configInputs.setCdpAddressInput}
        onChangeTimeout={bridge.configInputs.setTimeoutInput}
        modelSearch={bridge.modals.modelSearch}
        modelFilter={bridge.modals.modelFilter}
        onChangeModelSearch={bridge.modals.setModelSearch}
        onChangeModelFilter={bridge.modals.setModelFilter}
        onRotateExtensionToken={() => void bridge.handleRotateExtensionToken()}
        onExtTabAction={(tabKey, act) => void bridge.extSessions.handleExtTabAction(tabKey, act)}
        onSelectExtTab={(tabKey) => {
          bridge.setSelectedExtTabKey(tabKey);
          onSelectExtTab?.(tabKey);
        }}
        onSelectAccount={bridge.setSelectedAccountId}
        onSelectChatModel={(id) => {
          bridge.setSidecarModel(id);
          onSelectSidecarModel?.(id);
        }}
        onImportChrome={() => void bridge.sidecarActions.handleImportChrome()}
        onImportCdp={() => void bridge.sidecarActions.handleImportCdp()}
        onImportCookie={() => void bridge.sidecarActions.handleImportCookie()}
        onToggleAccount={(id, en) => void bridge.sidecarActions.handleToggleAccount(id, en)}
        onFetchAccountUsage={(id) => void bridge.sidecarActions.handleFetchAccountUsage(id)}
        onVerifyAccount={(id) => void bridge.sidecarActions.handleVerifyAccount(id)}
        onDeleteAccount={(id) => void bridge.sidecarActions.handleDeleteAccount(id)}
        onInstall={() => void bridge.sidecarActions.handleInstall()}
        onStart={() => void bridge.sidecarActions.handleStart()}
        onStop={() => void bridge.sidecarActions.handleStop()}
        onKeepalive={(force) => void bridge.sidecarActions.handleKeepalive(force)}
        onSaveConfig={() => void bridge.handleSaveConfig()}
        onDiscardConfig={() => bridge.status && bridge.syncFromStatus(bridge.status)}
      />
    </Suspense>
  );
}
