import React, { useCallback, useEffect, useRef, useState } from 'react';
import { Form, message } from 'antd';
import {
  ApiOutlined,
  AppstoreOutlined,
  DeleteOutlined,
  InfoCircleOutlined,
  MobileOutlined,
  SafetyCertificateOutlined,
  UserOutlined,
} from '@ant-design/icons';
import { SystemSettings, WorkspaceItem, apiFetch } from '../api';
import { EmptyState, ListSkeleton, PageHeader, StickySaveBar } from '../components/ui';
import { processUploadedIconFile } from '../utils/mcpIcons';
import { useNavigation } from '../utils/navigation';
import { useMobileAdvancedNav, useResponsive } from '../utils/responsive';
import { GeneralSettingsSections } from './settings/GeneralSettingsSections';
import {
  AboutSettingsSection,
  DataSettingsSection,
  DoctorReport,
  SecuritySettingsSections,
} from './settings/SecurityAndDataSections';
import styles from './settings/settings.module.css';

type SettingsGroupKey = 'general' | 'security' | 'data' | 'about';
type SettingsItemKey =
  | 'mcp_identity'
  | 'network'
  | 'account'
  | 'totp'
  | 'mobile_security'
  | 'purge'
  | 'about';

interface NavGroupDef {
  group: SettingsGroupKey;
  title: string;
  items: { key: SettingsItemKey; label: string; icon: React.ReactNode }[];
}

const NAV_GROUPS: NavGroupDef[] = [
  {
    group: 'general',
    title: '通用',
    items: [
      { key: 'mcp_identity', label: 'MCP 名称与图标', icon: <AppstoreOutlined /> },
      { key: 'network', label: '服务地址', icon: <ApiOutlined /> },
    ],
  },
  {
    group: 'security',
    title: '账号与安全',
    items: [
      { key: 'account', label: '账号与密码', icon: <UserOutlined /> },
      { key: 'totp', label: '两步验证', icon: <SafetyCertificateOutlined /> },
      { key: 'mobile_security', label: '移动端', icon: <MobileOutlined /> },
    ],
  },
  {
    group: 'data',
    title: '数据',
    items: [{ key: 'purge', label: '清理记录', icon: <DeleteOutlined /> }],
  },
  {
    group: 'about',
    title: '关于',
    items: [{ key: 'about', label: '版本与数据目录', icon: <InfoCircleOutlined /> }],
  },
];

function normalizeTab(raw?: string): SettingsItemKey {
  if (
    raw === 'mcp_identity' ||
    raw === 'network' ||
    raw === 'account' ||
    raw === 'totp' ||
    raw === 'mobile_security' ||
    raw === 'purge' ||
    raw === 'about'
  ) {
    return raw;
  }
  if (raw === 'general') return 'mcp_identity';
  if (raw === 'security') return 'account';
  if (raw === 'data') return 'purge';
  return 'mcp_identity';
}

function groupForItem(item: SettingsItemKey): SettingsGroupKey {
  for (const g of NAV_GROUPS) {
    if (g.items.some((i) => i.key === item)) return g.group;
  }
  return 'general';
}

export interface SettingsPageProps {
  onRequireRelogin: () => void;
  onRefreshStatus: () => void;
}

