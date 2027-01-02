import { useCallback, useDeferredValue, useEffect, useMemo, useState } from 'react';
import { message } from 'antd';
import { DiscoverPluginItem, LoadedPlugin, apiFetch } from '../../api';
import { useNavigation } from '../../utils/navigation';
import type {
  LocalMagpieData,
  PluginDetailData,
  PluginDetailTarget,
} from './PluginDetailModals';

export type InstalledChip = 'all' | 'enabled' | 'builtin' | 'external' | 'has_page' | 'dev';

export const KIND_LABELS: Record<string, string> = {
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

export function isDevPlugin(p: LoadedPlugin): boolean {
  return p.source_type === 'local' || DEV_BUILTIN_IDS.has(p.id);
}

export type PluginsTabKey = 'installed' | 'mcp' | 'discover';

export function usePluginsController() {
  const { params, navigate, plugins, refreshPlugins, refreshStatus } = useNavigation();
  const [activeTab, setActiveTabState] = useState<PluginsTabKey>(
    params.tab === 'discover' ? 'discover' : params.tab === 'mcp' ? 'mcp' : 'installed'
  );

  useEffect(() => {
    const next: PluginsTabKey =
      params.tab === 'discover' ? 'discover' : params.tab === 'mcp' ? 'mcp' : 'installed';
    setActiveTabState(next);
  }, [params.tab]);

  const setActiveTab = useCallback(
    (next: PluginsTabKey) => {
      setActiveTabState(next);
      navigate('plugins', { tab: next === 'installed' ? undefined : next });
    },
    [navigate]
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

  const openDetailDrawer = useCallback(async (target: PluginDetailTarget) => {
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
  }, []);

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

  const handleMovePlugin = async (
    pluginId: string,
    direction: 'up' | 'down',
    visibleIds?: string[]
  ) => {
    const scopeIds =
      visibleIds && visibleIds.length > 0 ? visibleIds : plugins.map((p) => p.id);
    const visIdx = scopeIds.indexOf(pluginId);
    if (visIdx < 0) return;
    const neighborVisIdx = direction === 'up' ? visIdx - 1 : visIdx + 1;
    if (neighborVisIdx < 0 || neighborVisIdx >= scopeIds.length) return;
    const neighborId = scopeIds[neighborVisIdx];
    const nextOrder = plugins.map((p) => p.id);
    const idxA = nextOrder.indexOf(pluginId);
    const idxB = nextOrder.indexOf(neighborId);
    if (idxA < 0 || idxB < 0) return;
    const tmp = nextOrder[idxA];
    nextOrder[idxA] = nextOrder[idxB];
    nextOrder[idxB] = tmp;
    try {
      await apiFetch('/api/admin/plugins/reorder', {
        method: 'POST',
        body: JSON.stringify({ order: nextOrder }),
      });
      await refreshPlugins();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '调整插件顺序失败');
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
      builtin: plugins.filter((p) => p.builtin).length,
      external: plugins.filter((p) => !p.builtin).length,
      has_page: plugins.filter((p) => Boolean(p.page || p.page_url)).length,
      dev: plugins.filter((p) => isDevPlugin(p)).length,
    }),
    [plugins]
  );

  const deferredSearchText = useDeferredValue(searchText);

  const filteredInstalled = useMemo(() => {
    const q = deferredSearchText.trim().toLowerCase();
    return plugins.filter((p) => {
      if (installedChip === 'enabled' && !p.enabled) return false;
      if (installedChip === 'builtin' && !p.builtin) return false;
      if (installedChip === 'external' && p.builtin) return false;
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
  }, [plugins, installedChip, deferredSearchText]);

  const filteredDiscover = useMemo(() => {
    const q = deferredSearchText.trim().toLowerCase();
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
  }, [discoverItems, discoverChip, onlyCompatible, deferredSearchText]);

  const pluginPanels = useMemo(
    () =>
      plugins
        .filter((p) => p.enabled && !p.builtin && Array.isArray(p.panel_urls))
        .flatMap((p) => (p.panel_urls || []).map((pn) => ({ plugin: p, panel: pn }))),
    [plugins]
  );

  return {
    navigate,
    plugins,
    activeTab,
    setActiveTab,
    installedChip,
    setInstalledChip,
    discoverChip,
    setDiscoverChip,
    onlyCompatible,
    setOnlyCompatible,
    searchText,
    setSearchText,
    mirrorsCn,
    togglingId,
    removingId,
    reloadingAll,
    localMagpieOpen,
    setLocalMagpieOpen,
    localMagpieLoading,
    localMagpieData,
    discoverItems,
    discoverSource,
    discoverLoading,
    installingSpec,
    addOpen,
    setAddOpen,
    addSpec,
    setAddSpec,
    adding,
    optionsPlugin,
    setOptionsPlugin,
    optionsDraft,
    setOptionsDraft,
    savingOptions,
    detailTarget,
    setDetailTarget,
    detailLoading,
    detailData,
    counts,
    filteredInstalled,
    filteredDiscover,
    pluginPanels,
    openDetailDrawer,
    loadDiscover,
    handleReloadAll,
    handleMovePlugin,
    openLocalMagpieModal,
    handleToggle,
    handleRemove,
    handleInstallSpec,
    handleSaveOptions,
    handleToggleMirrors,
  };
}
