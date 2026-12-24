import { Button, Input, Select, message } from 'antd';
import { DeleteOutlined, DiffOutlined } from '@ant-design/icons';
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
  snapshots: SnapshotItem[];
  snapshotsLoading: boolean;
  onOpenSnapshotDiff: (id: number) => void;
}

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
  snapshots,
  snapshotsLoading,
  onOpenSnapshotDiff,
}: TaskEditorDrawerProps) {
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
                    : 'neutral'
            }
          >
            {TASK_STATUS_LABELS[formStatus]}
          </StatusChip>
        ) : undefined
      }
      actions={
        editingTask && onDelete
          ? [
              {
                key: 'delete',
                label: `删除任务 ${editingTask.id}`,
                icon: <DeleteOutlined />,
                danger: true,
                onClick: onDelete,
              },
            ]
          : undefined
      }
      footer={
        <>
          <Button onClick={onClose}>取消</Button>
          <Button type="primary" loading={saving} onClick={onSave}>
            {editingTask ? '保存任务' : '创建任务'}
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
            value={formTitle}
            onChange={(e) => onFormTitleChange(e.target.value)}
            placeholder="例如：修复导出配置时的路径编码问题"
            autoFocus={!editingTask}
          />
        </div>

        <div className="mb-row-wrap">
          {editingTask && (
            <div className="mb-stack-4">
              <span className="mb-text-xs mb-muted">状态</span>
              <Select
                popupMatchSelectWidth={false}
                className={styles.filterSelect}
                value={formStatus}
                onChange={(v) => onFormStatusChange(v as TaskStatus)}
                options={KANBAN_COLUMNS.map((c) => ({ value: c.status, label: c.label }))}
              />
            </div>
          )}

          <div className="mb-stack-4">
            <span className="mb-text-xs mb-muted">优先级</span>
            <Select
              popupMatchSelectWidth={false}
              className={styles.filterSelect}
              value={formPriority}
              onChange={(v) => onFormPriorityChange(v as TaskPriority)}
              options={(Object.keys(TASK_PRIORITY_LABELS) as TaskPriority[]).map((p) => ({
                value: p,
                label: TASK_PRIORITY_LABELS[p],
              }))}
            />
          </div>

          <div className="mb-stack-4">
            <span className="mb-text-xs mb-muted">关联分支（可选）</span>
            <Input
              value={formBranch}
              onChange={(e) => onFormBranchChange(e.target.value)}
              placeholder="例如 feat/ui-v3"
            />
          </div>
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
            <span className="mb-text-xs mb-muted">追加进展备注（可选，自动带时间戳记入进展记录）</span>
            <Input
              value={formNote}
              onChange={(e) => onFormNoteChange(e.target.value)}
              placeholder="例如：自测通过，待验收"
            />
          </div>
        )}

        {editingTask && (
          <Section title={`关联文件改动 (${snapshots.length})`} borderedHeader={false}>
            {snapshotsLoading ? (
              <ListSkeleton rows={2} />
            ) : snapshots.length === 0 ? (
              <span className="mb-text-xs mb-tertiary">
                暂无绑定到此任务的文件改动。任务处于进行中时，AI 的写入操作会自动关联。
              </span>
            ) : (
              <div className={styles.snapList}>
                {snapshots.map((s) => (
                  <div key={s.id} className={styles.snapRow}>
                    <div className="mb-stack-4">
                      <div className="mb-row-wrap">
                        <StatusChip
                          tone={
                            s.operation === 'delete'
                              ? 'danger'
                              : s.operation === 'write'
                                ? 'accent'
                                : 'neutral'
                          }
                        >
                          {s.operation}
                        </StatusChip>
                        <code className="mb-mono mb-text-xs">{s.rel_path}</code>
                      </div>
                      <span className="mb-text-xs mb-tertiary">
                        <RelativeTime value={s.timestamp} />
                        {s.rolled_back ? ' · 已撤销' : ''}
                      </span>
                    </div>
                    <Button
                      size="small"
                      icon={<DiffOutlined />}
                      onClick={() => onOpenSnapshotDiff(s.id)}
                    >
                      查看改动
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
