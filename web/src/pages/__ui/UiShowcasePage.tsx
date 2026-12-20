import { useState } from 'react';
import { Button, Input, Segmented, Select, Table, Tag } from 'antd';
import {
  DeleteOutlined,
  EditOutlined,
  ExperimentOutlined,
  FolderOutlined,
  PlusOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import {
  ActionMenu,
  Banner,
  CodeBlock,
  ConfirmDanger,
  CopyText,
  DetailDrawer,
  DetailSkeleton,
  EmptyState,
  FilterBar,
  KeyValueList,
  ListSkeleton,
  MetricInline,
  MetricRow,
  PageHeader,
  RelativeTime,
  Section,
  StatusChip,
  StatusDot,
  StickySaveBar,
} from '../../components/ui';
import { useThemeMode } from '../../theme/ThemeContext';
import type { ThemeMode } from '../../theme/tokens';
import styles from './UiShowcasePage.module.css';

const COLOR_SWATCHES = [
  { name: 'bg.app', cssVar: '--mb-bg-app' },
  { name: 'bg.surface', cssVar: '--mb-bg-surface' },
  { name: 'bg.subtle', cssVar: '--mb-bg-subtle' },
  { name: 'bg.muted', cssVar: '--mb-bg-muted' },
  { name: 'border', cssVar: '--mb-border' },
  { name: 'border.strong', cssVar: '--mb-border-strong' },
  { name: 'text', cssVar: '--mb-text' },
  { name: 'text.secondary', cssVar: '--mb-text-secondary' },
  { name: 'text.tertiary', cssVar: '--mb-text-tertiary' },
  { name: 'accent', cssVar: '--mb-accent' },
  { name: 'accent.solid', cssVar: '--mb-accent-solid' },
  { name: 'accent.subtle', cssVar: '--mb-accent-subtle' },
  { name: 'success', cssVar: '--mb-success' },
  { name: 'warning', cssVar: '--mb-warning' },
  { name: 'danger', cssVar: '--mb-danger' },
];

export function UiShowcasePage() {
  const { mode, resolved, cssVars, setMode } = useThemeMode();
  const [activeTab, setActiveTab] = useState('components');
  const [search, setSearch] = useState('');
  const [chip, setChip] = useState('all');
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [dangerOpen, setDangerOpen] = useState(false);
  const [dirtyCount, setDirtyCount] = useState(2);

  return (
    <div className="mb-stack-24">
      <PageHeader
        breadcrumb={[{ label: '开发调试' }, { label: '设计系统 v3' }]}
        title={
          <>
            <span>组件库展示页</span>
            <StatusChip tone="warning">DEV ONLY</StatusChip>
            <StatusChip tone="accent" dot>
              当前主题：{resolved === 'dark' ? '暗色' : '亮色'}
            </StatusChip>
          </>
        }
        description="安静、紧凑、可信的开发者控制台组件与语义 Token 验收矩阵（仅 dev_mode 可访问）。"
        actions={
          <>
            <Segmented
              value={mode}
              onChange={(val) => setMode(val as ThemeMode)}
              options={[
                { label: '亮色', value: 'light' },
                { label: '暗色', value: 'dark' },
                { label: '跟随系统', value: 'system' },
              ]}
            />
            <Button type="primary" icon={<PlusOutlined />} onClick={() => setDrawerOpen(true)}>
              打开详情抽屉
            </Button>
          </>
        }
        tabs={[
          { key: 'components', label: '核心组件' },
          { key: 'tokens', label: '颜色与排版 Token' },
          { key: 'skeletons', label: '加载与空状态' },
        ]}
        activeTab={activeTab}
        onTabChange={setActiveTab}
      />

      {activeTab === 'tokens' && (
        <>
          <Section
            title="语义颜色 Token (--mb-*)"
            description="亮色与暗色均由 tokens.v3.ts 单一来源生成，自动输出至 CSS 变量与 Ant Design ThemeConfig。"
          >
            <div className={styles.swatchGrid}>
              {COLOR_SWATCHES.map((item) => (
                <div key={item.cssVar} className={styles.swatchCard}>
                  <div
                    className={styles.swatchPreview}
                    style={{ background: `var(${item.cssVar})` }}
                  />
                  <div className="mb-row-between">
                    <span className="mb-text-xs mb-fw-600">{item.name}</span>
                    <span className="mb-text-xs mb-mono mb-tertiary">
                      {cssVars[item.cssVar] || ''}
                    </span>
                  </div>
                </div>
              ))}
            </div>
          </Section>

          <Section title="排版阶梯" description="类名与实际像素严格一致，仅使用 400 / 500 / 600 三档字重。">
            <div className={`${styles.demoSurface} mb-stack-12`}>
              <div className="mb-title">.mb-title — 页面标题 20 / 28 / 600</div>
              <div className="mb-section-title">.mb-section-title — 区块标题 15 / 22 / 600</div>
              <div className="mb-text-md">默认正文 — 14 / 22 / 400（中文与数字 12345 排印验收）</div>
              <div className="mb-text-sm">.mb-text-sm — 表格、列表与表单项 13 / 20 / 400</div>
              <div className="mb-text-xs mb-muted">.mb-text-xs — 辅助说明、表头与时间戳 12 / 18</div>
              <div className="mb-metric">12,480</div>
            </div>
          </Section>
        </>
      )}

      {activeTab === 'components' && (
        <>
          <Section title="指标行 (MetricInline)" description="替代旧版大号统计卡片，支持点击跳转与等宽数字。">
            <MetricRow>
              <MetricInline
                label="今日调用"
                value="1,284"
                hint="较昨日 +12%"
                icon={<ThunderboltOutlined />}
                onClick={() => {}}
              />
              <MetricInline label="被拦下" value="3" hint="近 1 小时" onClick={() => {}} />
              <MetricInline label="可撤销改动" value="7" hint="支持一键恢复" onClick={() => {}} />
              <MetricInline label="活跃项目" value="5" icon={<FolderOutlined />} />
            </MetricRow>
          </Section>

          <Section
            title="状态标记 (StatusChip / StatusDot / Tag)"
            description="状态统一使用 StatusChip；Tag 仅用于用户自定义分类。"
          >
            <div className={`${styles.demoSurface} mb-stack-12`}>
              <div className="mb-row-wrap">
                <StatusChip tone="neutral" dot>
                  只读
                </StatusChip>
                <StatusChip tone="accent" dot>
                  可修改
                </StatusChip>
                <StatusChip tone="success" dot>
                  运行中
                </StatusChip>
                <StatusChip tone="warning" dot>
                  即将过期
                </StatusChip>
                <StatusChip tone="danger" dot>
                  被拦下
                </StatusChip>
                <Tag>自定义标签：后端重构</Tag>
              </div>
              <div className="mb-row-wrap">
                <StatusDot status="ok" label="服务正常" />
                <StatusDot status="warn" label="待审批" />
                <StatusDot status="error" label="已暂停" />
                <StatusDot status="idle" label="未启动" muted />
              </div>
            </div>
          </Section>

          <Section title="横幅通知 (Banner)" description="高度 40px，支持 info / success / warning / danger 四档语义。">
            <div className="mb-stack-8">
              <Banner
                tone="warning"
                actions={
                  <Button size="small" type="link">
                    查看原因 →
                  </Button>
                }
              >
                近 1 小时有 3 次越权命令被拦下
              </Banner>
              <Banner
                tone="danger"
                actions={
                  <Button size="small" danger type="primary">
                    恢复服务
                  </Button>
                }
              >
                所有 AI 已暂停：所有外部工具调用均已阻断
              </Banner>
            </div>
          </Section>

          <Section
            title="筛选条 + 紧凑表格 + 行操作菜单 (FilterBar / Table / ActionMenu)"
            description="控件高 32px、圆角 6px（无胶囊输入框），表格行高 40px，行内至多 1 个可见操作 + ⋯。"
          >
            <FilterBar
              searchValue={search}
              searchPlaceholder="搜索连接或项目…"
              onSearchChange={setSearch}
              chips={[
                { key: 'all', label: '全部', count: 3 },
                { key: 'rw', label: '可修改', count: 2 },
                { key: 'ro', label: '只读', count: 1 },
              ]}
              activeChip={chip}
              onChipChange={setChip}
              filters={
                <Select
                  value="all"
                  options={[
                    { label: '全部方案', value: 'all' },
                    { label: '只看', value: 'low' },
                  ]}
                />
              }
              hasActiveFilter={chip !== 'all' || search.length > 0}
              onClear={() => {
                setChip('all');
                setSearch('');
              }}
              resultCount={3}
              resultUnit="个连接"
            />
            <div className="mb-surface">
              <Table
                rowKey="id"
                pagination={false}
                dataSource={[
                  {
                    id: '1',
                    name: 'Cursor · 开发机',
                    path: 'G:\\AICODE\\202612_mcp_server_box',
                    tone: 'accent' as const,
                    perm: '可修改',
                    updated: new Date(Date.now() - 300000).toISOString(),
                  },
                  {
                    id: '2',
                    name: 'Claude Code · 审查',
                    path: 'G:\\AICODE\\openapi-spec',
                    tone: 'neutral' as const,
                    perm: '只读',
                    updated: new Date(Date.now() - 7200000).toISOString(),
                  },
                ]}
                columns={[
                  { title: '连接名称', dataIndex: 'name' },
                  {
                    title: '项目路径 (CopyText)',
                    dataIndex: 'path',
                    render: (v: string) => <CopyText text={v} middleTruncate={32} />,
                  },
                  {
                    title: '权限',
                    dataIndex: 'perm',
                    render: (v: string, row) => (
                      <StatusChip tone={row.tone} dot>
                        {v}
                      </StatusChip>
                    ),
                  },
                  {
                    title: '最近活跃',
                    dataIndex: 'updated',
                    render: (v: string) => <RelativeTime value={v} />,
                  },
                  {
                    title: '',
                    key: 'act',
                    width: 120,
                    align: 'right',
                    render: () => (
                      <div className="mb-row">
                        <Button size="small" type="link" onClick={() => setDrawerOpen(true)}>
                          详情
                        </Button>
                        <ActionMenu
                          items={[
                            {
                              key: 'edit',
                              label: '编辑配置',
                              icon: <EditOutlined />,
                              onClick: () => setDrawerOpen(true),
                            },
                            {
                              key: 'del',
                              label: '删除连接',
                              icon: <DeleteOutlined />,
                              danger: true,
                              onClick: () => setDangerOpen(true),
                            },
                          ]}
                        />
                      </div>
                    ),
                  },
                ]}
              />
            </div>
          </Section>

          <Section title="键值列表与代码块 (KeyValueList / CodeBlock)">
            <div className={styles.twoCol}>
              <div className={styles.demoSurface}>
                <KeyValueList
                  items={[
                    {
                      key: 'endpoint',
                      label: '本机 MCP 地址',
                      value: 'http://127.0.0.1:18787/mcp',
                      copyText: 'http://127.0.0.1:18787/mcp',
                    },
                    { key: 'version', label: '当前版本', value: 'v0.24.1', mono: true },
                    {
                      key: 'dir',
                      label: '数据目录',
                      value: 'C:\\Users\\blank\\AppData\\Roaming\\mcp-server-box-dev',
                      copyText: 'C:\\Users\\blank\\AppData\\Roaming\\mcp-server-box-dev',
                      spanFull: true,
                    },
                  ]}
                />
              </div>
              <CodeBlock
                title="mcp.json"
                code={`{\n  "mcpServers": {\n    "mcp-box": {\n      "url": "http://127.0.0.1:18787/mcp"\n    }\n  }\n}`}
              />
            </div>
          </Section>

          <Section
            title="表单控件与底部未保存栏 (StickySaveBar)"
            actions={
              <Button size="small" onClick={() => setDirtyCount((c) => (c > 0 ? 0 : 2))}>
                {dirtyCount > 0 ? '隐藏保存条' : '模拟产生改动'}
              </Button>
            }
          >
            <div className={`${styles.demoSurface} mb-row-wrap`}>
              <Input placeholder="标准输入框 32px / 圆角 6px" className="mb-text-sm" />
              <Button>次要按钮</Button>
              <Button danger onClick={() => setDangerOpen(true)}>
                高危确认弹窗
              </Button>
            </div>
          </Section>

          <StickySaveBar
            open={dirtyCount > 0}
            count={dirtyCount}
            onDiscard={() => setDirtyCount(0)}
            onSave={() => setDirtyCount(0)}
          />
        </>
      )}

      {activeTab === 'skeletons' && (
        <>
          <Section title="空状态与错误态 (EmptyState)">
            <div className={styles.twoCol}>
              <div className={styles.demoSurface}>
                <EmptyState
                  icon={<ExperimentOutlined />}
                  title="还没有 AI 连接进来"
                  description="连接后，Claude Code、Cursor 等就能安全读取你授权的项目文件夹。"
                  action={<Button type="primary">连接新的 AI</Button>}
                />
              </div>
              <div className={styles.demoSurface}>
                <EmptyState
                  error
                  title="加载活动记录失败"
                  description="无法连接本机 MCP Box 服务，请检查进程是否仍在运行。"
                  onRetry={() => {}}
                />
              </div>
            </div>
          </Section>

          <Section title="骨架屏 (ListSkeleton / DetailSkeleton)">
            <div className={styles.twoCol}>
              <ListSkeleton rows={3} />
              <DetailSkeleton sections={2} />
            </div>
          </Section>
        </>
      )}

      <DetailDrawer
        open={drawerOpen}
        onClose={() => setDrawerOpen(false)}
        title="Cursor · 开发机"
        statusChip={
          <StatusChip tone="success" dot>
            正常
          </StatusChip>
        }
        actions={[
          { key: 'disable', label: '停用连接', onClick: () => setDrawerOpen(false) },
          {
            key: 'delete',
            label: '删除连接',
            danger: true,
            onClick: () => {
              setDrawerOpen(false);
              setDangerOpen(true);
            },
          },
        ]}
        footer={
          <>
            <Button onClick={() => setDrawerOpen(false)}>关闭</Button>
            <Button type="primary" onClick={() => setDrawerOpen(false)}>
              保存设置
            </Button>
          </>
        }
      >
        <Section title="基本信息">
          <KeyValueList
            columns={1}
            items={[
              { key: 'policy', label: '权限方案', value: '可修改' },
              {
                key: 'url',
                label: '接入端点',
                value: 'http://127.0.0.1:18787/mcp',
                copyText: 'http://127.0.0.1:18787/mcp',
              },
            ]}
          />
        </Section>
      </DetailDrawer>

      <ConfirmDanger
        open={dangerOpen}
        title="删除使用中的连接"
        description="删除后，正在使用该连接的 AI 应用将立即失去访问权限。"
        confirmWord="Cursor"
        okText="确认删除"
        onCancel={() => setDangerOpen(false)}
        onConfirm={() => setDangerOpen(false)}
      />
    </div>
  );
}
