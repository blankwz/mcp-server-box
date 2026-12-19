import React, { useCallback, useEffect, useState } from 'react';
import {
  Alert,
  Badge,
  Button,
  Card,
  Empty,
  Form,
  Input,
  Modal,
  Popconfirm,
  Select,
  Space,
  Switch,
  Tag,
  Typography,
  message,
} from 'antd';
import {
  ApiOutlined,
  CheckOutlined,
  CopyOutlined,
  DeleteOutlined,
  EditOutlined,
  LockOutlined,
  PlusOutlined,
  ReloadOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../api';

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

export const ToolGroupsAndPinsSection: React.FC = () => {
  const [groups, setGroups] = useState<ToolGroupItem[]>([]);
  const [pins, setPins] = useState<ToolPinItem[]>([]);
  const [tamperedCount, setTamperedCount] = useState(0);
  const [modalOpen, setModalOpen] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [form] = Form.useForm();

  const load = useCallback(async () => {
    try {
      const [gList, pRes] = await Promise.all([
        apiFetch<ToolGroupItem[]>('/api/admin/tool-groups'),
        apiFetch<{ pins: ToolPinItem[]; tampered_count: number }>('/api/admin/security/tool-pins'),
      ]);
      setGroups(gList || []);
      setPins(pRes.pins || []);
      setTamperedCount(pRes.tampered_count || 0);
    } catch {
      // ignore initial error
    }
  }, []);

  useEffect(() => {
    load();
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
      load();
    } catch (e: any) {
      if (e?.message) message.error(e.message);
    } finally {
      setSaving(false);
    }
  };

  const handleDeleteGroup = async (id: string) => {
    try {
      await apiFetch(`/api/admin/tool-groups/${encodeURIComponent(id)}`, { method: 'DELETE' });
      message.success('已删除分组');
      load();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleApprovePin = async (key: string) => {
    try {
      await apiFetch('/api/admin/security/tool-pins/approve', {
        method: 'POST',
        body: JSON.stringify({ key }),
      });
      message.success('已信任新版本并解除隔离');
      load();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleRemovePin = async (key: string) => {
    try {
      await apiFetch('/api/admin/security/tool-pins/remove', {
        method: 'POST',
        body: JSON.stringify({ key }),
      });
      message.success('已移除钉扎记录');
      load();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const copyEndpoint = (id: string) => {
    const url = `${window.location.origin}/mcp/g/${id}`;
    navigator.clipboard?.writeText(url);
    message.success(`已复制虚拟端点：${url}`);
  };

  return (
    <Space direction="vertical" size={16} style={{ width: '100%' }}>
      <Card
        size="small"
        title={
          <Space size={8}>
            <ApiOutlined />
            <span>虚拟工具分组端点（Tool Groups · 3 元工具懒加载）</span>
          </Space>
        }
        extra={
          <Button type="primary" size="small" icon={<PlusOutlined />} onClick={openCreate}>
            新建分组端点
          </Button>
        }
      >
        <div className="text-12 text-secondary" style={{ marginBottom: 12 }}>
          按场景拆分独立 MCP 端点（如 <code>/mcp/g/dev</code>），支持通配符过滤（排除优先）。开启「懒加载模式」后仅向 AI 暴露 <code>mcp_tool_list</code> / <code>mcp_tool_schema</code> / <code>mcp_tool_invoke</code> 三个元工具，可大幅节省上下文 Token。
        </div>
        {groups.length === 0 ? (
          <Empty
            image={Empty.PRESENTED_IMAGE_SIMPLE}
            description="暂无虚拟工具分组，点击右上角「新建分组端点」按需暴露工具子集"
          />
        ) : (
          <Space direction="vertical" size={10} style={{ width: '100%' }}>
            {groups.map((g) => (
              <div
                key={g.id}
                style={{
                  padding: '10px 12px',
                  borderRadius: 8,
                  border: '1px solid var(--border-subtle, #f0f0f0)',
                  display: 'flex',
                  justifyContent: 'space-between',
                  alignItems: 'center',
                  gap: 12,
                  flexWrap: 'wrap',
                }}
              >
                <Space direction="vertical" size={4}>
                  <Space size={6} wrap>
                    <strong>{g.name}</strong>
                    <Tag color={g.enabled ? 'green' : 'default'}>
                      {g.enabled ? '已启用' : '已停用'}
                    </Tag>
                    <Tag color="blue" style={{ fontFamily: 'monospace' }}>
                      /mcp/g/{g.id}
                    </Tag>
                    {g.lazy_mode && (
                      <Tag color="purple" icon={<ThunderboltOutlined />}>
                        3 元工具懒加载
                      </Tag>
                    )}
                  </Space>
                  {g.description && <div className="text-12 text-secondary">{g.description}</div>}
                  <Space size={6} wrap className="text-12 text-secondary">
                    <span>
                      包含：{g.included_tools.length ? g.included_tools.join(', ') : '全部已授权工具'}
                    </span>
                    {g.excluded_tools.length > 0 && (
                      <span>· 排除：{g.excluded_tools.join(', ')}</span>
                    )}
                  </Space>
                </Space>
                <Space size={6}>
                  <Button size="small" icon={<CopyOutlined />} onClick={() => copyEndpoint(g.id)}>
                    复制端点
                  </Button>
                  <Button size="small" icon={<EditOutlined />} onClick={() => openEdit(g)}>
                    编辑
                  </Button>
                  <Popconfirm
                    title={`确定删除虚拟分组「${g.name}」吗？`}
                    onConfirm={() => handleDeleteGroup(g.id)}
                  >
                    <Button size="small" danger icon={<DeleteOutlined />} />
                  </Popconfirm>
                </Space>
              </div>
            ))}
          </Space>
        )}
      </Card>

      <Card
        size="small"
        title={
          <Space size={8}>
            <LockOutlined />
            <span>外部工具防篡改钉扎（SHA-256 Tool Pinning · 防 Rug-Pull）</span>
            {tamperedCount > 0 && <Badge count={tamperedCount} />}
          </Space>
        }
        extra={
          <Button size="small" icon={<ReloadOutlined />} onClick={load}>
            刷新
          </Button>
        }
      >
        <div className="text-12 text-secondary" style={{ marginBottom: 12 }}>
          首次加载外部 Magpie 插件或上游 MCP 工具时自动计算 SHA-256 哈希钉扎；若工具描述或 Schema 被远程静默篡改，系统将自动拦截隔离并在此展示差异。
        </div>
        {pins.length === 0 ? (
          <Empty
            image={Empty.PRESENTED_IMAGE_SIMPLE}
            description="暂无外部/上游工具钉扎记录（连接外部插件或上游 MCP 后自动建立）"
          />
        ) : (
          <Space direction="vertical" size={8} style={{ width: '100%' }}>
            {pins.map((p) => (
              <div
                key={p.key}
                style={{
                  padding: '8px 12px',
                  borderRadius: 8,
                  border: p.tampered
                    ? '1px solid #ff4d4f'
                    : '1px solid var(--border-subtle, #f0f0f0)',
                }}
              >
                <div
                  style={{
                    display: 'flex',
                    justifyContent: 'space-between',
                    alignItems: 'center',
                    gap: 8,
                    flexWrap: 'wrap',
                  }}
                >
                  <Space size={6} wrap>
                    <Typography.Text code>{p.tool_name}</Typography.Text>
                    <Tag>{p.source === 'plugin' ? 'Magpie 插件' : '上游 MCP'}</Tag>
                    <Tag color={p.tampered ? 'red' : 'green'}>
                      {p.tampered ? '检测到静默篡改 · 已隔离' : '哈希校验正常'}
                    </Tag>
                    <span className="text-12 text-secondary font-mono">
                      sha256:{p.sha256.slice(0, 12)}
                    </span>
                  </Space>
                  <Space size={6}>
                    {p.tampered && (
                      <Button
                        size="small"
                        type="primary"
                        icon={<CheckOutlined />}
                        onClick={() => handleApprovePin(p.key)}
                      >
                        信任新版本
                      </Button>
                    )}
                    <Popconfirm
                      title="移除此钉扎记录？下次加载将重新建立基准哈希。"
                      onConfirm={() => handleRemovePin(p.key)}
                    >
                      <Button size="small" danger icon={<DeleteOutlined />} />
                    </Popconfirm>
                  </Space>
                </div>
                {p.tampered && (
                  <Alert
                    style={{ marginTop: 8 }}
                    type="error"
                    message="描述变更对比（请确认无 Prompt Injection 后再信任）"
                    description={
                      <Space direction="vertical" size={4} style={{ width: '100%', fontSize: 12 }}>
                        <div>
                          <strong>原钉扎描述：</strong> {p.description || '(空)'}
                        </div>
                        <div>
                          <strong>新检测描述：</strong> {p.detected_description || '(空)'}
                        </div>
                      </Space>
                    }
                  />
                )}
              </div>
            ))}
          </Space>
        )}
      </Card>

      <Modal
        title={editingId ? `编辑虚拟工具分组 (${editingId})` : '新建虚拟工具分组端点'}
        open={modalOpen}
        onCancel={() => setModalOpen(false)}
        onOk={handleSaveGroup}
        confirmLoading={saving}
        destroyOnClose
      >
        <Form form={form} layout="vertical" size="small">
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
          <Form.Item name="included_tools" label="包含工具（留空=全部已授权工具，支持前缀通配如 fs_*）">
            <Select
              mode="tags"
              options={SUGGESTED_PATTERNS.map((p) => ({ label: p, value: p }))}
              placeholder="例如 fs_*, task_*"
            />
          </Form.Item>
          <Form.Item name="excluded_tools" label="排除工具（排除永远优先，支持前缀通配）">
            <Select
              mode="tags"
              options={SUGGESTED_PATTERNS.map((p) => ({ label: p, value: p }))}
              placeholder="例如 desktop_*, fs_delete"
            />
          </Form.Item>
          <Space size={24}>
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
          </Space>
        </Form>
      </Modal>
    </Space>
  );
};
