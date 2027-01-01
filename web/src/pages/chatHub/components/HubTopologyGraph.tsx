import type { KeyboardEvent, ReactNode } from 'react';
import { Button, Popover, Select, Slider, Space, Tag } from 'antd';
import {
  ApiOutlined,
  AppstoreOutlined,
  ArrowRightOutlined,
  BookOutlined,
  BranchesOutlined,
  CalendarOutlined,
  CheckCircleFilled,
  ChromeOutlined,
  CloudServerOutlined,
  CloudSyncOutlined,
  ControlOutlined,
  DesktopOutlined,
  EditOutlined,
  IdcardOutlined,
  LaptopOutlined,
  PlayCircleOutlined,
  PoweroffOutlined,
  ReloadOutlined,
  RobotOutlined,
  SafetyCertificateOutlined,
  ScheduleOutlined,
  SettingOutlined,
  StopOutlined,
  SyncOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import type { ChatHubPluginId, ChatHubSection } from '../../../utils/chatHubPluginsMeta';
import { ASSISTANT_PRESETS } from '../../chat/chatTypes';
import type { DirectTransportKind } from '../hubTypes';
import styles from '../chatHub.module.css';

export type HubRouteId = 'magpie' | 'gemini-ext' | 'gemini-sidecar' | 'bot';

export const HUB_ROUTE_SHORT_LABELS: Record<HubRouteId, string> = {
  magpie: 'API 直连',
  'gemini-ext': 'Chrome 同步',
  'gemini-sidecar': 'Go 边车',
  bot: 'Bot 自动',
};

export function resolveActiveHubRoute(
  section: ChatHubSection,
  activeTransportKind: DirectTransportKind
): HubRouteId {
  if (section === 'bot') return 'bot';
  if (activeTransportKind === 'gemini-ext') return 'gemini-ext';
  if (activeTransportKind === 'gemini-sidecar') return 'gemini-sidecar';
  return 'magpie';
}

interface TopologyNodeDef {
  key: string;
  label: string;
  sub: string;
  icon: ReactNode;
  edgeFromPrev?: string;
  role?: 'origin' | 'bridge' | 'target';
}

interface RouteSettingAction {
  key: string;
  label: string;
  icon: ReactNode;
  loading?: boolean;
  danger?: boolean;
  onClick?: () => void;
  popoverContent?: ReactNode;
  popoverTitle?: string;
}

interface TopologyRouteDef {
  id: HubRouteId;
  shortLabel: string;
  tabIcon: ReactNode;
  indexLabel: string;
  title: string;
  tagline: string;
  bestFor: string;
  prerequisite: string;
  pluginId: ChatHubPluginId;
  enabled: boolean;
  statusLabel: string;
  statusColor: string;
  dotTone: 'active' | 'ready' | 'warn' | 'muted';
  nodes: TopologyNodeDef[];
  primaryActionLabel: string;
  settingsActions: RouteSettingAction[];
}

export interface HubTopologyGraphProps {
  activeRoute: HubRouteId;
  focusedRoute: HubRouteId;
  onFocusRoute: (route: HubRouteId) => void;
  aiChatEnabled: boolean;
  geminiWebEnabled: boolean;
  botFactoryEnabled: boolean;
  enablingPluginId: string | null;
  magpieEnabled: boolean;
  magpieOk: boolean;
  magpieModelCount: number;
  enablingMagpie: boolean;
  presetId: string;
  presetName: string;
  presetDescription: string;
  temperature: number;
  onChangePreset: (presetId: string) => void;
  onChangeTemperature: (value: number) => void;
  bridgeReachable: boolean;
  bridgeRunning: boolean;
  bridgeIsExtMode: boolean;
  bridgeActionBusy: boolean;
  extTabCount: number;
  sidecarAccountCount: number;
  botCount: number;
  needsYouCount: number;
  onSelectRoute: (route: HubRouteId) => void | Promise<void>;
  onEnableSubPlugin: (pluginId: ChatHubPluginId) => void;
  onEnableMagpie: () => void;
  onOpenMagpieSettings: () => void;
  onOpenCustomInstructions: () => void;
  onSyncServerThreads: () => void;
  onStartSidecar: () => void;
  onStopSidecar: () => void;
  onOpenBridgeModal: (
    name: 'connection' | 'settings' | 'models' | 'guide' | 'profiles',
    modeOverride?: 'extension' | 'sidecar'
  ) => void;
  onOpenBridgeConsole: (tab?: 'to-api' | 'chrome' | 'sidecar' | 'guide') => void;
  onRunBridgeDoctor: () => void;
  onRefreshBridge: () => void;
  onOpenBotSettings: (tab: 'bots' | 'schedule' | 'cards') => void;
  onOpenBotConnections: () => void;
}

export function HubTopologyGraph({
  activeRoute,
  focusedRoute,
  onFocusRoute,
  aiChatEnabled,
  geminiWebEnabled,
  botFactoryEnabled,
  enablingPluginId,
  magpieEnabled,
  magpieOk,
  magpieModelCount,
  enablingMagpie,
  presetId,
  presetName,
  presetDescription,
  temperature,
  onChangePreset,
  onChangeTemperature,
  bridgeReachable,
  bridgeRunning,
  bridgeIsExtMode,
  bridgeActionBusy,
  extTabCount,
  sidecarAccountCount,
  botCount,
  needsYouCount,
  onSelectRoute,
  onEnableSubPlugin,
  onEnableMagpie,
  onOpenMagpieSettings,
  onOpenCustomInstructions,
  onSyncServerThreads,
  onStartSidecar,
  onStopSidecar,
  onOpenBridgeModal,
  onOpenBridgeConsole,
  onRunBridgeDoctor,
  onRefreshBridge,
  onOpenBotSettings,
  onOpenBotConnections,
}: HubTopologyGraphProps) {
  const presetPopoverContent = (
    <div className={`mb-stack-12 ${styles.presetPopover}`}>
      <div>
        <div className="mb-text-xs mb-fw-600 mb-mb4">助手角色预设</div>
        <Select
          size="small"
          className="mb-w-full"
          value={presetId}
          onChange={onChangePreset}
          options={ASSISTANT_PRESETS.map((p) => ({
            value: p.id,
            label: `${p.name}（${p.badge}）`,
          }))}
        />
        <div className="mb-text-xs mb-muted mb-mt-8">{presetDescription}</div>
      </div>

      <div>
        <div className="mb-row-between">
          <span className="mb-text-xs mb-fw-600">采样温度（Temperature）</span>
          <Tag className={styles.compactTag}>{temperature.toFixed(1)}</Tag>
        </div>
        <Slider
          min={0}
          max={1.2}
          step={0.1}
          value={temperature}
          onChange={onChangeTemperature}
        />
        <div className="mb-row-between mb-text-xs mb-tertiary">
          <span>严谨精确 (0.0)</span>
          <span>发散创意 (1.2)</span>
        </div>
      </div>
    </div>
  );

  const routes: TopologyRouteDef[] = [
    {
      id: 'magpie',
      shortLabel: 'API 直连',
      tabIcon: <ApiOutlined />,
      indexLabel: '方案 1',
      title: 'API 直连（Magpie 网关）',
      tagline: '日常写代码最稳',
      bestFor: '直接读写项目文件、跑命令、多模型并排对比；危险操作会先弹窗请你批准。',
      prerequisite: '开启本机 Magpie 网关并配置至少 1 个 API 模型。',
      pluginId: 'ai-chat',
      enabled: aiChatEnabled,
      statusLabel: !aiChatEnabled
        ? '插件已停用'
        : !magpieEnabled
          ? '网关未开启'
          : !magpieOk
            ? '网关离线'
            : `已就绪 · ${magpieModelCount} 模型`,
      statusColor: !aiChatEnabled
        ? 'default'
        : !magpieEnabled || !magpieOk
          ? 'orange'
          : 'green',
      dotTone: !aiChatEnabled
        ? 'muted'
        : !magpieEnabled || !magpieOk
          ? 'warn'
          : activeRoute === 'magpie'
            ? 'active'
            : 'ready',
      nodes: [
        {
          key: 'origin',
          label: 'MCP Box',
          sub: '工作台发起',
          icon: <DesktopOutlined />,
          role: 'origin',
        },
        {
          key: 'magpie',
          label: 'Magpie 网关',
          sub: '统一 API 路由',
          icon: <ApiOutlined />,
          edgeFromPrev: '控制',
          role: 'bridge',
        },
        {
          key: 'model',
          label: '云端/本地模型',
          sub: '流式 / 多模型对比',
          icon: <ThunderboltOutlined />,
          edgeFromPrev: 'API 请求',
          role: 'bridge',
        },
        {
          key: 'local',
          label: '本机',
          sub: '文件 / 终端 / 审批',
          icon: <LaptopOutlined />,
          edgeFromPrev: 'MCP 工具',
          role: 'target',
        },
      ],
      primaryActionLabel: '切到 API 直连',
      settingsActions: !aiChatEnabled
        ? [
            {
              key: 'enable-ai',
              label: '启用 AI 对话插件',
              icon: <PoweroffOutlined />,
              loading: enablingPluginId === 'ai-chat',
              onClick: () => onEnableSubPlugin('ai-chat'),
            },
          ]
        : [
            ...(!magpieEnabled
              ? [
                  {
                    key: 'enable-magpie',
                    label: '一键开启 Magpie',
                    icon: <PlayCircleOutlined />,
                    loading: enablingMagpie,
                    onClick: onEnableMagpie,
                  },
                ]
              : []),
            {
              key: 'magpie-cfg',
              label: 'API 网关设置',
              icon: <SettingOutlined />,
              onClick: onOpenMagpieSettings,
            },
            {
              key: 'preset-temp',
              label: `角色与温度 (${presetName} · ${temperature.toFixed(1)})`,
              icon: <ControlOutlined />,
              popoverTitle: '助手角色与采样温度',
              popoverContent: presetPopoverContent,
            },
            {
              key: 'custom-inst',
              label: '全局指令',
              icon: <EditOutlined />,
              onClick: onOpenCustomInstructions,
            },
            {
              key: 'sync-sqlite',
              label: '同步 SQLite 历史',
              icon: <CloudSyncOutlined />,
              onClick: onSyncServerThreads,
            },
          ],
    },
    {
      id: 'gemini-ext',
      shortLabel: 'Chrome 同步',
      tabIcon: <ChromeOutlined />,
      indexLabel: '方案 2',
      title: 'Chrome 同步控制（Gemini 网页版）',
      tagline: '免 API · 所见即所得',
      bestFor: '零 API 费用复用网页版 Gemini，支持 Ctrl+V 贴图、异步队列，网页回复带 @MCP 自动回传本机执行。',
      prerequisite: '在 Chrome 安装扩展并打开一个已登录的 gemini.google.com 标签页。',
      pluginId: 'gemini-web',
      enabled: geminiWebEnabled,
      statusLabel: !geminiWebEnabled
        ? '插件已停用'
        : !bridgeIsExtMode
          ? '当前后端为边车（点右上角可热切）'
          : bridgeReachable
            ? `在线 · ${extTabCount} 个标签页`
            : '待连接浏览器',
      statusColor: !geminiWebEnabled
        ? 'default'
        : !bridgeIsExtMode
          ? 'default'
          : bridgeReachable
            ? 'green'
            : 'orange',
      dotTone: !geminiWebEnabled
        ? 'muted'
        : !bridgeIsExtMode
          ? 'muted'
          : !bridgeReachable
            ? 'warn'
            : activeRoute === 'gemini-ext'
              ? 'active'
              : 'ready',
      nodes: [
        {
          key: 'origin',
          label: 'MCP Box',
          sub: '发送指令',
          icon: <DesktopOutlined />,
          role: 'origin',
        },
        {
          key: 'chrome',
          label: 'Gemini 网页',
          sub: 'Chrome 扩展同步',
          icon: <ChromeOutlined />,
          edgeFromPrev: '同步控制',
          role: 'bridge',
        },
        {
          key: 'back',
          label: 'MCP Box',
          sub: '接收 @MCP 回传',
          icon: <SyncOutlined />,
          edgeFromPrev: '发送回传',
          role: 'bridge',
        },
        {
          key: 'local',
          label: '本机',
          sub: '安全执行工具',
          icon: <LaptopOutlined />,
          edgeFromPrev: '执行',
          role: 'target',
        },
      ],
      primaryActionLabel: bridgeIsExtMode ? '切到 Chrome 同步' : '热切插件后端并进入',
      settingsActions: !geminiWebEnabled
        ? [
            {
              key: 'enable-gw',
              label: '启用逆向桥接插件',
              icon: <PoweroffOutlined />,
              loading: enablingPluginId === 'gemini-web',
              onClick: () => onEnableSubPlugin('gemini-web'),
            },
          ]
        : [
            {
              key: 'ext-to-api',
              label: 'To-API 控制台',
              icon: <ApiOutlined />,
              onClick: () => onOpenBridgeConsole('to-api'),
            },
            {
              key: 'ext-console',
              label: 'Chrome 完整设置',
              icon: <SettingOutlined />,
              onClick: () => onOpenBridgeConsole('chrome'),
            },
            {
              key: 'ext-conn',
              label: '配对与标签页',
              icon: <ChromeOutlined />,
              onClick: () => onOpenBridgeModal('connection', 'extension'),
            },
            {
              key: 'ext-profiles',
              label: '多站点 Profile',
              icon: <EditOutlined />,
              onClick: () => onOpenBridgeModal('profiles', 'extension'),
            },
            {
              key: 'ext-guide',
              label: '接入与排查指南',
              icon: <BookOutlined />,
              onClick: () => onOpenBridgeModal('guide', 'extension'),
            },
            {
              key: 'ext-doctor',
              label: '连通性体检',
              icon: <SafetyCertificateOutlined />,
              loading: bridgeActionBusy,
              onClick: onRunBridgeDoctor,
            },
            {
              key: 'ext-reload',
              label: '刷新状态',
              icon: <ReloadOutlined />,
              loading: bridgeActionBusy,
              onClick: onRefreshBridge,
            },
          ],
    },
    {
      id: 'gemini-sidecar',
      shortLabel: 'Go 边车',
      tabIcon: <CloudServerOutlined />,
      indexLabel: '方案 3',
      title: 'Go 边车协议直连（模拟 Gemini Web）',
      tagline: '免 API · 免开浏览器',
      bestFor: '无需开 Chrome 窗口，后台 Go 边车直接模拟网页协议，支持多账号轮换、深度思考与多模型对比。',
      prerequisite: '切换至 Go 边车后端、启动本地边车进程并导入至少 1 个账号凭据。',
      pluginId: 'gemini-web',
      enabled: geminiWebEnabled,
      statusLabel: !geminiWebEnabled
        ? '插件已停用'
        : bridgeIsExtMode
          ? '当前后端为插件（点右上角可热切）'
          : bridgeReachable
            ? `运行中 · ${sidecarAccountCount} 账号`
            : '边车未启动',
      statusColor: !geminiWebEnabled
        ? 'default'
        : bridgeIsExtMode
          ? 'default'
          : bridgeReachable
            ? 'green'
            : 'orange',
      dotTone: !geminiWebEnabled
        ? 'muted'
        : bridgeIsExtMode
          ? 'muted'
          : !bridgeReachable
            ? 'warn'
            : activeRoute === 'gemini-sidecar'
              ? 'active'
              : 'ready',
      nodes: [
        {
          key: 'origin',
          label: 'MCP Box',
          sub: '本地调度',
          icon: <DesktopOutlined />,
          role: 'origin',
        },
        {
          key: 'sidecar',
          label: 'Go 边车',
          sub: '模拟网页协议',
          icon: <CloudServerOutlined />,
          edgeFromPrev: '调用边车',
          role: 'bridge',
        },
        {
          key: 'back',
          label: 'MCP Box',
          sub: '解析与回传',
          icon: <SyncOutlined />,
          edgeFromPrev: '发送回传',
          role: 'bridge',
        },
        {
          key: 'local',
          label: '本机',
          sub: '文件 / 终端',
          icon: <LaptopOutlined />,
          edgeFromPrev: '执行',
          role: 'target',
        },
      ],
      primaryActionLabel: !bridgeIsExtMode ? '切到 Go 边车' : '热切边车后端并进入',
      settingsActions: !geminiWebEnabled
        ? [
            {
              key: 'enable-gw-sc',
              label: '启用逆向桥接插件',
              icon: <PoweroffOutlined />,
              loading: enablingPluginId === 'gemini-web',
              onClick: () => onEnableSubPlugin('gemini-web'),
            },
          ]
        : [
            ...(!bridgeIsExtMode && !bridgeReachable
              ? [
                  {
                    key: 'sc-start',
                    label: '启动边车',
                    icon: <PlayCircleOutlined />,
                    loading: bridgeActionBusy,
                    onClick: onStartSidecar,
                  },
                ]
              : !bridgeIsExtMode && bridgeRunning
                ? [
                    {
                      key: 'sc-stop',
                      label: '停止边车',
                      icon: <StopOutlined />,
                      danger: true,
                      loading: bridgeActionBusy,
                      onClick: onStopSidecar,
                    },
                  ]
                : []),
            {
              key: 'sc-to-api',
              label: 'To-API 控制台',
              icon: <ApiOutlined />,
              onClick: () => onOpenBridgeConsole('to-api'),
            },
            {
              key: 'sc-console',
              label: '边车完整控制台',
              icon: <SettingOutlined />,
              onClick: () => onOpenBridgeConsole('sidecar'),
            },
            {
              key: 'sc-accounts',
              label: '账号与连接',
              icon: <ApiOutlined />,
              onClick: () => onOpenBridgeModal('connection', 'sidecar'),
            },
            {
              key: 'sc-models',
              label: '逆向模型目录',
              icon: <AppstoreOutlined />,
              onClick: () => onOpenBridgeModal('models', 'sidecar'),
            },
            {
              key: 'sc-settings',
              label: '边车引擎设置',
              icon: <SettingOutlined />,
              onClick: () => onOpenBridgeModal('settings', 'sidecar'),
            },
            {
              key: 'sc-doctor',
              label: '连通性体检',
              icon: <SafetyCertificateOutlined />,
              loading: bridgeActionBusy,
              onClick: onRunBridgeDoctor,
            },
            {
              key: 'sc-guide',
              label: '接入指南',
              icon: <BookOutlined />,
              onClick: () => onOpenBridgeModal('guide', 'sidecar'),
            },
          ],
    },
    {
      id: 'bot',
      shortLabel: 'Bot 自动',
      tabIcon: <RobotOutlined />,
      indexLabel: '方案 4',
      title: 'Bot 协作室（后台自动执行）',
      tagline: '异步派单 · 自动值班',
      bestFor: '把代码审查、修 Bug、定时巡检派给后台机器人自动跑，卡住时红点提醒拍板，随时拉回同步试聊。',
      prerequisite: '配置至少 1 个已授权 AI 账号与项目值守机器人。',
      pluginId: 'bot-factory',
      enabled: botFactoryEnabled,
      statusLabel: !botFactoryEnabled
        ? '插件已停用'
        : needsYouCount > 0
          ? `${needsYouCount} 项待你拍板`
          : `已配置 ${botCount} 个机器人`,
      statusColor: !botFactoryEnabled ? 'default' : needsYouCount > 0 ? 'orange' : 'purple',
      dotTone: !botFactoryEnabled
        ? 'muted'
        : needsYouCount > 0
          ? 'warn'
          : activeRoute === 'bot'
            ? 'active'
            : 'ready',
      nodes: [
        {
          key: 'trigger',
          label: '派单 / 定时',
          sub: '按需或定时触发',
          icon: <ScheduleOutlined />,
          role: 'origin',
        },
        {
          key: 'bot',
          label: 'Bot 引擎',
          sub: '多角色编排',
          icon: <RobotOutlined />,
          edgeFromPrev: '编排调度',
          role: 'bridge',
        },
        {
          key: 'reuse',
          label: '复用通道',
          sub: 'API / 插件 / 边车',
          icon: <BranchesOutlined />,
          edgeFromPrev: '自动调用',
          role: 'bridge',
        },
        {
          key: 'local',
          label: '本机 / 看板',
          sub: '产出与审批提醒',
          icon: <LaptopOutlined />,
          edgeFromPrev: 'MCP 执行',
          role: 'target',
        },
      ],
      primaryActionLabel: '进入自动任务',
      settingsActions: !botFactoryEnabled
        ? [
            {
              key: 'enable-bot',
              label: '启用 Bot 工厂插件',
              icon: <PoweroffOutlined />,
              loading: enablingPluginId === 'bot-factory',
              onClick: () => onEnableSubPlugin('bot-factory'),
            },
          ]
        : [
            {
              key: 'bot-list',
              label: `机器人管理 (${botCount})`,
              icon: <RobotOutlined />,
              onClick: () => onOpenBotSettings('bots'),
            },
            {
              key: 'bot-schedule',
              label: '连接与定时调度',
              icon: <CalendarOutlined />,
              onClick: () => onOpenBotSettings('schedule'),
            },
            {
              key: 'bot-cards',
              label: '巡检卡配置',
              icon: <IdcardOutlined />,
              onClick: () => onOpenBotSettings('cards'),
            },
            {
              key: 'bot-connections',
              label: 'AI 授权账号',
              icon: <SafetyCertificateOutlined />,
              onClick: onOpenBotConnections,
            },
          ],
    },
  ];

  const currentRoute = routes.find((r) => r.id === focusedRoute) || routes[0];
  const isCurrentActive = activeRoute === currentRoute.id;

  const dotToneClass = (tone: TopologyRouteDef['dotTone']) => {
    if (tone === 'active') return styles.tabDotActive;
    if (tone === 'ready') return styles.tabDotReady;
    if (tone === 'warn') return styles.tabDotWarn;
    return styles.tabDotMuted;
  };

  const handleTabKeyDown = (e: KeyboardEvent<HTMLButtonElement>, idx: number) => {
    if (e.key === 'ArrowRight') {
      e.preventDefault();
      onFocusRoute(routes[(idx + 1) % routes.length].id);
    } else if (e.key === 'ArrowLeft') {
      e.preventDefault();
      onFocusRoute(routes[(idx - 1 + routes.length) % routes.length].id);
    }
  };

  return (
    <div className={styles.topoTabbedRoot}>
      {/* Top 4-Scheme Tab Bar: only 1 diagram is rendered below at any time */}
      <div className={styles.topoTabBar} role="tablist" aria-label="切换查看方案链路图">
        {routes.map((r, idx) => {
          const isSelected = r.id === currentRoute.id;
          const isRunning = r.id === activeRoute;
          return (
            <button
              key={r.id}
              type="button"
              role="tab"
              aria-selected={isSelected}
              className={
                isSelected
                  ? `${styles.topoTabBtn} ${styles.topoTabBtnSelected}`
                  : styles.topoTabBtn
              }
              onClick={() => onFocusRoute(r.id)}
              onKeyDown={(e) => handleTabKeyDown(e, idx)}
            >
              <span className={styles.topoTabIcon}>{r.tabIcon}</span>
              <span className={styles.topoTabLabel}>{r.shortLabel}</span>
              {isRunning ? (
                <span className={styles.topoTabActivePill}>使用中</span>
              ) : (
                <span className={`${styles.tabDot} ${dotToneClass(r.dotTone)}`} />
              )}
            </button>
          );
        })}
      </div>

      {/* Single Focused Route Hero Stage */}
      <div
        role="tabpanel"
        aria-label={currentRoute.title}
        className={
          isCurrentActive
            ? `${styles.topoStage} ${styles.topoStageActive}`
            : styles.topoStage
        }
      >
        <div className={styles.topoStageHeader}>
          <div className={styles.topoRouteTitleWrap}>
            <span className={styles.topoIndexPill}>{currentRoute.indexLabel}</span>
            <span className={styles.topoStageTitle}>{currentRoute.title}</span>
            <Tag className={styles.compactTag}>{currentRoute.tagline}</Tag>
            <Tag color={currentRoute.statusColor} className={styles.compactTag}>
              {currentRoute.statusLabel}
            </Tag>
          </div>

          <div>
            {isCurrentActive ? (
              <span className={styles.topoActiveBadge}>
                <CheckCircleFilled />
                <span>当前正在使用</span>
              </span>
            ) : currentRoute.enabled ? (
              <Button
                type="primary"
                size="small"
                icon={<ArrowRightOutlined />}
                loading={
                  bridgeActionBusy &&
                  (currentRoute.id === 'gemini-ext' || currentRoute.id === 'gemini-sidecar')
                }
                onClick={() => void onSelectRoute(currentRoute.id)}
              >
                {currentRoute.primaryActionLabel}
              </Button>
            ) : (
              <Button
                type="primary"
                size="small"
                icon={<PoweroffOutlined />}
                loading={enablingPluginId === currentRoute.pluginId}
                onClick={() => onEnableSubPlugin(currentRoute.pluginId)}
              >
                启用插件
              </Button>
            )}
          </div>
        </div>

        {/* Large Executive Node-Flow Diagram for the selected route ONLY */}
        <div className={styles.topoHeroCanvas} aria-label={`${currentRoute.title}完整链路图`}>
          {currentRoute.nodes.map((node, idx) => (
            <div key={node.key} className={styles.topoHeroStep}>
              {idx > 0 && (
                <div
                  className={
                    isCurrentActive
                      ? `${styles.topoHeroConn} ${styles.topoHeroConnActive}`
                      : styles.topoHeroConn
                  }
                >
                  <span className={styles.topoHeroEdgePill}>{node.edgeFromPrev}</span>
                  <span className={styles.topoEdgeLine}>
                    {isCurrentActive && <span className={styles.topoEdgePulse} />}
                    <span className={styles.topoEdgeArrow} />
                  </span>
                </div>
              )}
              <div
                className={[
                  styles.topoHeroNode,
                  node.role === 'target' ? styles.topoHeroNodeTarget : '',
                  isCurrentActive ? styles.topoHeroNodeActive : '',
                ]
                  .filter(Boolean)
                  .join(' ')}
              >
                <span className={styles.topoHeroNodeIcon}>{node.icon}</span>
                <span className={styles.topoHeroNodeText}>
                  <span className={styles.topoHeroNodeLabel}>{node.label}</span>
                  <span className={styles.topoHeroNodeSub}>{node.sub}</span>
                </span>
              </div>
            </div>
          ))}
        </div>

        {/* Concise 2-column facts: Best For + Prerequisite */}
        <div className={styles.topoFactsGrid}>
          <div className={styles.topoFactItem}>
            <span className={styles.topoFactLabel}>适用场景</span>
            <span className={styles.topoFactText}>{currentRoute.bestFor}</span>
          </div>
          <div className={styles.topoFactItem}>
            <span className={styles.topoFactLabel}>运行前提</span>
            <span className={styles.topoFactText}>{currentRoute.prerequisite}</span>
          </div>
        </div>

        {/* Dedicated settings exclusively belonging to this route */}
        {currentRoute.settingsActions.length > 0 && (
          <div className={styles.topoSettingsCard}>
            <div className={styles.topoSettingsCardHead}>
              <span className={styles.topoSettingsCardTitle}>本方案对应设置</span>
              <span className="mb-text-xs mb-tertiary">
                {currentRoute.shortLabel} 专属配置与诊断工具
              </span>
            </div>
            <Space size={8} wrap>
              {currentRoute.settingsActions.map((act) =>
                act.popoverContent ? (
                  <Popover
                    key={act.key}
                    trigger="click"
                    placement="bottomLeft"
                    title={act.popoverTitle}
                    content={act.popoverContent}
                  >
                    <Button size="small" icon={act.icon}>
                      {act.label}
                    </Button>
                  </Popover>
                ) : (
                  <Button
                    key={act.key}
                    size="small"
                    danger={act.danger}
                    icon={act.icon}
                    loading={act.loading}
                    onClick={act.onClick}
                  >
                    {act.label}
                  </Button>
                )
              )}
            </Space>
          </div>
        )}
      </div>
    </div>
  );
}
