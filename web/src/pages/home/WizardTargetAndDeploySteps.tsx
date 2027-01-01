import { useEffect, useState } from 'react';
import { Button, Checkbox, Input, Segmented, message } from 'antd';
import {
  CheckCircleOutlined,
  CopyOutlined,
  DownloadOutlined,
  FolderAddOutlined,
  FolderOpenOutlined,
  FolderOutlined,
  LinkOutlined,
  LoadingOutlined,
  StopOutlined,
} from '@ant-design/icons';
import { WorkspaceItem, apiFetch } from '../../api';
import { Banner, CodeBlock, StatusChip } from '../../components/ui';
import { copyTextToClipboard } from '../../utils/clipboard';
import { CLIENT_OPTIONS, ClientKind, getClientMeta } from '../tokens/exportHelpers';
import styles from './home.module.css';

type ClientMeta = ReturnType<typeof getClientMeta>;

export const PERM_CARDS = [
  {
    id: 'low',
    title: '只看',
    can: ['读取项目文件和图片', '搜索代码与大纲', '查看端口、日志与系统状态'],
    cannot: ['不能修改或删除文件', '不能运行命令', '不能操作桌面'],
  },
  {
    id: 'medium',
    title: '可修改',
    can: ['包含「只看」全部能力', '修改此项目文件夹的代码', '每次改动均可一键撤销'],
    cannot: ['不能修改其他只读文件夹', '不能运行危险命令', '不能操作桌面'],
  },
  {
    id: 'full',
    title: '完全控制',
    can: ['包含「可修改」全部能力', '运行允许列表中的命令与终端', '启动后台程序与桌面截屏'],
    cannot: ['仍受高危命令拦截保护', '仍受「暂停所有 AI」约束', '不可越过文件夹边界'],
  },
];

export interface WizardTargetStepProps {
  existingFolders: WorkspaceItem[];
  folderPath: string;
  folderName: string;
  onChangeFolder: (path: string, name: string) => void;
  onOpenBrowse: () => void;
  clientKind: ClientKind;
  onSelectClient: (kind: ClientKind) => void;
  policyId: string;
  onSelectPolicy: (id: string) => void;
  creating: boolean;
  onPrev: () => void;
  onSubmit: () => void;
}

