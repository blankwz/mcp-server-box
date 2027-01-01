import type { RefObject } from 'react';
import { Button, Input, Select, Space, Switch, Tooltip } from 'antd';
import type { TextAreaRef } from 'antd/es/input/TextArea';
import { SendOutlined, ThunderboltOutlined } from '@ant-design/icons';
import type { WorkspaceItem } from '../../api';
import type { BotBlueprintItem } from './botFactoryTypes';
import type { SidebarChannelOption } from './BotChatroomSidebar';
import styles from './BotChatroomWorkspace.module.css';

interface Props {
  viewMode: 'project' | 'bot';
  currentWsLabel: string;
  hasActiveBotInBotMode: boolean;
  channelOptions: SidebarChannelOption[];
  workspaces: WorkspaceItem[];
  roomBots: BotBlueprintItem[];
  botModeTargetWsList: string[];
  targetBotId: string;
  sendWakeEmail: boolean;
  geminiWebReachable?: boolean;
  pushToBridge?: boolean;
  draft: string;
  sending: boolean;
  replyToTask: { taskId: string; workspace: string } | null;
  quickPrompts: string[];
  composerInputRef: RefObject<TextAreaRef>;
  onChangeTargetWsList: (next: string[]) => void;
  onToggleTargetWs: (wsKey: string) => void;
  onChangeTargetBotId: (botId: string) => void;
  onChangeSendWakeEmail: (checked: boolean) => void;
  onChangePushToBridge?: (checked: boolean) => void;
  onChangeDraft: (val: string) => void;
  onPickQuickPrompt: (prompt: string) => void;
  onCancelReplyToTask: () => void;
  onDispatch: () => void;
}

export function BotDispatchComposer({
  viewMode,
  currentWsLabel,
  hasActiveBotInBotMode,
  channelOptions,
  workspaces,
  roomBots,
  botModeTargetWsList,
  targetBotId,
  sendWakeEmail,
  geminiWebReachable = false,
  pushToBridge = false,
  draft,
  sending,
  replyToTask,
  quickPrompts,
  composerInputRef,
  onChangeTargetWsList,
  onToggleTargetWs,
  onChangeTargetBotId,
  onChangeSendWakeEmail,
  onChangePushToBridge,
  onChangeDraft,
  onPickQuickPrompt,
  onCancelReplyToTask,
  onDispatch,
}: Props) {
  return (
    <div className={styles.composer}>
      {replyToTask && (
        <div className={`mb-row ${styles.replyBanner}`}>
          <span>
            正在续做任务 <strong>{replyToTask.taskId}</strong>（项目：{replyToTask.workspace}，复用此任务卡不新建碎卡）
          </span>
          <Button size="small" type="link" onClick={onCancelReplyToTask}>
            取消续做
          </Button>
        </div>
      )}
      <div className={styles.composerBox}>
        <div className={styles.composerTop}>
          <div className={styles.composerControls}>
            {viewMode === 'bot' ? (
              <>
                {channelOptions
                  .filter((c) => c.key !== '__global__')
                  .slice(0, 6)
                  .map((c) => {
                    const picked = botModeTargetWsList.includes(c.key);
                    return (
                      <button
                        key={c.key}
                        type="button"
                        className={`${styles.projectPill} ${
                          picked ? styles.projectPillActive : ''
                        }`}
                        onClick={() => onToggleTargetWs(c.key)}
                      >
                        {c.label}
                      </button>
                    );
                  })}
                <Select
                  size="small"
                  mode="multiple"
                  maxTagCount="responsive"
                  showSearch
                  variant="borderless"
                  className={styles.wsMultiSelect}
                  allowClear
                  value={botModeTargetWsList}
                  onChange={(vals) => onChangeTargetWsList(vals)}
                  placeholder="搜索/多选项目..."
                  filterOption={(input, opt) => {
                    const q = input.trim().toLowerCase();
                    if (!q) return true;
                    const label = String(opt?.label || '').toLowerCase();
                    const search = String((opt as { search?: string })?.search || '').toLowerCase();
                    return label.includes(q) || search.includes(q);
                  }}
                  options={workspaces.map((w) => ({
                    label: w.name,
                    value: w.name,
                    search: [w.name, ...(w.aliases || [])].join(' '),
                  }))}
                />
              </>
            ) : (
              <Select
                size="small"
                variant="borderless"
                className={styles.botSelect}
                value={targetBotId || '__auto__'}
                onChange={(v) => onChangeTargetBotId(v === '__auto__' ? '' : v)}
                options={[
                  { label: '自动指派 Bot', value: '__auto__' },
                  ...roomBots.map((b) => ({
                    label: `${b.bot_kind === 'workflow' ? '[流程] ' : ''}${b.name}`,
                    value: b.id,
                  })),
                ]}
              />
            )}
          </div>
          <Space size={8}>
            {geminiWebReachable && onChangePushToBridge && (
              <Tooltip title="入队派发单后，立即通过逆向桥接（Chrome 扩展 / Sidecar）推送派发指令">
                <Switch
                  size="small"
                  checked={pushToBridge}
                  onChange={onChangePushToBridge}
                  checkedChildren="直推逆向"
                  unCheckedChildren="不直推"
                />
              </Tooltip>
            )}
            <Switch
              size="small"
              checked={sendWakeEmail}
              onChange={onChangeSendWakeEmail}
              checkedChildren="唤醒邮件"
              unCheckedChildren="仅入队"
            />
          </Space>
        </div>
        {!draft.trim() && quickPrompts.length > 0 && (
          <div className={styles.quickPromptBar}>
            <ThunderboltOutlined className={`mb-muted ${styles.iconXs}`} />
            {quickPrompts.map((qp) => (
              <button
                key={qp}
                type="button"
                className={styles.quickPromptChip}
                onClick={() => onPickQuickPrompt(qp)}
              >
                {qp}
              </button>
            ))}
          </div>
        )}
        <div className={styles.composerInputRow}>
          <Input.TextArea
            ref={composerInputRef}
            variant="borderless"
            className={styles.composerTextarea}
            value={draft}
            onChange={(e) => onChangeDraft(e.target.value)}
            placeholder={
              viewMode === 'bot' && hasActiveBotInBotMode
                ? botModeTargetWsList.length > 1
                  ? `已选 ${botModeTargetWsList.length} 个项目，留空直接批量执行默认流程，或输入统一要求（Ctrl+Enter 派单）`
                  : `输入项目名或任务要求（上方可多选项目，留空直接跑已选项目，Ctrl+Enter 派单）`
                : `给「${currentWsLabel}」下发任务（Ctrl+Enter 下发，Esc 取消续做）...`
            }
            autoSize={{ minRows: 2, maxRows: 4 }}
            onKeyDown={(e) => {
              if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
                e.preventDefault();
                onDispatch();
              } else if (e.key === 'Escape' && replyToTask) {
                e.preventDefault();
                onCancelReplyToTask();
              }
            }}
          />
          <Button
            type="primary"
            size="middle"
            icon={<SendOutlined />}
            loading={sending}
            onClick={onDispatch}
          >
            {viewMode === 'bot'
              ? botModeTargetWsList.length > 1
                ? `批量派单 (${botModeTargetWsList.length})`
                : '派单'
              : '下发'}
          </Button>
        </div>
      </div>
    </div>
  );
}
