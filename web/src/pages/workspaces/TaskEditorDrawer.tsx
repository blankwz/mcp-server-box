import { useEffect, useMemo, useState } from 'react';
import { Button, Checkbox, Input, Popconfirm, Popover, Select, Tooltip, message } from 'antd';
import {
  CheckCircleOutlined,
  CopyOutlined,
  DeleteOutlined,
  DiffOutlined,
  LeftOutlined,
  PlusOutlined,
  RightOutlined,
  RobotOutlined,
  RollbackOutlined,
} from '@ant-design/icons';
import { SnapshotItem, WorkspaceItem, apiFetch } from '../../api';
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
  isDirty?: boolean;
  saving: boolean;
  onSave: () => void;
  onDelete?: () => void;
  onCopyPrompt?: () => void;
  onPrevTask?: () => void;
  onNextTask?: () => void;
  hasNextReview?: boolean;
  onAcceptReview?: () => void;
  onReturnToProgress?: () => void;
  snapshots: SnapshotItem[];
  snapshotsLoading: boolean;
  onOpenSnapshotDiff: (id: number) => void;
}

interface ParsedChecklistLine {
  lineIndex: number;
  checked: boolean;
  text: string;
}

const CHECKLIST_RE = /^(\s*[-*]\s+\[)([ xX])(\]\s+)(.*)$/;

function parseChecklist(body: string): ParsedChecklistLine[] {
  const lines = body.split(/\r?\n/);
  const items: ParsedChecklistLine[] = [];
  for (let i = 0; i < lines.length; i++) {
    const m = lines[i].match(CHECKLIST_RE);
    if (m) {
      items.push({
        lineIndex: i,
        checked: m[2].toLowerCase() === 'x',
        text: m[4],
      });
    }
  }
  return items;
}

function toggleChecklistLine(body: string, lineIndex: number): string {
  const eol = body.includes('\r\n') ? '\r\n' : '\n';
  const lines = body.split(/\r?\n/);
  if (lineIndex < 0 || lineIndex >= lines.length) return body;
  const m = lines[lineIndex].match(CHECKLIST_RE);
  if (!m) return body;
  const nextMark = m[2].toLowerCase() === 'x' ? ' ' : 'x';
  lines[lineIndex] = `${m[1]}${nextMark}${m[3]}${m[4]}`;
  return lines.join(eol);
}

