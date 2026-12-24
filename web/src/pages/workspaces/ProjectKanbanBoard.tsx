import { useEffect, useState } from 'react';
import { Button, Modal, Popconfirm, Segmented, Select, Tag, Tooltip } from 'antd';
import {
  AppstoreOutlined,
  BranchesOutlined,
  CopyOutlined,
  DeleteOutlined,
  DiffOutlined,
  EditOutlined,
  PlusOutlined,
  UnorderedListOutlined,
} from '@ant-design/icons';
import { WorkspaceItem } from '../../api';
import {
  ActionMenu,
  CodeBlock,
  EmptyState,
  FilterBar,
  ListSkeleton,
  RelativeTime,
  StatusChip,
} from '../../components/ui';
import { useResponsive } from '../../utils/responsive';
import { SnapshotDiffDrawer } from '../audit/SnapshotDiffDrawer';
import { TaskEditorDrawer } from './TaskEditorDrawer';
import {
  KANBAN_COLUMNS,
  TASK_PRIORITY_LABELS,
  TASK_STATUS_LABELS,
  TASK_TYPE_META,
  TaskStatus,
  TaskType,
} from './taskTypes';
import { KanbanTaskItem, SHOW_DONE_KEY, useKanbanTasks } from './useKanbanTasks';
import styles from './workspaces.module.css';

export interface ProjectKanbanBoardProps {
  workspaces: WorkspaceItem[];
  lockedWorkspace?: string;
  defaultDisplayMode?: 'kanban' | 'list';
  hideModeSwitch?: boolean;
  onTasksChanged?: () => void;
  onOpenWorkspace?: (ws: WorkspaceItem) => void;
}

