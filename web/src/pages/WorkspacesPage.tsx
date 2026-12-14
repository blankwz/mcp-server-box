import React, { useEffect, useState } from 'react';
import {
  Button,
  Card,
  Form,
  Input,
  Modal,
  Popconfirm,
  Select,
  Space,
  Table,
  Tag,
  message,
} from 'antd';
import { DeleteOutlined, FileTextOutlined, PlusOutlined } from '@ant-design/icons';
import { WorkspaceItem, apiFetch } from '../api';

export const WorkspacesPage: React.FC = () => {
  const [list, setList] = useState<WorkspaceItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [addOpen, setAddOpen] = useState(false);
  const [ignoreModal, setIgnoreModal] = useState<{ name: string; content: string } | null>(null);
  const [form] = Form.useForm();

  const load = async () => {
    setLoading(true);
    try {
      setList(await apiFetch<WorkspaceItem[]>('/api/admin/workspaces'));
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    load();
  }, []);

  const handleAdd = async () => {
    const vals = await form.validateFields();
    try {
      await apiFetch('/api/admin/workspaces', {
        method: 'POST',
        body: JSON.stringify(vals),
      });
      message.success('工作空间已添加');
      setAddOpen(false);
      form.resetFields();
      load();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleTogglePerm = async (ws: WorkspaceItem) => {
    const next = ws.permission === 'RO' ? 'RW' : 'RO';
    try {
      await apiFetch(`/api/admin/workspaces/${encodeURIComponent(ws.name)}`, {
        method: 'PUT',
        body: JSON.stringify({ permission: next }),
      });
      message.success(`${ws.name} 权限已更新为 ${next}`);
      load();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleDelete = async (name: string) => {
    try {
      await apiFetch(`/api/admin/workspaces/${encodeURIComponent(name)}`, { method: 'DELETE' });
      message.success('已删除工作空间');
      load();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const openIgnoreEditor = async (name: string) => {
    try {
      const data = await apiFetch<{ workspace: string; content: string }>(
        `/api/admin/workspaces/${encodeURIComponent(name)}/mcpignore`
      );
      setIgnoreModal({ name, content: data.content });
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const saveIgnore = async () => {
    if (!ignoreModal) return;
    try {
      await apiFetch(`/api/admin/workspaces/${encodeURIComponent(ignoreModal.name)}/mcpignore`, {
        method: 'PUT',
        body: JSON.stringify({ content: ignoreModal.content }),
      });
      message.success('.mcpignore 已保存');
      setIgnoreModal(null);
    } catch (e: any) {
      message.error(e.message);
    }
  };

  return (
    <Card
      title="工作空间白名单管理"
      extra={
        <Button type="primary" icon={<PlusOutlined />} onClick={() => setAddOpen(true)}>
          新增工作空间
        </Button>
      }
    >
      <Table
        rowKey="name"
        loading={loading}
        dataSource={list}
        pagination={false}
        columns={[
          { title: '名称', dataIndex: 'name', width: 160 },
          { title: '目录路径', dataIndex: 'path' },
          {
            title: '权限',
            dataIndex: 'permission',
            width: 110,
            render: (p: string) => <Tag color={p === 'RW' ? 'orange' : 'blue'}>{p}</Tag>,
          },
          {
            title: '操作',
            width: 280,
            render: (_, rec) => (
              <Space>
                <Button size="small" onClick={() => handleTogglePerm(rec)}>
                  切换为 {rec.permission === 'RO' ? 'RW' : 'RO'}
                </Button>
                <Button
                  size="small"
                  icon={<FileTextOutlined />}
                  onClick={() => openIgnoreEditor(rec.name)}
                >
                  .mcpignore
                </Button>
                <Popconfirm title={`确认删除 ${rec.name}？`} onConfirm={() => handleDelete(rec.name)}>
                  <Button size="small" danger icon={<DeleteOutlined />} />
                </Popconfirm>
              </Space>
            ),
          },
        ]}
      />

      <Modal
        title="新增工作空间"
        open={addOpen}
        onOk={handleAdd}
        onCancel={() => setAddOpen(false)}
      >
        <Form form={form} layout="vertical" initialValues={{ permission: 'RO' }}>
          <Form.Item name="name" label="工作空间标识" rules={[{ required: true }]}>
            <Input placeholder="例如 backend-api" />
          </Form.Item>
          <Form.Item name="path" label="服务器绝对路径" rules={[{ required: true }]}>
            <Input placeholder="例如 /srv/myapp 或 C:\projects\myapp" />
          </Form.Item>
          <Form.Item name="permission" label="读写权限" rules={[{ required: true }]}>
            <Select
              options={[
                { value: 'RO', label: 'RO（只读）' },
                { value: 'RW', label: 'RW（读写，写入前自动快照）' },
              ]}
            />
          </Form.Item>
        </Form>
      </Modal>

      <Modal
        title={`编辑 .mcpignore — ${ignoreModal?.name}`}
        open={!!ignoreModal}
        onOk={saveIgnore}
        onCancel={() => setIgnoreModal(null)}
        width={640}
      >
        <Input.TextArea
          rows={12}
          value={ignoreModal?.content || ''}
          onChange={(e) =>
            ignoreModal && setIgnoreModal({ ...ignoreModal, content: e.target.value })
          }
          placeholder={'# 每行一条忽略规则，语法同 .gitignore\n.env\n*.pem\nsecrets/\n'}
          style={{ fontFamily: 'monospace' }}
        />
      </Modal>
    </Card>
  );
};
