import { useMemo, useState } from 'react';
import { Button, Input, Modal, Popconfirm, Select, Tag, Tooltip, message } from 'antd';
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
import { EmptyState } from '../../components/ui';
import styles from './workspaces.module.css';

export interface PromptTemplateItem {
  id: string;
  title: string;
  summary: string;
  category: string;
  color?: string;
  content: string;
  builtin?: boolean;
}

const STORAGE_KEY = 'mcp_box_task_prompt_library_v1';

const CATEGORIES = ['安全', '自检', '极致', '稳健', '体验', '健壮', '自定义'];

export const DEFAULT_PROMPT_TEMPLATES: PromptTemplateItem[] = [
  {
    id: 'builtin-security',
    title: '安全审计加固',
    summary: '检查注入、越权、路径穿越与敏感信息脱敏',
    category: '安全',
    builtin: true,
    content:
      '【安全要求】全面审查本次涉及的输入校验、权限边界、路径穿越、命令/SQL 注入及敏感信息脱敏；严禁硬编码密钥或在日志中输出明文凭据。',
  },
  {
    id: 'builtin-self-check',
    title: '全链路自检与回归',
    summary: '自动跑类型检查、单测、构建与冒烟验证',
    category: '自检',
    builtin: true,
    content:
      '【自检要求】修改完成后必须执行类型检查、单元测试、编译构建及核心流程自测；确认零报错后再标记待验收，并写明验证结果。',
  },
  {
    id: 'builtin-minimal',
    title: '最小改动原则',
    summary: '严控改动范围，不破坏既有功能与风格',
    category: '稳健',
    builtin: true,
    content:
      '【稳健约束】遵循最小改动原则：只修改与当前任务直接相关的文件与代码，不擅自重构无关模块或变更既有接口契约。',
  },
  {
    id: 'builtin-responsive',
    title: '移动与暗色兼容',
    summary: '兼顾桌面与手机触控以及亮暗色主题',
    category: '体验',
    builtin: true,
    content:
      '【多端与主题兼容】UI 改动需同时适配桌面端与手机触控屏，避免横向溢出，并使用设计系统 CSS 变量保证亮暗模式对比度。',
  },
  {
    id: 'builtin-edge-cases',
    title: '边界异常兜底',
    summary: '覆盖空态、超时、并发与中文提示',
    category: '健壮',
    builtin: true,
    content:
      '【异常处理】充分考虑空数据、网络中断、并发操作和非法输入等边界情况，确保加载态与清晰的中文错误提示完整可用。',
  },
];

function loadPromptLibrary(): PromptTemplateItem[] {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return DEFAULT_PROMPT_TEMPLATES;
    const parsed = JSON.parse(raw);
    if (Array.isArray(parsed) && parsed.length > 0) return parsed;
  } catch {
    // ignore
  }
  return DEFAULT_PROMPT_TEMPLATES;
}

function savePromptLibrary(list: PromptTemplateItem[]) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(list));
  } catch {
    // ignore
  }
}

export interface PromptLibraryPickerProps {
  onInsert: (item: PromptTemplateItem) => void;
}

