import { Button, Input, Modal, message } from 'antd';
import type { LoadedPlugin } from '../../api';
import { StatusChip } from '../../components/ui';
import styles from '../devPages.module.css';

const { TextArea } = Input;

export interface ChannelSendTarget {
  name: string;
  default_target?: string;
}

export interface ChannelSecondaryModalsProps {
  sendTargetChannel: ChannelSendTarget | null;
  sendOverrideTarget: string;
  sendText: string;
  sending: boolean;
  onCloseSend: () => void;
  onChangeSendOverrideTarget: (val: string) => void;
  onChangeSendText: (val: string) => void;
  onSendTest: () => void;

  manualInstallOpen: boolean;
  manualSpec: string;
  installingSpec: string | null;
  onCloseManualInstall: () => void;
  onChangeManualSpec: (val: string) => void;
  onInstallPlugin: (spec: string) => void;

  optionsPlugin: LoadedPlugin | null;
  optionsText: string;
  optionsJsonValid: boolean;
  savingOptions: boolean;
  onCloseOptions: () => void;
  onChangeOptionsText: (val: string) => void;
  onSavePluginOptions: () => void;
}

export function ChannelSecondaryModals({
  sendTargetChannel,
  sendOverrideTarget,
  sendText,
  sending,
  onCloseSend,
  onChangeSendOverrideTarget,
  onChangeSendText,
  onSendTest,
  manualInstallOpen,
  manualSpec,
  installingSpec,
  onCloseManualInstall,
  onChangeManualSpec,
  onInstallPlugin,
  optionsPlugin,
  optionsText,
  optionsJsonValid,
  savingOptions,
  onCloseOptions,
  onChangeOptionsText,
  onSavePluginOptions,
}: ChannelSecondaryModalsProps) {
  return (
    <>
      <Modal
        title={`发送测试消息 — ${sendTargetChannel?.name || ''}`}
        open={!!sendTargetChannel}
        onCancel={onCloseSend}
        onOk={onSendTest}
        confirmLoading={sending}
        okText="发送"
        cancelText="取消"
      >
        <div className="mb-stack-12">
          <div>
            <span className="mb-text-xs mb-muted">
              临时目标覆盖（留空则使用渠道默认目标: {sendTargetChannel?.default_target || '无'}）
            </span>
            <Input
              placeholder="可选 chat_id / channel_id / group:123"
              value={sendOverrideTarget}
              onChange={(e) => onChangeSendOverrideTarget(e.target.value)}
            />
          </div>
          <div>
            <span className="mb-text-xs mb-muted">消息内容（Ctrl/Cmd+Enter 立即发送）</span>
            <TextArea
              rows={4}
              value={sendText}
              onChange={(e) => onChangeSendText(e.target.value)}
              onKeyDown={(e) => {
                if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
                  e.preventDefault();
                  onSendTest();
                }
              }}
            />
          </div>
        </div>
      </Modal>

      <Modal
        title="手动安装 Magpie 渠道插件"
        open={manualInstallOpen}
        onCancel={onCloseManualInstall}
        onOk={() => onInstallPlugin(manualSpec)}
        confirmLoading={!!installingSpec}
        okText="安装"
        cancelText="取消"
      >
        <div className="mb-stack-8">
          <span className="mb-text-xs mb-muted">
            输入 npm 包名、@magpie-community/* 插件名、GitHub 仓库或本地插件目录路径：
          </span>
          <Input
            placeholder="例如: @magpie-community/page-feishu-sidebar"
            value={manualSpec}
            onChange={(e) => onChangeManualSpec(e.target.value)}
          />
        </div>
      </Modal>

      <Modal
        title={`插件设置 — ${optionsPlugin?.name || ''}`}
        open={!!optionsPlugin}
        onCancel={onCloseOptions}
        onOk={onSavePluginOptions}
        okButtonProps={{ disabled: !optionsJsonValid }}
        confirmLoading={savingOptions}
        okText="保存设置"
        cancelText="取消"
      >
        <div className="mb-stack-8">
          <div className="mb-row-between">
            <span className="mb-text-xs mb-muted">
              编辑插件 Options（JSON 格式，保存后自动热重载）：
            </span>
            <div className="mb-row">
              <StatusChip tone={optionsJsonValid ? 'success' : 'danger'}>
                {optionsJsonValid ? 'JSON 有效' : '语法错误'}
              </StatusChip>
              <Button
                size="small"
                type="text"
                onClick={() => {
                  try {
                    onChangeOptionsText(JSON.stringify(JSON.parse(optionsText), null, 2));
                  } catch {
                    message.error('JSON 语法错误，无法格式化');
                  }
                }}
              >
                格式化
              </Button>
            </div>
          </div>
          <TextArea
            rows={8}
            className={styles.monoTextarea}
            value={optionsText}
            onChange={(e) => onChangeOptionsText(e.target.value)}
            onKeyDown={(e) => {
              if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && optionsJsonValid) {
                e.preventDefault();
                onSavePluginOptions();
              }
            }}
          />
        </div>
      </Modal>
    </>
  );
}
