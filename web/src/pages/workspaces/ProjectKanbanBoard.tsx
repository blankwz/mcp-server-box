import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Button,
  Checkbox,
  Dropdown,
  Input,
  Modal,
  Popconfirm,
  Segmented,
  Select,
  Tooltip,
} from 'antd';
import type { InputRef, MenuProps } from 'antd';
import {
  AppstoreOutlined,
  ArrowRightOutlined,
  BranchesOutlined,
  CheckCircleOutlined,
  CheckOutlined,
  CloseOutlined,
  CopyOutlined,
  DeleteOutlined,
  DiffOutlined,
  DownOutlined,
  EditOutlined,
  PlusOutlined,
  RightOutlined,
  SearchOutlined,
  UnorderedListOutlined,
} from '@ant-design/icons';
import { WorkspaceItem } from '../../api';
import {
  ActionMenu,
  CodeBlock,
  EmptyState,
  ListSkeleton,
  RelativeTime,
  StatusChip,
} from '../../components/ui';
import { useListKeyboardNav } from '../../utils/useListKeyboardNav';
import { useResponsive } from '../../utils/responsive';
import { SnapshotDiffDrawer } from '../audit/SnapshotDiffDrawer';
import { TaskEditorDrawer } from './TaskEditorDrawer';
import {
  KANBAN_COLUMNS,
  TASK_PRIORITY_LABELS,
  TASK_STATUS_LABELS,
  TASK_TYPE_META,
  TaskPriority,
  TaskStatus,
  TaskType,
} from './taskTypes';
import { KanbanTaskItem, SHOW_DONE_KEY, TaskSortBy, useKanbanTasks } from './useKanbanTasks';
import styles from './TasksWorkbench.module.css';

const VIEW_MODE_KEY = 'mcp_box_tasks_view_mode';

const STATUS_DOT_CLASS: Record<TaskStatus, string> = {
  todo: styles.dotTodo,
  in_progress: styles.dotProgress,
  in_review: styles.dotReview,
  blocked: styles.dotBlocked,
  done: styles.dotDone,
};

