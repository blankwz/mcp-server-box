import { useEffect, useMemo, useRef, useState } from 'react';
import { Input, Popover, Tag, Tooltip, type InputRef } from 'antd';
import {
  CheckOutlined,
  DownOutlined,
  FolderAddOutlined,
  FolderOpenOutlined,
  MessageOutlined,
  ReloadOutlined,
  RobotOutlined,
  SearchOutlined,
  SettingOutlined,
  SplitCellsOutlined,
  StopOutlined,
} from '@ant-design/icons';
import type { WorkspaceItem } from '../../api';
import type { MagpieModelItem } from './chatTypes';
import { fuzzyMatchBest } from './fuzzyMatch';
import styles from './chatWorkspace.module.css';

export interface ComposerProjectSelectorProps {
  workspaces: WorkspaceItem[];
  value: string;
  onChange: (nextWorkspace: string) => void;
  onManageWorkspaces: () => void;
  disabled?: boolean;
}

/**
 * Lody-inspired raised context pill for switching the active project/workspace
 * directly above the chat composer, with instant fuzzy search, hover path tooltip,
 * pure-chat (unbound) mode, and quick navigation to workspace settings.
 */
export function ComposerProjectSelector({
  workspaces,
  value,
  onChange,
  onManageWorkspaces,
  disabled = false,
}: ComposerProjectSelectorProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const [activeIndex, setActiveIndex] = useState(0);
  const searchRef = useRef<InputRef | null>(null);

  const selectedWs = useMemo(
    () => workspaces.find((w) => w.name === value) || null,
    [workspaces, value]
  );

  const filtered = useMemo(() => {
    const scored: { item: WorkspaceItem; score: number }[] = [];
    for (const w of workspaces) {
      const s = fuzzyMatchBest(query, [
        w.name,
        ...(w.aliases || []),
        w.description,
        w.path,
      ]);
      if (s !== null) {
        scored.push({ item: w, score: s });
      }
    }
    if (query.trim()) {
      scored.sort((a, b) => b.score - a.score);
    }
    return scored.map((s) => s.item);
  }, [workspaces, query]);

  useEffect(() => {
    setActiveIndex(0);
  }, [query, open]);

  useEffect(() => {
    if (open) {
      const timer = window.setTimeout(() => {
        searchRef.current?.focus();
      }, 40);
      return () => window.clearTimeout(timer);
    }
    setQuery('');
  }, [open]);

  const handleSelect = (nextWs: string) => {
    setOpen(false);
    if (nextWs !== value) {
      onChange(nextWs);
    }
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      if (filtered.length > 0) setActiveIndex((i) => (i + 1) % filtered.length);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      if (filtered.length > 0) setActiveIndex((i) => (i - 1 + filtered.length) % filtered.length);
    } else if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
      e.preventDefault();
      const target = filtered[activeIndex] || filtered[0];
      if (target) handleSelect(target.name);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      setOpen(false);
    }
  };

  const popoverContent = (
    <div className={styles.selectorPopover}>
      <div className={styles.selectorSearchWrap}>
        <Input
          ref={searchRef}
          size="small"
          allowClear
          prefix={<SearchOutlined className="mb-tertiary" />}
          placeholder="搜索项目名称、别名或路径..."
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={handleKeyDown}
        />
      </div>

      <div className={styles.selectorList} role="listbox" aria-label="切换项目">
        {filtered.length === 0 ? (
          <div className={styles.selectorEmpty}>
            {workspaces.length === 0 ? '暂无已配置工作区' : `未找到匹配「${query}」的项目`}
          </div>
        ) : (
          filtered.map((w, idx) => {
            const isSelected = w.name === value;
            const isActive = idx === activeIndex;
            const aliasText =
              w.aliases && w.aliases.length > 0 ? w.aliases.join(' / ') : undefined;
            const subtitle = w.description || aliasText;

            return (
              <Tooltip key={w.name} title={w.path} placement="right" mouseEnterDelay={0.45}>
                <button
                  type="button"
                  role="option"
                  aria-selected={isSelected}
                  onMouseEnter={() => setActiveIndex(idx)}
                  onClick={() => handleSelect(w.name)}
                  className={[
                    styles.selectorOption,
                    isActive ? styles.selectorOptionActive : '',
                    isSelected ? styles.selectorOptionSelected : '',
                  ]
                    .filter(Boolean)
                    .join(' ')}
                >
                  <FolderOpenOutlined className={styles.selectorOptionIcon} />
                  <span className={styles.selectorOptionMain}>
                    <span className={styles.selectorOptionTitle}>{w.name}</span>
                    {subtitle && <span className={styles.selectorOptionSub}>{subtitle}</span>}
                  </span>
                  <Tag
                    color={w.permission === 'RW' ? 'geekblue' : 'default'}
                    className={styles.selectorMiniTag}
                  >
                    {w.permission}
                  </Tag>
                  <span className={styles.selectorCheckSlot}>
                    {isSelected && <CheckOutlined className="mb-accent" />}
                  </span>
                </button>
              </Tooltip>
            );
          })
        )}
      </div>

      <div className={styles.selectorDivider} />

      <div className={styles.selectorFooterList}>
        <button
          type="button"
          className={[
            styles.selectorFooterAction,
            value === '' ? styles.selectorOptionSelected : '',
          ]
            .filter(Boolean)
            .join(' ')}
          onClick={() => handleSelect('')}
        >
          <StopOutlined className={styles.selectorOptionIcon} />
          <span className={styles.selectorOptionMain}>不绑定项目（纯聊天）</span>
          <span className={styles.selectorCheckSlot}>
            {value === '' && <CheckOutlined className="mb-accent" />}
          </span>
        </button>
        <button
          type="button"
          className={styles.selectorFooterAction}
          onClick={() => {
            setOpen(false);
            onManageWorkspaces();
          }}
        >
          <FolderAddOutlined className={styles.selectorOptionIcon} />
          <span className={styles.selectorOptionMain}>管理工作区目录...</span>
        </button>
      </div>
    </div>
  );

  const triggerTooltip = selectedWs
    ? `当前项目：${selectedWs.name}（${selectedWs.permission}）\n${selectedWs.path}`
    : '未绑定项目（纯聊天模式），点击切换工作区';

  return (
    <Popover
      open={open}
      onOpenChange={(next) => {
        if (!disabled) setOpen(next);
      }}
      content={popoverContent}
      trigger="click"
      placement="topLeft"
      arrow={false}
      overlayClassName={styles.selectorPopoverOverlay}
    >
      <Tooltip title={open ? undefined : triggerTooltip} placement="topLeft">
        <button
          type="button"
          disabled={disabled}
          aria-expanded={open}
          aria-label="切换项目"
          className={[
            styles.contextPillTrigger,
            open ? styles.contextPillTriggerOpen : '',
            !selectedWs ? styles.contextPillTriggerMuted : '',
          ]
            .filter(Boolean)
            .join(' ')}
        >
          {selectedWs ? (
            <FolderOpenOutlined className={styles.pillLeadIcon} />
          ) : (
            <MessageOutlined className={styles.pillLeadIcon} />
          )}
          <span className={styles.pillLabel}>
            {selectedWs ? selectedWs.name : '未绑定项目'}
          </span>
          {selectedWs && (
            <span className={styles.pillPermBadge}>{selectedWs.permission}</span>
          )}
          <DownOutlined className={styles.pillChevron} />
        </button>
      </Tooltip>
    </Popover>
  );
}

