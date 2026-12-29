import { useState } from 'react';
import { Button, Drawer, Input, Modal, Popconfirm, Segmented, Select, message } from 'antd';
import { ApiOutlined, CopyOutlined, DeleteOutlined } from '@ant-design/icons';
import { type WorkspaceItem, apiFetch } from '../../api';
import styles from '../BotFactoryPage.module.css';

export interface BotEditableFields {
  id: string;
  name: string;
  bot_kind?: 'workflow' | 'patrol' | string;
  owner_account?: string;
  workspace: string;
  cooldown_mins: number;
  notify_condition: string;
  prompt: string;
  memory_notes?: string;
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
  customKind: 'workflow' | 'patrol';
  customName: string;
  customWorkspace: string;
  customPrompt: string;
  savingCustom: boolean;
  onCloseCustom: () => void;
  onChangeCustomKind: (val: 'workflow' | 'patrol') => void;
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
  customKind,
  customName,
  customWorkspace,
  customPrompt,
  savingCustom,
  onCloseCustom,
  onChangeCustomKind,
  onChangeCustomName,
  onChangeCustomWorkspace,
  onChangeCustomPrompt,
  onCreateCustomBot,
}: BotEditorDrawerAndModalProps<TBot>) {
  const isEditingWorkflow = editingBot?.bot_kind === 'workflow';
  const [loadingWebhook, setLoadingWebhook] = useState(false);

  const handleCopyWebhook = async (kind: 'url' | 'curl') => {
    if (!editingBot?.id) return;
    setLoadingWebhook(true);
    try {
      const info = await apiFetch<{ local_url: string; curl_example: string }>(
        `/api/admin/bots/${encodeURIComponent(editingBot.id)}/webhook`
      );
      const text = kind === 'curl' ? info.curl_example : info.local_url;
      await navigator.clipboard.writeText(text);
      message.success(
        kind === 'curl'
          ? '已复制本地 Webhook 触发命令（curl）'
          : '已复制本地 Webhook URL（请勿提交到代码库）'
      );
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '获取 Webhook 失败');
    } finally {
      setLoadingWebhook(false);
    }
  };

  return (
    <>
      <Drawer
        title={editingBot ? `微调 · ${editingBot.name}` : '微调 Bot'}
        open={editingBot !== null}
        onClose={onCloseEdit}
        width={460}
        zIndex={1100}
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
              <div className={styles.fieldLabel}>Bot 类型</div>
              <Segmented
                block
                value={isEditingWorkflow ? 'workflow' : 'patrol'}
                onChange={(v) =>
                  onChangeEditingBot({ ...editingBot, bot_kind: v as 'workflow' | 'patrol' })
                }
                options={[
                  { label: '流程 Bot（按需发项目名即跑）', value: 'workflow' },
                  { label: '值守 Bot（后台定时巡检）', value: 'patrol' },
                ]}
              />
            </div>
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
            {!isEditingWorkflow && (
              <>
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
              </>
            )}
            <div>
              <div className={styles.fieldLabel}>
                {isEditingWorkflow
                  ? '绑定流程提示词（发项目名即按此流程执行，Ctrl/Cmd+Enter 保存）'
                  : '具体检查要求（Ctrl/Cmd+Enter 保存）'}
              </div>
              <Input.TextArea
                className="mb-w-full"
                rows={isEditingWorkflow ? 7 : 4}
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
            <div>
              <div className="mb-row" style={{ justifyContent: 'space-between', marginBottom: 4 }}>
                <div className={styles.fieldLabel} style={{ marginBottom: 0 }}>
                  持久记忆（Bot 每次接单都会读取，可直接写入长期规范）
                </div>
                {(editingBot.memory_notes || '').trim() && (
                  <Popconfirm
                    title="确认清空该 Bot 的全部记忆？"
                    okText="清空"
                    cancelText="保留"
                    onConfirm={() => onChangeEditingBot({ ...editingBot, memory_notes: '' })}
                  >
                    <Button size="small" type="link" danger style={{ padding: 0, height: 'auto' }}>
                      清空记忆
                    </Button>
                  </Popconfirm>
                )}
              </div>
              <Input.TextArea
                className="mb-w-full"
                rows={4}
                value={editingBot.memory_notes || ''}
                placeholder="例如：每次修改后必须运行 cargo test --locked；UI 禁止使用 emoji；仅本地提交不自动 push..."
                onChange={(e) =>
                  onChangeEditingBot({ ...editingBot, memory_notes: e.target.value })
                }
                onKeyDown={(e) => {
                  if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && !savingEdit) {
                    e.preventDefault();
                    onSaveEdit();
                  }
                }}
              />
            </div>
            <div>
              <div className={styles.fieldLabel}>
                本地 Webhook 触发（可接入 Git Hook / CI / 脚本免密唤醒）
              </div>
              <div className="mb-row" style={{ gap: 8 }}>
                <Button
                  size="small"
                  icon={<ApiOutlined />}
                  loading={loadingWebhook}
                  onClick={() => void handleCopyWebhook('curl')}
                >
                  复制 curl 触发命令
                </Button>
                <Button
                  size="small"
                  icon={<CopyOutlined />}
                  loading={loadingWebhook}
                  onClick={() => void handleCopyWebhook('url')}
                >
                  仅复制 URL
                </Button>
              </div>
            </div>
          </div>
        )}
      </Drawer>

      <Modal
        title={`给「${selectedAccountName}」新建自定义 Bot`}
        open={customOpen}
        onCancel={onCloseCustom}
        onOk={onCreateCustomBot}
        confirmLoading={savingCustom}
        okText="添加并开启"
        cancelText="取消"
        zIndex={1100}
      >
        <div className="mb-stack-12">
          <div>
            <div className={styles.fieldLabel}>Bot 类型</div>
            <Segmented
              block
              value={customKind}
              onChange={(v) => onChangeCustomKind(v as 'workflow' | 'patrol')}
              options={[
                { label: '流程 Bot（按需发项目名即跑）', value: 'workflow' },
                { label: '值守 Bot（后台定时巡检）', value: 'patrol' },
              ]}
            />
          </div>
          <div>
            <div className={styles.fieldLabel}>起个名字</div>
            <Input
              className="mb-w-full"
              value={customName}
              onChange={(e) => onChangeCustomName(e.target.value)}
              placeholder={
                customKind === 'workflow'
                  ? '例如：Review → 修复 → 提交 Bot'
                  : '例如：每日备份检查'
              }
            />
          </div>
          {customKind === 'patrol' && (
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
          )}
          <div>
            <div className={styles.fieldLabel}>
              {customKind === 'workflow'
                ? '绑定流程提示词（发项目名即可触发，Ctrl/Cmd+Enter 添加）'
                : '想让 AI 定期帮你检查什么？（Ctrl/Cmd+Enter 添加）'}
            </div>
            <Input.TextArea
              className="mb-w-full"
              rows={customKind === 'workflow' ? 5 : 3}
              value={customPrompt}
              onChange={(e) => onChangeCustomPrompt(e.target.value)}
              placeholder={
                customKind === 'workflow'
                  ? '例如：1. 对目标项目做全面代码审查；2. 修复所有高优问题；3. 运行编译与测试验证；4. 本地规范提交并汇报结果。'
                  : '用大白话写清楚即可，例如：检查今天有没有新的报错日志，如果有就总结原因发给我。'
              }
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
