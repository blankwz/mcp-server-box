import type { ReactNode } from 'react';
import { Alert, Drawer, Input, Modal, Segmented } from 'antd';
import type { WorkspaceItem } from '../../api';
import { ChatToolsPanel } from './ChatToolsPanel';
import { WorkspaceFileTree } from './WorkspaceFileTree';
import type { CliProviderItem } from './chatTypes';

export interface ChatOverlaysProps {
  historyDrawerOpen: boolean;
  onCloseHistoryDrawer: () => void;
  leftTab: 'files' | 'history';
  onLeftTabChange: (tab: 'files' | 'history') => void;
  sessionsCount: number;
  workspace: string;
  mentionFiles: string[];
  onToggleWorkspaceFile: (path: string) => void;
  historyListNode: ReactNode;

  rightDrawerOpen: boolean;
  onCloseRightDrawer: () => void;
  mode: 'ask' | 'agent';
  workspaceObj?: WorkspaceItem;
  mentionTasks: string[];
  onRemoveFile: (file: string) => void;
  onRemoveTask: (taskId: string) => void;
  onClearMentions: () => void;
  toolCallCounts: Record<string, number>;
  sessionStats: { totalTokens: number; totalCost: number; avgHitRate: number | null };
  cliProviders: CliProviderItem[];
  onQuickPrompt: (prompt: string, targetMode: 'ask' | 'agent') => void;
  onOpenInstructions: () => void;
  onNavigate: (page: string, params?: Record<string, string>) => void;

  instModalOpen: boolean;
  onCloseInstModal: () => void;
  onSaveInstructions: () => void;
  savingInst: boolean;
  instDraft: string;
  onChangeInstDraft: (val: string) => void;
}

export function ChatOverlays({
  historyDrawerOpen,
  onCloseHistoryDrawer,
  leftTab,
  onLeftTabChange,
  sessionsCount,
  workspace,
  mentionFiles,
  onToggleWorkspaceFile,
  historyListNode,
  rightDrawerOpen,
  onCloseRightDrawer,
  mode,
  workspaceObj,
  mentionTasks,
  onRemoveFile,
  onRemoveTask,
  onClearMentions,
  toolCallCounts,
  sessionStats,
  cliProviders,
  onQuickPrompt,
  onOpenInstructions,
  onNavigate,
  instModalOpen,
  onCloseInstModal,
  onSaveInstructions,
  savingInst,
  instDraft,
  onChangeInstDraft,
}: ChatOverlaysProps) {
  return (
    <>
      <Drawer
        title="项目文件与历史对话"
        open={historyDrawerOpen}
        onClose={onCloseHistoryDrawer}
        placement="left"
        width={300}
      >
        <div className="mb-stack-8">
          <Segmented
            block
            size="small"
            value={leftTab}
            onChange={(v) => onLeftTabChange(v as 'files' | 'history')}
            options={[
              { label: '项目文件', value: 'files' },
              { label: `历史 (${sessionsCount})`, value: 'history' },
            ]}
          />
          {leftTab === 'files' ? (
            <WorkspaceFileTree
              workspace={workspace}
              selectedFiles={mentionFiles}
              onToggleFile={onToggleWorkspaceFile}
            />
          ) : (
            historyListNode
          )}
        </div>
      </Drawer>

      <Drawer
        title="功能工具与上下文"
        open={rightDrawerOpen}
        onClose={onCloseRightDrawer}
        placement="right"
        width={300}
      >
        <ChatToolsPanel
          mode={mode}
          workspaceObj={workspaceObj}
          mentionFiles={mentionFiles}
          mentionTasks={mentionTasks}
          onRemoveFile={onRemoveFile}
          onRemoveTask={onRemoveTask}
          onClearMentions={onClearMentions}
          toolCallCounts={toolCallCounts}
          sessionStats={sessionStats}
          cliProviders={cliProviders}
          onQuickPrompt={onQuickPrompt}
          onOpenInstructions={onOpenInstructions}
          onNavigate={onNavigate}
        />
      </Drawer>

      <Modal
        title="本机自定义指令（Custom Instructions）"
        open={instModalOpen}
        onCancel={onCloseInstModal}
        onOk={onSaveInstructions}
        confirmLoading={savingInst}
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
            placeholder="例如：优先用中文简洁回答，先给结论再列要点；修改代码前先说明影响范围。（Ctrl/Cmd+Enter 保存）"
            value={instDraft}
            onChange={(e) => onChangeInstDraft(e.target.value)}
            onKeyDown={(e) => {
              if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && !savingInst) {
                e.preventDefault();
                onSaveInstructions();
              }
            }}
          />
        </div>
      </Modal>
    </>
  );
}
