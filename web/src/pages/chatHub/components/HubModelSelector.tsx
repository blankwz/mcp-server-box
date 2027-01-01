import { useState } from 'react';
import { Button, Popconfirm, Popover, Space, Tag } from 'antd';
import {
  CheckOutlined,
  ChromeOutlined,
  CloudServerOutlined,
  DownOutlined,
  ReloadOutlined,
  RobotOutlined,
  SwapOutlined,
} from '@ant-design/icons';
import { StatusDot } from '../../../components/ui';
import type { MagpieModelItem } from '../../chat/chatTypes';
import { getExtTabKey } from '../../geminiWeb/geminiWebTypes';
import type { DirectTransportKind } from '../hubTypes';
import type { GeminiBridgeRuntime } from '../hooks/useGeminiBridgeRuntime';
import styles from '../chatHub.module.css';

export interface HubModelSelectorProps {
  aiChatEnabled: boolean;
  geminiWebEnabled: boolean;
  activeTransportKind: DirectTransportKind;
  // Magpie state
  magpieEnabled: boolean;
  magpieModels: MagpieModelItem[];
  selectedMagpieModel: string;
  refreshingMagpie: boolean;
  onRefreshMagpie: () => void;
  onPickMagpieModel: (modelId: string) => void;
  // Gemini Web Bridge runtime
  bridge: GeminiBridgeRuntime;
  onPickSidecarModel: (modelId: string, accountId?: string) => void;
  onPickExtTab: (tabKey: string | null) => void;
  placement?: 'topLeft' | 'bottomLeft';
  compact?: boolean;
}

