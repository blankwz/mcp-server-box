import { useCallback, useEffect, useState } from 'react';
import { Button, Collapse, Input, InputNumber, Popconfirm, Select, Switch, message } from 'antd';
import { CheckOutlined, CloseOutlined, SaveOutlined } from '@ant-design/icons';
import { apiFetch, SandboxMode } from '../api';
import styles from '../pages/tools/tools.module.css';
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

const SUGGESTED_TOOLS = [
  'shell_exec',
  'fs_delete',
  'fs_write',
  'proc_start',
  'term_send',
  'desktop_launch_app',
  'sys_service_control',
  'desktop_input',
  'desktop_close_window',
  'worktree_finish',
];

export function SecurityGuardsSection() {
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
  const [saving, setSaving] = useState(false);

  const load = useCallback(async () => {
    try {
      const res = await apiFetch<GuardsResponse>('/api/admin/security/guards');
      setRedaction(res.redaction);
      setApproval({
        ...res.approval,
        desktop_notify: res.approval.desktop_notify ?? true,
        webhook_url: res.approval.webhook_url ?? '',
      });
      if (res.sandbox) {
        setSandbox(res.sandbox);
      }
      if (res.sandbox_capabilities) {
        setSandboxCaps(res.sandbox_capabilities);
      }
      setProxyEvents(res.sandbox_proxy_events || []);
      setMaxRpm(res.max_requests_per_minute || 0);
      setAllowedHosts(res.allowed_hosts || []);
      setLocalNicIps(res.local_nic_ips || []);
      setMaxOutputBytes(res.max_output_bytes || 32768);
      setBlockedWindowKeywords(res.desktop_blocked_window_keywords || []);
      setPending(res.pending_approvals || []);
      setSessionApproved(res.session_approved || []);
    } catch {
      // ignore initial load error
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const handleSave = async () => {
    if (!redaction || !approval) return;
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
      message.success('安全防护配置已保存并立即生效');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存失败');
    } finally {
      setSaving(false);
    }
  };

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

  return (
    <Section
      title="运行时安全防护"
      description="出参敏感信息自动打码、高危操作人工审批，以及传输层 Host 白名单与输出预算限制。"
      actions={
        <Button size="small" icon={<SaveOutlined />} loading={saving} onClick={() => void handleSave()}>
          保存防护设置
        </Button>
      }
    >
      <div className="mb-stack-16">
        <div className={styles.fieldGrid2}>
          <div className={styles.guardPanel}>
            <div className="mb-row-between">
              <span className="mb-text-md mb-fw-600">出参敏感信息脱敏</span>
              <Switch
                checked={redaction.enabled}
                onChange={(v) => setRedaction({ ...redaction, enabled: v })}
              />
            </div>
            <div className="mb-text-xs mb-muted">
              在工具、插件和上游 MCP 的结果返回给 AI 前自动打码，防止 .env 密钥、云凭据与私钥泄露。
            </div>
            {redaction.enabled && (
              <>
                <div className="mb-row-wrap">
                  <div className="mb-row">
                    <Switch
                      size="small"
                      checked={redaction.redact_secrets}
                      onChange={(v) => setRedaction({ ...redaction, redact_secrets: v })}
                    />
                    <span className="mb-text-sm">掩码密钥/Token/PEM</span>
                  </div>
                  <div className="mb-row">
                    <Switch
                      size="small"
                      checked={redaction.redact_pii}
                      onChange={(v) => setRedaction({ ...redaction, redact_pii: v })}
                    />
                    <span className="mb-text-sm">掩码邮箱/手机/银行卡</span>
                  </div>
                </div>
                <div>
                  <div className={styles.fieldLabel}>自定义正则规则（命中替换为 [REDACTED:CUSTOM]）</div>
                  <Select
                    mode="tags"
                    open={false}
                    suffixIcon={null}
                    className="mb-w-full"
                    placeholder="输入正则后回车添加"
                    value={redaction.custom_patterns}
                    onChange={(v) => setRedaction({ ...redaction, custom_patterns: v })}
                  />
                </div>
                <div>
                  <div className={styles.fieldLabel}>脱敏白名单（包含以下字面值时跳过脱敏）</div>
                  <Select
                    mode="tags"
                    open={false}
                    suffixIcon={null}
                    className="mb-w-full"
                    placeholder="例如 test@example.com"
                    value={redaction.allowlist}
                    onChange={(v) => setRedaction({ ...redaction, allowlist: v })}
                  />
                </div>
              </>
            )}
            <div className="mb-row">
              <span className="mb-text-sm">单令牌频率上限（次/分钟，0=不限）：</span>
              <InputNumber
                size="small"
                min={0}
                max={10000}
                value={maxRpm}
                onChange={(v) => setMaxRpm(v ?? 0)}
              />
            </div>
          </div>

          <div className={styles.guardPanel}>
            <div className="mb-row-between">
              <span className="mb-text-md mb-fw-600">高危操作实时审批</span>
              <Switch
                checked={approval.enabled}
                onChange={(v) => setApproval({ ...approval, enabled: v })}
              />
            </div>
            <div className="mb-text-xs mb-muted">
              开启后，AI 调用高危工具或命中危险关键词时将挂起等待你在控制台横幅中放行或拒绝。
            </div>
            {approval.enabled && (
              <>
                <div className="mb-row">
                  <span className="mb-text-sm">审批等待超时（秒）：</span>
                  <InputNumber
                    size="small"
                    min={10}
                    max={300}
                    value={approval.timeout_secs}
                    onChange={(v) => setApproval({ ...approval, timeout_secs: v || 60 })}
                  />
                </div>
                <div>
                  <div className={styles.fieldLabel}>必须人工审批的工具</div>
                  <Select
                    mode="tags"
                    className="mb-w-full"
                    value={approval.require_approval_tools}
                    options={SUGGESTED_TOOLS.map((t) => ({ label: t, value: t }))}
                    onChange={(v) => setApproval({ ...approval, require_approval_tools: v })}
                  />
                </div>
                <div>
                  <div className={styles.fieldLabel}>触发审批的高危参数关键词</div>
                  <Select
                    mode="tags"
                    open={false}
                    suffixIcon={null}
                    className="mb-w-full"
                    value={approval.require_approval_keywords}
                    onChange={(v) => setApproval({ ...approval, require_approval_keywords: v })}
                  />
                </div>
                <div className="mb-row">
                  <Switch
                    size="small"
                    checked={approval.desktop_notify}
                    onChange={(v) => setApproval({ ...approval, desktop_notify: v })}
                  />
                  <span className="mb-text-sm">触发审批时弹出桌面通知气泡</span>
                </div>
                <div>
                  <div className={styles.fieldLabel}>远程审批提醒 Webhook（可选）</div>
                  <Input
                    size="small"
                    placeholder="https://open.feishu.cn/open-apis/bot/v2/hook/..."
                    value={approval.webhook_url}
                    onChange={(e) => setApproval({ ...approval, webhook_url: e.target.value })}
                  />
                </div>
              </>
            )}
            <div className="mb-row">
              <Switch
                size="small"
                checked={approval.notify_im !== false}
                onChange={(v) => setApproval({ ...approval, notify_im: v })}
              />
              <span className="mb-text-sm">
                同步推送审批卡片到已启用的 IM 通道（支持 /approve 与 /deny 远程回复）
              </span>
            </div>
            <div className="mb-row">
              <Switch
                size="small"
                checked={approval.allow_oneshot_whitelist_override !== false}
                onChange={(v) =>
                  setApproval({ ...approval, allow_oneshot_whitelist_override: v })
                }
              />
              <span className="mb-text-sm">
                允许非高危命令通过 IM 远程一次性放行（不修改静态白名单）
              </span>
            </div>
            {sessionApproved.length > 0 && (
              <div className="mb-row-wrap">
                <span className="mb-text-xs mb-muted">本会话已临时放行：</span>
                {sessionApproved.map(([tok, tool]) => (
                  <StatusChip key={`${tok}:${tool}`} tone="success">
                    {tok} · {tool}
                  </StatusChip>
                ))}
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
          </div>
        </div>

        <div className={styles.guardPanel}>
          <span className="mb-text-md mb-fw-600">传输与输出预算防护</span>
          <div className={styles.fieldGrid2}>
            <div>
              <div className={styles.fieldLabel}>
                严格锁定 /mcp 的 Host 白名单（可选；留空或默认时自动放行本机网卡 IP 与反代/隧道）
              </div>
              <Select
                mode="tags"
                open={false}
                suffixIcon={null}
                className="mb-w-full"
                placeholder="默认自动放行本机网卡与反代域名；仅需严格限制时填写，如 *.example.com"
                value={allowedHosts}
                onChange={setAllowedHosts}
              />
              <div className="mb-text-xs mb-muted">
                已自动识别本机网卡 IP：
                {localNicIps.length > 0 ? localNicIps.slice(0, 6).join('、') : '本机回环'}
                （默认模式下无需手动填写网卡 IP 或反代域名）
              </div>
            </div>
            <div>
              <div className={styles.fieldLabel}>全局 MCP 工具响应字节上限 (4096 - 524288 B)</div>
              <InputNumber
                className="mb-w-full"
                min={4096}
                max={524288}
                step={4096}
                value={maxOutputBytes}
                onChange={(v) => setMaxOutputBytes(v || 32768)}
              />
            </div>
          </div>
          <div className="mb-stack-4">
            <div className={styles.fieldLabel}>
              桌面 / 浏览器敏感站点与窗口标题黑名单（命中时自动拦截截图、UIA 读取与交互）
            </div>
            <Select
              mode="tags"
              open={false}
              suffixIcon={null}
              className="mb-w-full"
              placeholder="例如 网银、支付宝、密码管理、online banking、checkout、incognito"
              value={blockedWindowKeywords}
              onChange={setBlockedWindowKeywords}
            />
          </div>
        </div>

        {sandbox && (
          <div className={styles.guardPanel}>
            <div className="mb-row-between">
              <div className="mb-stack-4">
                <span className="mb-text-md mb-fw-600">进程沙箱与出站代理</span>
                <span className="mb-text-xs mb-muted">
                  默认已为您开启高危文件防篡改保护；按需打开出站代理即可在 AI 访问未知外网时弹窗/IM 审批。
                </span>
              </div>
              <div className="mb-row-wrap">
                <StatusChip tone={sandbox.protect_escape_paths ? 'success' : 'neutral'}>
                  {sandbox.protect_escape_paths ? '高危路径已保护' : '高危路径未保护'}
                </StatusChip>
                {sandboxCaps?.proxy_running && sandboxCaps.proxy_addr && (
                  <StatusChip tone="success">代理运行中</StatusChip>
                )}
              </div>
            </div>

            <div className={styles.fieldGrid2}>
              <div className="mb-subtle-box mb-row-between">
                <div className="mb-stack-4">
                  <span className="mb-text-sm mb-fw-500">保护高危逃逸路径（推荐开启）</span>
                  <span className="mb-text-xs mb-muted">
                    自动禁止 AI 改写 .git/hooks、.git/config、.mcp.json 等可能触发越权的文件
                  </span>
                </div>
                <Switch
                  checked={sandbox.protect_escape_paths}
                  onChange={(v) => setSandbox({ ...sandbox, protect_escape_paths: v })}
                />
              </div>

              <div className="mb-subtle-box mb-row-between">
                <div className="mb-stack-4">
                  <span className="mb-text-sm mb-fw-500">启用本机出站代理审批</span>
                  <span className="mb-text-xs mb-muted">
                    子进程访问非白名单外网域名时自动拦截并触发 IM/网页审批，同时阻断内网 SSRF
                  </span>
                </div>
                <Switch
                  checked={sandbox.outbound_proxy.enabled}
                  onChange={(v) =>
                    setSandbox({
                      ...sandbox,
                      outbound_proxy: { ...sandbox.outbound_proxy, enabled: v },
                    })
                  }
                />
              </div>
            </div>

            <Collapse
              size="small"
              items={[
                {
                  key: 'sandbox-advanced',
                  label: '高级设置（OS 沙箱引擎、禁读凭据与域名白名单）',
                  children: (
                    <div className="mb-stack-12">
                      {sandboxCaps?.notes && (
                        <div className="mb-subtle-box mb-text-xs mb-muted">
                          本机环境（{sandboxCaps.os}）：{sandboxCaps.notes}
                          {sandboxCaps.proxy_addr ? `（当前代理：${sandboxCaps.proxy_addr}）` : ''}
                        </div>
                      )}

                      <div className={styles.fieldGrid2}>
                        <div>
                          <div className={styles.fieldLabel}>子进程 OS 沙箱模式</div>
                          <Select
                            className="mb-w-full"
                            popupMatchSelectWidth={false}
                            value={sandbox.mode}
                            onChange={(v) => setSandbox({ ...sandbox, mode: v })}
                            options={[
                              { value: 'off', label: '仅应用层防护（默认，最稳妥）' },
                              { value: 'auto', label: '自动（macOS Seatbelt / Linux bwrap / Win 代理）' },
                              { value: 'native', label: '原生强制（Seatbelt / bwrap）' },
                              { value: 'srt', label: '外部 srt CLI（@anthropic-ai/sandbox-runtime）' },
                            ]}
                          />
                        </div>
                        {sandbox.mode === 'srt' ? (
                          <div>
                            <div className={styles.fieldLabel}>srt 可执行文件名或路径</div>
                            <Input
                              value={sandbox.srt_binary}
                              onChange={(e) => setSandbox({ ...sandbox, srt_binary: e.target.value })}
                              placeholder="srt"
                            />
                          </div>
                        ) : (
                          <div className="mb-subtle-box mb-row-between">
                            <div className="mb-stack-4">
                              <span className="mb-text-sm mb-fw-500">结构化违规归因反馈</span>
                              <span className="mb-text-xs mb-muted">拦截时向 AI 返回明确原因与提示</span>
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

                      {sandbox.protect_escape_paths && (
                        <div className={styles.fieldGrid2}>
                          <div className="mb-subtle-box mb-row-between">
                            <div className="mb-stack-4">
                              <span className="mb-text-sm mb-fw-500">允许写入 .git/config</span>
                              <span className="mb-text-xs mb-muted">默认禁止以防注入 hooksPath</span>
                            </div>
                            <Switch
                              size="small"
                              checked={sandbox.allow_git_config_write}
                              onChange={(v) =>
                                setSandbox({ ...sandbox, allow_git_config_write: v })
                              }
                            />
                          </div>
                          <div>
                            <div className={styles.fieldLabel}>额外强制禁写路径（相对工作区）</div>
                            <Select
                              mode="tags"
                              open={false}
                              suffixIcon={null}
                              className="mb-w-full"
                              placeholder="例如 deploy/prod.key, secrets/**"
                              value={sandbox.extra_protected_paths}
                              onChange={(v) =>
                                setSandbox({ ...sandbox, extra_protected_paths: v })
                              }
                            />
                          </div>
                        </div>
                      )}

                      {sandbox.mode !== 'off' && (
                        <div className={styles.fieldGrid2}>
                          <div className="mb-subtle-box mb-row-between">
                            <div className="mb-stack-4">
                              <span className="mb-text-sm mb-fw-500">沙箱覆盖范围</span>
                              <span className="mb-text-xs mb-muted">Shell / Worker / 上游 Stdio MCP</span>
                            </div>
                            <div className="mb-row">
                              <Switch
                                size="small"
                                checkedChildren="Shell"
                                unCheckedChildren="Shell"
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
                            <div className={styles.fieldLabel}>敏感凭据禁读路径</div>
                            <Select
                              mode="tags"
                              open={false}
                              suffixIcon={null}
                              className="mb-w-full"
                              placeholder="例如 ~/.ssh, ~/.aws, **/.env"
                              value={sandbox.deny_read_paths}
                              onChange={(v) => setSandbox({ ...sandbox, deny_read_paths: v })}
                            />
                          </div>
                        </div>
                      )}

                      <div className={styles.fieldGrid2}>
                        <div>
                          <div className={styles.fieldLabel}>允许出站域名白名单（支持 *.example.com）</div>
                          <Select
                            mode="tags"
                            open={false}
                            suffixIcon={null}
                            className="mb-w-full"
                            placeholder="例如 github.com, *.github.com, registry.npmjs.org"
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
                          <div className={styles.fieldLabel}>明确禁止域名黑名单（优先于白名单）</div>
                          <Select
                            mode="tags"
                            open={false}
                            suffixIcon={null}
                            className="mb-w-full"
                            placeholder="例如 *.evil.com"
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
                        <div className="mb-subtle-box mb-row-between">
                          <div className="mb-stack-4">
                            <span className="mb-text-sm mb-fw-500">未知域名触发 IM / 网页审批</span>
                            <span className="mb-text-xs mb-muted">关闭时非白名单域名直接返回 403</span>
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
                        <div className="mb-subtle-box mb-row-between">
                          <div className="mb-stack-4">
                            <span className="mb-text-sm mb-fw-500">防 DNS 重绑定 / 内网 SSRF</span>
                            <span className="mb-text-xs mb-muted">解析后自动拦截内网及云元数据 IP</span>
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
                        <div className="mb-subtle-box mb-stack-4">
                          <div className={styles.fieldLabel}>近期出站代理拦截/审批记录</div>
                          <div className="mb-text-xs mb-mono">
                            {proxyEvents.slice(0, 6).map((ev, i) => (
                              <div key={`${ev.timestamp}-${i}`}>
                                [{ev.decision}] {ev.host}:{ev.port} — {ev.reason}
                              </div>
                            ))}
                          </div>
                        </div>
                      )}
                    </div>
                  ),
                },
              ]}
            />
          </div>
        )}

        {pending.length > 0 && (
          <div className="mb-stack-8">
            {pending.map((item) => (
              <Banner
                key={item.id}
                tone="warning"
                actions={
                  <div className="mb-row">
                    <Button
                      size="small"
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
                <strong>待审批：{item.tool_name}</strong> · {item.token_name}
                {item.workspace ? ` · ${item.workspace}` : ''} · {item.reason}（
                <code className="mb-mono mb-text-xs">{item.args_summary}</code>）
              </Banner>
            ))}
          </div>
        )}
      </div>
    </Section>
  );
}