export interface ComposerModelSelectorProps {
  models: MagpieModelItem[];
  value: string;
  onChange: (nextModel: string) => void;
  compareMode: boolean;
  compareModels: string[];
  onChangeCompareModels: (nextModels: string[]) => void;
  magpieEnabled: boolean;
  refreshing: boolean;
  onRefresh: () => void;
  onOpenSettings: () => void;
}

/**
 * Lody-inspired ghost toolbar model switcher embedded inside the chat composer footer.
 * Supports instant mid-chat single-model switching as well as 2~4 model compare mode,
 * with fuzzy search, keyboard navigation, provider badges, and quick refresh/settings actions.
 */
export function ComposerModelSelector({
  models,
  value,
  onChange,
  compareMode,
  compareModels,
  onChangeCompareModels,
  magpieEnabled,
  refreshing,
  onRefresh,
  onOpenSettings,
}: ComposerModelSelectorProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const [activeIndex, setActiveIndex] = useState(0);
  const searchRef = useRef<InputRef | null>(null);

  const allModels = useMemo<MagpieModelItem[]>(() => {
    const list = [...models];
    if (value && !list.some((m) => m.id === value)) {
      list.unshift({ id: value, display_name: value, magpie_label: '当前' });
    }
    return list;
  }, [models, value]);

  const filtered = useMemo(() => {
    const scored: { item: MagpieModelItem; score: number }[] = [];
    for (const m of allModels) {
      const s = fuzzyMatchBest(query, [m.display_name, m.id, m.magpie_label]);
      if (s !== null) {
        scored.push({ item: m, score: s });
      }
    }
    if (query.trim()) {
      scored.sort((a, b) => b.score - a.score);
    }
    return scored.map((s) => s.item);
  }, [allModels, query]);

  useEffect(() => {
    setActiveIndex(0);
  }, [query, open]);

  useEffect(() => {
    if (open) {
      const timer = window.setTimeout(() => {
        searchRef.current?.focus();
      }, 40);
      return () => window.clearTimeout(timer);
    }
    setQuery('');
  }, [open]);

  const handleToggleOrSelect = (modelId: string) => {
    if (compareMode) {
      if (compareModels.includes(modelId)) {
        onChangeCompareModels(compareModels.filter((id) => id !== modelId));
      } else if (compareModels.length < 4) {
        onChangeCompareModels([...compareModels, modelId]);
      }
      return;
    }
    setOpen(false);
    if (modelId !== value) {
      onChange(modelId);
    }
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      if (filtered.length > 0) setActiveIndex((i) => (i + 1) % filtered.length);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      if (filtered.length > 0) setActiveIndex((i) => (i - 1 + filtered.length) % filtered.length);
    } else if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
      e.preventDefault();
      const target = filtered[activeIndex] || filtered[0];
      if (target) handleToggleOrSelect(target.id);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      setOpen(false);
    }
  };

  const currentModelObj = useMemo(
    () => allModels.find((m) => m.id === value) || null,
    [allModels, value]
  );

  const triggerLabel = !magpieEnabled
    ? 'Magpie 未启用'
    : compareMode
      ? compareModels.length > 0
        ? `对比模型 (${compareModels.length}/4)`
        : '选择对比模型'
      : currentModelObj?.display_name || value || '选择模型';

  const triggerTooltip = !magpieEnabled
    ? 'Magpie 网关未启用，请先启用后再选择模型'
    : compareMode
      ? compareModels.length > 0
        ? `已选对比模型（${compareModels.length}/4）：${compareModels.join(', ')}`
        : '点击选择 2~4 个同屏对比模型'
      : currentModelObj
        ? `当前模型：${currentModelObj.id}${currentModelObj.magpie_label ? ` (${currentModelObj.magpie_label})` : ''}（对话中可随时切换）`
        : '点击切换 AI 模型';

  const popoverContent = (
    <div className={styles.selectorPopover}>
      <div className={styles.selectorSearchWrap}>
        <Input
          ref={searchRef}
          size="small"
          allowClear
          prefix={<SearchOutlined className="mb-tertiary" />}
          placeholder={
            compareMode ? '搜索并勾选 2~4 个对比模型...' : '搜索模型名称或 ID...'
          }
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={handleKeyDown}
        />
      </div>

      {compareMode && (
        <div className={styles.selectorCompareHint}>
          <span>同屏对比模式：已选 {compareModels.length} / 4 个模型</span>
          {compareModels.length > 0 && (
            <button
              type="button"
              className={styles.selectorClearLink}
              onClick={() => onChangeCompareModels([])}
            >
              清空
            </button>
          )}
        </div>
      )}

      <div className={styles.selectorList} role="listbox" aria-label="切换模型">
        {filtered.length === 0 ? (
          <div className={styles.selectorEmpty}>
            {allModels.length === 0
              ? '暂无可用模型，请刷新或检查 Magpie 网关'
              : `未找到匹配「${query}」的模型`}
          </div>
        ) : (
          filtered.map((m, idx) => {
            const isSelected = compareMode
              ? compareModels.includes(m.id)
              : m.id === value;
            const isMaxReached = compareMode && !isSelected && compareModels.length >= 4;
            const isActive = idx === activeIndex;
            const title = m.display_name || m.id;
            const showSubId = Boolean(m.display_name && m.display_name !== m.id);

            return (
              <Tooltip
                key={m.id}
                title={m.magpie_label ? `${m.id} · ${m.magpie_label}` : m.id}
                placement="right"
                mouseEnterDelay={0.5}
              >
                <button
                  type="button"
                  role="option"
                  aria-selected={isSelected}
                  disabled={isMaxReached}
                  onMouseEnter={() => setActiveIndex(idx)}
                  onClick={() => handleToggleOrSelect(m.id)}
                  className={[
                    styles.selectorOption,
                    isActive ? styles.selectorOptionActive : '',
                    isSelected ? styles.selectorOptionSelected : '',
                  ]
                    .filter(Boolean)
                    .join(' ')}
                >
                  <span className={styles.selectorOptionMain}>
                    <span className={styles.selectorOptionTitle}>{title}</span>
                    {showSubId && (
                      <span className={`mb-mono ${styles.selectorOptionSub}`}>{m.id}</span>
                    )}
                  </span>
                  {m.magpie_label && (
                    <Tag className={styles.selectorMiniTag}>{m.magpie_label}</Tag>
                  )}
                  <span className={styles.selectorCheckSlot}>
                    {isSelected && <CheckOutlined className="mb-accent" />}
                  </span>
                </button>
              </Tooltip>
            );
          })
        )}
      </div>

      <div className={styles.selectorDivider} />

      <div className={styles.selectorFooterList}>
        <button
          type="button"
          className={styles.selectorFooterAction}
          disabled={refreshing}
          onClick={() => onRefresh()}
        >
          <ReloadOutlined spin={refreshing} className={styles.selectorOptionIcon} />
          <span className={styles.selectorOptionMain}>
            {refreshing ? '正在刷新模型列表...' : '刷新 Magpie 模型列表'}
          </span>
        </button>
        <button
          type="button"
          className={styles.selectorFooterAction}
          onClick={() => {
            setOpen(false);
            onOpenSettings();
          }}
        >
          <SettingOutlined className={styles.selectorOptionIcon} />
          <span className={styles.selectorOptionMain}>Magpie 网关设置...</span>
        </button>
      </div>
    </div>
  );

  return (
    <Popover
      open={open}
      onOpenChange={(next) => {
        if (magpieEnabled) setOpen(next);
      }}
      content={popoverContent}
      trigger="click"
      placement="topLeft"
      arrow={false}
      overlayClassName={styles.selectorPopoverOverlay}
    >
      <Tooltip title={open ? undefined : triggerTooltip} placement="top">
        <button
          type="button"
          disabled={!magpieEnabled}
          aria-expanded={open}
          aria-label="切换模型"
          className={[
            styles.toolbarGhostTrigger,
            open ? styles.toolbarGhostTriggerOpen : '',
          ]
            .filter(Boolean)
            .join(' ')}
        >
          {compareMode ? (
            <SplitCellsOutlined className={styles.pillLeadIcon} />
          ) : (
            <RobotOutlined className={styles.pillLeadIcon} />
          )}
          <span className={styles.toolbarModelLabel}>{triggerLabel}</span>
          <DownOutlined className={styles.pillChevron} />
        </button>
      </Tooltip>
    </Popover>
  );
}