export function ProjectKanbanBoard({
  workspaces,
  lockedWorkspace,
  defaultDisplayMode = 'kanban',
  hideModeSwitch = false,
  onTasksChanged,
  onOpenWorkspace,
}: ProjectKanbanBoardProps) {
  const { isMobile } = useResponsive();
  const [displayMode, setDisplayMode] = useState<'kanban' | 'list'>(defaultDisplayMode);
  const [draggingKey, setDraggingKey] = useState<string | null>(null);
  const [dropCol, setDropCol] = useState<TaskStatus | null>(null);

  useEffect(() => {
    setDisplayMode(defaultDisplayMode);
  }, [defaultDisplayMode]);

  const kb = useKanbanTasks({ workspaces, lockedWorkspace, onTasksChanged });

  const buildRowActions = (item: KanbanTaskItem) => [
    {
      key: 'edit',
      label: '编辑任务详情',
      icon: <EditOutlined />,
      onClick: () => void kb.openEditDrawer(item),
    },
    {
      key: 'copy',
      label: '复制 AI 执行指令',
      icon: <CopyOutlined />,
      onClick: () => kb.copyPrompt(item),
    },
    ...KANBAN_COLUMNS.filter((c) => c.status !== item.status).map((c) => ({
      key: `move-${c.status}`,
      label: `移至「${c.label}」`,
      onClick: () => void kb.handleQuickStatus(item, c.status),
    })),
    {
      key: 'delete',
      label: '删除任务',
      icon: <DeleteOutlined />,
      danger: true,
      onClick: () => void kb.handleDelete(item.workspace, item.id),
    },
  ];

  const effectiveMode = isMobile ? 'list' : displayMode;
  const visibleColumns =
    kb.selectedStatus !== 'all'
      ? KANBAN_COLUMNS.filter((c) => c.status === kb.selectedStatus)
      : kb.showDone
        ? KANBAN_COLUMNS
        : KANBAN_COLUMNS.filter((c) => c.status !== 'done');

  const hasActiveFilter =
    (!lockedWorkspace && kb.selectedWs !== 'all') ||
    kb.selectedStatus !== 'all' ||
    kb.selectedType !== 'all' ||
    kb.selectedSource !== 'all' ||
    kb.keyword.trim().length > 0;

  if (!lockedWorkspace && kb.targetWorkspaces.length === 0) {
    return (
      <div className="mb-surface">
        <EmptyState
          title="还没有项目文件夹"
          description="添加项目目录后，就可以在这里跨项目统一跟踪与推进任务。"
        />
      </div>
    );
  }

  return (
    <div className="mb-stack-16">
      <FilterBar
        searchValue={kb.keyword}
        searchPlaceholder="搜索任务标题或编号…"
        onSearchChange={kb.setKeyword}
        chips={[
          { key: 'all', label: '全部', count: kb.statusCounts.all },
          { key: 'todo', label: '待办', count: kb.statusCounts.todo },
          { key: 'in_progress', label: '进行中', count: kb.statusCounts.in_progress },
          { key: 'in_review', label: '待验收', count: kb.statusCounts.in_review },
          { key: 'blocked', label: '阻塞', count: kb.statusCounts.blocked },
          ...(effectiveMode === 'list' || kb.showDone
            ? [{ key: 'done', label: '已完成', count: kb.statusCounts.done }]
            : []),
        ]}
        activeChip={kb.selectedStatus}
        onChipChange={(k) => kb.setSelectedStatus(k as 'all' | TaskStatus)}
        filters={
          <>
            {!lockedWorkspace && (
              <Select
                showSearch
                allowClear
                optionFilterProp="label"
                popupMatchSelectWidth={false}
                className={styles.filterSelect}
                placeholder="全部项目"
                value={kb.selectedWs === 'all' ? undefined : kb.selectedWs}
                onChange={(v) => kb.setSelectedWs(v || 'all')}
                options={workspaces.map((w) => ({ value: w.name, label: w.name }))}
              />
            )}
            <Select
              allowClear
              popupMatchSelectWidth={false}
              className={styles.filterSelect}
              placeholder="全部类型"
              value={kb.selectedType === 'all' ? undefined : kb.selectedType}
              onChange={(v) => kb.setSelectedType(v || 'all')}
              options={(Object.keys(TASK_TYPE_META) as TaskType[]).map((k) => ({
                value: k,
                label: TASK_TYPE_META[k].label,
              }))}
            />
            <Select
              allowClear
              popupMatchSelectWidth={false}
              className={styles.filterSelect}
              placeholder="全部来源"
              value={kb.selectedSource === 'all' ? undefined : kb.selectedSource}
              onChange={(v) => kb.setSelectedSource((v || 'all') as 'all' | 'manual' | 'remote')}
              options={[
                { value: 'manual', label: '本地创建' },
                { value: 'remote', label: 'AI / 远端' },
              ]}
            />
          </>
        }
        hasActiveFilter={hasActiveFilter}
        onClear={() => {
          if (!lockedWorkspace) kb.setSelectedWs('all');
          kb.setSelectedStatus('all');
          kb.setSelectedType('all');
          kb.setSelectedSource('all');
          kb.setKeyword('');
        }}
        resultCount={kb.filteredTasks.length}
        resultUnit="项任务"
        extra={
          <>
            {effectiveMode === 'kanban' && kb.selectedStatus === 'all' && (
              <Button
                size="small"
                type={kb.showDone ? 'default' : 'text'}
                onClick={() => {
                  const next = !kb.showDone;
                  kb.setShowDone(next);
                  try {
                    localStorage.setItem(SHOW_DONE_KEY, next ? 'true' : 'false');
                  } catch {
                    // ignore
                  }
                }}
              >
                {kb.showDone ? '隐藏已完成' : `显示已完成 (${kb.statusCounts.done})`}
              </Button>
            )}
            {!isMobile && !hideModeSwitch && (
              <Segmented
                size="small"
                value={displayMode}
                onChange={(v) => setDisplayMode(v as 'kanban' | 'list')}
                options={[
                  { value: 'kanban', icon: <AppstoreOutlined />, label: '看板' },
                  { value: 'list', icon: <UnorderedListOutlined />, label: '列表' },
                ]}
              />
            )}
            <Button
              type="primary"
              icon={<PlusOutlined />}
              onClick={() => kb.openCreateDrawer('todo')}
            >
              新建任务
            </Button>
          </>
        }
      />

      {kb.loading && kb.tasks.length === 0 ? (
        <ListSkeleton rows={4} />
      ) : effectiveMode === 'list' ? (
        kb.filteredTasks.length === 0 ? (
          <div className="mb-surface">
            <EmptyState
              title="暂无匹配的任务"
              description="你可以点击右上角新建任务，或让 AI 调用 task_create 自动拆分任务。"
              action={<Button onClick={() => kb.openCreateDrawer('todo')}>新建任务</Button>}
            />
          </div>
        ) : (
          <div className={styles.taskListBox}>
            {kb.filteredTasks.map((item) => {
              const cardKey = `${item.workspace}:${item.id}`;
              const wt = kb.liveWorktrees[cardKey];
              const hasWt = Boolean(wt || item.worktree_path);
              const typeLabel =
                item.task_type && TASK_TYPE_META[item.task_type as TaskType]
                  ? TASK_TYPE_META[item.task_type as TaskType].label
                  : item.task_type;
              return (
                <div key={cardKey} className={styles.taskListRow}>
                  <div className={styles.taskRowLeft}>
                    <span className="mb-mono mb-text-xs mb-tertiary">{item.id}</span>
                    {typeLabel && <Tag>{typeLabel}</Tag>}
                    <span
                      className={
                        item.status === 'done'
                          ? `${styles.taskRowTitle} ${styles.kanbanCardTitleDone}`
                          : styles.taskRowTitle
                      }
                      onClick={() => void kb.openEditDrawer(item)}
                    >
                      {item.title}
                    </span>
                    {!lockedWorkspace && <StatusChip tone="neutral">{item.workspace}</StatusChip>}
                    {(item.checklist_total ?? 0) > 0 && (
                      <span className="mb-text-xs mb-tertiary mb-tabular">
                        {item.checklist_done ?? 0}/{item.checklist_total}
                      </span>
                    )}
                    {hasWt && (
                      <StatusChip tone="accent" icon={<BranchesOutlined />}>
                        {wt?.branch || item.branch || 'worktree'}
                      </StatusChip>
                    )}
                  </div>

                  <div className={styles.taskRowRight}>
                    <Select
                      size="small"
                      className={styles.statusSelect}
                      value={item.status}
                      loading={kb.updatingKey === cardKey}
                      onChange={(val) => void kb.handleQuickStatus(item, val as TaskStatus)}
                      options={KANBAN_COLUMNS.map((c) => ({ value: c.status, label: c.label }))}
                    />
                    {hasWt && lockedWorkspace && (
                      <Tooltip title="查看 Worktree 变更">
                        <Button
                          size="small"
                          type="text"
                          icon={<DiffOutlined />}
                          onClick={() => void kb.handleOpenWorktreeDiff(item)}
                        />
                      </Tooltip>
                    )}
                    <ActionMenu items={buildRowActions(item)} />
                  </div>
                </div>
              );
            })}
          </div>
        )
      ) : (
        <div
          className={styles.kanbanGrid}
          style={{ ['--kanban-cols' as string]: visibleColumns.length }}
        >
          {visibleColumns.map((col) => {
            const colTasks = kb.groupedByStatus[col.status];
            const isOver = dropCol === col.status;
            return (
              <div
                key={col.status}
                className={
                  isOver ? `${styles.kanbanCol} ${styles.kanbanColDropOver}` : styles.kanbanCol
                }
                onDragOver={(e) => {
                  e.preventDefault();
                  if (dropCol !== col.status) setDropCol(col.status);
                }}
                onDragLeave={() => {
                  if (dropCol === col.status) setDropCol(null);
                }}
                onDrop={(e) => {
                  e.preventDefault();
                  setDropCol(null);
                  const key = e.dataTransfer.getData('text/plain') || draggingKey;
                  setDraggingKey(null);
                  if (!key) return;
                  const found = kb.tasks.find((t) => `${t.workspace}:${t.id}` === key);
                  if (found && found.status !== col.status) {
                    void kb.handleQuickStatus(found, col.status);
                  }
                }}
              >
                <div className={styles.kanbanColHead}>
                  <span className={styles.kanbanColTitle}>
                    <span>{col.label}</span>
                    <span className={styles.kanbanColCount}>{colTasks.length}</span>
                  </span>
                  <Tooltip title={`在「${col.label}」新建任务`}>
                    <Button
                      size="small"
                      type="text"
                      icon={<PlusOutlined />}
                      onClick={() => kb.openCreateDrawer(col.status)}
                    />
                  </Tooltip>
                </div>

                <div className={styles.kanbanColBody}>
                  {isOver && (
                    <div className={styles.kanbanDropPlaceholder}>松开移至「{col.label}」</div>
                  )}
                  {colTasks.length === 0 ? (
                    <div className={styles.kanbanEmpty}>暂无任务</div>
                  ) : (
                    colTasks.map((item) => {
                      const cardKey = `${item.workspace}:${item.id}`;
                      const isDone = item.status === 'done';
                      const typeLabel =
                        item.task_type && TASK_TYPE_META[item.task_type as TaskType]
                          ? TASK_TYPE_META[item.task_type as TaskType].label
                          : item.task_type;
                      const wsObj = kb.wsMap[item.workspace];
                      return (
                        <div
                          key={cardKey}
                          draggable
                          onDragStart={(e) => {
                            setDraggingKey(cardKey);
                            e.dataTransfer.setData('text/plain', cardKey);
                          }}
                          onDragEnd={() => {
                            setDraggingKey(null);
                            setDropCol(null);
                          }}
                          className={
                            isDone
                              ? `${styles.kanbanCard} ${styles.kanbanCardDone}`
                              : styles.kanbanCard
                          }
                        >
                          <div className={styles.kanbanCardTop}>
                            <div className="mb-row">
                              <span className="mb-mono mb-text-xs mb-tertiary">{item.id}</span>
                              {typeLabel && <Tag>{typeLabel}</Tag>}
                            </div>
                            <div
                              className={styles.kanbanHoverActions}
                              onClick={(e) => e.stopPropagation()}
                            >
                              <Tooltip title="复制 AI 执行指令">
                                <Button
                                  size="small"
                                  type="text"
                                  icon={<CopyOutlined />}
                                  onClick={() => kb.copyPrompt(item)}
                                />
                              </Tooltip>
                              <ActionMenu items={buildRowActions(item)} />
                            </div>
                          </div>

                          <div
                            className={
                              isDone
                                ? `${styles.kanbanCardTitle} ${styles.kanbanCardTitleDone}`
                                : styles.kanbanCardTitle
                            }
                            onClick={() => void kb.openEditDrawer(item)}
                          >
                            {item.title}
                          </div>

                          <div className={styles.kanbanMetaRow}>
                            <div className="mb-row">
                              {!lockedWorkspace && (
                                <button
                                  type="button"
                                  className={styles.kanbanWsLink}
                                  onClick={() => wsObj && onOpenWorkspace?.(wsObj)}
                                >
                                  {item.workspace}
                                </button>
                              )}
                              <span>{TASK_PRIORITY_LABELS[item.priority]}优</span>
                              {(item.checklist_total ?? 0) > 0 && (
                                <span className="mb-tabular">
                                  · {item.checklist_done ?? 0}/{item.checklist_total}
                                </span>
                              )}
                              {item.source && <span>· {item.source}</span>}
                            </div>
                            {item.updated_at && <RelativeTime value={item.updated_at} />}
                          </div>
                        </div>
                      );
                    })
                  )}
                </div>
              </div>
            );
          })}
        </div>
      )}

      <TaskEditorDrawer
        open={kb.drawerOpen}
        onClose={() => kb.setDrawerOpen(false)}
        editingTask={kb.editingTask}
        workspaces={workspaces}
        lockedWorkspace={lockedWorkspace}
        formWorkspace={kb.formWorkspace}
        onFormWorkspaceChange={kb.setFormWorkspace}
        formTitle={kb.formTitle}
        onFormTitleChange={kb.setFormTitle}
        formStatus={kb.formStatus}
        onFormStatusChange={kb.setFormStatus}
        formPriority={kb.formPriority}
        onFormPriorityChange={kb.setFormPriority}
        formBranch={kb.formBranch}
        onFormBranchChange={kb.setFormBranch}
        formBody={kb.formBody}
        onFormBodyChange={kb.setFormBody}
        formNote={kb.formNote}
        onFormNoteChange={kb.setFormNote}
        saving={kb.saving}
        onSave={() => void kb.handleSaveTask()}
        onDelete={
          kb.editingTask
            ? () => void kb.handleDelete(kb.editingTask!.workspace, kb.editingTask!.id)
            : undefined
        }
        snapshots={kb.taskSnapshots}
        snapshotsLoading={kb.taskSnapsLoading}
        onOpenSnapshotDiff={(id) => void kb.handleOpenSnapshotDiff(id)}
      />

      <SnapshotDiffDrawer
        open={kb.diffOpen}
        loading={kb.diffLoading}
        data={kb.diffData}
        onClose={() => kb.setDiffOpen(false)}
      />

      <Modal
        open={!!kb.wtDiffModal}
        title={kb.wtDiffModal ? `Worktree 隔离环境 — ${kb.wtDiffModal.task_id}` : ''}
        width={680}
        onCancel={() => kb.setWtDiffModal(null)}
        footer={
          kb.wtDiffModal ? (
            <div className="mb-row">
              <Popconfirm
                title={`清理 ${kb.wtDiffModal.task_id} 的隔离 Worktree？`}
                okText="确认清理"
                cancelText="取消"
                onConfirm={() =>
                  void kb.handleRemoveWorktree(
                    kb.wtDiffModal!.workspace,
                    kb.wtDiffModal!.task_id,
                    false
                  )
                }
              >
                <Button loading={kb.wtBusyId === kb.wtDiffModal.task_id}>清理目录</Button>
              </Popconfirm>
              <Popconfirm
                title={`强制丢弃未提交改动并清理 ${kb.wtDiffModal.task_id}？`}
                okText="强制清理"
                cancelText="取消"
                okButtonProps={{ danger: true }}
                onConfirm={() =>
                  void kb.handleRemoveWorktree(
                    kb.wtDiffModal!.workspace,
                    kb.wtDiffModal!.task_id,
                    true
                  )
                }
              >
                <Button danger loading={kb.wtBusyId === kb.wtDiffModal.task_id}>
                  强制清理
                </Button>
              </Popconfirm>
              <Button type="primary" onClick={() => kb.setWtDiffModal(null)}>
                关闭
              </Button>
            </div>
          ) : null
        }
      >
        {kb.wtDiffModal && (
          <div className="mb-stack-12">
            <CodeBlock title="git status" code={kb.wtDiffModal.summary.status_short || '(干净)'} />
            <CodeBlock
              title="git diff --stat"
              code={kb.wtDiffModal.summary.diff_stat || '(无变更)'}
            />
          </div>
        )}
      </Modal>
    </div>
  );
}

export { TASK_STATUS_LABELS };