export function SettingsPage({ onRequireRelogin, onRefreshStatus }: SettingsPageProps) {
  const { params, navigate, status } = useNavigation();
  const { isMobile } = useResponsive();
  const [mobileShowAdv, setMobileShowAdv] = useMobileAdvancedNav();

  const activeItem = normalizeTab(params.tab);
  const activeGroup = groupForItem(activeItem);

  const [settings, setSettings] = useState<SystemSettings | null>(null);
  const [workspaces, setWorkspaces] = useState<WorkspaceItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [savingAll, setSavingAll] = useState(false);
  const [purging, setPurging] = useState(false);

  const [accountDirty, setAccountDirty] = useState(false);
  const [netDirty, setNetDirty] = useState(false);
  const [identityDirty, setIdentityDirty] = useState(false);
  const [mcpTitle, setMcpTitle] = useState('');
  const [mcpIconUrl, setMcpIconUrl] = useState('');
  const [uploadingIcon, setUploadingIcon] = useState(false);
  const iconFileInputRef = useRef<HTMLInputElement>(null);

  const [doctorLoading, setDoctorLoading] = useState(false);
  const [doctorReport, setDoctorReport] = useState<DoctorReport | null>(null);

  const [accountForm] = Form.useForm();
  const [netForm] = Form.useForm();
  const [purgeForm] = Form.useForm();

  const load = useCallback(async () => {
    setLoading(true);
    setLoadError(null);
    try {
      const [data, wsList] = await Promise.all([
        apiFetch<SystemSettings>('/api/admin/settings'),
        apiFetch<WorkspaceItem[]>('/api/admin/workspaces'),
      ]);
      setSettings(data);
      setWorkspaces(wsList);
      accountForm.setFieldsValue({
        new_username: data.username,
        session_ttl_hours: data.session_ttl_hours,
        current_password: '',
        new_password: '',
        confirm_password: '',
      });
      netForm.setFieldsValue({
        host: data.host,
        port: data.port,
        ip_whitelist: data.ip_whitelist || [],
      });
      setMcpTitle(data.mcp_title || '');
      setMcpIconUrl(data.mcp_icon_url || '');
      setAccountDirty(false);
      setNetDirty(false);
      setIdentityDirty(false);
    } catch (e: unknown) {
      setLoadError(e instanceof Error ? e.message : '加载系统设置失败');
    } finally {
      setLoading(false);
    }
  }, [accountForm, netForm]);

  useEffect(() => {
    void load();
  }, [load]);

  const handleSelectNav = (itemKey: SettingsItemKey) => {
    navigate('settings', { tab: itemKey });
    window.requestAnimationFrame(() => {
      const el = document.getElementById(`settings-sec-${itemKey}`);
      el?.scrollIntoView({ behavior: 'smooth', block: 'start' });
    });
  };

  const runDoctor = async () => {
    setDoctorLoading(true);
    try {
      const res = await apiFetch<DoctorReport>('/api/admin/doctor');
      setDoctorReport(res);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '体检失败');
    } finally {
      setDoctorLoading(false);
    }
  };

  const handleSaveAccount = async () => {
    const vals = await accountForm.validateFields();
    if (vals.new_password && vals.new_password !== vals.confirm_password) {
      message.error('两次输入的新密码不一致');
      return false;
    }
    const res = await apiFetch<{ saved: boolean; username: string; relogin_required: boolean }>(
      '/api/admin/account',
      {
        method: 'PUT',
        body: JSON.stringify({
          current_password: vals.current_password,
          new_username: vals.new_username,
          new_password: vals.new_password || undefined,
          session_ttl_hours: vals.session_ttl_hours,
        }),
      }
    );
    if (res.relogin_required) {
      message.success('管理员密码已更新，请使用新密码重新登录');
      onRequireRelogin();
      return true;
    }
    message.success('管理员账号设置已保存');
    accountForm.setFieldValue('current_password', '');
    setAccountDirty(false);
    return false;
  };

  const handleSaveNetwork = async () => {
    const vals = await netForm.validateFields();
    const res = await apiFetch<{
      saved: boolean;
      bind: string;
      port_available: boolean;
      restart_required: boolean;
    }>('/api/admin/network', {
      method: 'PUT',
      body: JSON.stringify({
        host: vals.host,
        port: vals.port,
        ip_whitelist: Array.isArray(vals.ip_whitelist) ? vals.ip_whitelist : [],
      }),
    });
    if (!res.port_available) {
      message.warning(`已保存监听地址 ${res.bind}，但该端口当前已被占用，重启前请确认释放。`);
    } else if (res.restart_required) {
      message.success(`已保存新监听地址 ${res.bind}（重启生效）与全局 IP 白名单（立即生效）。`);
    } else {
      message.success(`网络与全局 IP 白名单配置已保存（监听 ${res.bind}）`);
    }
    setNetDirty(false);
  };

  const handleSaveIdentity = async () => {
    const trimmedTitle = mcpTitle.trim();
    const trimmedIcon = mcpIconUrl.trim();
    if (trimmedTitle.length > 64) {
      message.error('MCP 默认名称长度不能超过 64 个字符');
      return;
    }
    await apiFetch('/api/admin/mcp-identity', {
      method: 'PUT',
      body: JSON.stringify({
        mcp_title: trimmedTitle || null,
        mcp_icon_url: trimmedIcon || null,
      }),
    });
    message.success('MCP 默认名称与图标已保存（已连接的 Gemini 需重新连接或重新授权才会刷新图标缓存）');
    setIdentityDirty(false);
    let link = document.querySelector("link[rel~='icon']") as HTMLLinkElement | null;
    if (!link) {
      link = document.createElement('link');
      link.rel = 'icon';
      document.head.appendChild(link);
    }
    link.href = `/favicon.ico?v=${Date.now()}`;
  };

  const handleIconFileSelected = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file) return;
    setUploadingIcon(true);
    try {
      const dataUri = await processUploadedIconFile(file);
      setMcpIconUrl(dataUri);
      setIdentityDirty(true);
      message.success(`已载入自定义图标「${file.name}」，点击底部「保存」生效`);
    } catch (err: unknown) {
      message.error(err instanceof Error ? err.message : '图标处理失败');
    } finally {
      setUploadingIcon(false);
    }
  };

  const handleSaveChanges = async () => {
    setSavingAll(true);
    try {
      let relogin = false;
      if (identityDirty) await handleSaveIdentity();
      if (accountDirty) relogin = await handleSaveAccount();
      if (!relogin && netDirty) await handleSaveNetwork();
      if (!relogin) {
        await load();
        onRefreshStatus();
      }
    } catch (e: unknown) {
      if (e instanceof Error && e.message) message.error(e.message);
    } finally {
      setSavingAll(false);
    }
  };

  const handlePurgeLogs = async (vals: {
    password: string;
    scope: 'all' | 'older_than_days';
    days?: number;
    workspace?: string;
    include_snapshots?: boolean;
    only_rolled_back_snapshots?: boolean;
  }) => {
    setPurging(true);
    try {
      const res = await apiFetch<{ deleted_audits: number; deleted_snapshots: number }>(
        '/api/admin/audits/purge',
        {
          method: 'POST',
          body: JSON.stringify({
            password: vals.password,
            scope: vals.scope,
            days: vals.days,
            workspace: vals.workspace || undefined,
            include_snapshots: !!vals.include_snapshots,
            only_rolled_back_snapshots: !!vals.only_rolled_back_snapshots,
          }),
        }
      );
      message.success(
        `清理完成：已删除 ${res.deleted_audits} 条活动记录` +
          (vals.include_snapshots ? `、${res.deleted_snapshots} 条文件撤销记录` : '')
      );
      purgeForm.setFieldValue('password', '');
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '清理失败');
    } finally {
      setPurging(false);
    }
  };

  const dirtyLabels = [
    identityDirty && 'MCP 名称与图标',
    netDirty && '服务地址',
    accountDirty && '账号与密码',
  ].filter(Boolean) as string[];

  return (
    <div className="mb-stack-20">
      <PageHeader
        title="系统设置"
        description="管理通用服务标识与地址、管理员账号与两步验证、数据清理及关于信息。"
      />

      {loadError ? (
        <div className="mb-surface">
          <EmptyState
            error
            title="加载系统设置失败"
            description={loadError}
            onRetry={() => void load()}
          />
        </div>
      ) : loading && !settings ? (
        <ListSkeleton rows={5} />
      ) : (
        <div className={styles.settingsLayout}>
          {isMobile ? (
            <div className={styles.mobileNavStrip} role="tablist" aria-label="系统设置分组">
              {NAV_GROUPS.flatMap((g) => g.items).map((item) => {
                const active = item.key === activeItem;
                return (
                  <button
                    key={item.key}
                    type="button"
                    role="tab"
                    aria-selected={active}
                    className={
                      active
                        ? `${styles.mobileChip} ${styles.mobileChipActive}`
                        : styles.mobileChip
                    }
                    onClick={() => handleSelectNav(item.key)}
                  >
                    {item.label}
                  </button>
                );
              })}
            </div>
          ) : (
            <aside className={styles.sideNav} aria-label="系统设置二级导航">
              {NAV_GROUPS.map((g) => (
                <div key={g.group} className={styles.navGroup}>
                  <div className={styles.navGroupTitle}>{g.title}</div>
                  {g.items.map((item) => {
                    const active = item.key === activeItem;
                    return (
                      <button
                        key={item.key}
                        type="button"
                        className={
                          active ? `${styles.navItem} ${styles.navItemActive}` : styles.navItem
                        }
                        onClick={() => handleSelectNav(item.key)}
                      >
                        {item.icon}
                        <span>{item.label}</span>
                      </button>
                    );
                  })}
                </div>
              ))}
            </aside>
          )}

          <div className={styles.contentCol}>
            {activeGroup === 'general' && (
              <GeneralSettingsSections
                settings={settings}
                mcpTitle={mcpTitle}
                mcpIconUrl={mcpIconUrl}
                uploadingIcon={uploadingIcon}
                iconFileInputRef={iconFileInputRef}
                onTitleChange={(v) => {
                  setMcpTitle(v);
                  setIdentityDirty(true);
                }}
                onIconUrlChange={(v) => {
                  setMcpIconUrl(v);
                  setIdentityDirty(true);
                }}
                onIconFileSelected={(e) => void handleIconFileSelected(e)}
                netForm={netForm}
                onNetDirty={() => setNetDirty(true)}
              />
            )}

            {activeGroup === 'security' && (
              <SecuritySettingsSections
                accountForm={accountForm}
                onAccountDirty={() => setAccountDirty(true)}
                mobileShowAdv={mobileShowAdv}
                onToggleMobileAdv={setMobileShowAdv}
              />
            )}

            {activeGroup === 'data' && (
              <DataSettingsSection
                purgeForm={purgeForm}
                workspaces={workspaces}
                purging={purging}
                onPurge={(vals) => void handlePurgeLogs(vals)}
              />
            )}

            {activeGroup === 'about' && (
              <AboutSettingsSection
                settings={settings}
                version={status?.version}
                doctorLoading={doctorLoading}
                doctorReport={doctorReport}
                onRunDoctor={() => void runDoctor()}
              />
            )}
          </div>
        </div>
      )}

      <StickySaveBar
        open={dirtyLabels.length > 0}
        count={dirtyLabels.length}
        summary={`有 ${dirtyLabels.length} 项未保存（${dirtyLabels.join('、')}）`}
        saving={savingAll}
        onSave={() => void handleSaveChanges()}
        onDiscard={() => void load()}
      />
    </div>
  );
}
