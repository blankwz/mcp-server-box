import { useState } from 'react';
import { Button, Collapse, Popconfirm, Segmented, Switch, Tooltip } from 'antd';
import {
  AppstoreOutlined,
  ArrowDownOutlined,
  ArrowUpOutlined,
  CloudDownloadOutlined,
  CodeOutlined,
  DeleteOutlined,
  ExportOutlined,
  InfoCircleOutlined,
  PlusOutlined,
  ReloadOutlined,
} from '@ant-design/icons';
import {
  Banner,
  EmptyState,
  FilterBar,
  ListSkeleton,
  MetricInline,
  MetricRow,
  PageHeader,
  Section,
  StatusChip,
  StatusDot,
} from '../components/ui';
import { readFoldPref, writeFoldPref } from '../utils/magpieUx';
import { isMagpieDependentPlugin } from '../utils/magpiePlugins';
import { prefetchPluginPage } from '../utils/pagePrefetch';
import { getPluginIconTone, renderPluginIcon } from '../utils/pluginIcons';
import { useListKeyboardNav } from '../utils/useListKeyboardNav';
import { MagpieSandboxFrame } from './plugins/MagpieSandboxFrame';
import { PluginDetailModals } from './plugins/PluginDetailModals';
import { PluginsExternalMcpTab } from './plugins/PluginsExternalMcpTab';
import {
  InstalledChip,
  KIND_LABELS,
  PluginsTabKey,
  usePluginsController,
} from './plugins/usePluginsController';
import styles from './plugins/plugins.module.css';

export { renderPluginIcon };

