import React, { useCallback, useEffect, useState } from 'react';
import {
  Button,
  Card,
  Collapse,
  Dropdown,
  Form,
  Input,
  Modal,
  Popconfirm,
  Segmented,
  Skeleton,
  Space,
  Switch,
  Table,
  Tag,
  Tooltip,
  message,
} from 'antd';
import type { MenuProps } from 'antd';
import {
  AppstoreOutlined,
  CopyOutlined,
  DeleteOutlined,
  EditOutlined,
  FileTextOutlined,
  FolderOpenOutlined,
  FolderOutlined,
  MoreOutlined,
  PlusOutlined,
  UnorderedListOutlined,
} from '@ant-design/icons';
import {
  AuditRecord,
  PoliciesOverview,
  PolicyProfile,
  SnapshotItem,
  TokenItem,
  WorkspaceItem,
  apiFetch,
} from '../api';
import { EmptyState, PageHeader, RelativeTime } from '../components/ui';
import { useNavigation } from '../utils/navigation';
import { useResponsive } from '../utils/responsive';
import { DirBrowserModal } from './workspaces/DirBrowserModal';
import { FolderDetailDrawer, FolderDrawerTab } from './workspaces/FolderDetailDrawer';
import { ProjectKanbanBoard } from './workspaces/ProjectKanbanBoard';
import type { ProjectTasksResp } from './workspaces/ProjectTasksTab';
import type { SkillsOverviewResp } from './tools/SkillsSection';

const IGNORE_TEMPLATES = ['.env', '*.pem', 'node_modules/', 'secrets/', '.git/'];
const VIEW_MODE_KEY = 'mcp_box_workspaces_view_mode';

