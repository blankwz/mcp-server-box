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

export function ToolGroupsAndPinsSection() {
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
      setTamperedCount(pRes.tampered_count || 0);
      setBudgets(bRes);
    } catch {
      // ignore initial error
    }
  }, []);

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
        message.success('工具分组已更新');
      } else {
        await apiFetch('/api/admin/tool-groups', {
          method: 'POST',
          body: JSON.stringify(vals),
        });
        message.success('虚拟工具分组已创建');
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
      message.success('已删除分组');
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
      message.success('已移除钉扎记录');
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
        title="虚拟工具分组端点（3 元工具懒加载）"
        description="按场景拆分独立 MCP 端点（如 /mcp/g/dev）。开启懒加载后仅暴露 3 个元工具以节省上下文 Token。"
        actions={
          <Button size="small" icon={<PlusOutlined />} onClick={openCreate}>
            新建分组端点
          </Button>
        }
      >
        <div className={styles.guardPanel}>
          <Banner tone="info">
            <strong>3 步用法：</strong>
            1. 选一个下方常用模板（或新建分组），圈出想给 AI 用的工具；2. 点「复制端点地址」或「复制 JSON」；3. 在 Cursor / Claude / Gemini 里把原来的 <code>/mcp</code> 换成 <code>/mcp/g/分组ID</code>，即可只暴露这组精简工具（大幅省 Token）。
          </Banner>

          <div className="mb-row-wrap">
            <span className="mb-text-xs mb-muted">快速套用场景模板：</span>
            <Button
              size="small"
              onClick={() =>
                applyPresetAndCreate({
                  id: 'dev',
                  name: '纯代码开发组',
                  description: '只开放文件读写、搜索、命令执行与任务管理，屏蔽桌面控制与运维工具',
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
                  description: '只开放代码阅读与搜索工具，适合安全审阅与问答',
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
                  description: '只开放系统状态、进程、端口与网络探测工具',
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
                  全局工具上下文预算：{budgets.total_available_tools} 个可用工具 · 约{' '}
                  {budgets.total_estimated_tokens.toLocaleString()} tokens
                </span>
                <StatusChip tone={budgetTone(budgets.total_budget_level)}>
                  {budgets.total_budget_level === 'heavy'
                    ? '偏高（建议按分组/Profile 裁剪）'
                    : budgets.total_budget_level === 'warn'
                      ? '中等'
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
              title="暂无虚拟工具分组"
              description="点击右上角「新建分组端点」按需向不同 AI 暴露精简工具子集。"
              action={<Button onClick={openCreate}>新建分组端点</Button>}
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
                            3 元工具懒加载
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
                        包含：{g.included_tools.length ? g.included_tools.join(', ') : '全部已授权工具'}
                        {g.excluded_tools.length > 0
                          ? ` · 排除：${g.excluded_tools.join(', ')}`
                          : ''}
                      </div>
                    </div>

                    <div className="mb-row">
                      <Button
                        size="small"
                        type="primary"
                        ghost
                        icon={<CopyOutlined />}
                        onClick={() => copyEndpoint(g.id)}
                      >
                        复制端点地址
                      </Button>
                      <Button size="small" onClick={() => copyEndpointJson(g)}>
                        复制 JSON
                      </Button>
                      <Button size="small" icon={<EditOutlined />} onClick={() => openEdit(g)}>
                        编辑
                      </Button>
                      <Popconfirm
                        title={`确定删除虚拟分组「${g.name}」吗？`}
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
        title="外部工具防篡改钉扎（SHA-256 Tool Pinning）"
        description="首次加载外部插件或上游 MCP 工具时自动记录 SHA-256 哈希；若描述被静默篡改将自动隔离。"
        actions={
          <div className="mb-row">
            {tamperedCount > 0 && <StatusChip tone="danger">{tamperedCount} 项异常</StatusChip>}
            <Button size="small" icon={<ReloadOutlined />} onClick={() => void load()}>
              刷新
            </Button>
          </div>
        }
      >
        <div className={styles.guardPanel}>
          {pins.length === 0 ? (
            <EmptyState
              title="暂无外部或上游工具钉扎记录"
              description="连接外部插件或上游 MCP 后会自动建立基准哈希。"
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
                        {p.source === 'plugin' ? 'Magpie 插件' : '上游 MCP'}
                      </StatusChip>
                      <StatusChip tone={p.tampered ? 'danger' : 'success'} dot>
                        {p.tampered ? '检测到静默篡改 · 已隔离' : '哈希校验正常'}
                      </StatusChip>
                      <span className="mb-mono mb-text-xs mb-tertiary">
                        sha256:{p.sha256.slice(0, 12)}
                      </span>
                    </div>

                    <div className="mb-row">
                      {p.tampered && (
                        <Button
                          size="small"
                          icon={<CheckOutlined />}
                          onClick={() => void handleApprovePin(p.key)}
                        >
                          信任新版本
                        </Button>
                      )}
                      <Popconfirm
                        title="移除此钉扎记录？下次加载将重新建立基准哈希。"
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
                          描述变更对比（请确认无 Prompt Injection 后再信任）：
                        </div>
                        <div className="mb-text-xs">
                          <strong>原钉扎描述：</strong> {p.description || '(空)'}
                        </div>
                        <div className="mb-text-xs">
                          <strong>新检测描述：</strong> {p.detected_description || '(空)'}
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
        title={editingId ? `编辑虚拟工具分组 (${editingId})` : '新建虚拟工具分组端点'}
        open={modalOpen}
        onCancel={() => setModalOpen(false)}
        onOk={() => void handleSaveGroup()}
        confirmLoading={saving}
        destroyOnClose
      >
        <Form form={form} layout="vertical">
          <Form.Item
            name="id"
            label="分组 ID（URL 路径：/mcp/g/{id}）"
            rules={[{ required: true, message: '请输入分组 ID（如 dev、ops）' }]}
          >
            <Input disabled={!!editingId} placeholder="例如 dev 或 readonly-ops" />
          </Form.Item>
          <Form.Item name="name" label="显示名称" rules={[{ required: true }]}>
            <Input placeholder="例如 日常研发精简组" />
          </Form.Item>
          <Form.Item name="description" label="说明">
            <Input placeholder="可选描述" />
          </Form.Item>
          <Form.Item
            name="included_tools"
            label="包含工具（留空=全部已授权工具，支持前缀通配如 fs_*）"
          >
            <Select
              mode="tags"
              options={SUGGESTED_PATTERNS.map((p) => ({ label: p, value: p }))}
              placeholder="例如 fs_*, task_*"
            />
          </Form.Item>
          <Form.Item
            name="excluded_tools"
            label="排除工具（排除永远优先，支持前缀通配）"
          >
            <Select
              mode="tags"
              options={SUGGESTED_PATTERNS.map((p) => ({ label: p, value: p }))}
              placeholder="例如 desktop_*, fs_delete"
            />
          </Form.Item>
          <div className="mb-row-wrap">
            <Form.Item name="enabled" label="启用分组" valuePropName="checked">
              <Switch />
            </Form.Item>
            <Form.Item
              name="lazy_mode"
              label="开启 3 元工具懒加载（省 Token）"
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
