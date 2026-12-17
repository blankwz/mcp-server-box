import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Button,
  Checkbox,
  Empty,
  Input,
  Modal,
  Pagination,
  Popconfirm,
  Select,
  Skeleton,
  Space,
  Switch,
  Tag,
  Tooltip,
  Typography,
  message,
} from 'antd';
import {
  CloseCircleOutlined,
  CopyOutlined,
  DeleteOutlined,
  DesktopOutlined,
  EditOutlined,
  ImportOutlined,
  PlusOutlined,
  SearchOutlined,
  StarFilled,
  StarOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../../api';
import { useResponsive } from '../../utils/responsive';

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

export const QuickPhrasesSettingsTab: React.FC = () => {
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
    } catch (e: any) {
      message.error(`加载常用短语失败：${e.message}`);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    load();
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
    } catch (e: any) {
      message.error(`保存失败：${e.message}`);
    } finally {
      setSaving(false);
    }
  };

  const sortedItems = useMemo(() => {
    return [...cfg.items].sort((a, b) => Number(b.pinned) - Number(a.pinned));
  }, [cfg.items]);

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

  const parsedBatch = useMemo(() => {
    if (!batchRaw.trim()) return [];
    let parts: string[];
    if (splitMode === 'newline') {
      parts = batchRaw.split(/\r?\n/);
    } else if (splitMode === 'blankline') {
      parts = batchRaw.split(/\r?\n\s*\r?\n/);
    } else {
      parts = batchRaw.split(customDelim || '---');
    }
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
      base.push({
        id: `qp_${now}_${idx}`,
        text: txt,
        label: '',
        pinned: false,
      });
      added += 1;
    });
    setBatchOpen(false);
    setBatchRaw('');
    await persist({ ...cfg, items: base }, `已导入 ${added} 条短语`);
  };

  const handleOpenDesktopPicker = async () => {
    try {
      await apiFetch('/api/admin/quick-phrases/open-picker', { method: 'POST' });
    } catch (e: any) {
      message.error(`打开浮窗失败：${e.message}`);
    }
  };

  if (loading) {
    return <Skeleton active paragraph={{ rows: 5 }} />;
  }

  return (
    <Space direction="vertical" size={16} style={{ width: '100%', maxWidth: 720 }}>
      {/* Top Hotkey & Desktop Floating Picker Bar */}
      <div
        className="surface-subtle"
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 12,
          flexWrap: 'wrap',
          padding: '12px 16px',
        }}
      >
        <div style={{ minWidth: 200, flex: 1 }}>
          <div className="text-14 fw-600 text-primary">桌面常用短语浮窗（系统全局可用）</div>
          <div className="text-12 text-secondary" style={{ marginTop: 3 }}>
            在任意窗口按下全局快捷键或点击系统托盘「常用短语浮窗」，用 <code>↑↓</code> 选择、<code>Enter</code> 或 <code>1~9</code> / <code>Alt+1~9</code> 即可复制到剪贴板，支持 <code>{'{{date}}'}</code> / <code>{'{{time}}'}</code>。
          </div>
        </div>
        {!isMobile && (
          <Button
            type="primary"
            size="small"
            icon={<DesktopOutlined />}
            onClick={handleOpenDesktopPicker}
          >
            立即打开浮窗
          </Button>
        )}
      </div>

      {/* Hotkey & Mention Space Config */}
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 14,
          flexWrap: 'wrap',
        }}
      >
        <Space size={8} wrap>
          <span className="text-13 fw-500">全局唤起快捷键：</span>
          <Select
            size="small"
            style={{ width: 185 }}
            value={cfg.hotkey}
            disabled={saving}
            options={HOTKEY_OPTIONS}
            onChange={(val) =>
              persist(
                { ...cfg, hotkey: val },
                val ? `全局快捷键已更新为 ${val}` : '已禁用全局快捷键'
              )
            }
          />
        </Space>

        <Space size={12} wrap>
          <Tooltip title={`开启后，新增短语默认自动带上 ${mcpPrefix} 前缀，无需手动输入（已以 @ 开头的短语不会重复拼接）`}>
            <Space size={6}>
              <span className="text-12 text-secondary">
                新增默认加 <code>{mcpPrefix}</code> 前缀
              </span>
              <Switch
                size="small"
                checked={cfg.auto_prefix_mcp}
                disabled={saving}
                onChange={(checked) => {
                  setBatchAutoPrefix(checked);
                  persist(
                    { ...cfg, auto_prefix_mcp: checked },
                    checked ? `已开启默认 ${mcpPrefix} 前缀` : '已关闭默认 MCP 前缀'
                  );
                }}
              />
            </Space>
          </Tooltip>
          <Space size={6}>
            <span className="text-12 text-secondary">@提及自动补空格</span>
            <Switch
              size="small"
              checked={cfg.append_space_for_mention}
              disabled={saving}
              onChange={(checked) =>
                persist({ ...cfg, append_space_for_mention: checked }, '已保存设置')
              }
            />
          </Space>
        </Space>
      </div>

      {/* Quick Add Row */}
      <div style={{ display: 'flex', gap: 8, flexWrap: isMobile ? 'wrap' : 'nowrap' }}>
        <Input
          addonBefore={
            cfg.auto_prefix_mcp ? (
              <span className="font-mono text-12" style={{ color: 'var(--color-primary)', fontWeight: 600 }}>
                {mcpPrefix}
              </span>
            ) : undefined
          }
          value={newText}
          onChange={(e) => setNewText(e.target.value)}
          onPressEnter={handleAdd}
          placeholder={
            cfg.auto_prefix_mcp
              ? '只需输入后面的短语内容，例如：继续刚才的任务'
              : '添加常用短语，例如：@McpHome 继续刚才的任务'
          }
          style={{ flex: 1, minWidth: 200 }}
        />
        <Input
          value={newLabel}
          onChange={(e) => setNewLabel(e.target.value)}
          onPressEnter={handleAdd}
          placeholder="标签(可选)"
          style={{ width: isMobile ? 120 : 110 }}
        />
        <Button type="primary" icon={<PlusOutlined />} loading={saving} onClick={handleAdd}>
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

      {/* Search & Filter */}
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8, flexWrap: 'wrap' }}>
        <Space size={8} wrap style={{ flex: 1 }}>
          <Input
            allowClear
            prefix={<SearchOutlined style={{ color: 'var(--text-tertiary)' }} />}
            placeholder="搜索短语或标签..."
            value={keyword}
            onChange={(e) => {
              setKeyword(e.target.value);
              setPage(1);
            }}
            style={{ width: 260, maxWidth: '100%', borderRadius: 9999 }}
          />
          <Select
            allowClear
            placeholder="全部短语"
            value={pinnedOnly ? 'pinned' : undefined}
            onChange={(v) => {
              setPinnedOnly(v === 'pinned');
              setPage(1);
            }}
            style={{ width: 120 }}
            options={[{ value: 'pinned', label: '仅看置顶' }]}
          />
          {hasActiveFilters && (
            <Button
              type="text"
              size="small"
              icon={<CloseCircleOutlined />}
              onClick={() => {
                setKeyword('');
                setPinnedOnly(false);
                setPage(1);
              }}
              style={{ color: 'var(--color-primary)' }}
            >
              重置筛选
            </Button>
          )}
        </Space>
        <span className="text-12 text-secondary">
          {hasActiveFilters
            ? `筛选命中 ${filteredItems.length} 条（共 ${cfg.items.length} 条）`
            : `共 ${cfg.items.length} 条`}
        </span>
      </div>

      {/* Phrase List */}
      {filteredItems.length === 0 ? (
        <Empty
          image={Empty.PRESENTED_IMAGE_SIMPLE}
          description={hasActiveFilters ? '当前筛选条件下没有匹配的短语' : '暂无常用短语，点击上方添加或批量导入'}
        >
          {hasActiveFilters && (
            <Button
              onClick={() => {
                setKeyword('');
                setPinnedOnly(false);
                setPage(1);
              }}
            >
              重置筛选
            </Button>
          )}
        </Empty>
      ) : (
        <>
        <div className="task-snap-list">
          {pagedItems.map((item, idx) => (
            <div key={item.id} className="task-snap-row">
              <div style={{ minWidth: 0, flex: 1 }}>
                <Space size={6} wrap>
                  <span className="font-mono text-12 text-tertiary">{(safePage - 1) * pageSize + idx + 1}.</span>
                  {item.pinned && (
                    <Tag color="gold" style={{ margin: 0, fontSize: 11 }}>
                      置顶
                    </Tag>
                  )}
                  {item.label && (
                    <Tag color="geekblue" style={{ margin: 0, fontSize: 11 }}>
                      {item.label}
                    </Tag>
                  )}
                  <Typography.Text style={{ fontSize: 13, wordBreak: 'break-all' }}>
                    {item.text}
                  </Typography.Text>
                </Space>
              </div>
              <Space size={2} style={{ flexShrink: 0 }}>
                <Tooltip title={item.pinned ? '取消置顶' : '置顶到浮窗最前'}>
                  <Button
                    size="small"
                    type="text"
                    icon={
                      item.pinned ? (
                        <StarFilled style={{ color: '#eab308' }} />
                      ) : (
                        <StarOutlined />
                      )
                    }
                    onClick={() =>
                      persist({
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
                      navigator.clipboard?.writeText(item.text);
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
                    persist(
                      { ...cfg, items: cfg.items.filter((x) => x.id !== item.id) },
                      '已删除短语'
                    )
                  }
                >
                  <Button size="small" type="text" danger icon={<DeleteOutlined />} />
                </Popconfirm>
              </Space>
            </div>
          ))}
        </div>
        {filteredItems.length > pageSize && (
          <div className="audit-pagination-bar">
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
        </>
      )}

      {/* Edit Modal */}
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
        <Space direction="vertical" size={12} style={{ width: '100%' }}>
          <div>
            <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
              短语内容
            </div>
            <Input.TextArea
              rows={3}
              value={editText}
              onChange={(e) => setEditText(e.target.value)}
            />
          </div>
          <div>
            <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
              标签（可选）
            </div>
            <Input
              value={editLabel}
              onChange={(e) => setEditLabel(e.target.value)}
              placeholder="例如：@McpHome / 常用"
            />
          </div>
        </Space>
      </Modal>

      {/* Batch Import Modal */}
      <Modal
        open={batchOpen}
        title="批量导入常用短语"
        width={560}
        onCancel={() => setBatchOpen(false)}
        footer={
          <Space>
            <Button onClick={() => setBatchOpen(false)}>取消</Button>
            <Popconfirm
              title={`确认用这 ${parsedBatch.length} 条覆盖现有全部短语？`}
              okText="覆盖导入"
              okButtonProps={{ danger: true }}
              cancelText="取消"
              onConfirm={() => handleBatchImport(true)}
            >
              <Button danger disabled={parsedBatch.length === 0}>
                覆盖现有
              </Button>
            </Popconfirm>
            <Button
              type="primary"
              disabled={parsedBatch.length === 0}
              loading={saving}
              onClick={() => handleBatchImport(false)}
            >
              追加导入 ({parsedBatch.length})
            </Button>
          </Space>
        }
      >
        <Space direction="vertical" size={12} style={{ width: '100%' }}>
          <Space size={8} wrap>
            <span className="text-12 text-secondary">分割方式：</span>
            <Select
              size="small"
              value={splitMode}
              style={{ width: 220 }}
              onChange={(v) => setSplitMode(v)}
              options={[
                { value: 'newline', label: '按换行符分割（每行 1 条，默认）' },
                { value: 'blankline', label: '按空行分段（支持多行段落）' },
                { value: 'custom', label: '自定义分隔符' },
              ]}
            />
            {splitMode === 'custom' && (
              <Input
                size="small"
                value={customDelim}
                onChange={(e) => setCustomDelim(e.target.value)}
                style={{ width: 90 }}
                placeholder="---"
              />
            )}
          </Space>

          <Input.TextArea
            rows={8}
            value={batchRaw}
            onChange={(e) => setBatchRaw(e.target.value)}
            placeholder={`粘贴多条短语，默认每行一条：\n@McpHome \n@McpHome 继续刚才的任务\n@McpHome 检查报错并修复`}
          />

          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
            <span className="text-12 text-secondary">
              {parsedBatch.length > 0 ? `已识别 ${parsedBatch.length} 条短语` : '等待输入...'}
            </span>
            <Space size={12} wrap>
              <Checkbox
                checked={batchAutoPrefix}
                onChange={(e) => setBatchAutoPrefix(e.target.checked)}
              >
                自动加 <code>{mcpPrefix}</code> 前缀
              </Checkbox>
              <Checkbox checked={batchDedup} onChange={(e) => setBatchDedup(e.target.checked)}>
                自动跳过重复短语
              </Checkbox>
            </Space>
          </div>
        </Space>
      </Modal>
    </Space>
  );
};
