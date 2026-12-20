import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Alert,
  Button,
  Card,
  Col,
  Descriptions,
  Drawer,
  Empty,
  Input,
  Modal,
  Popconfirm,
  Row,
  Segmented,
  Skeleton,
  Space,
  Switch,
  Tag,
  Tooltip,
  Typography,
  message,
} from 'antd';
import {
  AppstoreOutlined,
  BarChartOutlined,
  CloudDownloadOutlined,
  CloudServerOutlined,
  CodeOutlined,
  CopyOutlined,
  DeleteOutlined,
  ExportOutlined,
  FolderOpenOutlined,
  GlobalOutlined,
  InfoCircleOutlined,
  LinkOutlined,
  MessageOutlined,
  PlusOutlined,
  ReloadOutlined,
  RobotOutlined,
  SafetyOutlined,
  SearchOutlined,
  ToolOutlined,
} from '@ant-design/icons';
import { DiscoverPluginItem, LoadedPlugin, apiFetch } from '../api';
import { PageHeader } from '../components/ui';
import { useNavigation } from '../utils/navigation';

const { Text, Paragraph } = Typography;

const KIND_META: Record<string, { label: string; color: string; usageLabel: string; usageColor: string; usageHint: string; nativeSupport: boolean }> = {
  page: {
    label: '页面 Page',
    color: 'blue',
    usageLabel: '有独立界面',
    usageColor: 'processing',
    usageHint: '安装后在左侧「插件」栏直接点开就是交互界面',
    nativeSupport: true,
  },
  tools: {
    label: '工具 Tools',
    color: 'cyan',
    usageLabel: 'AI 被动调用 (MCP)',
    usageColor: 'cyan',
    usageHint: '挂载为 MCP 工具供 Gemini / Claude / Cursor 自动调用，也可在工作台填参数调试',
    nativeSupport: true,
  },
  middleware: {
    label: '中间件',
    color: 'purple',
    usageLabel: '仅 Magpie 网关生效',
    usageColor: 'warning',
    usageHint: '用于 Magpie LLM 网关请求拦截/改写，本机仅支持查看文档与编辑选项',
    nativeSupport: false,
  },
  provider: {
    label: '模型源',
    color: 'geekblue',
    usageLabel: '仅 Magpie 网关生效',
    usageColor: 'warning',
    usageHint: '用于给 Magpie 网关添加模型账号，本机仅支持查看文档与编辑选项',
    nativeSupport: false,
  },
  agent: {
    label: 'Agent',
    color: 'orange',
    usageLabel: '仅 Magpie 网关生效',
    usageColor: 'warning',
    usageHint: '用于 Magpie 自动改写本机 Agent 配置文件，本机仅支持查看文档',
    nativeSupport: false,
  },
  privacy: {
    label: '隐私模型',
    color: 'green',
    usageLabel: '仅 Magpie 网关生效',
    usageColor: 'warning',
    usageHint: '用于 Magpie 网关隐私脱敏模型，本机仅支持查看文档',
    nativeSupport: false,
  },
};

