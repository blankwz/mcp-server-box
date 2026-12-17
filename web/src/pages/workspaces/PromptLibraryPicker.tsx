import React, { useMemo, useState } from 'react';
import {
  Button,
  Empty,
  Input,
  Modal,
  Popconfirm,
  Select,
  Space,
  Tag,
  Tooltip,
  Typography,
  message,
} from 'antd';
import {
  BulbOutlined,
  DeleteOutlined,
  EditOutlined,
  PlusOutlined,
  RollbackOutlined,
  SearchOutlined,
  SettingOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';

export interface PromptTemplateItem {
  id: string;
  title: string;
  summary: string;
  category: string;
  color: string;
  content: string;
  builtin?: boolean;
}

const STORAGE_KEY = 'mcp_box_task_prompt_library_v1';

const CATEGORY_COLORS: Record<string, string> = {
  安全: 'red',
  自检: 'green',
  极致: 'purple',
  稳健: 'blue',
  体验: 'cyan',
  健壮: 'orange',
  自定义: 'geekblue',
};

export const DEFAULT_PROMPT_TEMPLATES: PromptTemplateItem[] = [
  {
    id: 'builtin-security',
    title: '安全审计加固',
    summary: '检查注入、越权、路径穿越与敏感信息泄露',
    category: '安全',
    color: 'red',
    builtin: true,
    content:
      '【安全要求】全面审查本次涉及的输入校验、权限边界、路径穿越、命令/SQL 注入及敏感信息脱敏；严禁硬编码密钥或在日志中输出明文凭据，确保所有危险操作都有明确防护。',
  },
  {
    id: 'builtin-self-check',
    title: '全链路自检与回归',
    summary: '自动跑类型检查、单测、构建与冒烟验证',
    category: '自检',
    color: 'green',
    builtin: true,
    content:
      '【自检要求】修改完成后必须自行执行类型检查、单元测试、编译构建及核心流程自测；确认无编译错误、无测试回归、无控制台报错后再标记为待验收，并在进展记录中写明验证结果。',
  },
  {
    id: 'builtin-100x',
    title: '100 倍极致优化',
    summary: '架构、性能、交互与可维护性全面拉满',
    category: '极致',
    color: 'purple',
    builtin: true,
    content:
      '【极致优化】不要止步于“能跑”，请从架构解耦、性能开销、交互细节与代码可读性四个维度深度审视当前实现，消除冗余逻辑与明显瓶颈，交付超出预期的高品质实现。',
  },
  {
    id: 'builtin-minimal',
    title: '最小改动原则',
    summary: '严控改动范围，不破坏现有功能与风格',
    category: '稳健',
    color: 'blue',
    builtin: true,
    content:
      '【稳健约束】遵循最小改动原则：只修改与当前任务直接相关的文件与代码，不擅自重构无关模块或变更既有接口契约，保持与项目现有代码风格完全一致。',
  },
  {
    id: 'builtin-responsive',
    title: '移动与暗色兼容',
    summary: '兼顾桌面/iPad/手机触控与亮暗色主题',
    category: '体验',
    color: 'cyan',
    builtin: true,
    content:
      '【多端与主题兼容】UI 改动需同时适配桌面端、iPad 与手机触控屏，避免横向溢出或按钮挤压，并使用项目 CSS 主题变量保证亮色与暗色模式下的清晰对比度。',
  },
  {
    id: 'builtin-edge-cases',
    title: '边界异常兜底',
    summary: '覆盖空态、超时、并发与友好中文提示',
    category: '健壮',
    color: 'orange',
    builtin: true,
    content:
      '【异常处理】充分考虑空数据、网络中断、并发操作和非法输入等边界情况，确保加载态、禁用态与清晰的中文错误提示完整可用，不出现未捕获异常或页面白屏。',
  },
];

function loadPromptLibrary(): PromptTemplateItem[] {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return DEFAULT_PROMPT_TEMPLATES;
    const parsed = JSON.parse(raw);
    if (Array.isArray(parsed) && parsed.length > 0) {
      return parsed;
    }
  } catch {
    // ignore corrupted storage
  }
  return DEFAULT_PROMPT_TEMPLATES;
}

function savePromptLibrary(list: PromptTemplateItem[]) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(list));
  } catch {
    // ignore quota error
  }
}

export interface PromptLibraryPickerProps {
  onInsert: (item: PromptTemplateItem) => void;
}

