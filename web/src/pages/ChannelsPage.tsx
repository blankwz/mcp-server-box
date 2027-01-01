import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Alert,
  Badge,
  Button,
  Card,
  Col,
  Empty,
  Input,
  Modal,
  Popconfirm,
  Row,
  Select,
  Space,
  Switch,
  Table,
  Tabs,
  Tag,
  Tooltip,
  Typography,
  message,
} from 'antd';
import {
  ApiOutlined,
  AppstoreAddOutlined,
  ArrowLeftOutlined,
  CloudDownloadOutlined,
  CopyOutlined,
  DeleteOutlined,
  EditOutlined,
  EnterOutlined,
  HistoryOutlined,
  MessageOutlined,
  PlusOutlined,
  ReloadOutlined,
  SearchOutlined,
  SendOutlined,
  SettingOutlined,
} from '@ant-design/icons';
import type { ColumnsType } from 'antd/es/table';
import { DiscoverPluginItem, LoadedPlugin, apiFetch } from '../api';
import { MagpieRequiredBanner } from '../components/MagpieRequiredBanner';
import {
  CopyText,
  EmptyState,
  FilterBar,
  MetricInline,
  MetricRow,
  PageHeader,
  StatusChip,
  StatusDot,
} from '../components/ui';
import { useNavigation } from '../utils/navigation';
import { useVisibilityPolling } from '../utils/useVisibilityPolling';
import styles from './devPages.module.css';
import wbStyles from './plugins/pluginWorkbench.module.css';
import { ChannelSecondaryModals } from './channels/ChannelSecondaryModals';

const { Text } = Typography;
const { TextArea } = Input;

type ChannelKind =
  | 'telegram'
  | 'feishu'
  | 'dingtalk'
  | 'wecom'
  | 'discord'
  | 'slack'
  | 'qq_onebot';

type ChannelAccessMode = 'allowlist' | 'open' | 'outbound_only';

interface ChannelItem {
  id: string;
  name: string;
  kind: ChannelKind;
  enabled: boolean;
  access_mode: ChannelAccessMode;
  allowed_senders: string[];
  bot_token: string;
  has_bot_token: boolean;
  app_id: string;
  app_secret: string;
  has_app_secret: boolean;
  webhook_url: string;
  verify_token: string;
  default_target: string;
  auto_reply: boolean;
  model: string;
  system_prompt: string;
  poll_enabled: boolean;
  notify_events?: string[];
  auto_notify_ready?: boolean;
  last_status: string;
  last_error?: string | null;
  last_activity_at?: string | null;
}

interface ChannelMessageRecord {
  id: number;
  created_at: string;
  channel_id: string;
  channel_name: string;
  channel_kind: string;
  direction: 'inbound' | 'outbound' | string;
  peer_id: string;
  sender_name: string;
  content: string;
  status: string;
  error_message?: string | null;
}

interface ChannelsOverviewResp {
  plugin_enabled: boolean;
  magpie_enabled: boolean;
  magpie_default_model: string;
  public_origin: string;
  items: ChannelItem[];
  messages: ChannelMessageRecord[];
  installed_plugins: LoadedPlugin[];
}

interface ChannelsMarketResp {
  source: string;
  channel_items: DiscoverPluginItem[];
  all_items: DiscoverPluginItem[];
  installed_plugins: LoadedPlugin[];
}

interface ChannelFormState {
  name: string;
  kind: ChannelKind;
  enabled: boolean;
  access_mode: ChannelAccessMode;
  allowed_senders_text: string;
  bot_token: string;
  has_bot_token: boolean;
  app_id: string;
  app_secret: string;
  has_app_secret: boolean;
  webhook_url: string;
  verify_token: string;
  default_target: string;
  auto_reply: boolean;
  model: string;
  system_prompt: string;
  poll_enabled: boolean;
  notify_events: string[];
}

const DEFAULT_FORM: ChannelFormState = {
  name: '',
  kind: 'telegram',
  enabled: true,
  access_mode: 'allowlist',
  allowed_senders_text: '',
  bot_token: '',
  has_bot_token: false,
  app_id: '',
  app_secret: '',
  has_app_secret: false,
  webhook_url: '',
  verify_token: '',
  default_target: '',
  auto_reply: true,
  model: '',
  system_prompt: '',
  poll_enabled: false,
  notify_events: [],
};

const KIND_INFO: Record<ChannelKind, { label: string; color: string; hint: string }> = {
  telegram: {
    label: 'Telegram Bot',
    color: 'blue',
    hint: '支持后台 getUpdates 双向长轮询对话 + Bot API 主动发信',
  },
  feishu: {
    label: '飞书 / Lark',
    color: 'cyan',
    hint: '支持群机器人 Webhook（含加签）或自建应用 App ID/Secret + 事件回调',
  },
  dingtalk: {
    label: '钉钉',
    color: 'geekblue',
    hint: '支持自定义机器人 Webhook + HMAC-SHA256 加签（SEC...）与入站回调',
  },
  wecom: {
    label: '企业微信',
    color: 'green',
    hint: '支持群机器人 Webhook 推送与事件回调接入',
  },
  discord: {
    label: 'Discord',
    color: 'purple',
    hint: '支持 Webhook 推送或 Bot Token + 频道 ID 发信',
  },
  slack: {
    label: 'Slack',
    color: 'magenta',
    hint: '支持 Incoming Webhook 或 Bot Token + Event API 握手回调',
  },
  qq_onebot: {
    label: 'QQ (OneBot 11)',
    color: 'orange',
    hint: '适配 NapCat / go-cqhttp / LLOneBot，目标格式 group:群号 或 private:QQ号',
  },
};

const ALL_KINDS: ChannelKind[] = [
  'telegram',
  'feishu',
  'dingtalk',
  'wecom',
  'discord',
  'slack',
  'qq_onebot',
];

export interface ChannelsPageProps {
  renderSandboxFrame?: (plugin: LoadedPlugin) => React.ReactNode;
}