export function PluginsPage() {
  const ctrl = usePluginsController();
  const visibleDiscover = ctrl.filteredDiscover.slice(0, 60);
  const [disabledFoldOpen, setDisabledFoldOpen] = useState<boolean>(() =>
    readFoldPref('plugins-disabled', false)
  );

  // Magpie UX §3.3: Fold disabled healthy plugins into bottom section unless searching/filtering
  const shouldFoldDisabled =
    !ctrl.searchText.trim() && ctrl.installedChip === 'all';
  const activeInstalled = shouldFoldDisabled
    ? ctrl.filteredInstalled.filter((p) => p.enabled || Boolean(p.load_error))
    : ctrl.filteredInstalled;
  const disabledInstalled = shouldFoldDisabled
    ? ctrl.filteredInstalled.filter((p) => !p.enabled && !p.load_error)
    : [];

  const installedNav = useListKeyboardNav({
    items: activeInstalled,
    enabled: ctrl.activeTab === 'installed' && !ctrl.detailTarget,
    onOpen: (p) => {
      if (p.enabled) {
        ctrl.navigate('plugin', { id: p.id });
        return;
      }
      void ctrl.openDetailDrawer({
        spec: p.spec,
        name: p.name,
        kind: p.kind,
        icon: p.icon,
        summary_zh: p.summary_zh,
        description: p.description,
      });
    },
  });

  const discoverNav = useListKeyboardNav({
    items: visibleDiscover,
    enabled: ctrl.activeTab === 'discover' && !ctrl.detailTarget,
    onOpen: (item) => {
      void ctrl.openDetailDrawer({
        spec: item.spec,
        name: item.name,
        kind: item.kind,
        icon: item.icon,
        summary_zh: item.summary_zh,
        description: item.description,
      });
    },
  });

  return (
    <div className="mb-stack-16">
      <PageHeader
        title="插件中心"
        description={`管理内置功能模块与外部 Magpie 插件，当前已启用 ${ctrl.counts.enabled}/${ctrl.counts.all} 个。`}
        actions={
          <>
            <Segmented
              size="small"
              value={ctrl.activeTab}
              onChange={(v) => ctrl.setActiveTab(v as PluginsTabKey)}
              options={[
                { label: `已安装 (${ctrl.counts.all})`, value: 'installed' },
                { label: '外部 MCP', value: 'mcp' },
                { label: '发现市场', value: 'discover' },
              ]}
            />
            <Button
              icon={<CloudDownloadOutlined />}
              onClick={() => void ctrl.openLocalMagpieModal()}
            >
              导入 Magpie
            </Button>
            <Button
              icon={<ReloadOutlined />}
              loading={ctrl.reloadingAll}
              onClick={() => void ctrl.handleReloadAll()}
            >
              热重载
            </Button>
            <Button type="primary" icon={<PlusOutlined />} onClick={() => ctrl.setAddOpen(true)}>
              添加插件
            </Button>
          </>
        }
      />

      {ctrl.activeTab === 'installed' ? (
        <>
          <div className={styles.telemetryBar}>
            <MetricRow>
              <MetricInline
                label="已启用"
                value={`${ctrl.counts.enabled}/${ctrl.counts.all}`}
              />
              <MetricInline label="内置模块" value={ctrl.counts.builtin} />
              <MetricInline label="外部插件" value={ctrl.counts.external} />
              <MetricInline label="带页面" value={ctrl.counts.has_page} />
            </MetricRow>
            <span className={styles.kbdHint}>j / k 切换 · Enter 进入插件</span>
          </div>

          <FilterBar
            searchValue={ctrl.searchText}
            searchPlaceholder="搜索插件名、包名或功能…"
            onSearchChange={ctrl.setSearchText}
            chips={[
              { key: 'all', label: '全部', count: ctrl.counts.all },
              { key: 'enabled', label: '已启用', count: ctrl.counts.enabled },
              { key: 'builtin', label: '内置', count: ctrl.counts.builtin },
              { key: 'external', label: '外部', count: ctrl.counts.external },
              { key: 'has_page', label: '有页面', count: ctrl.counts.has_page },
              { key: 'dev', label: '开发中', count: ctrl.counts.dev },
            ]}
            activeChip={ctrl.installedChip}
            onChipChange={(k) => ctrl.setInstalledChip(k as InstalledChip)}
            hasActiveFilter={ctrl.installedChip !== 'all' || Boolean(ctrl.searchText.trim())}
            onClear={() => {
              ctrl.setInstalledChip('all');
              ctrl.setSearchText('');
            }}
            resultCount={ctrl.filteredInstalled.length}
            resultUnit="个插件"
            extra={
              <Tooltip title="开启后优先从 jsDelivr 拉取社区目录，并用 npmmirror 安装包">
                <div className="mb-row">
                  <span className="mb-text-xs mb-muted">中国镜像</span>
                  <Switch
                    size="small"
                    checked={ctrl.mirrorsCn}
                    onChange={(c) => void ctrl.handleToggleMirrors(c)}
                  />
                </div>
              </Tooltip>
            }
          />

          {ctrl.filteredInstalled.length === 0 ? (
            <div className="mb-surface">
              <EmptyState
                title="没有匹配的已安装插件"
                description="试试清空筛选条件或点击右上角「添加插件」。"
                action={
                  <Button
                    onClick={() => {
                      ctrl.setInstalledChip('all');
                      ctrl.setSearchText('');
                    }}
                  >
                    清空筛选
                  </Button>
                }
              />
            </div>
          ) : (
            <div className="mb-stack-16">
              {activeInstalled.length > 0 && (
                <div className={styles.pluginGrid}>
                  {activeInstalled.map((p, idx) => {
                    const sourceLabel = p.builtin
                      ? '内置'
                      : p.source_type === 'local'
                        ? '本地开发'
                        : p.source_type || '外部';
                    const hasPage = Boolean(p.page || p.page_url);
                    const cardCls = [
                      styles.pluginCard,
                      p.enabled ? styles.pluginCardEnabled : styles.pluginCardDisabled,
                      styles.pluginCardClickable,
                      idx === installedNav.activeIndex ? 'mb-kbd-active' : '',
                    ]
                      .filter(Boolean)
                      .join(' ');
                    return (
                      <div
                        key={p.id}
                        className={cardCls}
                        onMouseEnter={() => {
                          if (p.enabled) prefetchPluginPage(p.id);
                        }}
                        onFocus={() => {
                          if (p.enabled) prefetchPluginPage(p.id);
                        }}
                        onClick={() => {
                          if (p.enabled) {
                            ctrl.navigate('plugin', { id: p.id });
                          } else {
                            void ctrl.openDetailDrawer({
                              spec: p.spec,
                              name: p.name,
                              kind: p.kind,
                              icon: p.icon,
                              summary_zh: p.summary_zh,
                              description: p.description,
                            });
                          }
                        }}
                      >
                        <div className={styles.cardHead}>
                          <div className={styles.cardHeadLeft}>
                            <div
                              data-tone={getPluginIconTone(p.icon, p.kind, p.id || p.spec)}
                              className={
                                p.enabled
                                  ? `${styles.iconBox} ${styles.iconBoxActive}`
                                  : styles.iconBox
                              }
                            >
                              {renderPluginIcon(p.icon, p.kind, p.id || p.spec)}
                            </div>
                            <div className={styles.cardTitleBox}>
                              <div className="mb-row-wrap">
                                {p.enabled && <StatusDot status="ok" />}
                                <span className={styles.pluginName} title={p.name}>
                                  {p.name}
                                </span>
                                <StatusChip tone={p.builtin ? 'accent' : 'neutral'}>
                                  {sourceLabel}
                                </StatusChip>
                                {isMagpieDependentPlugin(p) && (
                                  <Tooltip title="该插件完全依赖 Magpie 网关">
                                    <StatusChip tone="warning">&lt;MG&gt;</StatusChip>
                                  </Tooltip>
                                )}
                                {hasPage && <StatusChip tone="neutral">有页面</StatusChip>}
                              </div>
                              <span className={styles.pluginSpec} title={p.spec}>
                                {p.spec} · v{p.version}
                              </span>
                            </div>
                          </div>

                          <div onClick={(e) => e.stopPropagation()}>
                            <Switch
                              size="small"
                              checked={p.enabled}
                              loading={ctrl.togglingId === p.id}
                              onChange={(checked) => void ctrl.handleToggle(p, checked)}
                            />
                          </div>
                        </div>

                        <div
                          className={styles.pluginSummary}
                          title={p.summary_zh || p.description || undefined}
                        >
                          {p.summary_zh || p.description || '暂无简介'}
                        </div>

                        {p.load_error && <Banner tone="warning">{p.load_error}</Banner>}

                        <div className={styles.cardFoot} onClick={(e) => e.stopPropagation()}>
                          <div className="mb-row-wrap">
                            {p.enabled && (
                              <Button
                                size="small"
                                icon={<ExportOutlined />}
                                onClick={() => ctrl.navigate('plugin', { id: p.id })}
                              >
                                {hasPage ? '打开页面' : '工作台'}
                              </Button>
                            )}
                            <Button
                              size="small"
                              type="text"
                              icon={<InfoCircleOutlined />}
                              onClick={() =>
                                void ctrl.openDetailDrawer({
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
                                ctrl.setOptionsPlugin(p);
                                ctrl.setOptionsDraft(JSON.stringify(p.options || {}, null, 2));
                              }}
                            >
                              选项
                            </Button>
                            {shouldFoldDisabled && (
                              <>
                                <Tooltip title="上移（同步侧边栏顺序）">
                                  <Button
                                    size="small"
                                    type="text"
                                    icon={<ArrowUpOutlined />}
                                    disabled={activeInstalled.findIndex((x) => x.id === p.id) <= 0}
                                    onClick={() =>
                                      void ctrl.handleMovePlugin(
                                        p.id,
                                        'up',
                                        activeInstalled.map((x) => x.id)
                                      )
                                    }
                                  />
                                </Tooltip>
                                <Tooltip title="下移（同步侧边栏顺序）">
                                  <Button
                                    size="small"
                                    type="text"
                                    icon={<ArrowDownOutlined />}
                                    disabled={
                                      activeInstalled.findIndex((x) => x.id === p.id) >=
                                      activeInstalled.length - 1
                                    }
                                    onClick={() =>
                                      void ctrl.handleMovePlugin(
                                        p.id,
                                        'down',
                                        activeInstalled.map((x) => x.id)
                                      )
                                    }
                                  />
                                </Tooltip>
                              </>
                            )}
                          </div>

                          {!p.builtin && (
                            <Popconfirm
                              title={`卸载插件「${p.name}」？`}
                              description="将从 plugins.json 中移除该插件记录。"
                              okText="确认卸载"
                              cancelText="取消"
                              okButtonProps={{ danger: true }}
                              onConfirm={() => void ctrl.handleRemove(p)}
                            >
                              <Button
                                size="small"
                                danger
                                type="text"
                                icon={<DeleteOutlined />}
                                loading={ctrl.removingId === p.id}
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

              {disabledInstalled.length > 0 && (
                <Collapse
                  size="small"
                  activeKey={disabledFoldOpen ? ['disabled'] : []}
                  onChange={(keys) => {
                    const next = Array.isArray(keys) ? keys.includes('disabled') : keys === 'disabled';
                    setDisabledFoldOpen(next);
                    writeFoldPref('plugins-disabled', next);
                  }}
                  items={[
                    {
                      key: 'disabled',
                      label: `已停用插件 (${disabledInstalled.length})`,
                      children: (
                        <div className={styles.pluginGrid}>
                          {disabledInstalled.map((p) => {
                            const sourceLabel = p.builtin
                              ? '内置'
                              : p.source_type === 'local'
                                ? '本地开发'
                                : p.source_type || '外部';
                            const hasPage = Boolean(p.page || p.page_url);
                            return (
                              <div
                                key={p.id}
                                className={`${styles.pluginCard} ${styles.pluginCardDisabled}`}
                              >
                                <div className={styles.cardHead}>
                                  <div className={styles.cardHeadLeft}>
                                    <div
                                      data-tone={getPluginIconTone(p.icon, p.kind, p.id || p.spec)}
                                      className={styles.iconBox}
                                    >
                                      {renderPluginIcon(p.icon, p.kind, p.id || p.spec)}
                                    </div>
                                    <div className={styles.cardTitleBox}>
                                      <div className="mb-row-wrap">
                                        <span className={styles.pluginName} title={p.name}>
                                          {p.name}
                                        </span>
                                        <StatusChip tone={p.builtin ? 'accent' : 'neutral'}>
                                          {sourceLabel}
                                        </StatusChip>
                                        {isMagpieDependentPlugin(p) && (
                                          <Tooltip title="该插件完全依赖 Magpie 网关">
                                            <StatusChip tone="warning">&lt;MG&gt;</StatusChip>
                                          </Tooltip>
                                        )}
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
                                    loading={ctrl.togglingId === p.id}
                                    onChange={(checked) => void ctrl.handleToggle(p, checked)}
                                  />
                                </div>

                                <div
                                  className={styles.pluginSummary}
                                  title={p.summary_zh || p.description || undefined}
                                >
                                  {p.summary_zh || p.description || '暂无简介'}
                                </div>

                                <div className={styles.cardFoot}>
                                  <div className="mb-row-wrap">
                                    <Button
                                      size="small"
                                      type="text"
                                      icon={<InfoCircleOutlined />}
                                      onClick={() =>
                                        void ctrl.openDetailDrawer({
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
                                        ctrl.setOptionsPlugin(p);
                                        ctrl.setOptionsDraft(JSON.stringify(p.options || {}, null, 2));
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
                                      onConfirm={() => void ctrl.handleRemove(p)}
                                    >
                                      <Button
                                        size="small"
                                        danger
                                        type="text"
                                        icon={<DeleteOutlined />}
                                        loading={ctrl.removingId === p.id}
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
                      ),
                    },
                  ]}
                />
              )}
            </div>
          )}

          {ctrl.pluginPanels.length > 0 && (
            <Section
              title={`插件面板 (${ctrl.pluginPanels.length})`}
              description="由已启用外部插件声明的内嵌配置与状态面板。"
            >
              <div className="mb-stack-12">
                {ctrl.pluginPanels.map(({ plugin, panel }) => {
                  const panelTitle = panel.titles?.zh || panel.title || plugin.name;
                  return (
                    <div
                      key={`${plugin.id}-panel-${panel.index}`}
                      className="mb-subtle-box mb-stack-12"
                    >
                      <div className="mb-row-wrap">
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
      ) : ctrl.activeTab === 'mcp' ? (
        <PluginsExternalMcpTab />
      ) : (
        <>
          <FilterBar
            searchValue={ctrl.searchText}
            searchPlaceholder="搜索社区插件名、包名或功能…"
            onSearchChange={ctrl.setSearchText}
            chips={[
              { key: 'all', label: '全部' },
              { key: 'page', label: '页面' },
              { key: 'tools', label: 'MCP 工具' },
              { key: 'middleware', label: '中间件' },
              { key: 'provider', label: '模型源' },
            ]}
            activeChip={ctrl.discoverChip}
            onChipChange={ctrl.setDiscoverChip}
            hasActiveFilter={ctrl.discoverChip !== 'all' || Boolean(ctrl.searchText.trim())}
            onClear={() => {
              ctrl.setDiscoverChip('all');
              ctrl.setSearchText('');
            }}
            resultCount={ctrl.filteredDiscover.length}
            resultUnit="个插件"
            extra={
              <div className="mb-row-wrap">
                {ctrl.discoverSource && (
                  <StatusChip tone="neutral">{ctrl.discoverSource}</StatusChip>
                )}
                <div className="mb-row">
                  <span className="mb-text-xs mb-muted">仅看本机可用</span>
                  <Switch
                    size="small"
                    checked={ctrl.onlyCompatible}
                    onChange={ctrl.setOnlyCompatible}
                  />
                </div>
                <div className="mb-row">
                  <span className="mb-text-xs mb-muted">中国镜像</span>
                  <Switch
                    size="small"
                    checked={ctrl.mirrorsCn}
                    onChange={(c) => void ctrl.handleToggleMirrors(c)}
                  />
                </div>
                <Button
                  size="small"
                  icon={<ReloadOutlined />}
                  loading={ctrl.discoverLoading}
                  onClick={() => void ctrl.loadDiscover()}
                >
                  同步目录
                </Button>
                <span className={styles.kbdHint}>j / k · Enter 详情</span>
              </div>
            }
          />

          {ctrl.discoverLoading && ctrl.discoverItems.length === 0 ? (
            <ListSkeleton rows={4} />
          ) : visibleDiscover.length === 0 ? (
            <div className="mb-surface">
              <EmptyState title="没有找到匹配的社区插件" />
            </div>
          ) : (
            <div className={styles.discoverGrid}>
              {visibleDiscover.map((item, idx) => {
                const matchedInstalled = ctrl.plugins.find((p) => p.spec === item.spec);
                const cardCls = [
                  styles.pluginCard,
                  styles.pluginCardClickable,
                  idx === discoverNav.activeIndex ? 'mb-kbd-active' : '',
                ]
                  .filter(Boolean)
                  .join(' ');
                return (
                  <div
                    key={item.spec}
                    className={cardCls}
                    onClick={() =>
                      void ctrl.openDetailDrawer({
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
                        <div
                          data-tone={getPluginIconTone(item.icon, item.kind, item.spec)}
                          className={`${styles.iconBox} ${styles.iconBoxActive}`}
                        >
                          {renderPluginIcon(item.icon, item.kind, item.spec)}
                        </div>
                        <div className={styles.cardTitleBox}>
                          <div className="mb-row-wrap">
                            <span className={styles.pluginName} title={item.name}>
                              {item.name}
                            </span>
                            {item.official && <StatusChip tone="accent">官方</StatusChip>}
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
                            onClick={() => ctrl.navigate('plugin', { id: matchedInstalled.id })}
                          >
                            打开
                          </Button>
                        ) : (
                          <Button
                            size="small"
                            icon={<CloudDownloadOutlined />}
                            loading={ctrl.installingSpec === item.spec}
                            onClick={() => void ctrl.handleInstallSpec(item.spec)}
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
        plugins={ctrl.plugins}
        addOpen={ctrl.addOpen}
        addSpec={ctrl.addSpec}
        adding={ctrl.adding}
        onAddSpecChange={ctrl.setAddSpec}
        onCloseAdd={() => ctrl.setAddOpen(false)}
        onInstallSpec={(s) => void ctrl.handleInstallSpec(s)}
        installingSpec={ctrl.installingSpec}
        togglingId={ctrl.togglingId}
        onTogglePlugin={(p, c) => void ctrl.handleToggle(p, c)}
        onOpenPluginPage={(id) => ctrl.navigate('plugin', { id })}
        detailTarget={ctrl.detailTarget}
        detailLoading={ctrl.detailLoading}
        detailData={ctrl.detailData}
        onCloseDetail={() => ctrl.setDetailTarget(null)}
        localMagpieOpen={ctrl.localMagpieOpen}
        localMagpieLoading={ctrl.localMagpieLoading}
        localMagpieData={ctrl.localMagpieData}
        onCloseLocalMagpie={() => ctrl.setLocalMagpieOpen(false)}
        optionsPlugin={ctrl.optionsPlugin}
        optionsDraft={ctrl.optionsDraft}
        savingOptions={ctrl.savingOptions}
        onOptionsDraftChange={ctrl.setOptionsDraft}
        onCloseOptions={() => ctrl.setOptionsPlugin(null)}
        onSaveOptions={() => void ctrl.handleSaveOptions()}
        kindLabel={(k) => KIND_LABELS[k] || k}
      />
    </div>
  );
}
