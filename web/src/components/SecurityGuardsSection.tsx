import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Button,
  Input,
  InputNumber,
  Modal,
  Popconfirm,
  Select,
  Switch,
  Tooltip,
  message,
} from 'antd';
import {
  CheckOutlined,
  CloseOutlined,
  EyeInvisibleOutlined,
  GlobalOutlined,
  LockOutlined,
  QuestionCircleOutlined,
  SafetyCertificateOutlined,
  SaveOutlined,
  SettingOutlined,
} from '@ant-design/icons';
import { apiFetch, SandboxMode } from '../api';
import styles from '../pages/tools/tools.module.css';
import { getToolMeta } from './ToolNameBadge';
import { Banner, Section, StatusChip } from './ui';

export interface OutboundProxyConfig {
  enabled: boolean;
  bind_port: number;
  allowed_domains: string[];
  denied_domains: string[];
  block_private_ips: boolean;
  ask_via_approval: boolean;
}

export interface SandboxConfig {
  protect_escape_paths: boolean;
  allow_git_config_write: boolean;
  extra_protected_paths: string[];
  structured_violation_feedback: boolean;
  mode: SandboxMode;
  apply_to_shell: boolean;
  apply_to_workers: boolean;
  apply_to_upstreams: boolean;
  srt_binary: string;
  deny_read_paths: string[];
  allow_write_extra: string[];
  outbound_proxy: OutboundProxyConfig;
}

export interface SandboxCapabilities {
  os: string;
  seatbelt_available: boolean;
  bwrap_available: boolean;
  srt_available: boolean;
  srt_binary: string;
  native_recommended: boolean;
  proxy_running: boolean;
  proxy_addr: string | null;
  notes: string;
}

export interface ProxyViolationEvent {
  timestamp: string;
  host: string;
  port: number;
  decision: string;
  reason: string;
}

export interface RedactionConfig {
  enabled: boolean;
  redact_secrets: boolean;
  redact_pii: boolean;
  custom_patterns: string[];
  allowlist: string[];
}

export interface ApprovalConfig {
  enabled: boolean;
  timeout_secs: number;
  require_approval_tools: string[];
  require_approval_keywords: string[];
  desktop_notify: boolean;
  webhook_url: string;
  notify_im?: boolean;
  allow_oneshot_whitelist_override?: boolean;
}

export interface PendingApprovalItem {
  id: string;
  token_name: string;
  client_ip: string;
  workspace: string;
  tool_name: string;
  args_summary: string;
  reason: string;
  created_at: string;
  expires_at: string;
}

interface GuardsResponse {
  redaction: RedactionConfig;
  approval: ApprovalConfig;
  sandbox?: SandboxConfig;
  sandbox_capabilities?: SandboxCapabilities;
  sandbox_proxy_events?: ProxyViolationEvent[];
  sandbox_session_domains?: string[];
  max_requests_per_minute: number;
  allowed_hosts?: string[];
  local_nic_ips?: string[];
  max_output_bytes?: number;
  desktop_blocked_window_keywords?: string[];
  pending_approvals: PendingApprovalItem[];
  session_approved: [string, string][];
}

interface GuardsEditableSnapshot {
  redaction: RedactionConfig;
  approval: ApprovalConfig;
  sandbox: SandboxConfig | null;
  maxRpm: number;
  allowedHosts: string[];
  maxOutputBytes: number;
  blockedWindowKeywords: string[];
}

const SUGGESTED_TOOLS = [
  'fs_delete',
  'shell_exec',
  'proc_start',
  'term_send',
  'desktop_input',
  'desktop_launch_app',
  'desktop_close_window',
  'sys_service_control',
  'fs_write',
  'fs_patch',
  'worktree_finish',
];

const QUICK_DANGER_KEYWORDS = [
  { kw: 'rm -rf', hint: '强制递归删除' },
  { kw: '--force', hint: 'Git 强推或强制覆盖' },
  { kw: 'publish', hint: '发布包到公网仓库' },
  { kw: 'drop ', hint: '数据库删表操作' },
  { kw: 'shutdown', hint: '关机或重启系统' },
];

const OUTPUT_KB_OPTIONS = [
  { value: 16384, label: '16 KB（极简省流量）' },
  { value: 32768, label: '32 KB（标准推荐）' },
  { value: 65536, label: '64 KB（适合读长日志）' },
  { value: 131072, label: '128 KB（大文件输出）' },
  { value: 262144, label: '256 KB' },
  { value: 524288, label: '512 KB（上限）' },
];

const RPM_PRESETS = [
  { value: 0, label: '0（不限速 · 默认）' },
  { value: 60, label: '60 次 / 分钟' },
  { value: 120, label: '120 次 / 分钟' },
  { value: 300, label: '300 次 / 分钟' },
];

type GuardModalKey = 'approval' | 'redaction' | 'sandbox' | 'network' | null;

export interface SecurityGuardsSaveBridge {
  save: () => Promise<boolean>;
  discard: () => void;
}