export const WorkspacesPage: React.FC = () => {
  const { params, navigate } = useNavigation();
  const { isMobile } = useResponsive();

  const [list, setList] = useState<WorkspaceItem[]>([]);
  const [tokens, setTokens] = useState<TokenItem[]>([]);
  const [policies, setPolicies] = useState<PolicyProfile[]>([]);
  const [snapMeta, setSnapMeta] = useState<Record<string, { count: number; latest?: string }>>({});
  const [auditLatest, setAuditLatest] = useState<Record<string, string>>({});
  const [skillCounts, setSkillCounts] = useState<Record<string, number>>({});
  const [openTaskCounts, setOpenTaskCounts] = useState<Record<string, number>>({});
  const [loading, setLoading] = useState(true);

  const [viewMode, setViewMode] = useState<'list' | 'kanban'>(() => {
    try {
      return localStorage.getItem(VIEW_MODE_KEY) === 'kanban' ? 'kanban' : 'list';
    } catch {
      return 'list';
    }
  });
  const [detailFolder, setDetailFolder] = useState<WorkspaceItem | null>(null);
  const [detailTab, setDetailTab] = useState<FolderDrawerTab>('overview');
  const [addOpen, setAddOpen] = useState(false);
  const [editingWs, setEditingWs] = useState<WorkspaceItem | null>(null);
  const [ignoreModal, setIgnoreModal] = useState<{ name: string; content: string } | null>(null);
  const [browseOpen, setBrowseOpen] = useState(false);
  const [form] = Form.useForm();

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [wsList, tokList, polOverview, snaps, audits, skillsResp] = await Promise.all([
        apiFetch<WorkspaceItem[]>('/api/admin/workspaces'),
        apiFetch<TokenItem[]>('/api/admin/tokens').catch(() => [] as TokenItem[]),
        apiFetch<PoliciesOverview>('/api/admin/policies').catch(() => ({
          policies: [] as PolicyProfile[],
          max_output_bytes: 32768,
          shell_timeout_secs: 30,
        })),
        apiFetch<SnapshotItem[]>('/api/admin/snapshots?limit=200').catch(() => [] as SnapshotItem[]),
        apiFetch<AuditRecord[]>('/api/admin/audits?limit=200').catch(() => [] as AuditRecord[]),
        apiFetch<SkillsOverviewResp>('/api/admin/skills').catch(() => null),
      ]);
      setList(wsList);
      setTokens(tokList);
      setPolicies(polOverview.policies);

      const sc: Record<string, number> = {};
      if (skillsResp?.skills) {
        for (const sk of skillsResp.skills) {
          if (sk.workspace) {
            sc[sk.workspace] = (sc[sk.workspace] || 0) + 1;
          }
        }
      }
      setSkillCounts(sc);

      const taskResps = await Promise.all(
        wsList.map((w) =>
          apiFetch<ProjectTasksResp>(
            `/api/admin/workspaces/${encodeURIComponent(w.name)}/tasks`
          )
            .then((r) => ({
              name: w.name,
              open: (r.tasks || []).filter((t) => t.status !== 'done').length,
            }))
            .catch(() => ({ name: w.name, open: 0 }))
        )
      );
      const tc: Record<string, number> = {};
      for (const tr of taskResps) {
        tc[tr.name] = tr.open;
      }
      setOpenTaskCounts(tc);

      const sm: Record<string, { count: number; latest?: string }> = {};
      for (const s of snaps) {
        if (!sm[s.workspace]) sm[s.workspace] = { count: 0, latest: s.timestamp };
        sm[s.workspace].count += 1;
      }
      setSnapMeta(sm);

      const al: Record<string, string> = {};
      for (const a of audits) {
        if (a.workspace && !al[a.workspace]) al[a.workspace] = a.timestamp;
      }
      setAuditLatest(al);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  useEffect(() => {
    if (!params.folder || list.length === 0) return;
    const found = list.find((w) => w.name === params.folder);
    if (found) setDetailFolder(found);
  }, [params.folder, list]);

  useEffect(() => {
    if (!detailFolder) return;
    const updated = list.find((w) => w.name === detailFolder.name);
    if (updated) setDetailFolder(updated);
  }, [list]);

  const openAddModal = () => {
    setEditingWs(null);
    form.resetFields();
    form.setFieldsValue({ allowWrite: false, name: '', aliasesText: '', description: '' });
    setAddOpen(true);
  };

  const openEditModal = (ws: WorkspaceItem) => {
    setEditingWs(ws);
    form.setFieldsValue({
      name: ws.name,
      path: ws.path,
      allowWrite: ws.permission === 'RW',
      aliasesText: (ws.aliases || []).join(', '),
      description: ws.description || '',
    });
    setAddOpen(true);
  };

  const handleSave = async () => {
    const vals = await form.validateFields();
    const cleanedPath = String(vals.path || '').replace(/[\\/]+$/, '');
    const autoName =
      vals.name?.trim() ||
      cleanedPath.split(/[\\/]/).filter(Boolean).pop() ||
      'project';
    const aliases = String(vals.aliasesText || '')
      .split(/[,，\n]/)
      .map((s: string) => s.trim())
      .filter(Boolean);
    const permission: 'RO' | 'RW' = vals.allowWrite ? 'RW' : 'RO';
    try {
      if (editingWs) {
        await apiFetch(`/api/admin/workspaces/${encodeURIComponent(editingWs.name)}`, {
          method: 'PUT',
          body: JSON.stringify({
            path: vals.path,
            permission,
            description: vals.description || '',
            aliases,
          }),
        });
        message.success('文件夹设置已更新');
      } else {
        await apiFetch('/api/admin/workspaces', {
          method: 'POST',
          body: JSON.stringify({
            name: autoName,
            path: vals.path,
            permission,
            description: vals.description || '',
            aliases,
          }),
        });
        message.success(`已添加文件夹「${autoName}」`);
      }
      setAddOpen(false);
      setEditingWs(null);
      form.resetFields();
      load();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleTogglePerm = async (ws: WorkspaceItem, checked: boolean, isUndo = false) => {
    const next: 'RO' | 'RW' = checked ? 'RW' : 'RO';
    try {
      await apiFetch(`/api/admin/workspaces/${encodeURIComponent(ws.name)}`, {
        method: 'PUT',
        body: JSON.stringify({ permission: next }),
      });
      await load();
      const key = `ws_perm_${ws.name}`;
      if (isUndo) {
        message.info({ key, content: `已恢复 ${ws.name} 为${next === 'RW' ? '可修改' : '只读'}` });
      } else {
        message.success({
          key,
          duration: 5,
          content: (
            <Space size={8}>
              <span>
                {ws.name} 已设为「{next === 'RW' ? '可修改' : '只读'}」
              </span>
              <Button
                type="link"
                size="small"
                style={{ padding: 0, height: 'auto' }}
                onClick={() => {
                  message.destroy(key);
                  handleTogglePerm(ws, !checked, true);
                }}
              >
                撤销
              </Button>
            </Space>
          ),
        });
      }
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleDelete = async (name: string) => {
    try {
      await apiFetch(`/api/admin/workspaces/${encodeURIComponent(name)}`, { method: 'DELETE' });
      message.success(`已移除文件夹「${name}」`);
      if (detailFolder?.name === name) setDetailFolder(null);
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
      message.success('隐藏文件规则已保存');
      setIgnoreModal(null);
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const appendIgnoreRule = (rule: string) => {
    if (!ignoreModal) return;
    const lines = ignoreModal.content.split(/\r?\n/).map((l) => l.trim());
    if (lines.includes(rule)) return;
    const next = ignoreModal.content.trim() ? `${ignoreModal.content.trim()}\n${rule}\n` : `${rule}\n`;
    setIgnoreModal({ ...ignoreModal, content: next });
  };

  const handleSelectDir = (dirPath: string) => {
    form.setFieldValue('path', dirPath);
    if (!form.getFieldValue('name')) {
      const cleaned = dirPath.replace(/[\\/]+$/, '');
      const base = cleaned.split(/[\\/]/).filter(Boolean).pop();
      if (base) form.setFieldValue('name', base);
    }
    setBrowseOpen(false);
  };

  const getConnsForFolder = (folderName: string) =>
    tokens.filter(
      (t) =>
        !t.revoked &&
        (!t.allowed_workspaces ||
          t.allowed_workspaces.length === 0 ||
          t.allowed_workspaces.includes(folderName))
    );

  return (
    <Space direction="vertical" size={16} style={{ width: '100%' }}>
      <PageHeader
        title="项目文件夹"
        description={
          isMobile
            ? '管理允许 AI 访问的本机目录与读写权限。'
            : '选择允许 AI 访问的本机目录，或切换为任务模式跨项目管理待办看板。'
        }
        extra={
          <Space size={10} wrap>
            {!isMobile && (
              <Segmented
                value={viewMode}
                onChange={(val) => {
                  const next = val as 'list' | 'kanban';
                  setViewMode(next);
                  try {
                    localStorage.setItem(VIEW_MODE_KEY, next);
                  } catch {}
                }}
                options={[
                  { label: '列表模式', value: 'list', icon: <UnorderedListOutlined /> },
                  { label: '任务模式', value: 'kanban', icon: <AppstoreOutlined /> },
                ]}
              />
            )}
            <Button type="primary" icon={<PlusOutlined />} onClick={openAddModal}>
              添加文件夹
            </Button>
          </Space>
        }
      />

      {!isMobile && viewMode === 'kanban' ? (
        <ProjectKanbanBoard
          workspaces={list}
          onTasksChanged={load}
          onOpenWorkspace={(ws) => {
            setDetailTab('tasks');
            setDetailFolder(ws);
          }}
        />
      ) : (
        <Card>
        {loading && list.length === 0 ? (
          <Skeleton active paragraph={{ rows: 5 }} />
        ) : list.length === 0 ? (
          <EmptyState
            icon={<FolderOutlined />}
            title="还没有添加项目文件夹"
            description="添加本机代码目录后，已连接的 AI 就能在目录边界内读取或协助修改代码。"
            action={
              <Button type="primary" icon={<PlusOutlined />} onClick={openAddModal}>
                添加文件夹
              </Button>
            }
          />
        ) : isMobile ? (
          <div className="mobile-ws-card-list">
            {list.map((rec) => {
              const sm = snapMeta[rec.name];
              const latest = sm?.latest || auditLatest[rec.name];
              const conns = getConnsForFolder(rec.name);
              const items: MenuProps['items'] = [
                {
                  key: 'edit',
                  icon: <EditOutlined />,
                  label: '编辑信息',
                  onClick: () => openEditModal(rec),
                },
                {
                  key: 'ignore',
                  icon: <FileTextOutlined />,
                  label: '对 AI 隐藏的文件',
                  onClick: () => openIgnoreEditor(rec.name),
                },
                { type: 'divider' },
                {
                  key: 'delete',
                  label: (
                    <Popconfirm
                      title={`删除「${rec.name}」？删除后 AI 将无法访问此目录（不会删除本机文件）。`}
                      okText="删除"
                      okButtonProps={{ danger: true }}
                      cancelText="取消"
                      onConfirm={() => handleDelete(rec.name)}
                    >
                      <span className="text-error">
                        <DeleteOutlined /> 移除文件夹
                      </span>
                    </Popconfirm>
                  ),
                },
              ];
              return (
                <div
                  key={rec.name}
                  className="mobile-ws-card"
                  onClick={() => {
                    setDetailTab('overview');
                    setDetailFolder(rec);
                  }}
                >
                  <div
                    style={{
                      display: 'flex',
                      alignItems: 'flex-start',
                      justifyContent: 'space-between',
                      gap: 8,
                    }}
                  >
                    <div style={{ minWidth: 0, flex: 1 }}>
                      <Space size={6} wrap>
                        <span className="text-14 fw-600 text-primary">{rec.name}</span>
                        {(openTaskCounts[rec.name] ?? 0) > 0 && (
                          <Tag
                            color="blue"
                            style={{ margin: 0, fontSize: 11 }}
                            onClick={(e) => {
                              e.stopPropagation();
                              setDetailTab('tasks');
                              setDetailFolder(rec);
                            }}
                          >
                            {openTaskCounts[rec.name]} 个待办
                          </Tag>
                        )}
                        {(skillCounts[rec.name] ?? 0) > 0 && (
                          <Tag
                            color="purple"
                            style={{ margin: 0, fontSize: 11 }}
                            onClick={(e) => {
                              e.stopPropagation();
                              setDetailTab('skills');
                              setDetailFolder(rec);
                            }}
                          >
                            {skillCounts[rec.name]} 个 Skill
                          </Tag>
                        )}
                      </Space>
                      <div
                        className="font-mono text-12 text-secondary"
                        style={{ wordBreak: 'break-all', marginTop: 4 }}
                      >
                        {rec.path}
                      </div>
                    </div>
                    <div onClick={(e) => e.stopPropagation()}>
                      <Dropdown menu={{ items }} trigger={['click']} placement="bottomRight">
                        <Button size="small" type="text" icon={<MoreOutlined />} />
                      </Dropdown>
                    </div>
                  </div>
                  <div
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      gap: 8,
                      paddingTop: 8,
                      borderTop: '1px solid var(--border-secondary)',
                      flexWrap: 'wrap',
                    }}
                  >
                    <Space size={8} onClick={(e) => e.stopPropagation()}>
                      <Switch
                        size="small"
                        checked={rec.permission === 'RW'}
                        onChange={(checked) => handleTogglePerm(rec, checked)}
                      />
                      <span className="text-12 text-secondary">
                        {rec.permission === 'RW' ? '可修改' : '只读'}
                      </span>
                    </Space>
                    <Space size={8} className="text-12 text-tertiary">
                      {conns.length > 0 && <span>{conns.length} 个连接</span>}
                      {latest && <RelativeTime value={latest} />}
                    </Space>
                  </div>
                </div>
              );
            })}
          </div>
        ) : (
          <Table
            rowKey="name"
            size="small"
            dataSource={list}
            pagination={false}
            scroll={{ x: 'max-content' }}
            onRow={(rec) => ({
              className: 'clickable-row',
              onClick: () => {
                setDetailTab('overview');
                setDetailFolder(rec);
              },
            })}
            columns={[
              {
                title: '名称 / 路径',
                dataIndex: 'name',
                render: (name: string, rec) => (
                  <div>
                    <Space size={6} wrap>
                      <span className="text-14 fw-600 text-primary">{name}</span>
                      {(openTaskCounts[name] ?? 0) > 0 && (
                        <Tag
                          color="blue"
                          style={{ margin: 0, fontSize: 11, cursor: 'pointer' }}
                          onClick={(e) => {
                            e.stopPropagation();
                            setDetailTab('tasks');
                            setDetailFolder(rec);
                          }}
                        >
                          {openTaskCounts[name]} 个待办
                        </Tag>
                      )}
                      {(skillCounts[name] ?? 0) > 0 && (
                        <Tag
                          color="purple"
                          style={{ margin: 0, fontSize: 11, cursor: 'pointer' }}
                          onClick={(e) => {
                            e.stopPropagation();
                            setDetailTab('skills');
                            setDetailFolder(rec);
                          }}
                        >
                          {skillCounts[name]} 个 Skill
                        </Tag>
                      )}
                    </Space>
                    <div className="font-mono text-12 text-secondary">{rec.path}</div>
                  </div>
                ),
              },
              {
                title: '权限',
                dataIndex: 'permission',
                width: 150,
                render: (perm: 'RO' | 'RW', rec) => (
                  <Space size={8} onClick={(e) => e.stopPropagation()}>
                    <Switch
                      size="small"
                      checked={perm === 'RW'}
                      onChange={(checked) => handleTogglePerm(rec, checked)}
                    />
                    <span className="text-12 text-secondary">
                      {perm === 'RW' ? '可修改' : '只读'}
                    </span>
                  </Space>
                ),
              },
              {
                title: '谁能访问',
                width: 130,
                render: (_, rec) => {
                  const conns = getConnsForFolder(rec.name);
                  if (conns.length === 0) {
                    return <span className="text-12 text-tertiary">暂无连接</span>;
                  }
                  return (
                    <Tooltip title={conns.map((c) => c.name).join('、')}>
                      <Tag
                        color="geekblue"
                        style={{ cursor: 'pointer' }}
                        onClick={(e) => {
                          e.stopPropagation();
                          navigate('connections', { conn: conns[0].name });
                        }}
                      >
                        {conns.length} 个连接
                      </Tag>
                    </Tooltip>
                  );
                },
              },
              {
                title: '最近活动',
                width: 210,
                render: (_, rec) => {
                  const sm = snapMeta[rec.name];
                  const latest = sm?.latest || auditLatest[rec.name];
                  if (!latest) return <span className="text-12 text-tertiary">暂无活动</span>;
                  return (
                    <Space size={4} className="text-12 text-secondary">
                      <RelativeTime value={latest} />
                      {sm?.count ? <span>修改 {sm.count} 个文件</span> : <span>有查看记录</span>}
                    </Space>
                  );
                },
              },
              {
                title: '',
                width: 56,
                align: 'right',
                render: (_, rec) => {
                  const items: MenuProps['items'] = [
                    {
                      key: 'edit',
                      icon: <EditOutlined />,
                      label: '编辑信息',
                      onClick: () => openEditModal(rec),
                    },
                    {
                      key: 'ignore',
                      icon: <FileTextOutlined />,
                      label: '对 AI 隐藏的文件',
                      onClick: () => openIgnoreEditor(rec.name),
                    },
                    {
                      key: 'prompt',
                      icon: <CopyOutlined />,
                      label: '复制给 AI 的提示语',
                      onClick: () => {
                        const aliasText = rec.aliases?.length
                          ? `（别名：${rec.aliases.join(' / ')}）`
                          : '';
                        navigator.clipboard?.writeText(
                          `请在项目文件夹「${rec.name}」${aliasText}中帮我处理以下任务：`
                        );
                        message.success('已复制提示语');
                      },
                    },
                    { type: 'divider' },
                    {
                      key: 'delete',
                      label: (
                        <Popconfirm
                          title={`删除「${rec.name}」？删除后 AI 将无法访问此目录（不会删除本机文件）。`}
                          okText="删除，AI 将无法访问"
                          okButtonProps={{ danger: true }}
                          cancelText="取消"
                          onConfirm={() => handleDelete(rec.name)}
                        >
                          <span className="text-error">
                            <DeleteOutlined /> 移除文件夹
                          </span>
                        </Popconfirm>
                      ),
                    },
                  ];
                  return (
                    <div onClick={(e) => e.stopPropagation()}>
                      <Dropdown menu={{ items }} trigger={['click']} placement="bottomRight">
                        <Tooltip title="更多操作">
                          <Button size="small" type="text" icon={<MoreOutlined />} />
                        </Tooltip>
                      </Dropdown>
                    </div>
                  );
                },
              },
            ]}
          />
        )}
        </Card>
      )}

      <Modal
        title={editingWs ? `编辑文件夹：${editingWs.name}` : '添加项目文件夹'}
        open={addOpen}
        okText={editingWs ? '保存修改' : '添加文件夹'}
        cancelText="取消"
        onOk={handleSave}
        onCancel={() => {
          setAddOpen(false);
          setEditingWs(null);
        }}
      >
        <Form form={form} layout="vertical" initialValues={{ allowWrite: false }}>
          <Form.Item
            name="path"
            label="选择文件夹"
            rules={[{ required: true, message: '请选择或输入本机目录路径' }]}
          >
            <Input
              placeholder="点击右侧浏览选择本机目录"
              addonAfter={
                <span
                  style={{ cursor: 'pointer', display: 'inline-flex', alignItems: 'center', gap: 4 }}
                  onClick={() => setBrowseOpen(true)}
                >
                  <FolderOpenOutlined />
                  浏览
                </span>
              }
            />
          </Form.Item>

          <Form.Item
            name="allowWrite"
            label="允许 AI 修改此文件夹"
            valuePropName="checked"
            extra={<span className="text-12 text-secondary">开启后，配合左侧「允许 AI 修改」总开关即可编辑代码，每次改动均可撤销</span>}
          >
            <Switch checkedChildren="可修改" unCheckedChildren="只读" />
          </Form.Item>

          <Collapse
            size="small"
            items={[
              {
                key: 'meta',
                label: '让 AI 更好地找到它（可选）',
                children: (
                  <Space direction="vertical" size={8} style={{ width: '100%' }}>
                    <div className="text-12 text-secondary">
                      AI 可以用这些名字和说明来识别并定位这个文件夹。
                    </div>
                    <Form.Item name="name" label="显示名称">
                      <Input placeholder="留空自动使用文件夹名" disabled={!!editingWs} />
                    </Form.Item>
                    <Form.Item name="aliasesText" label="常用别名（逗号分隔）">
                      <Input placeholder="例如：工具箱项目, 前端仓库" />
                    </Form.Item>
                    <Form.Item name="description" label="项目简介">
                      <Input.TextArea rows={2} placeholder="简要说明这个项目的用途与技术栈" />
                    </Form.Item>
                  </Space>
                ),
              },
            ]}
          />
        </Form>
      </Modal>

      <DirBrowserModal
        open={browseOpen}
        initialPath={form.getFieldValue('path')}
        onCancel={() => setBrowseOpen(false)}
        onConfirm={handleSelectDir}
      />

      <Modal
        title={`对 AI 隐藏的文件 — ${ignoreModal?.name}`}
        open={!!ignoreModal}
        okText="保存规则"
        cancelText="取消"
        onOk={saveIgnore}
        onCancel={() => setIgnoreModal(null)}
        width={620}
      >
        <Space direction="vertical" size={12} style={{ width: '100%' }}>
          <div className="text-12 text-secondary">
            写法与 <code className="font-mono">.gitignore</code> 相同（对应目录内的 <code className="font-mono">.mcpignore</code>）。点击下方常用模板快速添加：
          </div>
          <Space size={6} wrap>
            {IGNORE_TEMPLATES.map((tpl) => (
              <Button key={tpl} size="small" onClick={() => appendIgnoreRule(tpl)}>
                + {tpl}
              </Button>
            ))}
          </Space>
          <Input.TextArea
            rows={10}
            className="font-mono"
            value={ignoreModal?.content || ''}
            onChange={(e) =>
              ignoreModal && setIgnoreModal({ ...ignoreModal, content: e.target.value })
            }
            placeholder={'# 每行一条忽略规则\n.env\n*.pem\nnode_modules/\n'}
          />
        </Space>
      </Modal>

      <FolderDetailDrawer
        folder={detailFolder}
        initialTab={detailTab}
        connections={tokens}
        policies={policies}
        onClose={() => {
          setDetailFolder(null);
          if (params.folder) navigate('folders');
        }}
        onUpdated={load}
      />
    </Space>
  );
};
