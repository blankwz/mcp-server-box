import { useEffect } from 'react';
import { Button, Input, Popconfirm, Select, message } from 'antd';
import { CopyOutlined, DeleteOutlined, DiffOutlined } from '@ant-design/icons';
import { SnapshotItem, WorkspaceItem } from '../../api';
import { DetailDrawer, ListSkeleton, RelativeTime, Section, StatusChip } from '../../components/ui';
import { PromptLibraryPicker, appendPromptToBody } from './PromptLibraryPicker';
import {
  KANBAN_COLUMNS,
  TASK_BODY_PLACEHOLDER,
  TASK_PRIORITY_LABELS,
  TASK_STATUS_LABELS,
  TaskPriority,
  TaskStatus,
} from './taskTypes';
import styles from './workspaces.module.css';
import wbStyles from './TasksWorkbench.module.css';

export interface TaskEditorDrawerProps {
  open: boolean;
  onClose: () => void;
  editingTask: { workspace: string; id: string } | null;
  workspaces: WorkspaceItem[];
  lockedWorkspace?: string;
  formWorkspace: string;
  onFormWorkspaceChange: (ws: string) => void;
  formTitle: string;
  onFormTitleChange: (val: string) => void;
  formStatus: TaskStatus;
  onFormStatusChange: (val: TaskStatus) => void;
  formPriority: TaskPriority;
  onFormPriorityChange: (val: TaskPriority) => void;
  formBranch: string;
  onFormBranchChange: (val: string) => void;
  formBody: string;
  onFormBodyChange: (val: string) => void;
  formNote: string;
  onFormNoteChange: (val: string) => void;
  saving: boolean;
  onSave: () => void;
  onDelete?: () => void;
  onCopyPrompt?: () => void;
  snapshots: SnapshotItem[];
  snapshotsLoading: boolean;
  onOpenSnapshotDiff: (id: number) => void;
}

const STATUS_DOT_CLASS: Record<TaskStatus, string> = {
  todo: wbStyles.dotTodo,
  in_progress: wbStyles.dotProgress,
  in_review: wbStyles.dotReview,
  blocked: wbStyles.dotBlocked,
  done: wbStyles.dotDone,
};

