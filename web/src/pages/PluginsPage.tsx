import { useCallback, useEffect, useMemo, useState } from 'react';
import { Button, Popconfirm, Segmented, Switch, Tooltip, message } from 'antd';
import {
  AppstoreOutlined,
  BarChartOutlined,
  CloudDownloadOutlined,
  CloudServerOutlined,
  CodeOutlined,
  CopyOutlined,
  DeleteOutlined,
  ExportOutlined,
  GlobalOutlined,
  InfoCircleOutlined,
  MessageOutlined,
  PlusOutlined,
  ReloadOutlined,
  RobotOutlined,
  SearchOutlined,
  ToolOutlined,
} from '@ant-design/icons';
import { DiscoverPluginItem, LoadedPlugin, apiFetch } from '../api';
import {
  Banner,
  EmptyState,
  FilterBar,
  ListSkeleton,
  PageHeader,
  Section,
  StatusChip,
} from '../components/ui';
import { useNavigation } from '../utils/navigation';
import { MagpieSandboxFrame } from './plugins/MagpieSandboxFrame';
import {
  LocalMagpieData,
  PluginDetailData,
  PluginDetailModals,
  PluginDetailTarget,
} from './plugins/PluginDetailModals';
import styles from './plugins/plugins.module.css';

const KIND_LABELS: Record<string, string> = {
  page: '页面',
  tools: 'MCP 工具',
  middleware: '中间件',
  provider: '模型源',
  agent: 'Agent',
  privacy: '隐私模型',
};

const DEV_BUILTIN_IDS = new Set([
  'ai-chat',
  'sessions-usage',
  'protocol-bridge',
  'rustxng',
  'ops-toolbox',
  'channels',
]);

function isDevPlugin(p: LoadedPlugin): boolean {
  return p.source_type === 'local' || DEV_BUILTIN_IDS.has(p.id);
}

export function renderPluginIcon(icon?: string | null, kind?: string) {
  if (
    icon &&
    (icon.startsWith('https://') || icon.startsWith('http://') || icon.startsWith('data:image/'))
  ) {
    return <img src={icon} alt="" className={styles.iconImg} />;
  }
  switch (icon) {
    case 'robot':
      return <RobotOutlined />;
    case 'bar-chart':
      return <BarChartOutlined />;
    case 'cloud-server':
      return <CloudServerOutlined />;
    case 'copy':
      return <CopyOutlined />;
    case 'global':
      return <GlobalOutlined />;
    case 'search':
      return <SearchOutlined />;
    case 'tool':
      return <ToolOutlined />;
    case 'message':
      return <MessageOutlined />;
    default:
      if (kind === 'tools') return <ToolOutlined />;
      return <AppstoreOutlined />;
  }
}

type InstalledChip = 'all' | 'enabled' | 'has_page' | 'dev';

