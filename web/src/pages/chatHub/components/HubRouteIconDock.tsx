import { useState, type ReactNode } from 'react';
import { Tooltip } from 'antd';
import {
  ApiOutlined,
  BranchesOutlined,
  ChromeOutlined,
  CloudServerOutlined,
  DesktopOutlined,
  LaptopOutlined,
  RobotOutlined,
  ScheduleOutlined,
  SyncOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import type { HubRouteId } from './HubTopologyGraph';
import styles from '../chatHub.module.css';

interface MiniStepDef {
  label: string;
  icon: ReactNode;
  edge?: string;
  target?: boolean;
}

export interface RouteDockItemMeta {
  id: HubRouteId;
  shortLabel: string;
  title: string;
  summary: string;
  statusLabel: string;
  tone: 'active' | 'ready' | 'warn' | 'muted';
  icon: ReactNode;
  miniSteps: MiniStepDef[];
}

export interface HubRouteIconDockProps {
  variant: 'toolbar' | 'welcome';
  activeRoute: HubRouteId;
  aiChatEnabled: boolean;
  geminiWebEnabled: boolean;
  botFactoryEnabled: boolean;
  magpieEnabled: boolean;
  magpieOk: boolean;
  magpieModelCount: number;
  bridgeReachable: boolean;
  bridgeIsExtMode: boolean;
  extTabCount: number;
  sidecarAccountCount: number;
  botCount: number;
  needsYouCount: number;
  onOpenTopology: (focusRoute: HubRouteId) => void;
}

export function HubRouteIconDock({
  variant,
  activeRoute,
  aiChatEnabled,
  geminiWebEnabled,
  botFactoryEnabled,
  magpieEnabled,
  magpieOk,
  magpieModelCount,
  bridgeReachable,
  bridgeIsExtMode,
  extTabCount,
  sidecarAccountCount,
  botCount,
  needsYouCount,
  onOpenTopology,
}: HubRouteIconDockProps) {
  const [openTipId, setOpenTipId] = useState<HubRouteId | null>(null);

  const items: RouteDockItemMeta[] = [
    {
      id: 'magpie',
      shortLabel: 'API 直连',
      title: '方案 1 · API 直连（Magpie）',
      summary: '走标准 API 模型直接读写代码、跑命令与多模型对比，敏感操作先弹窗审批。',
      statusLabel: !aiChatEnabled
        ? '插件已停用'
        : !magpieEnabled
          ? '未开启'
          : !magpieOk
            ? '离线'
            : `${magpieModelCount} 模型在线`,
      tone: !aiChatEnabled
        ? 'muted'
        : !magpieEnabled || !magpieOk
          ? 'warn'
          : activeRoute === 'magpie'
            ? 'active'
            : 'ready',
      icon: <ApiOutlined />,
      miniSteps: [
        { label: 'MCP Box', icon: <DesktopOutlined /> },
        { label: 'Magpie', icon: <ApiOutlined />, edge: '控制' },
        { label: '大模型', icon: <ThunderboltOutlined />, edge: 'API' },
        { label: '本机', icon: <LaptopOutlined />, edge: 'MCP', target: true },
      ],
    },
    {
      id: 'gemini-ext',
      shortLabel: 'Chrome 同步',
      title: '方案 2 · Chrome 同步控制（Gemini 网页版）',
      summary: '免 API 费同步控浏览器 Gemini 网页，支持贴图；网页 @MCP 自动回传本机执行。',
      statusLabel: !geminiWebEnabled
        ? '插件已停用'
        : !bridgeIsExtMode
          ? '点击可热切'
          : bridgeReachable
            ? `${extTabCount} 个标签页在线`
            : '待连接浏览器',
      tone: !geminiWebEnabled
        ? 'muted'
        : !bridgeIsExtMode
          ? 'muted'
          : !bridgeReachable
            ? 'warn'
            : activeRoute === 'gemini-ext'
              ? 'active'
              : 'ready',
      icon: <ChromeOutlined />,
      miniSteps: [
        { label: 'MCP Box', icon: <DesktopOutlined /> },
        { label: 'Gemini 网页', icon: <ChromeOutlined />, edge: '同步控制' },
        { label: 'MCP Box', icon: <SyncOutlined />, edge: '回传' },
        { label: '本机', icon: <LaptopOutlined />, edge: '执行', target: true },
      ],
    },
    {
      id: 'gemini-sidecar',
      shortLabel: 'Go 边车',
      title: '方案 3 · Go 边车协议直连（模拟 Gemini Web）',
      summary: '免 API 且无需开 Chrome 窗口，本地 Go 边车模拟网页请求，支持多账号轮换。',
      statusLabel: !geminiWebEnabled
        ? '插件已停用'
        : bridgeIsExtMode
          ? '点击可热切'
          : bridgeReachable
            ? `${sidecarAccountCount} 账号运行中`
            : '边车未启动',
      tone: !geminiWebEnabled
        ? 'muted'
        : bridgeIsExtMode
          ? 'muted'
          : !bridgeReachable
            ? 'warn'
            : activeRoute === 'gemini-sidecar'
              ? 'active'
              : 'ready',
      icon: <CloudServerOutlined />,
      miniSteps: [
        { label: 'MCP Box', icon: <DesktopOutlined /> },
        { label: 'Go 边车', icon: <CloudServerOutlined />, edge: '模拟请求' },
        { label: 'MCP Box', icon: <SyncOutlined />, edge: '回传' },
        { label: '本机', icon: <LaptopOutlined />, edge: '执行', target: true },
      ],
    },
    {
      id: 'bot',
      shortLabel: 'Bot 自动',
      title: '方案 4 · Bot 协作室（后台自动执行）',
      summary: '给后台机器人派单或定时巡检，自动复用上方通道干活，需你拍板时红点提醒。',
      statusLabel: !botFactoryEnabled
        ? '插件已停用'
        : needsYouCount > 0
          ? `${needsYouCount} 项待拍板`
          : `${botCount} 个机器人`,
      tone: !botFactoryEnabled
        ? 'muted'
        : needsYouCount > 0
          ? 'warn'
          : activeRoute === 'bot'
            ? 'active'
            : 'ready',
      icon: <RobotOutlined />,
      miniSteps: [
        { label: '派单/定时', icon: <ScheduleOutlined /> },
        { label: 'Bot 引擎', icon: <RobotOutlined />, edge: '调度' },
        { label: '上方通道', icon: <BranchesOutlined />, edge: '复用' },
        { label: '本机/看板', icon: <LaptopOutlined />, edge: '执行', target: true },
      ],
    },
  ];

  const handleOpen = (id: HubRouteId) => {
    setOpenTipId(null);
    onOpenTopology(id);
  };

  const renderMiniTooltip = (item: RouteDockItemMeta) => {
    const isActive = activeRoute === item.id;
    return (
      <div className={styles.miniTip}>
        <div className={styles.miniTipHeader}>
          <span className={styles.miniTipTitleWrap}>
            <span className={styles.miniTipTitleIcon}>{item.icon}</span>
            <span className={styles.miniTipTitle}>{item.title}</span>
          </span>
          <span
            className={
              isActive
                ? `${styles.miniTipBadge} ${styles.miniTipBadgeActive}`
                : styles.miniTipBadge
            }
          >
            {isActive ? `当前 · ${item.statusLabel}` : item.statusLabel}
          </span>
        </div>

        <div className={styles.miniTipFlow}>
          {item.miniSteps.map((st, idx) => (
            <div key={`${item.id}_${idx}`} className={styles.miniTipStep}>
              {idx > 0 && (
                <div className={styles.miniTipConn}>
                  <span className={styles.miniTipEdge}>{st.edge}</span>
                  <span className={styles.miniTipLine}>
                    <span className={styles.miniTipArrowHead} />
                  </span>
                </div>
              )}
              <span
                className={
                  st.target
                    ? `${styles.miniTipNode} ${styles.miniTipNodeTarget}`
                    : styles.miniTipNode
                }
              >
                <span className={styles.miniTipNodeIcon}>{st.icon}</span>
                <span>{st.label}</span>
              </span>
            </div>
          ))}
        </div>

        <div className={styles.miniTipDesc}>{item.summary}</div>
        <div className={styles.miniTipFooter}>点击打开大图、切换此方案或管理对应设置 →</div>
      </div>
    );
  };

  const dotToneClass = (tone: RouteDockItemMeta['tone']) => {
    if (tone === 'active') return styles.dockDotActive;
    if (tone === 'ready') return styles.dockDotReady;
    if (tone === 'warn') return styles.dockDotWarn;
    return styles.dockDotMuted;
  };

  if (variant === 'toolbar') {
    return (
      <div className={styles.toolbarDock} role="group" aria-label="方案链路快捷图标">
        {items.map((item) => {
          const isActive = activeRoute === item.id;
          return (
            <Tooltip
              key={item.id}
              placement="bottomLeft"
              mouseEnterDelay={0.12}
              mouseLeaveDelay={0.08}
              open={openTipId === item.id}
              onOpenChange={(vis) => setOpenTipId(vis ? item.id : null)}
              overlayClassName={styles.miniTipOverlay}
              title={renderMiniTooltip(item)}
            >
              <button
                type="button"
                className={
                  isActive
                    ? `${styles.toolbarDockBtn} ${styles.toolbarDockBtnActive}`
                    : styles.toolbarDockBtn
                }
                aria-label={`${item.title}（${item.statusLabel}），点击查看大图与设置`}
                aria-pressed={isActive}
                onClick={() => handleOpen(item.id)}
              >
                <span className={styles.toolbarDockIcon}>{item.icon}</span>
                <span className={`${styles.dockDot} ${dotToneClass(item.tone)}`} />
              </button>
            </Tooltip>
          );
        })}
      </div>
    );
  }

  return (
    <div className={styles.welcomeDock} role="group" aria-label="选择运行方案">
      {items.map((item) => {
        const isActive = activeRoute === item.id;
        return (
          <Tooltip
            key={item.id}
            placement="top"
            mouseEnterDelay={0.12}
            mouseLeaveDelay={0.08}
            open={openTipId === item.id}
            onOpenChange={(vis) => setOpenTipId(vis ? item.id : null)}
            overlayClassName={styles.miniTipOverlay}
            title={renderMiniTooltip(item)}
          >
            <button
              type="button"
              className={
                isActive
                  ? `${styles.welcomeDockTile} ${styles.welcomeDockTileActive}`
                  : styles.welcomeDockTile
              }
              aria-pressed={isActive}
              onClick={() => handleOpen(item.id)}
            >
              <span className={styles.welcomeDockIconWrap}>
                {item.icon}
                <span className={`${styles.dockDot} ${dotToneClass(item.tone)}`} />
              </span>
              <span className={styles.welcomeDockText}>
                <span className={styles.welcomeDockLabel}>{item.shortLabel}</span>
                <span className={styles.welcomeDockSub}>
                  {isActive ? '当前使用' : item.statusLabel}
                </span>
              </span>
            </button>
          </Tooltip>
        );
      })}
    </div>
  );
}
