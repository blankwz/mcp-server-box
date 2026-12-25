import { createElement, useCallback, useDeferredValue, useEffect, useMemo, useState } from 'react';
import { Button, Form, Space, message } from 'antd';
import {
  AuditRecord,
  PoliciesOverview,
  PolicyProfile,
  SnapshotItem,
  TokenItem,
  WorkspaceItem,
  apiFetch,
} from '../../api';
import { useNavigation } from '../../utils/navigation';
import type { ProjectWorkbenchTab } from './ProjectDetailView';
import type { ProjectTasksResp } from './taskTypes';

export const LIST_LAYOUT_KEY = 'mcp_box_projects_layout_v3';

export function useWorkspacesController() {
  const { params, navigate } = useNavigation();

  const [list, setList] = useState<WorkspaceItem[]>([]);
  const [tokens, setTokens] = useState<TokenItem[]>([]);
  const [policies, setPolicies] = useState<PolicyProfile[]>([]);
  const [latestMap, setLatestMap] = useState<Record<string, string>>({});
  const [taskCounts, setTaskCounts] = useState<
    Record<string, { open: number; inProgress: number }>
  >({});
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);

  const [layoutMode, setLayoutMode] = useState<'table' | 'cards'>(() => {
    try {
      return localStorage.getItem(LIST_LAYOUT_KEY) === 'cards' ? 'cards' : 'table';
    } catch {
      return 'table';
    }
  });
  const [detailFolder, setDetailFolder] = useState<WorkspaceItem | null>(null);
  const [detailTab, setDetailTab] = useState<ProjectWorkbenchTab>('overview');
  const [searchKw, setSearchKw] = useState('');
  const [permFilter, setPermFilter] = useState<'all' | 'RW' | 'RO'>('all');

  const [addOpen, setAddOpen] = useState(false);
  const [editingWs, setEditingWs] = useState<WorkspaceItem | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<WorkspaceItem | null>(null);
  const [ignoreModal, setIgnoreModal] = useState<{ name: string; content: string } | null>(null);
  const [browseOpen, setBrowseOpen] = useState(false);
  const [form] = Form.useForm();

  const load = useCallback(async (isInitial = false) => {
    if (isInitial) setLoading(true);
    setLoadError(null);
    try {
      const [wsList, tokList, polOverview, snaps, audits] = await Promise.all([
        apiFetch<WorkspaceItem[]>('/api/admin/workspaces'),
        apiFetch<TokenItem[]>('/api/admin/tokens').catch(() => [] as TokenItem[]),
        apiFetch<PoliciesOverview>('/api/admin/policies').catch(() => ({
          policies: [] as PolicyProfile[],
          max_output_bytes: 32768,
          shell_timeout_secs: 30,
        })),
        apiFetch<SnapshotItem[]>('/api/admin/snapshots?limit=200').catch(() => [] as SnapshotItem[]),
        apiFetch<AuditRecord[]>('/api/admin/audits?limit=200').catch(() => [] as AuditRecord[]),
      ]);
      setList(wsList);
      setTokens(tokList);
      setPolicies(polOverview.policies);

      const latest: Record<string, string> = {};
      for (const s of snaps) {
        if (s.workspace && !latest[s.workspace]) latest[s.workspace] = s.timestamp;
      }
      for (const a of audits) {
        if (a.workspace) {
          const cur = latest[a.workspace];
          if (!cur || new Date(a.timestamp).getTime() > new Date(cur).getTime()) {
            latest[a.workspace] = a.timestamp;
          }
        }
      }
      setLatestMap(latest);

      const taskResps = await Promise.all(
        wsList.map((w) =>
          apiFetch<ProjectTasksResp>(`/api/admin/workspaces/${encodeURIComponent(w.name)}/tasks`)
            .then((r) => {
              const arr = r.tasks || [];
              return {
                name: w.name,
                open: arr.filter((t) => t.status !== 'done').length,
                inProgress: arr.filter((t) => t.status === 'in_progress').length,
              };
            })
            .catch(() => ({ name: w.name, open: 0, inProgress: 0 }))
        )
      );
      const tc: Record<string, { open: number; inProgress: number }> = {};
      for (const tr of taskResps) {
        tc[tr.name] = { open: tr.open, inProgress: tr.inProgress };
      }
      setTaskCounts(tc);
    } catch (e: unknown) {
      setLoadError(e instanceof Error ? e.message : '加载项目列表失败');
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load(true);
  }, [load]);

  const openProjectWorkbench = (ws: WorkspaceItem, tab: ProjectWorkbenchTab = 'overview') => {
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
      if (
        rawTab === 'overview' ||
        rawTab === 'kanban' ||
        rawTab === 'tasks' ||
        rawTab === 'timeline' ||
        rawTab === 'settings'
      ) {
        setDetailTab(rawTab);
      } else if (rawTab === 'skills') {
        setDetailTab('settings');
      } else {
        setDetailTab('overview');
      }
    }
  }, [params.folder, params.tab, list]);

  useEffect(() => {
    if (!detailFolder) return;
    const updated = list.find((w) => w.name === detailFolder.name);
    if (updated) setDetailFolder(updated);
  }, [list, detailFolder]);

  const openAddModal = () => {
    setEditingWs(null);
    form.resetFields();
    form.setFieldsValue({ allowWrite: true, name: '', path: '', aliases: '', description: '' });
    setAddOpen(true);
  };

  const openEditModal = (ws: WorkspaceItem) => {
    setEditingWs(ws);
    form.setFieldsValue({
      name: ws.name,
      path: ws.path,
      allowWrite: ws.permission === 'RW',
      aliases: (ws.aliases || []).join(', '),
      description: ws.description || '',
    });
    setAddOpen(true);
  };

  const handleSave = async () => {
    const vals = await form.validateFields();
    const cleanedPath = String(vals.path || '').replace(/[\\/]+$/, '');
    const parsedAliases: string[] = Array.isArray(vals.aliases)
      ? vals.aliases.map((s: unknown) => String(s).trim()).filter(Boolean)
      : String(vals.aliases || '')
          .split(/[,，/、]+/)
          .map((s) => s.trim())
          .filter(Boolean);
    const autoName =
      vals.name?.trim() ||
      cleanedPath.split(/[\\/]/).filter(Boolean).pop() ||
      parsedAliases[0] ||
      'project';
    const permission: 'RO' | 'RW' = vals.allowWrite ? 'RW' : 'RO';
    try {
      if (editingWs) {
        await apiFetch(`/api/admin/workspaces/${encodeURIComponent(editingWs.name)}`, {
          method: 'PUT',
          body: JSON.stringify({
            path: vals.path,
            permission,
            description: vals.description || '',
            aliases: parsedAliases,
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
            aliases: parsedAliases,
          }),
        });
        message.success(`已添加文件夹「${autoName}」`);
      }
      setAddOpen(false);
      setEditingWs(null);
      form.resetFields();
      await load(false);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存失败');
    }
  };

  const handleTogglePerm = async (ws: WorkspaceItem, checked: boolean, isUndo = false) => {
    const next: 'RO' | 'RW' = checked ? 'RW' : 'RO';
    try {
      await apiFetch(`/api/admin/workspaces/${encodeURIComponent(ws.name)}`, {
        method: 'PUT',
        body: JSON.stringify({ permission: next }),
      });
      await load(false);
      const key = `ws_perm_${ws.name}`;
      if (isUndo) {
        message.info({ key, content: `已恢复 ${ws.name} 为${next === 'RW' ? '可修改' : '只读'}` });
      } else {
        message.success({
          key,
          duration: 5,
          content: createElement(
            Space,
            { size: 8 },
            createElement('span', null, `${ws.name} 已设为「${next === 'RW' ? '可修改' : '只读'}」`),
            createElement(
              Button,
              {
                type: 'link',
                size: 'small',
                onClick: () => {
                  message.destroy(key);
                  void handleTogglePerm(ws, !checked, true);
                },
              },
              '撤销'
            )
          ),
        });
      }
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '修改权限失败');
    }
  };

  const handleDelete = async (name: string) => {
    try {
      await apiFetch(`/api/admin/workspaces/${encodeURIComponent(name)}`, { method: 'DELETE' });
      message.success(`已移除文件夹「${name}」`);
      if (detailFolder?.name === name) {
        setDetailFolder(null);
        navigate('folders');
      }
      setDeleteTarget(null);
      await load(false);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '移除失败');
    }
  };

  const openIgnoreEditor = async (name: string) => {
    try {
      const data = await apiFetch<{ workspace: string; content: string }>(
        `/api/admin/workspaces/${encodeURIComponent(name)}/mcpignore`
      );
      setIgnoreModal({ name, content: data.content });
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '读取 .mcpignore 失败');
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
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存失败');
    }
  };

  const getConnsForWs = useCallback(
    (wsName: string) =>
      tokens.filter(
        (t) =>
          !t.revoked &&
          (!t.allowed_workspaces ||
            t.allowed_workspaces.length === 0 ||
            t.allowed_workspaces.includes(wsName))
      ),
    [tokens]
  );

  const deferredSearchKw = useDeferredValue(searchKw);

  const filteredList = useMemo(() => {
    const kw = deferredSearchKw.trim().toLowerCase();
    return list.filter((w) => {
      if (permFilter !== 'all' && w.permission !== permFilter) return false;
      if (!kw) return true;
      return (
        w.name.toLowerCase().includes(kw) ||
        w.path.toLowerCase().includes(kw) ||
        (w.description || '').toLowerCase().includes(kw) ||
        (w.aliases || []).some((a) => a.toLowerCase().includes(kw))
      );
    });
  }, [list, permFilter, deferredSearchKw]);

  return {
    navigate,
    list,
    tokens,
    policies,
    latestMap,
    taskCounts,
    loading,
    loadError,
    layoutMode,
    setLayoutMode,
    detailFolder,
    detailTab,
    setDetailTab,
    searchKw,
    setSearchKw,
    permFilter,
    setPermFilter,
    addOpen,
    setAddOpen,
    editingWs,
    setEditingWs,
    deleteTarget,
    setDeleteTarget,
    ignoreModal,
    setIgnoreModal,
    browseOpen,
    setBrowseOpen,
    form,
    load,
    openProjectWorkbench,
    openAddModal,
    openEditModal,
    handleSave,
    handleTogglePerm,
    handleDelete,
    openIgnoreEditor,
    saveIgnore,
    getConnsForWs,
    filteredList,
  };
}