export const PromptLibraryPicker: React.FC<PromptLibraryPickerProps> = ({ onInsert }) => {
  const [templates, setTemplates] = useState<PromptTemplateItem[]>(() => loadPromptLibrary());
  const [managerOpen, setManagerOpen] = useState(false);
  const [searchKw, setSearchKw] = useState('');

  const [editModalOpen, setEditModalOpen] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [fTitle, setFTitle] = useState('');
  const [fSummary, setFSummary] = useState('');
  const [fCategory, setFCategory] = useState('自定义');
  const [fContent, setFContent] = useState('');

  const updateTemplates = (next: PromptTemplateItem[]) => {
    setTemplates(next);
    savePromptLibrary(next);
  };

  const filtered = useMemo(() => {
    const kw = searchKw.trim().toLowerCase();
    if (!kw) return templates;
    return templates.filter(
      (t) =>
        t.title.toLowerCase().includes(kw) ||
        t.summary.toLowerCase().includes(kw) ||
        t.category.toLowerCase().includes(kw) ||
        t.content.toLowerCase().includes(kw)
    );
  }, [templates, searchKw]);

  const openCreatePrompt = () => {
    setEditingId(null);
    setFTitle('');
    setFSummary('');
    setFCategory('自定义');
    setFContent('');
    setEditModalOpen(true);
  };

  const openEditPrompt = (item: PromptTemplateItem) => {
    setEditingId(item.id);
    setFTitle(item.title);
    setFSummary(item.summary);
    setFCategory(item.category || '自定义');
    setFContent(item.content);
    setEditModalOpen(true);
  };

  const handleSavePrompt = () => {
    const title = fTitle.trim();
    const content = fContent.trim();
    if (!title) {
      message.warning('请填写提示词标题');
      return;
    }
    if (!content) {
      message.warning('请填写提示词详细内容');
      return;
    }
    const summary = fSummary.trim() || content.slice(0, 28);
    const color = CATEGORY_COLORS[fCategory] || 'geekblue';

    if (editingId) {
      const next = templates.map((t) =>
        t.id === editingId
          ? { ...t, title, summary, category: fCategory, color, content }
          : t
      );
      updateTemplates(next);
      message.success(`已更新提示词「${title}」`);
    } else {
      const newItem: PromptTemplateItem = {
        id: `custom-${Date.now()}`,
        title,
        summary,
        category: fCategory,
        color,
        content,
        builtin: false,
      };
      updateTemplates([newItem, ...templates]);
      message.success(`已添加提示词「${title}」`);
    }
    setEditModalOpen(false);
  };

  const handleDeletePrompt = (id: string) => {
    const next = templates.filter((t) => t.id !== id);
    updateTemplates(next);
    message.success('已删除提示词');
  };

  const handleResetDefaults = () => {
    updateTemplates(DEFAULT_PROMPT_TEMPLATES);
    message.success('已恢复默认提示词库');
  };

  return (
    <>
      <div
        style={{
          background: 'var(--bg-subtle)',
          border: '1px solid var(--border-secondary)',
          borderRadius: 8,
          padding: '8px 10px',
          marginBottom: 8,
        }}
      >
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 8,
            marginBottom: 6,
            flexWrap: 'wrap',
          }}
        >
          <Space size={6}>
            <BulbOutlined style={{ color: 'var(--color-primary)', fontSize: 13 }} />
            <span className="text-12 fw-500 text-primary">快捷提示词</span>
            <span className="text-12 text-tertiary">点击一键追加到需求说明</span>
          </Space>
          <Button
            size="small"
            type="link"
            icon={<SettingOutlined />}
            style={{ padding: 0, height: 'auto', fontSize: 12 }}
            onClick={() => setManagerOpen(true)}
          >
            管理提示词库 ({templates.length})
          </Button>
        </div>

        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
          {templates.slice(0, 8).map((item) => (
            <Tooltip
              key={item.id}
              title={
                <div style={{ maxWidth: 280 }}>
                  <div style={{ fontWeight: 600, marginBottom: 4 }}>
                    {item.title} · {item.summary}
                  </div>
                  <div style={{ fontSize: 12, opacity: 0.9 }}>{item.content}</div>
                </div>
              }
            >
              <Button
                size="small"
                style={{
                  borderRadius: 999,
                  fontSize: 12,
                  height: 26,
                  paddingInline: 10,
                }}
                onClick={() => onInsert(item)}
              >
                <span style={{ opacity: 0.7, marginRight: 4 }}>+</span>
                {item.title}
              </Button>
            </Tooltip>
          ))}
          <Button
            size="small"
            type="dashed"
            icon={<PlusOutlined />}
            style={{ borderRadius: 999, fontSize: 12, height: 26, paddingInline: 10 }}
            onClick={openCreatePrompt}
          >
            新增
          </Button>
        </div>
      </div>

      <Modal
        open={managerOpen}
        title="快捷提示词库"
        width={680}
        onCancel={() => setManagerOpen(false)}
        footer={
          <Space wrap>
            <Popconfirm
              title="恢复默认提示词库？"
              description="将重置为内置的 6 条精选提示词（自定义条目会被覆盖）。"
              okText="确认恢复"
              cancelText="取消"
              onConfirm={handleResetDefaults}
            >
              <Button icon={<RollbackOutlined />}>恢复默认</Button>
            </Popconfirm>
            <Button type="primary" onClick={() => setManagerOpen(false)}>
              完成
            </Button>
          </Space>
        }
      >
        <Space direction="vertical" size={12} style={{ width: '100%' }}>
          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              gap: 8,
              flexWrap: 'wrap',
            }}
          >
            <Input
              allowClear
              prefix={<SearchOutlined style={{ color: 'var(--text-tertiary)' }} />}
              placeholder="搜索标题、作用或详细内容..."
              value={searchKw}
              onChange={(e) => setSearchKw(e.target.value)}
              style={{ flex: 1, minWidth: 200 }}
            />
            <Button type="primary" icon={<PlusOutlined />} onClick={openCreatePrompt}>
              新建提示词
            </Button>
          </div>

          {filtered.length === 0 ? (
            <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="没有匹配的提示词" />
          ) : (
            <div
              style={{
                display: 'flex',
                flexDirection: 'column',
                gap: 8,
                maxHeight: 420,
                overflowY: 'auto',
                paddingRight: 2,
              }}
            >
              {filtered.map((item) => (
                <div
                  key={item.id}
                  style={{
                    border: '1px solid var(--border-secondary)',
                    background: 'var(--bg-subtle)',
                    borderRadius: 8,
                    padding: '10px 12px',
                    display: 'flex',
                    flexDirection: 'column',
                    gap: 6,
                  }}
                >
                  <div
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      gap: 8,
                      flexWrap: 'wrap',
                    }}
                  >
                    <Space size={6} wrap>
                      <Tag color={item.color} style={{ margin: 0 }}>
                        {item.category}
                      </Tag>
                      <span className="text-13 fw-600 text-primary">{item.title}</span>
                      <span className="text-12 text-secondary">— {item.summary}</span>
                    </Space>
                    <Space size={4}>
                      <Button
                        size="small"
                        type="primary"
                        ghost
                        icon={<ThunderboltOutlined />}
                        onClick={() => {
                          onInsert(item);
                          setManagerOpen(false);
                        }}
                      >
                        插入
                      </Button>
                      <Button
                        size="small"
                        type="text"
                        icon={<EditOutlined />}
                        onClick={() => openEditPrompt(item)}
                      />
                      <Popconfirm
                        title={`删除提示词「${item.title}」？`}
                        okText="删除"
                        cancelText="取消"
                        okButtonProps={{ danger: true }}
                        onConfirm={() => handleDeletePrompt(item.id)}
                      >
                        <Button size="small" type="text" danger icon={<DeleteOutlined />} />
                      </Popconfirm>
                    </Space>
                  </div>
                  <Typography.Paragraph
                    type="secondary"
                    style={{ margin: 0, fontSize: 12, whiteSpace: 'pre-wrap' }}
                  >
                    {item.content}
                  </Typography.Paragraph>
                </div>
              ))}
            </div>
          )}
        </Space>
      </Modal>

      <Modal
        open={editModalOpen}
        title={editingId ? '编辑快捷提示词' : '新建快捷提示词'}
        width={560}
        onCancel={() => setEditModalOpen(false)}
        onOk={handleSavePrompt}
        okText="保存提示词"
        cancelText="取消"
      >
        <Space direction="vertical" size={12} style={{ width: '100%' }}>
          <Space size={10} wrap style={{ width: '100%' }}>
            <div style={{ flex: 1, minWidth: 200 }}>
              <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                提示词标题
              </div>
              <Input
                value={fTitle}
                onChange={(e) => setFTitle(e.target.value)}
                placeholder="例如：性能压测、代码精简、UI 走查"
              />
            </div>
            <div style={{ width: 120 }}>
              <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                分类标签
              </div>
              <Select
                value={fCategory}
                style={{ width: '100%' }}
                onChange={(v) => setFCategory(v)}
                options={Object.keys(CATEGORY_COLORS).map((c) => ({ value: c, label: c }))}
              />
            </div>
          </Space>

          <div>
            <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
              作用简述（一句话说明这个提示词用来做什么）
            </div>
            <Input
              value={fSummary}
              onChange={(e) => setFSummary(e.target.value)}
              placeholder="例如：要求 AI 检查并发与内存泄漏并补充基准测试"
            />
          </div>

          <div>
            <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
              详细提示词内容（点击快捷按钮时会追加到任务需求正文中）
            </div>
            <Input.TextArea
              rows={5}
              value={fContent}
              onChange={(e) => setFContent(e.target.value)}
              placeholder="输入具体的执行约束、检查清单或质量要求..."
            />
          </div>
        </Space>
      </Modal>
    </>
  );
};

export function appendPromptToBody(currentBody: string, item: PromptTemplateItem): string {
  const block = `- **${item.title}**：${item.content}`;
  const trimmed = currentBody.trim();
  if (!trimmed) {
    return `${block}\n`;
  }
  if (trimmed.includes(item.content)) {
    return currentBody;
  }
  return `${trimmed}\n\n${block}\n`;
}
