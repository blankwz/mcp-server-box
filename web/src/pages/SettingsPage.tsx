import React, { useEffect, useRef, useState } from 'react';
import {
  Button,
  Card,
  Checkbox,
  Descriptions,
  Form,
  Input,
  InputNumber,
  Radio,
  Select,
  Skeleton,
  Space,
  Switch,
  Tag,
  Tooltip,
  Typography,
  message,
} from 'antd';
import {
  ApiOutlined,
  AppstoreOutlined,
  CheckCircleFilled,
  CopyOutlined,
  DeleteOutlined,
  InfoCircleOutlined,
  LockOutlined,
  MobileOutlined,
  ReloadOutlined,
  SaveOutlined,
  UploadOutlined,
  UserOutlined,
} from '@ant-design/icons';
import { SystemSettings, WorkspaceItem, apiFetch } from '../api';
import { PageHeader } from '../components/ui';
import {
  DEFAULT_PREVIEW_ICON_URI,
  PRESET_MCP_ICONS,
  processUploadedIconFile,
} from '../utils/mcpIcons';
import { useNavigation } from '../utils/navigation';
import { useMobileAdvancedNav, useResponsive } from '../utils/responsive';
import { MagpieSandboxFrame } from './PluginFramePage';
import { TotpSecurityCard } from '../components/TotpSecurityCard';

interface Props {
  onRequireRelogin: () => void;
  onRefreshStatus: () => void;
}

