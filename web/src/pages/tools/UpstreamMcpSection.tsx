import { useCallback, useEffect, useState } from 'react';
import {
  Button,
  Collapse,
  Form,
  Input,
  InputNumber,
  Modal,
  Popconfirm,
  Segmented,
  Select,
  Switch,
  Tooltip,
  message,
} from 'antd';
import {
  DeleteOutlined,
  EditOutlined,
  PlusOutlined,
  ReloadOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import {
  PolicyProfile,
  UpstreamMcpItem,
  UpstreamPolicyMode,
  UpstreamPolicyRule,
  apiFetch,
} from '../../api';
import { EmptyState, Section, StatusChip } from '../../components/ui';
import { readFoldPref, sliceWithThreshold, writeFoldPref } from '../../utils/magpieUx';
import { getPolicyDisplayName } from '../../utils/terminology';
import styles from './tools.module.css';

export interface UpstreamMcpSectionProps {
  policies?: PolicyProfile[];
  activePolicy: PolicyProfile;
  onSelectPolicy?: (policyId: string) => void;
  onUpdatePolicy: (updater: (p: PolicyProfile) => PolicyProfile) => void;
}

const UPSTREAM_MODE_OPTIONS: { value: UpstreamPolicyMode; label: string }[] = [
  { value: 'deny_all', label: '全部禁止调用（最安全）' },
  { value: 'readonly_only', label: '仅放行只读工具' },
  { value: 'allowlist', label: '仅放行我勾选的白名单工具' },
  { value: 'allow_all', label: '全部放行（黑名单除外，仍受总开关约束）' },
];

export function UpstreamMcpSection({
  policies = [],
  activePolicy,
  onSelectPolicy,
  onUpdatePolicy,
}: UpstreamMcpSectionProps) {
  const [upstreams, setUpstreams] = useState<UpstreamMcpItem[]>([]);
  const [refreshingId, setRefreshingId] = useState<string | null>(null);
  const [modalOpen, setModalOpen] = useState(false);
  const [editing, setEditing] = useState<UpstreamMcpItem | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [disabledFoldOpen, setDisabledFoldOpen] = useState<boolean>(() =>
    readFoldPref('upstreams-disabled', false)
  );
  const [expandedToolsById, setExpandedToolsById] = useState<Record<string, boolean>>({});
  const [modalAdvOpen, setModalAdvOpen] = useState(false);
  const [form] = Form.useForm();
  const transportWatch = Form.useWatch('transport', form) || 'http';
  const timeoutWatch = Form.useWatch('timeout_secs', form);
  const idWatch = Form.useWatch('id', form);
  const hasNonDefaultModalAdv =
    (typeof timeoutWatch === 'number' && timeoutWatch !== 30) ||
    (!editing && Boolean(idWatch && String(idWatch).trim()));

  const loadUpstreams = useCallback(async () => {
    try {
      const list = await apiFetch<UpstreamMcpItem[]>('/api/admin/upstreams');
      setUpstreams(list);
    } catch (e: unknown) {
      message.error(`加载外部 MCP 失败：${e instanceof Error ? e.message : '未知错误'}`);
    }
  }, []);

  useEffect(() => {
    void loadUpstreams();
  }, [loadUpstreams]);

  const openCreateModal = (preset?: 'freefall') => {
    setEditing(null);
    form.resetFields();
    if (preset === 'freefall') {
      form.setFieldsValue({
        id: 'freefall',
        name: 'Freefall 桌面代理',
        tool_prefix: 'freefall',
        transport: 'http',
        url: 'http://127.0.0.1:8766/mcp',
        auth_token: '',
        timeout_secs: 30,
        enabled: true,
      });
    } else {
      form.setFieldsValue({
        transport: 'http',
        timeout_secs: 30,
        enabled: true,
      });
    }
    setModalAdvOpen(false);
    setModalOpen(true);
  };

  const openEditModal = (u: UpstreamMcpItem) => {
    setEditing(u);
    form.setFieldsValue({
      id: u.id,
      name: u.name,
      tool_prefix: u.tool_prefix,
      transport: u.transport,
      url: u.url || '',
      auth_token: '',
      clear_auth_token: false,
      command: u.command || '',
      args_text: (u.args || []).join(' '),
      sandbox_mode: u.sandbox_mode ?? 'inherit',
      sandbox_allowed_domains: u.sandbox_allowed_domains || [],
      timeout_secs: u.timeout_secs || 30,
      enabled: u.enabled,
    });
    setModalAdvOpen((u.timeout_secs || 30) !== 30);
    setModalOpen(true);
  };

  const handleSaveModal = async () => {
    try {
      const vals = await form.validateFields();
      setSubmitting(true);
      const args = String(vals.args_text || '')
        .trim()
        .split(/\s+/)
        .filter((s: string) => s.length > 0);

      const payload: Record<string, unknown> = {
        id: vals.id,
        name: vals.name,
        tool_prefix: vals.tool_prefix,
        transport: vals.transport,
        url: vals.transport === 'http' ? vals.url : undefined,
        auth_token: vals.transport === 'http' && vals.auth_token ? vals.auth_token : undefined,
        clear_auth_token: !!vals.clear_auth_token,
        command: vals.transport === 'stdio' ? vals.command : undefined,
        args: vals.transport === 'stdio' ? args : [],
        sandbox_mode:
          vals.transport === 'stdio' && vals.sandbox_mode && vals.sandbox_mode !== 'inherit'
            ? vals.sandbox_mode
            : null,
        sandbox_allowed_domains:
          vals.transport === 'stdio' ? vals.sandbox_allowed_domains || [] : [],
        timeout_secs: vals.timeout_secs || 30,
        enabled: vals.enabled !== false,
      };

      if (editing) {
        await apiFetch(`/api/admin/upstreams/${encodeURIComponent(editing.id)}`, {
          method: 'PUT',
          body: JSON.stringify(payload),
        });
        message.success(`已更新外部 MCP「${vals.name}」`);
      } else {
        await apiFetch('/api/admin/upstreams', {
          method: 'POST',
          body: JSON.stringify(payload),
        });
        message.success(`已添加外部 MCP「${vals.name}」`);
      }
      setModalOpen(false);
      await loadUpstreams();
    } catch (e: unknown) {
      if (e && typeof e === 'object' && 'errorFields' in e) {
        const fields = (e as { errorFields?: { name?: (string | number)[] }[] }).errorFields || [];
        if (fields.some((f) => f.name?.includes('timeout_secs') || f.name?.includes('id'))) {
          setModalAdvOpen(true);
        }
        return;
      }
      message.error(e instanceof Error ? e.message : '保存失败');
    } finally {
      setSubmitting(false);
    }
  };

  const handleRefresh = async (id: string) => {
    setRefreshingId(id);
    try {
      const res = await apiFetch<{ ok: boolean; upstream: UpstreamMcpItem }>(
        `/api/admin/upstreams/${encodeURIComponent(id)}/refresh`,
        { method: 'POST' }
      );
      message.success(`连接成功，已发现 ${res.upstream.runtime.tools.length} 个工具`);
      await loadUpstreams();
    } catch (e: unknown) {
      message.warning(`探测失败：${e instanceof Error ? e.message : '未知错误'}`);
      await loadUpstreams();
    } finally {
      setRefreshingId(null);
    }
  };

  const handleDelete = async (id: string) => {
    try {
      await apiFetch(`/api/admin/upstreams/${encodeURIComponent(id)}`, { method: 'DELETE' });
      message.success(`已删除外部 MCP「${id}」`);
      await loadUpstreams();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '删除失败');
    }
  };

  const defaultMode: UpstreamPolicyMode = activePolicy.default_upstream_mode || 'deny_all';
  const rules = activePolicy.upstream_rules || {};
  const activePolicyLabel = getPolicyDisplayName(activePolicy.id, activePolicy.name);

  const updateUpstreamRule = (upstreamId: string, patch: Partial<UpstreamPolicyRule>) => {
    onUpdatePolicy((p) => {
      const prevRules = p.upstream_rules || {};
      const cur: UpstreamPolicyRule = prevRules[upstreamId] || {
        mode: p.default_upstream_mode || 'deny_all',
        allowed_tools: [],
        denied_tools: [],
      };
      return {
        ...p,
        upstream_rules: {
          ...prevRules,
          [upstreamId]: { ...cur, ...patch },
        },
      };
    });
  };

  const renderStatusChip = (status: string, latency?: number | null) => {
    if (status === 'connected') {
      return (
        <StatusChip tone="success" dot>
          已连接{latency != null ? ` (${latency}ms)` : ''}
        </StatusChip>
      );
    }
    if (status === 'error') {
      return (
        <StatusChip tone="danger" dot>
          连接异常
        </StatusChip>
      );
    }
    if (status === 'disabled') {
      return <StatusChip tone="neutral">已停用</StatusChip>;
    }
    return <StatusChip tone="neutral">未探测</StatusChip>;
  };

  const activeUpstreams = upstreams.filter(
    (u) => u.enabled || Boolean(u.runtime.last_error) || u.runtime.status === 'error'
  );
  const disabledUpstreams = upstreams.filter(
    (u) => !u.enabled && !u.runtime.last_error && u.runtime.status !== 'error'
  );

  const renderUpstreamCard = (u: UpstreamMcpItem) => {
    const rule: UpstreamPolicyRule = rules[u.id] || {
      mode: defaultMode,
      allowed_tools: [],
      denied_tools: [],
    };
    const discoveredToolOptions = u.runtime.tools.map((t) => ({
      label: `${t.name}${t.read_only_hint ? ' [只读]' : ' [可写]'}`,
      value: t.name,
    }));
    const toolsExpanded = Boolean(expandedToolsById[u.id]);
    const { visible: visibleTools, hiddenCount: hiddenToolsCount, isTruncated: toolsTruncated } =
      sliceWithThreshold(u.runtime.tools, toolsExpanded);

    return (
      <div key={u.id} className={styles.upstreamCard}>
        <div className="mb-row-between">
          <div className="mb-row-wrap">
            <span className="mb-text-md mb-fw-600">{u.name}</span>
            <StatusChip tone="neutral">{u.tool_prefix}__*</StatusChip>
            <StatusChip tone="accent">{u.transport.toUpperCase()}</StatusChip>
            {renderStatusChip(u.runtime.status, u.runtime.latency_ms)}
            <span className="mb-mono mb-text-xs mb-muted">
              {u.transport === 'http'
                ? u.url
                : `${u.command || ''} ${(u.args || []).join(' ')}`.trim()}
            </span>
          </div>
          <div className="mb-row">
            <Tooltip title="立即连接探测并拉取该服务的工具清单">
              <Button
                size="small"
                icon={<ReloadOutlined />}
                loading={refreshingId === u.id}
                onClick={() => void handleRefresh(u.id)}
              >
                探测工具
              </Button>
            </Tooltip>
            <Button size="small" icon={<EditOutlined />} onClick={() => openEditModal(u)}>
              编辑
            </Button>
            <Popconfirm
              title={`确认删除外部 MCP「${u.name}」？`}
              okText="确认删除"
              okButtonProps={{ danger: true }}
              cancelText="取消"
              onConfirm={() => void handleDelete(u.id)}
            >
              <Button
                size="small"
                danger
                aria-label={`删除外部 MCP：${u.name}`}
                icon={<DeleteOutlined />}
              />
            </Popconfirm>
          </div>
        </div>

        {u.runtime.last_error && (
          <div className="mb-text-xs mb-danger">最近错误：{u.runtime.last_error}</div>
        )}

        {u.runtime.tools.length > 0 && (
          <div className="mb-row-wrap">
            <span className="mb-text-xs mb-muted">
              已发现 {u.runtime.tools.length} 个工具：
            </span>
            {visibleTools.map((t) => (
              <Tooltip key={t.name} title={t.description || t.prefixed_name}>
                <span>
                  <StatusChip tone={t.read_only_hint ? 'neutral' : 'warning'}>
                    {t.name}
                  </StatusChip>
                </span>
              </Tooltip>
            ))}
            {u.runtime.tools.length > 7 && (
              <Button
                size="small"
                type="link"
                onClick={() =>
                  setExpandedToolsById((prev) => ({ ...prev, [u.id]: !prev[u.id] }))
                }
              >
                {toolsTruncated ? `展开其余 ${hiddenToolsCount} 个` : '收起'}
              </Button>
            )}
          </div>
        )}

        <div className={styles.fieldGrid3}>
          <div>
            <div className={styles.fieldLabel}>「{activePolicyLabel}」方案对该服务的放行规则</div>
            <Select
              size="small"
              className="mb-w-full"
              value={rule.mode}
              options={UPSTREAM_MODE_OPTIONS}
              onChange={(val: UpstreamPolicyMode) =>
                updateUpstreamRule(u.id, { mode: val })
              }
            />
          </div>
          <div>
            <div className={styles.fieldLabel}>允许调用的白名单工具（按白名单模式时生效）</div>
            <Select
              size="small"
              mode="tags"
              className="mb-w-full"
              disabled={rule.mode !== 'allowlist'}
              value={rule.allowed_tools}
              options={discoveredToolOptions}
              placeholder="点击选择允许调用的工具"
              onChange={(vals) => updateUpstreamRule(u.id, { allowed_tools: vals })}
            />
          </div>
          <div>
            <div className={styles.fieldLabel}>永远禁止的黑名单工具（优先级最高）</div>
            <Select
              size="small"
              mode="tags"
              className="mb-w-full"
              value={rule.denied_tools}
              options={discoveredToolOptions}
              placeholder="例如高危删除或写操作工具"
              onChange={(vals) => updateUpstreamRule(u.id, { denied_tools: vals })}
            />
          </div>
        </div>
      </div>
    );
  };

  return (
    <Section
      title="接入外部 MCP 工具服务"
      description="把其他 HTTP 或本地命令行 MCP 服务聚合进来，让 AI 通过同一个入口调用，并统一接受本后台的权限方案、自动打码与审计记录保护。"
      actions={
        <div className="mb-row-wrap">
          <StatusChip tone="neutral">{upstreams.length} 个服务</StatusChip>
          <Button
            size="small"
            icon={<ThunderboltOutlined />}
            onClick={() => openCreateModal('freefall')}
          >
            快速接入 Freefall
          </Button>
          <Button size="small" type="primary" icon={<PlusOutlined />} onClick={() => openCreateModal()}>
            添加外部 MCP
          </Button>
        </div>
      }
    >
      <div className="mb-stack-16">
        <div className={styles.schemeSwitchStrip}>
          <div className="mb-stack-4">
            <span className="mb-text-sm mb-fw-600">
              正在设置哪个权限方案对外部 MCP 的放行权限？
            </span>
            <span className="mb-text-xs mb-muted">
              切换右侧方案可分别为「只看 / 可修改 / 完全控制」设置不同的外部工具放行级别。
            </span>
          </div>
          {policies.length > 1 && onSelectPolicy && (
            <Segmented
              value={activePolicy.id}
              options={policies.map((p) => ({
                value: p.id,
                label: getPolicyDisplayName(p.id, p.name),
              }))}
              onChange={(val) => onSelectPolicy(String(val))}
            />
          )}
        </div>

        <div className={styles.guardPanel}>
          <div className={styles.fieldGrid2}>
            <div>
              <div className="mb-text-sm mb-fw-500">
                「{activePolicyLabel}」方案对新接入外部 MCP 的默认规则
              </div>
              <div className="mb-text-xs mb-muted">
                当下方某个外部 MCP 未单独定制规则时按此策略执行（修改后点底部「保存」生效）。
              </div>
            </div>
            <div>
              <Select
                className="mb-w-full"
                value={defaultMode}
                options={UPSTREAM_MODE_OPTIONS}
                onChange={(val: UpstreamPolicyMode) =>
                  onUpdatePolicy((p) => ({ ...p, default_upstream_mode: val }))
                }
              />
            </div>
          </div>

          {upstreams.length === 0 ? (
            <EmptyState
              title="尚未接入任何外部 MCP 服务"
              description="点击右上角「添加外部 MCP」即可挂载第三方工具服务，统一受权限方案与审计保护。"
              action={<Button onClick={() => openCreateModal()}>添加外部 MCP</Button>}
            />
          ) : (
            <div className="mb-stack-12">
              {activeUpstreams.map(renderUpstreamCard)}

              {disabledUpstreams.length > 0 && (
                <Collapse
                  size="small"
                  activeKey={disabledFoldOpen ? ['disabled'] : []}
                  onChange={(keys) => {
                    const next = Array.isArray(keys) ? keys.includes('disabled') : keys === 'disabled';
                    setDisabledFoldOpen(next);
                    writeFoldPref('upstreams-disabled', next);
                  }}
                  items={[
                    {
                      key: 'disabled',
                      label: `已停用的外部服务 (${disabledUpstreams.length})`,
                      children: (
                        <div className="mb-stack-12">
                          {disabledUpstreams.map(renderUpstreamCard)}
                        </div>
                      ),
                    },
                  ]}
                />
              )}
            </div>
          )}
        </div>
      </div>

      <Modal
        title={editing ? `编辑外部 MCP：${editing.name}` : '添加外部 MCP 服务'}
        open={modalOpen}
        onCancel={() => setModalOpen(false)}
        onOk={() => void handleSaveModal()}
        confirmLoading={submitting}
        okText="保存并探测"
        cancelText="取消"
        width={560}
      >
        <Form form={form} layout="vertical">
          <div className={styles.fieldGrid2}>
            <Form.Item
              name="name"
              label="服务名称"
              rules={[{ required: true, message: '请输入显示名称' }]}
            >
              <Input placeholder="例如 Freefall 桌面代理" />
            </Form.Item>
            <Form.Item
              name="tool_prefix"
              label="工具名前缀"
              tooltip="暴露给 AI 时显示为 前缀__工具名"
              rules={[{ required: true, message: '请输入英文前缀' }]}
            >
              <Input placeholder="例如 freefall" />
            </Form.Item>
          </div>

          <div className={styles.fieldGrid2}>
            <Form.Item name="transport" label="连接方式">
              <Select
                options={[
                  { value: 'http', label: '网址连接 (Streamable HTTP)' },
                  { value: 'stdio', label: '本机命令行程序 (Stdio)' },
                ]}
              />
            </Form.Item>
            <Form.Item name="enabled" label="立即启用" valuePropName="checked">
              <Switch />
            </Form.Item>
          </div>

          {transportWatch === 'http' ? (
            <>
              <Form.Item
                name="url"
                label="HTTP MCP 服务地址"
                rules={[{ required: true, message: '请输入 http:// 或 https:// 地址' }]}
              >
                <Input placeholder="http://127.0.0.1:8766/mcp" />
              </Form.Item>
              <Form.Item
                name="auth_token"
                label={
                  editing?.has_auth_token
                    ? `访问密钥 Bearer Token（已配置 ${editing.auth_token_preview}，留空保持不变）`
                    : '访问密钥 Bearer Token（可选）'
                }
              >
                <Input.Password placeholder="无密钥请留空" />
              </Form.Item>
              {editing?.has_auth_token && (
                <Form.Item name="clear_auth_token" valuePropName="checked">
                  <Switch checkedChildren="清除原密钥" unCheckedChildren="保留原密钥" />
                </Form.Item>
              )}
            </>
          ) : (
            <>
              <Form.Item
                name="command"
                label="启动命令"
                rules={[{ required: true, message: '请输入命令，如 npx 或 uvx' }]}
              >
                <Input placeholder="例如 npx" />
              </Form.Item>
              <Form.Item name="args_text" label="启动参数（空格分隔）">
                <Input placeholder="例如 -y @modelcontextprotocol/server-memory" />
              </Form.Item>
              <div className={styles.fieldGrid2}>
                <Form.Item name="sandbox_mode" label="沙箱隔离模式" initialValue="inherit">
                  <Select
                    popupMatchSelectWidth={false}
                    options={[
                      { value: 'inherit', label: '跟随全局沙箱设置' },
                      { value: 'off', label: '关闭沙箱' },
                      { value: 'auto', label: '自动匹配（Seatbelt / bwrap / 代理）' },
                      { value: 'native', label: '原生强制（Seatbelt / bwrap）' },
                      { value: 'srt', label: '外部 srt CLI' },
                    ]}
                  />
                </Form.Item>
                <Form.Item name="sandbox_allowed_domains" label="额外允许联网的域名（可选）">
                  <Select
                    mode="tags"
                    open={false}
                    suffixIcon={null}
                    placeholder="如 api.github.com"
                  />
                </Form.Item>
              </div>
            </>
          )}

          <Collapse
            size="small"
            activeKey={modalAdvOpen || hasNonDefaultModalAdv ? ['adv'] : []}
            onChange={(keys) =>
              setModalAdvOpen(Array.isArray(keys) ? keys.includes('adv') : keys === 'adv')
            }
            items={[
              {
                key: 'adv',
                label: '高级选项（自定义标识 ID 与请求超时）',
                children: (
                  <div className={styles.fieldGrid2}>
                    {!editing && (
                      <Form.Item name="id" label="唯一 ID（留空自动生成）">
                        <Input placeholder="例如 freefall" />
                      </Form.Item>
                    )}
                    <Form.Item name="timeout_secs" label="单次请求超时 (秒)">
                      <InputNumber min={5} max={180} className="mb-w-full" />
                    </Form.Item>
                  </div>
                ),
              },
            ]}
          />
        </Form>
      </Modal>
    </Section>
  );
}
