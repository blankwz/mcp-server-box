import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { Button, Input, Modal, Popover, Space, Spin, Tag, Tooltip, message } from 'antd';
import {
  ArrowUpOutlined,
  ClockCircleOutlined,
  CloseOutlined,
  CompressOutlined,
  ExpandOutlined,
  FileTextOutlined,
  RobotOutlined,
  SearchOutlined,
  SnippetsOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import type { WorkspaceItem } from '../../api';
import type { BotBlueprintItem } from '../bots/botFactoryTypes';
import type { ProjectTaskSummary } from '../workspaces/ProjectTasksTab';
import {
  ComposerModelSelector,
  ComposerProjectSelector,
} from './ComposerSelectors';
import { ComposerAddMenu, ComposerImagePeekChip } from './lody/ComposerAddMenu';
import { ComposerBotSelector } from './lody/ComposerBotSelector';
import {
  formatExpandedLocalAttachments,
  hasFileTransfer,
  readDroppedTransfer,
  readLocalFileAsDraft,
  selectPastedClipboardFiles,
  type LocalAttachmentDraft,
} from './lody/fileDrop';
import {
  createPastedTextDraft,
  formatExpandedPastedDrafts,
  isPastedTextTooLarge,
  shouldCapturePastedTextDraft,
  type PastedTextDraft,
} from './lody/pastedTextDraft';
import {
  clearChatDraft,
  loadCtrlEnterToSend,
  loadInputHistory,
  pushInputHistory,
  saveChatDraft,
  saveCtrlEnterToSend,
} from './lody/composerDrafts';
import { SLASH_COMMANDS, fmtTokens, type MagpieModelItem, type SlashCommandItem } from './chatTypes';
import styles from './chatWorkspace.module.css';

export interface PendingPromptItem {
  id: string;
  text: string;
}

export interface ChatComposerProps {
  value: string;
  onChange: (val: string) => void;
  sending: boolean;
  disabled?: boolean;
  onSubmit: (text?: string, overrideMode?: 'ask' | 'agent') => void;
  onCancel: () => void;
  onNewChat: () => void;
  mentionFiles: string[];
  mentionTasks: string[];
  onToggleFile: (path: string) => void;
  onToggleTask: (taskId: string) => void;
  onClearMentions: () => void;
  wsFiles: { path: string; size: number }[];
  wsTasks: ProjectTaskSummary[];
  loadingFiles: boolean;
  fileSearchQuery: string;
  onFileSearchChange: (q: string) => void;
  onInlineAtQueryChange: (q: string | null) => void;
  workspaces: WorkspaceItem[];
  workspace: string;
  onChangeWorkspace: (nextWorkspace: string) => void;
  models: MagpieModelItem[];
  selectedModel: string;
  onChangeModel: (nextModel: string) => void;
  compareMode: boolean;
  compareModels: string[];
  onChangeCompareModels: (nextModels: string[]) => void;
  magpieEnabled: boolean;
  refreshingModels: boolean;
  onRefreshModels: () => void;
  onManageWorkspaces: () => void;
  onOpenMagpieSettings: () => void;
  bots: BotBlueprintItem[];
  selectedBotId: string;
  onChangeBot: (nextBotId: string) => void;
  loadingBots: boolean;
  onRefreshBots: () => void;
  onManageBots: () => void;
  onRunBotPrompt: (bot: BotBlueprintItem) => void;
  pendingQueue: PendingPromptItem[];
  onEnqueuePrompt: (text: string) => void;
  onRemovePending: (id: string) => void;
  onClearPending: () => void;
  activeChatId: string;
  sessionTotalTokens?: number;
  // Capability-driven slots for Chat Hub multi-transport composition (keeps ChatComposer lean)
  topSlot?: ReactNode;
  toolbarSlot?: ReactNode;
  hideWorkspaceControls?: boolean;
  hideModelSelector?: boolean;
  hideMentions?: boolean;
  hidePendingQueue?: boolean;
  placeholderOverride?: string;
  onExternalAttachFiles?: (files: File[]) => void;
}

type InlineMentionCandidate =
  | { kind: 'bot'; value: string; label: string; sub?: string }
  | { kind: 'file'; value: string; label: string; sub?: string }
  | { kind: 'task'; value: string; label: string; sub?: string };

export function ChatComposer({
  value,
  onChange,
  sending,
  disabled = false,
  onSubmit,
  onCancel,
  onNewChat,
  mentionFiles,
  mentionTasks,
  onToggleFile,
  onToggleTask,
  onClearMentions,
  wsFiles,
  wsTasks,
  loadingFiles,
  fileSearchQuery,
  onFileSearchChange,
  onInlineAtQueryChange,
  workspaces,
  workspace,
  onChangeWorkspace,
  models,
  selectedModel,
  onChangeModel,
  compareMode,
  compareModels,
  onChangeCompareModels,
  magpieEnabled,
  refreshingModels,
  onRefreshModels,
  onManageWorkspaces,
  onOpenMagpieSettings,
  bots,
  selectedBotId,
  onChangeBot,
  loadingBots,
  onRefreshBots,
  onManageBots,
  onRunBotPrompt,
  pendingQueue,
  onEnqueuePrompt,
  onRemovePending,
  onClearPending,
  activeChatId,
  sessionTotalTokens = 0,
  topSlot,
  toolbarSlot,
  hideWorkspaceControls = false,
  hideModelSelector = false,
  hideMentions = false,
  hidePendingQueue = false,
  placeholderOverride,
  onExternalAttachFiles,
}: ChatComposerProps) {
  const activeWorkspaceObj = useMemo(
    () => workspaces.find((w) => w.name === workspace) || null,
    [workspaces, workspace]
  );
  const activeBot = useMemo(
    () => bots.find((b) => b.id === selectedBotId) || null,
    [bots, selectedBotId]
  );

  const [inlineAtRange, setInlineAtRange] = useState<{
    start: number;
    end: number;
    query: string;
  } | null>(null);
  const [inlineIndex, setInlineIndex] = useState(0);
  const [slashOpen, setSlashOpen] = useState(false);
  const [mentionPopoverOpen, setMentionPopoverOpen] = useState(false);

  // Lody-ported folded long pasted text drafts & local drag/drop attachments
  const [pastedDrafts, setPastedDrafts] = useState<PastedTextDraft[]>([]);
  const [editingPasted, setEditingPasted] = useState<PastedTextDraft | null>(null);
  const [editingPastedText, setEditingPastedText] = useState('');
  const [localAttachments, setLocalAttachments] = useState<LocalAttachmentDraft[]>([]);
  const localAttachmentsRef = useRef<LocalAttachmentDraft[]>([]);
  localAttachmentsRef.current = localAttachments;
  const [isDraggingFiles, setIsDraggingFiles] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const [ctrlEnterToSend, setCtrlEnterToSend] = useState<boolean>(() => loadCtrlEnterToSend());
  const [promptHistory, setPromptHistory] = useState<string[]>([]);
  const [historyIndex, setHistoryIndex] = useState<number>(-1);
  const [tempDraftBeforeHistory, setTempDraftBeforeHistory] = useState<string>('');
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);

  // Scoped prompt history (LobeChat user/agent isolation + Roo-Code Up/Down recall)
  useEffect(() => {
    setPromptHistory(loadInputHistory({ workspace, botId: selectedBotId }));
    setHistoryIndex(-1);
    setTempDraftBeforeHistory('');
  }, [workspace, selectedBotId]);

  // Persist unsent draft per chatId (LobeChat draftStorage)
  useEffect(() => {
    const timer = window.setTimeout(() => {
      saveChatDraft(activeChatId, value);
    }, 180);
    return () => window.clearTimeout(timer);
  }, [activeChatId, value]);

  // Auto-resize Lody-style borderless textarea
  useEffect(() => {
    const el = textareaRef.current;
    if (!el) return;
    const maxH = expanded ? 420 : 200;
    el.style.height = 'auto';
    el.style.height = `${Math.min(el.scrollHeight, maxH)}px`;
  }, [value, expanded]);

  // Revoke remaining object URLs only on unmount (never on state updates)
  useEffect(() => {
    return () => {
      for (const att of localAttachmentsRef.current) {
        if (att.previewUrl) URL.revokeObjectURL(att.previewUrl);
      }
    };
  }, []);

  const slashQuery = useMemo(() => {
    const trimmed = value.trimStart();
    if (!trimmed.startsWith('/')) return null;
    const spaceIdx = trimmed.indexOf(' ');
    if (spaceIdx !== -1) return null;
    return trimmed.toLowerCase();
  }, [value]);

  const slashCandidates = useMemo(() => {
    if (!slashOpen && slashQuery === null) return [];
    const q = slashQuery || '/';
    return SLASH_COMMANDS.filter(
      (c) =>
        c.command.toLowerCase().includes(q) ||
        c.label.toLowerCase().includes(q) ||
        c.description.toLowerCase().includes(q)
    );
  }, [slashOpen, slashQuery]);

  const inlineCandidates = useMemo<InlineMentionCandidate[]>(() => {
    if (!inlineAtRange) return [];
    const q = inlineAtRange.query.trim().toLowerCase();
    const botHits: InlineMentionCandidate[] = bots
      .filter(
        (b) =>
          !q ||
          b.name.toLowerCase().includes(q) ||
          b.id.toLowerCase().includes(q) ||
          b.role.toLowerCase().includes(q)
      )
      .slice(0, 6)
      .map((b) => ({
        kind: 'bot',
        value: b.id,
        label: `@${b.name}`,
        sub: `${b.role} · ${b.autonomy_level || 'L1'}`,
      }));
    const taskHits: InlineMentionCandidate[] = wsTasks
      .filter((t) => !q || t.id.toLowerCase().includes(q) || t.title.toLowerCase().includes(q))
      .slice(0, 6)
      .map((t) => ({
        kind: 'task',
        value: t.id,
        label: `@${t.id}`,
        sub: t.title,
      }));
    const fileHits: InlineMentionCandidate[] = wsFiles.slice(0, 12).map((f) => ({
      kind: 'file',
      value: f.path,
      label: f.path,
      sub: f.size > 0 ? `${(f.size / 1024).toFixed(1)} KB` : undefined,
    }));
    return [...botHits, ...fileHits, ...taskHits];
  }, [inlineAtRange, bots, wsFiles, wsTasks]);

  useEffect(() => {
    setInlineIndex(0);
  }, [inlineAtRange?.query, slashQuery, inlineCandidates.length, slashCandidates.length]);

  useEffect(() => {
    onInlineAtQueryChange(inlineAtRange ? inlineAtRange.query : null);
  }, [inlineAtRange, onInlineAtQueryChange]);

  const detectTriggers = (nextVal: string) => {
    if (!hideMentions) {
      const m = nextVal.match(/(?:^|\s)(@([^\s@]*))$/);
      if (m) {
        const tokenLen = m[1].length;
        setInlineAtRange({
          start: nextVal.length - tokenLen,
          end: nextVal.length,
          query: m[2] || '',
        });
        setSlashOpen(false);
      } else {
        setInlineAtRange(null);
      }
    } else {
      setInlineAtRange(null);
    }
    if (nextVal.startsWith('/') && !nextVal.includes(' ')) {
      setSlashOpen(true);
    } else if (!nextVal.startsWith('/')) {
      setSlashOpen(false);
    }
  };

  const applyMentionCandidate = (item: InlineMentionCandidate) => {
    if (item.kind === 'bot') {
      onChangeBot(item.value);
    } else if (item.kind === 'file') {
      if (!mentionFiles.includes(item.value)) onToggleFile(item.value);
    } else if (!mentionTasks.includes(item.value)) {
      onToggleTask(item.value);
    }
    if (inlineAtRange) {
      const before = value.slice(0, inlineAtRange.start);
      const after = value.slice(inlineAtRange.end);
      onChange(`${before}${after}`);
      setInlineAtRange(null);
    }
  };

  const applySlashCommand = (cmd: SlashCommandItem) => {
    setSlashOpen(false);
    if (cmd.action === 'new') {
      onChange('');
      onNewChat();
      return;
    }
    onChange(cmd.template);
  };

  const ingestLocalFiles = async (files: File[]) => {
    if (files.length === 0) return;
    if (onExternalAttachFiles) {
      onExternalAttachFiles(files);
      return;
    }
    const nextDrafts: LocalAttachmentDraft[] = [];
    for (const file of files.slice(0, 8)) {
      try {
        const draft = await readLocalFileAsDraft(file);
        nextDrafts.push(draft);
      } catch (err: any) {
        message.warning(err?.message || `无法读取文件：${file.name}`);
      }
    }
    if (nextDrafts.length > 0) {
      setLocalAttachments((prev) => {
        const merged = [...prev, ...nextDrafts];
        const kept = merged.slice(0, 12);
        const dropped = merged.slice(12);
        for (const d of dropped) {
          if (d.previewUrl) URL.revokeObjectURL(d.previewUrl);
        }
        return kept;
      });
    }
  };

  const handlePaste = (e: React.ClipboardEvent<HTMLElement>) => {
    const cd = e.clipboardData;
    if (!cd) return;
    const text = cd.getData('text/plain') || '';
    const rawFiles = Array.from(cd.files || []);

    if (rawFiles.length > 0) {
      const { files } = selectPastedClipboardFiles({ text, files: rawFiles });
      if (files.length > 0) {
        e.preventDefault();
        void ingestLocalFiles(files);
        return;
      }
    }

    if (text && shouldCapturePastedTextDraft(text)) {
      e.preventDefault();
      if (isPastedTextTooLarge(text)) {
        const f = new File([text], `pasted-${Date.now()}.txt`, { type: 'text/plain' });
        void ingestLocalFiles([f]);
        message.info('超长粘贴内容（>50K 字）已自动转为文本附件');
      } else {
        setPastedDrafts((prev) => [...prev, createPastedTextDraft(text, prev.length + 1)]);
        message.info('长文本已自动折叠为上下文胶囊，点击可预览或编辑');
      }
    }
  };

  const handleDragOver = (e: React.DragEvent<HTMLDivElement>) => {
    if (!hasFileTransfer(e.dataTransfer)) return;
    e.preventDefault();
    if (!isDraggingFiles) setIsDraggingFiles(true);
  };

  const handleDragLeave = (e: React.DragEvent<HTMLDivElement>) => {
    if (e.currentTarget.contains(e.relatedTarget as Node | null)) return;
    setIsDraggingFiles(false);
  };

  const handleDrop = (e: React.DragEvent<HTMLDivElement>) => {
    setIsDraggingFiles(false);
    if (!hasFileTransfer(e.dataTransfer)) return;
    e.preventDefault();
    const { files, directories } = readDroppedTransfer(e.dataTransfer);
    if (directories.length > 0) {
      message.info('文件夹不支持直接拖入附件，请通过上方项目切换绑定为工作区');
    }
    if (files.length > 0) {
      void ingestLocalFiles(files);
    }
  };

  const buildFinalMessage = (rawMsg: string): string => {
    const parts: string[] = [];
    const trimmed = rawMsg.trim();
    if (trimmed) parts.push(trimmed);
    const expandedPasted = formatExpandedPastedDrafts(pastedDrafts);
    if (expandedPasted) parts.push(expandedPasted);
    const expandedFiles = formatExpandedLocalAttachments(localAttachments);
    if (expandedFiles) parts.push(expandedFiles);
    return parts.join('\n\n');
  };

  const removeLocalAttachment = (id: string) => {
    setLocalAttachments((prev) => {
      const target = prev.find((item) => item.id === id);
      if (target?.previewUrl) URL.revokeObjectURL(target.previewUrl);
      return prev.filter((item) => item.id !== id);
    });
  };

  const clearComposerAttachments = () => {
    setPastedDrafts([]);
    setLocalAttachments((prev) => {
      for (const att of prev) {
        if (att.previewUrl) URL.revokeObjectURL(att.previewUrl);
      }
      return [];
    });
  };

  const handleDispatchOrQueue = (rawMsg: string) => {
    const combined = buildFinalMessage(rawMsg);
    if (!combined) return;
    setInlineAtRange(null);
    setSlashOpen(false);

    if (rawMsg.trim()) {
      setPromptHistory(pushInputHistory({ workspace, botId: selectedBotId }, rawMsg));
    }
    setHistoryIndex(-1);
    setTempDraftBeforeHistory('');
    clearChatDraft(activeChatId);

    if (sending) {
      onEnqueuePrompt(combined);
      onChange('');
      clearComposerAttachments();
      return;
    }

    onChange('');
    clearComposerAttachments();
    onSubmit(combined);
  };

  const totalContextChips =
    mentionFiles.length +
    mentionTasks.length +
    pastedDrafts.length +
    localAttachments.length;
  const hasContextChips = totalContextChips > 0;
  const showSlashPopup = (slashOpen || slashQuery !== null) && slashCandidates.length > 0;
  const showAtPopup = Boolean(inlineAtRange);

  const mentionPopover = (
    <div className={`mb-stack-8 ${styles.mentionPopoverWrap}`}>
      <span className="mb-text-xs mb-fw-600">
        @提及项目文件、任务或 Bot（输入框直接键入 @ 即可触发补全）
      </span>
      <Input
        size="small"
        allowClear
        prefix={<SearchOutlined className="mb-tertiary" />}
        placeholder="搜索项目文件（支持路径/文件名模糊匹配）..."
        value={fileSearchQuery}
        onChange={(e) => onFileSearchChange(e.target.value)}
        onPressEnter={() => {
          const v = fileSearchQuery.trim();
          if (wsFiles.length > 0) {
            const first = wsFiles[0].path;
            if (!mentionFiles.includes(first)) onToggleFile(first);
            onFileSearchChange('');
          } else if (v && !mentionFiles.includes(v)) {
            onToggleFile(v);
            onFileSearchChange('');
          }
        }}
      />
      <div>
        <div className="mb-row-between">
          <span className="mb-text-xs mb-muted">项目文件树（点击勾选加入上下文）：</span>
          {loadingFiles && <Spin size="small" />}
        </div>
        <div className={styles.filePickList}>
          {wsFiles.length === 0 ? (
            <div className={`mb-text-xs mb-muted ${styles.centerPad}`}>
              {loadingFiles ? '搜索中...' : '未匹配到文件'}
            </div>
          ) : (
            wsFiles.map((f) => {
              const selected = mentionFiles.includes(f.path);
              return (
                <div
                  key={f.path}
                  onClick={() => onToggleFile(f.path)}
                  className={
                    selected ? `${styles.popupItem} ${styles.popupItemActive}` : styles.popupItem
                  }
                >
                  <div className={`mb-row ${styles.flex1}`}>
                    <FileTextOutlined className={selected ? 'mb-accent' : 'mb-muted'} />
                    <span className="mb-mono mb-text-xs mb-text mb-truncate">{f.path}</span>
                  </div>
                  {selected ? (
                    <Tag color="geekblue" className={styles.compactTag}>
                      已选
                    </Tag>
                  ) : (
                    <span className="mb-text-xs mb-tertiary">
                      {f.size > 0 ? `${(f.size / 1024).toFixed(1)}K` : ''}
                    </span>
                  )}
                </div>
              );
            })
          )}
        </div>
      </div>
      {wsTasks.length > 0 && (
        <div>
          <span className="mb-text-xs mb-muted">挂载项目任务：</span>
          <div className={styles.taskTagWrap}>
            {wsTasks.slice(0, 16).map((t) => {
              const active = mentionTasks.includes(t.id);
              return (
                <Tag
                  key={t.id}
                  color={active ? 'blue' : undefined}
                  className={styles.pointerTag}
                  onClick={() => onToggleTask(t.id)}
                >
                  @{t.id} {t.title.slice(0, 14)}
                </Tag>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );

  const canSend =
    !disabled &&
    (value.trim().length > 0 || pastedDrafts.length > 0 || localAttachments.length > 0);

  return (
    <div
      className={styles.composerDock}
      onDragOver={handleDragOver}
      onDragLeave={handleDragLeave}
      onDrop={handleDrop}
    >
      <input
        ref={fileInputRef}
        type="file"
        multiple
        className={styles.hiddenFileInput}
        onChange={(e) => {
          const picked = Array.from(e.target.files || []);
          e.target.value = '';
          void ingestLocalFiles(picked);
        }}
      />

      <div
        className={[
          styles.composerInner,
          isDraggingFiles ? styles.dropZoneActive : '',
        ]
          .filter(Boolean)
          .join(' ')}
      >
        {/* Lody-style pending message queue shown while a turn is streaming */}
        {pendingQueue.length > 0 && (
          <div className={styles.pendingQueueBar}>
            <div className={styles.pendingQueueHead}>
              <Space size={6}>
                <ClockCircleOutlined />
                <span>待发消息队列（{pendingQueue.length} 条，当前回复结束后自动依次发送）</span>
              </Space>
              <button
                type="button"
                className={styles.selectorClearLink}
                onClick={onClearPending}
              >
                清空队列
              </button>
            </div>
            {pendingQueue.map((item, idx) => (
              <div key={item.id} className={styles.pendingQueueItem}>
                <span className="mb-text-xs mb-tertiary">#{idx + 1}</span>
                <span className={styles.pendingQueueText}>{item.text}</span>
                <Button
                  size="small"
                  type="text"
                  icon={<CloseOutlined />}
                  onClick={() => onRemovePending(item.id)}
                />
              </div>
            ))}
          </div>
        )}

        {showSlashPopup && (
          <div className={styles.popupDropdown}>
            <div className={styles.popupHead}>
              <span>/ 快捷指令（↑↓ 切换，Enter / Tab 填入，Esc 关闭）</span>
              <Button size="small" type="text" onClick={() => setSlashOpen(false)}>
                关闭
              </Button>
            </div>
            {slashCandidates.map((cmd, idx) => (
              <div
                key={cmd.command}
                onMouseEnter={() => setInlineIndex(idx)}
                onMouseDown={(e) => {
                  e.preventDefault();
                  applySlashCommand(cmd);
                }}
                className={
                  idx === inlineIndex
                    ? `${styles.popupItem} ${styles.popupItemActive}`
                    : styles.popupItem
                }
              >
                <Space size={8}>
                  <Tag color="geekblue" className={styles.compactTag}>
                    {cmd.command}
                  </Tag>
                  <span className="mb-text-xs mb-fw-600 mb-text">{cmd.label}</span>
                </Space>
                <span className={`mb-text-xs mb-muted mb-truncate ${styles.maxW180}`}>
                  {cmd.description}
                </span>
              </div>
            ))}
          </div>
        )}

        {showAtPopup && !showSlashPopup && (
          <div className={styles.popupDropdown}>
            <div className={styles.popupHead}>
              <span>@提及 Bot / 文件 / 任务（↑↓ 切换，Enter / Tab 选中，Esc 关闭）</span>
              {loadingFiles && <Spin size="small" />}
            </div>
            {inlineCandidates.length === 0 ? (
              <div className="mb-text-xs mb-muted">
                {loadingFiles
                  ? '正在检索项目文件...'
                  : `未找到匹配「${inlineAtRange?.query || ''}」的 Bot、文件或任务`}
              </div>
            ) : (
              inlineCandidates.map((item, idx) => (
                <div
                  key={`${item.kind}:${item.value}`}
                  onMouseEnter={() => setInlineIndex(idx)}
                  onMouseDown={(e) => {
                    e.preventDefault();
                    applyMentionCandidate(item);
                  }}
                  className={
                    idx === inlineIndex
                      ? `${styles.popupItem} ${styles.popupItemActive}`
                      : styles.popupItem
                  }
                >
                  <div className={`mb-row ${styles.flex1}`}>
                    <Tag
                      color={
                        item.kind === 'bot'
                          ? 'green'
                          : item.kind === 'file'
                            ? 'geekblue'
                            : 'purple'
                      }
                      icon={item.kind === 'bot' ? <RobotOutlined /> : undefined}
                      className={styles.compactTag}
                    >
                      {item.kind === 'bot' ? 'Bot' : item.kind === 'file' ? '文件' : '任务'}
                    </Tag>
                    <span className="mb-mono mb-text-xs mb-text mb-truncate">{item.label}</span>
                  </div>
                  {item.sub && (
                    <span className={`mb-text-xs mb-tertiary mb-truncate ${styles.maxW180}`}>
                      {item.sub}
                    </span>
                  )}
                </div>
              ))
            )}
          </div>
        )}

        {/* Lody-style top context pill row: Project Switcher + Bot (@Role) Switcher */}
        {topSlot}
        {!hideWorkspaceControls && (
          <div className={styles.composerTopRow}>
            <div className={styles.composerTopLeft}>
              <ComposerProjectSelector
                workspaces={workspaces}
                value={workspace}
                onChange={onChangeWorkspace}
                onManageWorkspaces={onManageWorkspaces}
              />
              <ComposerBotSelector
                bots={bots}
                value={selectedBotId}
                onChange={onChangeBot}
                onRunBotPrompt={onRunBotPrompt}
                loading={loadingBots}
                onRefresh={onRefreshBots}
                onManageBots={onManageBots}
              />
              {activeWorkspaceObj?.path && (
                <span
                  className={`mb-mono ${styles.composerTopPathHint}`}
                  title={activeWorkspaceObj.path}
                >
                  {activeWorkspaceObj.path}
                </span>
              )}
            </div>
            {sessionTotalTokens > 0 ? (
              <Tooltip
                title={`当前会话累计上下文消耗：${fmtTokens(sessionTotalTokens)} tokens（按 128K 参考窗口估算）`}
              >
                <div className={styles.contextMeterWrap}>
                  <span className="mb-mono">{fmtTokens(sessionTotalTokens)}</span>
                  <progress
                    max={100}
                    value={Math.min(100, Math.round((sessionTotalTokens / 128_000) * 100))}
                    className={[
                      styles.contextMeterProgress,
                      sessionTotalTokens > 100_000
                        ? styles.contextMeterProgressDanger
                        : sessionTotalTokens > 70_000
                          ? styles.contextMeterProgressWarn
                          : '',
                    ]
                      .filter(Boolean)
                      .join(' ')}
                  />
                </div>
              </Tooltip>
            ) : hasContextChips ? (
              <span className="mb-text-xs mb-muted">
                已挂载 {totalContextChips} 项上下文
              </span>
            ) : null}
          </div>
        )}

        {/* Lody-faithful floating elevated composer card */}
        <div
          className={[
            styles.lodyComposerCard,
            disabled ? styles.lodyComposerCardDisabled : '',
          ]
            .filter(Boolean)
            .join(' ')}
        >
          <Tooltip title={expanded ? '收起编辑区 (Esc)' : '展开大编辑区'}>
            <button
              type="button"
              aria-label={expanded ? '收起编辑区' : '展开大编辑区'}
              className={[
                styles.lodyExpandBtn,
                expanded ? styles.lodyExpandBtnActive : '',
              ]
                .filter(Boolean)
                .join(' ')}
              onClick={() => {
                setExpanded((v) => !v);
                textareaRef.current?.focus();
              }}
            >
              {expanded ? <CompressOutlined /> : <ExpandOutlined />}
            </button>
          </Tooltip>
          {hasContextChips && (
            <div className={styles.lodyChipStrip}>
              {mentionFiles.map((f) => (
                <Tag
                  key={f}
                  closable
                  color="geekblue"
                  icon={<FileTextOutlined />}
                  className={styles.compactTag}
                  onClose={() => onToggleFile(f)}
                >
                  @{f}
                </Tag>
              ))}
              {mentionTasks.map((t) => (
                <Tag
                  key={t}
                  closable
                  color="purple"
                  className={styles.compactTag}
                  onClose={() => onToggleTask(t)}
                >
                  @{t}
                </Tag>
              ))}
              {pastedDrafts.map((draft) => (
                <Tag
                  key={draft.id}
                  closable
                  color="gold"
                  icon={<SnippetsOutlined />}
                  className={styles.pointerTag}
                  onClick={() => {
                    setEditingPasted(draft);
                    setEditingPastedText(draft.text);
                  }}
                  onClose={(e) => {
                    e.stopPropagation();
                    setPastedDrafts((prev) => prev.filter((d) => d.id !== draft.id));
                  }}
                >
                  {draft.displayText}
                </Tag>
              ))}
              {localAttachments.map((att) => (
                <ComposerImagePeekChip
                  key={att.id}
                  attachment={att}
                  onRemove={removeLocalAttachment}
                />
              ))}
              {totalContextChips > 1 && (
                <button
                  type="button"
                  className={styles.lodyClearChipsBtn}
                  onClick={() => {
                    onClearMentions();
                    clearComposerAttachments();
                  }}
                >
                  全部清空
                </button>
              )}
            </div>
          )}

          <textarea
            ref={textareaRef}
            rows={expanded ? 8 : 2}
            value={value}
            disabled={disabled}
            onPaste={handlePaste}
            placeholder={
              placeholderOverride
                ? placeholderOverride
                : disabled
                  ? 'Magpie 网关未启用，请先点击上方「一键启用」或前往网关设置开启'
                  : sending
                    ? 'AI 正在回复，你仍可继续输入并加入待发队列...'
                    : activeBot
                      ? `给 Bot「${activeBot.name}」发消息...（↑ 回溯历史，@ 提及，/ 指令）`
                      : '输入消息...（↑ 回溯历史，@ 提及 Bot / 文件 / 任务，/ 快捷指令）'
            }
            className={[
              styles.lodyTextarea,
              expanded ? styles.lodyTextareaExpanded : '',
            ]
              .filter(Boolean)
              .join(' ')}
            onChange={(e) => {
              const nextVal = e.target.value;
              if (historyIndex !== -1) {
                setHistoryIndex(-1);
                setTempDraftBeforeHistory('');
              }
              onChange(nextVal);
              detectTriggers(nextVal);
            }}
            onKeyDown={(e) => {
              const isComposing = e.nativeEvent.isComposing || e.keyCode === 229;
              if (isComposing) return;

              if (showSlashPopup) {
                if (e.key === 'ArrowDown') {
                  e.preventDefault();
                  setInlineIndex((i) => (i + 1) % slashCandidates.length);
                  return;
                }
                if (e.key === 'ArrowUp') {
                  e.preventDefault();
                  setInlineIndex((i) => (i - 1 + slashCandidates.length) % slashCandidates.length);
                  return;
                }
                if (e.key === 'Enter' || e.key === 'Tab') {
                  e.preventDefault();
                  applySlashCommand(slashCandidates[inlineIndex] || slashCandidates[0]);
                  return;
                }
                if (e.key === 'Escape') {
                  e.preventDefault();
                  setSlashOpen(false);
                  return;
                }
              }
              if (showAtPopup && inlineCandidates.length > 0) {
                if (e.key === 'ArrowDown') {
                  e.preventDefault();
                  setInlineIndex((i) => (i + 1) % inlineCandidates.length);
                  return;
                }
                if (e.key === 'ArrowUp') {
                  e.preventDefault();
                  setInlineIndex((i) => (i - 1 + inlineCandidates.length) % inlineCandidates.length);
                  return;
                }
                if (e.key === 'Enter' || e.key === 'Tab') {
                  e.preventDefault();
                  applyMentionCandidate(inlineCandidates[inlineIndex] || inlineCandidates[0]);
                  return;
                }
                if (e.key === 'Escape') {
                  e.preventDefault();
                  setInlineAtRange(null);
                  return;
                }
              }

              // Open WebUI staged Escape hierarchy: close popups -> collapse expanded editor
              if (e.key === 'Escape') {
                if (expanded) {
                  e.preventDefault();
                  setExpanded(false);
                  return;
                }
              }

              // Roo-Code + LobeChat Up/Down prompt history navigation (only on first/last line)
              const el = e.currentTarget;
              if (
                e.key === 'ArrowUp' &&
                !e.shiftKey &&
                !e.ctrlKey &&
                !e.metaKey &&
                promptHistory.length > 0 &&
                el.selectionStart === el.selectionEnd &&
                !value.slice(0, el.selectionStart).includes('\n')
              ) {
                e.preventDefault();
                if (historyIndex === -1) {
                  setTempDraftBeforeHistory(value);
                  setHistoryIndex(0);
                  onChange(promptHistory[0]);
                } else if (historyIndex + 1 < promptHistory.length) {
                  const nextIdx = historyIndex + 1;
                  setHistoryIndex(nextIdx);
                  onChange(promptHistory[nextIdx]);
                }
                return;
              }
              if (
                e.key === 'ArrowDown' &&
                historyIndex !== -1 &&
                !e.shiftKey &&
                !e.ctrlKey &&
                !e.metaKey &&
                el.selectionStart === el.selectionEnd &&
                !value.slice(el.selectionEnd).includes('\n')
              ) {
                e.preventDefault();
                if (historyIndex > 0) {
                  const nextIdx = historyIndex - 1;
                  setHistoryIndex(nextIdx);
                  onChange(promptHistory[nextIdx]);
                } else {
                  setHistoryIndex(-1);
                  onChange(tempDraftBeforeHistory);
                  setTempDraftBeforeHistory('');
                }
                return;
              }

              const shouldSend = ctrlEnterToSend
                ? e.key === 'Enter' && (e.ctrlKey || e.metaKey)
                : e.key === 'Enter' && !e.shiftKey;

              if (shouldSend) {
                e.preventDefault();
                if (canSend) {
                  handleDispatchOrQueue(value);
                }
              }
            }}
          />

          <div className={styles.composerFooterBar}>
            <div className={styles.composerFooterLeft}>
              {!hideMentions && (
                <>
                  <ComposerAddMenu
                    disabled={disabled}
                    hasWorkspace={Boolean(workspace)}
                    activeBot={activeBot}
                    onPickLocalFiles={() => fileInputRef.current?.click()}
                    onOpenMentions={() => setMentionPopoverOpen(true)}
                    onToggleSlash={() => setSlashOpen((v) => !v)}
                    onRunBotPrompt={onRunBotPrompt}
                  />
                  <Popover
                    open={mentionPopoverOpen}
                    onOpenChange={setMentionPopoverOpen}
                    content={mentionPopover}
                    trigger="click"
                    placement="topLeft"
                  >
                    <Tooltip
                      title={
                        workspace
                          ? '@提及项目文件、任务或 Bot'
                          : '请先在上方绑定项目以挂载文件或任务'
                      }
                    >
                      <button
                        type="button"
                        disabled={disabled || !workspace}
                        className={styles.lodyGhostIconBtn}
                      >
                        <FileTextOutlined />
                        <span>@</span>
                      </button>
                    </Tooltip>
                  </Popover>
                </>
              )}
              <Tooltip title="快捷指令模板（/review, /fix, /refactor...）">
                <button
                  type="button"
                  disabled={disabled}
                  className={styles.lodyGhostIconBtn}
                  onClick={() => setSlashOpen((v) => !v)}
                >
                  <ThunderboltOutlined />
                  <span>/</span>
                </button>
              </Tooltip>
              {toolbarSlot}
              {!hideModelSelector && (
                <>
                  <span className={styles.footerDivider} aria-hidden="true" />
                  <ComposerModelSelector
                    models={models}
                    value={selectedModel}
                    onChange={onChangeModel}
                    compareMode={compareMode}
                    compareModels={compareModels}
                    onChangeCompareModels={onChangeCompareModels}
                    magpieEnabled={magpieEnabled}
                    refreshing={refreshingModels}
                    onRefresh={onRefreshModels}
                    onOpenSettings={onOpenMagpieSettings}
                  />
                </>
              )}
            </div>

            <div className={styles.composerFooterRight}>
              {value.length > 0 && (
                <span className="mb-mono mb-text-xs mb-tertiary">{value.length} 字</span>
              )}
              <Tooltip
                title={
                  ctrlEnterToSend
                    ? '当前：Ctrl+Enter 发送，Enter 换行（点击切换为 Enter 发送）'
                    : '当前：Enter 发送，Shift+Enter 换行（点击切换为 Ctrl+Enter 发送）'
                }
              >
                <button
                  type="button"
                  className={styles.sendKeyToggle}
                  onClick={() => {
                    const next = !ctrlEnterToSend;
                    setCtrlEnterToSend(next);
                    saveCtrlEnterToSend(next);
                  }}
                >
                  {ctrlEnterToSend ? 'Ctrl+Enter' : 'Enter'}
                </button>
              </Tooltip>
              {!hidePendingQueue && sending && canSend && (
                <button
                  type="button"
                  className={styles.lodyQueueBtn}
                  onClick={() => handleDispatchOrQueue(value)}
                >
                  <ClockCircleOutlined />
                  <span>加入队列</span>
                </button>
              )}
              {sending ? (
                <Tooltip title="停止生成">
                  <button
                    type="button"
                    aria-label="停止生成"
                    className={styles.lodySendBtn}
                    onClick={onCancel}
                  >
                    <span className={styles.lodyStopSquare} />
                  </button>
                </Tooltip>
              ) : (
                <Tooltip
                  title={
                    ctrlEnterToSend
                      ? '发送（Ctrl+Enter，Enter 换行）'
                      : '发送（Enter，Shift+Enter 换行）'
                  }
                >
                  <button
                    type="button"
                    aria-label="发送消息"
                    disabled={!canSend}
                    className={styles.lodySendBtn}
                    onClick={() => handleDispatchOrQueue(value)}
                  >
                    <ArrowUpOutlined />
                  </button>
                </Tooltip>
              )}
            </div>
          </div>
        </div>
      </div>

      <Modal
        title={editingPasted?.displayText || '编辑折叠文本'}
        open={Boolean(editingPasted)}
        onCancel={() => setEditingPasted(null)}
        onOk={() => {
          if (!editingPasted) return;
          const next = editingPastedText.trim();
          if (!next) {
            setPastedDrafts((prev) => prev.filter((d) => d.id !== editingPasted.id));
          } else {
            setPastedDrafts((prev) =>
              prev.map((d, idx) =>
                d.id === editingPasted.id
                  ? { ...createPastedTextDraft(next, idx + 1, d.kind), id: d.id }
                  : d
              )
            );
          }
          setEditingPasted(null);
        }}
        okText="保存内容"
        cancelText="取消"
        width={680}
      >
        <Input.TextArea
          value={editingPastedText}
          onChange={(e) => setEditingPastedText(e.target.value)}
          rows={14}
          className={styles.pastedModalArea}
        />
      </Modal>
    </div>
  );
}
