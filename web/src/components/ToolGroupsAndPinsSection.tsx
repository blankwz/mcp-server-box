import { useCallback, useEffect, useState } from 'react';
import { Button, Form, Input, Modal, Popconfirm, Select, Switch, message } from 'antd';
import {
  CheckOutlined,
  CopyOutlined,
  DeleteOutlined,
  EditOutlined,
  PlusOutlined,
  ReloadOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../api';
import styles from '../pages/tools/tools.module.css';
import { Banner, EmptyState, Section, StatusChip } from './ui';

export interface ToolGroupItem {
  id: string;
  name: string;
  description: string;
  enabled: boolean;
  included_tools: string[];
  excluded_tools: string[];
  lazy_mode: boolean;
}

export interface ToolPinItem {
  key: string;
  source: string;
  tool_name: string;
  sha256: string;
  description: string;
  pinned_at: string;
  tampered: boolean;
  detected_sha256?: string | null;
  detected_description?: string | null;
  detected_at?: string | null;
}

const SUGGESTED_PATTERNS = [
  'fs_*',
  'task_*',
  'worktree_*',
  'shell_exec',
  'proc_*',
  'term_*',
  'desktop_*',
  'env_*',
  'sys_*',
];

export interface ToolGroupBudget {
  id: string;
  name: string;
  lazy_mode: boolean;
  tool_count: number;
  eager_schema_bytes: number;
  eager_estimated_tokens: number;
  effective_tool_count: number;
  effective_estimated_tokens: number;
  saved_pct: number;
  budget_level: 'healthy' | 'warn' | 'heavy';
}

export interface ProfileBudget {
  profile: string;
  tool_count: number;
  schema_bytes: number;
  estimated_tokens: number;
  budget_level: 'healthy' | 'warn' | 'heavy';
}

interface BudgetsResponse {
  total_available_tools: number;
  total_estimated_tokens: number;
  total_budget_level: 'healthy' | 'warn' | 'heavy';
  groups: ToolGroupBudget[];
  profiles: ProfileBudget[];
}

function budgetTone(level?: string): 'success' | 'warning' | 'danger' {
  if (level === 'heavy') return 'danger';
  if (level === 'warn') return 'warning';
  return 'success';
}

export interface ToolGroupsAndPinsSectionProps {
  onTamperedCountChange?: (count: number) => void;
}

export function ToolGroupsAndPinsSection({
  onTamperedCountChange,
}: ToolGroupsAndPinsSectionProps = {}) {
  const [groups, setGroups] = useState<ToolGroupItem[]>([]);
  const [budgets, setBudgets] = useState<BudgetsResponse | null>(null);
  const [pins, setPins] = useState<ToolPinItem[]>([]);
  const [tamperedCount, setTamperedCount] = useState(0);
  const [modalOpen, setModalOpen] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [form] = Form.useForm();

  const load = useCallback(async () => {
    try {
      const [gList, pRes, bRes] = await Promise.all([
        apiFetch<ToolGroupItem[]>('/api/admin/tool-groups'),
        apiFetch<{ pins: ToolPinItem[]; tampered_count: number }>('/api/admin/security/tool-pins'),
        apiFetch<BudgetsResponse>('/api/admin/tool-groups/budgets').catch(() => null),
      ]);
      setGroups(gList || []);
      setPins(pRes.pins || []);
      const nextTampered = pRes.tampered_count || 0;
      setTamperedCount(nextTampered);
      onTamperedCountChange?.(nextTampered);
      setBudgets(bRes);
    } catch {
      // ignore initial error
    }
  }, [onTamperedCountChange]);

  useEffect(() => {
    void load();
  }, [load]);

  const openCreate = () => {
    setEditingId(null);
    form.setFieldsValue({
      id: '',
      name: '',
      description: '',
      enabled: true,
      included_tools: [],
      excluded_tools: [],
      lazy_mode: true,
    });
    setModalOpen(true);
  };

  const openEdit = (g: ToolGroupItem) => {
    setEditingId(g.id);
    form.setFieldsValue(g);
    setModalOpen(true);
  };

  const handleSaveGroup = async () => {
    try {
      const vals = await form.validateFields();
      setSaving(true);
      if (editingId) {
        await apiFetch(`/api/admin/tool-groups/${encodeURIComponent(editingId)}`, {
          method: 'PUT',
          body: JSON.stringify(vals),
        });
        message.success('工具场景包已更新');
      } else {
        await apiFetch('/api/admin/tool-groups', {
          method: 'POST',
          body: JSON.stringify(vals),
        });
        message.success('工具场景包已创建');
      }
      setModalOpen(false);
      await load();
    } catch (e: unknown) {
      if (e instanceof Error && e.message) message.error(e.message);
    } finally {
      setSaving(false);
    }
  };

  const handleDeleteGroup = async (id: string) => {
    try {
      await apiFetch(`/api/admin/tool-groups/${encodeURIComponent(id)}`, { method: 'DELETE' });
      message.success('已删除场景包');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '删除失败');
    }
  };

  const handleApprovePin = async (key: string) => {
    try {
      await apiFetch('/api/admin/security/tool-pins/approve', {
        method: 'POST',
        body: JSON.stringify({ key }),
      });
      message.success('已信任新版本并解除隔离');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '操作失败');
    }
  };

  const handleRemovePin = async (key: string) => {
    try {
      await apiFetch('/api/admin/security/tool-pins/remove', {
        method: 'POST',
        body: JSON.stringify({ key }),
      });
      message.success('已移除记录，下次加载将重新建立校验指纹');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '移除失败');
    }
  };

  const copyEndpoint = (id: string) => {
    const url = `${window.location.origin}/mcp/g/${id}`;
    void navigator.clipboard?.writeText(url);
    message.success(`已复制专属端点地址：${url}（在 AI 客户端里把 /mcp 替换成这个地址即可）`);
  };

  const copyEndpointJson = (g: ToolGroupItem) => {
    const url = `${window.location.origin}/mcp/g/${g.id}`;
    const snippet = JSON.stringify(
      {
        mcpServers: {
          [`mcp-box-${g.id}`]: {
            url,
            headers: {
              Authorization: 'Bearer <替换为你的密钥>',
            },
          },
        },
      },
      null,
      2
    );
    void navigator.clipboard?.writeText(snippet);
    message.success(`已复制「${g.name}」的 MCP JSON 配置`);
  };

  const applyPresetAndCreate = (preset: {
    id: string;
    name: string;
    description: string;
    included_tools: string[];
  }) => {
    setEditingId(null);
    form.setFieldsValue({
      ...preset,
      enabled: true,
      excluded_tools: [],
      lazy_mode: true,
    });
    setModalOpen(true);
  };

  return (
    <div className="mb-stack-24">
      <Section
        title="工具场景裁剪包（给 AI 减负省 Token）"
        description="「三档权限方案」管的是安全底线（最高允许做什么）；这里的「工具场景包」用来在已允许的工具里只挑出当前需要的几个展示给 AI，节省上下文并减少小模型选错工具。"
        actions={
          <Button size="small" type="primary" icon={<PlusOutlined />} onClick={openCreate}>
            新建场景裁剪包
          </Button>
        }
      >
        <div className={styles.guardPanel}>
          <Banner tone="info">
            <strong>两步即可生效（无需改客户端网址）：</strong>
            ① 点下方模板创建一个场景包 → ② 去 <strong>「AI 授权」点开对应 AI 连接 → 选择该「工具场景包」</strong> 即可。只有当你想把同一个客户端拆成多个入口时，才需要复制专属地址 <code>/mcp/g/分组ID</code>。
          </Banner>

          <div className="mb-row-wrap">
            <span className="mb-text-xs mb-muted">一键套用常用模板：</span>
            <Button
              size="small"
              onClick={() =>
                applyPresetAndCreate({
                  id: 'dev',
                  name: '纯代码开发组',
                  description: '只向 AI 展示文件读写、搜索、命令执行与任务工具，隐藏桌面与运维工具',
                  included_tools: ['fs_*', 'shell_exec', 'task_*', 'worktree_*'],
                })
              }
            >
              + 纯代码开发组
            </Button>
            <Button
              size="small"
              onClick={() =>
                applyPresetAndCreate({
                  id: 'review',
                  name: '只读审阅组',
                  description: '只展示代码阅读与全文搜索工具，适合轻量代码审查与问答',
                  included_tools: ['fs_tree', 'fs_read', 'fs_read_batch', 'fs_search', 'fs_find_files'],
                })
              }
            >
              + 只读审阅组
            </Button>
            <Button
              size="small"
              onClick={() =>
                applyPresetAndCreate({
                  id: 'ops',
                  name: '本机运维巡检组',
                  description: '只展示系统状态、进程、端口与网络连通探测工具',
                  included_tools: ['sys_*', 'env_*', 'net_probe', 'local_http_probe'],
                })
              }
            >
              + 本机运维巡检组
            </Button>
          </div>

          {budgets && (
            <div className="mb-subtle-box mb-stack-8">
              <div className="mb-row-between">
                <span className="mb-text-xs mb-fw-600">
                  当前全量工具上下文体积：{budgets.total_available_tools} 个可用工具 · 约占用{' '}
                  {budgets.total_estimated_tokens.toLocaleString()} tokens
                </span>
                <StatusChip tone={budgetTone(budgets.total_budget_level)}>
                  {budgets.total_budget_level === 'heavy'
                    ? '工具较多（建议用场景包裁剪）'
                    : budgets.total_budget_level === 'warn'
                      ? '体积适中'
                      : '精简健康'}
                </StatusChip>
              </div>
              <div className="mb-row-wrap">
                {budgets.profiles.map((p) => (
                  <StatusChip key={p.profile} tone={budgetTone(p.budget_level)}>
                    {p.profile}: {p.tool_count} 工具 · ~{p.estimated_tokens.toLocaleString()} tok
                  </StatusChip>
                ))}
              </div>
            </div>
          )}

          {groups.length === 0 ? (
            <EmptyState
              title="暂未创建自定义场景裁剪包"
              description="大多数主力大模型无需裁剪；如连接较多插件或想进一步省 Token，可点击上方模板快速创建。"
              action={<Button onClick={openCreate}>新建场景裁剪包</Button>}
            />
          ) : (
            <div className="mb-stack-8">
              {groups.map((g) => (
                <div key={g.id} className={styles.pinRow}>
                  <div className="mb-row-between">
                    <div className="mb-stack-4">
                      <div className="mb-row-wrap">
                        <span className="mb-text-md mb-fw-600">{g.name}</span>
                        <StatusChip tone={g.enabled ? 'success' : 'neutral'} dot>
                          {g.enabled ? '已启用' : '已停用'}
                        </StatusChip>
                        <StatusChip tone="neutral">/mcp/g/{g.id}</StatusChip>
                        {g.lazy_mode && (
                          <StatusChip tone="accent" icon={<ThunderboltOutlined />}>
                            按需懒加载（省 Token）
                          </StatusChip>
                        )}
                        {(() => {
                          const gb = budgets?.groups.find((x) => x.id === g.id);
                          if (!gb) return null;
                          return (
                            <StatusChip tone={budgetTone(gb.budget_level)}>
                              {gb.tool_count} 工具 · ~{gb.effective_estimated_tokens.toLocaleString()}{' '}
                              tok{gb.saved_pct > 0 ? `（省 ${gb.saved_pct}%）` : ''}
                            </StatusChip>
                          );
                        })()}
                      </div>
                      {g.description && <div className="mb-text-xs mb-muted">{g.description}</div>}
                      <div className="mb-text-xs mb-muted">
                        保留：{g.included_tools.length ? g.included_tools.join(', ') : '全部已授权工具'}
                        {g.excluded_tools.length > 0
                          ? ` · 隐藏：${g.excluded_tools.join(', ')}`
                          : ''}
                      </div>
                    </div>

                    <div className="mb-row">
                      <Button
                        size="small"
                        icon={<CopyOutlined />}
                        onClick={() => copyEndpoint(g.id)}
                      >
                        复制专属地址
                      </Button>
                      <Button size="small" onClick={() => copyEndpointJson(g)}>
                        复制 JSON
                      </Button>
                      <Button size="small" icon={<EditOutlined />} onClick={() => openEdit(g)}>
                        编辑
                      </Button>
                      <Popconfirm
                        title={`确定删除场景裁剪包「${g.name}」吗？`}
                        onConfirm={() => void handleDeleteGroup(g.id)}
                      >
                        <Button size="small" danger icon={<DeleteOutlined />} />
                      </Popconfirm>
                    </div>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      </Section>

      <Section
        title="外部工具防篡改保护（自动校验指纹）"
        description="首次接入外部插件或外部 MCP 工具时，系统会自动记录其描述指纹（SHA-256）。一旦外部工具暗中修改描述（例如夹带恶意指令），会自动隔离并在此提醒你确认。"
        actions={
          <div className="mb-row">
            {tamperedCount > 0 && <StatusChip tone="danger">{tamperedCount} 项疑似篡改</StatusChip>}
            <Button size="small" icon={<ReloadOutlined />} onClick={() => void load()}>
              重新检查
            </Button>
          </div>
        }
      >
        <div className={styles.guardPanel}>
          {pins.length === 0 ? (
            <EmptyState
              title="暂无外部工具校验记录"
              description="无需手动设置；当你启用外部插件或添加外部 MCP 后，系统会自动建立防篡改保护基准。"
            />
          ) : (
            <div className="mb-stack-8">
              {pins.map((p) => (
                <div
                  key={p.key}
                  className={
                    p.tampered ? `${styles.pinRow} ${styles.pinRowTampered}` : styles.pinRow
                  }
                >
                  <div className="mb-row-between">
                    <div className="mb-row-wrap">
                      <code className="mb-mono mb-text-xs mb-fw-500">{p.tool_name}</code>
                      <StatusChip tone="neutral">
                        {p.source === 'plugin' ? '扩展插件' : '外部 MCP'}
                      </StatusChip>
                      <StatusChip tone={p.tampered ? 'danger' : 'success'} dot>
                        {p.tampered ? '检测到描述变动 · 已自动隔离' : '指纹校验正常'}
                      </StatusChip>
                      <span className="mb-mono mb-text-xs mb-tertiary">
                        sha256:{p.sha256.slice(0, 12)}
                      </span>
                    </div>

                    <div className="mb-row">
                      {p.tampered && (
                        <Button
                          size="small"
                          type="primary"
                          icon={<CheckOutlined />}
                          onClick={() => void handleApprovePin(p.key)}
                        >
                          确认安全并放行
                        </Button>
                      )}
                      <Popconfirm
                        title="移除此校验记录？下次加载将把新描述作为新的安全基准。"
                        onConfirm={() => void handleRemovePin(p.key)}
                      >
                        <Button size="small" danger icon={<DeleteOutlined />} />
                      </Popconfirm>
                    </div>
                  </div>

                  {p.tampered && (
                    <Banner tone="danger">
                      <div className="mb-stack-4">
                        <div className="mb-text-xs mb-fw-600">
                          工具描述发生变更（请确认没有隐藏的恶意提示词后再放行）：
                        </div>
                        <div className="mb-text-xs">
                          <strong>原安全描述：</strong> {p.description || '(空)'}
                        </div>
                        <div className="mb-text-xs">
                          <strong>当前新描述：</strong> {p.detected_description || '(空)'}
                        </div>
                      </div>
                    </Banner>
                  )}
                </div>
              ))}
            </div>
          )}
        </div>
      </Section>

      <Modal
        title={editingId ? `编辑工具场景包 (${editingId})` : '新建工具场景裁剪包'}
        open={modalOpen}
        onCancel={() => setModalOpen(false)}
        onOk={() => void handleSaveGroup()}
        confirmLoading={saving}
        destroyOnClose
      >
        <Form form={form} layout="vertical">
          <Form.Item
            name="id"
            label="英文标识 ID（可选专属路径：/mcp/g/{id}）"
            rules={[{ required: true, message: '请输入简短英文标识（如 dev、ops）' }]}
          >
            <Input disabled={!!editingId} placeholder="例如 dev 或 review" />
          </Form.Item>
          <Form.Item name="name" label="场景包名称" rules={[{ required: true, message: '请输入名称' }]}>
            <Input placeholder="例如 日常写代码精简包" />
          </Form.Item>
          <Form.Item name="description" label="用途说明（可选）">
            <Input placeholder="一句话说明适合给哪个 AI 用" />
          </Form.Item>
          <Form.Item
            name="included_tools"
            label="仅保留哪些工具？（留空表示保留全部已授权工具；支持前缀通配如 fs_*）"
          >
            <Select
              mode="tags"
              options={SUGGESTED_PATTERNS.map((p) => ({ label: p, value: p }))}
              placeholder="例如 fs_*, shell_exec, task_*"
            />
          </Form.Item>
          <Form.Item
            name="excluded_tools"
            label="明确隐藏哪些工具？（隐藏优先于保留，支持前缀通配）"
          >
            <Select
              mode="tags"
              options={SUGGESTED_PATTERNS.map((p) => ({ label: p, value: p }))}
              placeholder="例如 desktop_*, fs_delete"
            />
          </Form.Item>
          <div className="mb-row-wrap">
            <Form.Item name="enabled" label="启用此场景包" valuePropName="checked">
              <Switch />
            </Form.Item>
            <Form.Item
              name="lazy_mode"
              label="启用按需懒加载（大幅节省上下文 Token）"
              valuePropName="checked"
            >
              <Switch />
            </Form.Item>
          </div>
        </Form>
      </Modal>
    </div>
  );
}