const COL_ACCENT_CLASS: Record<TaskStatus, string> = {
  todo: styles.colTodo,
  in_progress: styles.colProgress,
  in_review: styles.colReview,
  blocked: styles.colBlocked,
  done: styles.colDone,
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

const LIST_STATUS_ORDER: TaskStatus[] = ['in_progress', 'in_review', 'blocked', 'todo', 'done'];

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
  const [displayMode, setDisplayMode] = useState<'kanban' | 'list'>(() => {
    if (hideModeSwitch) return defaultDisplayMode;
    try {
      const saved = localStorage.getItem(VIEW_MODE_KEY);
      if (saved === 'kanban' || saved === 'list') return saved;
    } catch {
      // ignore
    }
    return defaultDisplayMode;
  });

  const [draggingKey, setDraggingKey] = useState<string | null>(null);
  const [dropCol, setDropCol] = useState<TaskStatus | null>(null);

  const [quickCol, setQuickCol] = useState<TaskStatus | null>(null);
  const [quickTitle, setQuickTitle] = useState('');
  const [listQuickTitle, setListQuickTitle] = useState('');
  const [collapsedGroups, setCollapsedGroups] = useState<Record<string, boolean>>({});
  const [selectedKeys, setSelectedKeys] = useState<Set<string>>(() => new Set());
  const lastSelectedKeyRef = useRef<string | null>(null);
  const searchInputRef = useRef<InputRef>(null);

  useEffect(() => {
    if (hideModeSwitch) {
      setDisplayMode(defaultDisplayMode);
    }
  }, [defaultDisplayMode, hideModeSwitch]);

  const kb = useKanbanTasks({ workspaces, lockedWorkspace, onTasksChanged });

  const effectiveMode = isMobile ? 'list' : displayMode;

  const flatListItems = useMemo(() => {
    if (effectiveMode !== 'list') return [];
    const statuses =
      kb.selectedStatus !== 'all'
        ? [kb.selectedStatus]
        : kb.showDone
          ? LIST_STATUS_ORDER
          : LIST_STATUS_ORDER.filter((s) => s !== 'done');
    const out: KanbanTaskItem[] = [];
    for (const st of statuses) {
      if (!collapsedGroups[st]) {
        out.push(...kb.groupedByStatus[st]);
      }
    }
    return out;
  }, [effectiveMode, kb.selectedStatus, kb.showDone, kb.groupedByStatus, collapsedGroups]);

  const { activeIndex, setActiveIndex } = useListKeyboardNav({
    items: flatListItems,
    enabled: effectiveMode === 'list' && !kb.drawerOpen,
    onOpen: (item) => void kb.openEditDrawer(item),
  });

  const visibleTaskKeys = useMemo(
    () => new Set(kb.filteredTasks.map((t) => `${t.workspace}:${t.id}`)),
    [kb.filteredTasks]
  );

  useEffect(() => {
    setSelectedKeys((prev) => {
      if (prev.size === 0) return prev;
      let changed = false;
      const next = new Set<string>();
      for (const k of prev) {
        if (visibleTaskKeys.has(k)) {
          next.add(k);
        } else {
          changed = true;
        }
      }
      return changed ? next : prev;
    });
  }, [visibleTaskKeys]);

  const selectedItems = useMemo(
    () => kb.filteredTasks.filter((t) => selectedKeys.has(`${t.workspace}:${t.id}`)),
    [kb.filteredTasks, selectedKeys]
  );

  const selectedPendingAcceptCount = useMemo(
    () => selectedItems.filter((t) => t.status !== 'done').length,
    [selectedItems]
  );

  const clearSelection = useCallback(() => {
    setSelectedKeys(new Set());
    lastSelectedKeyRef.current = null;
  }, []);

  const toggleSelectOne = useCallback(
    (key: string, orderedItems: KanbanTaskItem[], shiftKey = false) => {
      setSelectedKeys((prev) => {
        const next = new Set(prev);
        if (shiftKey && lastSelectedKeyRef.current) {
          const keys = orderedItems.map((t) => `${t.workspace}:${t.id}`);
          const start = keys.indexOf(lastSelectedKeyRef.current);
          const end = keys.indexOf(key);
          if (start >= 0 && end >= 0) {
            const [lo, hi] = start <= end ? [start, end] : [end, start];
            const shouldSelect = !prev.has(key);
            for (let i = lo; i <= hi; i++) {
              if (shouldSelect) next.add(keys[i]);
              else next.delete(keys[i]);
            }
            return next;
          }
        }
        if (next.has(key)) next.delete(key);
        else next.add(key);
        return next;
      });
      lastSelectedKeyRef.current = key;
    },
    []
  );

  const toggleSelectGroup = useCallback((items: KanbanTaskItem[]) => {
    if (items.length === 0) return;
    const keys = items.map((t) => `${t.workspace}:${t.id}`);
    setSelectedKeys((prev) => {
      const allSelected = keys.every((k) => prev.has(k));
      const next = new Set(prev);
      for (const k of keys) {
        if (allSelected) next.delete(k);
        else next.add(k);
      }
      return next;
    });
  }, []);

  const selectAllReviewTasks = useCallback(() => {
    const reviewItems = kb.groupedByStatus.in_review;
    if (reviewItems.length === 0) return;
    setSelectedKeys(new Set(reviewItems.map((t) => `${t.workspace}:${t.id}`)));
  }, [kb.groupedByStatus.in_review]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      const active = document.activeElement;
      if (
        active &&
        (active.tagName === 'INPUT' ||
          active.tagName === 'TEXTAREA' ||
          active.tagName === 'SELECT' ||
          (active as HTMLElement).isContentEditable)
      ) {
        return;
      }
      if (document.querySelector('.ant-drawer-open, .ant-modal-wrap:not([style*="display: none"])')) {
        return;
      }
      if (e.key === 'Escape' && selectedKeys.size > 0) {
        e.preventDefault();
        clearSelection();
      } else if (e.key.toLowerCase() === 'x' && effectiveMode === 'list' && activeIndex >= 0) {
        const target = flatListItems[activeIndex];
        if (target) {
          e.preventDefault();
          toggleSelectOne(`${target.workspace}:${target.id}`, flatListItems, e.shiftKey);
        }
      } else if (e.key === '/') {
        e.preventDefault();
        searchInputRef.current?.focus();
      } else if (e.key.toLowerCase() === 'c') {
        e.preventDefault();
        kb.openCreateDrawer('todo');
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [kb, selectedKeys.size, clearSelection, effectiveMode, activeIndex, flatListItems, toggleSelectOne]);

  const changeDisplayMode = (next: 'kanban' | 'list') => {
    setDisplayMode(next);
    try {
      localStorage.setItem(VIEW_MODE_KEY, next);
    } catch {
      // ignore
    }
  };

  const toggleShowDone = () => {
    const next = !kb.showDone;
    kb.setShowDone(next);
    try {
      localStorage.setItem(SHOW_DONE_KEY, next ? 'true' : 'false');
    } catch {
      // ignore
    }
  };

  const submitColumnQuickAdd = async (status: TaskStatus) => {
    const ok = await kb.handleQuickCreate(quickTitle, status);
    if (ok) {
      setQuickTitle('');
      setQuickCol(null);
    }
  };

  const submitListQuickAdd = async () => {
    const targetStatus: TaskStatus =
      kb.selectedStatus === 'all' ? 'todo' : kb.selectedStatus;
    const ok = await kb.handleQuickCreate(listQuickTitle, targetStatus);
    if (ok) {
      setListQuickTitle('');
    }
  };

  const buildPriorityMenu = useCallback(
    (item: KanbanTaskItem): MenuProps => ({
      items: (['urgent', 'high', 'medium', 'low'] as TaskPriority[]).map((p) => ({
        key: p,
        label: `${TASK_PRIORITY_LABELS[p]}优先级${item.priority === p ? '（当前）' : ''}`,
        disabled: item.priority === p,
        onClick: ({ domEvent }) => {
          domEvent.stopPropagation();
          void kb.handleQuickPriority(item, p);
        },
      })),
    }),
    [kb]
  );

  const buildRowActions = (item: KanbanTaskItem) => [
    {
      key: 'edit',
      label: '打开详情与编辑',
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
  ];

  const visibleColumns =
    kb.selectedStatus !== 'all'
      ? KANBAN_COLUMNS.filter((c) => c.status === kb.selectedStatus)
      : kb.showDone
        ? KANBAN_COLUMNS
        : KANBAN_COLUMNS.filter((c) => c.status !== 'done');

  const visibleListStatuses =
    kb.selectedStatus !== 'all'
      ? [kb.selectedStatus]
      : kb.showDone
        ? LIST_STATUS_ORDER
        : LIST_STATUS_ORDER.filter((s) => s !== 'done');

  const hasActiveFilter =
    (!lockedWorkspace && kb.selectedWs !== 'all') ||
    kb.selectedStatus !== 'all' ||
    kb.selectedType !== 'all' ||
    kb.selectedSource !== 'all' ||
    kb.keyword.trim().length > 0;

  const totalCount = kb.statusCounts.all;
  const doneCount = kb.statusCounts.done;
  const donePct = totalCount > 0 ? Math.round((doneCount / totalCount) * 100) : 0;

  const currentEditingItem = useMemo(() => {
    if (!kb.editingTask) return null;
    return (
      kb.tasks.find(
        (t) => t.workspace === kb.editingTask!.workspace && t.id === kb.editingTask!.id
      ) || null
    );
  }, [kb.editingTask, kb.tasks]);

  const drawerQueue = effectiveMode === 'list' ? flatListItems : kb.filteredTasks;

  const currentDrawerIdx = useMemo(() => {
    if (!kb.editingTask) return -1;
    return drawerQueue.findIndex(
      (t) => t.workspace === kb.editingTask!.workspace && t.id === kb.editingTask!.id
    );
  }, [drawerQueue, kb.editingTask]);

  const prevDrawerTask = currentDrawerIdx > 0 ? drawerQueue[currentDrawerIdx - 1] : null;
  const nextDrawerTask =
    currentDrawerIdx >= 0 && currentDrawerIdx < drawerQueue.length - 1
      ? drawerQueue[currentDrawerIdx + 1]
      : null;

  const nextReviewTask = useMemo(() => {
    if (!kb.editingTask) return null;
    const reviewList = kb.groupedByStatus.in_review;
    const curIdx = reviewList.findIndex(
      (t) => t.workspace === kb.editingTask!.workspace && t.id === kb.editingTask!.id
    );
    if (curIdx >= 0 && curIdx + 1 < reviewList.length) return reviewList[curIdx + 1];
    return (
      reviewList.find(
        (t) => !(t.workspace === kb.editingTask!.workspace && t.id === kb.editingTask!.id)
      ) || null
    );
  }, [kb.editingTask, kb.groupedByStatus.in_review]);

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
    <div
      className={
        selectedItems.length > 0 ? `${styles.root} ${styles.rootWithSelection}` : styles.root
      }
    >
      {/* 1. Telemetry Overview Strip */}
      <div className={styles.summaryBar}>
        <div className={styles.summaryMetrics} role="tablist" aria-label="按任务状态筛选">
          <button
            type="button"
            role="tab"
            aria-selected={kb.selectedStatus === 'all'}
            className={
              kb.selectedStatus === 'all'
                ? `${styles.summaryPill} ${styles.summaryPillActive}`
                : styles.summaryPill
            }
            onClick={() => kb.setSelectedStatus('all')}
          >
            <span>全部</span>
            <span className={styles.summaryCount}>{kb.statusCounts.all}</span>
          </button>
          {KANBAN_COLUMNS.map((col) => {
            const active = kb.selectedStatus === col.status;
            return (
              <button
                key={col.status}
                type="button"
                role="tab"
                aria-selected={active}
                className={
                  active ? `${styles.summaryPill} ${styles.summaryPillActive}` : styles.summaryPill
                }
                onClick={() => kb.setSelectedStatus(active ? 'all' : col.status)}
              >
                <span className={`${styles.dot} ${STATUS_DOT_CLASS[col.status]}`} />
                <span>{col.label}</span>
                <span className={styles.summaryCount}>{kb.statusCounts[col.status]}</span>
              </button>
            );
          })}
        </div>

        <div className={styles.progressWrap} aria-label={`任务完成进度 ${donePct}%`}>
          <div className={styles.progressTrack}>
            <div className={styles.progressFill} style={{ width: `${donePct}%` }} />
          </div>
          <span className={styles.progressLabel}>
            {doneCount}/{totalCount} · {donePct}%
          </span>
        </div>
      </div>

      {/* 2. Clean Two-Tier Toolbar */}
      <div className={styles.toolbar}>
        <div className={styles.toolbarLeft}>
          <div className={styles.searchInput}>
            <Input
              ref={searchInputRef}
              allowClear
              prefix={<SearchOutlined className="mb-tertiary" />}
              suffix={!kb.keyword ? <kbd className={styles.kbdHint}>/</kbd> : undefined}
              placeholder="搜索任务标题、编号或项目…"
              value={kb.keyword}
              onChange={(e) => kb.setKeyword(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Escape') {
                  if (kb.keyword) {
                    e.stopPropagation();
                    kb.setKeyword('');
                  } else {
                    searchInputRef.current?.blur();
                  }
                }
              }}
            />
          </div>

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

          <Select
            popupMatchSelectWidth={false}
            className={styles.filterSelect}
            value={kb.sortBy}
            onChange={(v) => kb.setSortBy(v as TaskSortBy)}
            options={[
              { value: 'updated', label: '按最近更新' },
              { value: 'priority', label: '按优先级' },
              { value: 'id', label: '按编号倒序' },
            ]}
          />

          {hasActiveFilter && (
            <Button
              type="link"
              size="small"
              onClick={() => {
                if (!lockedWorkspace) kb.setSelectedWs('all');
                kb.setSelectedStatus('all');
                kb.setSelectedType('all');
                kb.setSelectedSource('all');
                kb.setKeyword('');
              }}
            >
              清空筛选
            </Button>
          )}
        </div>

        <div className={styles.toolbarRight}>
          {kb.groupedByStatus.in_review.length > 0 && selectedItems.length === 0 && (
            <Tooltip title="选中全部待验收任务并打开批量验收条">
              <Button
                size="small"
                icon={<CheckCircleOutlined />}
                onClick={selectAllReviewTasks}
              >
                批量验收 ({kb.groupedByStatus.in_review.length})
              </Button>
            </Tooltip>
          )}

          {kb.selectedStatus === 'all' && (
            <Button size="small" type={kb.showDone ? 'default' : 'text'} onClick={toggleShowDone}>
              {kb.showDone ? '隐藏已完成' : `已完成 (${kb.statusCounts.done})`}
            </Button>
          )}

          {!isMobile && !hideModeSwitch && (
            <Segmented
              size="small"
              value={displayMode}
              onChange={(v) => changeDisplayMode(v as 'kanban' | 'list')}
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
            <span>新建任务</span>
            {!isMobile && <kbd className={styles.kbdHintOnPrimary}>C</kbd>}
          </Button>
        </div>
      </div>

      {/* 3. Main Workbench Surface */}
      {kb.loading && kb.tasks.length === 0 ? (
        <ListSkeleton rows={4} />
      ) : effectiveMode === 'list' ? (
        <div className={styles.listGroups}>
          {/* Inline Quick-Add Bar for List View */}
          <div className={styles.listQuickBar}>
            <PlusOutlined className="mb-tertiary" />
            <Input
              variant="borderless"
              placeholder={`快速添加到「${kb.defaultCreateWs() || '当前项目'}」，按 Enter 立即创建…`}
              value={listQuickTitle}
              onChange={(e) => setListQuickTitle(e.target.value)}
              onPressEnter={() => void submitListQuickAdd()}
              disabled={kb.saving}
            />
            {listQuickTitle.trim() && (
              <Button
                size="small"
                type="primary"
                loading={kb.saving}
                onClick={() => void submitListQuickAdd()}
              >
                添加
              </Button>
            )}
          </div>

          {kb.filteredTasks.length === 0 ? (
            <div className="mb-surface">
              <EmptyState
                title="暂无匹配的任务"
                description="你可以直接在上方输入框回车快速创建，或按 C 打开完整编辑器。"
                action={
                  <Button type="primary" onClick={() => kb.openCreateDrawer('todo')}>
                    新建任务
                  </Button>
                }
              />
            </div>
          ) : (
            visibleListStatuses.map((status) => {
              const items = kb.groupedByStatus[status];
              if (items.length === 0 && kb.selectedStatus === 'all') return null;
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
                          onConfirm={() => {
                            void kb.handleBatchStatus(items, 'done', '验收通过').then(() => {
                              clearSelection();
                            });
                          }}
                        >
                          <button
                            type="button"
                            className={styles.acceptAllBtn}
                            disabled={kb.bulkBusy}
                          >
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
                          onClick={() => kb.openCreateDrawer(status)}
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
                      const wt = kb.liveWorktrees[cardKey];
                      const hasWt = Boolean(wt || item.worktree_path);
                      const nextStatus = NEXT_STATUS[item.status];
                      const typeLabel =
                        item.task_type && TASK_TYPE_META[item.task_type as TaskType]
                          ? TASK_TYPE_META[item.task_type as TaskType].label
                          : item.task_type;
                      const wsObj = kb.wsMap[item.workspace];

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
                          onClick={() => void kb.openEditDrawer(item)}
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
                                disabled={kb.updatingKey === cardKey}
                                onClick={(e) => {
                                  e.stopPropagation();
                                  void kb.handleQuickStatus(item, nextStatus);
                                }}
                              >
                                {item.status === 'done' && <CheckOutlined />}
                              </button>
                            </Tooltip>

                            <span className="mb-mono mb-text-xs mb-tertiary mb-nowrap">
                              {item.id}
                            </span>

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
                                onClick={() => kb.copyPrompt(item)}
                              />
                            </Tooltip>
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
              );
            })
          )}
        </div>
      ) : (
        <div
          className={styles.kanbanGrid}
          style={{ ['--kanban-cols' as string]: visibleColumns.length }}
        >
          {visibleColumns.map((col) => {
            const colTasks = kb.groupedByStatus[col.status];
            const isOver = dropCol === col.status;
            const isQuickOpen = quickCol === col.status;
            const selectedInCol = colTasks.filter((t) =>
              selectedKeys.has(`${t.workspace}:${t.id}`)
            ).length;
            const allColSelected = colTasks.length > 0 && selectedInCol === colTasks.length;
            const someColSelected = selectedInCol > 0 && selectedInCol < colTasks.length;

            return (
              <div
                key={col.status}
                className={[
                  styles.kanbanCol,
                  COL_ACCENT_CLASS[col.status],
                  isOver ? styles.kanbanColDropOver : '',
                ]
                  .filter(Boolean)
                  .join(' ')}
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
                    {colTasks.length > 0 && (
                      <span
                        className={[
                          styles.selectBoxWrap,
                          styles.colSelectWrap,
                          selectedKeys.size > 0 || allColSelected || someColSelected
                            ? styles.selectBoxVisible
                            : '',
                        ]
                          .filter(Boolean)
                          .join(' ')}
                        onClick={(e) => e.stopPropagation()}
                      >
                        <Checkbox
                          checked={allColSelected}
                          indeterminate={someColSelected}
                          aria-label={`全选「${col.label}」列任务`}
                          onChange={() => toggleSelectGroup(colTasks)}
                        />
                      </span>
                    )}
                    <span className={`${styles.dot} ${STATUS_DOT_CLASS[col.status]}`} />
                    <span>{col.label}</span>
                    <span className={styles.kanbanColCount}>{colTasks.length}</span>
                  </span>
                  <div className={styles.colHeadActions}>
                    {col.status === 'in_review' && colTasks.length > 0 && (
                      <Popconfirm
                        title={`将当前「待验收」列的 ${colTasks.length} 个任务全部验收通过？`}
                        okText="全部通过"
                        cancelText="取消"
                        onConfirm={() => {
                          void kb.handleBatchStatus(colTasks, 'done', '验收通过').then(() => {
                            clearSelection();
                          });
                        }}
                      >
                        <button
                          type="button"
                          className={styles.acceptAllBtn}
                          disabled={kb.bulkBusy}
                        >
                          <CheckCircleOutlined />
                          <span>全部验收</span>
                        </button>
                      </Popconfirm>
                    )}
                    <Tooltip title={`在「${col.label}」快速添加任务`}>
                      <Button
                        size="small"
                        type="text"
                        icon={<PlusOutlined />}
                        onClick={() => {
                          setQuickCol(col.status);
                          setQuickTitle('');
                        }}
                      />
                    </Tooltip>
                  </div>
                </div>

                <div className={styles.kanbanColBody}>
                  {isOver && (
                    <div className={styles.kanbanDropHint}>松开移至「{col.label}」</div>
                  )}

                  {isQuickOpen && (
                    <div className={styles.quickAddCard}>
                      <Input
                        size="small"
                        autoFocus
                        placeholder="输入任务标题，按 Enter 创建…"
                        value={quickTitle}
                        onChange={(e) => setQuickTitle(e.target.value)}
                        onPressEnter={() => void submitColumnQuickAdd(col.status)}
                        onKeyDown={(e) => {
                          if (e.key === 'Escape') {
                            setQuickCol(null);
                            setQuickTitle('');
                          }
                        }}
                      />
                      <div className={styles.quickAddFooter}>
                        <span className="mb-text-xs mb-tertiary">
                          {kb.defaultCreateWs() || '默认项目'}
                        </span>
                        <div className="mb-row">
                          <Button
                            size="small"
                            type="text"
                            onClick={() => {
                              setQuickCol(null);
                              setQuickTitle('');
                            }}
                          >
                            取消
                          </Button>
                          <Button
                            size="small"
                            type="primary"
                            loading={kb.saving}
                            onClick={() => void submitColumnQuickAdd(col.status)}
                          >
                            创建
                          </Button>
                        </div>
                      </div>
                    </div>
                  )}

                  {colTasks.length === 0 && !isQuickOpen ? (
                    <div className={styles.kanbanEmpty}>暂无任务</div>
                  ) : (
                    colTasks.map((item) => {
                      const cardKey = `${item.workspace}:${item.id}`;
                      const isSelected = selectedKeys.has(cardKey);
                      const isDone = item.status === 'done';
                      const isDragging = draggingKey === cardKey;
                      const nextStatus = NEXT_STATUS[item.status];
                      const typeLabel =
                        item.task_type && TASK_TYPE_META[item.task_type as TaskType]
                          ? TASK_TYPE_META[item.task_type as TaskType].label
                          : item.task_type;
                      const wsObj = kb.wsMap[item.workspace];
                      const ckTotal = item.checklist_total ?? 0;
                      const ckDone = item.checklist_done ?? 0;
                      const ckPct = ckTotal > 0 ? Math.round((ckDone / ckTotal) * 100) : 0;
                      const wt = kb.liveWorktrees[cardKey];
                      const hasWt = Boolean(wt || item.worktree_path);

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
                          onClick={() => void kb.openEditDrawer(item)}
                          className={[
                            styles.kanbanCard,
                            isDone ? styles.kanbanCardDone : '',
                            isDragging ? styles.kanbanCardDragging : '',
                            isSelected ? styles.kanbanCardSelected : '',
                          ]
                            .filter(Boolean)
                            .join(' ')}
                        >
                          <div className={styles.kanbanCardTop}>
                            <div className="mb-row">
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
                                      colTasks,
                                      Boolean((e.nativeEvent as MouseEvent | undefined)?.shiftKey)
                                    )
                                  }
                                />
                              </span>
                              <span className="mb-mono mb-text-xs mb-tertiary">{item.id}</span>
                              <Dropdown menu={buildPriorityMenu(item)} trigger={['click']}>
                                <button
                                  type="button"
                                  className={`${styles.prioBadge} ${PRIO_CLASS[item.priority]} ${styles.prioBadgeBtn}`}
                                  title="点击快速调整优先级"
                                  onClick={(e) => e.stopPropagation()}
                                >
                                  {TASK_PRIORITY_LABELS[item.priority]}
                                </button>
                              </Dropdown>
                              {typeLabel && <span className={styles.typePill}>{typeLabel}</span>}
                            </div>

                            <div
                              className={styles.kanbanHoverActions}
                              onClick={(e) => e.stopPropagation()}
                            >
                              <Tooltip title={`推进至「${TASK_STATUS_LABELS[nextStatus]}」`}>
                                <Button
                                  size="small"
                                  type="text"
                                  icon={<ArrowRightOutlined />}
                                  loading={kb.updatingKey === cardKey}
                                  onClick={() => void kb.handleQuickStatus(item, nextStatus)}
                                />
                              </Tooltip>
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
                          >
                            {item.title}
                          </div>

                          {ckTotal > 0 && (
                            <div className={styles.checklistRow}>
                              <div className={styles.checklistTrack}>
                                <div
                                  className={
                                    ckDone >= ckTotal
                                      ? `${styles.checklistFill} ${styles.checklistFillDone}`
                                      : styles.checklistFill
                                  }
                                  style={{ width: `${ckPct}%` }}
                                />
                              </div>
                              <span className={styles.checklistText}>
                                {ckDone}/{ckTotal}
                              </span>
                            </div>
                          )}

                          <div className={styles.kanbanMetaRow} onClick={(e) => e.stopPropagation()}>
                            <div className="mb-row">
                              {!lockedWorkspace && (
                                <button
                                  type="button"
                                  className={styles.wsLinkBtn}
                                  onClick={() => wsObj && onOpenWorkspace?.(wsObj)}
                                >
                                  {item.workspace}
                                </button>
                              )}
                              {hasWt && (
                                <StatusChip tone="accent" icon={<BranchesOutlined />}>
                                  {wt?.branch || item.branch || 'wt'}
                                </StatusChip>
                              )}
                            </div>
                            {item.updated_at && <RelativeTime value={item.updated_at} />}
                          </div>
                        </div>
                      );
                    })
                  )}

                  {!isQuickOpen && (
                    <button
                      type="button"
                      className={styles.quickAddTrigger}
                      onClick={() => {
                        setQuickCol(col.status);
                        setQuickTitle('');
                      }}
                    >
                      <PlusOutlined />
                      <span>快速添加</span>
                    </button>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      )}

      {/* 4. Floating Bulk Action Bar */}
      {selectedItems.length > 0 && (
        <div className={styles.bulkBar} role="region" aria-label="批量任务操作栏">
          <div className={styles.bulkBarInfo}>
            <span className={styles.bulkCountBadge}>{selectedItems.length}</span>
            <span className="mb-text-sm mb-semibold">已选任务</span>
            {selectedItems.length < kb.filteredTasks.length && (
              <Button
                size="small"
                type="link"
                disabled={kb.bulkBusy}
                onClick={() =>
                  setSelectedKeys(new Set(kb.filteredTasks.map((t) => `${t.workspace}:${t.id}`)))
                }
              >
                全选当前 ({kb.filteredTasks.length})
              </Button>
            )}
          </div>

          <span className={styles.bulkDivider} />

          <div className={styles.bulkBarActions}>
            {selectedPendingAcceptCount > 0 && (
              <Button
                size="small"
                type="primary"
                icon={<CheckCircleOutlined />}
                loading={kb.bulkBusy}
                onClick={() => {
                  void kb.handleBatchStatus(selectedItems, 'done', '验收通过').then(() => {
                    clearSelection();
                  });
                }}
              >
                批量验收通过 ({selectedPendingAcceptCount})
              </Button>
            )}

            <Select
              size="small"
              className={styles.bulkSelect}
              placeholder="移至状态"
              value={undefined}
              disabled={kb.bulkBusy}
              popupMatchSelectWidth={false}
              onChange={(nextStatus: TaskStatus) => {
                void kb
                  .handleBatchStatus(
                    selectedItems,
                    nextStatus,
                    `移至「${TASK_STATUS_LABELS[nextStatus]}」`
                  )
                  .then(() => {
                    clearSelection();
                  });
              }}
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
              disabled={kb.bulkBusy}
              popupMatchSelectWidth={false}
              onChange={(nextPrio: TaskPriority) => {
                void kb.handleBatchPriority(selectedItems, nextPrio).then(() => {
                  clearSelection();
                });
              }}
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
              onConfirm={() => {
                void kb.handleBatchDelete(selectedItems).then(() => {
                  clearSelection();
                });
              }}
            >
              <Button size="small" danger icon={<DeleteOutlined />} loading={kb.bulkBusy}>
                删除
              </Button>
            </Popconfirm>

            <Tooltip title="清空选择 (Esc)">
              <Button
                size="small"
                type="text"
                icon={<CloseOutlined />}
                disabled={kb.bulkBusy}
                onClick={clearSelection}
              />
            </Tooltip>
          </div>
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
        isDirty={kb.isFormDirty}
        saving={kb.saving}
        onSave={() => void kb.handleSaveTask()}
        onCopyPrompt={currentEditingItem ? () => kb.copyPrompt(currentEditingItem) : undefined}
        onPrevTask={prevDrawerTask ? () => void kb.openEditDrawer(prevDrawerTask) : undefined}
        onNextTask={nextDrawerTask ? () => void kb.openEditDrawer(nextDrawerTask) : undefined}
        hasNextReview={Boolean(nextReviewTask)}
        onAcceptReview={
          kb.editingTask ? () => void kb.handleReviewDecision('done', nextReviewTask) : undefined
        }
        onReturnToProgress={
          kb.editingTask
            ? () => void kb.handleReviewDecision('in_progress', nextReviewTask)
            : undefined
        }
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
