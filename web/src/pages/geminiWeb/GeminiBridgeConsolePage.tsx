import { useCallback, useMemo, useState } from 'react';
import { Button, Tabs, message } from 'antd';
import {
  ApiOutlined,
  BookOutlined,
  ChromeOutlined,
  CloudServerOutlined,
  MessageOutlined,
  ReloadOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../../api';
import { StatusChip, StatusDot } from '../../components/ui';
import { useNavigation } from '../../utils/navigation';
import {
  buildExtTabQuery,
  findExtTabByKey,
  type ExtTabInfo,
} from './geminiWebTypes';
import { useGeminiWebConfig } from './useGeminiWebConfig';
import { useGeminiWebSidecarActions } from './useGeminiWebSidecarActions';
import { ToApiGatewayTab } from './console/ToApiGatewayTab';
import { ChromeControlTab } from './console/ChromeControlTab';
import { SidecarEngineTab } from './console/SidecarEngineTab';
import { GuideAndDoctorTab } from './console/GuideAndDoctorTab';
import styles from '../plugins/pluginWorkbench.module.css';

export type BridgeConsoleTabKey = 'to-api' | 'chrome' | 'sidecar' | 'guide';

function normalizeConsoleTab(raw?: string): BridgeConsoleTabKey {
  if (raw === 'chrome' || raw === 'sidecar' || raw === 'guide' || raw === 'to-api') {
    return raw;
  }
  return 'to-api';
}

const noopStr = () => {};
const noopBool = () => {};
const noopNullableStr = () => {};

export function GeminiBridgeConsolePage() {
  const { params, navigate } = useNavigation();
  const activeTab = normalizeConsoleTab(params.tab);

  const [actionBusy, setActionBusy] = useState(false);
  const [accountBusy, setAccountBusy] = useState(false);
  const [installing, setInstalling] = useState(false);

  const config = useGeminiWebConfig({
    enabled: true,
    pollingActive: true,
    alwaysFetchSidecar: true,
    setActionBusy,
    setChatNewTabSession: noopBool,
    setSelectedExtTabKey: noopNullableStr,
    setSelectedAccountId: noopStr,
    setChatModel: noopStr,
  });

  const sidecarActions = useGeminiWebSidecarActions({
    cdpAddressInput: config.cdpAddressInput,
    cookieInput: config.cookieInput,
    selectedAccountId: '',
    setInstalling,
    setActionBusy,
    setAccountBusy,
    setCookieInput: config.setCookieInput,
    setSelectedAccountId: noopStr,
    load: config.load,
  });

  const extTabs = useMemo<ExtTabInfo[]>(
    () => config.status?.extension_tabs || [],
    [config.status?.extension_tabs]
  );

  const handleTabChange = useCallback(
    (nextKey: string) => {
      navigate('plugin', { id: 'gemini-web-console', tab: nextKey });
    },
    [navigate]
  );

  const handleExtTabAction = useCallback(
    async (tabKey: string, action: 'stop' | 'new-chat') => {
      const target = findExtTabByKey(extTabs, tabKey);
      if (!target) {
        message.warning('未找到目标 Chrome 标签页');
        return;
      }
      setActionBusy(true);
      try {
        await apiFetch(
          `/api/admin/gemini-web/extension/tabs/${target.tab_id}/${action}${buildExtTabQuery(target)}`,
          { method: 'POST' }
        );
        message.success(
          action === 'stop'
            ? `已中止标签页 #${target.tab_id} 生成`
            : `已让标签页 #${target.tab_id} 开启新对话`
        );
        await config.load(true);
      } catch (e: unknown) {
        message.error(e instanceof Error ? e.message : '执行标签页控制失败');
      } finally {
        setActionBusy(false);
      }
    },
    [extTabs, config]
  );

  const chromeOnline = Boolean(config.status?.extension_connected && extTabs.length > 0);
  const sidecarOnline = Boolean(config.status?.sidecar_reachable);

  return (
    <div className="mb-stack-16">
      {/* Top Dual-Engine Telemetry Strip */}
      <div className={styles.telemetryStrip}>
        <div className={styles.telemetryLeft}>
          <div className={styles.statusHero}>
            <StatusDot status={chromeOnline || sidecarOnline ? 'ok' : 'warn'} />
            <span>Web 逆向桥接控制台</span>
          </div>
          <StatusChip tone={config.status?.to_api_enabled !== false ? 'success' : 'warning'}>
            To-API {config.status?.to_api_enabled !== false ? '已启用' : '已关闭'}
          </StatusChip>
          <StatusChip tone={chromeOnline ? 'success' : 'neutral'}>
            Chrome：{chromeOnline ? `${extTabs.length} 标签页` : '未就绪'}
          </StatusChip>
          <StatusChip tone={sidecarOnline ? 'success' : 'neutral'}>
            Go 边车：{sidecarOnline ? `${config.status?.sidecar_available_models ?? 0} 模型` : '未运行'}
          </StatusChip>
        </div>

        <div className={styles.telemetryRight}>
          <Button
            size="small"
            icon={<ReloadOutlined />}
            loading={config.loading}
            onClick={() => void config.load()}
          >
            刷新状态
          </Button>
          <Button
            size="small"
            type="primary"
            icon={<MessageOutlined />}
            onClick={() =>
              navigate('plugin', { id: 'chat-hub', section: 'direct', channel: 'gemini-web' })
            }
          >
            进入对话工作台
          </Button>
        </div>
      </div>

      {/* 4 Structured Sections */}
      <Tabs
        activeKey={activeTab}
        onChange={handleTabChange}
        items={[
          {
            key: 'to-api',
            label: (
              <span className="mb-row">
                <ApiOutlined />
                <span>To-API 对外网关</span>
              </span>
            ),
            children: (
              <ToApiGatewayTab
                status={config.status}
                actionBusy={actionBusy}
                saving={config.saving}
                isDirty={config.isDirty}
                toApiEnabled={config.toApiEnabledInput}
                toApiLoopbackNoAuth={config.toApiLoopbackNoAuthInput}
                toApiSessionMode={config.toApiSessionModeInput}
                onChangeToApiEnabled={config.setToApiEnabledInput}
                onChangeLoopbackNoAuth={config.setToApiLoopbackNoAuthInput}
                onChangeSessionMode={config.setToApiSessionModeInput}
                onRotateToApiKey={() => void config.handleRotateToApiKey()}
                onSaveConfig={() => void config.handleSaveConfig()}
                onDiscardConfig={() => config.status && config.syncFromStatus(config.status)}
                onSwitchTab={(t) => handleTabChange(t)}
              />
            ),
          },
          {
            key: 'chrome',
            label: (
              <span className="mb-row">
                <ChromeOutlined />
                <span>Chrome 同步控制</span>
              </span>
            ),
            children: (
              <ChromeControlTab
                status={config.status}
                extTabs={extTabs}
                actionBusy={actionBusy}
                saving={config.saving}
                isDirty={config.isDirty}
                timeoutInput={config.timeoutInput}
                continueSessionInput={config.continueSessionInput}
                onChangeTimeout={config.setTimeoutInput}
                onChangeContinueSession={config.setContinueSessionInput}
                onRotateExtensionToken={() => void config.handleRotateExtensionToken()}
                onExtTabAction={(k, act) => void handleExtTabAction(k, act)}
                onGoToChatWithTab={() =>
                  navigate('plugin', { id: 'chat-hub', section: 'direct', channel: 'gemini-web' })
                }
                onSaveConfig={() => void config.handleSaveConfig()}
                onDiscardConfig={() => config.status && config.syncFromStatus(config.status)}
              />
            ),
          },
          {
            key: 'sidecar',
            label: (
              <span className="mb-row">
                <CloudServerOutlined />
                <span>Go 边车引擎</span>
              </span>
            ),
            children: (
              <SidecarEngineTab
                status={config.status}
                sidecarCatalog={config.sidecarCatalog}
                accounts={config.accounts}
                installing={installing}
                actionBusy={actionBusy}
                accountBusy={accountBusy}
                saving={config.saving}
                isDirty={config.isDirty}
                portInput={config.portInput}
                externalUrlInput={config.externalUrlInput}
                binPathInput={config.binPathInput}
                defaultModelInput={config.defaultModelInput}
                defaultThinkingInput={config.defaultThinkingInput}
                contextLimitInput={config.contextLimitInput}
                continueSessionInput={config.continueSessionInput}
                autoStartInput={config.autoStartInput}
                cdpAddressInput={config.cdpAddressInput}
                timeoutInput={config.timeoutInput}
                cookieInput={config.cookieInput}
                onChangePort={config.setPortInput}
                onChangeExternalUrl={config.setExternalUrlInput}
                onChangeBinPath={config.setBinPathInput}
                onChangeDefaultModel={config.setDefaultModelInput}
                onChangeDefaultThinking={config.setDefaultThinkingInput}
                onChangeContextLimit={config.setContextLimitInput}
                onChangeContinueSession={config.setContinueSessionInput}
                onChangeAutoStart={config.setAutoStartInput}
                onChangeCdpAddress={config.setCdpAddressInput}
                onChangeTimeout={config.setTimeoutInput}
                onChangeCookieInput={config.setCookieInput}
                onInstall={() => void sidecarActions.handleInstall()}
                onStart={() => void sidecarActions.handleStart()}
                onStop={() => void sidecarActions.handleStop()}
                onKeepalive={(force) => void sidecarActions.handleKeepalive(force)}
                onImportChrome={() => void sidecarActions.handleImportChrome()}
                onImportCdp={() => void sidecarActions.handleImportCdp()}
                onImportCookie={() => void sidecarActions.handleImportCookie()}
                onToggleAccount={(id, en) => void sidecarActions.handleToggleAccount(id, en)}
                onFetchAccountUsage={(id) => void sidecarActions.handleFetchAccountUsage(id)}
                onVerifyAccount={(id) => void sidecarActions.handleVerifyAccount(id)}
                onDeleteAccount={(id) => void sidecarActions.handleDeleteAccount(id)}
                onGoToSidecarChat={() => {
                  void config.handleSwitchBackendMode('sidecar').then(() => {
                    navigate('plugin', {
                      id: 'chat-hub',
                      section: 'direct',
                      channel: 'gemini-web',
                    });
                  });
                }}
                onSaveConfig={() => void config.handleSaveConfig()}
                onDiscardConfig={() => config.status && config.syncFromStatus(config.status)}
              />
            ),
          },
          {
            key: 'guide',
            label: (
              <span className="mb-row">
                <BookOutlined />
                <span>接入指南与体检</span>
              </span>
            ),
            children: (
              <GuideAndDoctorTab status={config.status} onRefresh={() => void config.load(true)} />
            ),
          },
        ]}
      />
    </div>
  );
}
