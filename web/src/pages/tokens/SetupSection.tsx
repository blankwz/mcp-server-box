import { useMemo, useState } from 'react';
import { Button, Checkbox, Input, Modal, Radio, Segmented, message } from 'antd';
import {
  CheckOutlined,
  CopyOutlined,
  DownloadOutlined,
  FolderAddOutlined,
  FolderOpenOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../../api';
import { Banner, CodeBlock, Section } from '../../components/ui';
import { DirBrowserModal } from '../workspaces/DirBrowserModal';
import type { UnifiedConnection } from './ConnectionDetailDrawer';
import {
  CLIENT_OPTIONS,
  ClientKind,
  buildCommandMarkdown,
  buildMcpConfigJson,
  buildSkillMarkdown,
  downloadAgentZip,
  getClientMeta,
} from './exportHelpers';
import styles from './tokens.module.css';

export interface SetupSectionProps {
  connection: UnifiedConnection;
  mcpUrl: string;
  secretText: string;
}

export function SetupSection({ connection, mcpUrl, secretText }: SetupSectionProps) {
  const isOAuth = connection.kind === 'oauth';
  const [clientKind, setClientKind] = useState<ClientKind>('cursor');
  const [deployMode, setDeployMode] = useState<'remote' | 'local'>('remote');
  const [targetDir, setTargetDir] = useState('~');
  const [browseOpen, setBrowseOpen] = useState(false);
  const [includeMcp, setIncludeMcp] = useState(true);
  const [includeSkills, setIncludeSkills] = useState(true);
  const [includeCommand, setIncludeCommand] = useState(true);
  const [writing, setWriting] = useState(false);
  const [copiedCfg, setCopiedCfg] = useState(false);
  const [showOAuthCreds, setShowOAuthCreds] = useState(false);

  const activeClient: ClientKind = isOAuth ? 'gemini_web' : clientKind;
  const clientMeta = getClientMeta(activeClient);
  const isLocalhostUrl = mcpUrl.includes('127.0.0.1') || mcpUrl.includes('localhost');

  const configSnippet = useMemo(() => {
    if (activeClient === 'gemini_web') {
      if (!showOAuthCreds) {
        return `MCP 地址：${mcpUrl}\n\n接入步骤（推荐 · 自动回调模式）：\n1. 在 Gemini 网页版 Custom Connector 中直接填写上方 MCP 地址即可（无需填写 Client ID / Client Secret）。\n2. 保存后浏览器会自动弹出本机授权回调页，输入管理员密码并选择权限方案即可完成关联。\n3. 接入后建议在 Gemini 网页版「自定义 → 关联应用 → 你的应用」中将权限设为「始终允许」。`;
      }
      const cid = connection.kind === 'oauth' ? connection.item.client_id : '<请创建网页版连接>';
      return `MCP 地址：${mcpUrl}\nClient ID：${cid}\nClient Secret：${secretText}\n\n提示（手动凭证模式）：\n1. 若客户端要求手动填写凭证，可将以上三项填入 Custom Connector（填入后无需自动动态注册）。\n2. 接入后建议在 Gemini 网页版「自定义 → 关联应用 → 你的应用」中将所有权限设置为「始终允许」。`;
    }
    return buildMcpConfigJson(activeClient, mcpUrl, secretText);
  }, [activeClient, mcpUrl, secretText, connection, showOAuthCreds]);

  const handleCopyCfg = async () => {
    try {
      await navigator.clipboard.writeText(configSnippet);
      setCopiedCfg(true);
      window.setTimeout(() => setCopiedCfg(false), 1500);
    } catch {
      message.error('复制失败，请手动复制');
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
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '写入失败');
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
          <div className="mb-stack-8">
            <div className="mb-text-xs mb-muted">
              检测到 {existing.length} 个已存在文件，请选择处理方式：
            </div>
            <Radio.Group defaultValue="merge" onChange={(e) => (mode = e.target.value)}>
              <div className="mb-stack-8">
                <Radio value="merge">智能合并（推荐，保留其他 AI 配置）</Radio>
                <Radio value="overwrite">覆盖已有文件</Radio>
                <Radio value="skip">跳过已存在文件</Radio>
              </div>
            </Radio.Group>
          </div>
        ),
        onOk: () => executeWrite(dir, mode),
      });
    } catch (e: unknown) {
      setWriting(false);
      message.error(e instanceof Error ? e.message : '预检失败');
    }
  };

  return (
    <div data-focus-id="connection-setup-section">
      <Section
        title="3. 在 AI 所在电脑上接入"
        description="复制配置文件、下载 ZIP 配置包，或一键写入到同机 AI 目录。"
      >
        <div className="mb-stack-12">
          {!isOAuth && (
            <>
              <div className={styles.clientChips}>
                {CLIENT_OPTIONS.filter((c) => c.key !== 'gemini_web').map((c) => (
                  <button
                    key={c.key}
                    type="button"
                    className={
                      activeClient === c.key
                        ? `${styles.clientChip} ${styles.clientChipActive}`
                        : styles.clientChip
                    }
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
                  { label: 'AI 在另一台电脑（远程控制）', value: 'remote' },
                  { label: 'AI 就在本机运行（同机使用）', value: 'local' },
                ]}
              />
            </>
          )}

          {deployMode === 'remote' && !isOAuth && isLocalhostUrl && (
            <Banner tone="warning">
              当前地址为本机地址 <code className="mb-mono">{mcpUrl}</code>
              。从另一台电脑远程控制时，请替换为公网 HTTPS 隧道或局域网地址。
            </Banner>
          )}

          {activeClient === 'gemini_web' && (
            <Checkbox
              checked={showOAuthCreds}
              onChange={(e) => setShowOAuthCreds(e.target.checked)}
            >
              <span className="mb-text-xs">
                显示 Client ID 与 Client Secret（默认直接填地址回调即可，仅手动配置时勾选）
              </span>
            </Checkbox>
          )}

          <CodeBlock
            code={configSnippet}
            language={activeClient === 'gemini_web' ? 'text' : 'json'}
            title={activeClient === 'gemini_web' ? 'Gemini 网页版配置' : clientMeta.mcpPath}
            maxHeight={200}
          />

          {activeClient === 'gemini_web' && (
            <Banner tone="info">
              在 Gemini 网页版避免每次询问：进入 <strong>自定义 → 关联应用 → 你的应用</strong>
              ，将所有权限设为「始终允许」。
            </Banner>
          )}

          {!isOAuth && (
            <div className="mb-subtle-box mb-stack-12">
              <div className="mb-text-xs mb-fw-500">
                {deployMode === 'remote'
                  ? '下载配置包，解压到「AI 所在电脑」的任意会话文件夹（或 ~），在该文件夹开启 AI 即可控制本机：'
                  : '选择本机用于开启 AI 会话的目录（如 ~）：'}
              </div>

              <div className="mb-stack-8">
                <Checkbox checked={includeMcp} onChange={(e) => setIncludeMcp(e.target.checked)}>
                  <span className="mb-text-xs">
                    MCP 接入配置 <code className="mb-mono mb-muted">({clientMeta.mcpPath})</code>
                  </span>
                </Checkbox>
                <Checkbox
                  checked={includeSkills}
                  onChange={(e) => setIncludeSkills(e.target.checked)}
                >
                  <span className="mb-text-xs">
                    AI 协作规范 Skill{' '}
                    <code className="mb-mono mb-muted">({clientMeta.skillPath})</code>
                  </span>
                </Checkbox>
                {clientMeta.cmdPath && (
                  <Checkbox
                    checked={includeCommand}
                    onChange={(e) => setIncludeCommand(e.target.checked)}
                  >
                    <span className="mb-text-xs">
                      /box 快捷斜杠命令{' '}
                      <code className="mb-mono mb-muted">({clientMeta.cmdPath})</code>
                    </span>
                  </Checkbox>
                )}
              </div>

              {deployMode === 'local' && (
                <div className="mb-stack-8">
                  <div className={styles.fieldLabel}>本机 AI 会话目录（推荐 ~）</div>
                  <Input
                    value={targetDir}
                    onChange={(e) => setTargetDir(e.target.value)}
                    placeholder="例如 ~（全局生效）或本机会话目录"
                    addonAfter={
                      <span className={styles.browseAddon} onClick={() => setBrowseOpen(true)}>
                        <FolderOpenOutlined />
                        浏览
                      </span>
                    }
                  />
                  <div className="mb-row">
                    <Button size="small" onClick={() => setTargetDir('~')}>
                      用户主目录 (~)
                    </Button>
                  </div>
                </div>
              )}

              <div className="mb-row-wrap">
                {deployMode === 'remote' ? (
                  <Button
                    icon={<DownloadOutlined />}
                    onClick={() => downloadAgentZip(activeClient, mcpUrl, secretText)}
                  >
                    下载配置包 ZIP
                  </Button>
                ) : (
                  <Button
                    icon={<FolderAddOutlined />}
                    loading={writing}
                    onClick={() => void handleWriteToLocalAI()}
                  >
                    写入到本机 AI 目录…
                  </Button>
                )}
                <Button
                  icon={copiedCfg ? <CheckOutlined /> : <CopyOutlined />}
                  onClick={() => void handleCopyCfg()}
                >
                  {copiedCfg ? '已复制' : '复制配置'}
                </Button>
              </div>
            </div>
          )}
        </div>
      </Section>

      <DirBrowserModal
        open={browseOpen}
        initialPath={targetDir === '~' ? undefined : targetDir}
        onCancel={() => setBrowseOpen(false)}
        onConfirm={(dir) => {
          setTargetDir(dir);
          setBrowseOpen(false);
        }}
      />
    </div>
  );
}
