import { Button, Drawer, Input, Modal, Popconfirm, Select } from 'antd';
import { DeleteOutlined } from '@ant-design/icons';
import type { WorkspaceItem } from '../../api';
import styles from '../BotFactoryPage.module.css';

export interface BotEditableFields {
  id: string;
  name: string;
  owner_account?: string;
  workspace: string;
  cooldown_mins: number;
  notify_condition: string;
  prompt: string;
}

export interface BotAccountOption {
  key: string;
  name: string;
  kind: 'oauth' | 'token' | 'legacy';
}

export interface BotCadenceOption {
  label: string;
  mins: number;
}

export interface BotEditorDrawerAndModalProps<TBot extends BotEditableFields> {
  editingBot: TBot | null;
  savingEdit: boolean;
  accounts: BotAccountOption[];
  workspaces: WorkspaceItem[];
  cadenceOptions: ReadonlyArray<BotCadenceOption>;
  onCloseEdit: () => void;
  onChangeEditingBot: (next: TBot) => void;
  onSaveEdit: () => void;
  onDeleteBot: (bot: TBot) => void;

  customOpen: boolean;
  selectedAccountName: string;
  customName: string;
  customWorkspace: string;
  customPrompt: string;
  savingCustom: boolean;
  onCloseCustom: () => void;
  onChangeCustomName: (val: string) => void;
  onChangeCustomWorkspace: (val: string) => void;
  onChangeCustomPrompt: (val: string) => void;
  onCreateCustomBot: () => void;
}

export function BotEditorDrawerAndModal<TBot extends BotEditableFields>({
  editingBot,
  savingEdit,
  accounts,
  workspaces,
  cadenceOptions,
  onCloseEdit,
  onChangeEditingBot,
  onSaveEdit,
  onDeleteBot,
  customOpen,
  selectedAccountName,
  customName,
  customWorkspace,
  customPrompt,
  savingCustom,
  onCloseCustom,
  onChangeCustomName,
  onChangeCustomWorkspace,
  onChangeCustomPrompt,
  onCreateCustomBot,
}: BotEditorDrawerAndModalProps<TBot>) {
  return (
    <>
      <Drawer
        title={editingBot ? `微调 · ${editingBot.name}` : '微调 Bot'}
        open={editingBot !== null}
        onClose={onCloseEdit}
        width={440}
        extra={
          <div className="mb-row">
            {editingBot && (
              <Popconfirm
                title={`确认删除「${editingBot.name}」？`}
                onConfirm={() => onDeleteBot(editingBot)}
              >
                <Button size="small" danger icon={<DeleteOutlined />}>
                  删除
                </Button>
              </Popconfirm>
            )}
            <Button type="primary" size="small" loading={savingEdit} onClick={onSaveEdit}>
              保存
            </Button>
          </div>
        }
      >
        {editingBot && (
          <div className="mb-stack-12">
            <div>
              <div className={styles.fieldLabel}>名称</div>
              <Input
                className="mb-w-full"
                value={editingBot.name}
                onChange={(e) => onChangeEditingBot({ ...editingBot, name: e.target.value })}
              />
            </div>
            <div>
              <div className={styles.fieldLabel}>归属 AI 账号（留空表示所有 AI 通用）</div>
              <Select
                className="mb-w-full"
                allowClear
                popupMatchSelectWidth={false}
                value={editingBot.owner_account || undefined}
                onChange={(v) => onChangeEditingBot({ ...editingBot, owner_account: v || '' })}
                placeholder="不限账号（通用）"
                options={accounts
                  .filter((a) => a.kind !== 'legacy')
                  .map((a) => ({ label: a.name, value: a.key }))}
              />
            </div>
            <div>
              <div className={styles.fieldLabel}>限定项目（留空表示所有项目）</div>
              <Select
                className="mb-w-full"
                allowClear
                popupMatchSelectWidth={false}
                value={editingBot.workspace || undefined}
                onChange={(v) => onChangeEditingBot({ ...editingBot, workspace: v || '' })}
                placeholder="全部项目"
                options={workspaces.map((w) => ({ label: w.name, value: w.name }))}
              />
            </div>
            <div>
              <div className={styles.fieldLabel}>最短触发间隔</div>
              <Select
                className="mb-w-full"
                popupMatchSelectWidth={false}
                value={editingBot.cooldown_mins}
                onChange={(v) => onChangeEditingBot({ ...editingBot, cooldown_mins: v })}
                options={cadenceOptions.map((c) => ({ label: c.label, value: c.mins }))}
              />
            </div>
            <div>
              <div className={styles.fieldLabel}>什么时候通知我</div>
              <Input
                className="mb-w-full"
                value={editingBot.notify_condition}
                onChange={(e) =>
                  onChangeEditingBot({ ...editingBot, notify_condition: e.target.value })
                }
              />
            </div>
            <div>
              <div className={styles.fieldLabel}>具体检查要求（Ctrl/Cmd+Enter 保存）</div>
              <Input.TextArea
                className="mb-w-full"
                rows={4}
                value={editingBot.prompt}
                onChange={(e) => onChangeEditingBot({ ...editingBot, prompt: e.target.value })}
                onKeyDown={(e) => {
                  if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && !savingEdit) {
                    e.preventDefault();
                    onSaveEdit();
                  }
                }}
              />
            </div>
          </div>
        )}
      </Drawer>

      <Modal
        title={`给「${selectedAccountName}」添加自定义巡检`}
        open={customOpen}
        onCancel={onCloseCustom}
        onOk={onCreateCustomBot}
        confirmLoading={savingCustom}
        okText="添加并开启"
        cancelText="取消"
      >
        <div className="mb-stack-12">
          <div>
            <div className={styles.fieldLabel}>起个名字</div>
            <Input
              className="mb-w-full"
              value={customName}
              onChange={(e) => onChangeCustomName(e.target.value)}
              placeholder="例如：每日备份检查"
            />
          </div>
          <div>
            <div className={styles.fieldLabel}>关联项目（可选）</div>
            <Select
              className="mb-w-full"
              allowClear
              popupMatchSelectWidth={false}
              value={customWorkspace || undefined}
              onChange={(v) => onChangeCustomWorkspace(v || '')}
              placeholder="不限项目"
              options={workspaces.map((w) => ({ label: w.name, value: w.name }))}
            />
          </div>
          <div>
            <div className={styles.fieldLabel}>想让 AI 定期帮你检查什么？（Ctrl/Cmd+Enter 添加）</div>
            <Input.TextArea
              className="mb-w-full"
              rows={3}
              value={customPrompt}
              onChange={(e) => onChangeCustomPrompt(e.target.value)}
              placeholder="用大白话写清楚即可，例如：检查今天有没有新的报错日志，如果有就总结原因发给我。"
              onKeyDown={(e) => {
                if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && !savingCustom) {
                  e.preventDefault();
                  onCreateCustomBot();
                }
              }}
            />
          </div>
        </div>
      </Modal>
    </>
  );
}