export function renderPluginIcon(icon?: string | null, kind?: string) {
  if (icon && (icon.startsWith('https://') || icon.startsWith('http://') || icon.startsWith('data:image/'))) {
    return (
      <img
        src={icon}
        alt=""
        style={{ width: 16, height: 16, borderRadius: 4, objectFit: 'contain', display: 'inline-block' }}
      />
    );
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

export const PluginsPage: React.FC = () => {
  const { params, navigate, plugins, refreshPlugins, refreshStatus } = useNavigation();
  const [activeTab, setActiveTab] = useState<'installed' | 'discover'>(
    params.tab === 'discover' ? 'discover' : 'installed'
  );
  const [kindFilter, setKindFilter] = useState<string>('all');
  const [onlyCompatible, setOnlyCompatible] = useState<boolean>(true);
  const [searchText, setSearchText] = useState<string>(params.q || '');

  const [mirrorsCn, setMirrorsCn] = useState(false);
  const [npmRegistry, setNpmRegistry] = useState('');
  const [togglingId, setTogglingId] = useState<string | null>(null);
  const [removingId, setRemovingId] = useState<string | null>(null);
  const [reloadingAll, setReloadingAll] = useState(false);
  const [localMagpieOpen, setLocalMagpieOpen] = useState(false);
  const [localMagpieLoading, setLocalMagpieLoading] = useState(false);
  const [localMagpieData, setLocalMagpieData] = useState<{
    found: boolean;
    path?: string | null;
    plugins: Array<{ spec: string; off: boolean; options: Record<string, unknown> }>;
  } | null>(null);

  // Discover catalog state
  const [discoverItems, setDiscoverItems] = useState<DiscoverPluginItem[]>([]);
  const [discoverSource, setDiscoverSource] = useState<string>('');
  const [discoverLoading, setDiscoverLoading] = useState(false);
  const [installingSpec, setInstallingSpec] = useState<string | null>(null);

  // Add plugin modal
  const [addOpen, setAddOpen] = useState(false);
  const [addSpec, setAddSpec] = useState('');
  const [adding, setAdding] = useState(false);

  // Options editor modal
  const [optionsPlugin, setOptionsPlugin] = useState<LoadedPlugin | null>(null);
  const [optionsDraft, setOptionsDraft] = useState('{}');
  const [savingOptions, setSavingOptions] = useState(false);

  // Plugin Detail Drawer (works for both Discover & Installed cards)
  const [detailTarget, setDetailTarget] = useState<{
    spec: string;
    name: string;
    kind: string;
    icon?: string | null;
    summary_zh?: string;
    description?: string;
  } | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);
  const [detailData, setDetailData] = useState<{
    spec: string;
    installed: boolean;
    plugin?: LoadedPlugin | null;
    version?: string;
    description?: string;
    homepage?: string | null;
    repo_url?: string | null;
    permissions?: string[];
    default_options?: Record<string, unknown>;
    tools?: Array<{ full_name: string; description: string }>;
    readme?: string;
  } | null>(null);

  const openDetailDrawer = async (target: {
    spec: string;
    name: string;
    kind: string;
    icon?: string | null;
    summary_zh?: string;
    description?: string;
  }) => {
    setDetailTarget(target);
    setDetailData(null);
    setDetailLoading(true);
    try {
      const data = await apiFetch<NonNullable<typeof detailData>>(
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
    } catch (e: any) {
      message.error(e?.message || '拉取 Magpie 插件市场失败');
    } finally {
      setDiscoverLoading(false);
    }
  }, []);

  useEffect(() => {
    loadMeta();
  }, [loadMeta]);

  useEffect(() => {
    if (activeTab === 'discover' && discoverItems.length === 0) {
      loadDiscover();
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
      refreshStatus();
      message.success(
        `已完成热重载：${res.plugin_count} 个插件，${res.external_tool_count} 个外部 MCP 工具`
      );
    } catch (e: any) {
      message.error(e?.message || '热重载失败');
    } finally {
      setReloadingAll(false);
    }
  };

  const openLocalMagpieModal = async () => {
    setLocalMagpieOpen(true);
    setLocalMagpieLoading(true);
    try {
      const res = await apiFetch<NonNullable<typeof localMagpieData>>(
        '/api/admin/plugins/local-magpie'
      );
      setLocalMagpieData(res);
    } catch (e: any) {
      message.error(e?.message || '扫描本机 Magpie 配置失败');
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
      refreshStatus();
    } catch (e: any) {
      message.error(e?.message || '切换失败');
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
      refreshStatus();
      if (discoverItems.length > 0) {
        setDiscoverItems((prev) =>
          prev.map((d) => (d.spec === plugin.spec ? { ...d, installed: false } : d))
        );
      }
    } catch (e: any) {
      message.error(e?.message || '卸载失败');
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
      message.success(`已安装并启用插件「${res.plugin.name}」，已添加到左侧「插件」栏`);
      setAddOpen(false);
      setAddSpec('');
      await refreshPlugins();
      refreshStatus();
      setDiscoverItems((prev) =>
        prev.map((d) => (d.spec === trimmed ? { ...d, installed: true } : d))
      );
      if (detailTarget && detailTarget.spec === trimmed) {
        openDetailDrawer(detailTarget);
      }
    } catch (e: any) {
      message.error(e?.message || '安装插件失败');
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
    } catch (e: any) {
      message.error(e?.message || '保存选项失败');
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
      message.success(checked ? '已开启中国镜像加速（jsDelivr / npmmirror）' : '已切换回官方源');
      if (activeTab === 'discover') {
        loadDiscover();
      }
    } catch (e: any) {
      message.error(e?.message || '保存镜像设置失败');
    }
  };

  const filteredInstalled = useMemo(() => {
    const q = searchText.trim().toLowerCase();
    return plugins.filter((p) => {
      if (kindFilter === 'builtin' && !p.builtin) return false;
      if (kindFilter === 'external' && p.builtin) return false;
      if (
        kindFilter !== 'all' &&
        kindFilter !== 'builtin' &&
        kindFilter !== 'external' &&
        p.kind !== kindFilter
      ) {
        return false;
      }
      if (!q) return true;
      return (
        p.name.toLowerCase().includes(q) ||
        p.spec.toLowerCase().includes(q) ||
        p.summary_zh.toLowerCase().includes(q) ||
        p.description.toLowerCase().includes(q)
      );
    });
  }, [plugins, kindFilter, searchText]);

  const filteredDiscover = useMemo(() => {
    const q = searchText.trim().toLowerCase();
    return discoverItems.filter((item) => {
      if (onlyCompatible && item.kind !== 'page' && item.kind !== 'tools') {
        return false;
      }
      if (kindFilter !== 'all' && kindFilter !== 'builtin' && kindFilter !== 'external') {
        if (item.kind !== kindFilter) return false;
      }
      if (!q) return true;
      return (
        item.name.toLowerCase().includes(q) ||
        item.spec.toLowerCase().includes(q) ||
        item.summary_zh.toLowerCase().includes(q) ||
        item.description.toLowerCase().includes(q)
      );
    });
  }, [discoverItems, kindFilter, onlyCompatible, searchText]);

  const enabledCount = plugins.filter((p) => p.enabled).length;

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <PageHeader
        title="插件中心"
        description={`完全兼容 Magpie 插件规范（plugins.json / package.json magpie.* / _magpie/bridge.js），已启用 ${enabledCount}/${plugins.length} 个插件`}
        extra={
          <Space wrap>
            <Button icon={<CloudDownloadOutlined />} onClick={openLocalMagpieModal}>
              导入本机 Magpie 插件
            </Button>
            <Button icon={<ReloadOutlined />} loading={reloadingAll} onClick={handleReloadAll}>
              热重载
            </Button>
            <Button type="primary" icon={<PlusOutlined />} onClick={() => setAddOpen(true)}>
              添加插件
            </Button>
          </Space>
        }
      />

      <Card size="small" styles={{ body: { padding: '12px 16px' } }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 12 }}>
          <Space size={12} wrap>
            <Segmented
              value={activeTab}
              onChange={(v) => setActiveTab(v as 'installed' | 'discover')}
              options={[
                { label: `已安装 (${plugins.length})`, value: 'installed' },
                { label: '发现 Magpie 插件市场', value: 'discover' },
              ]}
            />
            <Segmented
              size="small"
              value={kindFilter}
              onChange={(v) => setKindFilter(String(v))}
              options={
                activeTab === 'installed'
                  ? [
                      { label: '全部', value: 'all' },
                      { label: '内置扩展', value: 'builtin' },
                      { label: '外部插件', value: 'external' },
                      { label: '页面', value: 'page' },
                      { label: '工具', value: 'tools' },
                    ]
                  : [
                      { label: '全部', value: 'all' },
                      { label: '页面 Page', value: 'page' },
                      { label: '工具 Tools', value: 'tools' },
                      { label: '中间件', value: 'middleware' },
                      { label: '模型源', value: 'provider' },
                    ]
              }
            />
          </Space>

          <Space size={10} wrap>
            <Input
              allowClear
              prefix={<SearchOutlined />}
              placeholder="搜索插件名、包名或功能..."
              value={searchText}
              onChange={(e) => setSearchText(e.target.value)}
              style={{ width: 220 }}
            />
            {activeTab === 'discover' && (
              <Tooltip title="开启后只显示在 mcp-server-box 中可直接使用的「页面」和「MCP 工具」插件；关闭可查看全部 Magpie 社区插件">
                <Space size={6}>
                  <Text type="secondary" style={{ fontSize: 12 }}>
                    仅看本机可用
                  </Text>
                  <Switch size="small" checked={onlyCompatible} onChange={setOnlyCompatible} />
                </Space>
              </Tooltip>
            )}
            <Tooltip title="开启后优先从 jsDelivr 拉取 Magpie 社区目录，并用 npmmirror 安装包">
              <Space size={6}>
                <Text type="secondary" style={{ fontSize: 12 }}>
                  中国镜像
                </Text>
                <Switch size="small" checked={mirrorsCn} onChange={handleToggleMirrors} />
              </Space>
            </Tooltip>
          </Space>
        </div>
      </Card>

      {activeTab === 'installed' ? (
        filteredInstalled.length === 0 ? (
          <Card>
            <Empty description="没有匹配的已安装插件" />
          </Card>
        ) : (
          <Row gutter={[16, 16]}>
            {filteredInstalled.map((p) => {
              const km = KIND_META[p.kind] || {
                label: p.kind,
                color: 'default',
                usageLabel: p.page ? '有独立界面' : '后台插件',
                usageColor: 'default',
                usageHint: '',
                nativeSupport: true,
              };
              return (
                <Col xs={24} lg={12} key={p.id}>
                  <Card
                    hoverable
                    style={{
                      height: '100%',
                      opacity: p.enabled ? 1 : 0.72,
                      borderColor: p.enabled ? undefined : 'var(--border-secondary)',
                    }}
                    styles={{
                      body: {
                        display: 'flex',
                        flexDirection: 'column',
                        gap: 10,
                        height: '100%',
                        padding: 16,
                      },
                    }}
                  >
                    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', gap: 12 }}>
                      <Space size={10} align="start">
                        <div
                          style={{
                            width: 36,
                            height: 36,
                            borderRadius: 10,
                            display: 'flex',
                            alignItems: 'center',
                            justifyContent: 'center',
                            fontSize: 18,
                            background: p.enabled ? 'rgba(22, 119, 255, 0.1)' : 'var(--bg-subtle)',
                            color: p.enabled ? '#1677ff' : 'var(--text-tertiary)',
                            flexShrink: 0,
                          }}
                        >
                          {renderPluginIcon(p.icon, p.kind)}
                        </div>
                        <div>
                          <Space size={6} wrap>
                            <Text strong style={{ fontSize: 15 }}>
                              {p.name}
                            </Text>
                            <Tag color={km.color} style={{ margin: 0, fontSize: 11 }}>
                              {km.label}
                            </Tag>
                            <Tooltip title={km.usageHint}>
                              <Tag color={km.usageColor} style={{ margin: 0, fontSize: 11 }}>
                                {p.builtin && p.page ? '有独立界面' : km.usageLabel}
                              </Tag>
                            </Tooltip>
                            <Tag color={p.builtin ? 'geekblue' : 'default'} style={{ margin: 0, fontSize: 11 }}>
                              {p.builtin ? '内置扩展' : p.source_type === 'local' ? '本地目录' : p.source_type}
                            </Tag>
                            <Text type="secondary" style={{ fontSize: 11 }}>
                              v{p.version}
                            </Text>
                          </Space>
                          <div style={{ fontSize: 11, color: 'var(--text-tertiary)', fontFamily: 'monospace', marginTop: 2 }}>
                            {p.spec}
                          </div>
                        </div>
                      </Space>

                      <Switch
                        checked={p.enabled}
                        loading={togglingId === p.id}
                        onChange={(checked) => handleToggle(p, checked)}
                      />
                    </div>

                    <Paragraph
                      type="secondary"
                      style={{ margin: 0, fontSize: 13, flex: 1 }}
                      ellipsis={{ rows: 2 }}
                    >
                      {p.summary_zh || p.description || '暂无简介'}
                    </Paragraph>

                    {p.load_error && (
                      <Alert type="warning" showIcon message={p.load_error} style={{ padding: '4px 10px' }} />
                    )}

                    {(p.permissions.length > 0 || p.tools.length > 0) && (
                      <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
                        {p.permissions.map((perm) => (
                          <Tag key={`perm-${perm}`} icon={<SafetyOutlined />} style={{ margin: 0, fontSize: 11 }}>
                            权限: {perm}
                          </Tag>
                        ))}
                        {p.tools.map((tool) => (
                          <Tag key={`tool-${tool}`} color="cyan" icon={<ToolOutlined />} style={{ margin: 0, fontSize: 11 }}>
                            {tool}
                          </Tag>
                        ))}
                      </div>
                    )}

                    <div
                      style={{
                        display: 'flex',
                        justifyContent: 'space-between',
                        alignItems: 'center',
                        paddingTop: 8,
                        borderTop: '1px solid var(--border-secondary)',
                      }}
                    >
                      <Space size={8} wrap>
                        {p.enabled && (
                          <Button
                            size="small"
                            type="primary"
                            ghost
                            icon={<ExportOutlined />}
                            onClick={() => navigate('plugin', { id: p.id })}
                          >
                            {p.page ? '打开页面' : '打开工作台'}
                          </Button>
                        )}
                        <Button
                          size="small"
                          icon={<InfoCircleOutlined />}
                          onClick={() =>
                            openDetailDrawer({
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
                          icon={<CodeOutlined />}
                          onClick={() => {
                            setOptionsPlugin(p);
                            setOptionsDraft(JSON.stringify(p.options || {}, null, 2));
                          }}
                        >
                          Options
                        </Button>
                      </Space>

                      {!p.builtin ? (
                        <Popconfirm
                          title={`卸载插件「${p.name}」？`}
                          description="将从 plugins.json 中移除该插件记录。"
                          okText="确认卸载"
                          cancelText="取消"
                          okButtonProps={{ danger: true }}
                          onConfirm={() => handleRemove(p)}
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
                      ) : (
                        <Text type="secondary" style={{ fontSize: 12 }}>
                          可随时开关启停
                        </Text>
                      )}
                    </div>
                  </Card>
                </Col>
              );
            })}
          </Row>
        )
      ) : (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <Space size={8}>
              <Text type="secondary" style={{ fontSize: 12 }}>
                目录来源：
              </Text>
              <Tag color="blue" style={{ margin: 0 }}>
                {discoverSource || '加载中...'}
              </Tag>
              <Text type="secondary" style={{ fontSize: 12 }}>
                （当前显示 {filteredDiscover.length} 个 / 社区共 {discoverItems.length} 个
                {onlyCompatible ? '，已过滤仅 Magpie 网关插件' : ''}）
              </Text>
            </Space>
            <Button size="small" icon={<ReloadOutlined />} loading={discoverLoading} onClick={loadDiscover}>
              同步目录
            </Button>
          </div>

          {filteredDiscover.length === 0 && !discoverLoading ? (
            <Card>
              <Empty description="没有找到匹配的社区插件" />
            </Card>
          ) : (
            <Row gutter={[14, 14]}>
              {filteredDiscover.slice(0, 60).map((item) => {
                const km = KIND_META[item.kind] || {
                  label: item.kind,
                  color: 'default',
                  usageLabel: item.kind,
                  usageColor: 'default',
                  usageHint: '',
                  nativeSupport: false,
                };
                const matchedInstalled = plugins.find((p) => p.spec === item.spec);
                return (
                  <Col xs={24} md={12} xl={8} key={item.spec}>
                    <Card
                      size="small"
                      hoverable
                      style={{ height: '100%', cursor: 'pointer' }}
                      onClick={() =>
                        openDetailDrawer({
                          spec: item.spec,
                          name: item.name,
                          kind: item.kind,
                          icon: item.icon,
                          summary_zh: item.summary_zh,
                          description: item.description,
                        })
                      }
                      styles={{
                        body: { display: 'flex', flexDirection: 'column', gap: 8, height: '100%' },
                      }}
                    >
                      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', gap: 8 }}>
                        <Space size={8} align="start" style={{ minWidth: 0, flex: 1 }}>
                          <div
                            style={{
                              width: 28,
                              height: 28,
                              borderRadius: 7,
                              display: 'flex',
                              alignItems: 'center',
                              justifyContent: 'center',
                              background: 'var(--bg-subtle)',
                              flexShrink: 0,
                            }}
                          >
                            {renderPluginIcon(item.icon, item.kind)}
                          </div>
                          <div style={{ minWidth: 0 }}>
                            <Space size={6} wrap>
                              <Text strong ellipsis>
                                {item.name}
                              </Text>
                              <Tag color={km.color} style={{ margin: 0, fontSize: 11 }}>
                                {km.label}
                              </Tag>
                              <Tooltip title={km.usageHint}>
                                <Tag color={km.usageColor} style={{ margin: 0, fontSize: 11 }}>
                                  {km.usageLabel}
                                </Tag>
                              </Tooltip>
                            </Space>
                            <div style={{ fontSize: 11, color: 'var(--text-tertiary)', fontFamily: 'monospace', wordBreak: 'break-all' }}>
                              {item.spec}
                            </div>
                          </div>
                        </Space>
                        <div onClick={(e) => e.stopPropagation()}>
                          {matchedInstalled ? (
                            <Button
                              size="small"
                              type="primary"
                              ghost
                              icon={<ExportOutlined />}
                              onClick={() => navigate('plugin', { id: matchedInstalled.id })}
                            >
                              打开
                            </Button>
                          ) : (
                            <Button
                              size="small"
                              type="primary"
                              icon={<CloudDownloadOutlined />}
                              loading={installingSpec === item.spec}
                              onClick={() => handleInstallSpec(item.spec)}
                            >
                              安装
                            </Button>
                          )}
                        </div>
                      </div>
                      <Paragraph
                        type="secondary"
                        style={{ margin: 0, fontSize: 12, flex: 1 }}
                        ellipsis={{ rows: 2 }}
                      >
                        {item.summary_zh || item.description || 'Magpie 社区插件'}
                      </Paragraph>
                    </Card>
                  </Col>
                );
              })}
            </Row>
          )}
        </div>
      )}

      {/* Add Plugin Modal */}
      <Modal
        title="添加 Magpie / OpenCode 插件"
        open={addOpen}
        onCancel={() => setAddOpen(false)}
        onOk={() => handleInstallSpec(addSpec)}
        okText="添加并启用"
        confirmLoading={adding}
      >
        <Space direction="vertical" size={12} style={{ width: '100%' }}>
          <Alert
            type="info"
            showIcon
            message="与 Magpie 插件格式完全互通"
            description="支持本地插件目录（含 package.json 与 magpie.page / tool hook）、npm 包名（如 @magpie-community/page-usage-glance）或 Git 仓库（github:owner/repo）。"
          />
          <Input
            prefix={<FolderOpenOutlined />}
            placeholder="例如：@magpie-community/page-usage 或 ./my-plugin 或 G:\plugins\demo"
            value={addSpec}
            onChange={(e) => setAddSpec(e.target.value)}
            onPressEnter={() => handleInstallSpec(addSpec)}
          />
        </Space>
      </Modal>

      {/* Plugin Detail Drawer */}
      <Drawer
        title={
          detailTarget ? (
            <Space size={8}>
              {renderPluginIcon(detailTarget.icon, detailTarget.kind)}
              <span>{detailTarget.name}</span>
              {detailData?.version && (
                <Tag style={{ margin: 0, fontSize: 11 }}>v{detailData.version}</Tag>
              )}
            </Space>
          ) : (
            '插件详情'
          )
        }
        open={!!detailTarget}
        onClose={() => setDetailTarget(null)}
        width={620}
        extra={
          detailTarget && (() => {
            const inst = plugins.find((p) => p.spec === detailTarget.spec);
            if (inst) {
              return (
                <Space>
                  {inst.enabled && (
                    <Button
                      type="primary"
                      size="small"
                      icon={<ExportOutlined />}
                      onClick={() => {
                        setDetailTarget(null);
                        navigate('plugin', { id: inst.id });
                      }}
                    >
                      {inst.page ? '打开页面' : '打开工作台'}
                    </Button>
                  )}
                  <Switch
                    size="small"
                    checked={inst.enabled}
                    loading={togglingId === inst.id}
                    onChange={(c) => handleToggle(inst, c)}
                  />
                </Space>
              );
            }
            return (
              <Button
                type="primary"
                size="small"
                icon={<CloudDownloadOutlined />}
                loading={installingSpec === detailTarget.spec}
                onClick={() => handleInstallSpec(detailTarget.spec)}
              >
                安装并启用
              </Button>
            );
          })()
        }
      >
        {detailTarget && (
          <Space direction="vertical" size={16} style={{ width: '100%' }}>
            <Descriptions size="small" column={1} bordered>
              <Descriptions.Item label="包标识">
                <code style={{ fontSize: 12 }}>{detailTarget.spec}</code>
              </Descriptions.Item>
              <Descriptions.Item label="类型与使用方式">
                <Space size={6} wrap>
                  <Tag color={(KIND_META[detailTarget.kind] || { color: 'default' }).color}>
                    {(KIND_META[detailTarget.kind] || { label: detailTarget.kind }).label}
                  </Tag>
                  {KIND_META[detailTarget.kind] && (
                    <Tag color={KIND_META[detailTarget.kind].usageColor}>
                      {KIND_META[detailTarget.kind].usageLabel}
                    </Tag>
                  )}
                </Space>
                {KIND_META[detailTarget.kind]?.usageHint && (
                  <div style={{ fontSize: 12, color: 'var(--text-secondary)', marginTop: 4 }}>
                    {KIND_META[detailTarget.kind].usageHint}
                  </div>
                )}
              </Descriptions.Item>
              <Descriptions.Item label="简介">
                {detailTarget.summary_zh || detailData?.description || detailTarget.description || '暂无'}
              </Descriptions.Item>
              {(detailData?.homepage || detailData?.repo_url) && (
                <Descriptions.Item label="链接">
                  <Space size={12}>
                    {detailData.homepage && (
                      <a href={detailData.homepage} target="_blank" rel="noreferrer">
                        <LinkOutlined /> 官网主页
                      </a>
                    )}
                    {detailData.repo_url && (
                      <a href={detailData.repo_url} target="_blank" rel="noreferrer">
                        <LinkOutlined /> GitHub 源码
                      </a>
                    )}
                  </Space>
                </Descriptions.Item>
              )}
              {detailData?.permissions && detailData.permissions.length > 0 && (
                <Descriptions.Item label="权限声明">
                  <Space size={4} wrap>
                    {detailData.permissions.map((perm) => (
                      <Tag key={perm} icon={<SafetyOutlined />}>{perm}</Tag>
                    ))}
                  </Space>
                </Descriptions.Item>
              )}
              {detailData?.tools && detailData.tools.length > 0 && (
                <Descriptions.Item label="暴露 MCP 工具">
                  <Space size={4} wrap>
                    {detailData.tools.map((t) => (
                      <Tag key={t.full_name} color="cyan" icon={<ToolOutlined />}>{t.full_name}</Tag>
                    ))}
                  </Space>
                </Descriptions.Item>
              )}
            </Descriptions>

            <Card size="small" title="说明文档 (README)">
              {detailLoading ? (
                <Skeleton active paragraph={{ rows: 5 }} />
              ) : detailData?.readme ? (
                <pre
                  style={{
                    margin: 0,
                    whiteSpace: 'pre-wrap',
                    wordBreak: 'break-word',
                    fontFamily: 'inherit',
                    fontSize: 13,
                    lineHeight: 1.6,
                    maxHeight: 460,
                    overflowY: 'auto',
                  }}
                >
                  {detailData.readme}
                </pre>
              ) : (
                <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="该插件暂未提供 README 文档" />
              )}
            </Card>
          </Space>
        )}
      </Drawer>

      {/* Local Magpie Import Modal */}
      <Modal
        title="从本机 Magpie 导入已安装插件"
        open={localMagpieOpen}
        onCancel={() => setLocalMagpieOpen(false)}
        footer={null}
        width={600}
      >
        {localMagpieLoading ? (
          <Skeleton active paragraph={{ rows: 4 }} />
        ) : !localMagpieData?.found ? (
          <Empty description="未在默认目录（~/.config/magpie 或 %APPDATA%\\magpie）检测到本机 Magpie 的 plugins.json" />
        ) : localMagpieData.plugins.length === 0 ? (
          <Empty description={`已找到 ${localMagpieData.path}，但其中暂无外部插件`} />
        ) : (
          <Space direction="vertical" size={10} style={{ width: '100%' }}>
            <Text type="secondary" style={{ fontSize: 12 }}>
              检测到本机 Magpie 插件配置：<code>{localMagpieData.path}</code>
            </Text>
            {localMagpieData.plugins.map((item) => {
              const already = plugins.some((p) => p.spec === item.spec);
              return (
                <div
                  key={item.spec}
                  style={{
                    display: 'flex',
                    justifyContent: 'space-between',
                    alignItems: 'center',
                    gap: 10,
                    padding: '8px 12px',
                    borderRadius: 8,
                    border: '1px solid var(--border-secondary)',
                  }}
                >
                  <div style={{ minWidth: 0 }}>
                    <code style={{ fontSize: 12, wordBreak: 'break-all' }}>{item.spec}</code>
                    {item.off && <Tag style={{ marginLeft: 8, fontSize: 11 }}>Magpie 中已关闭</Tag>}
                  </div>
                  {already ? (
                    <Tag color="success" style={{ margin: 0 }}>已存在</Tag>
                  ) : (
                    <Button
                      size="small"
                      type="primary"
                      loading={installingSpec === item.spec}
                      onClick={() => handleInstallSpec(item.spec)}
                    >
                      导入安装
                    </Button>
                  )}
                </div>
              );
            })}
          </Space>
        )}
      </Modal>

      {/* Options Editor Modal */}
      <Modal
        title={optionsPlugin ? `插件选项 (plugins.json) · ${optionsPlugin.name}` : '插件选项'}
        open={!!optionsPlugin}
        onCancel={() => setOptionsPlugin(null)}
        onOk={handleSaveOptions}
        okText="保存选项"
        confirmLoading={savingOptions}
        width={560}
      >
        <Space direction="vertical" size={8} style={{ width: '100%' }}>
          <Text type="secondary" style={{ fontSize: 12 }}>
            对应 Magpie 的 <code>plugins.json</code> 中该插件的 <code>options</code> 对象，页面插件可通过{' '}
            <code>magpie.options.get()</code> 读取。
          </Text>
          <Input.TextArea
            rows={10}
            value={optionsDraft}
            onChange={(e) => setOptionsDraft(e.target.value)}
            style={{ fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace', fontSize: 12 }}
          />
        </Space>
      </Modal>
    </div>
  );
};