export function WizardTargetStep({
  existingFolders,
  folderPath,
  folderName,
  onChangeFolder,
  onOpenBrowse,
  clientKind,
  onSelectClient,
  policyId,
  onSelectPolicy,
  creating,
  onPrev,
  onSubmit,
}: WizardTargetStepProps) {
  return (
    <div className="mb-stack-16">
      <div className="mb-stack-8">
        <span className="mb-text-sm mb-fw-600">1. 选择允许 AI 访问的项目文件夹</span>
        {existingFolders.length > 0 && (
          <div className={styles.cardGrid3}>
            {existingFolders.map((w) => {
              const active = folderPath === w.path;
              return (
                <button
                  key={w.name}
                  type="button"
                  className={
                    active ? `${styles.optionCard} ${styles.optionCardActive}` : styles.optionCard
                  }
                  onClick={() => onChangeFolder(w.path, w.name)}
                >
                  <div className="mb-row-between">
                    <span className="mb-row mb-text-sm mb-fw-600">
                      <FolderOutlined className="mb-accent" />
                      <span>{w.name}</span>
                    </span>
                    <StatusChip tone={w.permission === 'RW' ? 'accent' : 'neutral'}>
                      {w.permission === 'RW' ? '可修改' : '只读'}
                    </StatusChip>
                  </div>
                  <span className="mb-mono mb-text-xs mb-muted mb-truncate">{w.path}</span>
                </button>
              );
            })}
          </div>
        )}
        <div className={styles.inputNarrow}>
          <Input
            value={folderPath}
            onChange={(e) => {
              const val = e.target.value;
              const base = val.replace(/[\\/]+$/, '').split(/[\\/]/).filter(Boolean).pop() || '';
              onChangeFolder(val, base);
            }}
            placeholder="输入路径或点击右侧浏览目录"
            addonAfter={
              <span className={styles.browseAddon} onClick={onOpenBrowse}>
                <FolderOpenOutlined />
                <span>浏览</span>
              </span>
            }
          />
        </div>
      </div>

      <div className="mb-stack-8">
        <span className="mb-text-sm mb-fw-600">2. 你用什么 AI 应用？</span>
        <div className={styles.cardGrid4}>
          {CLIENT_OPTIONS.map((c) => {
            const active = clientKind === c.key;
            return (
              <button
                key={c.key}
                type="button"
                className={
                  active ? `${styles.optionCard} ${styles.optionCardActive}` : styles.optionCard
                }
                onClick={() => onSelectClient(c.key)}
              >
                <span className="mb-text-sm mb-fw-600">{c.name}</span>
                <span className="mb-text-xs mb-muted">{c.desc}</span>
              </button>
            );
          })}
        </div>
      </div>

      <div className="mb-stack-8">
        <span className="mb-text-sm mb-fw-600">3. 允许它做什么？</span>
        <div className={styles.cardGrid3}>
          {PERM_CARDS.map((card) => {
            const active = policyId === card.id;
            return (
              <button
                key={card.id}
                type="button"
                className={
                  active ? `${styles.optionCard} ${styles.optionCardActive}` : styles.optionCard
                }
                onClick={() => onSelectPolicy(card.id)}
              >
                <span className="mb-section-title">{card.title}</span>
                <div className="mb-stack-4">
                  {card.can.map((item) => (
                    <span key={item} className="mb-text-xs">
                      <CheckCircleOutlined className="mb-success" /> {item}
                    </span>
                  ))}
                  {card.cannot.map((item) => (
                    <span key={item} className="mb-text-xs mb-muted">
                      <StopOutlined className="mb-tertiary" /> {item}
                    </span>
                  ))}
                </div>
              </button>
            );
          })}
        </div>
      </div>

      {(policyId === 'medium' || policyId === 'full') && (
        <Banner tone="warning">
          选择「{policyId === 'medium' ? '可修改' : '完全控制'}」后，将自动把文件夹「{folderName || folderPath || '所选目录'}」设为可修改，并开启左侧「允许 AI 修改」总开关。
        </Banner>
      )}

      <div className="mb-row">
        <Button onClick={onPrev}>上一步</Button>
        <Button
          type="primary"
          disabled={!folderPath.trim()}
          loading={creating}
          onClick={onSubmit}
        >
          生成连接配置
        </Button>
      </div>
    </div>
  );
}

export interface WizardDeployVerifyStepProps {
  step: 3 | 4;
  createdConn: {
    name: string;
    isOAuth: boolean;
    secret: string;
    clientId?: string;
  };
  effectiveMcpUrl: string;
  configText: string;
  clientMeta: ClientMeta;
  deployMode: 'remote' | 'local';
  onDeployModeChange: (mode: 'remote' | 'local') => void;
  aiSessionDir: string;
  onAiSessionDirChange: (dir: string) => void;
  onOpenBrowseAiDir: () => void;
  includeMcp: boolean;
  onIncludeMcpChange: (checked: boolean) => void;
  includeSkills: boolean;
  onIncludeSkillsChange: (checked: boolean) => void;
  includeCommand: boolean;
  onIncludeCommandChange: (checked: boolean) => void;
  writing: boolean;
  onWriteLocal: () => void;
  onDownloadZip: () => void;
  onAdvanceToVerify: () => void;
  onBackToDeploy: () => void;
  firstCallDetected: boolean;
  onCompleted: () => void;
}

interface WizardDetectedClient {
  id: string;
  name: string;
  exists: boolean;
  already_configured: boolean;
}

