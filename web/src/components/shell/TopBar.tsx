import React, { useState } from 'react';
import { Button, Popconfirm, Popover, Segmented, message } from 'antd';
import {
  DisconnectOutlined,
  KeyOutlined,
  LogoutOutlined,
  PauseCircleOutlined,
  PlayCircleOutlined,
  SettingOutlined,
  UserOutlined,
} from '@ant-design/icons';
import { LoadedPlugin, ServerStatus, apiFetch } from '../../api';
import { useThemeMode } from '../../theme/ThemeContext';
import type { ThemeMode } from '../../theme/tokens';
import { NavParams, PageKey } from '../../utils/navigation';
import { isBridgeConsoleRouteId, isChatHubRouteId } from '../../utils/chatHubPluginsMeta';
import { PageHelp } from '../ui';
import styles from './shell.module.css';

interface CrumbItem {
  label: string;
  onClick?: () => void;
}

const FOLDER_TAB_LABEL: Record<string, string> = {
  overview: '概览',
  kanban: '看板',
  tasks: '任务',
  timeline: '时间线',
  skills: 'Skills',
  settings: '设置',
};

const SETTINGS_TAB_LABEL: Record<string, string> = {
  general: '通用',
  mcp_identity: '名称与图标',
  network: '服务地址',
  security: '账号与安全',
  account: '账号与密码',
  mobile_security: '移动端',
  data: '数据',
  purge: '清理记录',
  about: '关于',
  plugin_panels: '插件面板',
};

const BRIDGE_CONSOLE_TAB_LABEL: Record<string, string> = {
  'to-api': 'To-API 对外网关',
  chrome: 'Chrome 同步控制',
  sidecar: 'Go 边车引擎',
  guide: '接入指南与体检',
};

const POLICY_TAB_LABEL: Record<string, string> = {
  schemes: '三档方案',
  guards: '安全与审批',
  skills: '全局 Skills',
  pins: '场景裁剪',
};

function buildBreadcrumbs(
  page: PageKey,
  params: NavParams,
  plugins: LoadedPlugin[],
  onNavigate: (target: string, params?: NavParams) => void
): CrumbItem[] {
  if (page === 'home') return [{ label: '首页' }];
  if (page === 'tasks') return [{ label: '任务' }];
  if (page === 'connections') return [{ label: 'AI 授权' }];
  if (page === 'policies') {
    const sub = POLICY_TAB_LABEL[params.tab || 'schemes'] || '三档方案';
    return [{ label: '权限方案', onClick: () => onNavigate('policies') }, { label: sub }];
  }
  if (page === 'activity') return [{ label: '活动记录' }];
  if (page === 'plugins') {
    if (params.tab === 'mcp') {
      return [{ label: '插件中心', onClick: () => onNavigate('plugins') }, { label: '外部 MCP' }];
    }
    if (params.tab === 'discover') {
      return [{ label: '插件中心', onClick: () => onNavigate('plugins') }, { label: '发现市场' }];
    }
    return [{ label: '插件中心' }];
  }
  if (page === '__ui') return [{ label: '组件库展示' }];

  if (page === 'folders') {
    if (!params.folder) return [{ label: '项目' }];
    const items: CrumbItem[] = [{ label: '项目', onClick: () => onNavigate('folders') }];
    const tabLabel = params.tab ? FOLDER_TAB_LABEL[params.tab] : undefined;
    items.push({
      label: params.folder,
      onClick: tabLabel ? () => onNavigate('folders', { folder: params.folder }) : undefined,
    });
    if (tabLabel) {
      items.push({ label: tabLabel });
    }
    return items;
  }

  if (page === 'plugin') {
    if (isBridgeConsoleRouteId(params.id)) {
      const tabLabel = BRIDGE_CONSOLE_TAB_LABEL[params.tab || 'to-api'] || 'To-API 对外网关';
      return [
        { label: '插件中心', onClick: () => onNavigate('plugins') },
        { label: 'Web 桥接 · To-API' },
        { label: tabLabel },
      ];
    }
    if (isChatHubRouteId(params.id)) {
      const crumbs: CrumbItem[] = [
        { label: '插件中心', onClick: () => onNavigate('plugins') },
        { label: '对话工作台' },
      ];
      if (params.section === 'bot' || params.id === 'bot-factory') {
        crumbs.push({ label: '自动任务' });
      } else if (params.section === 'direct' || params.id === 'ai-chat' || params.id === 'gemini-web') {
        crumbs.push({ label: '对话' });
      }
      return crumbs;
    }
    const active = plugins.find((p) => p.id === params.id || p.spec === params.id);
    const title = active ? active.page?.titles?.zh || active.page?.title || active.name : '插件';
    return [{ label: '插件中心', onClick: () => onNavigate('plugins') }, { label: title }];
  }

  if (page === 'settings') {
    const sub = SETTINGS_TAB_LABEL[params.tab || 'mcp_identity'] || '通用';
    return [{ label: '设置', onClick: () => onNavigate('settings') }, { label: sub }];
  }

  return [{ label: '首页' }];
}

export interface TopBarProps {
  page: PageKey;
  params: NavParams;
  plugins: LoadedPlugin[];
  status: ServerStatus | null;
  username: string;
  isMobile: boolean;
  pauseSubmitting: boolean;
  onNavigate: (target: string, params?: NavParams) => void;
  onPauseClick: () => void;
  onResumeClick: () => void;
  onLogout: () => void;
  onOpenMobileStatus: () => void;
}

