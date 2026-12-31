import { message } from 'antd';
import { GeminiWebGuideModal } from './GeminiWebGuideModal';
import {
  GeminiWebConnectionModal,
  GeminiWebModelsModal,
  GeminiWebSettingsModal,
  type BridgeAccountItem,
  type ExtTabInfo,
  type GeminiWebCatalog,
  type GeminiWebModel,
  type GeminiWebStatus,
} from './GeminiWebModals';
import { GeminiWebProfilesModal } from './GeminiWebProfilesModal';

interface GeminiWebModalsHostProps {
  isExtMode: boolean;
  status: GeminiWebStatus | null;
  bridgeAlive: boolean;
  bridgePath: string;
  extTabs: ExtTabInfo[];
  accounts: BridgeAccountItem[];
  catalog: GeminiWebCatalog | null;
  filteredModels: GeminiWebModel[];
  profilesModalOpen: boolean;
  onCloseProfiles: () => void;
  guideModalOpen: boolean;
  guideDefaultTab: 'compare' | 'extension' | 'sidecar' | 'upstream';
  onCloseGuide: () => void;
  connModalOpen: boolean;
  onCloseConn: () => void;
  settingsModalOpen: boolean;
  onCloseSettings: () => void;
  modelsModalOpen: boolean;
  onCloseModels: () => void;
  cookieInput: string;
  onChangeCookieInput: (val: string) => void;
  accountBusy: boolean;
  actionBusy: boolean;
  installing: boolean;
  isDirty: boolean;
  saving: boolean;
  portInput: number;
  externalUrlInput: string;
  binPathInput: string;
  defaultModelInput: string;
  defaultThinkingInput: string;
  contextLimitInput: number | null;
  continueSessionInput: boolean;
  autoStartInput: boolean;
  cdpAddressInput: string;
  timeoutInput: number;
  onChangePort: (val: number) => void;
  onChangeExternalUrl: (val: string) => void;
  onChangeBinPath: (val: string) => void;
  onChangeDefaultModel: (val: string) => void;
  onChangeDefaultThinking: (val: string) => void;
  onChangeContextLimit: (val: number | null) => void;
  onChangeContinueSession: (val: boolean) => void;
  onChangeAutoStart: (val: boolean) => void;
  onChangeCdpAddress: (val: string) => void;
  onChangeTimeout: (val: number) => void;
  modelSearch: string;
  modelFilter: 'all' | 'thinking' | 'multimodal';
  onChangeModelSearch: (val: string) => void;
  onChangeModelFilter: (val: 'all' | 'thinking' | 'multimodal') => void;
  onRotateExtensionToken: () => void;
  onExtTabAction: (tabId: number, act: 'stop' | 'new-chat') => void;
  onSelectExtTab: (tabId: number | null) => void;
  onSelectAccount: (id: string) => void;
  onSelectChatModel: (id: string) => void;
  onImportChrome: () => void;
  onImportCdp: () => void;
  onImportCookie: () => void;
  onToggleAccount: (id: string, en: boolean) => void;
  onFetchAccountUsage: (id: string) => void;
  onVerifyAccount: (id: string) => void;
  onDeleteAccount: (id: string) => void;
  onInstall: () => void;
  onStart: () => void;
  onStop: () => void;
  onKeepalive: (force: boolean) => void;
  onSaveConfig: () => void;
  onDiscardConfig: () => void;
}

export function GeminiWebModalsHost(props: GeminiWebModalsHostProps) {
  return (
    <>
      <GeminiWebProfilesModal
        open={props.profilesModalOpen}
        onClose={props.onCloseProfiles}
        extTabs={props.extTabs}
      />

      <GeminiWebGuideModal
        open={props.guideModalOpen}
        onClose={props.onCloseGuide}
        defaultTab={props.guideDefaultTab}
        status={props.status}
        bridgePath={props.bridgePath}
      />

      <GeminiWebConnectionModal
        open={props.connModalOpen}
        onClose={props.onCloseConn}
        isExtMode={props.isExtMode}
        status={props.status}
        bridgeAlive={props.bridgeAlive}
        extTabs={props.extTabs}
        accounts={props.accounts}
        cookieInput={props.cookieInput}
        onChangeCookieInput={props.onChangeCookieInput}
        accountBusy={props.accountBusy}
        actionBusy={props.actionBusy}
        installing={props.installing}
        onRotateExtensionToken={props.onRotateExtensionToken}
        onExtTabAction={props.onExtTabAction}
        onSelectExtTab={props.onSelectExtTab}
        onImportChrome={props.onImportChrome}
        onImportCdp={props.onImportCdp}
        onImportCookie={props.onImportCookie}
        onToggleAccount={props.onToggleAccount}
        onFetchAccountUsage={props.onFetchAccountUsage}
        onVerifyAccount={props.onVerifyAccount}
        onDeleteAccount={props.onDeleteAccount}
        onSelectAccount={props.onSelectAccount}
        onInstall={props.onInstall}
        onStart={props.onStart}
        onStop={props.onStop}
        onKeepalive={props.onKeepalive}
      />

      <GeminiWebSettingsModal
        open={props.settingsModalOpen}
        onClose={props.onCloseSettings}
        isExtMode={props.isExtMode}
        status={props.status}
        bridgePath={props.bridgePath}
        isDirty={props.isDirty}
        saving={props.saving}
        actionBusy={props.actionBusy}
        portInput={props.portInput}
        externalUrlInput={props.externalUrlInput}
        binPathInput={props.binPathInput}
        defaultModelInput={props.defaultModelInput}
        defaultThinkingInput={props.defaultThinkingInput}
        contextLimitInput={props.contextLimitInput}
        continueSessionInput={props.continueSessionInput}
        autoStartInput={props.autoStartInput}
        cdpAddressInput={props.cdpAddressInput}
        timeoutInput={props.timeoutInput}
        onChangePort={props.onChangePort}
        onChangeExternalUrl={props.onChangeExternalUrl}
        onChangeBinPath={props.onChangeBinPath}
        onChangeDefaultModel={props.onChangeDefaultModel}
        onChangeDefaultThinking={props.onChangeDefaultThinking}
        onChangeContextLimit={props.onChangeContextLimit}
        onChangeContinueSession={props.onChangeContinueSession}
        onChangeAutoStart={props.onChangeAutoStart}
        onChangeCdpAddress={props.onChangeCdpAddress}
        onChangeTimeout={props.onChangeTimeout}
        onRotateExtensionToken={props.onRotateExtensionToken}
        onSave={props.onSaveConfig}
        onDiscard={props.onDiscardConfig}
      />

      <GeminiWebModelsModal
        open={props.modelsModalOpen}
        onClose={props.onCloseModels}
        catalog={props.catalog}
        filteredModels={props.filteredModels}
        modelSearch={props.modelSearch}
        modelFilter={props.modelFilter}
        defaultModelInput={props.defaultModelInput}
        onChangeSearch={props.onChangeModelSearch}
        onChangeFilter={props.onChangeModelFilter}
        onSetDefaultModel={(id) => {
          props.onChangeDefaultModel(id);
          message.info(`已填入默认模型：${id}（请在「设置」弹窗中保存生效）`);
        }}
        onPickModelForChat={(id) => {
          if (props.isExtMode && id.startsWith('gemini-ext-tab-')) {
            const parsed = Number(id.replace('gemini-ext-tab-', ''));
            if (Number.isFinite(parsed)) props.onSelectExtTab(parsed);
          } else {
            props.onSelectChatModel(id);
          }
        }}
      />
    </>
  );
}