export interface SecurityGuardsSectionProps {
  unifiedSave?: boolean;
  onDirtyChange?: (dirty: boolean) => void;
  onPendingCountChange?: (count: number) => void;
  registerSaveBridge?: (bridge: SecurityGuardsSaveBridge | null) => void;
}

export function SecurityGuardsSection({
  unifiedSave = false,
  onDirtyChange,
  onPendingCountChange,
  registerSaveBridge,
}: SecurityGuardsSectionProps = {}) {
  const [redaction, setRedaction] = useState<RedactionConfig | null>(null);
  const [approval, setApproval] = useState<ApprovalConfig | null>(null);
  const [sandbox, setSandbox] = useState<SandboxConfig | null>(null);
  const [sandboxCaps, setSandboxCaps] = useState<SandboxCapabilities | null>(null);
  const [proxyEvents, setProxyEvents] = useState<ProxyViolationEvent[]>([]);
  const [maxRpm, setMaxRpm] = useState<number>(0);
  const [allowedHosts, setAllowedHosts] = useState<string[]>([]);
  const [localNicIps, setLocalNicIps] = useState<string[]>([]);
  const [maxOutputBytes, setMaxOutputBytes] = useState<number>(32768);
  const [blockedWindowKeywords, setBlockedWindowKeywords] = useState<string[]>([]);
  const [pending, setPending] = useState<PendingApprovalItem[]>([]);
  const [sessionApproved, setSessionApproved] = useState<[string, string][]>([]);
  const [originalSnapshot, setOriginalSnapshot] = useState<string>('');
  const [saving, setSaving] = useState(false);
  const [activeModal, setActiveModal] = useState<GuardModalKey>(null);

  const load = useCallback(async () => {
    try {
      const res = await apiFetch<GuardsResponse>('/api/admin/security/guards');
      const nextRedaction = res.redaction;
      const nextApproval: ApprovalConfig = {
        ...res.approval,
        desktop_notify: res.approval.desktop_notify ?? true,
        webhook_url: res.approval.webhook_url ?? '',
      };
      const nextSandbox = res.sandbox ?? null;
      const nextMaxRpm = res.max_requests_per_minute || 0;
      const nextAllowedHosts = res.allowed_hosts || [];
      const nextMaxOutputBytes = res.max_output_bytes || 32768;
      const nextBlockedWin = res.desktop_blocked_window_keywords || [];

      setRedaction(nextRedaction);
      setApproval(nextApproval);
      setSandbox(nextSandbox);
      if (res.sandbox_capabilities) {
        setSandboxCaps(res.sandbox_capabilities);
      }
      setProxyEvents(res.sandbox_proxy_events || []);
      setMaxRpm(nextMaxRpm);
      setAllowedHosts(nextAllowedHosts);
      setLocalNicIps(res.local_nic_ips || []);
      setMaxOutputBytes(nextMaxOutputBytes);
      setBlockedWindowKeywords(nextBlockedWin);
      const nextPending = res.pending_approvals || [];
      setPending(nextPending);
      onPendingCountChange?.(nextPending.length);
      setSessionApproved(res.session_approved || []);

      const snap: GuardsEditableSnapshot = {
        redaction: nextRedaction,
        approval: nextApproval,
        sandbox: nextSandbox,
        maxRpm: nextMaxRpm,
        allowedHosts: nextAllowedHosts,
        maxOutputBytes: nextMaxOutputBytes,
        blockedWindowKeywords: nextBlockedWin,
      };
      setOriginalSnapshot(JSON.stringify(snap));
    } catch {
      // ignore initial load error
    }
  }, [onPendingCountChange]);

  useEffect(() => {
    void load();
  }, [load]);

  const currentSnapshot = useMemo(() => {
    if (!redaction || !approval) return '';
    const snap: GuardsEditableSnapshot = {
      redaction,
      approval,
      sandbox,
      maxRpm,
      allowedHosts,
      maxOutputBytes,
      blockedWindowKeywords,
    };
    return JSON.stringify(snap);
  }, [redaction, approval, sandbox, maxRpm, allowedHosts, maxOutputBytes, blockedWindowKeywords]);

  const isDirty = Boolean(
    originalSnapshot && currentSnapshot && originalSnapshot !== currentSnapshot
  );

  useEffect(() => {
    onDirtyChange?.(isDirty);
  }, [isDirty, onDirtyChange]);

  const performSave = useCallback(async (): Promise<boolean> => {
    if (!redaction || !approval) return false;
    setSaving(true);
    try {
      await apiFetch('/api/admin/security/guards', {
        method: 'PUT',
        body: JSON.stringify({
          redaction,
          approval,
          sandbox,
          max_requests_per_minute: maxRpm,
          allowed_hosts: allowedHosts,
          max_output_bytes: maxOutputBytes,
          desktop_blocked_window_keywords: blockedWindowKeywords,
        }),
      });
      message.success('安全与审批配置已保存生效');
      await load();
      return true;
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存失败');
      return false;
    } finally {
      setSaving(false);
    }
  }, [
    redaction,
    approval,
    sandbox,
    maxRpm,
    allowedHosts,
    maxOutputBytes,
    blockedWindowKeywords,
    load,
  ]);

  const performDiscard = useCallback(() => {
    if (!originalSnapshot) return;
    try {
      const snap = JSON.parse(originalSnapshot) as GuardsEditableSnapshot;
      setRedaction(snap.redaction);
      setApproval(snap.approval);
      setSandbox(snap.sandbox);
      setMaxRpm(snap.maxRpm);
      setAllowedHosts(snap.maxRpm >= 0 ? snap.allowedHosts : []);
      setMaxOutputBytes(snap.maxOutputBytes);
      setBlockedWindowKeywords(snap.blockedWindowKeywords);
    } catch {
      void load();
    }
  }, [originalSnapshot, load]);

  const bridgeRef = useRef<SecurityGuardsSaveBridge>({
    save: performSave,
    discard: performDiscard,
  });
  bridgeRef.current = { save: performSave, discard: performDiscard };

  useEffect(() => {
    if (!registerSaveBridge) return;
    registerSaveBridge({
      save: () => bridgeRef.current.save(),
      discard: () => bridgeRef.current.discard(),
    });
    return () => registerSaveBridge(null);
  }, [registerSaveBridge]);

  const handleDecide = async (
    id: string,
    decision: 'approve_once' | 'approve_session' | 'deny'
  ) => {
    try {
      await apiFetch(`/api/admin/approvals/${encodeURIComponent(id)}/decide`, {
        method: 'POST',
        body: JSON.stringify({ decision }),
      });
      message.success(decision === 'deny' ? '已拒绝该调用' : '已放行该调用');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '操作失败');
    }
  };

  const handleClearSession = async () => {
    try {
      await apiFetch('/api/admin/approvals/clear-session', { method: 'POST' });
      message.success('已清空本会话临时放行记录');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '清空失败');
    }
  };

  if (!redaction || !approval) return null;

  const toolOptions = SUGGESTED_TOOLS.map((t) => {
    const meta = getToolMeta(t);
    return {
      value: t,
      label: `${meta.label} (${t})`,
    };
  });

  const toggleApprovalKeyword = (kw: string) => {
    const list = approval.require_approval_keywords || [];
    const exists = list.includes(kw);
    setApproval({
      ...approval,
      require_approval_keywords: exists ? list.filter((x) => x !== kw) : [...list, kw],
    });
  };

  const outputSelectOptions = OUTPUT_KB_OPTIONS.some((o) => o.value === maxOutputBytes)
    ? OUTPUT_KB_OPTIONS
    : [
        ...OUTPUT_KB_OPTIONS,
        {
          value: maxOutputBytes,
          label: `自定义 (${Math.round(maxOutputBytes / 1024)} KB)`,
        },
      ];

  return (
    <Section
      title="全局安全与审批"
      description="对所有接入的 AI 统一生效，点右侧规则按钮可细调具体范围。"
      actions={
        !unifiedSave ? (
          <Button
            size="small"
            type={isDirty ? 'primary' : 'default'}
            icon={<SaveOutlined />}
            loading={saving}
            onClick={() => void performSave()}
          >
            保存设置
          </Button>
        ) : undefined
      }
    >
      <div className="mb-stack-16">
        {pending.length > 0 && (
          <div className="mb-stack-8">
            {pending.map((item) => {
              const meta = getToolMeta(item.tool_name);
              return (
                <Banner
                  key={item.id}
                  tone="warning"
                  actions={
                    <div className="mb-row">
                      <Button
                        size="small"
                        type="primary"
                        icon={<CheckOutlined />}
                        onClick={() => void handleDecide(item.id, 'approve_once')}
                      >
                        放行本次
                      </Button>
                      <Button
                        size="small"
                        onClick={() => void handleDecide(item.id, 'approve_session')}
                      >
                        本会话放行
                      </Button>
                      <Button
                        size="small"
                        danger
                        icon={<CloseOutlined />}
                        onClick={() => void handleDecide(item.id, 'deny')}
                      >
                        拒绝
                      </Button>
                    </div>
                  }
                >
                  <strong>待审批：{meta.label}</strong>（{item.token_name}
                  {item.workspace ? ` · ${item.workspace}` : ''}）— {item.reason}{' '}
                  {item.args_summary && (
                    <code className="mb-mono mb-text-xs">{item.args_summary}</code>
                  )}
                </Banner>
              );
            })}
          </div>
        )}

        {sessionApproved.length > 0 && (
          <div className="mb-subtle-box mb-row-between">
            <div className="mb-row-wrap">
              <span className="mb-text-xs mb-muted">本会话已临时免审放行：</span>
              {sessionApproved.map(([tok, tool]) => (
                <StatusChip key={`${tok}:${tool}`} tone="success">
                  {tok} · {getToolMeta(tool).label}
                </StatusChip>
              ))}
            </div>
            <Popconfirm
              title="清空本会话所有临时放行记录？"
              onConfirm={() => void handleClearSession()}
            >
              <Button size="small" type="link" danger>
                清空
              </Button>
            </Popconfirm>
          </div>
        )}

        <div className={styles.switchListSurface}>
          {/* Row 1: 高危操作人工审批 */}
          <div className={styles.compactCapRow}>
            <div className={styles.compactCapLeft}>
              <span
                className={
                  approval.enabled
                    ? `${styles.groupIconBadge} ${styles.groupIconBadgeOn}`
                    : styles.groupIconBadge
                }
              >
                <SafetyCertificateOutlined />
              </span>
              <div className={styles.compactCapText}>
                <div className="mb-row-wrap">
                  <span className="mb-text-md mb-fw-600">高危操作人工审批</span>
                  <Tooltip title="开启后，AI 执行删文件、控桌面或命中危险词时会先暂停，弹窗或通过 IM 发消息等你确认放行。">
                    <QuestionCircleOutlined className={styles.tipIcon} />
                  </Tooltip>
                </div>
                <span className="mb-text-xs mb-muted">
                  {approval.enabled
                    ? `需审批 ${approval.require_approval_tools.length} 类动作 · ${approval.require_approval_keywords.length} 个危险词`
                    : '未开启（执行敏感动作时不暂停询问）'}
                </span>
              </div>
            </div>
            <div className={styles.compactCapRight}>
              <Button
                size="small"
                icon={<SettingOutlined />}
                onClick={() => setActiveModal('approval')}
              >
                审批规则
              </Button>
              <Switch
                checked={approval.enabled}
                aria-label="开关高危操作人工审批"
                onChange={(v) => setApproval({ ...approval, enabled: v })}
              />
            </div>
          </div>

          {/* Row 2: 敏感信息自动打码 */}
          <div className={styles.compactCapRow}>
            <div className={styles.compactCapLeft}>
              <span
                className={
                  redaction.enabled
                    ? `${styles.groupIconBadge} ${styles.groupIconBadgeOn}`
                    : styles.groupIconBadge
                }
              >
                <EyeInvisibleOutlined />
              </span>
              <div className={styles.compactCapText}>
                <div className="mb-row-wrap">
                  <span className="mb-text-md mb-fw-600">敏感密钥与隐私自动打码</span>
                  <Tooltip title="在文件内容、命令输出发给云端 AI 之前，自动把 .env 密钥、Token、私钥与手机号替换成打码标记。">
                    <QuestionCircleOutlined className={styles.tipIcon} />
                  </Tooltip>
                </div>
                <span className="mb-text-xs mb-muted">
                  {redaction.enabled
                    ? `自动打码${redaction.redact_secrets ? '密钥/证书' : ''}${
                        redaction.redact_secrets && redaction.redact_pii ? '与' : ''
                      }${redaction.redact_pii ? '手机号/邮箱' : ''}`
                    : '已关闭自动打码'}
                </span>
              </div>
            </div>
            <div className={styles.compactCapRight}>
              <Button
                size="small"
                icon={<SettingOutlined />}
                onClick={() => setActiveModal('redaction')}
              >
                打码规则
              </Button>
              <Switch
                checked={redaction.enabled}
                aria-label="开关敏感信息自动打码"
                onChange={(v) => setRedaction({ ...redaction, enabled: v })}
              />
            </div>
          </div>

          {/* Row 3: 核心文件防篡改与窗口屏蔽 */}
          {sandbox && (
            <div className={styles.compactCapRow}>
              <div className={styles.compactCapLeft}>
                <span
                  className={
                    sandbox.protect_escape_paths
                      ? `${styles.groupIconBadge} ${styles.groupIconBadgeOn}`
                      : styles.groupIconBadge
                  }
                >
                  <LockOutlined />
                </span>
                <div className={styles.compactCapText}>
                  <div className="mb-row-wrap">
                    <span className="mb-text-md mb-fw-600">核心文件防越权与敏感窗口屏蔽</span>
                    <Tooltip title="自动禁止 AI 改写 .git/hooks、.mcp.json 等越权配置，并在屏幕出现网银/支付窗口时自动锁死截屏与操控。">
                      <QuestionCircleOutlined className={styles.tipIcon} />
                    </Tooltip>
                  </div>
                  <span className="mb-text-xs mb-muted">
                    {sandbox.protect_escape_paths ? '高危路径已保护' : '高危路径保护已关'} · 已屏蔽{' '}
                    {blockedWindowKeywords.length} 类敏感窗口词
                  </span>
                </div>
              </div>
              <div className={styles.compactCapRight}>
                <Button
                  size="small"
                  icon={<SettingOutlined />}
                  onClick={() => setActiveModal('sandbox')}
                >
                  窗口与沙箱
                </Button>
                <Switch
                  checked={sandbox.protect_escape_paths}
                  aria-label="开关核心文件防越权保护"
                  onChange={(v) => setSandbox({ ...sandbox, protect_escape_paths: v })}
                />
              </div>
            </div>
          )}

          {/* Row 4: 陌生外网访问拦截与输出限额 */}
          {sandbox && (
            <div className={styles.compactCapRow}>
              <div className={styles.compactCapLeft}>
                <span
                  className={
                    sandbox.outbound_proxy.enabled
                      ? `${styles.groupIconBadge} ${styles.groupIconBadgeOn}`
                      : styles.groupIconBadge
                  }
                >
                  <GlobalOutlined />
                </span>
                <div className={styles.compactCapText}>
                  <div className="mb-row-wrap">
                    <span className="mb-text-md mb-fw-600">陌生外网访问拦截审批</span>
                    <Tooltip title="开启后，子进程访问未知外部域名时自动拦截并通知你审批，同时阻断局域网 SSRF 探测。">
                      <QuestionCircleOutlined className={styles.tipIcon} />
                    </Tooltip>
                    {sandboxCaps?.proxy_running && (
                      <StatusChip tone="success">代理运行中</StatusChip>
                    )}
                  </div>
                  <span className="mb-text-xs mb-muted">
                    {sandbox.outbound_proxy.enabled
                      ? `已放行 ${sandbox.outbound_proxy.allowed_domains.length} 个域名`
                      : '未限制出站外网域名'}{' '}
                    · 单次输出上限 {Math.round(maxOutputBytes / 1024)} KB
                  </span>
                </div>
              </div>
              <div className={styles.compactCapRight}>
                <Button
                  size="small"
                  icon={<SettingOutlined />}
                  onClick={() => setActiveModal('network')}
                >
                  联网与限额
                </Button>
                <Switch
                  checked={sandbox.outbound_proxy.enabled}
                  aria-label="开关陌生外网访问拦截审批"
                  onChange={(v) =>
                    setSandbox({
                      ...sandbox,
                      outbound_proxy: { ...sandbox.outbound_proxy, enabled: v },
                    })
                  }
                />
              </div>
            </div>
          )}
        </div>
      </div>

      {/* Modal 1: 审批规则 */}
      <Modal
        open={activeModal === 'approval'}
        title="高危操作人工审批规则"
        onCancel={() => setActiveModal(null)}
        footer={
          <Button type="primary" onClick={() => setActiveModal(null)}>
            完成（记得点底部保存）
          </Button>
        }
        width={620}
      >
        <div className="mb-stack-16">
          <div className={styles.configBlock}>
            <div className="mb-row-between">
              <span className="mb-text-sm mb-fw-600">哪些动作必须先经过你同意？</span>
              <div className="mb-row-wrap">
                <Button
                  size="small"
                  onClick={() =>
                    setApproval({
                      ...approval,
                      require_approval_tools: [
                        'fs_delete',
                        'desktop_input',
                        'desktop_launch_app',
                        'sys_service_control',
                      ],
                    })
                  }
                >
                  推荐预设
                </Button>
                <Button
                  size="small"
                  onClick={() =>
                    setApproval({
                      ...approval,
                      require_approval_tools: [
                        'fs_delete',
                        'fs_write',
                        'fs_patch',
                        'shell_exec',
                        'proc_start',
                        'term_send',
                        'desktop_input',
                      ],
                    })
                  }
                >
                  严格模式
                </Button>
              </div>
            </div>
            <Select
              mode="tags"
              className="mb-w-full"
              placeholder="点击选择需要人工审批的动作"
              value={approval.require_approval_tools}
              options={toolOptions}
              onChange={(v) => setApproval({ ...approval, require_approval_tools: v })}
            />

            <div>
              <div className={styles.fieldLabel}>命中这些危险词时强制审批</div>
              <div className="mb-stack-8">
                <div className={styles.presetGroupRow}>
                  {QUICK_DANGER_KEYWORDS.map((item) => {
                    const active = (approval.require_approval_keywords || []).includes(item.kw);
                    return (
                      <Tooltip key={item.kw} title={item.hint}>
                        <button
                          type="button"
                          aria-pressed={active}
                          className={
                            active
                              ? `${styles.cmdToggleChip} ${styles.cmdToggleChipActive}`
                              : styles.cmdToggleChip
                          }
                          onClick={() => toggleApprovalKeyword(item.kw)}
                        >
                          {active && <CheckOutlined />}
                          <span>{item.kw}</span>
                        </button>
                      </Tooltip>
                    );
                  })}
                </div>
                <Select
                  mode="tags"
                  open={false}
                  suffixIcon={null}
                  className="mb-w-full"
                  placeholder="输入其他需要触发审批的关键词后回车"
                  value={approval.require_approval_keywords}
                  onChange={(v) => setApproval({ ...approval, require_approval_keywords: v })}
                />
              </div>
            </div>
          </div>

          <div className={styles.fieldGrid2}>
            <div className={styles.guardSwitchRow}>
              <div className="mb-stack-4">
                <span className="mb-text-sm mb-fw-500">桌面弹窗气泡提醒</span>
                <span className="mb-text-xs mb-muted">收到审批请求时立刻弹窗</span>
              </div>
              <Switch
                size="small"
                checked={approval.desktop_notify}
                onChange={(v) => setApproval({ ...approval, desktop_notify: v })}
              />
            </div>

            <div className={styles.guardSwitchRow}>
              <div className="mb-stack-4">
                <span className="mb-text-sm mb-fw-500">推送到 IM 远程审批</span>
                <span className="mb-text-xs mb-muted">支持回复 /approve 远程放行</span>
              </div>
              <Switch
                size="small"
                checked={approval.notify_im !== false}
                onChange={(v) => setApproval({ ...approval, notify_im: v })}
              />
            </div>
          </div>

          <div className={styles.fieldGrid2}>
            <div className={styles.guardSwitchRow}>
              <div className="mb-stack-4">
                <span className="mb-text-sm mb-fw-500">未加白命令支持 IM 临时放行</span>
                <span className="mb-text-xs mb-muted">单次临时允许，不改白名单</span>
              </div>
              <Switch
                size="small"
                checked={approval.allow_oneshot_whitelist_override !== false}
                onChange={(v) =>
                  setApproval({ ...approval, allow_oneshot_whitelist_override: v })
                }
              />
            </div>

            <div className={styles.configBlock}>
              <div className="mb-row-between">
                <span className="mb-text-xs mb-fw-500">等待超时自动拒绝（秒）</span>
                <InputNumber
                  size="small"
                  min={10}
                  max={300}
                  value={approval.timeout_secs}
                  onChange={(v) => setApproval({ ...approval, timeout_secs: v || 60 })}
                />
              </div>
              <Input
                size="small"
                placeholder="可选：飞书 / 企微提醒 Webhook URL"
                value={approval.webhook_url}
                onChange={(e) => setApproval({ ...approval, webhook_url: e.target.value })}
              />
            </div>
          </div>
        </div>
      </Modal>

      {/* Modal 2: 打码规则 */}
      <Modal
        open={activeModal === 'redaction'}
        title="敏感密钥与隐私打码规则"
        onCancel={() => setActiveModal(null)}
        footer={
          <Button type="primary" onClick={() => setActiveModal(null)}>
            完成（记得点底部保存）
          </Button>
        }
        width={580}
      >
        <div className="mb-stack-16">
          <div className={styles.fieldGrid2}>
            <div className={styles.guardSwitchRow}>
              <div className="mb-stack-4">
                <span className="mb-text-sm mb-fw-500">遮挡 API Key / Token / 私钥</span>
                <span className="mb-text-xs mb-muted">识别 sk-*、AKIA*、PEM 私钥等</span>
              </div>
              <Switch
                size="small"
                checked={redaction.redact_secrets}
                onChange={(v) => setRedaction({ ...redaction, redact_secrets: v })}
              />
            </div>

            <div className={styles.guardSwitchRow}>
              <div className="mb-stack-4">
                <span className="mb-text-sm mb-fw-500">遮挡手机号 / 邮箱 / 银行卡</span>
                <span className="mb-text-xs mb-muted">防止日志中的个人隐私外泄</span>
              </div>
              <Switch
                size="small"
                checked={redaction.redact_pii}
                onChange={(v) => setRedaction({ ...redaction, redact_pii: v })}
              />
            </div>
          </div>

          <div>
            <div className={styles.fieldLabel}>
              自定义打码正则表达式（命中内容将替换为 [REDACTED:CUSTOM]）
            </div>
            <Select
              mode="tags"
              open={false}
              suffixIcon={null}
              className="mb-w-full"
              placeholder="输入正则表达式后按回车添加"
              value={redaction.custom_patterns}
              onChange={(v) => setRedaction({ ...redaction, custom_patterns: v })}
            />
          </div>

          <div>
            <div className={styles.fieldLabel}>
              免打码测试白名单（如测试账号 test@example.com）
            </div>
            <Select
              mode="tags"
              open={false}
              suffixIcon={null}
              className="mb-w-full"
              placeholder="输入不需要打码的固定字面值后回车"
              value={redaction.allowlist}
              onChange={(v) => setRedaction({ ...redaction, allowlist: v })}
            />
          </div>
        </div>
      </Modal>

      {/* Modal 3: 窗口黑名单与进程沙箱 */}
      <Modal
        open={activeModal === 'sandbox'}
        title="敏感窗口屏蔽与进程沙箱"
        onCancel={() => setActiveModal(null)}
        footer={
          <Button type="primary" onClick={() => setActiveModal(null)}>
            完成（记得点底部保存）
          </Button>
        }
        width={620}
      >
        {sandbox && (
          <div className="mb-stack-16">
            <div>
              <div className={styles.fieldLabel}>
                敏感窗口与网页标题黑名单（窗口标题包含以下词时自动禁止截屏、读取和点击）
              </div>
              <Select
                mode="tags"
                open={false}
                suffixIcon={null}
                className="mb-w-full"
                placeholder="如 网银、支付宝、微信支付、密码管理、online banking"
                value={blockedWindowKeywords}
                onChange={setBlockedWindowKeywords}
              />
            </div>

            {sandbox.protect_escape_paths && (
              <div className={styles.fieldGrid2}>
                <div className={styles.guardSwitchRow}>
                  <div className="mb-stack-4">
                    <span className="mb-text-sm mb-fw-500">允许写入 .git/config</span>
                    <span className="mb-text-xs mb-muted">默认禁止，防篡改 hooksPath</span>
                  </div>
                  <Switch
                    size="small"
                    checked={sandbox.allow_git_config_write}
                    onChange={(v) => setSandbox({ ...sandbox, allow_git_config_write: v })}
                  />
                </div>
                <div>
                  <div className={styles.fieldLabel}>额外禁止修改的项目相对路径</div>
                  <Select
                    mode="tags"
                    open={false}
                    suffixIcon={null}
                    className="mb-w-full"
                    placeholder="如 deploy/prod.key, secrets/**"
                    value={sandbox.extra_protected_paths}
                    onChange={(v) => setSandbox({ ...sandbox, extra_protected_paths: v })}
                  />
                </div>
              </div>
            )}

            <div className={styles.fieldGrid2}>
              <div>
                <div className={styles.fieldLabel}>子进程操作系统级沙箱引擎</div>
                <Select
                  className="mb-w-full"
                  popupMatchSelectWidth={false}
                  value={sandbox.mode}
                  onChange={(v) => setSandbox({ ...sandbox, mode: v })}
                  options={[
                    { value: 'off', label: '仅应用层防护（默认，兼容性最好）' },
                    { value: 'auto', label: '自动匹配（Seatbelt / bwrap / Win 代理）' },
                    { value: 'native', label: '强制原生沙箱（Seatbelt / bwrap）' },
                    { value: 'srt', label: '外部 srt CLI' },
                  ]}
                />
              </div>

              {sandbox.mode === 'srt' ? (
                <div>
                  <div className={styles.fieldLabel}>srt 可执行文件路径</div>
                  <Input
                    value={sandbox.srt_binary}
                    onChange={(e) => setSandbox({ ...sandbox, srt_binary: e.target.value })}
                    placeholder="srt"
                  />
                </div>
              ) : (
                <div className={styles.guardSwitchRow}>
                  <div className="mb-stack-4">
                    <span className="mb-text-sm mb-fw-500">拦截时向 AI 返回明确原因</span>
                    <span className="mb-text-xs mb-muted">避免 AI 盲目重复重试</span>
                  </div>
                  <Switch
                    size="small"
                    checked={sandbox.structured_violation_feedback}
                    onChange={(v) =>
                      setSandbox({ ...sandbox, structured_violation_feedback: v })
                    }
                  />
                </div>
              )}
            </div>

            {sandbox.mode !== 'off' && (
              <div className={styles.fieldGrid2}>
                <div className={styles.guardSwitchRow}>
                  <div className="mb-stack-4">
                    <span className="mb-text-sm mb-fw-500">沙箱作用范围</span>
                    <span className="mb-text-xs mb-muted">命令 / Worker / 外部 MCP</span>
                  </div>
                  <div className="mb-row">
                    <Switch
                      size="small"
                      checkedChildren="命令"
                      unCheckedChildren="命令"
                      checked={sandbox.apply_to_shell}
                      onChange={(v) => setSandbox({ ...sandbox, apply_to_shell: v })}
                    />
                    <Switch
                      size="small"
                      checkedChildren="Worker"
                      unCheckedChildren="Worker"
                      checked={sandbox.apply_to_workers}
                      onChange={(v) => setSandbox({ ...sandbox, apply_to_workers: v })}
                    />
                    <Switch
                      size="small"
                      checkedChildren="MCP"
                      unCheckedChildren="MCP"
                      checked={sandbox.apply_to_upstreams}
                      onChange={(v) => setSandbox({ ...sandbox, apply_to_upstreams: v })}
                    />
                  </div>
                </div>
                <div>
                  <div className={styles.fieldLabel}>禁止读取的本机敏感凭据目录</div>
                  <Select
                    mode="tags"
                    open={false}
                    suffixIcon={null}
                    className="mb-w-full"
                    placeholder="如 ~/.ssh, ~/.aws, **/.env"
                    value={sandbox.deny_read_paths}
                    onChange={(v) => setSandbox({ ...sandbox, deny_read_paths: v })}
                  />
                </div>
              </div>
            )}

            {sandboxCaps?.notes && (
              <div className="mb-text-xs mb-muted">
                本机环境（{sandboxCaps.os}）：{sandboxCaps.notes}
              </div>
            )}
          </div>
        )}
      </Modal>

      {/* Modal 4: 联网白名单、频率与输出限额 */}
      <Modal
        open={activeModal === 'network'}
        title="出站联网白名单与调用限额"
        onCancel={() => setActiveModal(null)}
        footer={
          <Button type="primary" onClick={() => setActiveModal(null)}>
            完成（记得点底部保存）
          </Button>
        }
        width={620}
      >
        <div className="mb-stack-16">
          <div className={styles.fieldGrid2}>
            <div>
              <div className={styles.fieldLabel}>单次工具返回给 AI 的最大内容体积</div>
              <Select
                className="mb-w-full"
                value={maxOutputBytes}
                options={outputSelectOptions}
                onChange={(v) => setMaxOutputBytes(v)}
              />
            </div>

            <div>
              <div className={styles.fieldLabel}>单连接每分钟调用上限（0 = 不限速）</div>
              <div className="mb-row">
                <Select
                  className="mb-w-full"
                  value={RPM_PRESETS.some((p) => p.value === maxRpm) ? maxRpm : undefined}
                  placeholder="快捷选择"
                  options={RPM_PRESETS}
                  onChange={(v) => setMaxRpm(v)}
                />
                <InputNumber
                  min={0}
                  max={10000}
                  value={maxRpm}
                  onChange={(v) => setMaxRpm(v ?? 0)}
                />
              </div>
            </div>
          </div>

          {sandbox && (
            <>
              <div className={styles.fieldGrid2}>
                <div>
                  <div className={styles.fieldLabel}>直接放行的外网域名白名单</div>
                  <Select
                    mode="tags"
                    open={false}
                    suffixIcon={null}
                    className="mb-w-full"
                    placeholder="如 github.com, *.github.com"
                    value={sandbox.outbound_proxy.allowed_domains}
                    onChange={(v) =>
                      setSandbox({
                        ...sandbox,
                        outbound_proxy: { ...sandbox.outbound_proxy, allowed_domains: v },
                      })
                    }
                  />
                </div>
                <div>
                  <div className={styles.fieldLabel}>明确封禁的外网域名黑名单</div>
                  <Select
                    mode="tags"
                    open={false}
                    suffixIcon={null}
                    className="mb-w-full"
                    placeholder="如 *.evil.com"
                    value={sandbox.outbound_proxy.denied_domains}
                    onChange={(v) =>
                      setSandbox({
                        ...sandbox,
                        outbound_proxy: { ...sandbox.outbound_proxy, denied_domains: v },
                      })
                    }
                  />
                </div>
              </div>

              <div className={styles.fieldGrid2}>
                <div className={styles.guardSwitchRow}>
                  <div className="mb-stack-4">
                    <span className="mb-text-sm mb-fw-500">访问未知域名时询问我</span>
                    <span className="mb-text-xs mb-muted">关闭时非白名单直接拦截</span>
                  </div>
                  <Switch
                    size="small"
                    checked={sandbox.outbound_proxy.ask_via_approval}
                    onChange={(v) =>
                      setSandbox({
                        ...sandbox,
                        outbound_proxy: {
                          ...sandbox.outbound_proxy,
                          ask_via_approval: v,
                        },
                      })
                    }
                  />
                </div>
                <div className={styles.guardSwitchRow}>
                  <div className="mb-stack-4">
                    <span className="mb-text-sm mb-fw-500">阻断内网与云元数据地址</span>
                    <span className="mb-text-xs mb-muted">防 DNS 重绑定与内网探测</span>
                  </div>
                  <Switch
                    size="small"
                    checked={sandbox.outbound_proxy.block_private_ips}
                    onChange={(v) =>
                      setSandbox({
                        ...sandbox,
                        outbound_proxy: {
                          ...sandbox.outbound_proxy,
                          block_private_ips: v,
                        },
                      })
                    }
                  />
                </div>
              </div>

              {proxyEvents.length > 0 && (
                <div className={styles.configBlock}>
                  <div className={styles.fieldLabel}>最近出站联网拦截记录</div>
                  <div className="mb-text-xs mb-mono">
                    {proxyEvents.slice(0, 6).map((ev, i) => (
                      <div key={`${ev.timestamp}-${i}`}>
                        [{ev.decision}] {ev.host}:{ev.port} — {ev.reason}
                      </div>
                    ))}
                  </div>
                </div>
              )}
            </>
          )}

          <div>
            <div className={styles.fieldLabel}>
              严格锁定允许访问 /mcp 的 Host 白名单（可选；留空自动放行本机网卡：{localNicIps.length > 0 ? localNicIps.slice(0, 4).join('、') : '127.0.0.1'}）
            </div>
            <Select
              mode="tags"
              open={false}
              suffixIcon={null}
              className="mb-w-full"
              placeholder="默认无需填写；仅在锁定特定反代域名时添加"
              value={allowedHosts}
              onChange={setAllowedHosts}
            />
          </div>
        </div>
      </Modal>
    </Section>
  );
}
