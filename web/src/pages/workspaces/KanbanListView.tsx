import type { Dispatch, SetStateAction } from 'react';
import { Button, Checkbox, Dropdown, Input, Popconfirm, Tooltip } from 'antd';
import type { MenuProps } from 'antd';
import {
  BranchesOutlined,
  CheckCircleOutlined,
  CheckOutlined,
  CopyOutlined,
  DiffOutlined,
  DownOutlined,
  PlusOutlined,
  RightOutlined,
} from '@ant-design/icons';
import type { WorkspaceItem } from '../../api';
import {
  ActionMenu,
  type ActionMenuItem,
  EmptyState,
  RelativeTime,
  StatusChip,
} from '../../components/ui';
import {
  TASK_PRIORITY_LABELS,
  TASK_STATUS_LABELS,
  TASK_TYPE_META,
  type TaskPriority,
  type TaskStatus,
  type TaskType,
} from './taskTypes';
import type { KanbanTaskItem } from './useKanbanTasks';
import styles from './TasksWorkbench.module.css';

const STATUS_DOT_CLASS: Record<TaskStatus, string> = {
  todo: styles.dotTodo,
  in_progress: styles.dotProgress,
  in_review: styles.dotReview,
  blocked: styles.dotBlocked,
  done: styles.dotDone,
};

const RING_CLASS: Record<TaskStatus, string> = {
  todo: styles.ringTodo,
  in_progress: styles.ringProgress,
  in_review: styles.ringReview,
  blocked: styles.ringBlocked,
  done: styles.ringDone,
};

const PRIO_CLASS: Record<TaskPriority, string> = {
  urgent: styles.prioUrgent,
  high: styles.prioHigh,
  medium: styles.prioMedium,
  low: styles.prioLow,
};

const NEXT_STATUS: Record<TaskStatus, TaskStatus> = {
  todo: 'in_progress',
  in_progress: 'in_review',
  in_review: 'done',
  blocked: 'in_progress',
  done: 'todo',
};

export interface KanbanListViewProps {
  defaultCreateWs: string;
  listQuickTitle: string;
  setListQuickTitle: (v: string) => void;
  saving: boolean;
  onSubmitListQuickAdd: () => void;
  filteredCount: number;
  visibleListStatuses: TaskStatus[];
  selectedStatus: TaskStatus | 'all';
  groupedByStatus: Record<TaskStatus, KanbanTaskItem[]>;
  collapsedGroups: Record<string, boolean>;
  setCollapsedGroups: Dispatch<SetStateAction<Record<string, boolean>>>;
  selectedKeys: Set<string>;
  toggleSelectGroup: (items: KanbanTaskItem[]) => void;
  toggleSelectOne: (key: string, orderedItems: KanbanTaskItem[], shiftKey: boolean) => void;
  bulkBusy: boolean;
  onBatchAcceptReview: (items: KanbanTaskItem[]) => void;
  onOpenCreateDrawer: (status: TaskStatus) => void;
  flatListItems: KanbanTaskItem[];
  activeIndex: number;
  setActiveIndex: (idx: number) => void;
  liveWorktrees: Record<string, { branch?: string } | undefined>;
  wsMap: Record<string, WorkspaceItem | undefined>;
  lockedWorkspace?: string;
  updatingKey: string | null;
  onOpenEditDrawer: (item: KanbanTaskItem) => void;
  onQuickStatus: (item: KanbanTaskItem, nextStatus: TaskStatus) => void;
  onOpenWorkspace?: (ws: WorkspaceItem) => void;
  buildPriorityMenu: (item: KanbanTaskItem) => MenuProps;
  onCopyPrompt: (item: KanbanTaskItem) => void;
  onOpenWorktreeDiff: (item: KanbanTaskItem) => void;
  buildRowActions: (item: KanbanTaskItem) => ActionMenuItem[];
}

