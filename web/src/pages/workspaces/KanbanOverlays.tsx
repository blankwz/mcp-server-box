import { Button, Modal, Popconfirm, Select, Tooltip } from 'antd';
import { CheckCircleOutlined, CloseOutlined, DeleteOutlined } from '@ant-design/icons';
import { CodeBlock } from '../../components/ui';
import {
  KANBAN_COLUMNS,
  TASK_PRIORITY_LABELS,
  TASK_STATUS_LABELS,
  TaskPriority,
  TaskStatus,
} from './taskTypes';
import type { KanbanTaskItem } from './useKanbanTasks';
import styles from './TasksWorkbench.module.css';

export interface KanbanBulkActionBarProps {
  selectedItems: KanbanTaskItem[];
  filteredTotal: number;
  pendingAcceptCount: number;
  bulkBusy: boolean;
  onSelectAll: () => void;
  onBatchStatus: (nextStatus: TaskStatus, label: string) => void;
  onBatchPriority: (nextPrio: TaskPriority) => void;
  onBatchDelete: () => void;
  onClearSelection: () => void;
}

export function KanbanBulkActionBar({
  selectedItems,
  filteredTotal,
  pendingAcceptCount,
  bulkBusy,
  onSelectAll,
  onBatchStatus,
  onBatchPriority,
  onBatchDelete,
  onClearSelection,
}: KanbanBulkActionBarProps) {
  if (selectedItems.length === 0) return null;
  return (
    <div className={styles.bulkBar} role="region" aria-label="批量任务操作栏">
      <div className={styles.bulkBarInfo}>
        <span className={styles.bulkCountBadge}>{selectedItems.length}</span>
        <span className="mb-text-sm mb-semibold">已选任务</span>
        {selectedItems.length < filteredTotal && (
          <Button size="small" type="link" disabled={bulkBusy} onClick={onSelectAll}>
            全选当前 ({filteredTotal})
          </Button>
        )}
      </div>

      <span className={styles.bulkDivider} />

      <div className={styles.bulkBarActions}>
        {pendingAcceptCount > 0 && (
          <Button
            size="small"
            type="primary"
            icon={<CheckCircleOutlined />}
            loading={bulkBusy}
            onClick={() => onBatchStatus('done', '验收通过')}
          >
            批量验收通过 ({pendingAcceptCount})
          </Button>
        )}

        <Select
          size="small"
          className={styles.bulkSelect}
          placeholder="移至状态"
          value={undefined}
          disabled={bulkBusy}
          popupMatchSelectWidth={false}
          onChange={(nextStatus: TaskStatus) =>
            onBatchStatus(nextStatus, `移至「${TASK_STATUS_LABELS[nextStatus]}」`)
          }
          options={KANBAN_COLUMNS.map((c) => ({
            value: c.status,
            label: `移至「${c.label}」`,
          }))}
        />

        <Select
          size="small"
          className={styles.bulkSelect}
          placeholder="设优先级"
          value={undefined}
          disabled={bulkBusy}
          popupMatchSelectWidth={false}
          onChange={onBatchPriority}
          options={(['urgent', 'high', 'medium', 'low'] as TaskPriority[]).map((p) => ({
            value: p,
            label: `优先级：${TASK_PRIORITY_LABELS[p]}`,
          }))}
        />

        <Popconfirm
          title={`确定永久删除选中的 ${selectedItems.length} 个任务？`}
          description="此操作将删除对应的任务文件，且无法撤销。"
          okText="确认删除"
          cancelText="取消"
          okButtonProps={{ danger: true }}
          onConfirm={onBatchDelete}
        >
          <Button size="small" danger icon={<DeleteOutlined />} loading={bulkBusy}>
            删除
          </Button>
        </Popconfirm>

        <Tooltip title="清空选择 (Esc)">
          <Button
            size="small"
            type="text"
            icon={<CloseOutlined />}
            disabled={bulkBusy}
            onClick={onClearSelection}
          />
        </Tooltip>
      </div>
    </div>
  );
}

export interface KanbanWorktreeDiffModalProps {
  wtDiffModal: {
    workspace: string;
    task_id: string;
    summary: { status_short?: string; diff_stat?: string };
  } | null;
  wtBusyId: string | null;
  onClose: () => void;
  onRemoveWorktree: (workspace: string, taskId: string, force: boolean) => void;
}

export function KanbanWorktreeDiffModal({
  wtDiffModal,
  wtBusyId,
  onClose,
  onRemoveWorktree,
}: KanbanWorktreeDiffModalProps) {
  return (
    <Modal
      open={!!wtDiffModal}
      title={wtDiffModal ? `Worktree 隔离环境 — ${wtDiffModal.task_id}` : ''}
      width={680}
      onCancel={onClose}
      footer={
        wtDiffModal ? (
          <div className="mb-row">
            <Popconfirm
              title={`清理 ${wtDiffModal.task_id} 的隔离 Worktree？`}
              okText="确认清理"
              cancelText="取消"
              onConfirm={() => onRemoveWorktree(wtDiffModal.workspace, wtDiffModal.task_id, false)}
            >
              <Button loading={wtBusyId === wtDiffModal.task_id}>清理目录</Button>
            </Popconfirm>
            <Popconfirm
              title={`强制丢弃未提交改动并清理 ${wtDiffModal.task_id}？`}
              okText="强制清理"
              cancelText="取消"
              okButtonProps={{ danger: true }}
              onConfirm={() => onRemoveWorktree(wtDiffModal.workspace, wtDiffModal.task_id, true)}
            >
              <Button danger loading={wtBusyId === wtDiffModal.task_id}>
                强制清理
              </Button>
            </Popconfirm>
            <Button type="primary" onClick={onClose}>
              关闭
            </Button>
          </div>
        ) : null
      }
    >
      {wtDiffModal && (
        <div className="mb-stack-12">
          <CodeBlock title="git status" code={wtDiffModal.summary.status_short || '(干净)'} />
          <CodeBlock title="git diff --stat" code={wtDiffModal.summary.diff_stat || '(无变更)'} />
        </div>
      )}
    </Modal>
  );
}
