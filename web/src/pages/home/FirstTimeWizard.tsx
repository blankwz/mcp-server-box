import React, { useEffect, useState } from 'react';
import { Button, Card, Checkbox, Col, Input, Row, Segmented, Space, Steps, Tag, message } from 'antd';
import {
  CheckCircleOutlined,
  CopyOutlined,
  DownloadOutlined,
  FolderAddOutlined,
  FolderOpenOutlined,
  FolderOutlined,
  LoadingOutlined,
  StopOutlined,
} from '@ant-design/icons';
import { AuditRecord, WorkspaceItem, apiFetch } from '../../api';
import { CodeBlock } from '../../components/ui';
import { useNavigation } from '../../utils/navigation';
import { DirBrowserModal } from '../workspaces/DirBrowserModal';
import {
  CLIENT_OPTIONS,
  ClientKind,
  buildCommandMarkdown,
  buildMcpConfigJson,
  buildSkillMarkdown,
  downloadAgentZip,
  getClientMeta,
} from '../tokens/exportHelpers';

const PERM_CARDS = [
  {
    id: 'low',
    title: '只看',
    can: ['读取本机项目文件和图片', '全文搜索代码与大纲', '排查本机端口、日志与系统状态'],
    cannot: ['不能修改或删除文件', '不能运行命令', '不能操作桌面'],
  },
  {
    id: 'medium',
    title: '可修改',
    can: ['包含「只看」的全部能力', '修改此本机项目文件夹的代码', '每次改动自动留档，随时撤销'],
    cannot: ['不能改其他只读文件夹', '不能运行危险命令', '不能操作桌面'],
  },
  {
    id: 'full',
    title: '完全控制',
    can: ['包含「可修改」的全部能力', '运行允许列表中的命令与终端', '启动后台程序与桌面截屏'],
    cannot: ['仍受高危命令拦截保护', '仍受全局「暂停所有 AI」约束', '不可越过文件夹边界'],
  },
];

export interface FirstTimeWizardProps {
  existingFolders: WorkspaceItem[];
  mcpUrl: string;
  onDismiss: () => void;
  onCompleted: () => void;
}