function appendChecklistItem(body: string, text: string): string {
  const clean = text.trim();
  if (!clean) return body;
  const eol = body.includes('\r\n') ? '\r\n' : '\n';
  const lines = body.split(/\r?\n/);
  let lastChecklistIdx = -1;
  for (let i = 0; i < lines.length; i++) {
    if (CHECKLIST_RE.test(lines[i])) lastChecklistIdx = i;
  }
  if (lastChecklistIdx >= 0) {
    lines.splice(lastChecklistIdx + 1, 0, `- [ ] ${clean}`);
    return lines.join(eol);
  }
  const trimmed = body.trimEnd();
  if (!trimmed) return `## 拆解子任务${eol}${eol}- [ ] ${clean}`;
  return `${trimmed}${eol}${eol}## 拆解子任务${eol}${eol}- [ ] ${clean}`;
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
  isDirty = false,
  saving,
  onSave,
  onDelete,
  onCopyPrompt,
  onPrevTask,
  onNextTask,
  hasNextReview = false,
  onAcceptReview,
  onReturnToProgress,
  snapshots,
  snapshotsLoading,
  onOpenSnapshotDiff,
}: TaskEditorDrawerProps) {
  const [newSubtask, setNewSubtask] = useState('');
  const [dispatchPopoverOpen, setDispatchPopoverOpen] = useState(false);
  const [dispatchBots, setDispatchBots] = useState<Array<{ id: string; name: string; bot_kind?: string; workspace: string; status: string }>>([]);
  const [dispatchBotId, setDispatchBotId] = useState<string>('');
  const [dispatchingToBot, setDispatchingToBot] = useState(false);

  const loadDispatchBots = async () => {
    try {
      const res = await apiFetch<{ items: Array<{ id: string; name: string; bot_kind?: string; workspace: string; status: string }> }>('/api/admin/bots');
      setDispatchBots(Array.isArray(res.items) ? res.items : []);
    } catch {
      // ignore
    }
  };

  const handleDispatchToBot = async () => {
    if (!editingTask) return;
    setDispatchingToBot(true);
    try {
      const content = `${formTitle}\n\n${formBody}`.trim().slice(0, 3800);
      const res = await apiFetch<{ dispatch_id: string; mail_detail: string }>(
        '/api/admin/bots/dispatch',
        {
          method: 'POST',
          body: JSON.stringify({
            workspace: editingTask.workspace,
            bot_id: dispatchBotId,
            content,
            task_id: editingTask.id,
            send_wake_email: true,
          }),
        }
      );
      message.success(`已派给 Bot (${res.dispatch_id})：${res.mail_detail}`);
      setDispatchPopoverOpen(false);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '派给 Bot 失败');
    } finally {
      setDispatchingToBot(false);
    }
  };

  const checklistItems = useMemo(() => parseChecklist(formBody), [formBody]);
  const checklistDone = useMemo(
    () => checklistItems.filter((item) => item.checked).length,
    [checklistItems]
  );
  const checklistPct =
    checklistItems.length > 0 ? Math.round((checklistDone / checklistItems.length) * 100) : 0;

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
        e.preventDefault();
        if (!saving) onSave();
        return;
      }
      if (e.ctrlKey || e.metaKey || e.altKey) return;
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
      if (e.key === '[' && onPrevTask) {
        e.preventDefault();
        onPrevTask();
      } else if (e.key === ']' && onNextTask) {
        e.preventDefault();
        onNextTask();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open, saving, onSave, onPrevTask, onNextTask]);

  const handleAddSubtask = () => {
    if (!newSubtask.trim()) return;
    onFormBodyChange(appendChecklistItem(formBody, newSubtask));
    setNewSubtask('');
  };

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
            {(onPrevTask || onNextTask) && (
              <div className={wbStyles.navBtnGroup}>
                <Tooltip title="上一个任务 ([)">
                  <Button
                    size="small"
                    type="text"
                    icon={<LeftOutlined />}
                    disabled={!onPrevTask}
                    onClick={onPrevTask}
                  />
                </Tooltip>
                <Tooltip title="下一个任务 (])">
                  <Button
                    size="small"
                    type="text"
                    icon={<RightOutlined />}
                    disabled={!onNextTask}
                    onClick={onNextTask}
                  />
                </Tooltip>
              </div>
            )}
            {onCopyPrompt && (
              <Button size="small" icon={<CopyOutlined />} onClick={onCopyPrompt}>
                复制 AI 指令
              </Button>
            )}
            <Popover
              trigger="click"
              open={dispatchPopoverOpen}
              onOpenChange={(next) => {
                setDispatchPopoverOpen(next);
                if (next) void loadDispatchBots();
              }}
              content={
                <div className="mb-stack-8" style={{ width: 260 }}>
                  <div className="mb-text-xs mb-muted">
                    将任务 {editingTask.id} 派发到 Bot 工厂执行，进展与结果将自动回写到本任务卡。
                  </div>
                  <Select
                    size="small"
                    className="mb-w-full"
                    value={dispatchBotId || '__auto__'}
                    onChange={(v) => setDispatchBotId(v === '__auto__' ? '' : v)}
                    options={[
                      { label: '自动指派本项目值班 Bot', value: '__auto__' },
                      ...dispatchBots
                        .filter(
                          (b) =>
                            b.status === 'active' &&
                            (b.bot_kind === 'workflow' ||
                              !b.workspace ||
                              b.workspace === editingTask.workspace)
                        )
                        .map((b) => ({
                          label: `${b.bot_kind === 'workflow' ? '[流程] ' : ''}${b.name} (${b.id})`,
                          value: b.id,
                        })),
                    ]}
                  />
                  <Button
                    size="small"
                    type="primary"
                    block
                    loading={dispatchingToBot}
                    onClick={() => void handleDispatchToBot()}
                  >
                    确认派单并唤醒
                  </Button>
                </div>
              }
            >
              <Button size="small" icon={<RobotOutlined />}>
                派给 Bot
              </Button>
            </Popover>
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
          {editingTask && isDirty && (
            <span className={wbStyles.dirtyIndicator}>
              <span className={wbStyles.dirtyDot} />
              <span>有未保存更改</span>
            </span>
          )}
          <Button onClick={onClose}>取消</Button>
          <Button type="primary" loading={saving} onClick={onSave}>
            <span>{editingTask ? '保存任务' : '创建任务'}</span>
            {!saving && <kbd className={wbStyles.kbdHintOnPrimary}>{saveShortcut}</kbd>}
          </Button>
        </>
      }
    >
      <div className="mb-stack-16">
        {editingTask && formStatus === 'in_review' && (onAcceptReview || onReturnToProgress) && (
          <div className={wbStyles.reviewActionBanner}>
            <span className={wbStyles.reviewBannerText}>
              <span className={`${wbStyles.dot} ${wbStyles.dotReview}`} />
              <span>此任务正在等待验收</span>
            </span>
            <div className={wbStyles.reviewBannerActions}>
              {onReturnToProgress && (
                <Button
                  size="small"
                  icon={<RollbackOutlined />}
                  disabled={saving}
                  onClick={onReturnToProgress}
                >
                  退回进行中
                </Button>
              )}
              {onAcceptReview && (
                <Button
                  size="small"
                  type="primary"
                  icon={<CheckCircleOutlined />}
                  loading={saving}
                  onClick={onAcceptReview}
                >
                  {hasNextReview ? '验收通过并下一个' : '验收通过'}
                </Button>
              )}
            </div>
          </div>
        )}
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

        <div className={wbStyles.drawerChecklistBox}>
          <div className={wbStyles.drawerChecklistHead}>
            <span className="mb-text-xs mb-semibold">
              子任务清单
              {checklistItems.length > 0 ? ` (${checklistDone}/${checklistItems.length})` : ''}
            </span>
            {checklistItems.length > 0 && (
              <div className={wbStyles.progressWrap}>
                <div className={wbStyles.progressTrack}>
                  <div className={wbStyles.progressFill} style={{ width: `${checklistPct}%` }} />
                </div>
                <span className={wbStyles.progressLabel}>{checklistPct}%</span>
              </div>
            )}
          </div>

          {checklistItems.length > 0 && (
            <div className={wbStyles.drawerChecklistList}>
              {checklistItems.map((item) => (
                <label key={item.lineIndex} className={wbStyles.drawerChecklistItem}>
                  <Checkbox
                    checked={item.checked}
                    onChange={() =>
                      onFormBodyChange(toggleChecklistLine(formBody, item.lineIndex))
                    }
                  />
                  <span className={item.checked ? wbStyles.drawerChecklistDone : undefined}>
                    {item.text}
                  </span>
                </label>
              ))}
            </div>
          )}

          <div className={wbStyles.drawerChecklistAdd}>
            <Input
              size="small"
              prefix={<PlusOutlined className="mb-tertiary" />}
              placeholder="添加子任务，按 Enter 自动追加到正文清单…"
              value={newSubtask}
              onChange={(e) => setNewSubtask(e.target.value)}
              onPressEnter={handleAddSubtask}
            />
            {newSubtask.trim() && (
              <Button size="small" type="primary" onClick={handleAddSubtask}>
                追加
              </Button>
            )}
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