export function HubModelSelector({
  aiChatEnabled,
  geminiWebEnabled,
  activeTransportKind,
  magpieEnabled,
  magpieModels,
  selectedMagpieModel,
  refreshingMagpie,
  onRefreshMagpie,
  onPickMagpieModel,
  bridge,
  onPickSidecarModel,
  onPickExtTab,
  placement = 'topLeft',
  compact = false,
}: HubModelSelectorProps) {
  const [open, setOpen] = useState(false);

  const activeLabel = (() => {
    if (activeTransportKind === 'magpie') {
      const found = magpieModels.find((m) => m.id === selectedMagpieModel);
      return (
        found?.display_name ||
        selectedMagpieModel ||
        (magpieEnabled ? '选择 API 模型' : 'API 网关未开启')
      );
    }
    if (activeTransportKind === 'gemini-ext') {
      if (bridge.activeExtTab) {
        const model = bridge.activeExtTab.model || 'Gemini 网页版';
        return `#${bridge.activeExtTab.tab_id} · ${model}`;
      }
      return 'Chrome 网页版（待连接）';
    }
    return bridge.sidecarModel || bridge.status?.default_model || 'gemini-auto';
  })();

  const channelTag =
    activeTransportKind === 'magpie'
      ? 'API'
      : activeTransportKind === 'gemini-ext'
        ? '网页'
        : '免API';

  const content = (
    <div className={styles.modelPopover}>
      {aiChatEnabled && (
        <div>
          <div className={styles.modelGroupTitle}>
            <Space size={4}>
              <RobotOutlined />
              <span>API 模型（Magpie）</span>
            </Space>
            <Button
              size="small"
              type="text"
              icon={<ReloadOutlined spin={refreshingMagpie} />}
              onClick={onRefreshMagpie}
            />
          </div>
          <div className={styles.modelGroupSub}>
            可读写本机项目文件、调用 MCP 工具，适合日常写代码
          </div>
          {!magpieEnabled ? (
            <div className="mb-text-xs mb-muted">Magpie 网关未开启（可在页面上方一键启用）</div>
          ) : magpieModels.length === 0 ? (
            <div className="mb-text-xs mb-muted">暂无可用 API 模型</div>
          ) : (
            <div className="mb-stack-4">
              {magpieModels.map((m) => {
                const isSelected =
                  activeTransportKind === 'magpie' && selectedMagpieModel === m.id;
                return (
                  <button
                    key={m.id}
                    type="button"
                    className={
                      isSelected
                        ? `${styles.modelOptionBtn} ${styles.modelOptionBtnActive}`
                        : styles.modelOptionBtn
                    }
                    onClick={() => {
                      onPickMagpieModel(m.id);
                      setOpen(false);
                    }}
                  >
                    <span className="mb-truncate">{m.display_name || m.id}</span>
                    {isSelected && <CheckOutlined />}
                  </button>
                );
              })}
            </div>
          )}
        </div>
      )}

      {geminiWebEnabled && (
        <div>
          <div className={styles.modelGroupTitle}>
            <Space size={4}>
              {bridge.isExtMode ? <ChromeOutlined /> : <CloudServerOutlined />}
              <span>
                {bridge.isExtMode ? '免 API 网页版（Chrome 插件）' : '免 API 边车（Sidecar）'}
              </span>
              <StatusDot
                status={bridge.status?.reachable ? 'ok' : bridge.status?.running ? 'warn' : 'idle'}
              />
            </Space>
            <Button
              size="small"
              type="text"
              icon={<ReloadOutlined spin={bridge.loading} />}
              onClick={() => void bridge.load()}
            />
          </div>
          <div className={styles.modelGroupSub}>
            {bridge.isExtMode
              ? '复用浏览器已登录的 Gemini 网页，不耗 API 额度'
              : '通过本地边车多账号轮换调用，不耗 API 额度'}
          </div>

          {bridge.isExtMode ? (
            <div className="mb-stack-4">
              {bridge.extTabs.length === 0 ? (
                <button
                  type="button"
                  className={
                    activeTransportKind === 'gemini-ext'
                      ? `${styles.modelOptionBtn} ${styles.modelOptionBtnActive}`
                      : styles.modelOptionBtn
                  }
                  onClick={() => {
                    onPickExtTab(null);
                    setOpen(false);
                  }}
                >
                  <span>Chrome 扩展自动调度（等待打开标签页）</span>
                  {activeTransportKind === 'gemini-ext' && <CheckOutlined />}
                </button>
              ) : (
                bridge.extTabs.map((tab) => {
                  const tabKey = getExtTabKey(tab);
                  const isSelected =
                    activeTransportKind === 'gemini-ext' &&
                    bridge.activeExtTabKey === tabKey;
                  return (
                    <button
                      key={tabKey}
                      type="button"
                      className={
                        isSelected
                          ? `${styles.modelOptionBtn} ${styles.modelOptionBtnActive}`
                          : styles.modelOptionBtn
                      }
                      onClick={() => {
                        onPickExtTab(tabKey);
                        setOpen(false);
                      }}
                    >
                      <span className="mb-truncate">
                        {tab.browser_label ? `${tab.browser_label} · ` : ''}#{tab.tab_id}{' '}
                        {tab.model || 'Gemini'} ({tab.title || '网页'})
                      </span>
                      {isSelected && <CheckOutlined />}
                    </button>
                  );
                })
              )}
            </div>
          ) : (
            <div className="mb-stack-4">
              <button
                type="button"
                className={
                  activeTransportKind === 'gemini-sidecar' && !bridge.sidecarModel
                    ? `${styles.modelOptionBtn} ${styles.modelOptionBtnActive}`
                    : styles.modelOptionBtn
                }
                onClick={() => {
                  onPickSidecarModel('');
                  setOpen(false);
                }}
              >
                <span>默认 ({bridge.status?.default_model || 'gemini-auto'})</span>
                {activeTransportKind === 'gemini-sidecar' && !bridge.sidecarModel && (
                  <CheckOutlined />
                )}
              </button>
              {(bridge.catalog?.models || []).map((m) => {
                const isSelected =
                  activeTransportKind === 'gemini-sidecar' && bridge.sidecarModel === m.id;
                return (
                  <button
                    key={m.id}
                    type="button"
                    className={
                      isSelected
                        ? `${styles.modelOptionBtn} ${styles.modelOptionBtnActive}`
                        : styles.modelOptionBtn
                    }
                    onClick={() => {
                      onPickSidecarModel(m.id);
                      setOpen(false);
                    }}
                  >
                    <span className="mb-truncate">{m.display_name || m.id}</span>
                    {isSelected && <CheckOutlined />}
                  </button>
                );
              })}
              {bridge.gems.map((g) => {
                const isSelected =
                  activeTransportKind === 'gemini-sidecar' && bridge.sidecarModel === g.id;
                return (
                  <button
                    key={g.id}
                    type="button"
                    className={
                      isSelected
                        ? `${styles.modelOptionBtn} ${styles.modelOptionBtnActive}`
                        : styles.modelOptionBtn
                    }
                    onClick={() => {
                      onPickSidecarModel(g.id, g.account_id);
                      setOpen(false);
                    }}
                  >
                    <span className="mb-truncate">
                      [{g.kind === 'deep_research' ? 'Deep Research' : 'Gem'}] {g.display_name}
                    </span>
                    {isSelected && <CheckOutlined />}
                  </button>
                );
              })}
            </div>
          )}

          {/* Mutually exclusive server-global backend_mode switch row */}
          <div className={`mb-mt-8 ${styles.modelSwitchRow}`}>
            <span>
              底层方式：{bridge.isExtMode ? 'Chrome 插件（推荐）' : '本地边车'}
            </span>
            <Popconfirm
              title={
                bridge.isExtMode
                  ? '切换免 API 底层方式为本地边车？'
                  : '切换免 API 底层方式为 Chrome 插件直控？'
              }
              description="两种方式为服务端二选一配置，切换后会自动刷新可用列表。"
              okText="确认切换"
              cancelText="取消"
              onConfirm={() => {
                const nextMode = bridge.isExtMode ? 'sidecar' : 'extension';
                void bridge.handleSwitchBackendMode(nextMode);
              }}
            >
              <Button
                size="small"
                type="link"
                icon={<SwapOutlined />}
                loading={bridge.actionBusy}
              >
                {bridge.isExtMode ? '改用边车' : '改用 Chrome 插件'}
              </Button>
            </Popconfirm>
          </div>
        </div>
      )}
    </div>
  );

  return (
    <Popover
      open={open}
      onOpenChange={setOpen}
      trigger="click"
      placement={placement}
      content={content}
    >
      <button
        type="button"
        className={
          compact
            ? `${styles.modelTriggerBtn} ${styles.modelTriggerBtnCompact}`
            : styles.modelTriggerBtn
        }
        aria-label="选择模型与对话通道"
      >
        <Tag
          color={
            activeTransportKind === 'magpie'
              ? 'geekblue'
              : activeTransportKind === 'gemini-ext'
                ? 'green'
                : 'purple'
          }
          className={styles.compactTag}
        >
          {channelTag}
        </Tag>
        <span className={styles.modelTriggerLabel}>{activeLabel}</span>
        <DownOutlined />
      </button>
    </Popover>
  );
}