export function ChannelsPage({ renderSandboxFrame }: ChannelsPageProps) {
  const { refreshPlugins } = useNavigation();
  const [loading, setLoading] = useState(false);
  const [overview, setOverview] = useState<ChannelsOverviewResp | null>(null);
  const [activeTab, setActiveTab] = useState<string>('native');

  // Native channel modal
  const [editOpen, setEditOpen] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [form, setForm] = useState<ChannelFormState>(DEFAULT_FORM);
  const [saving, setSaving] = useState(false);

  // Test send modal
  const [sendTargetChannel, setSendTargetChannel] = useState<ChannelItem | null>(null);
  const [sendText, setSendText] = useState('你好，这是来自 mcp-server-box《渠道》的连通性测试消息。');
  const [sendOverrideTarget, setSendOverrideTarget] = useState('');
  const [sending, setSending] = useState(false);

  // Message filter
  const [msgChannelFilter, setMsgChannelFilter] = useState<string>('all');

  // Magpie channel plugins marketplace (embedded inside Channels)
  const [marketLoading, setMarketLoading] = useState(false);
  const [market, setMarket] = useState<ChannelsMarketResp | null>(null);
  const [marketQuery, setMarketQuery] = useState('');
  const [onlyChannelPlugins, setOnlyChannelPlugins] = useState(true);
  const [installingSpec, setInstallingSpec] = useState<string | null>(null);
  const [manualSpec, setManualSpec] = useState('');
  const [manualInstallOpen, setManualInstallOpen] = useState(false);

  // Embedded Magpie plugin viewer & options modal (stay inside Channels!)
  const [enteredPlugin, setEnteredPlugin] = useState<LoadedPlugin | null>(null);
  const [optionsPlugin, setOptionsPlugin] = useState<LoadedPlugin | null>(null);
  const [optionsText, setOptionsText] = useState('{}');
  const [savingOptions, setSavingOptions] = useState(false);

  const loadOverview = useCallback(async (silent = false) => {
    if (!silent) setLoading(true);
    try {
      const data = await apiFetch<ChannelsOverviewResp>('/api/admin/channels/overview');
      setOverview(data);
    } catch (err: unknown) {
      if (!silent) {
        message.error(`加载渠道概览失败: ${err instanceof Error ? err.message : String(err)}`);
      }
    } finally {
      if (!silent) setLoading(false);
    }
  }, []);

  const loadMarket = useCallback(async () => {
    setMarketLoading(true);
    try {
      const data = await apiFetch<ChannelsMarketResp>('/api/admin/channels/market');
      setMarket(data);
    } catch (err: unknown) {
      message.error(`加载 Magpie 渠道插件市场失败: ${err instanceof Error ? err.message : String(err)}`);
    } finally {
      setMarketLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadOverview();
  }, [loadOverview]);

  useVisibilityPolling(
    () => loadOverview(true),
    20_000,
    !editOpen && !sendTargetChannel && !manualInstallOpen && !optionsPlugin
  );

  useEffect(() => {
    if (activeTab === 'magpie' && !market) {
      void loadMarket();
    }
  }, [activeTab, market, loadMarket]);

  const openCreate = (kind: ChannelKind = 'telegram') => {
    setEditingId(null);
    setForm({
      ...DEFAULT_FORM,
      kind,
      name: `${KIND_INFO[kind].label} 渠道`,
      poll_enabled: kind === 'telegram',
    });
    setEditOpen(true);
  };

  const openEdit = (ch: ChannelItem) => {
    setEditingId(ch.id);
    setForm({
      name: ch.name,
      kind: ch.kind,
      enabled: ch.enabled,
      access_mode: ch.access_mode,
      allowed_senders_text: (ch.allowed_senders || []).join(', '),
      bot_token: '',
      has_bot_token: ch.has_bot_token,
      app_id: ch.app_id || '',
      app_secret: '',
      has_app_secret: ch.has_app_secret,
      webhook_url: ch.webhook_url || '',
      verify_token: ch.verify_token || '',
      default_target: ch.default_target || '',
      auto_reply: ch.auto_reply,
      model: ch.model || '',
      system_prompt: ch.system_prompt || '',
      poll_enabled: ch.poll_enabled,
      notify_events: ch.notify_events || [],
    });
    setEditOpen(true);
  };

  const handleSaveChannel = async () => {
    if (!form.name.trim()) {
      message.warning('请填写渠道名称');
      return;
    }
    setSaving(true);
    const payload = {
      name: form.name.trim(),
      kind: form.kind,
      enabled: form.enabled,
      access_mode: form.access_mode,
      allowed_senders: form.allowed_senders_text
        .split(/[\n,，]+/)
        .map((s) => s.trim())
        .filter(Boolean),
      bot_token: form.bot_token,
      app_id: form.app_id,
      app_secret: form.app_secret,
      webhook_url: form.webhook_url,
      verify_token: form.verify_token,
      default_target: form.default_target,
      auto_reply: form.auto_reply,
      model: form.model,
      system_prompt: form.system_prompt,
      poll_enabled: form.poll_enabled,
      notify_events: form.notify_events,
    };
    try {
      if (editingId) {
        await apiFetch(`/api/admin/channels/items/${encodeURIComponent(editingId)}`, {
          method: 'PUT',
          body: JSON.stringify(payload),
        });
        message.success('渠道已更新');
      } else {
        await apiFetch('/api/admin/channels/items', {
          method: 'POST',
          body: JSON.stringify(payload),
        });
        message.success('渠道已创建');
      }
      setEditOpen(false);
      await loadOverview();
    } catch (err: unknown) {
      message.error(`保存失败: ${err instanceof Error ? err.message : String(err)}`);
    } finally {
      setSaving(false);
    }
  };

  const handleDeleteChannel = async (id: string) => {
    try {
      await apiFetch(`/api/admin/channels/items/${encodeURIComponent(id)}`, { method: 'DELETE' });
      message.success('已删除渠道');
      await loadOverview();
    } catch (err: unknown) {
      message.error(`删除失败: ${err instanceof Error ? err.message : String(err)}`);
    }
  };

  const handleSendTest = async () => {
    if (!sendTargetChannel || !sendText.trim()) return;
    setSending(true);
    try {
      await apiFetch(`/api/admin/channels/items/${encodeURIComponent(sendTargetChannel.id)}/send`, {
        method: 'POST',
        body: JSON.stringify({
          text: sendText.trim(),
          target: sendOverrideTarget.trim() || undefined,
        }),
      });
      message.success('消息已发送');
      setSendTargetChannel(null);
      await loadOverview();
    } catch (err: unknown) {
      message.error(`发送失败: ${err instanceof Error ? err.message : String(err)}`);
    } finally {
      setSending(false);
    }
  };

  const handleClearMessages = async () => {
    try {
      const qs =
        msgChannelFilter !== 'all' ? `?channel_id=${encodeURIComponent(msgChannelFilter)}` : '';
      await apiFetch(`/api/admin/channels/messages${qs}`, { method: 'DELETE' });
      message.success('已清空消息日志');
      await loadOverview();
    } catch (err: unknown) {
      message.error(`清空失败: ${err instanceof Error ? err.message : String(err)}`);
    }
  };

  // --- Embedded Magpie Plugin Actions (Install / Toggle / Options / Remove / Enter) ---
  const handleInstallPlugin = async (spec: string) => {
    const clean = spec.trim();
    if (!clean) return;
    setInstallingSpec(clean);
    try {
      await apiFetch('/api/admin/plugins/add', {
        method: 'POST',
        body: JSON.stringify({ spec: clean }),
      });
      message.success(`已安装插件 ${clean}`);
      setManualInstallOpen(false);
      setManualSpec('');
      await Promise.all([loadOverview(), loadMarket(), refreshPlugins()]);
    } catch (err: unknown) {
      message.error(`安装失败: ${err instanceof Error ? err.message : String(err)}`);
    } finally {
      setInstallingSpec(null);
    }
  };

  const handleTogglePlugin = async (plugin: LoadedPlugin, enabled: boolean) => {
    try {
      await apiFetch(`/api/admin/plugins/${encodeURIComponent(plugin.id)}/enabled`, {
        method: 'PUT',
        body: JSON.stringify({ enabled }),
      });
      message.success(enabled ? `已启用 ${plugin.name}` : `已停用 ${plugin.name}`);
      await Promise.all([loadOverview(), loadMarket(), refreshPlugins()]);
    } catch (err: unknown) {
      message.error(`操作失败: ${err instanceof Error ? err.message : String(err)}`);
    }
  };

  const handleRemovePlugin = async (plugin: LoadedPlugin) => {
    try {
      await apiFetch(`/api/admin/plugins/${encodeURIComponent(plugin.id)}`, { method: 'DELETE' });
      message.success(`已卸载 ${plugin.name}`);
      if (enteredPlugin?.id === plugin.id) setEnteredPlugin(null);
      await Promise.all([loadOverview(), loadMarket(), refreshPlugins()]);
    } catch (err: unknown) {
      message.error(`卸载失败: ${err instanceof Error ? err.message : String(err)}`);
    }
  };

  const openPluginOptions = (plugin: LoadedPlugin) => {
    setOptionsPlugin(plugin);
    const val =
      plugin.options && Object.keys(plugin.options as Record<string, unknown>).length > 0
        ? plugin.options
        : plugin.default_options || {};
    setOptionsText(JSON.stringify(val, null, 2));
  };

  const handleSavePluginOptions = async () => {
    if (!optionsPlugin) return;
    let parsed: unknown;
    try {
      parsed = JSON.parse(optionsText || '{}');
    } catch {
      message.error('Options 必须是合法的 JSON 格式');
      return;
    }
    setSavingOptions(true);
    try {
      await apiFetch(`/api/admin/plugins/${encodeURIComponent(optionsPlugin.id)}/options`, {
        method: 'PUT',
        body: JSON.stringify({ options: parsed }),
      });
      message.success(`已保存 ${optionsPlugin.name} 的设置`);
      setOptionsPlugin(null);
      await Promise.all([loadOverview(), loadMarket(), refreshPlugins()]);
    } catch (err: unknown) {
      message.error(`保存设置失败: ${err instanceof Error ? err.message : String(err)}`);
    } finally {
      setSavingOptions(false);
    }
  };

  const items = overview?.items || [];
  const messages = overview?.messages || [];
  const installedPlugins = market?.installed_plugins || overview?.installed_plugins || [];

  const filteredMessages = useMemo(() => {
    if (msgChannelFilter === 'all') return messages;
    return messages.filter((m) => m.channel_id === msgChannelFilter);
  }, [messages, msgChannelFilter]);

  const filteredMarketItems = useMemo(() => {
    const base = onlyChannelPlugins ? market?.channel_items || [] : market?.all_items || [];
    const q = marketQuery.trim().toLowerCase();
    if (!q) return base;
    return base.filter(
      (it) =>
        it.spec.toLowerCase().includes(q) ||
        it.name.toLowerCase().includes(q) ||
        it.description.toLowerCase().includes(q) ||
        it.summary_zh.toLowerCase().includes(q)
    );
  }, [market, onlyChannelPlugins, marketQuery]);

  const copyCallbackUrl = (ch: ChannelItem) => {
    const origin = overview?.public_origin || window.location.origin;
    const url = `${origin}/api/channels/webhook/${ch.id}`;
    navigator.clipboard?.writeText(url);
    message.success(`已复制回调地址: ${url}`);
  };

  const channelColumns: ColumnsType<ChannelItem> = [
    {
      title: '渠道名称',
      key: 'name',
      render: (_, c) => (
        <div>
          <Space size={6}>
            <Text strong>{c.name}</Text>
            <Tag color={KIND_INFO[c.kind]?.color || 'default'}>
              {KIND_INFO[c.kind]?.label || c.kind}
            </Tag>
            {!c.enabled && <Tag>已禁用</Tag>}
          </Space>
          <div className="mb-text-xs mb-tertiary">
            ID: {c.id}
            {c.default_target ? ` · 默认目标: ${c.default_target}` : ''}
          </div>
        </div>
      ),
    },
    {
      title: '安全与回复',
      key: 'security',
      width: 200,
      render: (_, c) => (
        <Space size={4} wrap>
          {c.access_mode === 'allowlist' && (
            <Tag color="blue">白名单 ({c.allowed_senders.length})</Tag>
          )}
          {c.access_mode === 'open' && <Tag color="orange">开放入站</Tag>}
          {c.access_mode === 'outbound_only' && <Tag>仅主动外发</Tag>}
          {c.auto_reply && c.access_mode !== 'outbound_only' && (
            <Tag color="purple">AI 自动回复</Tag>
          )}
          {c.kind === 'telegram' && c.poll_enabled && <Tag color="green">长轮询中</Tag>}
          {(c.kind === 'feishu' || c.kind === 'dingtalk') && c.poll_enabled && (
            <Tag color="green">长连接中</Tag>
          )}
          {c.notify_events && c.notify_events.length > 0 && (
            <Tag color={c.notify_events.includes('none') ? 'default' : 'purple'}>
              {c.notify_events.includes('none')
                ? '静默广播'
                : `定向订阅 (${c.notify_events.length})`}
            </Tag>
          )}
        </Space>
      ),
    },
    {
      title: '最近状态',
      key: 'status',
      width: 150,
      render: (_, c) => (
        <div>
          {c.last_status === 'ok' ? (
            <Badge status="success" text="正常" />
          ) : c.last_status === 'error' ? (
            <Tooltip title={c.last_error || ''}>
              <Badge status="error" text="异常" />
            </Tooltip>
          ) : (
            <Badge status="default" text="待机" />
          )}
          {c.last_activity_at && (
            <div className="mb-text-xs mb-tertiary">
              {c.last_activity_at.replace('T', ' ').slice(0, 19)}
            </div>
          )}
        </div>
      ),
    },
    {
      title: '操作',
      key: 'actions',
      width: 260,
      render: (_, c) => (
        <Space size={4} wrap>
          <Button
            size="small"
            icon={<SendOutlined />}
            disabled={!c.enabled}
            onClick={() => {
              setSendTargetChannel(c);
              setSendOverrideTarget('');
            }}
          >
            发信
          </Button>
          <Tooltip title="复制入站 Webhook 回调地址">
            <Button size="small" icon={<CopyOutlined />} onClick={() => copyCallbackUrl(c)} />
          </Tooltip>
          <Button size="small" icon={<EditOutlined />} onClick={() => openEdit(c)} />
          <Popconfirm
            title={`确认删除渠道「${c.name}」？`}
            okText="删除"
            cancelText="取消"
            okButtonProps={{ danger: true }}
            onConfirm={() => handleDeleteChannel(c.id)}
          >
            <Button size="small" danger icon={<DeleteOutlined />} />
          </Popconfirm>
        </Space>
      ),
    },
  ];

  const messageColumns: ColumnsType<ChannelMessageRecord> = [
    {
      title: '时间',
      dataIndex: 'created_at',
      key: 'created_at',
      width: 160,
      render: (v: string) => <span className="mb-text-xs mb-tabular">{(v || '').replace('T', ' ').slice(0, 19)}</span>,
    },
    {
      title: '渠道 / 方向',
      key: 'dir',
      width: 180,
      render: (_, m) => (
        <Space size={4}>
          <Tag color={m.direction === 'inbound' ? 'green' : 'blue'}>
            {m.direction === 'inbound' ? '入站' : '出站'}
          </Tag>
          <span className="mb-text-xs mb-fw-600">{m.channel_name}</span>
        </Space>
      ),
    },
    {
      title: '发送者 / 会话',
      key: 'peer',
      width: 160,
      render: (_, m) => (
        <div className="mb-text-xs">
          <div>{m.sender_name || '-'}</div>
          <span className="mb-text-xs mb-muted">{m.peer_id || '-'}</span>
        </div>
      ),
    },
    {
      title: '内容',
      dataIndex: 'content',
      key: 'content',
      ellipsis: true,
      render: (content: string) => (
        <div className="mb-row-between">
          <span className="mb-truncate">{content}</span>
          {content && (
            <Tooltip title="复制消息内容">
              <Button
                size="small"
                type="text"
                icon={<CopyOutlined />}
                onClick={() => {
                  void navigator.clipboard?.writeText(content);
                  message.success('已复制消息内容');
                }}
              />
            </Tooltip>
          )}
        </div>
      ),
    },
    {
      title: '状态',
      key: 'status',
      width: 90,
      render: (_, m) =>
        m.status === 'ok' ? (
          <Tag color="success">成功</Tag>
        ) : m.status === 'blocked' ? (
          <Tooltip title={m.error_message || '白名单拦截'}>
            <Tag color="warning">拦截</Tag>
          </Tooltip>
        ) : (
          <Tooltip title={m.error_message || ''}>
            <Tag color="error">失败</Tag>
          </Tooltip>
        ),
    },
  ];

  const [channelSearch, setChannelSearch] = useState('');
  const [channelChip, setChannelChip] = useState<'all' | 'enabled' | 'auto_reply' | 'error'>('all');
  const [msgSearch, setMsgSearch] = useState('');
  const [msgDirChip, setMsgDirChip] = useState<'all' | 'inbound' | 'outbound' | 'failed'>('all');

  const filteredChannels = useMemo(() => {
    const q = channelSearch.trim().toLowerCase();
    return items.filter((c) => {
      if (channelChip === 'enabled' && !c.enabled) return false;
      if (channelChip === 'auto_reply' && !c.auto_reply) return false;
      if (channelChip === 'error' && !c.last_error) return false;
      if (!q) return true;
      return (
        c.name.toLowerCase().includes(q) ||
        c.kind.toLowerCase().includes(q) ||
        (c.default_target || '').toLowerCase().includes(q)
      );
    });
  }, [items, channelSearch, channelChip]);

  const displayedMessages = useMemo(() => {
    const q = msgSearch.trim().toLowerCase();
    return filteredMessages.filter((m) => {
      if (msgDirChip === 'inbound' && m.direction !== 'inbound') return false;
      if (msgDirChip === 'outbound' && m.direction !== 'outbound') return false;
      if (msgDirChip === 'failed' && m.status === 'ok' && !m.error_message) return false;
      if (!q) return true;
      return (
        (m.content || '').toLowerCase().includes(q) ||
        (m.sender_name || '').toLowerCase().includes(q) ||
        (m.peer_id || '').toLowerCase().includes(q) ||
        (m.channel_name || '').toLowerCase().includes(q)
      );
    });
  }, [filteredMessages, msgSearch, msgDirChip]);

  const enabledChannelCount = useMemo(() => items.filter((c) => c.enabled).length, [items]);
  const autoReplyCount = useMemo(() => items.filter((c) => c.auto_reply).length, [items]);
  const optionsJsonValid = useMemo(() => {
    if (!optionsPlugin) return true;
    try {
      const parsed = JSON.parse(optionsText);
      return Boolean(parsed && typeof parsed === 'object' && !Array.isArray(parsed));
    } catch {
      return false;
    }
  }, [optionsPlugin, optionsText]);

  if (enteredPlugin && enteredPlugin.page_url && renderSandboxFrame) {
    return (
      <div className="mb-stack-12">
        <div className={styles.subtleHeaderBar}>
          <Space>
            <Button
              size="small"
              icon={<ArrowLeftOutlined />}
              onClick={() => setEnteredPlugin(null)}
            >
              返回《渠道》
            </Button>
            <Tag color="purple">Magpie 渠道插件</Tag>
            <Text strong>{enteredPlugin.name}</Text>
            <span className="mb-text-xs mb-muted">{enteredPlugin.spec}</span>
          </Space>
          <Button
            size="small"
            icon={<SettingOutlined />}
            onClick={() => openPluginOptions(enteredPlugin)}
          >
            插件设置
          </Button>
        </div>
        {renderSandboxFrame(enteredPlugin)}
      </div>
    );
  }

  return (
    <div className="mb-stack-16">
      <PageHeader
        title="渠道中心"
        description="统一管理 Telegram / 飞书 / 钉钉 / 企业微信 / Discord / Slack / QQ 自有渠道与 Magpie 外部渠道插件。"
        actions={
          <>
            <Button
              size="small"
              icon={<ReloadOutlined />}
              loading={loading || marketLoading}
              onClick={() => {
                void loadOverview();
                if (activeTab === 'magpie') void loadMarket();
              }}
            >
              刷新
            </Button>
            <Button size="small" type="primary" icon={<PlusOutlined />} onClick={() => openCreate('telegram')}>
              新建渠道
            </Button>
          </>
        }
      />

      <div className={wbStyles.telemetryStrip}>
        <div className={wbStyles.telemetryLeft}>
          <div className={wbStyles.statusHero}>
            <StatusDot status={overview?.plugin_enabled !== false ? 'ok' : 'idle'} />
            <span>{overview?.plugin_enabled !== false ? '网关在线' : '插件已停用'}</span>
          </div>
          <MetricRow>
            <MetricInline label="已启用渠道" value={`${enabledChannelCount}/${items.length}`} />
            <MetricInline label="自动回复" value={autoReplyCount} />
            <MetricInline label="外部插件" value={installedPlugins.length} />
            <MetricInline label="消息记录" value={messages.length} />
          </MetricRow>
        </div>
        {overview?.public_origin && (
          <div className={wbStyles.telemetryRight}>
            <CopyText text={overview.public_origin} mono />
          </div>
        )}
      </div>

      {overview && !overview.plugin_enabled && (
        <Alert
          type="warning"
          showIcon
          message="《渠道》插件当前处于禁用状态"
          description="请前往「插件管理」启用《渠道》后，Telegram 后台长轮询、Webhook 回调与 MCP 工具（channel_list / channel_send / channel_history）才会生效。"
        />
      )}

      {overview && !overview.magpie_enabled && (
        <MagpieRequiredBanner
          featureName="渠道 AI 自动回复与摘要"
          description="自有 IM 渠道的消息收发可独立运行，但「接入 Magpie AI 自动回复」与 AI 摘要需要开启 Magpie 网关。"
          onEnabled={loadOverview}
        />
      )}

      <Card size="small">
        <Tabs
          activeKey={activeTab}
          onChange={setActiveTab}
          tabBarExtraContent={
            <Space>
              <Button
                icon={<ReloadOutlined />}
                loading={loading || marketLoading}
                onClick={() => {
                  void loadOverview();
                  if (activeTab === 'magpie') void loadMarket();
                }}
              >
                刷新
              </Button>
              {activeTab === 'native' && (
                <Button type="primary" icon={<PlusOutlined />} onClick={() => openCreate('telegram')}>
                  新建渠道
                </Button>
              )}
              {activeTab === 'magpie' && (
                <Button
                  type="primary"
                  icon={<AppstoreAddOutlined />}
                  onClick={() => setManualInstallOpen(true)}
                >
                  手动安装 Magpie 插件
                </Button>
              )}
            </Space>
          }
          items={[
            {
              key: 'native',
              label: (
                <span>
                  <MessageOutlined /> 自有渠道 ({items.length})
                </span>
              ),
              children: (
                <div className="mb-stack-12">
                  <div className={styles.subtleToolbar}>
                    <span className="mb-text-xs mb-muted">快速添加原生渠道（OpenClaw 架构）：</span>
                    {ALL_KINDS.map((k) => (
                      <Button key={k} size="small" onClick={() => openCreate(k)}>
                        + {KIND_INFO[k].label}
                      </Button>
                    ))}
                  </div>

                  <FilterBar
                    searchValue={channelSearch}
                    searchPlaceholder="搜索渠道名称、平台或目标…"
                    onSearchChange={setChannelSearch}
                    chips={[
                      { key: 'all', label: '全部', count: items.length },
                      { key: 'enabled', label: '已启用', count: enabledChannelCount },
                      { key: 'auto_reply', label: '自动回复', count: autoReplyCount },
                      {
                        key: 'error',
                        label: '有异常',
                        count: items.filter((c) => Boolean(c.last_error)).length,
                      },
                    ]}
                    activeChip={channelChip}
                    onChipChange={(k) =>
                      setChannelChip(k as 'all' | 'enabled' | 'auto_reply' | 'error')
                    }
                    hasActiveFilter={channelChip !== 'all' || Boolean(channelSearch.trim())}
                    onClear={() => {
                      setChannelChip('all');
                      setChannelSearch('');
                    }}
                    resultCount={filteredChannels.length}
                    resultUnit="个渠道"
                  />

                  <Table
                    rowKey="id"
                    size="small"
                    loading={loading}
                    dataSource={filteredChannels}
                    columns={channelColumns}
                    pagination={{ pageSize: 10, hideOnSinglePage: true }}
                    locale={{
                      emptyText: (
                        <EmptyState
                          title={items.length === 0 ? '暂无自有渠道' : '没有匹配的渠道'}
                          description={
                            items.length === 0
                              ? '点击上方平台按钮即可一键配置 Telegram / 飞书 / 钉钉 / 企微 / Discord / Slack / QQ。'
                              : '试试清空筛选条件或调整关键词。'
                          }
                        />
                      ),
                    }}
                  />
                </div>
              ),
            },
            {
              key: 'magpie',
              label: (
                <span>
                  <ApiOutlined /> Magpie 渠道插件 ({installedPlugins.length})
                </span>
              ),
              children: (
                <div className="mb-stack-16">
                  <Card
                    size="small"
                    title={`已安装的外部 Magpie 插件（在《渠道》内直接进入与设置 · ${installedPlugins.length}）`}
                  >
                    {installedPlugins.length === 0 ? (
                      <Empty
                        image={Empty.PRESENTED_IMAGE_SIMPLE}
                        description="尚未安装任何外部 Magpie 渠道插件，可在下方市场中一键搜索安装"
                      />
                    ) : (
                      <Row gutter={[12, 12]}>
                        {installedPlugins.map((p) => (
                          <Col xs={24} md={12} key={p.id}>
                            <Card size="small" hoverable>
                              <div className="mb-row-between">
                                <div className={styles.minW0}>
                                  <Space size={6} wrap>
                                    <Text strong>{p.name}</Text>
                                    <Tag color="purple">{p.kind}</Tag>
                                    <span className="mb-text-xs mb-muted">v{p.version}</span>
                                  </Space>
                                  <div className={`mb-text-xs mb-muted ${styles.mt4}`}>
                                    {p.summary_zh || p.description || p.spec}
                                  </div>
                                </div>
                                <Switch
                                  size="small"
                                  checked={p.enabled}
                                  onChange={(checked) => handleTogglePlugin(p, checked)}
                                />
                              </div>
                              <Space size={6} className={styles.mt8} wrap>
                                {p.page_url && renderSandboxFrame && (
                                  <Button
                                    size="small"
                                    icon={<EnterOutlined />}
                                    disabled={!p.enabled}
                                    onClick={() => setEnteredPlugin(p)}
                                  >
                                    进入
                                  </Button>
                                )}
                                <Button
                                  size="small"
                                  icon={<SettingOutlined />}
                                  onClick={() => openPluginOptions(p)}
                                >
                                  设置
                                </Button>
                                <Popconfirm
                                  title={`确认卸载插件「${p.name}」？`}
                                  okText="卸载"
                                  cancelText="取消"
                                  okButtonProps={{ danger: true }}
                                  onConfirm={() => handleRemovePlugin(p)}
                                >
                                  <Button size="small" danger icon={<DeleteOutlined />}>
                                    卸载
                                  </Button>
                                </Popconfirm>
                              </Space>
                            </Card>
                          </Col>
                        ))}
                      </Row>
                    )}
                  </Card>

                  <Card
                    size="small"
                    title={
                      <Space>
                        <span>Magpie 市场渠道插件发现</span>
                        {market?.source && <Tag color="blue">{market.source}</Tag>}
                      </Space>
                    }
                    extra={
                      <Space>
                        <Switch
                          size="small"
                          checked={onlyChannelPlugins}
                          onChange={setOnlyChannelPlugins}
                          checkedChildren="仅渠道/IM"
                          unCheckedChildren="全部市场"
                        />
                        <Input
                          size="small"
                          allowClear
                          prefix={<SearchOutlined />}
                          placeholder="搜索飞书 / chat / telegram..."
                          className={styles.w220}
                          value={marketQuery}
                          onChange={(e) => setMarketQuery(e.target.value)}
                        />
                      </Space>
                    }
                  >
                    {filteredMarketItems.length === 0 ? (
                      <Empty
                        image={Empty.PRESENTED_IMAGE_SIMPLE}
                        description="未匹配到插件，可关闭「仅渠道/IM」搜索全部 Magpie 插件或点击右上角手动安装"
                      />
                    ) : (
                      <Row gutter={[12, 12]}>
                        {filteredMarketItems.map((it) => {
                          const matchedInstalled = installedPlugins.find((p) => p.spec === it.spec);
                          return (
                            <Col xs={24} md={12} key={it.spec}>
                              <Card size="small">
                                <Space size={6} wrap>
                                  <Text strong>{it.name}</Text>
                                  <Tag>{it.kind}</Tag>
                                  {it.official && <Tag color="blue">官方</Tag>}
                                </Space>
                                <div className={`mb-text-xs mb-muted ${styles.marketSummary}`}>
                                  {it.summary_zh || it.description}
                                </div>
                                <div className={`mb-row-between ${styles.mt8}`}>
                                  <span className="mb-text-xs mb-muted">{it.spec}</span>
                                  {matchedInstalled ? (
                                    <Space size={4}>
                                      {matchedInstalled.page_url && renderSandboxFrame && (
                                        <Button
                                          size="small"
                                          icon={<EnterOutlined />}
                                          onClick={() => setEnteredPlugin(matchedInstalled)}
                                        >
                                          进入
                                        </Button>
                                      )}
                                      <Button
                                        size="small"
                                        icon={<SettingOutlined />}
                                        onClick={() => openPluginOptions(matchedInstalled)}
                                      >
                                        设置
                                      </Button>
                                    </Space>
                                  ) : (
                                    <Button
                                      size="small"
                                      icon={<CloudDownloadOutlined />}
                                      loading={installingSpec === it.spec}
                                      onClick={() => handleInstallPlugin(it.spec)}
                                    >
                                      安装
                                    </Button>
                                  )}
                                </div>
                              </Card>
                            </Col>
                          );
                        })}
                      </Row>
                    )}
                  </Card>
                </div>
              ),
            },
            {
              key: 'messages',
              label: (
                <span>
                  <HistoryOutlined /> 消息日志 ({messages.length})
                </span>
              ),
              children: (
                <div className="mb-stack-12">
                  <div className="mb-row-between">
                    <Space>
                      <Text type="secondary">按渠道筛选：</Text>
                      <Select
                        className={styles.w220}
                        value={msgChannelFilter}
                        onChange={setMsgChannelFilter}
                        options={[
                          { value: 'all', label: '全部渠道' },
                          ...items.map((c) => ({ value: c.id, label: c.name })),
                        ]}
                      />
                    </Space>
                    <Popconfirm
                      title="确认清空当前筛选范围的消息日志？"
                      okText="清空"
                      cancelText="取消"
                      okButtonProps={{ danger: true }}
                      onConfirm={handleClearMessages}
                    >
                      <Button danger size="small" icon={<DeleteOutlined />}>
                        清空日志
                      </Button>
                    </Popconfirm>
                  </div>
                  <FilterBar
                    searchValue={msgSearch}
                    searchPlaceholder="搜索消息内容、发送者或会话 ID…"
                    onSearchChange={setMsgSearch}
                    chips={[
                      { key: 'all', label: '全部', count: filteredMessages.length },
                      {
                        key: 'inbound',
                        label: '入站',
                        count: filteredMessages.filter((m) => m.direction === 'inbound').length,
                      },
                      {
                        key: 'outbound',
                        label: '出站',
                        count: filteredMessages.filter((m) => m.direction === 'outbound').length,
                      },
                      {
                        key: 'failed',
                        label: '失败',
                        count: filteredMessages.filter(
                          (m) => m.status !== 'ok' || Boolean(m.error_message)
                        ).length,
                      },
                    ]}
                    activeChip={msgDirChip}
                    onChipChange={(k) =>
                      setMsgDirChip(k as 'all' | 'inbound' | 'outbound' | 'failed')
                    }
                    hasActiveFilter={msgDirChip !== 'all' || Boolean(msgSearch.trim())}
                    onClear={() => {
                      setMsgDirChip('all');
                      setMsgSearch('');
                    }}
                    resultCount={displayedMessages.length}
                    resultUnit="条记录"
                  />
                  <Table
                    rowKey="id"
                    size="small"
                    dataSource={displayedMessages}
                    columns={messageColumns}
                    pagination={{ pageSize: 15 }}
                    locale={{
                      emptyText: (
                        <EmptyState
                          title="暂无匹配的消息记录"
                          description="渠道收发消息或发送测试消息后会实时记录于此。"
                        />
                      ),
                    }}
                  />
                </div>
              ),
            },
          ]}
        />
      </Card>

      {/* Create / Edit Native Channel Modal */}
      <Modal
        title={editingId ? '编辑渠道' : '新建自有渠道'}
        open={editOpen}
        onCancel={() => setEditOpen(false)}
        onOk={handleSaveChannel}
        confirmLoading={saving}
        okText="保存"
        cancelText="取消"
        width={680}
      >
        <div className="mb-stack-12">
          <Alert type="info" showIcon message={KIND_INFO[form.kind]?.hint} />

          {editingId && (
            <div className={wbStyles.previewPillBox}>
              <span className="mb-text-xs mb-muted">入站 Webhook 回调地址：</span>
              <CopyText
                text={`${(overview?.public_origin || window.location.origin).replace(/\/$/, '')}/api/channels/webhook/${editingId}`}
                mono
              />
            </div>
          )}

          <Row gutter={12}>
            <Col span={12}>
              <span className="mb-text-xs mb-muted">渠道名称 *</span>
              <Input
                value={form.name}
                onChange={(e) => setForm((f) => ({ ...f, name: e.target.value }))}
              />
            </Col>
            <Col span={8}>
              <span className="mb-text-xs mb-muted">平台类型</span>
              <Select
                className={styles.fullWidth}
                value={form.kind}
                onChange={(v: ChannelKind) => setForm((f) => ({ ...f, kind: v }))}
                options={ALL_KINDS.map((k) => ({ value: k, label: KIND_INFO[k].label }))}
              />
            </Col>
            <Col span={4}>
              <span className="mb-text-xs mb-muted">启用</span>
              <div className={styles.mt4}>
                <Switch
                  checked={form.enabled}
                  onChange={(checked) => setForm((f) => ({ ...f, enabled: checked }))}
                />
              </div>
            </Col>
          </Row>

          {(form.kind === 'telegram' || form.kind === 'discord' || form.kind === 'slack') && (
            <div>
              <span className="mb-text-xs mb-muted">
                Bot Token {form.has_bot_token ? '（已加密保存）' : ''}
              </span>
              <Input.Password
                placeholder={form.has_bot_token ? '留空保持原 Token 不变' : '请输入 Bot Token'}
                value={form.bot_token}
                onChange={(e) => setForm((f) => ({ ...f, bot_token: e.target.value }))}
              />
            </div>
          )}

          {form.kind !== 'telegram' && (
            <div>
              <span className="mb-text-xs mb-muted">
                {form.kind === 'qq_onebot'
                  ? 'OneBot 11 HTTP API 基址 (如 http://127.0.0.1:3000)'
                  : 'Webhook URL（自定义机器人或 Incoming Webhook）'}
              </span>
              <Input
                placeholder={
                  form.kind === 'qq_onebot'
                    ? 'http://127.0.0.1:3000'
                    : 'https://...'
                }
                value={form.webhook_url}
                onChange={(e) => setForm((f) => ({ ...f, webhook_url: e.target.value }))}
              />
            </div>
          )}

          {(form.kind === 'feishu' || form.kind === 'dingtalk' || form.kind === 'qq_onebot') && (
            <Row gutter={12}>
              {(form.kind === 'feishu' || form.kind === 'dingtalk') && (
                <Col span={12}>
                  <span className="mb-text-xs mb-muted">
                    {form.kind === 'dingtalk'
                      ? 'Client ID / AppKey（Stream 长连接必填）'
                      : 'App ID（长连接或应用 API 必填）'}
                  </span>
                  <Input
                    placeholder={form.kind === 'dingtalk' ? 'dingxxxxxxxx' : 'cli_xxxxxxxx'}
                    value={form.app_id}
                    onChange={(e) => setForm((f) => ({ ...f, app_id: e.target.value }))}
                  />
                </Col>
              )}
              <Col span={form.kind === 'feishu' || form.kind === 'dingtalk' ? 12 : 24}>
                <span className="mb-text-xs mb-muted">
                  {form.kind === 'dingtalk'
                    ? 'Client Secret / 加签密钥 (SEC...)'
                    : form.kind === 'qq_onebot'
                      ? 'OneBot Access Token（可选）'
                      : 'App Secret / Webhook 签名密钥'}{' '}
                  {form.has_app_secret ? '（已加密保存）' : ''}
                </span>
                <Input.Password
                  placeholder={form.has_app_secret ? '留空保持不变' : '请输入密钥'}
                  value={form.app_secret}
                  onChange={(e) => setForm((f) => ({ ...f, app_secret: e.target.value }))}
                />
              </Col>
            </Row>
          )}

          <Row gutter={12}>
            <Col span={12}>
              <span className="mb-text-xs mb-muted">
                默认发送目标 (chat_id / channel_id / group:群号 / private:QQ号)
              </span>
              <Input
                placeholder={
                  form.kind === 'qq_onebot' ? 'group:123456 或 private:10001' : '留空则发送时指定'
                }
                value={form.default_target}
                onChange={(e) => setForm((f) => ({ ...f, default_target: e.target.value }))}
              />
            </Col>
            <Col span={12}>
              <span className="mb-text-xs mb-muted">
                入站回调校验 Token (verify_token，可选)
              </span>
              <Input
                placeholder="用于校验 /api/channels/webhook/{id} 请求"
                value={form.verify_token}
                onChange={(e) => setForm((f) => ({ ...f, verify_token: e.target.value }))}
              />
            </Col>
          </Row>

          <Row gutter={12}>
            <Col span={10}>
              <span className="mb-text-xs mb-muted">
                入站访问控制（OpenClaw 安全策略）
              </span>
              <Select
                className={styles.fullWidth}
                value={form.access_mode}
                onChange={(v: ChannelAccessMode) => setForm((f) => ({ ...f, access_mode: v }))}
                options={[
                  { value: 'allowlist', label: '白名单模式（推荐，默认拒收未知发送者）' },
                  { value: 'open', label: '开放模式（允许所有消息触发）' },
                  { value: 'outbound_only', label: '仅主动外发（忽略所有入站消息）' },
                ]}
              />
            </Col>
            <Col span={7}>
              <span className="mb-text-xs mb-muted">接入 Magpie AI 自动回复</span>
              <div className={styles.mt4}>
                <Switch
                  checked={form.auto_reply}
                  onChange={(checked) => setForm((f) => ({ ...f, auto_reply: checked }))}
                />
              </div>
            </Col>
            {(form.kind === 'telegram' || form.kind === 'feishu' || form.kind === 'dingtalk') && (
              <Col span={7}>
                <span className="mb-text-xs mb-muted">
                  {form.kind === 'telegram'
                    ? '后台长轮询 (getUpdates)'
                    : '免公网长连接 (WebSocket)'}
                </span>
                <div className={styles.mt4}>
                  <Switch
                    checked={form.poll_enabled}
                    onChange={(checked) => setForm((f) => ({ ...f, poll_enabled: checked }))}
                  />
                </div>
              </Col>
            )}
          </Row>

          <div>
            <span className="mb-text-xs mb-muted">
              自动推送订阅事件（留空默认接收全部系统广播，选「关闭自动广播」可静默）
            </span>
            <Select
              mode="multiple"
              allowClear
              className={styles.fullWidth}
              placeholder="默认接收全部：异步提问、远程审批、Bot 熔断、Worker 汇报、隧道告警"
              value={form.notify_events}
              onChange={(vals: string[]) => {
                const next = vals.includes('none')
                  ? form.notify_events.includes('none')
                    ? vals.filter((v) => v !== 'none')
                    : ['none']
                  : vals;
                setForm((f) => ({ ...f, notify_events: next }));
              }}
              options={[
                { value: 'ask_user', label: '异步提问卡片 (ask_user)' },
                { value: 'approval', label: '远程一次性审批 (approval)' },
                { value: 'bot_alert', label: 'Bot 工厂熔断告警 (bot_alert)' },
                { value: 'cli_worker', label: 'CLI Worker 完工汇报 (cli_worker)' },
                { value: 'tunnel', label: '公网隧道断线/自愈 (tunnel)' },
                { value: 'none', label: '关闭自动广播 (仅手动发信/入站回复)' },
              ]}
            />
          </div>

          {form.access_mode === 'allowlist' && (
            <div>
              <span className="mb-text-xs mb-muted">
                允许的发送者 / 会话 ID 白名单（逗号或换行分隔，如 Telegram user_id、飞书 open_id、QQ 号）
              </span>
              <Input
                placeholder="例如: 123456789, ou_xxxxx"
                value={form.allowed_senders_text}
                onChange={(e) => setForm((f) => ({ ...f, allowed_senders_text: e.target.value }))}
              />
            </div>
          )}

          {form.auto_reply && form.access_mode !== 'outbound_only' && (
            <>
              {overview && !overview.magpie_enabled && (
                <MagpieRequiredBanner
                  compact
                  featureName="AI 自动回复"
                  onEnabled={loadOverview}
                />
              )}
              <Row gutter={12}>
                <Col span={10}>
                  <span className="mb-text-xs mb-muted">AI 模型（留空用 Magpie 默认）</span>
                  <Input
                    placeholder={overview?.magpie_default_model || '默认模型'}
                    value={form.model}
                    onChange={(e) => setForm((f) => ({ ...f, model: e.target.value }))}
                  />
                </Col>
                <Col span={14}>
                  <span className="mb-text-xs mb-muted">渠道人设 / System Prompt（可选）</span>
                  <Input
                    placeholder="留空使用默认个人 AI 助手提示词"
                    value={form.system_prompt}
                    onChange={(e) => setForm((f) => ({ ...f, system_prompt: e.target.value }))}
                  />
                </Col>
              </Row>
            </>
          )}
        </div>
      </Modal>

      <ChannelSecondaryModals
        sendTargetChannel={sendTargetChannel}
        sendOverrideTarget={sendOverrideTarget}
        sendText={sendText}
        sending={sending}
        onCloseSend={() => setSendTargetChannel(null)}
        onChangeSendOverrideTarget={setSendOverrideTarget}
        onChangeSendText={setSendText}
        onSendTest={() => void handleSendTest()}
        manualInstallOpen={manualInstallOpen}
        manualSpec={manualSpec}
        installingSpec={installingSpec}
        onCloseManualInstall={() => setManualInstallOpen(false)}
        onChangeManualSpec={setManualSpec}
        onInstallPlugin={(spec) => void handleInstallPlugin(spec)}
        optionsPlugin={optionsPlugin}
        optionsText={optionsText}
        optionsJsonValid={optionsJsonValid}
        savingOptions={savingOptions}
        onCloseOptions={() => setOptionsPlugin(null)}
        onChangeOptionsText={setOptionsText}
        onSavePluginOptions={() => void handleSavePluginOptions()}
      />
    </div>
  );
}
