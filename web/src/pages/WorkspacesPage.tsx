import React, { useCallback, useEffect, useState } from 'react';
import {
  Button,
  Card,
  Collapse,
  Dropdown,
  Form,
  Input,
  Modal,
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
  BookOutlined,
  CheckSquareOutlined,
  ClockCircleOutlined,
  CopyOutlined,
  DeleteOutlined,
  EditOutlined,
  FileTextOutlined,
  FolderOpenOutlined,
  FolderOutlined,
  LinkOutlined,
  MoreOutlined,
  PlusOutlined,
  SafetyCertificateOutlined,
  SearchOutlined,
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
import { ProjectDetailView, ProjectWorkbenchTab } from './workspaces/ProjectDetailView';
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
  const [detailTab, setDetailTab] = useState<ProjectWorkbenchTab>('tasks');
  const [searchKw, setSearchKw] = useState('');
  const [permFilter, setPermFilter] = useState<'all' | 'RW' | 'RO'>('all');
  const [addOpen, setAddOpen] = useState(false);
  const [editingWs, setEditingWs] = useState<WorkspaceItem | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<WorkspaceItem | null>(null);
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

  const openProjectWorkbench = (ws: WorkspaceItem, tab: ProjectWorkbenchTab = 'tasks') => {
    setDetailTab(tab);
    setDetailFolder(ws);
    navigate('folders', { folder: ws.name, tab });
  };

  useEffect(() => {
    if (!params.folder) {
      setDetailFolder(null);
      return;
    }
    if (list.length === 0) return;
    const found = list.find((w) => w.name === params.folder);
    if (found) {
      setDetailFolder(found);
      const rawTab = params.tab;
      if (rawTab === 'tasks' || rawTab === 'timeline' || rawTab === 'skills' || rawTab === 'overview') {
        setDetailTab(rawTab);
      } else if (rawTab === 'conversations') {
        setDetailTab('timeline');
      }
    }
  }, [params.folder, params.tab, list]);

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

  const totalRwCount = list.filter((w) => w.permission === 'RW').length;
  const totalOpenTasks = Object.values(openTaskCounts).reduce((a, b) => a + b, 0);
  const totalSkills = Object.values(skillCounts).reduce((a, b) => a + b, 0);

  const filteredList = list.filter((w) => {
    if (permFilter !== 'all' && w.permission !== permFilter) return false;
    const kw = searchKw.trim().toLowerCase();
    if (!kw) return true;
    return (
      w.name.toLowerCase().includes(kw) ||
      w.path.toLowerCase().includes(kw) ||
      (w.description || '').toLowerCase().includes(kw) ||
      (w.aliases || []).some((a) => a.toLowerCase().includes(kw))
    );
  });

  const modals = (
    <>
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

      <Modal
        title={`移除项目文件夹「${deleteTarget?.name || ''}」？`}
        open={!!deleteTarget}
        okText="确认移除"
        okButtonProps={{ danger: true }}
        cancelText="取消"
        onOk={async () => {
          if (!deleteTarget) return;
          const name = deleteTarget.name;
          setDeleteTarget(null);
          await handleDelete(name);
        }}
        onCancel={() => setDeleteTarget(null)}
      >
        <div className="text-14 text-secondary">
          移除后 AI 将无法再访问此目录，但<strong className="text-primary">不会删除本机上的任何文件</strong>。
        </div>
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
    </>
  );

  // Level 2: Full-page Project Workbench (replaces the old cramped Drawer)
  if (detailFolder) {
    return (
      <>
        <ProjectDetailView
          folder={detailFolder}
          allFolders={list}
          initialTab={detailTab}
          openTaskCount={openTaskCounts[detailFolder.name] ?? 0}
          connections={tokens}
          policies={policies}
          onBack={() => {
            setDetailFolder(null);
            navigate('folders');
          }}
          onSelectFolder={(ws, tab) => openProjectWorkbench(ws, tab || detailTab)}
          onTabChange={(tab) => {
            setDetailTab(tab);
            navigate('folders', { folder: detailFolder.name, tab });
          }}
          onTogglePerm={(ws, checked) => handleTogglePerm(ws, checked)}
          onEditFolder={openEditModal}
          onOpenIgnore={openIgnoreEditor}
          onDeleteFolder={(name) => {
            handleDelete(name);
            navigate('folders');
          }}
          onUpdated={load}
        />
        {modals}
      </>
    );
  }

  return (
    <Space direction="vertical" size={16} style={{ width: '100%' }}>
      <PageHeader
        title="项目文件夹"
        description={
          isMobile
            ? '管理允许 AI 访问的本机目录与读写权限。'
            : '管理允许 AI 访问的本机代码仓库，或一键切换为跨项目任务看板。'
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
                  { label: '项目卡片', value: 'list', icon: <UnorderedListOutlined /> },
                  { label: '任务看板', value: 'kanban', icon: <AppstoreOutlined /> },
                ]}
              />
            )}
            <Button type="primary" icon={<PlusOutlined />} onClick={openAddModal}>
              添加文件夹
            </Button>
          </Space>
        }
      />

      {!isMobile && list.length > 0 && viewMode === 'list' && (
        <div className="ws-kpi-strip">
          <div
            className="ws-kpi-item clickable"
            onClick={() => setPermFilter('all')}
            style={permFilter === 'all' ? { borderColor: 'var(--color-primary)' } : undefined}
          >
            <div>
              <div className="text-12 text-secondary">已授权项目</div>
              <div className="text-24 fw-600 text-primary" style={{ marginTop: 2 }}>
                {list.length}
              </div>
            </div>
            <div
              className="ws-kpi-icon"
              style={{ background: 'var(--color-primary-bg)', color: 'var(--color-primary)' }}
            >
              <FolderOutlined />
            </div>
          </div>

          <div
            className="ws-kpi-item clickable"
            onClick={() => setPermFilter((p) => (p === 'RW' ? 'all' : 'RW'))}
            style={permFilter === 'RW' ? { borderColor: 'var(--color-primary)' } : undefined}
          >
            <div>
              <div className="text-12 text-secondary">可修改项目 (RW)</div>
              <div className="text-24 fw-600 text-primary" style={{ marginTop: 2 }}>
                {totalRwCount}
              </div>
            </div>
            <div
              className="ws-kpi-icon"
              style={{ background: 'var(--color-success-bg)', color: 'var(--color-success)' }}
            >
              <SafetyCertificateOutlined />
            </div>
          </div>

          <div
            className="ws-kpi-item clickable"
            onClick={() => {
              setViewMode('kanban');
              try {
                localStorage.setItem(VIEW_MODE_KEY, 'kanban');
              } catch {}
            }}
          >
            <div>
              <div className="text-12 text-secondary">进行中 / 待办任务</div>
              <div className="text-24 fw-600 text-primary" style={{ marginTop: 2 }}>
                {totalOpenTasks}
              </div>
            </div>
            <div
              className="ws-kpi-icon"
              style={{ background: 'var(--color-primary-bg)', color: 'var(--color-primary)' }}
            >
              <CheckSquareOutlined />
            </div>
          </div>

          <div className="ws-kpi-item">
            <div>
              <div className="text-12 text-secondary">项目级 Skills</div>
              <div className="text-24 fw-600 text-primary" style={{ marginTop: 2 }}>
                {totalSkills}
              </div>
            </div>
            <div
              className="ws-kpi-icon"
              style={{ background: 'var(--color-warning-bg)', color: 'var(--color-warning)' }}
            >
              <BookOutlined />
            </div>
          </div>
        </div>
      )}

      {!isMobile && viewMode === 'kanban' ? (
        <ProjectKanbanBoard
          workspaces={list}
          onTasksChanged={load}
          onOpenWorkspace={(ws) => openProjectWorkbench(ws, 'tasks')}
        />
      ) : loading && list.length === 0 ? (
        <Card>
          <Skeleton active paragraph={{ rows: 5 }} />
        </Card>
      ) : list.length === 0 ? (
        <Card>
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
        </Card>
      ) : (
        <>
          <div className="proj-index-filterbar">
            <Input
              size={isMobile ? 'middle' : 'small'}
              allowClear
              prefix={<SearchOutlined style={{ color: 'var(--text-tertiary)' }} />}
              placeholder="搜索项目名称、路径或别名..."
              value={searchKw}
              onChange={(e) => setSearchKw(e.target.value)}
              style={{ flex: 1, maxWidth: isMobile ? '100%' : 320 }}
            />
            <div className="mobile-status-grid-3" style={{ maxWidth: isMobile ? '100%' : 240 }}>
              {(
                [
                  { value: 'all', label: `全部 (${list.length})` },
                  { value: 'RW', label: `可修改 (${totalRwCount})` },
                  { value: 'RO', label: `只读 (${list.length - totalRwCount})` },
                ] as const
              ).map((opt) => (
                <button
                  key={opt.value}
                  type="button"
                  className={`mobile-grid-btn inline${permFilter === opt.value ? ' active' : ''}`}
                  onClick={() => setPermFilter(opt.value)}
                >
                  <span>{opt.label}</span>
                </button>
              ))}
            </div>
          </div>

          {filteredList.length === 0 ? (
            <Card>
              <EmptyState
                icon={<SearchOutlined />}
                title="没有匹配的项目文件夹"
                description="换个关键词或切换权限筛选条件试试。"
                action={
                  <Button
                    onClick={() => {
                      setSearchKw('');
                      setPermFilter('all');
                    }}
                  >
                    清除筛选
                  </Button>
                }
              />
            </Card>
          ) : isMobile ? (
            <div className="mobile-ws-card-list">
              {filteredList.map((rec) => {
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
                  danger: true,
                  icon: <DeleteOutlined />,
                  label: '移除文件夹',
                  onClick: () => setDeleteTarget(rec),
                },
              ];
              return (
                <div
                  key={rec.name}
                  className="mobile-ws-card"
                  onClick={() => openProjectWorkbench(rec, 'tasks')}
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
                              openProjectWorkbench(rec, 'tasks');
                            }}
                          >
                            {openTaskCounts[rec.name]} 个待办
                          </Tag>
                        )}
                        {(skillCounts[rec.name] ?? 0) > 0 && (
                          <Tag
                            color="geekblue"
                            style={{ margin: 0, fontSize: 11 }}
                            onClick={(e) => {
                              e.stopPropagation();
                              openProjectWorkbench(rec, 'skills');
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
                        <Button size="small" type="text" aria-label={`更多操作：${rec.name}`} icon={<MoreOutlined />} />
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
          <div className="pc-ws-grid">
            {filteredList.map((rec) => {
              const sm = snapMeta[rec.name];
              const latest = sm?.latest || auditLatest[rec.name];
              const conns = getConnsForFolder(rec.name);
              const openCnt = openTaskCounts[rec.name] ?? 0;
              const skCnt = skillCounts[rec.name] ?? 0;
              const isRw = rec.permission === 'RW';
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
                  danger: true,
                  icon: <DeleteOutlined />,
                  label: '移除文件夹',
                  onClick: () => setDeleteTarget(rec),
                },
              ];
              return (
                <div
                  key={rec.name}
                  className="pc-ws-card"
                  onClick={() => openProjectWorkbench(rec, 'tasks')}
                >
                  <div className="pc-ws-card-head">
                    <div style={{ display: 'flex', alignItems: 'center', gap: 11, minWidth: 0 }}>
                      <div className={`pc-ws-avatar${isRw ? '' : ' ro'}`}>
                        <FolderOutlined />
                      </div>
                      <div style={{ minWidth: 0 }}>
                        <Space size={6} wrap>
                          <span className="text-15 fw-600 text-primary" style={{ fontSize: 15 }}>
                            {rec.name}
                          </span>
                          {rec.aliases?.slice(0, 2).map((al) => (
                            <Tag key={al} style={{ margin: 0, fontSize: 11 }}>
                              {al}
                            </Tag>
                          ))}
                        </Space>
                        {rec.description && (
                          <div
                            className="text-12 text-secondary"
                            style={{
                              marginTop: 2,
                              overflow: 'hidden',
                              textOverflow: 'ellipsis',
                              whiteSpace: 'nowrap',
                              maxWidth: 210,
                            }}
                          >
                            {rec.description}
                          </div>
                        )}
                      </div>
                    </div>

                    <Space size={6} onClick={(e) => e.stopPropagation()}>
                      <Tooltip title={isRw ? '当前可修改，点击切换为只读' : '当前只读，点击允许 AI 修改'}>
                        <Switch
                          size="small"
                          checked={isRw}
                          onChange={(checked) => handleTogglePerm(rec, checked)}
                        />
                      </Tooltip>
                      <Dropdown menu={{ items }} trigger={['click']} placement="bottomRight">
                        <Button size="small" type="text" aria-label={`更多操作：${rec.name}`} icon={<MoreOutlined />} />
                      </Dropdown>
                    </Space>
                  </div>

                  <Tooltip title={`点击复制路径：${rec.path}`}>
                    <div
                      className="pc-ws-path"
                      onClick={(e) => {
                        e.stopPropagation();
                        navigator.clipboard?.writeText(rec.path);
                        message.success('已复制目录路径');
                      }}
                    >
                      {rec.path}
                    </div>
                  </Tooltip>

                  <div className="pc-ws-card-foot">
                    <Space size={6} wrap onClick={(e) => e.stopPropagation()}>
                      <button
                        type="button"
                        className={`pc-ws-pill-btn${openCnt > 0 ? ' highlight-blue' : ''}`}
                        onClick={() => openProjectWorkbench(rec, 'tasks')}
                      >
                        <CheckSquareOutlined />
                        <span>{openCnt > 0 ? `${openCnt} 个待办` : '待办任务'}</span>
                      </button>
                      <button
                        type="button"
                        className="pc-ws-pill-btn"
                        onClick={() => openProjectWorkbench(rec, 'timeline')}
                      >
                        <ClockCircleOutlined />
                        <span>时间线</span>
                      </button>
                      <button
                        type="button"
                        className="pc-ws-pill-btn"
                        onClick={() => openProjectWorkbench(rec, 'skills')}
                      >
                        <BookOutlined />
                        <span>{skCnt > 0 ? `${skCnt} Skills` : 'Skills'}</span>
                      </button>
                      {conns.length > 0 && (
                        <Tooltip title={conns.map((c) => c.name).join('、')}>
                          <button
                            type="button"
                            className="pc-ws-pill-btn"
                            onClick={() => navigate('connections', { conn: conns[0].name })}
                          >
                            <LinkOutlined />
                            <span>{conns.length} 连接</span>
                          </button>
                        </Tooltip>
                      )}
                    </Space>

                    <span className="text-12 text-tertiary">
                      {latest ? <RelativeTime value={latest} /> : isRw ? '可修改' : '只读'}
                    </span>
                  </div>
                </div>
              );
            })}
          </div>
          )}
        </>
      )}

      {modals}
    </Space>
  );
};
