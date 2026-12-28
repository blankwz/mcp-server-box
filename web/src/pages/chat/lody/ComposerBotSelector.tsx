import { useEffect, useMemo, useRef, useState } from 'react';
import { Input, Popover, Tag, Tooltip, type InputRef } from 'antd';
import {
  CheckOutlined,
  DownOutlined,
  PlayCircleOutlined,
  ReloadOutlined,
  RobotOutlined,
  SearchOutlined,
  SettingOutlined,
  StopOutlined,
} from '@ant-design/icons';
import type { BotBlueprintItem } from '../../bots/botFactoryTypes';
import { fuzzyMatchBest } from '../fuzzyMatch';
import styles from '../chatWorkspace.module.css';

export interface ComposerBotSelectorProps {
  bots: BotBlueprintItem[];
  value: string;
  onChange: (nextBotId: string) => void;
  onRunBotPrompt?: (bot: BotBlueprintItem) => void;
  loading?: boolean;
  onRefresh: () => void;
  onManageBots: () => void;
  disabled?: boolean;
}

/**
 * Lody-inspired `@Role` / Bot context pill placed alongside the Project Switcher
 * above the chat composer. Lets users bind any Bot Factory blueprint to the
 * current AI Chat session, inherit its prompt/memory/workspace, or trigger
 * its inspection task in one click.
 */
export function ComposerBotSelector({
  bots,
  value,
  onChange,
  onRunBotPrompt,
  loading = false,
  onRefresh,
  onManageBots,
  disabled = false,
}: ComposerBotSelectorProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const [activeIndex, setActiveIndex] = useState(0);
  const searchRef = useRef<InputRef | null>(null);

  const selectedBot = useMemo(
    () => bots.find((b) => b.id === value) || null,
    [bots, value]
  );

  const filtered = useMemo(() => {
    const scored: { item: BotBlueprintItem; score: number }[] = [];
    for (const b of bots) {
      const s = fuzzyMatchBest(query, [
        b.name,
        b.id,
        b.role,
        b.workspace,
        b.prompt,
      ]);
      if (s !== null) {
        scored.push({ item: b, score: s });
      }
    }
    if (query.trim()) {
      scored.sort((a, b) => b.score - a.score);
    }
    return scored.map((s) => s.item);
  }, [bots, query]);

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

  const handleSelect = (nextBotId: string) => {
    setOpen(false);
    if (nextBotId !== value) {
      onChange(nextBotId);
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
      if (target) handleSelect(target.id);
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
          placeholder="搜索 Bot 名称、角色或工作区..."
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={handleKeyDown}
        />
      </div>

      <div className={styles.selectorList} role="listbox" aria-label="切换 Bot">
        {filtered.length === 0 ? (
          <div className={styles.selectorEmpty}>
            {bots.length === 0
              ? '暂无已创建的 Bot，可前往 Bot 工厂新建'
              : `未找到匹配「${query}」的 Bot`}
          </div>
        ) : (
          filtered.map((b, idx) => {
            const isSelected = b.id === value;
            const isActive = idx === activeIndex;
            const subParts = [b.role, b.workspace ? `项目: ${b.workspace}` : ''].filter(Boolean);
            const tipLines = [
              `${b.name} (${b.role} · ${b.autonomy_level})`,
              b.prompt ? `指令：${b.prompt.slice(0, 140)}` : '',
              b.last_summary ? `上次摘要：${b.last_summary.slice(0, 120)}` : '',
            ]
              .filter(Boolean)
              .join('\n');

            return (
              <Tooltip key={b.id} title={tipLines} placement="right" mouseEnterDelay={0.45}>
                <button
                  type="button"
                  role="option"
                  aria-selected={isSelected}
                  onMouseEnter={() => setActiveIndex(idx)}
                  onClick={() => handleSelect(b.id)}
                  className={[
                    styles.selectorOption,
                    isActive ? styles.selectorOptionActive : '',
                    isSelected ? styles.selectorOptionSelected : '',
                  ]
                    .filter(Boolean)
                    .join(' ')}
                >
                  <RobotOutlined className={styles.selectorOptionIcon} />
                  <span className={styles.selectorOptionMain}>
                    <span className={styles.selectorOptionTitle}>{b.name}</span>
                    {subParts.length > 0 && (
                      <span className={styles.selectorOptionSub}>{subParts.join(' · ')}</span>
                    )}
                  </span>
                  <Tag
                    color={b.status === 'active' ? 'geekblue' : 'default'}
                    className={styles.selectorMiniTag}
                  >
                    {b.autonomy_level || 'L1'}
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
        {selectedBot && onRunBotPrompt && selectedBot.prompt && (
          <button
            type="button"
            className={styles.selectorFooterAction}
            onClick={() => {
              setOpen(false);
              onRunBotPrompt(selectedBot);
            }}
          >
            <PlayCircleOutlined className={styles.selectorOptionIcon} />
            <span className={styles.selectorOptionMain}>
              立即执行「{selectedBot.name}」默认任务
            </span>
          </button>
        )}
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
          <span className={styles.selectorOptionMain}>不使用 Bot（普通助手）</span>
          <span className={styles.selectorCheckSlot}>
            {value === '' && <CheckOutlined className="mb-accent" />}
          </span>
        </button>
        <button
          type="button"
          className={styles.selectorFooterAction}
          disabled={loading}
          onClick={() => onRefresh()}
        >
          <ReloadOutlined spin={loading} className={styles.selectorOptionIcon} />
          <span className={styles.selectorOptionMain}>
            {loading ? '正在刷新 Bot 列表...' : '刷新 Bot 列表'}
          </span>
        </button>
        <button
          type="button"
          className={styles.selectorFooterAction}
          onClick={() => {
            setOpen(false);
            onManageBots();
          }}
        >
          <SettingOutlined className={styles.selectorOptionIcon} />
          <span className={styles.selectorOptionMain}>前往 Bot 工厂管理...</span>
        </button>
      </div>
    </div>
  );

  const triggerTooltip = selectedBot
    ? `当前 Bot：${selectedBot.name}（${selectedBot.role} · ${selectedBot.autonomy_level}）\n对话将自动注入该 Bot 的人设、指令与记忆上下文`
    : '绑定 Bot 工厂中的智能体（或输入 @ 提及 Bot）';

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
          aria-label="切换 Bot"
          className={[
            styles.contextPillTrigger,
            open ? styles.contextPillTriggerOpen : '',
            selectedBot ? styles.contextPillTriggerAccent : styles.contextPillTriggerMuted,
          ]
            .filter(Boolean)
            .join(' ')}
        >
          <RobotOutlined className={styles.pillLeadIcon} />
          <span className={styles.pillLabel}>
            {selectedBot ? `@${selectedBot.name}` : '选择 Bot'}
          </span>
          {selectedBot && (
            <span className={styles.pillPermBadge}>{selectedBot.autonomy_level || 'L1'}</span>
          )}
          <DownOutlined className={styles.pillChevron} />
        </button>
      </Tooltip>
    </Popover>
  );
}
