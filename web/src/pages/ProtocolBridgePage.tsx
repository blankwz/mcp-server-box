import React, { useCallback, useEffect, useState } from 'react';
import {
  Button,
  Card,
  Empty,
  Form,
  Input,
  InputNumber,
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
  CopyOutlined,
  DeleteOutlined,
  EditOutlined,
  ExportOutlined,
  PlusOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../api';

interface RestBridgeItem {
  id: string;
  description: string;
  method: string;
  url_template: string;
  headers: Record<string, string>;
  params: string[];
  body_template: string;
  enabled: boolean;
  read_only_hint: boolean;
  timeout_secs: number;
}

export const ProtocolBridgePage: React.FC = () => {
  const [bridges, setBridges] = useState<RestBridgeItem[]>([]);
  const [modalOpen, setModalOpen] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [form] = Form.useForm();

  const origin = window.location.origin;
  const openApiUrl = `${origin}/api/openapi/openapi.json`;
  const docsUrl = `${origin}/api/openapi/docs`;

  const load = useCallback(async () => {
    try {
      const list = await apiFetch<RestBridgeItem[]>('/api/admin/protocol-bridge/rest-tools');
      setBridges(list || []);
    } catch (e: any) {
      message.error(e.message);
    }
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  const openCreate = () => {
    setEditingId(null);
    form.setFieldsValue({
      id: '',
      description: '',
      method: 'GET',
      url_template: 'http://127.0.0.1:8080/api/items/{id}',
      body_template: '',
      enabled: true,
      read_only_hint: true,
      timeout_secs: 20,
    });
    setModalOpen(true);
  };

  const openEdit = (item: RestBridgeItem) => {
    setEditingId(item.id);
    form.setFieldsValue(item);
    setModalOpen(true);
  };

  const handleSave = async () => {
    try {
      const vals = await form.validateFields();
      setSaving(true);
      const payload = {
        ...vals,
        headers: vals.headers || {},
        params: vals.params || [],
      };
      if (editingId) {
        await apiFetch(`/api/admin/protocol-bridge/rest-tools/${encodeURIComponent(editingId)}`, {
          method: 'PUT',
          body: JSON.stringify(payload),
        });
        message.success('REST 桥接工具已更新');
      } else {
        await apiFetch('/api/admin/protocol-bridge/rest-tools', {
          method: 'POST',
          body: JSON.stringify(payload),
        });
        message.success('REST 桥接工具已创建（将自动作为 rest__<id> 暴露给 MCP）');
      }
      setModalOpen(false);
      load();
    } catch (e: any) {
      if (e?.message) message.error(e.message);
    } finally {
      setSaving(false);
    }
  };

  const handleDelete = async (id: string) => {
    try {
      await apiFetch(`/api/admin/protocol-bridge/rest-tools/${encodeURIComponent(id)}`, {
        method: 'DELETE',
      });
      message.success('已删除 REST 桥接工具');
      load();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  return (
    <Space direction="vertical" size={16} style={{ width: '100%' }}>
      <Card
        size="small"
        title={
          <Space size={8}>
            <ApiOutlined />
            <span>方向一：MCP → OpenAPI 3.1 REST 接口（适配 Open WebUI / Dify / 快捷指令）</span>
          </Space>
        }
      >
        <Space direction="vertical" size={10} style={{ width: '100%' }}>
          <div className="text-12 text-secondary">
            自动将当前令牌权限允许的所有 MCP 工具映射为标准 OpenAPI 3.1 POST 接口，完整继承策略校验、实时审批与出参脱敏。
          </div>
          <Space wrap size={10}>
            <Typography.Text code>{openApiUrl}</Typography.Text>
            <Button
              size="small"
              icon={<CopyOutlined />}
              onClick={() => {
                navigator.clipboard?.writeText(openApiUrl);
                message.success('已复制 OpenAPI JSON 地址');
              }}
            >
              复制 Schema URL
            </Button>
            <Button
              size="small"
              type="primary"
              icon={<ExportOutlined />}
              onClick={() => window.open(docsUrl, '_blank', 'noopener,noreferrer')}
            >
              打开交互式调试文档 (/api/openapi/docs)
            </Button>
          </Space>
        </Space>
      </Card>

      <Card
        size="small"
        title="方向二：REST API → MCP 工具（零代码将内部 HTTP 接口包装为 rest__<id>）"
        extra={
          <Button type="primary" size="small" icon={<PlusOutlined />} onClick={openCreate}>
            新增 REST 工具
          </Button>
        }
      >
        {bridges.length === 0 ? (
          <Empty
            image={Empty.PRESENTED_IMAGE_SIMPLE}
            description="暂无声明式 REST 工具。添加后将自动以 rest__<id> 暴露给所有连接的 MCP 客户端。"
          />
        ) : (
          <Space direction="vertical" size={10} style={{ width: '100%' }}>
            {bridges.map((b) => (
              <div
                key={b.id}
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
                <Space direction="vertical" size={3}>
                  <Space size={6} wrap>
                    <Typography.Text code strong>
                      rest__{b.id}
                    </Typography.Text>
                    <Tag color="geekblue">{b.method.toUpperCase()}</Tag>
                    <Tag color={b.enabled ? 'green' : 'default'}>
                      {b.enabled ? '已启用' : '已停用'}
                    </Tag>
                    {b.read_only_hint ? <Tag color="cyan">只读安全</Tag> : <Tag color="orange">写操作</Tag>}
                  </Space>
                  <div className="text-12 text-secondary font-mono">{b.url_template}</div>
                  {b.description && <div className="text-12 text-secondary">{b.description}</div>}
                </Space>
                <Space size={6}>
                  <Button size="small" icon={<EditOutlined />} onClick={() => openEdit(b)}>
                    编辑
                  </Button>
                  <Popconfirm
                    title={`确定删除 REST 桥接工具 rest__${b.id} 吗？`}
                    onConfirm={() => handleDelete(b.id)}
                  >
                    <Button size="small" danger icon={<DeleteOutlined />} />
                  </Popconfirm>
                </Space>
              </div>
            ))}
          </Space>
        )}
      </Card>

      <Modal
        title={editingId ? `编辑 REST 工具 (rest__${editingId})` : '新增声明式 REST → MCP 工具'}
        open={modalOpen}
        onCancel={() => setModalOpen(false)}
        onOk={handleSave}
        confirmLoading={saving}
        destroyOnClose
      >
        <Form form={form} layout="vertical" size="small">
          <Form.Item
            name="id"
            label="工具 ID（暴露为 rest__<id>）"
            rules={[{ required: true, message: '请输入英文 ID，如 weather_now' }]}
          >
            <Input disabled={!!editingId} placeholder="例如 internal_health 或 query_order" />
          </Form.Item>
          <Form.Item name="description" label="工具描述（展示给 AI）">
            <Input placeholder="例如 查询内部订单系统状态" />
          </Form.Item>
          <Space size={12} style={{ width: '100%' }}>
            <Form.Item name="method" label="HTTP 方法" style={{ width: 120 }}>
              <Select
                options={['GET', 'POST', 'PUT', 'PATCH', 'DELETE'].map((m) => ({
                  label: m,
                  value: m,
                }))}
              />
            </Form.Item>
            <Form.Item name="timeout_secs" label="超时 (秒)" style={{ width: 120 }}>
              <InputNumber min={3} max={120} style={{ width: '100%' }} />
            </Form.Item>
          </Space>
          <Form.Item
            name="url_template"
            label="URL 模板（支持 {param} 自动提取为 MCP 参数）"
            rules={[{ required: true, message: '请输入目标 URL' }]}
          >
            <Input placeholder="http://127.0.0.1:8080/api/orders/{order_id}" />
          </Form.Item>
          <Form.Item name="body_template" label="JSON 请求体模板（可选，支持 {param} 替换）">
            <Input.TextArea rows={3} placeholder='{"id": "{order_id}", "action": "{action}"}' />
          </Form.Item>
          <Space size={24}>
            <Form.Item name="enabled" label="启用" valuePropName="checked">
              <Switch />
            </Form.Item>
            <Form.Item name="read_only_hint" label="标记为只读安全（允许在全局只读模式下调用）" valuePropName="checked">
              <Switch />
            </Form.Item>
          </Space>
        </Form>
      </Modal>
    </Space>
  );
};