export function TaskEditorDrawer({
  open,
  onClose,
  editingTask,
  workspaces,
  lockedWorkspace,
  formWorkspace,
  onFormWorkspaceChange,
  formTitle,
  onFormTitleChange,
  formStatus,
  onFormStatusChange,
  formPriority,
  onFormPriorityChange,
  formBranch,
  onFormBranchChange,
  formBody,
  onFormBodyChange,
  formNote,
  onFormNoteChange,
  saving,
  onSave,
  onDelete,
  onCopyPrompt,
  snapshots,
  snapshotsLoading,
  onOpenSnapshotDiff,
}: TaskEditorDrawerProps) {
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
        e.preventDefault();
        if (!saving) onSave();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open, saving, onSave]);

  const isMac =
    typeof navigator !== 'undefined' && /Mac|iPhone|iPad/i.test(navigator.platform || '');
  const saveShortcut = isMac ? '⌘S' : 'Ctrl+S';

  return (
    <DetailDrawer
      open={open}
      onClose={onClose}
      size="lg"
      title={editingTask ? `${editingTask.id} · 编辑任务` : '新建任务'}
      subtitle={editingTask ? editingTask.workspace : lockedWorkspace}
      statusChip={
        editingTask ? (
          <StatusChip
            tone={
              formStatus === 'done'
                ? 'success'
                : formStatus === 'blocked'
                  ? 'danger'
                  : formStatus === 'in_progress'
                    ? 'accent'
                    : formStatus === 'in_review'
                      ? 'warning'
                      : 'neutral'
            }
          >
            {TASK_STATUS_LABELS[formStatus]}
          </StatusChip>
        ) : undefined
      }
      headerExtra={
        editingTask ? (
          <div className="mb-row">
            {onCopyPrompt && (
              <Button size="small" icon={<CopyOutlined />} onClick={onCopyPrompt}>
                复制 AI 指令
              </Button>
            )}
            {onDelete && (
              <Popconfirm
                title={`确认删除任务 ${editingTask.id}？`}
                description="删除后对应的任务 Markdown 文件将被移除。"
                okText="确认删除"
                cancelText="取消"
                okButtonProps={{ danger: true }}
                onConfirm={onDelete}
              >
                <Button size="small" danger icon={<DeleteOutlined />}>
                  删除
                </Button>
              </Popconfirm>
            )}
          </div>
        ) : undefined
      }
      footer={
        <>
          <Button onClick={onClose}>取消</Button>
          <Button type="primary" loading={saving} onClick={onSave}>
            <span>{editingTask ? '保存任务' : '创建任务'}</span>
            {!saving && <kbd className={wbStyles.kbdHintOnPrimary}>{saveShortcut}</kbd>}
          </Button>
        </>
      }
    >
      <div className="mb-stack-16">
        {!editingTask && !lockedWorkspace && (
          <div className="mb-stack-4">
            <span className="mb-text-xs mb-muted">所属项目</span>
            <Select
              showSearch
              optionFilterProp="label"
              className={styles.fullWidth}
              value={formWorkspace}
              onChange={onFormWorkspaceChange}
              options={workspaces.map((w) => ({
                value: w.name,
                label: `${w.name} (${w.permission === 'RW' ? '可修改' : '只读'})`,
              }))}
            />
          </div>
        )}

        <div className="mb-stack-4">
          <span className="mb-text-xs mb-muted">任务标题</span>
          <Input
            size="large"
            value={formTitle}
            onChange={(e) => onFormTitleChange(e.target.value)}
            placeholder="例如：修复导出配置时的路径编码问题"
            autoFocus={!editingTask}
          />
        </div>

        {editingTask && (
          <div className="mb-stack-4">
            <span className="mb-text-xs mb-muted">当前状态</span>
            <div className={wbStyles.pillGroup} role="radiogroup" aria-label="任务状态">
              {KANBAN_COLUMNS.map((c) => {
                const active = formStatus === c.status;
                return (
                  <button
                    key={c.status}
                    type="button"
                    role="radio"
                    aria-checked={active}
                    className={
                      active
                        ? `${wbStyles.choicePill} ${wbStyles.choicePillActive}`
                        : wbStyles.choicePill
                    }
                    onClick={() => onFormStatusChange(c.status)}
                  >
                    <span className={`${wbStyles.dot} ${STATUS_DOT_CLASS[c.status]}`} />
                    <span>{c.label}</span>
                  </button>
                );
              })}
            </div>
          </div>
        )}

        <div className="mb-stack-4">
          <span className="mb-text-xs mb-muted">优先级</span>
          <div className={wbStyles.pillGroup} role="radiogroup" aria-label="任务优先级">
            {(Object.keys(TASK_PRIORITY_LABELS) as TaskPriority[]).map((p) => {
              const active = formPriority === p;
              return (
                <button
                  key={p}
                  type="button"
                  role="radio"
                  aria-checked={active}
                  className={
                    active
                      ? `${wbStyles.choicePill} ${wbStyles.choicePillActive}`
                      : wbStyles.choicePill
                  }
                  onClick={() => onFormPriorityChange(p)}
                >
                  <span>{TASK_PRIORITY_LABELS[p]}优先级</span>
                </button>
              );
            })}
          </div>
        </div>

        <div className="mb-stack-4">
          <span className="mb-text-xs mb-muted">关联 Git 分支（可选）</span>
          <Input
            value={formBranch}
            onChange={(e) => onFormBranchChange(e.target.value)}
            placeholder="例如 feat/ui-v3"
          />
        </div>

        <div className="mb-stack-8">
          <span className="mb-text-xs mb-muted">需求说明（Markdown）</span>
          <PromptLibraryPicker
            onInsert={(tpl) => {
              onFormBodyChange(appendPromptToBody(formBody, tpl));
              message.success(`已追加「${tpl.title}」`);
            }}
          />
          <Input.TextArea
            rows={8}
            className={styles.monoTextarea}
            value={formBody}
            onChange={(e) => onFormBodyChange(e.target.value)}
            placeholder={TASK_BODY_PLACEHOLDER}
          />
        </div>

        {editingTask && (
          <div className="mb-stack-4">
            <span className="mb-text-xs mb-muted">追加进展备注（可选）</span>
            <Input
              value={formNote}
              onChange={(e) => onFormNoteChange(e.target.value)}
              placeholder="例如：已完成接口联调，待回归测试"
            />
          </div>
        )}

        {editingTask && (
          <Section
            title={`关联文件快照 (${snapshots.length})`}
            description="AI 在此任务期间通过文件工具修改的快照，可随时审阅差异。"
          >
            {snapshotsLoading ? (
              <ListSkeleton rows={2} />
            ) : snapshots.length === 0 ? (
              <div className="mb-text-xs mb-tertiary">暂无关联文件快照</div>
            ) : (
              <div className={styles.taskSnapList}>
                {snapshots.map((snap) => (
                  <div key={snap.id} className={styles.taskSnapRow}>
                    <div className={styles.taskSnapLeft}>
                      <StatusChip
                        tone={
                          snap.rolled_back
                            ? 'neutral'
                            : snap.operation === 'delete'
                              ? 'danger'
                              : 'accent'
                        }
                      >
                        {snap.operation}
                      </StatusChip>
                      <span className="mb-mono mb-text-xs">{snap.rel_path}</span>
                      <RelativeTime value={snap.timestamp} />
                    </div>
                    <Button
                      size="small"
                      type="link"
                      icon={<DiffOutlined />}
                      onClick={() => onOpenSnapshotDiff(snap.id)}
                    >
                      查看差异
                    </Button>
                  </div>
                ))}
              </div>
            )}
          </Section>
        )}
      </div>
    </DetailDrawer>
  );
}