export function WizardDeployVerifyStep({
  step,
  createdConn,
  effectiveMcpUrl,
  configText,
  clientMeta,
  deployMode,
  onDeployModeChange,
  aiSessionDir,
  onAiSessionDirChange,
  onOpenBrowseAiDir,
  includeMcp,
  onIncludeMcpChange,
  includeSkills,
  onIncludeSkillsChange,
  includeCommand,
  onIncludeCommandChange,
  writing,
  onWriteLocal,
  onDownloadZip,
  onAdvanceToVerify,
  onBackToDeploy,
  firstCallDetected,
  onCompleted,
}: WizardDeployVerifyStepProps) {
  const [detectedClients, setDetectedClients] = useState<WizardDetectedClient[]>([]);
  const [syncingClientId, setSyncingClientId] = useState<string | null>(null);

  useEffect(() => {
    if (step !== 3 || createdConn.isOAuth) return;
    let active = true;
    apiFetch<{ clients?: WizardDetectedClient[] }>('/api/admin/clients/detect')
      .then((res) => {
        if (active) setDetectedClients(res.clients || []);
      })
      .catch(() => {
        // ignore in demo or restricted environments
      });
    return () => {
      active = false;
    };
  }, [step, createdConn.isOAuth]);

  const handleQuickSyncClient = async (client: WizardDetectedClient) => {
    setSyncingClientId(client.id);
    try {
      const res = await apiFetch<{
        ok: boolean;
        result: { config_path: string; backup_path?: string };
      }>('/api/admin/clients/sync', {
        method: 'POST',
        body: JSON.stringify({
          client_id: client.id,
          server_name: 'mcp-server-box',
          endpoint_url: effectiveMcpUrl,
          token: createdConn.secret,
        }),
      });
      const bak = res.result.backup_path ? '（原配置已自动备份）' : '';
      message.success(`已一键写入 ${client.name} 配置${bak}`);
      setDetectedClients((prev) =>
        prev.map((c) => (c.id === client.id ? { ...c, already_configured: true } : c))
      );
      onAdvanceToVerify();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : `写入 ${client.name} 失败`);
    } finally {
      setSyncingClientId(null);
    }
  };
  if (step === 4) {
    return (
      <div className={styles.verifyBox}>
        {firstCallDetected ? (
          <>
            <CheckCircleOutlined className={`${styles.verifyIcon} mb-success`} />
            <div className="mb-section-title">已连上「{createdConn.name}」</div>
            <div className="mb-text-sm mb-muted">已收到 AI 的第一次调用，一切就绪。</div>
            <div className="mb-row">
              <Button type="primary" onClick={onCompleted}>
                进入首页
              </Button>
            </div>
          </>
        ) : (
          <>
            <LoadingOutlined className={`${styles.verifyIcon} mb-accent`} />
            <div className="mb-section-title">等待 AI 的第一次调用…</div>
            <div className="mb-text-sm mb-muted">
              点击下方任意一句“开箱咒语”复制，直接发给刚刚连上的 AI 试试：
            </div>
            <div className="mb-row-wrap">
              {[
                { label: '查看我的项目目录', text: '列出我开放给你的工作空间，并看看第一个项目里有哪些文件' },
                { label: '帮我总结最近进展', text: '读一下我项目里的 README 或主要文件，用 3 句话总结当前状态' },
                { label: '体验安全只读检查', text: '检查一下我这台电脑目前的运行状态和已开放的工作空间权限' },
              ].map((sample) => (
                <Button
                  key={sample.label}
                  size="small"
                  icon={<CopyOutlined />}
                  onClick={async () => {
                    const ok = await copyTextToClipboard(sample.text);
                    if (ok) {
                      message.success(`已复制「${sample.label}」，快去发给 AI 试试`);
                    } else {
                      message.error('复制失败，请手动复制');
                    }
                  }}
                >
                  {sample.label}
                </Button>
              ))}
            </div>
            <div className="mb-row">
              <Button onClick={onBackToDeploy}>返回查看配置</Button>
              <Button type="primary" onClick={onCompleted}>
                进入首页
              </Button>
            </div>
          </>
        )}
      </div>
    );
  }

  return (
    <div className="mb-stack-16">
      <Banner tone="success">
        已创建连接「{createdConn.name}」，接入地址 <code className="mb-mono">{effectiveMcpUrl}</code>。
      </Banner>

      {!createdConn.isOAuth && (
        <Segmented
          block
          value={deployMode}
          onChange={(v) => onDeployModeChange(v as 'remote' | 'local')}
          options={[
            { label: 'AI 在另一台电脑（下载 ZIP 配置包）', value: 'remote' },
            { label: 'AI 在本机运行（直接写入目录）', value: 'local' },
          ]}
        />
      )}

      {!createdConn.isOAuth && detectedClients.length > 0 && (
        <div className="mb-subtle-box mb-stack-8">
          <div className="mb-row-between">
            <span className="mb-text-xs mb-fw-600">
              检测到本机 AI 客户端（点一下直接写入配置，免手动复制 JSON）
            </span>
          </div>
          <div className="mb-row-wrap">
            {detectedClients.map((c) => (
              <Button
                key={c.id}
                size="small"
                type={c.already_configured ? 'default' : 'primary'}
                ghost={!c.already_configured}
                icon={c.already_configured ? <CheckCircleOutlined /> : <LinkOutlined />}
                loading={syncingClientId === c.id}
                onClick={() => void handleQuickSyncClient(c)}
              >
                {c.already_configured ? `更新 ${c.name}` : `一键接入 ${c.name}`}
              </Button>
            ))}
          </div>
        </div>
      )}

      <CodeBlock
        code={configText}
        language={createdConn.isOAuth ? 'text' : 'json'}
        title={createdConn.isOAuth ? '网页版连接参数' : clientMeta.mcpPath}
        maxHeight={200}
      />

      {!createdConn.isOAuth && (
        <div className="mb-subtle-box mb-stack-12">
          {deployMode === 'local' && (
            <div className="mb-row-wrap">
              <Input
                value={aiSessionDir}
                onChange={(e) => onAiSessionDirChange(e.target.value)}
                className={styles.flexInput}
                placeholder="例如 ~（用户主目录）"
              />
              <Button size="small" onClick={() => onAiSessionDirChange('~')}>
                主目录 (~)
              </Button>
              <Button size="small" icon={<FolderOpenOutlined />} onClick={onOpenBrowseAiDir}>
                浏览目录
              </Button>
            </div>
          )}

          <div className="mb-stack-4">
            <Checkbox checked={includeMcp} onChange={(e) => onIncludeMcpChange(e.target.checked)}>
              <span className="mb-text-xs">
                接入配置 <code className="mb-mono mb-muted">({clientMeta.mcpPath})</code>
              </span>
            </Checkbox>
            <Checkbox checked={includeSkills} onChange={(e) => onIncludeSkillsChange(e.target.checked)}>
              <span className="mb-text-xs">
                协作规范 Skill <code className="mb-mono mb-muted">({clientMeta.skillPath})</code>
              </span>
            </Checkbox>
            {clientMeta.cmdPath && (
              <Checkbox checked={includeCommand} onChange={(e) => onIncludeCommandChange(e.target.checked)}>
                <span className="mb-text-xs">
                  /box 快捷命令 <code className="mb-mono mb-muted">({clientMeta.cmdPath})</code>
                </span>
              </Checkbox>
            )}
          </div>
        </div>
      )}

      <div className="mb-row-wrap">
        {!createdConn.isOAuth && deployMode === 'local' ? (
          <Button
            type="primary"
            icon={<FolderAddOutlined />}
            loading={writing}
            onClick={onWriteLocal}
          >
            写入到本机目录
          </Button>
        ) : (
          <Button type="primary" icon={<DownloadOutlined />} onClick={onDownloadZip}>
            下载配置包 ZIP
          </Button>
        )}
        <Button
          icon={<CopyOutlined />}
          onClick={async () => {
            await navigator.clipboard?.writeText(configText);
            onAdvanceToVerify();
          }}
        >
          复制并继续
        </Button>
        <Button type="text" onClick={onAdvanceToVerify}>
          我已配好，去验证 →
        </Button>
      </div>
    </div>
  );
}
