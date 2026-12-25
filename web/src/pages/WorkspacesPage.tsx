import { Button, Segmented, Switch, Table, Tooltip, message } from 'antd';
import type { ColumnsType } from 'antd/es/table';
import {
  AppstoreOutlined,
  CopyOutlined,
  DeleteOutlined,
  EditOutlined,
  FileTextOutlined,
  PlusOutlined,
  UnorderedListOutlined,
} from '@ant-design/icons';
import { WorkspaceItem } from '../api';
import {
  ActionMenu,
  ActionMenuItem,
  EmptyState,
  FilterBar,
  ListSkeleton,
  PageHeader,
  RelativeTime,
  StatusChip,
} from '../components/ui';
import { useResponsive } from '../utils/responsive';
import { useListKeyboardNav } from '../utils/useListKeyboardNav';
import { copyTextToClipboard } from '../utils/clipboard';
import { ProjectDetailView } from './workspaces/ProjectDetailView';
import { WorkspaceModals } from './workspaces/WorkspaceModals';
import { LIST_LAYOUT_KEY, useWorkspacesController } from './workspaces/useWorkspacesController';
import styles from './workspaces/workspaces.module.css';

export function WorkspacesPage() {
  const { isMobile } = useResponsive();
  const ctrl = useWorkspacesController();
  const kbdNav = useListKeyboardNav({
    items: ctrl.filteredList,
    enabled: !ctrl.detailFolder && !ctrl.addOpen && !ctrl.browseOpen && !ctrl.ignoreModal && !ctrl.deleteTarget,
    onOpen: (rec) => ctrl.openProjectWorkbench(rec, 'overview'),
  });

  const buildRowActions = (rec: WorkspaceItem): ActionMenuItem[] => [
    {
      key: 'edit',
      label: '编辑项目信息',
      icon: <EditOutlined />,
      onClick: () => ctrl.openEditModal(rec),
    },
    {
      key: 'ignore',
      label: '对 AI 隐藏的文件 (.mcpignore)',
      icon: <FileTextOutlined />,
      onClick: () => void ctrl.openIgnoreEditor(rec.name),
    },
    {
      key: 'prompt',
      label: '复制给 AI 的提示语',
      icon: <CopyOutlined />,
      onClick: async () => {
        const aliasText = rec.aliases?.length ? `（别名：${rec.aliases.join(' / ')}）` : '';
        const ok = await copyTextToClipboard(
          `请在项目文件夹「${rec.name}」${aliasText}中帮我处理以下任务：`
        );
        if (ok) {
          message.success('已复制提示语');
        } else {
          message.error('复制失败，请手动选中复制');
        }
      },
    },
    {
      key: 'delete',
      label: '移除文件夹',
      icon: <DeleteOutlined />,
      danger: true,
      onClick: () => ctrl.setDeleteTarget(rec),
    },
  ];

  const modals = (
    <WorkspaceModals
      form={ctrl.form}
      addOpen={ctrl.addOpen}
      editingWs={ctrl.editingWs}
      onCancelAdd={() => {
        ctrl.setAddOpen(false);
        ctrl.setEditingWs(null);
      }}
      onSaveAdd={() => void ctrl.handleSave()}
      browseOpen={ctrl.browseOpen}
      onOpenBrowse={() => ctrl.setBrowseOpen(true)}
      onCancelBrowse={() => ctrl.setBrowseOpen(false)}
      onConfirmBrowse={(dir) => {
        ctrl.form.setFieldValue('path', dir);
        if (!ctrl.editingWs) {
          const base = dir.replace(/[\\/]+$/, '').split(/[\\/]/).filter(Boolean).pop();
          if (base) ctrl.form.setFieldValue('name', base);
        }
        ctrl.setBrowseOpen(false);
      }}
      ignoreModal={ctrl.ignoreModal}
      onChangeIgnore={(content) =>
        ctrl.ignoreModal && ctrl.setIgnoreModal({ name: ctrl.ignoreModal.name, content })
      }
      onCancelIgnore={() => ctrl.setIgnoreModal(null)}
      onSaveIgnore={() => void ctrl.saveIgnore()}
      deleteTarget={ctrl.deleteTarget}
      onCancelDelete={() => ctrl.setDeleteTarget(null)}
      onConfirmDelete={(name) => void ctrl.handleDelete(name)}
    />
  );

  if (ctrl.detailFolder) {
    return (
      <>
        <ProjectDetailView
          folder={ctrl.detailFolder}
          allFolders={ctrl.list}
          initialTab={ctrl.detailTab}
          openTaskCount={ctrl.taskCounts[ctrl.detailFolder.name]?.open ?? 0}
          connections={ctrl.tokens}
          policies={ctrl.policies}
          onBack={() => ctrl.navigate('folders')}
          onSelectFolder={(ws, tab) => ctrl.openProjectWorkbench(ws, tab || 'overview')}
          onTabChange={(tab) => {
            ctrl.setDetailTab(tab);
            ctrl.navigate('folders', { folder: ctrl.detailFolder!.name, tab });
          }}
          onTogglePerm={(ws, checked) => void ctrl.handleTogglePerm(ws, checked)}
          onEditFolder={ctrl.openEditModal}
          onOpenIgnore={(wsName) => void ctrl.openIgnoreEditor(wsName)}
          onDeleteFolder={(wsName) => {
            const target = ctrl.list.find((w) => w.name === wsName);
            if (target) ctrl.setDeleteTarget(target);
          }}
          onUpdated={() => void ctrl.load(false)}
        />
        {modals}
      </>
    );
  }

  const copyProjectRef = async (rec: WorkspaceItem, e?: React.MouseEvent) => {
    e?.stopPropagation();
    const target = rec.aliases?.[0] || rec.name;
    const ok = await copyTextToClipboard(target);
    if (ok) {
      message.success(`已复制「${target}」`);
    } else {
      message.error('复制失败，请手动选中复制');
    }
  };

  const columns: ColumnsType<WorkspaceItem> = [
    {
      title: '名称 / 别名 / 路径',
      key: 'name',
      render: (_, rec) => {
        const aliasLabel = rec.aliases?.length ? rec.aliases.join(' / ') : '';
        const copyTarget = rec.aliases?.[0] || rec.name;
        return (
          <div className={styles.projectCell}>
            <div className="mb-row-wrap">
              <span className={styles.projectName}>{rec.name}</span>
              {aliasLabel && <StatusChip tone="accent">{aliasLabel}</StatusChip>}
              <Tooltip title={`快捷复制「${copyTarget}」给 AI 使用`}>
                <Button
                  type="text"
                  size="small"
                  icon={<CopyOutlined />}
                  aria-label={`复制 ${copyTarget}`}
                  onClick={(e) => copyProjectRef(rec, e)}
                />
              </Tooltip>
            </div>
            <span className={styles.projectPath} title={rec.path}>
              {rec.path}
            </span>
          </div>
        );
      },
    },
    {
      title: '权限',
      key: 'perm',
      width: 150,
      render: (_, rec) => (
        <div className="mb-row" onClick={(e) => e.stopPropagation()}>
          <Switch
            size="small"
            checked={rec.permission === 'RW'}
            onChange={(checked) => void ctrl.handleTogglePerm(rec, checked)}
          />
          <StatusChip tone={rec.permission === 'RW' ? 'accent' : 'neutral'}>
            {rec.permission === 'RW' ? '可修改' : '只读'}
          </StatusChip>
        </div>
      ),
    },
    {
      title: '可访问连接',
      key: 'conns',
      width: 140,
      render: (_, rec) => {
        const conns = ctrl.getConnsForWs(rec.name);
        return (
          <Tooltip title={conns.length > 0 ? conns.map((c) => c.name).join('、') : '暂无连接'}>
            <Button
              type="link"
              size="small"
              onClick={(e) => {
                e.stopPropagation();
                ctrl.navigate('connections');
              }}
            >
              {conns.length} 个连接
            </Button>
          </Tooltip>
        );
      },
    },
    {
      title: '进行中任务',
      key: 'tasks',
      width: 140,
      render: (_, rec) => {
        const stat = ctrl.taskCounts[rec.name] || { open: 0, inProgress: 0 };
        return (
          <span className="mb-text-sm mb-muted mb-tabular">
            {stat.inProgress > 0 ? `${stat.inProgress} 进行中` : `${stat.open} 待办`}
          </span>
        );
      },
    },
    {
      title: '最近活动',
      key: 'latest',
      width: 140,
      render: (_, rec) =>
        ctrl.latestMap[rec.name] ? (
          <RelativeTime value={ctrl.latestMap[rec.name]} />
        ) : (
          <span className="mb-text-xs mb-tertiary">暂无活动</span>
        ),
    },
    {
      title: '',
      key: 'actions',
      width: 56,
      align: 'right',
      render: (_, rec) => <ActionMenu items={buildRowActions(rec)} />,
    },
  ];

  const rwCount = ctrl.list.filter((w) => w.permission === 'RW').length;
  const roCount = ctrl.list.length - rwCount;
  const showCardToggle = !isMobile && ctrl.list.length > 8;
  const effectiveLayout = isMobile ? 'cards' : showCardToggle ? ctrl.layoutMode : 'table';

  return (
    <div className="mb-stack-16">
      <PageHeader
        title="项目"
        description="管理本机允许 AI 访问的代码目录，点击任意项目进入工作台。"
        actions={
          <Button type="primary" icon={<PlusOutlined />} onClick={ctrl.openAddModal}>
            添加文件夹
          </Button>
        }
      />

      <FilterBar
        searchValue={ctrl.searchKw}
        searchPlaceholder="搜索项目名称、路径或别名…"
        onSearchChange={ctrl.setSearchKw}
        chips={[
          { key: 'all', label: '全部', count: ctrl.list.length },
          { key: 'RW', label: '可修改', count: rwCount },
          { key: 'RO', label: '只读', count: roCount },
        ]}
        activeChip={ctrl.permFilter}
        onChipChange={(k) => ctrl.setPermFilter(k as 'all' | 'RW' | 'RO')}
        hasActiveFilter={ctrl.permFilter !== 'all' || ctrl.searchKw.trim().length > 0}
        onClear={() => {
          ctrl.setPermFilter('all');
          ctrl.setSearchKw('');
        }}
        resultCount={ctrl.filteredList.length}
        resultUnit="个项目"
        extra={
          showCardToggle ? (
            <Segmented
              size="small"
              value={ctrl.layoutMode}
              onChange={(v) => {
                const next = v as 'table' | 'cards';
                ctrl.setLayoutMode(next);
                try {
                  localStorage.setItem(LIST_LAYOUT_KEY, next);
                } catch {
                  // ignore
                }
              }}
              options={[
                { value: 'table', icon: <UnorderedListOutlined />, label: '表格' },
                { value: 'cards', icon: <AppstoreOutlined />, label: '卡片' },
              ]}
            />
          ) : undefined
        }
      />

      {ctrl.loadError ? (
        <div className="mb-surface">
          <EmptyState
            error
            title="加载项目列表失败"
            description={ctrl.loadError}
            onRetry={() => void ctrl.load(true)}
          />
        </div>
      ) : ctrl.loading && ctrl.list.length === 0 ? (
        <ListSkeleton rows={4} />
      ) : ctrl.filteredList.length === 0 ? (
        <div className="mb-surface">
          <EmptyState
            title={ctrl.list.length === 0 ? '还没有添加项目文件夹' : '未找到匹配的项目'}
            description={
              ctrl.list.length === 0
                ? '添加本机代码目录后，AI 才能在权限控制下读取或修改项目。'
                : '试试更换搜索关键词或清空筛选条件。'
            }
            action={
              ctrl.list.length === 0 ? (
                <Button onClick={ctrl.openAddModal}>添加文件夹</Button>
              ) : undefined
            }
          />
        </div>
      ) : effectiveLayout === 'table' ? (
        <div className="mb-surface">
          <Table
            rowKey="name"
            pagination={false}
            dataSource={ctrl.filteredList}
            columns={columns}
            rowClassName={(_, idx) =>
              idx === kbdNav.activeIndex ? 'clickable-row mb-kbd-active' : 'clickable-row'
            }
            onRow={(rec) => ({
              onClick: () => ctrl.openProjectWorkbench(rec, 'overview'),
            })}
          />
        </div>
      ) : (
        <div className={styles.projectCardGrid}>
          {ctrl.filteredList.map((rec, idx) => {
            const conns = ctrl.getConnsForWs(rec.name);
            const stat = ctrl.taskCounts[rec.name] || { open: 0, inProgress: 0 };
            return (
              <div
                key={rec.name}
                className={
                  idx === kbdNav.activeIndex
                    ? `${styles.projectCard} mb-kbd-active`
                    : styles.projectCard
                }
                onClick={() => ctrl.openProjectWorkbench(rec, 'overview')}
              >
                <div className="mb-row-between">
                  <div className="mb-row-wrap">
                    <span className={styles.projectName}>{rec.name}</span>
                    {rec.aliases && rec.aliases.length > 0 && (
                      <StatusChip tone="accent">{rec.aliases.join(' / ')}</StatusChip>
                    )}
                    <Tooltip title={`快捷复制「${rec.aliases?.[0] || rec.name}」`}>
                      <Button
                        type="text"
                        size="small"
                        icon={<CopyOutlined />}
                        aria-label={`复制 ${rec.aliases?.[0] || rec.name}`}
                        onClick={(e) => copyProjectRef(rec, e)}
                      />
                    </Tooltip>
                  </div>
                  <div className="mb-row" onClick={(e) => e.stopPropagation()}>
                    <Switch
                      size="small"
                      checked={rec.permission === 'RW'}
                      onChange={(checked) => void ctrl.handleTogglePerm(rec, checked)}
                    />
                    <ActionMenu items={buildRowActions(rec)} />
                  </div>
                </div>
                <span className={styles.projectPath} title={rec.path}>
                  {rec.path}
                </span>
                <div className={styles.cardFoot}>
                  <span className="mb-text-xs mb-muted mb-tabular">
                    {conns.length} 个连接 · {stat.open} 待办
                  </span>
                  {ctrl.latestMap[rec.name] ? (
                    <RelativeTime value={ctrl.latestMap[rec.name]} />
                  ) : (
                    <StatusChip tone={rec.permission === 'RW' ? 'accent' : 'neutral'}>
                      {rec.permission === 'RW' ? '可修改' : '只读'}
                    </StatusChip>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      )}

      {modals}
    </div>
  );
}
