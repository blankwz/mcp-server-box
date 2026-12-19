import React, { useMemo, useState } from 'react';
import {
  Button,
  Checkbox,
  Collapse,
  Descriptions,
  Drawer,
  Input,
  InputNumber,
  Modal,
  Radio,
  Segmented,
  Select,
  Space,
  Tag,
  Typography,
  message,
} from 'antd';
import {
  CheckOutlined,
  CopyOutlined,
  DownloadOutlined,
  EyeInvisibleOutlined,
  EyeOutlined,
  FolderAddOutlined,
  FolderOpenOutlined,
  RedoOutlined,
} from '@ant-design/icons';
import {
  AuditRecord,
  OAuthClientItem,
  PolicyProfile,
  TokenItem,
  WorkspaceItem,
  apiFetch,
} from '../../api';
import { CodeBlock, EffectiveAccess, RelativeTime, StatusDot } from '../../components/ui';
import { useNavigation } from '../../utils/navigation';
import {
  TOOL_VERB_MAP,
  extractTargetFromArgs,
  getPolicyDisplayName,
} from '../../utils/terminology';
import { DirBrowserModal } from '../workspaces/DirBrowserModal';
import {
  CLIENT_OPTIONS,
  ClientKind,
  buildCommandMarkdown,
  buildMcpConfigJson,
  buildSkillMarkdown,
  downloadAgentZip,
  getClientMeta,
} from './exportHelpers';

export type UnifiedConnection =
  | { kind: 'token'; item: TokenItem }
  | { kind: 'oauth'; item: OAuthClientItem; linkedTokens?: TokenItem[] };

export interface ConnectionDetailDrawerProps {
  connection: UnifiedConnection | null;
  policies: PolicyProfile[];
  workspaces: WorkspaceItem[];
  audits: AuditRecord[];
  mcpUrl: string;
  onClose: () => void;
  onChangePolicy: (tokenId: string, policyId: string) => Promise<void>;
  onChangeWorkspaces: (tokenId: string, allowedWorkspaces: string[]) => Promise<void>;
  onChangeOAuthConfig?: (
    clientId: string,
    patch: { default_policy_id?: string; allowed_workspaces?: string[] }
  ) => Promise<void>;
  onRevokeToken?: (tokenId: string) => Promise<void>;
  onRestoreToken?: (tokenId: string) => Promise<void>;
  onReload: () => void;
}