export function KanbanListView({
  defaultCreateWs,
  listQuickTitle,
  setListQuickTitle,
  saving,
  onSubmitListQuickAdd,
  filteredCount,
  visibleListStatuses,
  selectedStatus,
  groupedByStatus,
  collapsedGroups,
  setCollapsedGroups,
  selectedKeys,
  toggleSelectGroup,
  toggleSelectOne,
  bulkBusy,
  onBatchAcceptReview,
  onOpenCreateDrawer,
  flatListItems,
  activeIndex,
  setActiveIndex,
  liveWorktrees,
  wsMap,
  lockedWorkspace,
  updatingKey,
  onOpenEditDrawer,
  onQuickStatus,
  onOpenWorkspace,
  buildPriorityMenu,
  onCopyPrompt,
  onOpenWorktreeDiff,
  buildRowActions,
}: KanbanListViewProps) {
  return (
    <div className={styles.listGroups}>
      <div className={styles.listQuickBar}>
        <PlusOutlined className="mb-tertiary" />
        <Input
          variant="borderless"
          placeholder={`快速添加到「${defaultCreateWs || '当前项目'}」，按 Enter 立即创建…`}
          value={listQuickTitle}
          onChange={(e) => setListQuickTitle(e.target.value)}
          onPressEnter={onSubmitListQuickAdd}
          disabled={saving}
        />
        {listQuickTitle.trim() && (
          <Button size="small" type="primary" loading={saving} onClick={onSubmitListQuickAdd}>
            添加
          </Button>
        )}
      </div>

      {filteredCount === 0 ? (
        <div className="mb-surface">
          <EmptyState
            title="暂无匹配的任务"
            description="你可以直接在上方输入框回车快速创建，或按 C 打开完整编辑器。"
            action={
              <Button type="primary" onClick={() => onOpenCreateDrawer('todo')}>
                新建任务
              </Button>
            }
          />
        </div>
      ) : (
        visibleListStatuses.map((status) => {
          const items = groupedByStatus[status];
          if (items.length === 0 && selectedStatus === 'all') return null;
          const collapsed = !!collapsedGroups[status];
          const selectedInGroup = items.filter((t) =>
            selectedKeys.has(`${t.workspace}:${t.id}`)
          ).length;
          const allGroupSelected = items.length > 0 && selectedInGroup === items.length;
          const someGroupSelected = selectedInGroup > 0 && selectedInGroup < items.length;
          return (
            <div key={status} className={styles.listGroup}>
              <div className={styles.listGroupHead}>
                <div className={styles.groupHeadLeft}>
                  {items.length > 0 && (
                    <span
                      className={
                        selectedKeys.size > 0 || allGroupSelected || someGroupSelected
                          ? `${styles.selectBoxWrap} ${styles.selectBoxVisible}`
                          : styles.selectBoxWrap
                      }
                      onClick={(e) => e.stopPropagation()}
                    >
                      <Checkbox
                        checked={allGroupSelected}
                        indeterminate={someGroupSelected}
                        aria-label={`全选「${TASK_STATUS_LABELS[status]}」分组任务`}
                        onChange={() => toggleSelectGroup(items)}
                      />
                    </span>
                  )}
                  <button
                    type="button"
                    className={styles.listGroupToggle}
                    onClick={() =>
                      setCollapsedGroups((prev) => ({ ...prev, [status]: !prev[status] }))
                    }
                    aria-expanded={!collapsed}
                  >
                    {collapsed ? <RightOutlined /> : <DownOutlined />}
                    <span className={`${styles.dot} ${STATUS_DOT_CLASS[status]}`} />
                    <span>{TASK_STATUS_LABELS[status]}</span>
                    <span className={styles.kanbanColCount}>{items.length}</span>
                  </button>
                </div>
                <div className={styles.groupHeadActions}>
                  {status === 'in_review' && items.length > 0 && (
                    <Popconfirm
                      title={`将当前「待验收」的 ${items.length} 个任务全部验收通过？`}
                      okText="全部通过"
                      cancelText="取消"
                      onConfirm={() => onBatchAcceptReview(items)}
                    >
                      <button type="button" className={styles.acceptAllBtn} disabled={bulkBusy}>
                        <CheckCircleOutlined />
                        <span>全部验收</span>
                      </button>
                    </Popconfirm>
                  )}
                  <Tooltip title={`在「${TASK_STATUS_LABELS[status]}」新建任务`}>
                    <Button
                      size="small"
                      type="text"
                      icon={<PlusOutlined />}
                      onClick={() => onOpenCreateDrawer(status)}
                    />
                  </Tooltip>
                </div>
              </div>

              {!collapsed &&
                items.map((item) => {
                  const cardKey = `${item.workspace}:${item.id}`;
                  const isSelected = selectedKeys.has(cardKey);
                  const flatIdx = flatListItems.findIndex(
                    (x) => x.workspace === item.workspace && x.id === item.id
                  );
                  const isKbdActive = flatIdx === activeIndex;
                  const wt = liveWorktrees[cardKey];
                  const hasWt = Boolean(wt || item.worktree_path);
                  const nextStatus = NEXT_STATUS[item.status];
                  const typeLabel =
                    item.task_type && TASK_TYPE_META[item.task_type as TaskType]
                      ? TASK_TYPE_META[item.task_type as TaskType].label
                      : item.task_type;
                  const wsObj = wsMap[item.workspace];

                  return (
                    <div
                      key={cardKey}
                      className={[
                        styles.listRow,
                        isKbdActive ? 'mb-kbd-active' : '',
                        isSelected ? styles.listRowSelected : '',
                      ]
                        .filter(Boolean)
                        .join(' ')}
                      onMouseEnter={() => {
                        if (flatIdx >= 0) setActiveIndex(flatIdx);
                      }}
                      onClick={() => onOpenEditDrawer(item)}
                    >
                      <div className={styles.listRowLeft}>
                        <span
                          className={
                            isSelected || selectedKeys.size > 0
                              ? `${styles.selectBoxWrap} ${styles.selectBoxVisible}`
                              : styles.selectBoxWrap
                          }
                          onClick={(e) => e.stopPropagation()}
                        >
                          <Checkbox
                            checked={isSelected}
                            aria-label={`选择任务 ${item.id}`}
                            onChange={(e) =>
                              toggleSelectOne(
                                cardKey,
                                flatListItems,
                                Boolean((e.nativeEvent as MouseEvent | undefined)?.shiftKey)
                              )
                            }
                          />
                        </span>

                        <Tooltip title={`点击推进至「${TASK_STATUS_LABELS[nextStatus]}」`}>
                          <button
                            type="button"
                            className={`${styles.statusRing} ${RING_CLASS[item.status]}`}
                            aria-label={`推进任务 ${item.id} 至 ${TASK_STATUS_LABELS[nextStatus]}`}
                            disabled={updatingKey === cardKey}
                            onClick={(e) => {
                              e.stopPropagation();
                              onQuickStatus(item, nextStatus);
                            }}
                          >
                            {item.status === 'done' && <CheckOutlined />}
                          </button>
                        </Tooltip>

                        <span className="mb-mono mb-text-xs mb-tertiary mb-nowrap">{item.id}</span>

                        <span
                          className={
                            item.status === 'done'
                              ? `${styles.listRowTitle} ${styles.kanbanCardTitleDone}`
                              : styles.listRowTitle
                          }
                        >
                          {item.title}
                        </span>
                      </div>

                      <div className={styles.listRowRight} onClick={(e) => e.stopPropagation()}>
                        {(item.checklist_total ?? 0) > 0 && (
                          <span className={styles.checklistText}>
                            {item.checklist_done ?? 0}/{item.checklist_total}
                          </span>
                        )}
                        {hasWt && (
                          <StatusChip tone="accent" icon={<BranchesOutlined />}>
                            {wt?.branch || item.branch || 'worktree'}
                          </StatusChip>
                        )}
                        {!lockedWorkspace && (
                          <button
                            type="button"
                            className={styles.wsLinkBtn}
                            onClick={() => wsObj && onOpenWorkspace?.(wsObj)}
                          >
                            {item.workspace}
                          </button>
                        )}
                        <Dropdown menu={buildPriorityMenu(item)} trigger={['click']}>
                          <button
                            type="button"
                            className={`${styles.prioBadge} ${PRIO_CLASS[item.priority]} ${styles.prioBadgeBtn}`}
                            title="点击快速调整优先级"
                            onClick={(e) => e.stopPropagation()}
                          >
                            {TASK_PRIORITY_LABELS[item.priority]}优
                          </button>
                        </Dropdown>
                        {typeLabel && <span className={styles.typePill}>{typeLabel}</span>}
                        {item.updated_at && <RelativeTime value={item.updated_at} />}
                        <Tooltip title="复制 AI 执行指令">
                          <Button
                            size="small"
                            type="text"
                            icon={<CopyOutlined />}
                            onClick={() => onCopyPrompt(item)}
                          />
                        </Tooltip>
                        {hasWt && lockedWorkspace && (
                          <Tooltip title="查看 Worktree 变更">
                            <Button
                              size="small"
                              type="text"
                              icon={<DiffOutlined />}
                              onClick={() => onOpenWorktreeDiff(item)}
                            />
                          </Tooltip>
                        )}
                        <ActionMenu items={buildRowActions(item)} />
                      </div>
                    </div>
                  );
                })}
            </div>
          );
        })
      )}
    </div>
  );
}
