import React, { useEffect, useState } from 'react';
import {
  Button,
  Card,
  Form,
  Input,
  List,
  Modal,
  Popconfirm,
  Select,
  Space,
  Table,
  Tag,
  Tooltip,
  Typography,
  message,
} from 'antd';
import {
  ArrowUpOutlined,
  BranchesOutlined,
  DeleteOutlined,
  EditOutlined,
  FileTextOutlined,
  FolderOpenOutlined,
  FolderOutlined,
  HomeOutlined,
  PlusOutlined,
} from '@ant-design/icons';
import { BrowseFsEntry, BrowseFsResponse, WorkspaceItem, apiFetch } from '../api';

export const WorkspacesPage: React.FC = () => {
  const [list, setList] = useState<WorkspaceItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [addOpen, setAddOpen] = useState(false);
  const [editingWs, setEditingWs] = useState<WorkspaceItem | null>(null);
  const [ignoreModal, setIgnoreModal] = useState<{ name: string; content: string } | null>(null);
  const [form] = Form.useForm();

  // Server directory browser modal state
  const [browseOpen, setBrowseOpen] = useState(false);
  const [browseLoading, setBrowseLoading] = useState(false);
  const [browseData, setBrowseData] = useState<BrowseFsResponse | null>(null);
  const [browseInput, setBrowseInput] = useState('');
  const [selectedDir, setSelectedDir] = useState<string>('');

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

  const loadDir = async (targetPath?: string) => {
    setBrowseLoading(true);
    try {
      const qs = targetPath ? `?path=${encodeURIComponent(targetPath)}` : '';
      const data = await apiFetch<BrowseFsResponse>(`/api/admin/fs/browse${qs}`);
      setBrowseData(data);
      setBrowseInput(data.current_path === '__drives__' ? '' : data.current_path);
      setSelectedDir(data.current_path === '__drives__' ? '' : data.current_path);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setBrowseLoading(false);
    }
  };

  const openDirBrowser = () => {
    const curVal = form.getFieldValue('path');
    setBrowseOpen(true);
    loadDir(curVal || undefined);
  };

  const confirmSelectDir = () => {
    if (!selectedDir || selectedDir === '__drives__') {
      message.warning('请先选择一个有效目录');
      return;
    }
    form.setFieldValue('path', selectedDir);
    // Auto-fill workspace name from folder basename if empty
    const curName = form.getFieldValue('name');
    if (!curName) {
      const cleaned = selectedDir.replace(/[\\/]+$/, '');
      const parts = cleaned.split(/[\\/]/).filter(Boolean);
      if (parts.length > 0) {
        form.setFieldValue('name', parts[parts.length - 1]);
      }
    }
    setBrowseOpen(false);
  };

  const openAddModal = () => {
    setEditingWs(null);
    form.resetFields();
    form.setFieldsValue({ permission: 'RO', aliasesText: '', description: '' });
    setAddOpen(true);
  };

  const openEditModal = (ws: WorkspaceItem) => {
    setEditingWs(ws);
    form.setFieldsValue({
      name: ws.name,
      path: ws.path,
      permission: ws.permission,
      aliasesText: (ws.aliases || []).join(', '),
      description: ws.description || '',
    });
    setAddOpen(true);
  };

  const handleSave = async () => {
    const vals = await form.validateFields();
    const aliases = String(vals.aliasesText || '')
      .split(/[,，\n]/)
      .map((s: string) => s.trim())
      .filter(Boolean);
    const payload = {
      name: vals.name,
      path: vals.path,
      permission: vals.permission,
      description: vals.description || '',
      aliases,
    };
    try {
      if (editingWs) {
        await apiFetch(`/api/admin/workspaces/${encodeURIComponent(editingWs.name)}`, {
          method: 'PUT',
          body: JSON.stringify({
            path: payload.path,
            permission: payload.permission,
            description: payload.description,
            aliases: payload.aliases,
          }),
        });
        message.success('工作空间已更新');
      } else {
        await apiFetch('/api/admin/workspaces', {
          method: 'POST',
          body: JSON.stringify(payload),
        });
        message.success('工作空间已添加');
      }
      setAddOpen(false);
      setEditingWs(null);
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
        <Button type="primary" icon={<PlusOutlined />} onClick={openAddModal}>
          新增工作空间
        </Button>
      }
    >
      <Table
        rowKey="name"
        loading={loading}
        dataSource={list}
        pagination={false}
        scroll={{ x: 'max-content' }}
        columns={[
          {
            title: '标识与 AI 代称',
            dataIndex: 'name',
            width: 220,
            render: (v: string, rec: WorkspaceItem) => (
              <Space direction="vertical" size={2}>
                <Typography.Text strong copyable>
                  {v}
                </Typography.Text>
                {rec.aliases && rec.aliases.length > 0 && (
                  <Space size={4} wrap>
                    {rec.aliases.map((a) => (
                      <Tag key={a} color="geekblue" style={{ marginInlineEnd: 0 }}>
                        {a}
                      </Tag>
                    ))}
                  </Space>
                )}
              </Space>
            ),
          },
          {
            title: 'AI 项目说明 / 职责指引',
            dataIndex: 'description',
            width: 260,
            render: (v?: string) =>
              v ? (
                <Typography.Text style={{ fontSize: 13 }}>{v}</Typography.Text>
              ) : (
                <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                  未填写（建议补充项目用途，便于 AI 精准识别）
                </Typography.Text>
              ),
          },
          {
            title: '服务器目录路径',
            dataIndex: 'path',
            render: (v: string) => (
              <Typography.Text code copyable>
                {v}
              </Typography.Text>
            ),
          },
          {
            title: '权限',
            dataIndex: 'permission',
            width: 100,
            render: (p: string) => (
              <Tag color={p === 'RW' ? 'orange' : 'blue'}>{p === 'RW' ? 'RW 读写' : 'RO 只读'}</Tag>
            ),
          },
          {
            title: '操作',
            width: 310,
            align: 'right',
            render: (_, rec) => (
              <Space>
                <Button size="small" icon={<EditOutlined />} onClick={() => openEditModal(rec)}>
                  编辑
                </Button>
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
        title={editingWs ? `编辑工作空间：${editingWs.name}` : '新增工作空间'}
        open={addOpen}
        onOk={handleSave}
        onCancel={() => {
          setAddOpen(false);
          setEditingWs(null);
        }}
      >
        <Form form={form} layout="vertical" initialValues={{ permission: 'RO' }}>
          <Form.Item
            name="path"
            label="服务器绝对路径"
            rules={[{ required: true, message: '请选择或输入服务器目录路径' }]}
          >
            <Input
              placeholder="点击右侧按钮浏览选择，或手动输入路径"
              addonAfter={
                <span
                  style={{ cursor: 'pointer', display: 'inline-flex', alignItems: 'center', gap: 4 }}
                  onClick={openDirBrowser}
                >
                  <FolderOpenOutlined />
                  浏览选择
                </span>
              }
            />
          </Form.Item>
          <Form.Item
            name="name"
            label="工作空间标识"
            tooltip="选择目录后会自动按文件夹名填充，也可手动修改；AI 调用工具时传入此标识"
            rules={[{ required: true, message: '请输入工作空间标识' }]}
          >
            <Input placeholder="例如 gTool" disabled={!!editingWs} />
          </Form.Item>
          <Form.Item
            name="aliasesText"
            label="AI 代称 / 别名（可选，逗号分隔）"
            tooltip="你在对话中提到这些别名（如“工具箱项目”“gTool”）时，AI 会自动匹配并路由到此工作空间"
          >
            <Input placeholder="例如：工具箱项目, gTool空间, 日常工具" />
          </Form.Item>
          <Form.Item
            name="description"
            label="项目说明 / AI 职责指引（可选）"
            tooltip="会注入到 MCP Server Instructions 与 workspace_list 中，让 AI 清楚这个空间是什么项目、应该怎么操作"
          >
            <Input.TextArea
              rows={3}
              placeholder="例如：Windows 效率工具箱（Rust + React），负责代码排查、构建与日志分析；修改前先运行 cargo test"
            />
          </Form.Item>
          <Form.Item name="permission" label="读写权限" rules={[{ required: true }]}>
            <Select
              options={[
                { value: 'RO', label: 'RO（只读，推荐用于排查）' },
                { value: 'RW', label: 'RW（读写，写入前自动快照可回滚）' },
              ]}
            />
          </Form.Item>
        </Form>
      </Modal>

      {/* 服务端目录选择器弹窗 */}
      <Modal
        title={
          <Space>
            <FolderOpenOutlined />
            <span>选择服务器目录</span>
          </Space>
        }
        open={browseOpen}
        onCancel={() => setBrowseOpen(false)}
        width={620}
        footer={
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 12 }}>
            <Typography.Text
              type="secondary"
              ellipsis={{ tooltip: selectedDir }}
              style={{ maxWidth: 380, textAlign: 'left', fontSize: 12 }}
            >
              已选：{selectedDir || '未选择'}
            </Typography.Text>
            <Space>
              <Button onClick={() => setBrowseOpen(false)}>取消</Button>
              <Button type="primary" disabled={!selectedDir} onClick={confirmSelectDir}>
                选择此目录
              </Button>
            </Space>
          </div>
        }
      >
        <Space direction="vertical" size="small" style={{ width: '100%' }}>
          <Space.Compact style={{ width: '100%' }}>
            <Tooltip title="返回上级目录">
              <Button
                icon={<ArrowUpOutlined />}
                disabled={!browseData?.parent_path}
                onClick={() => browseData?.parent_path && loadDir(browseData.parent_path)}
              />
            </Tooltip>
            <Tooltip title="回到默认目录">
              <Button icon={<HomeOutlined />} onClick={() => loadDir(undefined)} />
            </Tooltip>
            <Input
              value={browseInput}
              onChange={(e) => setBrowseInput(e.target.value)}
              onPressEnter={() => loadDir(browseInput)}
              placeholder="输入绝对路径后按回车跳转"
            />
            <Button onClick={() => loadDir(browseInput)}>跳转</Button>
          </Space.Compact>

          <div
            style={{
              border: '1px solid #f0f0f0',
              borderRadius: 6,
              height: 320,
              overflowY: 'auto',
              padding: '4px 0',
            }}
          >
            <List
              size="small"
              loading={browseLoading}
              dataSource={browseData?.entries || []}
              locale={{ emptyText: '此目录下没有子文件夹（可直接点击右下角选择当前目录）' }}
              renderItem={(ent: BrowseFsEntry) => {
                const isSelected = selectedDir === ent.path;
                return (
                  <List.Item
                    onClick={() => setSelectedDir(ent.path)}
                    onDoubleClick={() => loadDir(ent.path)}
                    style={{
                      cursor: 'pointer',
                      padding: '8px 14px',
                      background: isSelected ? '#e6f4ff' : undefined,
                      transition: 'background 0.15s',
                    }}
                    actions={[
                      <Button
                        key="enter"
                        size="small"
                        type="link"
                        onClick={(e) => {
                          e.stopPropagation();
                          loadDir(ent.path);
                        }}
                      >
                        进入
                      </Button>,
                    ]}
                  >
                    <Space size={8}>
                      <FolderOutlined style={{ color: '#faad14', fontSize: 16 }} />
                      <Typography.Text strong={isSelected}>{ent.name}</Typography.Text>
                      {ent.has_git && (
                        <Tag color="purple" icon={<BranchesOutlined />} style={{ margin: 0, fontSize: 11 }}>
                          Git 仓库
                        </Tag>
                      )}
                    </Space>
                  </List.Item>
                );
              }}
            />
          </div>
          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
            提示：单击文件夹选中，双击或点击右侧「进入」浏览子目录；也可直接选择当前打开的目录。
          </Typography.Text>
        </Space>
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