export const SettingsPage: React.FC<Props> = ({ onRequireRelogin, onRefreshStatus }) => {
  const { params, navigate, plugins } = useNavigation();
  const settingsPluginPanels = plugins
    .filter((p) => p.enabled && !p.builtin && Array.isArray(p.panel_urls))
    .flatMap((p) =>
      (p.panel_urls || [])
        .filter((pn) => pn.slot === 'settings')
        .map((pn) => ({ plugin: p, panel: pn }))
    );
  const { isMobile } = useResponsive();
  const [mobileShowAdv, setMobileShowAdv] = useMobileAdvancedNav();
  const rawTab = params.tab || (isMobile ? 'mobile_security' : 'mcp_identity');
  const activeTab =
    rawTab === 'tunnel' || rawTab === 'magpie' || rawTab === 'quick_phrases'
      ? 'mcp_identity'
      : rawTab;
  const [settings, setSettings] = useState<SystemSettings | null>(null);
  const [workspaces, setWorkspaces] = useState<WorkspaceItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [savingAll, setSavingAll] = useState(false);
  const [purging, setPurging] = useState(false);

  const [accountDirty, setAccountDirty] = useState(false);
  const [netDirty, setNetDirty] = useState(false);
  const [identityDirty, setIdentityDirty] = useState(false);
  const [mcpTitle, setMcpTitle] = useState('');
  const [mcpIconUrl, setMcpIconUrl] = useState('');
  const [uploadingIcon, setUploadingIcon] = useState(false);
  const iconFileInputRef = useRef<HTMLInputElement | null>(null);
  const [doctorLoading, setDoctorLoading] = useState(false);
  const [doctorReport, setDoctorReport] = useState<{
    items: { level: 'pass' | 'warn' | 'fail'; name: string; detail: string; hint?: string }[];
    summary: { pass: number; warn: number; fail: number };
  } | null>(null);

  const runDoctor = async () => {
    setDoctorLoading(true);
    try {
      const res = await apiFetch<{
        items: { level: 'pass' | 'warn' | 'fail'; name: string; detail: string; hint?: string }[];
        summary: { pass: number; warn: number; fail: number };
      }>('/api/admin/doctor');
      setDoctorReport(res);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setDoctorLoading(false);
    }
  };

  const [accountForm] = Form.useForm();
  const [netForm] = Form.useForm();
  const [purgeForm] = Form.useForm();

  const load = async () => {
    setLoading(true);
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
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    load();
  }, []);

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
      active_bind: string;
      ip_whitelist: string[];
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
      message.warning(`已保存监听地址 ${res.bind} 与 IP 白名单，但该端口当前已被占用，重启前请确认释放。`);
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
    await apiFetch<{
      saved: boolean;
      mcp_title: string | null;
      mcp_icon_url: string | null;
    }>('/api/admin/mcp-identity', {
      method: 'PUT',
      body: JSON.stringify({
        mcp_title: trimmedTitle || null,
        mcp_icon_url: trimmedIcon || null,
      }),
    });
    message.success('MCP 默认名称与图标已保存（新连接与 /favicon.ico 立即生效）');
    setIdentityDirty(false);
    // Refresh browser tab favicon immediately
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
      message.success(`已载入自定义图标「${file.name}」，点击「保存更改」生效`);
    } catch (err: any) {
      message.error(err?.message || '图标处理失败');
    } finally {
      setUploadingIcon(false);
    }
  };

  const handleSaveChanges = async () => {
    setSavingAll(true);
    try {
      let relogin = false;
      if (identityDirty) {
        await handleSaveIdentity();
      }
      if (accountDirty) {
        relogin = await handleSaveAccount();
      }
      if (!relogin && netDirty) {
        await handleSaveNetwork();
      }
      if (!relogin) {
        await load();
        onRefreshStatus();
      }
    } catch (e: any) {
      if (e?.message) message.error(e.message);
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
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setPurging(false);
    }
  };

  const hasUnsaved = identityDirty || accountDirty || netDirty;
  const activePreset = PRESET_MCP_ICONS.find((item) => item.dataUri === mcpIconUrl);
  const previewIconSrc = mcpIconUrl.trim() || DEFAULT_PREVIEW_ICON_URI;
  const isExternalIconUrl =
    mcpIconUrl.trim().startsWith('http://') || mcpIconUrl.trim().startsWith('https://');

  return (
    <div>
      <PageHeader
        title="系统设置"
        description="管理 MCP 默认名称与图标、本机控制台账号、服务监听地址与关于信息。"
      />

      {loading && !settings ? (
        <Card>
          <Skeleton active paragraph={{ rows: 6 }} />
        </Card>
      ) : (
        (() => {
          const tabItems = [
              {
                key: 'mobile_security',
                label: (
                  <Space size={6}>
                    <MobileOutlined />
                    <span>移动端</span>
                  </Space>
                ),
                children: (
                  <Space direction="vertical" size={16} style={{ width: '100%', maxWidth: 560 }}>
                    <div
                      className="surface-subtle"
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        gap: 14,
                        padding: '14px 16px',
                      }}
                    >
                      <div style={{ minWidth: 0, flex: 1 }}>
                        <div className="text-14 fw-600 text-primary">
                          移动端显示高级管理菜单（连接、权限、记录）
                        </div>
                        <div className="text-12 text-secondary" style={{ marginTop: 4 }}>
                          默认关闭，手机端仅保留「首页、任务、项目、设置」，避免外出或手机操作时误触 Token 凭据、权限方案与审计日志。开启后立即在底栏和侧滑菜单显示。
                        </div>
                      </div>
                      <Switch
                        checked={mobileShowAdv}
                        onChange={(checked) => {
                          setMobileShowAdv(checked);
                          message.success(
                            checked
                              ? '已在移动端显示「连接、权限、记录」菜单'
                              : '已在移动端隐藏「连接、权限、记录」菜单'
                          );
                        }}
                      />
                    </div>
                  </Space>
                ),
              },
              {
                key: 'mcp_identity',
                label: (
                  <Space size={6}>
                    <AppstoreOutlined />
                    <span>MCP 名称与图标</span>
                  </Space>
                ),
                children: (
                  <Space direction="vertical" size={18} style={{ width: '100%', maxWidth: 620 }}>
                    <div
                      className="surface-subtle"
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        gap: 14,
                        padding: '14px 16px',
                      }}
                    >
                      <img
                        src={previewIconSrc}
                        alt="MCP Icon Preview"
                        style={{
                          width: 48,
                          height: 48,
                          borderRadius: 12,
                          objectFit: 'contain',
                          background: '#fff',
                          border: '1px solid rgba(15, 23, 42, 0.08)',
                          flexShrink: 0,
                        }}
                      />
                      <div style={{ minWidth: 0, flex: 1 }}>
                        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                          <span style={{ fontSize: 15, fontWeight: 600 }}>
                            {mcpTitle.trim() || 'HomeMcpBox'}
                          </span>
                          <Tag color="blue" style={{ margin: 0 }}>
                            MCP 预览
                          </Tag>
                        </div>
                        <div className="text-12 text-secondary" style={{ marginTop: 2, wordBreak: 'break-word' }}>
                          协议标识 <code className="font-mono">mcp-server-box</code> · 动态图标端点{' '}
                          <code className="font-mono">/mcp-icon</code> 与{' '}
                          <code className="font-mono">/favicon.ico</code>（通过公网 HTTPS 自动下发给 Gemini 等云端 MCP 客户端）
                        </div>
                      </div>
                    </div>

                    <div>
                      <div style={{ fontWeight: 500, marginBottom: 6 }}>MCP 默认显示名称</div>
                      <Input
                        allowClear
                        maxLength={64}
                        showCount
                        value={mcpTitle}
                        placeholder="留空则使用默认名称（如 HomeMcpBox / 我的开发机）"
                        onChange={(e) => {
                          setMcpTitle(e.target.value);
                          setIdentityDirty(true);
                        }}
                      />
                      <div className="text-12 text-secondary" style={{ marginTop: 6 }}>
                        通过 MCP 协议 <code className="font-mono">ServerInfo.title</code> 下发给支持该字段的客户端（保存后对新连接立即生效）。
                      </div>
                    </div>

                    <div>
                      <div
                        style={{
                          display: 'flex',
                          alignItems: 'center',
                          justifyContent: 'space-between',
                          gap: 8,
                          flexWrap: 'wrap',
                          marginBottom: 10,
                        }}
                      >
                        <span style={{ fontWeight: 500 }}>内置预设图标（点击选用）</span>
                        <Space size={8}>
                          <input
                            ref={iconFileInputRef}
                            type="file"
                            accept="image/png,image/jpeg,image/webp,image/svg+xml,image/x-icon,.ico"
                            style={{ display: 'none' }}
                            onChange={handleIconFileSelected}
                          />
                          <Button
                            size="small"
                            icon={<UploadOutlined />}
                            loading={uploadingIcon}
                            onClick={() => iconFileInputRef.current?.click()}
                          >
                            上传自定义图标
                          </Button>
                          <Button
                            size="small"
                            icon={<ReloadOutlined />}
                            disabled={!mcpIconUrl}
                            onClick={() => {
                              setMcpIconUrl('');
                              setIdentityDirty(true);
                            }}
                          >
                            恢复默认
                          </Button>
                        </Space>
                      </div>

                      <div
                        style={{
                          display: 'grid',
                          gridTemplateColumns: isMobile
                            ? 'repeat(auto-fill, minmax(96px, 1fr))'
                            : 'repeat(auto-fill, minmax(140px, 1fr))',
                          gap: 10,
                        }}
                      >
                        {PRESET_MCP_ICONS.map((preset) => {
                          const selected = mcpIconUrl === preset.dataUri;
                          return (
                            <Tooltip key={preset.id} title={preset.desc}>
                              <div
                                role="button"
                                tabIndex={0}
                                onClick={() => {
                                  setMcpIconUrl(preset.dataUri);
                                  setIdentityDirty(true);
                                }}
                                onKeyDown={(e) => {
                                  if (e.key === 'Enter' || e.key === ' ') {
                                    e.preventDefault();
                                    setMcpIconUrl(preset.dataUri);
                                    setIdentityDirty(true);
                                  }
                                }}
                                style={{
                                  position: 'relative',
                                  display: 'flex',
                                  flexDirection: 'column',
                                  alignItems: 'center',
                                  gap: 8,
                                  padding: '12px 10px',
                                  borderRadius: 10,
                                  cursor: 'pointer',
                                  border: selected
                                    ? '2px solid #2563eb'
                                    : '1px solid rgba(15, 23, 42, 0.12)',
                                  background: selected ? 'rgba(37, 99, 235, 0.05)' : '#fff',
                                  transition: 'all 0.15s ease',
                                }}
                              >
                                {selected && (
                                  <CheckCircleFilled
                                    style={{
                                      position: 'absolute',
                                      top: 6,
                                      right: 6,
                                      color: '#2563eb',
                                      fontSize: 15,
                                    }}
                                  />
                                )}
                                <img
                                  src={preset.dataUri}
                                  alt={preset.name}
                                  style={{ width: 42, height: 42, borderRadius: 10 }}
                                />
                                <span style={{ fontSize: 12, fontWeight: selected ? 600 : 400 }}>
                                  {preset.name}
                                </span>
                              </div>
                            </Tooltip>
                          );
                        })}
                      </div>
                    </div>

                    <div>
                      <div style={{ fontWeight: 500, marginBottom: 6 }}>
                        自定义图标来源
                        {mcpIconUrl && !activePreset && !isExternalIconUrl && (
                          <Tag color="green" style={{ marginLeft: 8 }}>
                            已上传自定义图片
                          </Tag>
                        )}
                      </div>
                      <Input
                        allowClear
                        value={isExternalIconUrl ? mcpIconUrl : ''}
                        placeholder={
                          activePreset
                            ? `当前使用预设图标：${activePreset.name}（也可直接粘贴 https:// 图片链接）`
                            : mcpIconUrl
                              ? '当前使用已上传的本地图片（也可粘贴 https:// 图片链接覆盖）'
                              : '可选：粘贴 https://... 图标 URL，或点击上方「上传自定义图标」'
                        }
                        onChange={(e) => {
                          setMcpIconUrl(e.target.value);
                          setIdentityDirty(true);
                        }}
                      />
                      <div className="text-12 text-secondary" style={{ marginTop: 6 }}>
                        上传 PNG/JPEG/WebP/ICO 会自动等比缩放为 128×128 紧凑图标并保存至{' '}
                        <code className="font-mono">config.toml</code>；SVG 支持 64 KB 以内原样嵌入。
                      </div>
                    </div>
                  </Space>
                ),
              },
              {
                key: 'account',
                label: (
                  <Space size={6}>
                    <UserOutlined />
                    <span>账号与密码</span>
                  </Space>
                ),
                children: (
                  <>
                  <Form
                    form={accountForm}
                    layout="vertical"
                    style={{ maxWidth: 460 }}
                    onValuesChange={() => setAccountDirty(true)}
                  >
                    <Form.Item
                      name="new_username"
                      label="管理员账号"
                      rules={[{ required: true, message: '请输入管理员账号' }]}
                    >
                      <Input prefix={<UserOutlined />} placeholder="默认 admin" />
                    </Form.Item>
                    <Form.Item
                      name="current_password"
                      label="当前管理员密码"
                      extra={<span className="text-12 text-secondary">修改账号或密码时需验证当前密码</span>}
                      rules={[{ required: true, message: '请输入当前管理员密码' }]}
                    >
                      <Input.Password prefix={<LockOutlined />} placeholder="输入当前密码" />
                    </Form.Item>
                    <Form.Item
                      name="new_password"
                      label="新密码"
                      extra={<span className="text-12 text-secondary">留空表示保持原密码不变</span>}
                      rules={[
                        {
                          validator: (_, val) =>
                            !val || val.length >= 6
                              ? Promise.resolve()
                              : Promise.reject(new Error('新密码长度至少 6 位')),
                        },
                      ]}
                    >
                      <Input.Password prefix={<LockOutlined />} placeholder="至少 6 位" />
                    </Form.Item>
                    <Form.Item name="confirm_password" label="确认新密码">
                      <Input.Password prefix={<LockOutlined />} placeholder="再次输入新密码" />
                    </Form.Item>
                    <Form.Item name="session_ttl_hours" label="登录会话有效期（小时）">
                      <InputNumber min={1} max={720} style={{ width: '100%' }} />
                    </Form.Item>
                  </Form>
                  <TotpSecurityCard />
                  </>
                ),
              },
              {
                key: 'network',
                label: (
                  <Space size={6}>
                    <ApiOutlined />
                    <span>服务地址</span>
                  </Space>
                ),
                children: (
                  <Space direction="vertical" size={16} style={{ width: '100%', maxWidth: 480 }}>
                    {settings?.restart_required && (
                      <div className="surface-warn text-12 text-primary">
                        监听地址已修改（{settings.bind}），需要重启 MCP Box 才能生效。
                      </div>
                    )}
                    <div className="surface-subtle text-12 text-secondary">
                      默认仅监听 <code className="font-mono">127.0.0.1</code>。如需供公网 AI 访问，推荐使用{' '}
                      <Typography.Link
                        href="https://github.com/blankwz/zt-tunnel-gui"
                        target="_blank"
                        rel="noreferrer"
                      >
                        zt-tunnel-gui
                      </Typography.Link>{' '}
                      映射为公网 HTTPS。
                    </div>
                    <Form
                      form={netForm}
                      layout="vertical"
                      onValuesChange={() => setNetDirty(true)}
                    >
                      <Form.Item
                        name="host"
                        label="监听地址（Host）"
                        extra={
                          <span className="text-12 text-secondary">
                            局域网访问建议优先选择具体网卡 IP 并配合下方 IP 白名单；仅确需全网卡监听时再选 0.0.0.0。
                          </span>
                        }
                        rules={[{ required: true, message: '请选择监听地址' }]}
                      >
                        <Select
                          options={(() => {
                            const opts: { value: string; label: string }[] = [
                              { value: '127.0.0.1', label: '127.0.0.1（仅本机回环，配合内网穿透推荐）' },
                            ];
                            for (const nic of settings?.lan_interfaces || []) {
                              opts.push({
                                value: nic.ip,
                                label: `${nic.ip}（${nic.interface}${nic.is_private ? ' · 局域网推荐' : ''}）`,
                              });
                            }
                            opts.push({
                              value: '0.0.0.0',
                              label: '0.0.0.0（监听全部网卡 · 高级选项）',
                            });
                            const curHost = settings?.host;
                            if (curHost && !opts.some((o) => o.value === curHost)) {
                              opts.push({ value: curHost, label: `${curHost}（当前配置）` });
                            }
                            return opts;
                          })()}
                        />
                      </Form.Item>
                      <Form.Item
                        name="port"
                        label="监听端口（1 - 65535）"
                        rules={[{ required: true, message: '请输入端口号' }]}
                      >
                        <InputNumber min={1} max={65535} style={{ width: '100%' }} />
                      </Form.Item>
                      <Space size={6} wrap style={{ marginBottom: 16 }}>
                        <span className="text-12 text-secondary">快捷端口：</span>
                        {[8787, 9090, 18787, 28787].map((p) => (
                          <Button
                            key={p}
                            size="small"
                            onClick={() => {
                              netForm.setFieldValue('port', p);
                              setNetDirty(true);
                            }}
                          >
                            {p}
                          </Button>
                        ))}
                      </Space>
                      <Form.Item
                        name="ip_whitelist"
                        label="全局 IP 白名单（可选，保存后立即生效）"
                        extra={
                          <span className="text-12 text-secondary">
                            填入允许连接 MCP 的客户端 IP（如 192.168.1.50、127.0.0.1），按回车添加。留空表示不限制来源 IP；局域网模式强烈建议配置。
                          </span>
                        }
                      >
                        <Select
                          mode="tags"
                          tokenSeparators={[',', ' ', '\n']}
                          placeholder="输入允许访问的 IP，回车添加（留空表示不限制）"
                          open={false}
                        />
                      </Form.Item>
                    </Form>
                  </Space>
                ),
              },
              {
                key: 'about',
                label: (
                  <Space size={6}>
                    <InfoCircleOutlined />
                    <span>关于</span>
                  </Space>
                ),
                children: settings && (
                  <>
                  <Descriptions
                    size="small"
                    bordered
                    column={1}
                    layout={isMobile ? 'vertical' : 'horizontal'}
                    style={{ maxWidth: 560 }}
                  >
                    <Descriptions.Item label="操作系统 / 架构">
                      <Tag color="geekblue">
                        {settings.os} / {settings.arch}
                      </Tag>
                    </Descriptions.Item>
                    <Descriptions.Item label="当前实际监听">
                      <code className="font-mono text-12">{settings.active_bind}</code>
                    </Descriptions.Item>
                    <Descriptions.Item label="配置文件监听">
                      <Space size={6}>
                        <code className="font-mono text-12">{settings.bind}</code>
                        {settings.restart_required && <Tag color="orange">需要重启才能生效</Tag>}
                      </Space>
                    </Descriptions.Item>
                    {settings.config_path && (
                      <Descriptions.Item label="配置文件路径">
                        <Typography.Text code copyable className="font-mono text-12">
                          {settings.config_path}
                        </Typography.Text>
                      </Descriptions.Item>
                    )}
                    <Descriptions.Item label="数据库路径">
                      <Typography.Text code copyable className="font-mono text-12">
                        {settings.db_path}
                      </Typography.Text>
                    </Descriptions.Item>
                  </Descriptions>
                  <div style={{ marginTop: 16, maxWidth: 720 }}>
                    <Card
                      size="small"
                      title="环境健康体检 (Doctor)"
                      extra={
                        <Button
                          size="small"
                          type="primary"
                          icon={<ReloadOutlined />}
                          loading={doctorLoading}
                          onClick={runDoctor}
                        >
                          运行体检
                        </Button>
                      }
                    >
                      {!doctorReport ? (
                        <div className="text-12 text-secondary">
                          点击「运行体检」检测配置文件、SQLite 数据库可写性、工作区目录、端口占用、Schema 兼容性与桌面安全策略。
                        </div>
                      ) : (
                        <Space direction="vertical" size={8} style={{ width: '100%' }}>
                          <Space size={8}>
                            <Tag color="green">通过 {doctorReport.summary.pass}</Tag>
                            <Tag color="gold">警告 {doctorReport.summary.warn}</Tag>
                            <Tag color="red">失败 {doctorReport.summary.fail}</Tag>
                          </Space>
                          {doctorReport.items.map((it, idx) => (
                            <div
                              key={idx}
                              style={{
                                padding: '6px 10px',
                                borderRadius: 6,
                                background: 'var(--bg-subtle, rgba(0,0,0,0.02))',
                                fontSize: 12,
                              }}
                            >
                              <Space size={6} wrap>
                                <Tag
                                  color={
                                    it.level === 'pass'
                                      ? 'green'
                                      : it.level === 'warn'
                                        ? 'gold'
                                        : 'red'
                                  }
                                >
                                  {it.level.toUpperCase()}
                                </Tag>
                                <strong>{it.name}</strong>
                                <span className="text-secondary">{it.detail}</span>
                              </Space>
                              {it.hint && (
                                <div className="text-secondary" style={{ marginTop: 2 }}>
                                  建议：{it.hint}
                                </div>
                              )}
                            </div>
                          ))}
                        </Space>
                      )}
                    </Card>
                  </div>
                  </>
                ),
              },
              {
                key: 'purge',
                label: (
                  <Space size={6}>
                    <DeleteOutlined />
                    <span>清理记录</span>
                  </Space>
                ),
                children: (
                  <div style={{ maxWidth: 480 }}>
                    <div className="surface-warn text-12 text-primary" style={{ marginBottom: 16 }}>
                      高敏操作：清理记录需要验证管理员密码，清理后会自动回收磁盘空间。
                    </div>
                    <Form
                      form={purgeForm}
                      layout="vertical"
                      initialValues={{
                        scope: 'older_than_days',
                        days: 7,
                        include_snapshots: false,
                        only_rolled_back_snapshots: true,
                      }}
                      onFinish={handlePurgeLogs}
                    >
                      <Form.Item name="scope" label="清理范围">
                        <Radio.Group>
                          <Space direction={isMobile ? 'vertical' : 'horizontal'} size={8}>
                            <Radio value="older_than_days">清理指定天数前的旧记录</Radio>
                            <Radio value="all">清空全部活动记录</Radio>
                          </Space>
                        </Radio.Group>
                      </Form.Item>
                      <Form.Item name="workspace" label="按项目文件夹定向清理（可选）">
                        <Select
                          allowClear
                          placeholder="留空表示清理全部文件夹"
                          options={workspaces.map((w) => ({
                            value: w.name,
                            label: `${w.name}（${w.path}）`,
                          }))}
                        />
                      </Form.Item>
                      <Form.Item noStyle shouldUpdate={(prev, cur) => prev.scope !== cur.scope}>
                        {({ getFieldValue }) =>
                          getFieldValue('scope') === 'older_than_days' ? (
                            <Form.Item name="days" label="保留最近天数">
                              <InputNumber min={1} max={365} addonAfter="天" />
                            </Form.Item>
                          ) : null
                        }
                      </Form.Item>
                      <Form.Item name="include_snapshots" valuePropName="checked" style={{ marginBottom: 8 }}>
                        <Checkbox>同时清理文件撤销记录</Checkbox>
                      </Form.Item>
                      <Form.Item
                        noStyle
                        shouldUpdate={(prev, cur) =>
                          prev.include_snapshots !== cur.include_snapshots
                        }
                      >
                        {({ getFieldValue }) =>
                          getFieldValue('include_snapshots') ? (
                            <Form.Item
                              name="only_rolled_back_snapshots"
                              valuePropName="checked"
                              style={{ marginLeft: 24 }}
                            >
                              <Checkbox>仅清理已撤销的记录（推荐）</Checkbox>
                            </Form.Item>
                          ) : null
                        }
                      </Form.Item>
                      <Form.Item
                        name="password"
                        label="管理员密码确认"
                        rules={[{ required: true, message: '清理记录必须验证管理员密码' }]}
                      >
                        <Input.Password prefix={<LockOutlined />} placeholder="输入当前管理员密码" />
                      </Form.Item>
                      <Button
                        type="primary"
                        danger
                        block={isMobile}
                        htmlType="submit"
                        icon={<DeleteOutlined />}
                        loading={purging}
                      >
                        验证密码并清理记录
                      </Button>
                    </Form>
                  </div>
                ),
              },
              ...(settingsPluginPanels.length > 0
                ? [
                    {
                      key: 'plugin_panels',
                      label: (
                        <Space size={6}>
                          <AppstoreOutlined />
                          <span>插件面板 ({settingsPluginPanels.length})</span>
                        </Space>
                      ),
                      children: (
                        <Space direction="vertical" size={16} style={{ width: '100%' }}>
                          {settingsPluginPanels.map(({ plugin, panel }) => {
                            const panelTitle =
                              panel.titles?.zh || panel.title || plugin.name;
                            return (
                              <Card
                                key={`${plugin.id}-panel-${panel.index}`}
                                size="small"
                                title={
                                  <Space size={8}>
                                    <span>{panelTitle}</span>
                                    <Tag color="purple" style={{ margin: 0, fontSize: 11 }}>
                                      {plugin.name}
                                    </Tag>
                                  </Space>
                                }
                              >
                                <MagpieSandboxFrame
                                  plugin={plugin}
                                  src={panel.url}
                                  title={panelTitle}
                                  isPanel
                                />
                              </Card>
                            );
                          })}
                        </Space>
                      ),
                    },
                  ]
                : []),
            ];
          const visibleTabItems = tabItems;
          const currentItem =
            visibleTabItems.find((i) => i.key === activeTab) || visibleTabItems[0];

          if (isMobile) {
            const mobileLabels: Record<string, string> = {
              mobile_security: '移动端',
              mcp_identity: 'MCP 图标',
              account: '账号密码',
              network: '服务地址',
              about: '关于系统',
              purge: '清理记录',
              plugin_panels: '插件面板',
            };
            return (
              <Space direction="vertical" size={12} style={{ width: '100%' }}>
                <div className="mobile-status-grid-3" aria-label="系统设置分组">
                  {visibleTabItems.map((item) => {
                    const active = item.key === currentItem.key;
                    return (
                      <button
                        key={item.key}
                        type="button"
                        className={`mobile-grid-btn inline${active ? ' active' : ''}`}
                        onClick={() => navigate('settings', { tab: item.key })}
                      >
                        <span>{mobileLabels[item.key] || item.key}</span>
                      </button>
                    );
                  })}
                </div>
                <Card>{currentItem.children}</Card>
              </Space>
            );
          }
          return <Card>{currentItem.children}</Card>;
        })()
      )}

      {hasUnsaved && (
        <div className="sticky-save-bar">
          <span className="text-13 fw-500 text-primary">
            有未保存的配置改动（
            {[
              identityDirty && 'MCP 名称与图标',
              accountDirty && '账号与密码',
              netDirty && '服务地址',
            ]
              .filter(Boolean)
              .join('、')}
            ）
          </span>
          <Space size={8}>
            <Button onClick={load} disabled={savingAll}>
              放弃
            </Button>
            <Button
              type="primary"
              icon={<SaveOutlined />}
              loading={savingAll}
              onClick={handleSaveChanges}
            >
              保存更改
            </Button>
          </Space>
        </div>
      )}
    </div>
  );
};
