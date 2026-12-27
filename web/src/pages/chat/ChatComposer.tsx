import { useEffect, useMemo, useState } from 'react';
import { Sender } from '@ant-design/x';
import { Button, Input, Popover, Space, Spin, Tag, Tooltip } from 'antd';
import {
  FileTextOutlined,
  SearchOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import type { WorkspaceItem } from '../../api';
import type { ProjectTaskSummary } from '../workspaces/ProjectTasksTab';
import {
  ComposerModelSelector,
  ComposerProjectSelector,
} from './ComposerSelectors';
import { SLASH_COMMANDS, type MagpieModelItem, type SlashCommandItem } from './chatTypes';
import styles from './chatWorkspace.module.css';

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
}

type InlineMentionCandidate =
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
}: ChatComposerProps) {
  const activeWorkspaceObj = useMemo(
    () => workspaces.find((w) => w.name === workspace) || null,
    [workspaces, workspace]
  );
  const [inlineAtRange, setInlineAtRange] = useState<{
    start: number;
    end: number;
    query: string;
  } | null>(null);
  const [inlineIndex, setInlineIndex] = useState(0);
  const [slashOpen, setSlashOpen] = useState(false);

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
    const taskHits: InlineMentionCandidate[] = wsTasks
      .filter((t) => !q || t.id.toLowerCase().includes(q) || t.title.toLowerCase().includes(q))
      .slice(0, 6)
      .map((t) => ({
        kind: 'task',
        value: t.id,
        label: `@${t.id}`,
        sub: t.title,
      }));
    const fileHits: InlineMentionCandidate[] = wsFiles.slice(0, 14).map((f) => ({
      kind: 'file',
      value: f.path,
      label: f.path,
      sub: f.size > 0 ? `${(f.size / 1024).toFixed(1)} KB` : undefined,
    }));
    return [...fileHits, ...taskHits];
  }, [inlineAtRange, wsFiles, wsTasks]);

  useEffect(() => {
    setInlineIndex(0);
  }, [inlineAtRange?.query, slashQuery, inlineCandidates.length, slashCandidates.length]);

  useEffect(() => {
    onInlineAtQueryChange(inlineAtRange ? inlineAtRange.query : null);
  }, [inlineAtRange, onInlineAtQueryChange]);

  const detectTriggers = (nextVal: string) => {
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
    if (nextVal.startsWith('/') && !nextVal.includes(' ')) {
      setSlashOpen(true);
    } else if (!nextVal.startsWith('/')) {
      setSlashOpen(false);
    }
  };

  const applyMentionCandidate = (item: InlineMentionCandidate) => {
    if (item.kind === 'file') {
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

  const hasMentions = mentionFiles.length > 0 || mentionTasks.length > 0;
  const showSlashPopup = (slashOpen || slashQuery !== null) && slashCandidates.length > 0;
  const showAtPopup = Boolean(inlineAtRange);

  const mentionPopover = (
    <div className={`mb-stack-8 ${styles.mentionPopoverWrap}`}>
      <span className="mb-text-xs mb-fw-600">
        @提及项目文件或任务（也可在输入框直接键入 @ 触发补全）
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

  const senderHeader = (
    <Sender.Header
      title={`已挂载上下文（${mentionFiles.length + mentionTasks.length}）`}
      open={hasMentions}
      onOpenChange={(open) => {
        if (!open) onClearMentions();
      }}
    >
      <Space size={4} wrap>
        {mentionFiles.map((f) => (
          <Tag
            key={f}
            closable
            color="geekblue"
            icon={<FileTextOutlined />}
            onClose={() => onToggleFile(f)}
          >
            @{f}
          </Tag>
        ))}
        {mentionTasks.map((t) => (
          <Tag key={t} closable color="purple" onClose={() => onToggleTask(t)}>
            @{t}
          </Tag>
        ))}
      </Space>
    </Sender.Header>
  );

  return (
    <div className={styles.composerDock}>
      <div className={styles.composerInner}>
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
              <span>@提及补全（↑↓ 切换，Enter / Tab 选中，Esc 关闭）</span>
              {loadingFiles && <Spin size="small" />}
            </div>
            {inlineCandidates.length === 0 ? (
              <div className="mb-text-xs mb-muted">
                {loadingFiles
                  ? '正在检索项目文件...'
                  : `未找到匹配「${inlineAtRange?.query || ''}」的文件或任务`}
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
                      color={item.kind === 'file' ? 'geekblue' : 'purple'}
                      className={styles.compactTag}
                    >
                      {item.kind === 'file' ? '文件' : '任务'}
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

        {/* Lody-style top context pill row: Project Switcher right above the composer */}
        <div className={styles.composerTopRow}>
          <div className={styles.composerTopLeft}>
            <ComposerProjectSelector
              workspaces={workspaces}
              value={workspace}
              onChange={onChangeWorkspace}
              onManageWorkspaces={onManageWorkspaces}
            />
            {activeWorkspaceObj?.path && (
              <span className={`mb-mono ${styles.composerTopPathHint}`} title={activeWorkspaceObj.path}>
                {activeWorkspaceObj.path}
              </span>
            )}
          </div>
          {hasMentions && (
            <span className="mb-text-xs mb-muted">
              已挂载 {mentionFiles.length + mentionTasks.length} 项上下文
            </span>
          )}
        </div>

        <Sender
          value={value}
          loading={sending}
          disabled={disabled}
          header={senderHeader}
          actions={false}
          placeholder={
            disabled
              ? 'Magpie 网关未启用，请先点击上方「一键启用」或前往「系统设置 → Magpie 网关」开启'
              : '输入消息（键入 @ 挂载文件/任务，键入 / 使用快捷指令；Enter 发送，Shift+Enter 换行）'
          }
          footer={({ components }) => {
            const { SendButton, LoadingButton } = components;
            return (
              <div className={styles.composerFooterBar}>
                <div className={styles.composerFooterLeft}>
                  <Popover content={mentionPopover} trigger="click" placement="topLeft">
                    <Tooltip
                      title={
                        workspace
                          ? '@提及项目文件或任务'
                          : '请先在上方绑定项目以挂载文件或任务'
                      }
                    >
                      <Button
                        type="text"
                        size="small"
                        disabled={!workspace}
                        icon={<FileTextOutlined />}
                      >
                        @
                      </Button>
                    </Tooltip>
                  </Popover>
                  <Tooltip title="快捷指令模板（/review, /fix, /refactor...）">
                    <Button
                      type="text"
                      size="small"
                      icon={<ThunderboltOutlined />}
                      onClick={() => setSlashOpen((v) => !v)}
                    >
                      /
                    </Button>
                  </Tooltip>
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
                </div>
                <div className={styles.composerFooterRight}>
                  {value.length > 0 && (
                    <span className="mb-mono mb-text-xs mb-tertiary">{value.length} 字</span>
                  )}
                  {sending ? <LoadingButton type="default" /> : <SendButton type="primary" />}
                </div>
              </div>
            );
          }}
          onChange={(nextVal) => {
            onChange(nextVal);
            detectTriggers(nextVal);
          }}
          onKeyDown={(e) => {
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
              if (
                (e.key === 'Enter' || e.key === 'Tab') &&
                !e.nativeEvent.isComposing &&
                e.keyCode !== 229
              ) {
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
              if (
                (e.key === 'Enter' || e.key === 'Tab') &&
                !e.nativeEvent.isComposing &&
                e.keyCode !== 229
              ) {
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
          }}
          onSubmit={(msg) => {
            if (showSlashPopup || (showAtPopup && inlineCandidates.length > 0)) return;
            setInlineAtRange(null);
            setSlashOpen(false);
            onSubmit(msg);
          }}
          onCancel={onCancel}
        />

        <div className={styles.composerFooterHint}>
          <span>Enter 发送 · Shift+Enter 换行 · 对话中可随时在输入框切换项目与模型</span>
        </div>
      </div>
    </div>
  );
}
