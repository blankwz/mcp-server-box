import React, { useCallback, useEffect, useState } from 'react';
import {
  Alert,
  Button,
  Card,
  Col,
  Input,
  InputNumber,
  Popconfirm,
  Row,
  Select,
  Space,
  Switch,
  Tag,
  Typography,
  message,
} from 'antd';
import {
  CheckOutlined,
  CloseOutlined,
  SafetyCertificateOutlined,
  SafetyOutlined,
  SaveOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../api';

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
  max_requests_per_minute: number;
  allowed_hosts?: string[];
  max_output_bytes?: number;
  pending_approvals: PendingApprovalItem[];
  session_approved: [string, string][];
}

const SUGGESTED_TOOLS = [
  'shell_exec',
  'fs_delete',
  'fs_write',
  'proc_start',
  'term_send',
  'desktop_input',
  'desktop_close_window',
  'worktree_finish',
];

export const SecurityGuardsSection: React.FC = () => {
  const [redaction, setRedaction] = useState<RedactionConfig | null>(null);
  const [approval, setApproval] = useState<ApprovalConfig | null>(null);
  const [maxRpm, setMaxRpm] = useState<number>(0);
  const [allowedHosts, setAllowedHosts] = useState<string[]>([]);
  const [maxOutputBytes, setMaxOutputBytes] = useState<number>(32768);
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
      setMaxRpm(res.max_requests_per_minute || 0);
      setAllowedHosts(res.allowed_hosts || []);
      setMaxOutputBytes(res.max_output_bytes || 32768);
      setPending(res.pending_approvals || []);
      setSessionApproved(res.session_approved || []);
    } catch {
      // ignore initial load error
    }
  }, []);

  useEffect(() => {
    load();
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
          max_requests_per_minute: maxRpm,
          allowed_hosts: allowedHosts,
          max_output_bytes: maxOutputBytes,
        }),
      });
      message.success('安全防护配置已保存并立即生效');
      load();
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setSaving(false);
    }
  };

  const handleDecide = async (id: string, decision: 'approve_once' | 'approve_session' | 'deny') => {
    try {
      await apiFetch(`/api/admin/approvals/${encodeURIComponent(id)}/decide`, {
        method: 'POST',
        body: JSON.stringify({ decision }),
      });
      message.success(decision === 'deny' ? '已拒绝该调用' : '已放行该调用');
      load();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleClearSession = async () => {
    try {
      await apiFetch('/api/admin/approvals/clear-session', { method: 'POST' });
      message.success('已清空本会话临时放行记录');
      load();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  if (!redaction || !approval) return null;

  return (
    <Card
      size="small"
      title={
        <Space size={8}>
          <SafetyCertificateOutlined />
          <span>运行时安全防护（出参脱敏 · 实时人工审批）</span>
        </Space>
      }
      extra={
        <Button type="primary" size="small" icon={<SaveOutlined />} loading={saving} onClick={handleSave}>
          保存防护设置
        </Button>
      }
    >
      <Row gutter={[16, 16]}>
        <Col xs={24} lg={12}>
          <Card
            size="small"
            type="inner"
            title="出参敏感信息脱敏（Secret / PII Redaction）"
            extra={
              <Switch
                checked={redaction.enabled}
                onChange={(v) => setRedaction({ ...redaction, enabled: v })}
                checkedChildren="已开启"
                unCheckedChildren="已关闭"
              />
            }
          >
            <Space direction="vertical" size={12} style={{ width: '100%' }}>
              <div className="text-12 text-secondary">
                在所有核心工具、外部插件和上游 MCP 的结果返回给 AI 前自动打码，防止 `.env` 密钥、云凭据与私钥泄露。
              </div>
              <Space size={24} wrap>
                <Space size={8}>
                  <Switch
                    size="small"
                    disabled={!redaction.enabled}
                    checked={redaction.redact_secrets}
                    onChange={(v) => setRedaction({ ...redaction, redact_secrets: v })}
                  />
                  <span className="text-13">掩码密钥/Token/PEM（推荐）</span>
                </Space>
                <Space size={8}>
                  <Switch
                    size="small"
                    disabled={!redaction.enabled}
                    checked={redaction.redact_pii}
                    onChange={(v) => setRedaction({ ...redaction, redact_pii: v })}
                  />
                  <span className="text-13">掩码邮箱/手机/银行卡 (PII)</span>
                </Space>
              </Space>
              <div>
                <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                  自定义正则规则（命中后替换为 `[REDACTED:CUSTOM]`）
                </div>
                <Select
                  mode="tags"
                  style={{ width: '100%' }}
                  disabled={!redaction.enabled}
                  placeholder="输入正则后回车添加"
                  value={redaction.custom_patterns}
                  onChange={(v) => setRedaction({ ...redaction, custom_patterns: v })}
                />
              </div>
              <div>
                <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                  脱敏白名单（包含以下字面值时跳过脱敏）
                </div>
                <Select
                  mode="tags"
                  style={{ width: '100%' }}
                  disabled={!redaction.enabled}
                  placeholder="例如 test@example.com"
                  value={redaction.allowlist}
                  onChange={(v) => setRedaction({ ...redaction, allowlist: v })}
                />
              </div>
              <Space align="center" size={12}>
                <span className="text-13">单令牌频率上限（次/分钟，0=不限）：</span>
                <InputNumber
                  size="small"
                  min={0}
                  max={10000}
                  value={maxRpm}
                  onChange={(v) => setMaxRpm(v ?? 0)}
                />
              </Space>
            </Space>
          </Card>
        </Col>

        <Col xs={24} lg={12}>
          <Card
            size="small"
            type="inner"
            title="高危操作实时审批（HITL Approval）"
            extra={
              <Switch
                checked={approval.enabled}
                onChange={(v) => setApproval({ ...approval, enabled: v })}
                checkedChildren="已开启"
                unCheckedChildren="已关闭"
              />
            }
          >
            <Space direction="vertical" size={12} style={{ width: '100%' }}>
              <div className="text-12 text-secondary">
                开启后，远端 AI 调用高危工具或命中危险关键词时将挂起等待你在控制台顶部横幅点击放行或拒绝。
              </div>
              <Space align="center" size={12}>
                <span className="text-13">审批等待超时（秒）：</span>
                <InputNumber
                  size="small"
                  min={10}
                  max={300}
                  disabled={!approval.enabled}
                  value={approval.timeout_secs}
                  onChange={(v) => setApproval({ ...approval, timeout_secs: v || 60 })}
                />
              </Space>
              <div>
                <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                  必须人工审批的工具
                </div>
                <Select
                  mode="tags"
                  style={{ width: '100%' }}
                  disabled={!approval.enabled}
                  value={approval.require_approval_tools}
                  options={SUGGESTED_TOOLS.map((t) => ({ label: t, value: t }))}
                  onChange={(v) => setApproval({ ...approval, require_approval_tools: v })}
                />
              </div>
              <div>
                <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                  触发审批的高危参数关键词（不区分大小写，自动排除只读工具）
                </div>
                <Select
                  mode="tags"
                  style={{ width: '100%' }}
                  disabled={!approval.enabled}
                  value={approval.require_approval_keywords}
                  onChange={(v) => setApproval({ ...approval, require_approval_keywords: v })}
                />
              </div>
              <Space size={12} align="center">
                <Switch
                  size="small"
                  disabled={!approval.enabled}
                  checked={approval.desktop_notify}
                  onChange={(v) => setApproval({ ...approval, desktop_notify: v })}
                />
                <span className="text-13">触发审批时弹出 Windows 桌面通知气泡</span>
              </Space>
              <div>
                <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                  远程审批提醒 Webhook（可选，支持飞书/钉钉/企微/Slack 机器人地址）
                </div>
                <Input
                  size="small"
                  disabled={!approval.enabled}
                  placeholder="https://open.feishu.cn/open-apis/bot/v2/hook/..."
                  value={approval.webhook_url}
                  onChange={(e) => setApproval({ ...approval, webhook_url: e.target.value })}
                />
              </div>
              {sessionApproved.length > 0 && (
                <Space wrap size={6}>
                  <span className="text-12 text-secondary">本会话已临时放行：</span>
                  {sessionApproved.map(([tok, tool]) => (
                    <Tag key={`${tok}:${tool}`} color="green">
                      {tok} · {tool}
                    </Tag>
                  ))}
                  <Popconfirm
                    title="清空本会话所有临时放行记录？"
                    onConfirm={handleClearSession}
                  >
                    <Button size="small" type="link" danger>
                      清空
                    </Button>
                  </Popconfirm>
                </Space>
              )}
            </Space>
          </Card>
        </Col>
      </Row>

      <Card
        size="small"
        style={{ marginTop: 12 }}
        title="MCP 传输与输出预算防护（DNS Rebinding Host 白名单 & 全局响应字节上限）"
      >
        <Row gutter={[12, 12]}>
          <Col xs={24} md={16}>
            <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
              允许访问 /mcp 的 Host 白名单（留空不限制，支持精确域名或 *.blank8.win，防 DNS Rebinding）：
            </div>
            <Select
              mode="tags"
              size="small"
              style={{ width: '100%' }}
              placeholder="例如 127.0.0.1, localhost, box.blank8.win, *.blank8.win"
              value={allowedHosts}
              onChange={setAllowedHosts}
            />
          </Col>
          <Col xs={24} md={8}>
            <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
              全局 MCP 工具响应字节上限（4096 - 524288 B）：
            </div>
            <InputNumber
              size="small"
              style={{ width: '100%' }}
              min={4096}
              max={524288}
              step={4096}
              value={maxOutputBytes}
              onChange={(v) => setMaxOutputBytes(v || 32768)}
            />
          </Col>
        </Row>
      </Card>

      {pending.length > 0 && (
        <div style={{ marginTop: 12 }}>
          <Space direction="vertical" size={8} style={{ width: '100%' }}>
            {pending.map((item) => (
              <Alert
                key={item.id}
                type="warning"
                showIcon
                icon={<SafetyOutlined />}
                message={
                  <Space wrap>
                    <strong>待审批：{item.tool_name}</strong>
                    <Tag>{item.token_name}</Tag>
                    {item.workspace && <Tag color="blue">{item.workspace}</Tag>}
                    <span className="text-12 text-secondary">{item.reason}</span>
                  </Space>
                }
                description={
                  <Typography.Text code style={{ fontSize: 12 }}>
                    {item.args_summary}
                  </Typography.Text>
                }
                action={
                  <Space size={6}>
                    <Button
                      size="small"
                      type="primary"
                      icon={<CheckOutlined />}
                      onClick={() => handleDecide(item.id, 'approve_once')}
                    >
                      放行本次
                    </Button>
                    <Button
                      size="small"
                      onClick={() => handleDecide(item.id, 'approve_session')}
                    >
                      本会话放行
                    </Button>
                    <Button
                      size="small"
                      danger
                      icon={<CloseOutlined />}
                      onClick={() => handleDecide(item.id, 'deny')}
                    >
                      拒绝
                    </Button>
                  </Space>
                }
              />
            ))}
          </Space>
        </div>
      )}
    </Card>
  );
};
