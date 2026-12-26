import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Button,
  Checkbox,
  Input,
  Modal,
  Pagination,
  Popconfirm,
  Select,
  Switch,
  Tooltip,
  message,
} from 'antd';
import {
  CopyOutlined,
  DeleteOutlined,
  DesktopOutlined,
  EditOutlined,
  ImportOutlined,
  PlusOutlined,
  StarFilled,
  StarOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../../api';
import { EmptyState, FilterBar, ListSkeleton, Section, StatusChip } from '../../components/ui';
import { useListKeyboardNav } from '../../utils/useListKeyboardNav';
import { useResponsive } from '../../utils/responsive';
import styles from './settings.module.css';
import wbStyles from '../plugins/pluginWorkbench.module.css';

export interface QuickPhraseItem {
  id: string;
  text: string;
  label: string;
  pinned: boolean;
}

export interface QuickPhrasesConfig {
  hotkey: string;
  append_space_for_mention: boolean;
  auto_prefix_mcp: boolean;
  items: QuickPhraseItem[];
  mcp_prefix?: string;
}

const HOTKEY_OPTIONS = [
  { value: 'Alt+Q', label: 'Alt + Q（默认推荐）' },
  { value: 'Alt+P', label: 'Alt + P' },
  { value: 'Ctrl+Shift+P', label: 'Ctrl + Shift + P' },
  { value: 'Ctrl+Alt+V', label: 'Ctrl + Alt + V' },
  { value: 'Alt+Space', label: 'Alt + Space' },
  { value: '', label: '禁用全局快捷键' },
];

export function QuickPhrasesSettingsTab() {
  const { isMobile } = useResponsive();
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [cfg, setCfg] = useState<QuickPhrasesConfig>({
    hotkey: 'Alt+Q',
    append_space_for_mention: true,
    auto_prefix_mcp: true,
    items: [],
    mcp_prefix: '@McpHome',
  });
  const mcpPrefix = cfg.mcp_prefix || '@McpHome';

  const [newText, setNewText] = useState('');
  const [newLabel, setNewLabel] = useState('');
  const [keyword, setKeyword] = useState('');
  const [pinnedOnly, setPinnedOnly] = useState(false);
  const [page, setPage] = useState(1);
  const [pageSize, setPageSize] = useState(20);

  const [editItem, setEditItem] = useState<QuickPhraseItem | null>(null);
  const [editText, setEditText] = useState('');
  const [editLabel, setEditLabel] = useState('');

  const [batchOpen, setBatchOpen] = useState(false);
  const [splitMode, setSplitMode] = useState<'newline' | 'blankline' | 'custom'>('newline');
  const [customDelim, setCustomDelim] = useState('---');
  const [batchRaw, setBatchRaw] = useState('');
  const [batchDedup, setBatchDedup] = useState(true);
  const [batchAutoPrefix, setBatchAutoPrefix] = useState(true);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const data = await apiFetch<QuickPhrasesConfig>('/api/admin/quick-phrases');
      setCfg(data);
    } catch (e: unknown) {
      message.error(`加载常用短语失败：${e instanceof Error ? e.message : '未知错误'}`);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const persist = async (next: QuickPhrasesConfig, okMsg?: string) => {
    setSaving(true);
    try {
      const saved = await apiFetch<QuickPhrasesConfig>('/api/admin/quick-phrases', {
        method: 'PUT',
        body: JSON.stringify(next),
      });
      setCfg(saved);
      if (okMsg) message.success(okMsg);
    } catch (e: unknown) {
      message.error(`保存失败：${e instanceof Error ? e.message : '未知错误'}`);
    } finally {
      setSaving(false);
    }
  };

  const sortedItems = useMemo(
    () => [...cfg.items].sort((a, b) => Number(b.pinned) - Number(a.pinned)),
    [cfg.items]
  );

  const filteredItems = useMemo(() => {
    const kw = keyword.trim().toLowerCase();
    return sortedItems.filter((i) => {
      if (pinnedOnly && !i.pinned) return false;
      if (!kw) return true;
      return i.text.toLowerCase().includes(kw) || i.label.toLowerCase().includes(kw);
    });
  }, [sortedItems, keyword, pinnedOnly]);

  const hasActiveFilters = Boolean(keyword.trim()) || pinnedOnly;
  const totalPages = Math.max(1, Math.ceil(filteredItems.length / pageSize));
  const safePage = Math.min(page, totalPages);
  const pagedItems = useMemo(() => {
    const start = (safePage - 1) * pageSize;
    return filteredItems.slice(start, start + pageSize);
  }, [filteredItems, safePage, pageSize]);

  const listNav = useListKeyboardNav({
    items: pagedItems,
    enabled: !editItem && !batchOpen,
    onOpen: (item) => {
      const out =
        cfg.append_space_for_mention && item.text.trim().startsWith('@')
          ? `${item.text.trim()} `
          : item.text;
      void navigator.clipboard?.writeText(out);
      message.success('已复制短语到剪贴板');
    },
  });

  const liveAddPreview = useMemo(() => {
    const trimmed = newText.trim();
    if (!trimmed) return '';
    const withPrefix =
      !cfg.auto_prefix_mcp || trimmed.startsWith('@') ? trimmed : `${mcpPrefix} ${trimmed}`;
    return cfg.append_space_for_mention && withPrefix.startsWith('@')
      ? `${withPrefix} `
      : withPrefix;
  }, [newText, cfg.auto_prefix_mcp, cfg.append_space_for_mention, mcpPrefix]);

  const parsedBatch = useMemo(() => {
    if (!batchRaw.trim()) return [];
    const parts =
      splitMode === 'newline'
        ? batchRaw.split(/\r?\n/)
        : splitMode === 'blankline'
          ? batchRaw.split(/\r?\n\s*\r?\n/)
          : batchRaw.split(customDelim || '---');
    return parts.map((s) => s.trim()).filter(Boolean);
  }, [batchRaw, splitMode, customDelim]);

  const applyPrefix = (raw: string, enabled: boolean) => {
    const trimmed = raw.trim();
    if (!enabled || !trimmed || trimmed.startsWith('@')) return raw;
    return `${mcpPrefix} ${raw}`;
  };

  const handleAdd = async () => {
    if (!newText.trim()) {
      message.warning('请输入短语内容');
      return;
    }
    const finalText = applyPrefix(newText, cfg.auto_prefix_mcp);
    const nextItem: QuickPhraseItem = {
      id: `qp_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 6)}`,
      text: finalText,
      label: newLabel.trim(),
      pinned: false,
    };
    setNewText('');
    setNewLabel('');
    await persist({ ...cfg, items: [...cfg.items, nextItem] }, '已添加短语');
  };

  const handleBatchImport = async (replaceMode: boolean) => {
    if (parsedBatch.length === 0) {
      message.warning('没有识别到可导入的短语');
      return;
    }
    const base = replaceMode ? [] : [...cfg.items];
    const seen = new Set(base.map((i) => i.text.trim()));
    let added = 0;
    const now = Date.now().toString(36);
    parsedBatch.forEach((rawTxt, idx) => {
      const txt = applyPrefix(rawTxt, batchAutoPrefix).trim();
      if (batchDedup && seen.has(txt)) return;
      seen.add(txt);
      base.push({ id: `qp_${now}_${idx}`, text: txt, label: '', pinned: false });
      added += 1;
    });
    setBatchOpen(false);
    setBatchRaw('');
    await persist({ ...cfg, items: base }, `已导入 ${added} 条短语`);
  };

  const handleOpenDesktopPicker = async () => {
    try {
      await apiFetch('/api/admin/quick-phrases/open-picker', { method: 'POST' });
    } catch (e: unknown) {
      message.error(`打开浮窗失败：${e instanceof Error ? e.message : '未知错误'}`);
    }
  };

  if (loading) {
    return <ListSkeleton rows={4} />;
  }

  return (
    <div className={styles.pluginTabWrap}>
      <Section
        title="桌面常用短语浮窗"
        description="在任意窗口按下全局快捷键或点击系统托盘唤起短语浮窗，↑↓ 选择后回车复制。"
        actions={
          !isMobile ? (
            <Button
              size="small"
              icon={<DesktopOutlined />}
              onClick={() => void handleOpenDesktopPicker()}
            >
              立即打开浮窗
            </Button>
          ) : undefined
        }
      >
        <div className={styles.sectionCard}>
          <div className="mb-row-between">
            <div className="mb-row-wrap">
              <span className="mb-text-sm mb-fw-500">全局唤起快捷键：</span>
              <Select
                size="small"
                value={cfg.hotkey}
                disabled={saving}
                options={HOTKEY_OPTIONS}
                onChange={(val) =>
                  void persist(
                    { ...cfg, hotkey: val },
                    val ? `全局快捷键已更新为 ${val}` : '已禁用全局快捷键'
                  )
                }
              />
            </div>

            <div className="mb-row-wrap">
              <div className="mb-row">
                <span className="mb-text-xs mb-muted">
                  默认加 <code className="mb-mono">{mcpPrefix}</code> 前缀
                </span>
                <Switch
                  size="small"
                  checked={cfg.auto_prefix_mcp}
                  disabled={saving}
                  onChange={(checked) => {
                    setBatchAutoPrefix(checked);
                    void persist({ ...cfg, auto_prefix_mcp: checked });
                  }}
                />
              </div>
              <div className="mb-row">
                <span className="mb-text-xs mb-muted">@提及补空格</span>
                <Switch
                  size="small"
                  checked={cfg.append_space_for_mention}
                  disabled={saving}
                  onChange={(checked) =>
                    void persist({ ...cfg, append_space_for_mention: checked }, '已保存设置')
                  }
                />
              </div>
            </div>
          </div>

          <div className={styles.quickAddRow}>
            <div className={styles.quickAddMain}>
              <Input
                addonBefore={
                  cfg.auto_prefix_mcp ? (
                    <span className="mb-mono mb-text-xs mb-accent mb-fw-600">{mcpPrefix}</span>
                  ) : undefined
                }
                value={newText}
                onChange={(e) => setNewText(e.target.value)}
                onPressEnter={() => void handleAdd()}
                placeholder={
                  cfg.auto_prefix_mcp
                    ? '输入短语内容，例如：继续刚才的任务'
                    : '添加常用短语，例如：@McpHome 继续刚才的任务'
                }
              />
            </div>
            <Input
              className={styles.quickAddTag}
              value={newLabel}
              onChange={(e) => setNewLabel(e.target.value)}
              onPressEnter={() => void handleAdd()}
              placeholder="标签(可选)"
            />
            <Button
              type="primary"
              icon={<PlusOutlined />}
              loading={saving}
              onClick={() => void handleAdd()}
            >
              添加
            </Button>
            <Button
              icon={<ImportOutlined />}
              onClick={() => {
                setBatchAutoPrefix(cfg.auto_prefix_mcp);
                setBatchOpen(true);
              }}
            >
              批量导入
            </Button>
          </div>

          {liveAddPreview && (
            <div className={wbStyles.previewPillBox}>
              <div className="mb-row-wrap">
                <StatusChip tone="accent">实时预览</StatusChip>
                <span className={wbStyles.previewText}>{liveAddPreview}</span>
              </div>
              <span className="mb-text-xs mb-muted">按 Enter 立即添加</span>
            </div>
          )}
        </div>
      </Section>

      <FilterBar
        searchValue={keyword}
        searchPlaceholder="搜索短语或标签…"
        onSearchChange={(v) => {
          setKeyword(v);
          setPage(1);
        }}
        chips={[
          { key: 'all', label: '全部', count: cfg.items.length },
          {
            key: 'pinned',
            label: '仅看置顶',
            count: cfg.items.filter((i) => i.pinned).length,
          },
        ]}
        activeChip={pinnedOnly ? 'pinned' : 'all'}
        onChipChange={(k) => {
          setPinnedOnly(k === 'pinned');
          setPage(1);
        }}
        hasActiveFilter={hasActiveFilters}
        onClear={() => {
          setKeyword('');
          setPinnedOnly(false);
          setPage(1);
        }}
        resultCount={filteredItems.length}
        resultUnit="条短语"
        extra={<span className="mb-text-xs mb-muted mb-mono">j / k 切换 · Enter 复制</span>}
      />

      {filteredItems.length === 0 ? (
        <div className="mb-surface">
          <EmptyState
            title={hasActiveFilters ? '当前筛选条件下没有匹配的短语' : '暂无常用短语'}
            description="可在上方输入添加，或点击「批量导入」一次性粘贴多条提示词。"
            action={
              !hasActiveFilters ? (
                <div className={wbStyles.quickChipsRow}>
                  {[
                    '继续刚才未完成的任务并汇报进度',
                    '检查当前工作区 git status 和最近提交',
                    '排查最新错误日志并给出修复方案',
                  ].map((sample) => (
                    <button
                      key={sample}
                      type="button"
                      className={wbStyles.quickChip}
                      onClick={() => setNewText(sample)}
                    >
                      + {sample}
                    </button>
                  ))}
                </div>
              ) : undefined
            }
          />
        </div>
      ) : (
        <div className={styles.phraseList}>
          {pagedItems.map((item, idx) => (
            <div
              key={item.id}
              className={`${styles.phraseRow} ${idx === listNav.activeIndex ? 'mb-kbd-active' : ''}`}
            >
              <div className="mb-row-wrap">
                <span className="mb-mono mb-text-xs mb-tertiary mb-tabular">
                  {(safePage - 1) * pageSize + idx + 1}.
                </span>
                {item.pinned && <StatusChip tone="warning">置顶</StatusChip>}
                {item.label && <StatusChip tone="accent">{item.label}</StatusChip>}
                <span className="mb-text-sm">{item.text}</span>
              </div>
              <div className="mb-row">
                <Tooltip title={item.pinned ? '取消置顶' : '置顶到浮窗最前'}>
                  <Button
                    size="small"
                    type="text"
                    icon={
                      item.pinned ? (
                        <StarFilled className={styles.starPinned} />
                      ) : (
                        <StarOutlined />
                      )
                    }
                    onClick={() =>
                      void persist({
                        ...cfg,
                        items: cfg.items.map((x) =>
                          x.id === item.id ? { ...x, pinned: !x.pinned } : x
                        ),
                      })
                    }
                  />
                </Tooltip>
                <Tooltip title="复制到剪贴板">
                  <Button
                    size="small"
                    type="text"
                    icon={<CopyOutlined />}
                    onClick={() => {
                      void navigator.clipboard?.writeText(item.text);
                      message.success('已复制到剪贴板');
                    }}
                  />
                </Tooltip>
                <Tooltip title="编辑">
                  <Button
                    size="small"
                    type="text"
                    icon={<EditOutlined />}
                    onClick={() => {
                      setEditItem(item);
                      setEditText(item.text);
                      setEditLabel(item.label || '');
                    }}
                  />
                </Tooltip>
                <Popconfirm
                  title="确认删除此短语？"
                  okText="删除"
                  cancelText="取消"
                  okButtonProps={{ danger: true }}
                  onConfirm={() =>
                    void persist(
                      { ...cfg, items: cfg.items.filter((x) => x.id !== item.id) },
                      '已删除短语'
                    )
                  }
                >
                  <Button size="small" type="text" danger icon={<DeleteOutlined />} />
                </Popconfirm>
              </div>
            </div>
          ))}

          {filteredItems.length > pageSize && (
            <div className={styles.paginationBar}>
              <Pagination
                current={safePage}
                pageSize={pageSize}
                total={filteredItems.length}
                pageSizeOptions={['20', '50', '100']}
                showSizeChanger
                showTotal={(total, range) => `第 ${range[0]}-${range[1]} 条 / 共 ${total} 条`}
                onChange={(nextPage, nextSize) => {
                  if (nextSize !== pageSize) {
                    setPageSize(nextSize);
                    setPage(1);
                  } else {
                    setPage(nextPage);
                  }
                }}
              />
            </div>
          )}
        </div>
      )}

      <Modal
        open={!!editItem}
        title="编辑常用短语"
        okText="保存"
        cancelText="取消"
        onCancel={() => setEditItem(null)}
        onOk={async () => {
          if (!editItem || !editText.trim()) return;
          const id = editItem.id;
          setEditItem(null);
          await persist(
            {
              ...cfg,
              items: cfg.items.map((x) =>
                x.id === id ? { ...x, text: editText, label: editLabel.trim() } : x
              ),
            },
            '已更新短语'
          );
        }}
      >
        <div className="mb-stack-12">
          <div>
            <div className={styles.fieldLabel}>短语内容</div>
            <Input.TextArea
              rows={3}
              value={editText}
              onChange={(e) => setEditText(e.target.value)}
            />
          </div>
          <div>
            <div className={styles.fieldLabel}>标签（可选）</div>
            <Input
              value={editLabel}
              onChange={(e) => setEditLabel(e.target.value)}
              placeholder="例如：@McpHome / 常用"
            />
          </div>
        </div>
      </Modal>

      <Modal
        open={batchOpen}
        title="批量导入常用短语"
        width={560}
        onCancel={() => setBatchOpen(false)}
        footer={
          <div className="mb-row">
            <Button onClick={() => setBatchOpen(false)}>取消</Button>
            <Popconfirm
              title={`确认用这 ${parsedBatch.length} 条覆盖现有全部短语？`}
              okText="覆盖导入"
              okButtonProps={{ danger: true }}
              cancelText="取消"
              onConfirm={() => void handleBatchImport(true)}
            >
              <Button danger disabled={parsedBatch.length === 0}>
                覆盖现有
              </Button>
            </Popconfirm>
            <Button
              type="primary"
              disabled={parsedBatch.length === 0}
              loading={saving}
              onClick={() => void handleBatchImport(false)}
            >
              追加导入 ({parsedBatch.length})
            </Button>
          </div>
        }
      >
        <div className="mb-stack-12">
          <div className="mb-row-wrap">
            <span className="mb-text-xs mb-muted">分割方式：</span>
            <Select
              size="small"
              value={splitMode}
              onChange={(v) => setSplitMode(v)}
              options={[
                { value: 'newline', label: '按换行符分割（每行 1 条）' },
                { value: 'blankline', label: '按空行分段' },
                { value: 'custom', label: '自定义分隔符' },
              ]}
            />
            {splitMode === 'custom' && (
              <Input
                size="small"
                value={customDelim}
                onChange={(e) => setCustomDelim(e.target.value)}
                placeholder="---"
              />
            )}
          </div>

          <Input.TextArea
            rows={8}
            value={batchRaw}
            onChange={(e) => setBatchRaw(e.target.value)}
            placeholder="粘贴多条短语，默认每行一条…"
          />

          <div className="mb-row-between">
            <span className="mb-text-xs mb-muted">
              {parsedBatch.length > 0 ? `已识别 ${parsedBatch.length} 条短语` : '等待输入…'}
            </span>
            <div className="mb-row-wrap">
              <Checkbox
                checked={batchAutoPrefix}
                onChange={(e) => setBatchAutoPrefix(e.target.checked)}
              >
                自动加 <code className="mb-mono">{mcpPrefix}</code> 前缀
              </Checkbox>
              <Checkbox checked={batchDedup} onChange={(e) => setBatchDedup(e.target.checked)}>
                跳过重复短语
              </Checkbox>
            </div>
          </div>
        </div>
      </Modal>
    </div>
  );
}