export const FirstTimeWizard: React.FC<FirstTimeWizardProps> = ({
  existingFolders,
  mcpUrl,
  onDismiss,
  onCompleted,
}) => {
  const { setGlobalWriteMode } = useNavigation();

  const [step, setStep] = useState(0);
  // 被控端（本机 MCP Box 所在电脑）要开放给 AI 的文件夹
  const [folderPath, setFolderPath] = useState(existingFolders[0]?.path || '');
  const [folderName, setFolderName] = useState(existingFolders[0]?.name || '');
  const [browseControlledOpen, setBrowseControlledOpen] = useState(false);

  // 控制端（AI 所在电脑）的接入方式
  const [clientKind, setClientKind] = useState<ClientKind>('cursor');
  const [policyId, setPolicyId] = useState('low');
  const [deployMode, setDeployMode] = useState<'remote' | 'local'>('remote');
  const [aiSessionDir, setAiSessionDir] = useState('~');
  const [browseAiDirOpen, setBrowseAiDirOpen] = useState(false);

  const [includeMcp, setIncludeMcp] = useState(true);
  const [includeSkills, setIncludeSkills] = useState(true);
  const [includeCommand, setIncludeCommand] = useState(true);
  const [creating, setCreating] = useState(false);
  const [writing, setWriting] = useState(false);

  const [createdConn, setCreatedConn] = useState<{
    name: string;
    isOAuth: boolean;
    secret: string;
    clientId?: string;
  } | null>(null);
  const [firstCallDetected, setFirstCallDetected] = useState(false);

  useEffect(() => {
    if (step !== 4 || !createdConn || firstCallDetected) return;
    const poll = async () => {
      try {
        const list = await apiFetch<AuditRecord[]>('/api/admin/audits?limit=20');
        if (list.some((a) => a.token_name === createdConn.name)) {
          setFirstCallDetected(true);
        }
      } catch {
        // ignore polling errors
      }
    };
    poll();
    const timer = window.setInterval(poll, 3000);
    return () => window.clearInterval(timer);
  }, [step, createdConn, firstCallDetected]);

  const handleSelectControlledDir = (dirPath: string) => {
    setFolderPath(dirPath);
    const existing = existingFolders.find((w) => w.path === dirPath);
    if (existing) {
      setFolderName(existing.name);
    } else {
      const base = dirPath.replace(/[\\/]+$/, '').split(/[\\/]/).filter(Boolean).pop() || 'project';
      setFolderName(base);
    }
    setBrowseControlledOpen(false);
  };

  const handleFinishSetup = async () => {
    setCreating(true);
    try {
      const wantWrite = policyId === 'medium' || policyId === 'full';
      let targetWsName = folderName.trim();

      if (folderPath.trim()) {
        if (!targetWsName) {
          targetWsName =
            folderPath.replace(/[\\/]+$/, '').split(/[\\/]/).filter(Boolean).pop() || 'project';
        }
        const already = existingFolders.find((w) => w.name === targetWsName);
        if (!already) {
          await apiFetch('/api/admin/workspaces', {
            method: 'POST',
            body: JSON.stringify({
              name: targetWsName,
              path: folderPath.trim(),
              permission: wantWrite ? 'RW' : 'RO',
              description: '',
              aliases: [],
            }),
          });
        } else if (wantWrite && already.permission !== 'RW') {
          await apiFetch(`/api/admin/workspaces/${encodeURIComponent(already.name)}`, {
            method: 'PUT',
            body: JSON.stringify({ permission: 'RW' }),
          });
        }
      }

      if (wantWrite) {
        await setGlobalWriteMode('readwrite');
      }

      const connName = getClientMeta(clientKind).defaultConnName;
      const allowedWs = targetWsName ? [targetWsName] : [];

      if (clientKind === 'gemini_web') {
        const res = await apiFetch<{
          name: string;
          client_id: string;
          client_secret: string;
        }>('/api/admin/oauth-clients', {
          method: 'POST',
          body: JSON.stringify({
            name: connName,
            default_policy_id: policyId,
            allowed_workspaces: allowedWs,
            redirect_uris: [],
          }),
        });
        setCreatedConn({
          name: res.name,
          isOAuth: true,
          clientId: res.client_id,
          secret: res.client_secret,
        });
      } else {
        const res = await apiFetch<{ id: string; token: string }>('/api/admin/tokens', {
          method: 'POST',
          body: JSON.stringify({
            name: connName,
            policy_id: policyId,
            allowed_workspaces: allowedWs,
            expires_in_days: null,
            ip_whitelist: [],
          }),
        });
        setCreatedConn({
          name: connName,
          isOAuth: false,
          secret: res.token,
        });
      }

      setStep(3);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setCreating(false);
    }
  };

  const handleWriteToLocalAI = async () => {
    if (!createdConn || !aiSessionDir.trim()) return;
    if (!includeMcp && !includeSkills && !includeCommand) {
      message.warning('请至少勾选一项要写入的文件');
      return;
    }
    setWriting(true);
    try {
      const res = await apiFetch<{ files: { path: string }[] }>('/api/admin/export-agent-bundle', {
        method: 'POST',
        body: JSON.stringify({
          agent: clientKind,
          target_dir: aiSessionDir.trim(),
          mcp_json_content: buildMcpConfigJson(clientKind, mcpUrl, createdConn.secret),
          skill_content: buildSkillMarkdown(clientKind),
          command_content: buildCommandMarkdown(),
          include_mcp: includeMcp,
          include_skills: includeSkills,
          include_command: includeCommand,
          mcp_conflict_mode: 'merge',
          dry_run: false,
        }),
      });
      message.success(`已写入 ${res.files.length} 个文件到本机 AI 目录 ${aiSessionDir}`);
      setStep(4);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setWriting(false);
    }
  };

  const clientMeta = getClientMeta(clientKind);
  const configText = createdConn
    ? createdConn.isOAuth
      ? `MCP 地址：${mcpUrl}\nClient ID：${createdConn.clientId}\nClient Secret：${createdConn.secret}`
      : buildMcpConfigJson(clientKind, mcpUrl, createdConn.secret)
    : '';

  return (
    <Card>
      <Space direction="vertical" size={24} style={{ width: '100%' }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', gap: 12 }}>
          <div>
            <div className="text-20 fw-600 text-primary">连接向导：把 AI 所在电脑连到本机</div>
            <div className="text-13 text-secondary" style={{ marginTop: 4 }}>
              先指定本机（被控端）要开放的项目文件夹，再把配置放到 AI 所在电脑（控制端）开启会话。
            </div>
          </div>
          <Button type="text" onClick={onDismiss}>
            退出向导
          </Button>
        </div>

        <Steps
          size="small"
          current={step}
          items={[
            { title: '选本机文件夹' },
            { title: '选 AI 应用' },
            { title: '选允许的操作' },
            { title: '在 AI 电脑接入' },
            { title: '验证连上' },
          ]}
        />

        {step === 0 && (
          <Space direction="vertical" size={16} style={{ width: '100%' }}>
            <div className="surface-subtle text-12 text-secondary">
              这一步选的是<strong>本机（被控端，MCP Box 所在电脑）</strong>上允许 AI 查看或修改的代码目录。
            </div>

            {existingFolders.length > 0 && (
              <div>
                <div className="text-13 fw-500 text-primary" style={{ marginBottom: 8 }}>
                  选择已添加的本机文件夹：
                </div>
                <Row gutter={[12, 12]}>
                  {existingFolders.map((w) => {
                    const active = folderPath === w.path;
                    return (
                      <Col xs={24} sm={12} md={8} key={w.name}>
                        <Card
                          size="small"
                          className="clickable-card"
                          onClick={() => {
                            setFolderPath(w.path);
                            setFolderName(w.name);
                          }}
                          style={{
                            borderColor: active ? 'var(--color-primary)' : undefined,
                            background: active ? 'var(--color-primary-bg)' : undefined,
                          }}
                        >
                          <Space size={6}>
                            <FolderOutlined className="text-accent" />
                            <span className="text-13 fw-600 text-primary">{w.name}</span>
                            <Tag color={w.permission === 'RW' ? 'orange' : 'green'} style={{ margin: 0 }}>
                              {w.permission === 'RW' ? '可修改' : '只读'}
                            </Tag>
                          </Space>
                          <div className="font-mono text-12 text-secondary" style={{ marginTop: 4 }}>
                            {w.path}
                          </div>
                        </Card>
                      </Col>
                    );
                  })}
                </Row>
              </div>
            )}

            <div style={{ maxWidth: 560 }}>
              <div className="text-13 fw-500 text-primary" style={{ marginBottom: 8 }}>
                {existingFolders.length > 0 ? '或者浏览添加一个新的本机文件夹：' : '浏览选择本机文件夹：'}
              </div>
              <Input
                size="large"
                value={folderPath}
                onChange={(e) => {
                  setFolderPath(e.target.value);
                  const base = e.target.value.replace(/[\\/]+$/, '').split(/[\\/]/).filter(Boolean).pop() || '';
                  setFolderName(base);
                }}
                placeholder="点击右侧「浏览」选择本机（被控端）目录"
                addonAfter={
                  <span
                    style={{ cursor: 'pointer', display: 'inline-flex', alignItems: 'center', gap: 4 }}
                    onClick={() => setBrowseControlledOpen(true)}
                  >
                    <FolderOpenOutlined />
                    浏览
                  </span>
                }
              />
            </div>

            <Space size={8}>
              <Button type="primary" disabled={!folderPath.trim()} onClick={() => setStep(1)}>
                下一步
              </Button>
            </Space>
          </Space>
        )}

        {step === 1 && (
          <Space direction="vertical" size={16} style={{ width: '100%' }}>
            <Row gutter={[12, 12]}>
              {CLIENT_OPTIONS.map((c) => {
                const active = clientKind === c.key;
                return (
                  <Col xs={24} sm={12} key={c.key}>
                    <Card
                      size="small"
                      className="clickable-card"
                      onClick={() => setClientKind(c.key)}
                      style={{
                        borderColor: active ? 'var(--color-primary)' : undefined,
                        background: active ? 'var(--color-primary-bg)' : undefined,
                      }}
                    >
                      <div className="text-14 fw-600 text-primary">{c.name}</div>
                      <div className="text-12 text-secondary" style={{ marginTop: 4 }}>
                        {c.desc}
                      </div>
                    </Card>
                  </Col>
                );
              })}
            </Row>
            <Space size={8}>
              <Button onClick={() => setStep(0)}>上一步</Button>
              <Button type="primary" onClick={() => setStep(2)}>
                下一步
              </Button>
            </Space>
          </Space>
        )}

        {step === 2 && (
          <Space direction="vertical" size={16} style={{ width: '100%' }}>
            <Row gutter={[12, 12]}>
              {PERM_CARDS.map((card) => {
                const active = policyId === card.id;
                return (
                  <Col xs={24} md={8} key={card.id}>
                    <Card
                      size="small"
                      className="clickable-card"
                      onClick={() => setPolicyId(card.id)}
                      style={{
                        height: '100%',
                        borderColor: active ? 'var(--color-primary)' : undefined,
                        background: active ? 'var(--color-primary-bg)' : undefined,
                      }}
                    >
                      <div className="text-16 fw-600 text-primary" style={{ marginBottom: 8 }}>
                        {card.title}
                      </div>
                      <Space direction="vertical" size={4}>
                        {card.can.map((item) => (
                          <div key={item} className="text-12 text-primary">
                            <CheckCircleOutlined className="text-success" /> {item}
                          </div>
                        ))}
                        {card.cannot.map((item) => (
                          <div key={item} className="text-12 text-secondary">
                            <StopOutlined className="text-tertiary" /> {item}
                          </div>
                        ))}
                      </Space>
                    </Card>
                  </Col>
                );
              })}
            </Row>
            {(policyId === 'medium' || policyId === 'full') && (
              <div className="surface-warn text-12 text-primary">
                选择「{policyId === 'medium' ? '可修改' : '完全控制'}」后，将自动把本机文件夹「{folderName || folderPath}」设为可修改，并打开左侧「允许 AI 修改」总开关。
              </div>
            )}
            <Space size={8}>
              <Button onClick={() => setStep(1)}>上一步</Button>
              <Button type="primary" loading={creating} onClick={handleFinishSetup}>
                生成连接
              </Button>
            </Space>
          </Space>
        )}

        {step === 3 && createdConn && (
          <Space direction="vertical" size={16} style={{ width: '100%' }}>
            <div className="surface-success text-13 text-primary">
              已创建连接「{createdConn.name}」。接下来把配置放到 <strong>AI 所在电脑（控制端）</strong> 即可开启会话控制本机。
            </div>

            {!createdConn.isOAuth && (
              <Segmented
                block
                value={deployMode}
                onChange={(v) => setDeployMode(v as 'remote' | 'local')}
                options={[
                  { label: 'AI 在另一台电脑（下载配置包传过去）', value: 'remote' },
                  { label: 'AI 就在本机运行（直接写入本机 AI 目录）', value: 'local' },
                ]}
              />
            )}

            <CodeBlock
              code={configText}
              language={createdConn.isOAuth ? 'text' : 'json'}
              title={createdConn.isOAuth ? 'Gemini 网页版连接信息' : clientMeta.mcpPath}
              maxHeight={200}
            />

            {!createdConn.isOAuth && (
              <div className="surface-subtle">
                <Space direction="vertical" size={10} style={{ width: '100%' }}>
                  <div className="text-12 text-secondary">
                    {deployMode === 'remote'
                      ? '下载 ZIP 后，在 AI 所在电脑新建或选择一个文件夹解压（或解压到 ~），用 AI 客户端打开该文件夹即可远程控制本机。'
                      : '仅当 AI 客户端和 MCP Box 在同一台电脑时使用，选择本机用于开启 AI 会话的目录（如 ~ 或专门的控机目录）：'}
                  </div>

                  {deployMode === 'local' && (
                    <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
                      <Input
                        value={aiSessionDir}
                        onChange={(e) => setAiSessionDir(e.target.value)}
                        style={{ flex: 1, minWidth: 240 }}
                        placeholder="例如 ~（用户主目录）"
                      />
                      <Button size="small" onClick={() => setAiSessionDir('~')}>
                        用户主目录 (~)
                      </Button>
                      <Button size="small" icon={<FolderOpenOutlined />} onClick={() => setBrowseAiDirOpen(true)}>
                        浏览目录
                      </Button>
                    </div>
                  )}

                  <Space direction="vertical" size={4}>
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
                </Space>
              </div>
            )}

            <Space size={8} wrap>
              {!createdConn.isOAuth && deployMode === 'local' ? (
                <Button
                  type="primary"
                  icon={<FolderAddOutlined />}
                  loading={writing}
                  onClick={handleWriteToLocalAI}
                >
                  写入到本机 AI 目录
                </Button>
              ) : (
                <Button
                  type="primary"
                  icon={<DownloadOutlined />}
                  onClick={() => {
                    downloadAgentZip(clientKind, mcpUrl, createdConn.secret);
                    setStep(4);
                  }}
                >
                  下载配置包 ZIP（给 AI 所在电脑）
                </Button>
              )}
              <Button
                icon={<CopyOutlined />}
                onClick={async () => {
                  await navigator.clipboard?.writeText(configText);
                  message.success('已复制配置');
                  setStep(4);
                }}
              >
                复制并下一步
              </Button>
              <Button type="text" onClick={() => setStep(4)}>
                我已配置好，去验证 →
              </Button>
            </Space>
          </Space>
        )}

        {step === 4 && createdConn && (
          <div className="surface-subtle" style={{ padding: 24, textAlign: 'center' }}>
            {firstCallDetected ? (
              <Space direction="vertical" size={12}>
                <CheckCircleOutlined className="text-success text-30" />
                <div className="text-16 fw-600 text-primary">已连上「{createdConn.name}」</div>
                <div className="text-13 text-secondary">
                  已收到来自 AI 的第一次调用，现在可以开始使用了。
                </div>
                <Button type="primary" onClick={onCompleted}>
                  进入首页
                </Button>
              </Space>
            ) : (
              <Space direction="vertical" size={12}>
                <LoadingOutlined className="text-accent text-24" />
                <div className="text-16 fw-600 text-primary">等待 AI 的第一次调用…</div>
                <div className="text-13 text-secondary">
                  在 AI 所在电脑打开刚才配置好的文件夹会话，对 AI 说：<code className="font-mono">「列出我的工作空间」</code>
                </div>
                <Space size={8}>
                  <Button onClick={() => setStep(3)}>返回查看配置</Button>
                  <Button type="primary" onClick={onCompleted}>
                    先进入首页
                  </Button>
                </Space>
              </Space>
            )}
          </div>
        )}
      </Space>

      <DirBrowserModal
        open={browseControlledOpen}
        initialPath={folderPath}
        onCancel={() => setBrowseControlledOpen(false)}
        onConfirm={handleSelectControlledDir}
      />

      <DirBrowserModal
        open={browseAiDirOpen}
        initialPath={aiSessionDir === '~' ? undefined : aiSessionDir}
        onCancel={() => setBrowseAiDirOpen(false)}
        onConfirm={(dir) => {
          setAiSessionDir(dir);
          setBrowseAiDirOpen(false);
        }}
      />
    </Card>
  );
};