export function PromptLibraryPicker({ onInsert }: PromptLibraryPickerProps) {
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
    if (!title || !content) {
      message.warning('请填写提示词标题与内容');
      return;
    }
    const summary = fSummary.trim() || content.slice(0, 28);
    if (editingId) {
      updateTemplates(
        templates.map((t) =>
          t.id === editingId ? { ...t, title, summary, category: fCategory, content } : t
        )
      );
    } else {
      updateTemplates([
        {
          id: `custom-${Date.now()}`,
          title,
          summary,
          category: fCategory,
          content,
          builtin: false,
        },
        ...templates,
      ]);
    }
    setEditModalOpen(false);
  };

  return (
    <>
      <div className="mb-subtle-box mb-stack-8">
        <div className="mb-row-between">
          <span className="mb-row mb-text-xs">
            <BulbOutlined className="mb-accent" />
            <span className="mb-fw-500">快捷提示词</span>
            <span className="mb-tertiary">点击追加到需求说明</span>
          </span>
          <Button
            size="small"
            type="link"
            icon={<SettingOutlined />}
            onClick={() => setManagerOpen(true)}
          >
            管理 ({templates.length})
          </Button>
        </div>

        <div className="mb-row-wrap">
          {templates.slice(0, 8).map((item) => (
            <Tooltip key={item.id} title={`${item.title}：${item.summary}`}>
              <Button size="small" onClick={() => onInsert(item)}>
                + {item.title}
              </Button>
            </Tooltip>
          ))}
          <Button size="small" type="dashed" icon={<PlusOutlined />} onClick={openCreatePrompt}>
            新增
          </Button>
        </div>
      </div>

      <Modal
        open={managerOpen}
        title="快捷提示词库"
        width={640}
        onCancel={() => setManagerOpen(false)}
        footer={
          <div className="mb-row-between">
            <Popconfirm
              title="恢复默认提示词库？"
              okText="确认恢复"
              cancelText="取消"
              onConfirm={() => {
                updateTemplates(DEFAULT_PROMPT_TEMPLATES);
                message.success('已恢复默认提示词库');
              }}
            >
              <Button icon={<RollbackOutlined />}>恢复默认</Button>
            </Popconfirm>
            <Button type="primary" onClick={() => setManagerOpen(false)}>
              完成
            </Button>
          </div>
        }
      >
        <div className="mb-stack-12">
          <div className="mb-row-between">
            <Input
              allowClear
              prefix={<SearchOutlined className="mb-tertiary" />}
              placeholder="搜索标题或内容…"
              value={searchKw}
              onChange={(e) => setSearchKw(e.target.value)}
            />
            <Button icon={<PlusOutlined />} onClick={openCreatePrompt}>
              新建
            </Button>
          </div>

          {filtered.length === 0 ? (
            <EmptyState title="没有匹配的提示词" />
          ) : (
            <div className="mb-stack-8">
              {filtered.map((item) => (
                <div key={item.id} className="mb-subtle-box mb-stack-4">
                  <div className="mb-row-between">
                    <div className="mb-row-wrap">
                      <Tag>{item.category}</Tag>
                      <span className="mb-text-sm mb-fw-600">{item.title}</span>
                      <span className="mb-text-xs mb-muted">{item.summary}</span>
                    </div>
                    <div className="mb-row">
                      <Button
                        size="small"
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
                        title={`删除「${item.title}」？`}
                        okText="删除"
                        cancelText="取消"
                        okButtonProps={{ danger: true }}
                        onConfirm={() =>
                          updateTemplates(templates.filter((t) => t.id !== item.id))
                        }
                      >
                        <Button size="small" type="text" danger icon={<DeleteOutlined />} />
                      </Popconfirm>
                    </div>
                  </div>
                  <div className="mb-text-xs mb-muted">{item.content}</div>
                </div>
              ))}
            </div>
          )}
        </div>
      </Modal>

      <Modal
        open={editModalOpen}
        title={editingId ? '编辑提示词' : '新建提示词'}
        width={540}
        onCancel={() => setEditModalOpen(false)}
        onOk={handleSavePrompt}
        okText="保存"
        cancelText="取消"
      >
        <div className="mb-stack-12">
          <div className="mb-row-wrap">
            <div className="mb-stack-4">
              <span className="mb-text-xs mb-muted">提示词标题</span>
              <Input value={fTitle} onChange={(e) => setFTitle(e.target.value)} />
            </div>
            <div className="mb-stack-4">
              <span className="mb-text-xs mb-muted">分类</span>
              <Select
                className={styles.filterSelect}
                value={fCategory}
                onChange={setFCategory}
                options={CATEGORIES.map((c) => ({ value: c, label: c }))}
              />
            </div>
          </div>
          <div className="mb-stack-4">
            <span className="mb-text-xs mb-muted">作用简述</span>
            <Input value={fSummary} onChange={(e) => setFSummary(e.target.value)} />
          </div>
          <div className="mb-stack-4">
            <span className="mb-text-xs mb-muted">详细提示词内容</span>
            <Input.TextArea
              rows={5}
              value={fContent}
              onChange={(e) => setFContent(e.target.value)}
            />
          </div>
        </div>
      </Modal>
    </>
  );
}

export function appendPromptToBody(currentBody: string, item: PromptTemplateItem): string {
  const block = `- **${item.title}**：${item.content}`;
  const trimmed = currentBody.trim();
  if (!trimmed) return `${block}\n`;
  if (trimmed.includes(item.content)) return currentBody;
  return `${trimmed}\n\n${block}\n`;
}