export function PluginsPage() {
  const { params, navigate, plugins, refreshPlugins, refreshStatus } = useNavigation();
  const [activeTab, setActiveTab] = useState<'installed' | 'discover'>(
    params.tab === 'discover' ? 'discover' : 'installed'
  );
  const [installedChip, setInstalledChip] = useState<InstalledChip>('all');
  const [discoverChip, setDiscoverChip] = useState<string>('all');
  const [onlyCompatible, setOnlyCompatible] = useState<boolean>(true);
  const [searchText, setSearchText] = useState<string>(params.q || '');

  const [mirrorsCn, setMirrorsCn] = useState(false);
  const [npmRegistry, setNpmRegistry] = useState('');
  const [togglingId, setTogglingId] = useState<string | null>(null);
  const [removingId, setRemovingId] = useState<string | null>(null);
  const [reloadingAll, setReloadingAll] = useState(false);
  const [localMagpieOpen, setLocalMagpieOpen] = useState(false);
  const [localMagpieLoading, setLocalMagpieLoading] = useState(false);
  const [localMagpieData, setLocalMagpieData] = useState<LocalMagpieData | null>(null);

  const [discoverItems, setDiscoverItems] = useState<DiscoverPluginItem[]>([]);
  const [discoverSource, setDiscoverSource] = useState<string>('');
  const [discoverLoading, setDiscoverLoading] = useState(false);
  const [installingSpec, setInstallingSpec] = useState<string | null>(null);

  const [addOpen, setAddOpen] = useState(false);
  const [addSpec, setAddSpec] = useState('');
  const [adding, setAdding] = useState(false);

  const [optionsPlugin, setOptionsPlugin] = useState<LoadedPlugin | null>(null);
  const [optionsDraft, setOptionsDraft] = useState('{}');
  const [savingOptions, setSavingOptions] = useState(false);

  const [detailTarget, setDetailTarget] = useState<PluginDetailTarget | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);
  const [detailData, setDetailData] = useState<PluginDetailData | null>(null);

  const openDetailDrawer = async (target: PluginDetailTarget) => {
    setDetailTarget(target);
    setDetailData(null);
    setDetailLoading(true);
    try {
      const data = await apiFetch<PluginDetailData>(
        `/api/admin/plugins/detail?spec=${encodeURIComponent(target.spec)}`
      );
      setDetailData(data);
    } catch {
      setDetailData(null);
    } finally {
      setDetailLoading(false);
    }
  };

  const loadMeta = useCallback(async () => {
    try {
      const res = await apiFetch<{
        plugins: LoadedPlugin[];
        mirrors_cn: boolean;
        npm_registry: string;
      }>('/api/admin/plugins');
      setMirrorsCn(!!res.mirrors_cn);
      setNpmRegistry(res.npm_registry || '');
    } catch {
      // ignore
    }
  }, []);

  const loadDiscover = useCallback(async () => {
    setDiscoverLoading(true);
    try {
      const res = await apiFetch<{
        items: DiscoverPluginItem[];
        source: string;
        mirrors_cn: boolean;
        npm_registry: string;
      }>('/api/admin/plugins/discover');
      setDiscoverItems(res.items || []);
      setDiscoverSource(res.source || '');
      setMirrorsCn(!!res.mirrors_cn);
      setNpmRegistry(res.npm_registry || '');
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '拉取插件市场失败');
    } finally {
      setDiscoverLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadMeta();
  }, [loadMeta]);

  useEffect(() => {
    if (activeTab === 'discover' && discoverItems.length === 0) {
      void loadDiscover();
    }
  }, [activeTab, discoverItems.length, loadDiscover]);

  const handleReloadAll = async () => {
    setReloadingAll(true);
    try {
      const res = await apiFetch<{ plugin_count: number; external_tool_count: number }>(
        '/api/admin/plugins/reload',
        { method: 'POST' }
      );
      await refreshPlugins();
      await refreshStatus();
      message.success(`已热重载 ${res.plugin_count} 个插件、${res.external_tool_count} 个外部工具`);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '热重载失败');
    } finally {
      setReloadingAll(false);
    }
  };

  const openLocalMagpieModal = async () => {
    setLocalMagpieOpen(true);
    setLocalMagpieLoading(true);
    try {
      const res = await apiFetch<LocalMagpieData>('/api/admin/plugins/local-magpie');
      setLocalMagpieData(res);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '扫描本机 Magpie 配置失败');
    } finally {
      setLocalMagpieLoading(false);
    }
  };

  const handleToggle = async (plugin: LoadedPlugin, next: boolean) => {
    setTogglingId(plugin.id);
    try {
      await apiFetch(`/api/admin/plugins/${encodeURIComponent(plugin.id)}/enabled`, {
        method: 'PUT',
        body: JSON.stringify({ enabled: next }),
      });
      message.success(next ? `已启用插件「${plugin.name}」` : `已停用插件「${plugin.name}」`);
      await refreshPlugins();
      await refreshStatus();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '切换失败');
    } finally {
      setTogglingId(null);
    }
  };

  const handleRemove = async (plugin: LoadedPlugin) => {
    setRemovingId(plugin.id);
    try {
      await apiFetch(`/api/admin/plugins/${encodeURIComponent(plugin.id)}`, {
        method: 'DELETE',
      });
      message.success(`已卸载插件「${plugin.name}」`);
      await refreshPlugins();
      await refreshStatus();
      if (discoverItems.length > 0) {
        setDiscoverItems((prev) =>
          prev.map((d) => (d.spec === plugin.spec ? { ...d, installed: false } : d))
        );
      }
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '卸载失败');
    } finally {
      setRemovingId(null);
    }
  };

  const handleInstallSpec = async (spec: string) => {
    const trimmed = spec.trim();
    if (!trimmed) {
      message.warning('请输入本地路径、npm 包名或 Git 仓库地址');
      return;
    }
    setInstallingSpec(trimmed);
    setAdding(true);
    try {
      const res = await apiFetch<{ plugin: LoadedPlugin }>('/api/admin/plugins/add', {
        method: 'POST',
        body: JSON.stringify({ spec: trimmed }),
      });
      message.success(`已安装并启用插件「${res.plugin.name}」`);
      setAddOpen(false);
      setAddSpec('');
      await refreshPlugins();
      await refreshStatus();
      setDiscoverItems((prev) =>
        prev.map((d) => (d.spec === trimmed ? { ...d, installed: true } : d))
      );
      if (detailTarget && detailTarget.spec === trimmed) {
        await openDetailDrawer(detailTarget);
      }
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '安装插件失败');
    } finally {
      setInstallingSpec(null);
      setAdding(false);
    }
  };

  const handleSaveOptions = async () => {
    if (!optionsPlugin) return;
    let parsed: Record<string, unknown>;
    try {
      parsed = JSON.parse(optionsDraft);
      if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
        message.error('Options 必须是合法的 JSON 对象');
        return;
      }
    } catch {
      message.error('JSON 格式无效，请检查语法');
      return;
    }
    setSavingOptions(true);
    try {
      await apiFetch(`/api/admin/plugins/${encodeURIComponent(optionsPlugin.id)}/options`, {
        method: 'PUT',
        body: JSON.stringify({ options: parsed }),
      });
      message.success(`已保存「${optionsPlugin.name}」的插件选项`);
      setOptionsPlugin(null);
      await refreshPlugins();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存选项失败');
    } finally {
      setSavingOptions(false);
    }
  };

  const handleToggleMirrors = async (checked: boolean) => {
    setMirrorsCn(checked);
    try {
      await apiFetch('/api/admin/plugins/settings', {
        method: 'PUT',
        body: JSON.stringify({ mirrors_cn: checked, npm_registry: npmRegistry }),
      });
      message.success(checked ? '已开启中国镜像加速' : '已切换回官方源');
      if (activeTab === 'discover') {
        await loadDiscover();
      }
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存镜像设置失败');
    }
  };

  const counts = useMemo(
    () => ({
      all: plugins.length,
      enabled: plugins.filter((p) => p.enabled).length,
      has_page: plugins.filter((p) => Boolean(p.page || p.page_url)).length,
      dev: plugins.filter((p) => isDevPlugin(p)).length,
    }),
    [plugins]
  );

  const filteredInstalled = useMemo(() => {
    const q = searchText.trim().toLowerCase();
    return plugins.filter((p) => {
      if (installedChip === 'enabled' && !p.enabled) return false;
      if (installedChip === 'has_page' && !p.page && !p.page_url) return false;
      if (installedChip === 'dev' && !isDevPlugin(p)) return false;
      if (!q) return true;
      return (
        p.name.toLowerCase().includes(q) ||
        p.spec.toLowerCase().includes(q) ||
        p.summary_zh.toLowerCase().includes(q) ||
        p.description.toLowerCase().includes(q)
      );
    });
  }, [plugins, installedChip, searchText]);

  const filteredDiscover = useMemo(() => {
    const q = searchText.trim().toLowerCase();
    return discoverItems.filter((item) => {
      if (onlyCompatible && item.kind !== 'page' && item.kind !== 'tools') return false;
      if (discoverChip !== 'all' && item.kind !== discoverChip) return false;
      if (!q) return true;
      return (
        item.name.toLowerCase().includes(q) ||
        item.spec.toLowerCase().includes(q) ||
        item.summary_zh.toLowerCase().includes(q) ||
        item.description.toLowerCase().includes(q)
      );
    });
  }, [discoverItems, discoverChip, onlyCompatible, searchText]);

  const pluginPanels = useMemo(
    () =>
      plugins
        .filter((p) => p.enabled && !p.builtin && Array.isArray(p.panel_urls))
        .flatMap((p) =>
          (p.panel_urls || []).map((pn) => ({ plugin: p, panel: pn }))
        ),
    [plugins]
  );

  return (
    <div className="mb-stack-16">
      <PageHeader
        title="插件中心"
        description={`管理内置功能模块与外部 Magpie 插件，当前已启用 ${counts.enabled}/${counts.all} 个。`}
        actions={
          <>
            <Segmented
              size="small"
              value={activeTab}
              onChange={(v) => setActiveTab(v as 'installed' | 'discover')}
              options={[
                { label: `已安装 (${counts.all})`, value: 'installed' },
                { label: '发现市场', value: 'discover' },
              ]}
            />
            <Button icon={<CloudDownloadOutlined />} onClick={() => void openLocalMagpieModal()}>
              导入 Magpie
            </Button>
            <Button
              icon={<ReloadOutlined />}
              loading={reloadingAll}
              onClick={() => void handleReloadAll()}
            >
              热重载
            </Button>
            <Button type="primary" icon={<PlusOutlined />} onClick={() => setAddOpen(true)}>
              添加插件
            </Button>
          </>
        }
      />

      {activeTab === 'installed' ? (
        <>
          <FilterBar
            searchValue={searchText}
            searchPlaceholder="搜索插件名、包名或功能…"
            onSearchChange={setSearchText}
            chips={[
              { key: 'all', label: '全部', count: counts.all },
              { key: 'enabled', label: '已启用', count: counts.enabled },
              { key: 'has_page', label: '有页面', count: counts.has_page },
              { key: 'dev', label: '开发中', count: counts.dev },
            ]}
            activeChip={installedChip}
            onChipChange={(k) => setInstalledChip(k as InstalledChip)}
            hasActiveFilter={installedChip !== 'all' || Boolean(searchText.trim())}
            onClear={() => {
              setInstalledChip('all');
              setSearchText('');
            }}
            resultCount={filteredInstalled.length}
            resultUnit="个插件"
            extra={
              <Tooltip title="开启后优先从 jsDelivr 拉取社区目录，并用 npmmirror 安装包">
                <div className="mb-row">
                  <span className="mb-text-xs mb-muted">中国镜像</span>
                  <Switch
                    size="small"
                    checked={mirrorsCn}
                    onChange={(c) => void handleToggleMirrors(c)}
                  />
                </div>
              </Tooltip>
            }
          />

          {filteredInstalled.length === 0 ? (
            <div className="mb-surface">
              <EmptyState
                title="没有匹配的已安装插件"
                description="试试清空筛选条件或点击右上角「添加插件」。"
                action={
                  <Button
                    onClick={() => {
                      setInstalledChip('all');
                      setSearchText('');
                    }}
                  >
                    清空筛选
                  </Button>
                }
              />
            </div>
          ) : (
            <div className={styles.pluginGrid}>
              {filteredInstalled.map((p) => {
                const sourceLabel = p.builtin
                  ? '内置'
                  : p.source_type === 'local'
                    ? '本地开发'
                    : p.source_type || '外部';
                const hasPage = Boolean(p.page || p.page_url);
                return (
                  <div
                    key={p.id}
                    className={
                      p.enabled
                        ? styles.pluginCard
                        : `${styles.pluginCard} ${styles.pluginCardDisabled}`
                    }
                  >
                    <div className={styles.cardHead}>
                      <div className={styles.cardHeadLeft}>
                        <div
                          className={
                            p.enabled
                              ? `${styles.iconBox} ${styles.iconBoxActive}`
                              : styles.iconBox
                          }
                        >
                          {renderPluginIcon(p.icon, p.kind)}
                        </div>
                        <div className="mb-stack-4" style={{ minWidth: 0 }}>
                          <div className="mb-row-wrap">
                            <span className={styles.pluginName}>{p.name}</span>
                            <StatusChip tone={p.builtin ? 'accent' : 'neutral'}>
                              {sourceLabel}
                            </StatusChip>
                            {hasPage && <StatusChip tone="neutral">有页面</StatusChip>}
                          </div>
                          <span className={styles.pluginSpec} title={p.spec}>
                            {p.spec} · v{p.version}
                          </span>
                        </div>
                      </div>

                      <Switch
                        size="small"
                        checked={p.enabled}
                        loading={togglingId === p.id}
                        onChange={(checked) => void handleToggle(p, checked)}
                      />
                    </div>

                    <div
                      className={styles.pluginSummary}
                      title={p.summary_zh || p.description || undefined}
                    >
                      {p.summary_zh || p.description || '暂无简介'}
                    </div>

                    {p.load_error && <Banner tone="warning">{p.load_error}</Banner>}

                    <div className={styles.cardFoot}>
                      <div className="mb-row-wrap">
                        {p.enabled && (
                          <Button
                            size="small"
                            icon={<ExportOutlined />}
                            onClick={() => navigate('plugin', { id: p.id })}
                          >
                            {hasPage ? '打开页面' : '工作台'}
                          </Button>
                        )}
                        <Button
                          size="small"
                          type="text"
                          icon={<InfoCircleOutlined />}
                          onClick={() =>
                            void openDetailDrawer({
                              spec: p.spec,
                              name: p.name,
                              kind: p.kind,
                              icon: p.icon,
                              summary_zh: p.summary_zh,
                              description: p.description,
                            })
                          }
                        >
                          详情
                        </Button>
                        <Button
                          size="small"
                          type="text"
                          icon={<CodeOutlined />}
                          onClick={() => {
                            setOptionsPlugin(p);
                            setOptionsDraft(JSON.stringify(p.options || {}, null, 2));
                          }}
                        >
                          选项
                        </Button>
                      </div>

                      {!p.builtin && (
                        <Popconfirm
                          title={`卸载插件「${p.name}」？`}
                          description="将从 plugins.json 中移除该插件记录。"
                          okText="确认卸载"
                          cancelText="取消"
                          okButtonProps={{ danger: true }}
                          onConfirm={() => void handleRemove(p)}
                        >
                          <Button
                            size="small"
                            danger
                            type="text"
                            icon={<DeleteOutlined />}
                            loading={removingId === p.id}
                          >
                            卸载
                          </Button>
                        </Popconfirm>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          )}

          {pluginPanels.length > 0 && (
            <Section
              title={`插件面板 (${pluginPanels.length})`}
              description="由已启用外部插件声明的内嵌配置与状态面板。"
            >
              <div className="mb-stack-12">
                {pluginPanels.map(({ plugin, panel }) => {
                  const panelTitle = panel.titles?.zh || panel.title || plugin.name;
                  return (
                    <div
                      key={`${plugin.id}-panel-${panel.index}`}
                      className="mb-surface"
                      style={{ padding: 16 }}
                    >
                      <div className="mb-row-wrap" style={{ marginBottom: 12 }}>
                        <span className="mb-text-md mb-fw-600">{panelTitle}</span>
                        <StatusChip tone="neutral">{plugin.name}</StatusChip>
                      </div>
                      <MagpieSandboxFrame
                        plugin={plugin}
                        src={panel.url}
                        title={panelTitle}
                        isPanel
                      />
                    </div>
                  );
                })}
              </div>
            </Section>
          )}
        </>
      ) : (
        <>
          <FilterBar
            searchValue={searchText}
            searchPlaceholder="搜索社区插件名、包名或功能…"
            onSearchChange={setSearchText}
            chips={[
              { key: 'all', label: '全部' },
              { key: 'page', label: '页面' },
              { key: 'tools', label: 'MCP 工具' },
              { key: 'middleware', label: '中间件' },
              { key: 'provider', label: '模型源' },
            ]}
            activeChip={discoverChip}
            onChipChange={setDiscoverChip}
            hasActiveFilter={discoverChip !== 'all' || Boolean(searchText.trim())}
            onClear={() => {
              setDiscoverChip('all');
              setSearchText('');
            }}
            resultCount={filteredDiscover.length}
            resultUnit="个插件"
            extra={
              <div className="mb-row-wrap">
                {discoverSource && <StatusChip tone="neutral">{discoverSource}</StatusChip>}
                <div className="mb-row">
                  <span className="mb-text-xs mb-muted">仅看本机可用</span>
                  <Switch size="small" checked={onlyCompatible} onChange={setOnlyCompatible} />
                </div>
                <div className="mb-row">
                  <span className="mb-text-xs mb-muted">中国镜像</span>
                  <Switch
                    size="small"
                    checked={mirrorsCn}
                    onChange={(c) => void handleToggleMirrors(c)}
                  />
                </div>
                <Button
                  size="small"
                  icon={<ReloadOutlined />}
                  loading={discoverLoading}
                  onClick={() => void loadDiscover()}
                >
                  同步目录
                </Button>
              </div>
            }
          />

          {discoverLoading && discoverItems.length === 0 ? (
            <ListSkeleton rows={4} />
          ) : filteredDiscover.length === 0 ? (
            <div className="mb-surface">
              <EmptyState title="没有找到匹配的社区插件" />
            </div>
          ) : (
            <div className={styles.discoverGrid}>
              {filteredDiscover.slice(0, 60).map((item) => {
                const matchedInstalled = plugins.find((p) => p.spec === item.spec);
                return (
                  <div
                    key={item.spec}
                    className={`${styles.pluginCard} ${styles.pluginCardClickable}`}
                    onClick={() =>
                      void openDetailDrawer({
                        spec: item.spec,
                        name: item.name,
                        kind: item.kind,
                        icon: item.icon,
                        summary_zh: item.summary_zh,
                        description: item.description,
                      })
                    }
                  >
                    <div className={styles.cardHead}>
                      <div className={styles.cardHeadLeft}>
                        <div className={styles.iconBox}>
                          {renderPluginIcon(item.icon, item.kind)}
                        </div>
                        <div className="mb-stack-4" style={{ minWidth: 0 }}>
                          <div className="mb-row-wrap">
                            <span className={styles.pluginName}>{item.name}</span>
                            <StatusChip tone="neutral">
                              {KIND_LABELS[item.kind] || item.kind}
                            </StatusChip>
                          </div>
                          <span className={styles.pluginSpec} title={item.spec}>
                            {item.spec}
                          </span>
                        </div>
                      </div>

                      <div onClick={(e) => e.stopPropagation()}>
                        {matchedInstalled ? (
                          <Button
                            size="small"
                            icon={<ExportOutlined />}
                            onClick={() => navigate('plugin', { id: matchedInstalled.id })}
                          >
                            打开
                          </Button>
                        ) : (
                          <Button
                            size="small"
                            icon={<CloudDownloadOutlined />}
                            loading={installingSpec === item.spec}
                            onClick={() => void handleInstallSpec(item.spec)}
                          >
                            安装
                          </Button>
                        )}
                      </div>
                    </div>

                    <div
                      className={styles.pluginSummary}
                      title={item.summary_zh || item.description || undefined}
                    >
                      {item.summary_zh || item.description || 'Magpie 社区插件'}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </>
      )}

      <PluginDetailModals
        plugins={plugins}
        addOpen={addOpen}
        addSpec={addSpec}
        adding={adding}
        onAddSpecChange={setAddSpec}
        onCloseAdd={() => setAddOpen(false)}
        onInstallSpec={(s) => void handleInstallSpec(s)}
        installingSpec={installingSpec}
        togglingId={togglingId}
        onTogglePlugin={(p, c) => void handleToggle(p, c)}
        onOpenPluginPage={(id) => navigate('plugin', { id })}
        detailTarget={detailTarget}
        detailLoading={detailLoading}
        detailData={detailData}
        onCloseDetail={() => setDetailTarget(null)}
        localMagpieOpen={localMagpieOpen}
        localMagpieLoading={localMagpieLoading}
        localMagpieData={localMagpieData}
        onCloseLocalMagpie={() => setLocalMagpieOpen(false)}
        optionsPlugin={optionsPlugin}
        optionsDraft={optionsDraft}
        savingOptions={savingOptions}
        onOptionsDraftChange={setOptionsDraft}
        onCloseOptions={() => setOptionsPlugin(null)}
        onSaveOptions={() => void handleSaveOptions()}
        kindLabel={(k) => KIND_LABELS[k] || k}
      />
    </div>
  );
}