export const ConnectionDetailDrawer: React.FC<ConnectionDetailDrawerProps> = ({
  connection,
  policies,
  workspaces,
  audits,
  mcpUrl,
  onClose,
  onChangePolicy,
  onChangeWorkspaces,
  onChangeOAuthConfig,
  onRevokeToken,
  onRestoreToken,
  onReload,
}) => {
  const { navigate } = useNavigation();
  const [clientKind, setClientKind] = useState<ClientKind>('cursor');
  const [deployMode, setDeployMode] = useState<'remote' | 'local'>('remote');
  const [targetDir, setTargetDir] = useState('~');
  const [browseOpen, setBrowseOpen] = useState(false);
  const [includeMcp, setIncludeMcp] = useState(true);
  const [includeSkills, setIncludeSkills] = useState(true);
  const [includeCommand, setIncludeCommand] = useState(true);
  const [writing, setWriting] = useState(false);

  const [revealSecret, setRevealSecret] = useState(false);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const [customDays, setCustomDays] = useState<number | null>(30);
  const [savingExpires, setSavingExpires] = useState(false);

  const isOAuth = connection?.kind === 'oauth';
  const linkedTokens = connection?.kind === 'oauth' ? connection.linkedTokens || [] : [];
  const primaryLinkedToken = useMemo(() => {
    if (!isOAuth || linkedTokens.length === 0) return null;
    return linkedTokens.find((t) => !t.revoked) || linkedTokens[0];
  }, [isOAuth, linkedTokens]);
  const activeRuntimeToken: TokenItem | null =
    connection?.kind === 'token' ? connection.item : primaryLinkedToken;

  const connName = connection ? connection.item.name : '';
  const policyId = connection
    ? connection.kind === 'token'
      ? connection.item.policy_id
      : connection.item.default_policy_id
    : 'low';
  const allowedWs = connection ? connection.item.allowed_workspaces || [] : [];
  const isDisabled =
    connection?.kind === 'token'
      ? connection.item.revoked
      : Boolean(primaryLinkedToken && primaryLinkedToken.revoked);

  const activeClient: ClientKind = isOAuth ? 'gemini_web' : clientKind;
  const clientMeta = getClientMeta(activeClient);

  const accessibleFolders = useMemo(() => {
    if (allowedWs.length === 0) return workspaces;
    return workspaces.filter((w) => allowedWs.includes(w.name));
  }, [workspaces, allowedWs]);

  const currentPolicy = useMemo(
    () => policies.find((p) => p.id === policyId),
    [policies, policyId]
  );

  const recentRecords = useMemo(() => {
    const matchNames = isOAuth ? new Set([connName, `oauth:${connName}`]) : new Set([connName]);
    return audits.filter((a) => matchNames.has(a.token_name)).slice(0, 10);
  }, [audits, connName, isOAuth]);

  const secretText =
    connection?.kind === 'token'
      ? connection.item.token || '<YOUR_KEY>'
      : connection?.item.client_secret || '<YOUR_CLIENT_SECRET>';

  const configSnippet = useMemo(() => {
    if (activeClient === 'gemini_web') {
      const cid = connection?.kind === 'oauth' ? connection.item.client_id : '<请创建网页版连接>';
      return `MCP 地址：${mcpUrl}\nClient ID：${cid}\nClient Secret：${secretText}\n\n提示：\n1. 在 Gemini 网页版 Custom Connector 中填入以上信息（公网访问需将本机服务通过 HTTPS 隧道暴露）。\n2. 接入后建议在 Gemini 网页版关闭重复询问：自定义 → 关联应用 → 点击你的应用 → 将所有权限设置为「始终允许」。`;
    }
    return buildMcpConfigJson(activeClient, mcpUrl, secretText);
  }, [activeClient, mcpUrl, secretText, connection]);

  const handleCopy = async (text: string, key: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedKey(key);
      window.setTimeout(() => setCopiedKey(null), 1500);
    } catch {
      message.error('复制失败，请手动复制');
    }
  };

  const handleUpdateExpires = async (days: number | null) => {
    if (!activeRuntimeToken) return;
    setSavingExpires(true);
    try {
      await apiFetch(`/api/admin/tokens/${activeRuntimeToken.id}/expires`, {
        method: 'PUT',
        body: JSON.stringify({ expires_in_days: days }),
      });
      message.success(days ? `已更新有效期为 ${days} 天后过期` : '已更新为永不过期');
      onReload();
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setSavingExpires(false);
    }
  };

  const executeWrite = async (dir: string, conflictMode: 'merge' | 'overwrite' | 'skip') => {
    setWriting(true);
    try {
      const res = await apiFetch<{ files: { path: string; action: string }[] }>(
        '/api/admin/export-agent-bundle',
        {
          method: 'POST',
          body: JSON.stringify({
            agent: activeClient,
            target_dir: dir,
            mcp_json_content: buildMcpConfigJson(activeClient, mcpUrl, secretText),
            skill_content: buildSkillMarkdown(activeClient),
            command_content: buildCommandMarkdown(),
            include_mcp: includeMcp,
            include_skills: includeSkills,
            include_command: includeCommand,
            mcp_conflict_mode: conflictMode,
            dry_run: false,
          }),
        }
      );
      message.success(`已写入 ${res.files.length} 个文件到本机目录 ${dir}`);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setWriting(false);
    }
  };

  const handleWriteToLocalAI = async () => {
    if (!includeMcp && !includeSkills && !includeCommand) {
      message.warning('请至少勾选一项要写入的文件');
      return;
    }
    const dir = targetDir.trim();
    if (!dir) {
      message.warning('请先选择本机上用于开启 AI 会话的目录（如 ~）');
      return;
    }
    setWriting(true);
    try {
      const dry = await apiFetch<{ files: { kind: string; path: string; exists: boolean }[] }>(
        '/api/admin/export-agent-bundle',
        {
          method: 'POST',
          body: JSON.stringify({
            agent: activeClient,
            target_dir: dir,
            include_mcp: includeMcp,
            include_skills: includeSkills,
            include_command: includeCommand,
            dry_run: true,
          }),
        }
      );
      const existing = dry.files.filter((f) => f.exists);
      setWriting(false);
      if (existing.length === 0) {
        await executeWrite(dir, 'merge');
        return;
      }
      let mode: 'merge' | 'overwrite' | 'skip' = 'merge';
      Modal.confirm({
        title: '目标目录已存在配置文件',
        okText: '继续写入',
        cancelText: '取消',
        content: (
          <Space direction="vertical" size={10} style={{ width: '100%', marginTop: 8 }}>
            <div className="text-12 text-secondary">
              检测到 {existing.length} 个已存在文件，请选择处理方式：
            </div>
            <Radio.Group defaultValue="merge" onChange={(e) => (mode = e.target.value)}>
              <Space direction="vertical" size={6}>
                <Radio value="merge">智能合并（推荐，保留其他 AI 配置）</Radio>
                <Radio value="overwrite">覆盖已有文件</Radio>
                <Radio value="skip">跳过已存在文件</Radio>
              </Space>
            </Radio.Group>
          </Space>
        ),
        onOk: () => executeWrite(dir, mode),
      });
    } catch (e: any) {
      setWriting(false);
      message.error(e.message);
    }
  };

  const isLocalhostUrl = mcpUrl.includes('127.0.0.1') || mcpUrl.includes('localhost');

  return (
    <>
      <Drawer
        title={
          connection ? (
            <Space size={8}>
              <span>{connName}</span>
              {isOAuth && <Tag color="geekblue">网页版连接</Tag>}
              {isDisabled && <Tag color="default">已停用</Tag>}
            </Space>
          ) : (
            '连接详情'
          )
        }
        extra={
          activeRuntimeToken && isDisabled && onRestoreToken ? (
            <Button
              type="primary"
              size="small"
              icon={<RedoOutlined />}
              onClick={() => onRestoreToken(activeRuntimeToken.id)}
            >
              重新启用
            </Button>
          ) : null
        }
        open={!!connection}
        onClose={onClose}
        width={640}
      >
        {connection && (
          <Space direction="vertical" size={24} style={{ width: '100%' }}>
            {/* 1. 它能做什么 */}
            <div>
              <div className="text-14 fw-600 text-primary" style={{ marginBottom: 12 }}>
                1. 它能操作本机（被控端）的哪些资源
              </div>
              <Space direction="vertical" size={12} style={{ width: '100%' }}>
                <div style={{ display: 'flex', gap: 12, flexWrap: 'wrap' }}>
                  <div style={{ flex: 1, minWidth: 200 }}>
                    <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                      权限方案
                    </div>
                    <Select
                      style={{ width: '100%' }}
                      value={policyId}
                      disabled={isDisabled}
                      onChange={(v) => {
                        if (connection.kind === 'token') {
                          onChangePolicy(connection.item.id, v);
                        } else if (onChangeOAuthConfig) {
                          onChangeOAuthConfig(connection.item.client_id, { default_policy_id: v });
                        }
                      }}
                      options={policies.map((p) => ({
                        value: p.id,
                        label: getPolicyDisplayName(p.id, p.name),
                      }))}
                    />
                  </div>
                  <div style={{ flex: 1, minWidth: 220 }}>
                    <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                      可访问的本机文件夹（留空表示全部）
                    </div>
                    <Select
                      mode="multiple"
                      style={{ width: '100%' }}
                      placeholder="全部本机项目文件夹"
                      value={allowedWs}
                      disabled={isDisabled}
                      onChange={(vals) => {
                        if (connection.kind === 'token') {
                          onChangeWorkspaces(connection.item.id, vals);
                        } else if (onChangeOAuthConfig) {
                          onChangeOAuthConfig(connection.item.client_id, { allowed_workspaces: vals });
                        }
                      }}
                      options={workspaces.map((w) => ({
                        value: w.name,
                        label: `${w.name}（${w.permission === 'RW' ? '可修改' : '只读'}）`,
                      }))}
                    />
                  </div>
                </div>

                <div className="surface-subtle">
                  <div className="text-12 text-secondary" style={{ marginBottom: 8 }}>
                    实际生效权限（悬停查看原因并一键修复）：
                  </div>
                  <EffectiveAccess
                    mode="by-folder"
                    folders={accessibleFolders}
                    policy={currentPolicy}
                    onUpdated={onReload}
                  />
                </div>
              </Space>
            </div>

            {/* 2. 怎么在 AI 所在电脑上接入 */}
            <div data-focus-id="connection-setup-section">
              <div className="text-14 fw-600 text-primary" style={{ marginBottom: 12 }}>
                2. 在 AI 所在电脑（控制端）上接入
              </div>
              <Space direction="vertical" size={12} style={{ width: '100%' }}>
                {!isOAuth && (
                  <>
                    <div className="chip-group">
                      {CLIENT_OPTIONS.filter((c) => c.key !== 'gemini_web').map((c) => (
                        <button
                          key={c.key}
                          type="button"
                          className={`chip-btn ${activeClient === c.key ? 'chip-btn-active' : ''}`}
                          onClick={() => setClientKind(c.key)}
                        >
                          {c.name}
                        </button>
                      ))}
                    </div>

                    <Segmented
                      block
                      value={deployMode}
                      onChange={(v) => setDeployMode(v as 'remote' | 'local')}
                      options={[
                        { label: 'AI 在另一台电脑（远程控制本机）', value: 'remote' },
                        { label: 'AI 就在本机运行（同机使用）', value: 'local' },
                      ]}
                    />
                  </>
                )}

                {deployMode === 'remote' && !isOAuth && isLocalhostUrl && (
                  <div className="surface-warn text-12 text-primary">
                    当前地址为本机地址 <code className="font-mono">{mcpUrl}</code>。从另一台电脑远程控制时，请先通过公网 HTTPS 隧道或局域网 IP 访问本控制台，或在配置中把地址替换为本机的公网/局域网地址。
                  </div>
                )}

                <CodeBlock
                  code={configSnippet}
                  language={activeClient === 'gemini_web' ? 'text' : 'json'}
                  title={activeClient === 'gemini_web' ? 'Gemini 网页版配置' : clientMeta.mcpPath}
                  maxHeight={200}
                />

                {activeClient === 'gemini_web' && (
                  <div className="surface-warn text-12 text-primary" style={{ lineHeight: 1.7 }}>
                    <div className="fw-600" style={{ marginBottom: 4 }}>
                      Gemini 网页版权限提醒（避免每次调用弹窗询问）
                    </div>
                    <div>
                      本后台已管控实际权限边界。如需取消 Gemini 侧的重复确认弹窗，请在 Gemini 网页版中操作：
                      <strong>自定义 → 关联应用 → 点击你的应用 → 将所有权限设置为「始终允许」</strong>。
                    </div>
                  </div>
                )}

                {!isOAuth && (
                  <div className="surface-subtle">
                    <Space direction="vertical" size={10} style={{ width: '100%' }}>
                      <div className="text-12 fw-500 text-primary">
                        {deployMode === 'remote'
                          ? '下载配置包，解压到「AI 所在电脑」的任意会话文件夹（或 ~），在该文件夹开启 AI 即可控制本机：'
                          : '仅限 AI 客户端与 MCP Box 在同一台电脑时使用，选择本机用于开启 AI 会话的目录：'}
                      </div>

                      <Space direction="vertical" size={6}>
                        <Checkbox checked={includeMcp} onChange={(e) => setIncludeMcp(e.target.checked)}>
                          <span className="text-12">
                            MCP 接入配置 <code className="font-mono text-secondary">({clientMeta.mcpPath})</code>
                          </span>
                        </Checkbox>
                        <Checkbox checked={includeSkills} onChange={(e) => setIncludeSkills(e.target.checked)}>
                          <span className="text-12">
                            AI 协作规范 Skill <code className="font-mono text-secondary">({clientMeta.skillPath})</code>
                          </span>
                        </Checkbox>
                        {clientMeta.cmdPath && (
                          <Checkbox checked={includeCommand} onChange={(e) => setIncludeCommand(e.target.checked)}>
                            <span className="text-12">
                              /box 快捷斜杠命令 <code className="font-mono text-secondary">({clientMeta.cmdPath})</code>
                            </span>
                          </Checkbox>
                        )}
                      </Space>

                      {deployMode === 'local' && (
                        <div>
                          <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                            本机 AI 会话目录（推荐用户主目录 ~ 或专门新建一个控机文件夹）：
                          </div>
                          <Input
                            value={targetDir}
                            onChange={(e) => setTargetDir(e.target.value)}
                            placeholder="例如 ~（全局生效）或本机用于开启 AI 会话的文件夹"
                            addonAfter={
                              <span
                                style={{ cursor: 'pointer', display: 'inline-flex', alignItems: 'center', gap: 4 }}
                                onClick={() => setBrowseOpen(true)}
                              >
                                <FolderOpenOutlined />
                                浏览
                              </span>
                            }
                          />
                          <Space size={6} wrap style={{ marginTop: 6 }}>
                            <Button size="small" onClick={() => setTargetDir('~')}>
                              用户主目录 (~)
                            </Button>
                          </Space>
                        </div>
                      )}

                      <Space size={8} wrap>
                        {deployMode === 'remote' ? (
                          <Button
                            type="primary"
                            icon={<DownloadOutlined />}
                            onClick={() => downloadAgentZip(activeClient, mcpUrl, secretText)}
                          >
                            下载配置包 ZIP（给 AI 所在电脑）
                          </Button>
                        ) : (
                          <Button
                            type="primary"
                            icon={<FolderAddOutlined />}
                            loading={writing}
                            onClick={handleWriteToLocalAI}
                          >
                            写入到本机 AI 目录…
                          </Button>
                        )}
                        <Button
                          icon={copiedKey === 'cfg' ? <CheckOutlined /> : <CopyOutlined />}
                          onClick={() => handleCopy(configSnippet, 'cfg')}
                        >
                          {copiedKey === 'cfg' ? '已复制' : '复制配置'}
                        </Button>
                      </Space>
                    </Space>
                  </div>
                )}
              </Space>
            </div>

            {/* 3. 最近活动 */}
            <div>
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  marginBottom: 12,
                }}
              >
                <span className="text-14 fw-600 text-primary">3. 最近活动</span>
                <Button
                  type="link"
                  size="small"
                  onClick={() => {
                    onClose();
                    navigate('activity', { conn: connName });
                  }}
                >
                  在活动记录里查看全部 →
                </Button>
              </div>
              {recentRecords.length === 0 ? (
                <div className="surface-subtle text-12 text-secondary">
                  这个连接还没有调用记录。在 AI 所在电脑完成接入后，操作会显示在这里。
                </div>
              ) : (
                <div className="surface-subtle">
                  {recentRecords.map((rec) => {
                    const verb = TOOL_VERB_MAP[rec.tool_name]?.verb || rec.tool_name;
                    const target = extractTargetFromArgs(rec.args_summary);
                    return (
                      <div
                        key={rec.id}
                        style={{
                          display: 'flex',
                          justifyContent: 'space-between',
                          gap: 8,
                          padding: '6px 0',
                          borderBottom: '1px solid var(--border-secondary)',
                        }}
                      >
                        <Space size={8} wrap>
                          <StatusDot
                            status={
                              rec.status === 'ok'
                                ? 'ok'
                                : rec.status === 'blocked'
                                  ? 'error'
                                  : 'warn'
                            }
                          />
                          <span className="text-12 text-primary">
                            {verb} {rec.workspace ? `${rec.workspace} / ` : ''}
                            {target}
                          </span>
                        </Space>
                        <RelativeTime value={rec.timestamp} />
                      </div>
                    );
                  })}
                </div>
              )}
            </div>

            {/* 底部折叠：高级 */}
            <Collapse
              size="small"
              items={[
                {
                  key: 'advanced',
                  label: '高级信息（有效期、密钥与访问限制）',
                  children: (
                    <Descriptions size="small" bordered column={1}>
                      <Descriptions.Item label="服务地址">
                        <Typography.Text code copyable className="font-mono text-12">
                          {mcpUrl}
                        </Typography.Text>
                      </Descriptions.Item>
                      {connection.kind === 'oauth' && (
                        <Descriptions.Item label="Client ID">
                          <Typography.Text code copyable className="font-mono text-12">
                            {connection.item.client_id}
                          </Typography.Text>
                        </Descriptions.Item>
                      )}
                      <Descriptions.Item label="连接密钥">
                        <Space size={6}>
                          <code className="font-mono text-12">
                            {revealSecret ? secretText : `${secretText.slice(0, 8)}••••`}
                          </code>
                          <Button
                            size="small"
                            type="text"
                            icon={revealSecret ? <EyeInvisibleOutlined /> : <EyeOutlined />}
                            onClick={() => setRevealSecret((v) => !v)}
                          />
                          <Button
                            size="small"
                            type="text"
                            icon={copiedKey === 'sec' ? <CheckOutlined /> : <CopyOutlined />}
                            onClick={() => handleCopy(secretText, 'sec')}
                          />
                        </Space>
                      </Descriptions.Item>
                      <Descriptions.Item label="创建时间">
                        <RelativeTime value={connection.item.created_at} className="text-12 text-primary" />
                      </Descriptions.Item>
                      {connection.kind === 'oauth' && (
                        <Descriptions.Item label="授权状态">
                          <Space size={8} wrap>
                            {primaryLinkedToken ? (
                              <>
                                <Tag color={primaryLinkedToken.revoked ? 'default' : 'green'} style={{ margin: 0 }}>
                                  {primaryLinkedToken.revoked ? '已停用授权' : '已授权运行中'}
                                </Tag>
                                <span className="text-12 text-secondary font-mono">
                                  {primaryLinkedToken.name}
                                </span>
                                {!primaryLinkedToken.revoked && onRevokeToken && (
                                  <Button
                                    size="small"
                                    danger
                                    type="link"
                                    style={{ padding: 0, height: 'auto' }}
                                    onClick={() => onRevokeToken(primaryLinkedToken.id)}
                                  >
                                    停用授权
                                  </Button>
                                )}
                                {primaryLinkedToken.revoked && onRestoreToken && (
                                  <Button
                                    size="small"
                                    type="link"
                                    style={{ padding: 0, height: 'auto' }}
                                    onClick={() => onRestoreToken(primaryLinkedToken.id)}
                                  >
                                    重新启用
                                  </Button>
                                )}
                              </>
                            ) : (
                              <Tag color="blue" style={{ margin: 0 }}>
                                待授权（在网页端完成 OAuth 授权后自动签发令牌）
                              </Tag>
                            )}
                          </Space>
                        </Descriptions.Item>
                      )}
                      {activeRuntimeToken && (
                        <>
                          <Descriptions.Item label="过期时间">
                            <Space direction="vertical" size={8} style={{ width: '100%' }}>
                              <div>
                                {activeRuntimeToken.expires_at ? (
                                  <RelativeTime
                                    value={activeRuntimeToken.expires_at}
                                    className="text-12 text-primary"
                                  />
                                ) : (
                                  <span className="text-12 text-primary">永不过期</span>
                                )}
                              </div>
                              <Space size={6} wrap>
                                <Button
                                  size="small"
                                  loading={savingExpires}
                                  onClick={() => handleUpdateExpires(null)}
                                >
                                  设为永不过期
                                </Button>
                                <Button
                                  size="small"
                                  loading={savingExpires}
                                  onClick={() => handleUpdateExpires(7)}
                                >
                                  7 天
                                </Button>
                                <Button
                                  size="small"
                                  loading={savingExpires}
                                  onClick={() => handleUpdateExpires(30)}
                                >
                                  30 天
                                </Button>
                                <InputNumber
                                  size="small"
                                  min={1}
                                  max={3650}
                                  value={customDays}
                                  onChange={setCustomDays}
                                  style={{ width: 76 }}
                                />
                                <Button
                                  size="small"
                                  type="primary"
                                  loading={savingExpires}
                                  disabled={!customDays}
                                  onClick={() => customDays && handleUpdateExpires(customDays)}
                                >
                                  应用天数
                                </Button>
                              </Space>
                            </Space>
                          </Descriptions.Item>
                          <Descriptions.Item label="IP 限制">
                            {activeRuntimeToken.ip_whitelist?.length
                              ? activeRuntimeToken.ip_whitelist.join(', ')
                              : '不限制'}
                          </Descriptions.Item>
                        </>
                      )}
                      {connection.kind === 'oauth' && (
                        <Descriptions.Item label="回调地址">
                          {connection.item.redirect_uris?.length
                            ? connection.item.redirect_uris.join(', ')
                            : '自动允许标准 HTTPS 回调'}
                        </Descriptions.Item>
                      )}
                    </Descriptions>
                  ),
                },
              ]}
            />
          </Space>
        )}
      </Drawer>

      <DirBrowserModal
        open={browseOpen}
        initialPath={targetDir === '~' ? undefined : targetDir}
        onCancel={() => setBrowseOpen(false)}
        onConfirm={(dir) => {
          setTargetDir(dir);
          setBrowseOpen(false);
        }}
      />
    </>
  );
};