export function TopBar({
  page,
  params,
  plugins,
  status,
  username,
  isMobile,
  pauseSubmitting,
  onNavigate,
  onPauseClick,
  onResumeClick,
  onLogout,
  onOpenMobileStatus,
}: TopBarProps) {
  const { mode: themeMode, setMode: setThemeMode } = useThemeMode();
  const [accountOpen, setAccountOpen] = useState(false);
  const [revokingAll, setRevokingAll] = useState(false);

  const handleRevokeAll = async () => {
    setRevokingAll(true);
    try {
      const res = await apiFetch<{
        ok: boolean;
        report: {
          cancelled_inflight: number;
          killed_processes: number;
          cleared_mcp_sessions: number;
          disconnected_nodes: number;
        };
      }>('/api/admin/kill-switch/revoke-all', {
        method: 'POST',
        body: JSON.stringify({ revoke_oauth_tokens: false }),
      });
      const r = res.report;
      message.success(
        `已吊销全部活跃会话（取消请求 ${r.cancelled_inflight}、结束进程 ${r.killed_processes}、清理会话 ${r.cleared_mcp_sessions}、断开节点 ${r.disconnected_nodes}）`
      );
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '吊销失败');
    } finally {
      setRevokingAll(false);
    }
  };

  const crumbs = buildBreadcrumbs(page, params, plugins, onNavigate);
  const lastCrumb = crumbs[crumbs.length - 1];
  const paused = !!status?.kill_switch;

  return (
    <header className={isMobile ? `${styles.topBar} ${styles.topBarMobile}` : styles.topBar}>
      <div className={styles.topBarLeft}>
        {isMobile ? (
          <span className={styles.crumbCurrent}>{lastCrumb.label}</span>
        ) : (
          <nav className={styles.breadcrumb} aria-label="页面位置">
            {crumbs.map((c, idx) => {
              const isLast = idx === crumbs.length - 1;
              return (
                <React.Fragment key={`${c.label}-${idx}`}>
                  {idx > 0 && <span className={styles.crumbSep}>/</span>}
                  {isLast || !c.onClick ? (
                    <span className={styles.crumbCurrent}>{c.label}</span>
                  ) : (
                    <button type="button" className={styles.crumbLink} onClick={c.onClick}>
                      {c.label}
                    </button>
                  )}
                </React.Fragment>
              );
            })}
          </nav>
        )}
        <PageHelp page={page} />
      </div>

      <div className={styles.topBarRight}>
        {isMobile ? (
          <button
            type="button"
            className={styles.mobileStatusBtn}
            onClick={onOpenMobileStatus}
            aria-label="查看服务状态"
          >
            <span
              className={`${styles.statusDot} ${
                paused ? styles.statusDotDanger : status ? styles.statusDotOk : styles.statusDotIdle
              }`}
            />
            <span>{paused ? '已暂停' : '运行中'}</span>
          </button>
        ) : (
          <>
            <Button
              type="default"
              icon={
                paused ? (
                  <PlayCircleOutlined className={styles.resumeIcon} />
                ) : (
                  <PauseCircleOutlined className={styles.pauseIcon} />
                )
              }
              loading={pauseSubmitting}
              onClick={paused ? onResumeClick : onPauseClick}
            >
              {paused ? '恢复所有 AI' : '暂停所有 AI'}
            </Button>

            <Popconfirm
              title="确认吊销全部活跃会话？"
              description="将取消所有进行中的工具请求、终止后台进程与持久终端、清空活跃 MCP 会话并断开在线多机节点。"
              okText="确认吊销"
              cancelText="取消"
              onConfirm={() => void handleRevokeAll()}
            >
              <Button
                type="default"
                danger
                icon={<DisconnectOutlined />}
                loading={revokingAll}
              >
                吊销会话
              </Button>
            </Popconfirm>

            <Popover
              trigger="click"
              placement="bottomRight"
              open={accountOpen}
              onOpenChange={setAccountOpen}
              content={
                <div className={styles.accountMenu}>
                  <div className={styles.accountHeader}>
                    <span className={styles.accountLabel}>当前管理员</span>
                    <span className={styles.accountName}>{username}</span>
                  </div>

                  <div className={styles.themeBlock}>
                    <span className={styles.accountLabel}>外观主题</span>
                    <Segmented
                      block
                      size="small"
                      value={themeMode}
                      onChange={(val) => setThemeMode(val as ThemeMode)}
                      options={[
                        { label: '亮色', value: 'light' },
                        { label: '暗色', value: 'dark' },
                        { label: '跟随系统', value: 'system' },
                      ]}
                    />
                  </div>

                  <button
                    type="button"
                    className={styles.accountAction}
                    onClick={() => {
                      setAccountOpen(false);
                      window.dispatchEvent(new Event('mcp-open-shortcuts'));
                    }}
                  >
                    <KeyOutlined />
                    <span>键盘快捷键</span>
                  </button>

                  <button
                    type="button"
                    className={styles.accountAction}
                    onClick={() => {
                      setAccountOpen(false);
                      onNavigate('settings');
                    }}
                  >
                    <SettingOutlined />
                    <span>系统设置</span>
                  </button>

                  <button
                    type="button"
                    className={`${styles.accountAction} ${styles.accountActionDanger}`}
                    onClick={() => {
                      setAccountOpen(false);
                      onLogout();
                    }}
                  >
                    <LogoutOutlined />
                    <span>退出登录</span>
                  </button>
                </div>
              }
            >
              <button
                type="button"
                className={styles.avatarBtn}
                aria-label={`账号菜单：${username}`}
              >
                <UserOutlined />
              </button>
            </Popover>
          </>
        )}
      </div>
    </header>
  );
}
