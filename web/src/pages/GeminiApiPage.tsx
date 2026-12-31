import { useCallback, useEffect, useMemo, useState } from 'react';
import { Alert, Button, Input, InputNumber, Modal, Popconfirm, Space, Switch, message } from 'antd';
import {
  CloudDownloadOutlined,
  CopyOutlined,
  DeleteOutlined,
  EyeOutlined,
  ReloadOutlined,
  SaveOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import { ADMIN_UNAUTHORIZED_EVENT, apiFetch, getAdminToken, isDemoMode } from '../api';
import {
  Banner,
  CodeBlock,
  CopyText,
  MetricInline,
  MetricRow,
  PageHeader,
  Section,
  StatusChip,
  StatusDot,
  StickySaveBar,
} from '../components/ui';
import styles from './plugins/pluginWorkbench.module.css';

interface GeminiApiStatus {
  installed: boolean;
  bin_path: string | null;
  configured_bin_path: string;
  version: string | null;
  api_key_configured: boolean;
  api_key_source: string;
  default_model: string;
  timeout_secs: number;
  install_dir: string;
}

const CLI_CAPABILITIES = [
  {
    sub: 'generate',
    desc: '文本推理与结构化生成',
    sample: 'gemini-api generate "Summarize key tradeoffs in 3 bullets"',
  },
  {
    sub: 'image',
    desc: '文生图 / 图像编辑并落盘',
    sample: 'gemini-api image "Minimal architectural blueprint" -o out.png',
  },
  {
    sub: 'tts',
    desc: '单人或双人自然语音合成',
    sample: 'gemini-api tts "Welcome to mcp-server-box" -o voice.wav',
  },
  {
    sub: 'music',
    desc: 'Lyria 音乐与配乐生成',
    sample: 'gemini-api music "Ambient lo-fi coding beats" -o track.wav',
  },
  {
    sub: 'video',
    desc: 'Veo 视频片段生成',
    sample: 'gemini-api video "Cinematic sunrise over mountains" -o clip.mp4',
  },
  {
    sub: 'analyze',
    desc: '多模态图片 / 文档 / 音视频分析',
    sample: 'gemini-api analyze ./diagram.png "Explain this architecture"',
  },
  {
    sub: 'transcribe',
    desc: '音视频高精度语音转写',
    sample: 'gemini-api transcribe ./meeting.mp3',
  },
  {
    sub: 'models',
    desc: '查看当前账号可用模型清单',
    sample: 'gemini-api models',
  },
];

export function GeminiApiPage() {
  const [status, setStatus] = useState<GeminiApiStatus | null>(null);
  const [loading, setLoading] = useState(false);
  const [installing, setInstalling] = useState(false);
  const [installModalOpen, setInstallModalOpen] = useState(false);
  const [installState, setInstallState] = useState<'idle' | 'running' | 'success' | 'error'>('idle');
  const [installLogs, setInstallLogs] = useState<string[]>([]);
  const [installMeta, setInstallMeta] = useState<{
    releaseApiUrl: string;
    downloadUrl: string;
    tagName: string;
    assetName: string;
    binPath: string;
    fileSizeBytes: number;
    version: string | null;
    error: string | null;
  }>({
    releaseApiUrl: 'https://api.github.com/repos/google-gemini/gemini-api-cli/releases/latest',
    downloadUrl: '',
    tagName: '',
    assetName: '',
    binPath: '',
    fileSizeBytes: 0,
    version: null,
    error: null,
  });
  const [saving, setSaving] = useState(false);
  const [skillBusy, setSkillBusy] = useState(false);
  const [skillOutput, setSkillOutput] = useState<string>('');

  const [apiKeyInput, setApiKeyInput] = useState('');
  const [binPathInput, setBinPathInput] = useState('');
  const [defaultModelInput, setDefaultModelInput] = useState('');
  const [timeoutInput, setTimeoutInput] = useState<number>(120);
  const [agentsInput, setAgentsInput] = useState('all');
  const [globalSkill, setGlobalSkill] = useState(true);

  const isDirty = useMemo(() => {
    if (!status) return false;
    return (
      Boolean(apiKeyInput.trim()) ||
      binPathInput.trim() !== (status.configured_bin_path || '') ||
      defaultModelInput.trim() !== (status.default_model || '') ||
      timeoutInput !== (status.timeout_secs || 120)
    );
  }, [status, apiKeyInput, binPathInput, defaultModelInput, timeoutInput]);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const data = await apiFetch<GeminiApiStatus>('/api/admin/gemini-api/status');
      setStatus(data);
      setBinPathInput(data.configured_bin_path || '');
      setDefaultModelInput(data.default_model || '');
      setTimeoutInput(data.timeout_secs || 120);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '加载 Gemini API CLI 状态失败');
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const handleInstall = async () => {
    if (installing) return;
    const nowTs = () => new Date().toTimeString().slice(0, 8);
    const defaultReleaseApi = 'https://api.github.com/repos/google-gemini/gemini-api-cli/releases/latest';
    setInstallModalOpen(true);
    setInstalling(true);
    setInstallState('running');
    setInstallMeta({
      releaseApiUrl: defaultReleaseApi,
      downloadUrl: '',
      tagName: '',
      assetName: '',
      binPath: status?.install_dir || '',
      fileSizeBytes: 0,
      version: null,
      error: null,
    });
    setInstallLogs([
      `[${nowTs()}] 正在请求后端启动安装流程...`,
      `[${nowTs()}] 下载来源：Google 官方 GitHub Releases (google-gemini/gemini-api-cli)`,
      `[${nowTs()}] 元数据接口：${defaultReleaseApi}`,
      `[${nowTs()}] 目标目录：${status?.install_dir || '<config_dir>/bin'}`,
      `[${nowTs()}] 等待后端完成下载、解压与 --version 冒烟验证（可能需要 10~60 秒）...`,
    ]);

    if (isDemoMode()) {
      setInstallLogs((prev) => [
        ...prev,
        `[${nowTs()}] Demo 模式：跳过真实网络下载，模拟安装流程完成。`,
      ]);
      setInstallState('success');
      setInstalling(false);
      return;
    }

    try {
      const token = getAdminToken();
      const resp = await fetch('/api/admin/gemini-api/install', {
        method: 'POST',
        headers: token ? { Authorization: `Bearer ${token}` } : undefined,
      });
      if (resp.status === 401) {
        window.dispatchEvent(new Event(ADMIN_UNAUTHORIZED_EVENT));
        setInstallState('error');
        setInstallMeta((prev) => ({ ...prev, error: '管理员登录已失效，请重新登录' }));
        setInstallLogs((prev) => [...prev, `[${nowTs()}] 错误：HTTP 401 管理员会话已过期`]);
        return;
      }
      const data = (await resp.json().catch(() => null)) as {
        ok?: boolean;
        tag_name?: string;
        asset_name?: string;
        bin_path?: string;
        version?: string | null;
        release_api_url?: string;
        download_url?: string;
        file_size_bytes?: number;
        logs?: string[];
        error?: string;
      } | null;

      if (data?.logs && data.logs.length > 0) {
        setInstallLogs(data.logs);
      }
      setInstallMeta({
        releaseApiUrl: data?.release_api_url || defaultReleaseApi,
        downloadUrl: data?.download_url || '',
        tagName: data?.tag_name || '',
        assetName: data?.asset_name || '',
        binPath: data?.bin_path || status?.install_dir || '',
        fileSizeBytes: data?.file_size_bytes || 0,
        version: data?.version ?? null,
        error: data?.error || (!resp.ok ? `HTTP ${resp.status}` : null),
      });

      if (resp.ok && data?.ok) {
        setInstallState('success');
        message.success(`安装成功：${data.tag_name || ''}（${data.asset_name || ''}）`);
        await load();
      } else {
        const errMsg = data?.error || `安装失败（HTTP ${resp.status}）`;
        setInstallState('error');
        if (!data?.logs?.length) {
          setInstallLogs((prev) => [...prev, `[${nowTs()}] 错误：${errMsg}`]);
        }
        message.error(errMsg);
      }
    } catch (e: unknown) {
      const errMsg = e instanceof Error ? e.message : '一键安装失败';
      setInstallState('error');
      setInstallMeta((prev) => ({ ...prev, error: errMsg }));
      setInstallLogs((prev) => [...prev, `[${nowTs()}] 网络或请求异常：${errMsg}`]);
      message.error(errMsg);
    } finally {
      setInstalling(false);
    }
  };

  const handleSaveConfig = async (clearKey = false) => {
    setSaving(true);
    try {
      await apiFetch('/api/admin/gemini-api/config', {
        method: 'PUT',
        body: JSON.stringify({
          api_key: clearKey ? '' : apiKeyInput.trim() || undefined,
          clear_api_key: clearKey,
          bin_path: binPathInput.trim(),
          default_model: defaultModelInput.trim(),
          timeout_secs: timeoutInput,
        }),
      });
      message.success(clearKey ? '已清除保存的 API Key' : '配置已保存');
      setApiKeyInput('');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存配置失败');
    } finally {
      setSaving(false);
    }
  };

  const handleDiscard = () => {
    if (!status) return;
    setApiKeyInput('');
    setBinPathInput(status.configured_bin_path || '');
    setDefaultModelInput(status.default_model || '');
    setTimeoutInput(status.timeout_secs || 120);
  };

  const handleInstallSkill = async (dryRun: boolean) => {
    setSkillBusy(true);
    try {
      const res = await apiFetch<{
        ok: boolean;
        dry_run: boolean;
        stdout: string;
        stderr: string;
      }>('/api/admin/gemini-api/install-skill', {
        method: 'POST',
        body: JSON.stringify({
          agents: agentsInput.trim() || 'all',
          global: globalSkill,
          dry_run: dryRun,
        }),
      });
      const combined = [res.stdout, res.stderr].filter(Boolean).join('\n');
      setSkillOutput(combined || (res.ok ? '执行成功' : '执行失败'));
      if (res.ok) {
        message.success(dryRun ? 'Skill 安装预演完成（未写入文件）' : '官方 Skill 安装完成');
      } else {
        message.warning('install-skill 返回非零状态，请查看下方输出');
      }
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '安装 Skill 失败');
    } finally {
      setSkillBusy(false);
    }
  };

  return (
    <div className="mb-stack-16">
      <PageHeader
        title="Gemini API CLI 多模态工具链"
        description="托管官方 gemini-api 单文件 CLI，暴露 gemini_api_status / gemini_api_run，支持 dry-run 脱敏预演与工作区素材落盘。"
        actions={
          <>
            {installLogs.length > 0 && !installModalOpen && (
              <Button size="small" icon={<EyeOutlined />} onClick={() => setInstallModalOpen(true)}>
                查看安装日志
              </Button>
            )}
            <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={() => void load()}>
              刷新
            </Button>
            <Button
              size="small"
              type="primary"
              icon={<CloudDownloadOutlined />}
              loading={installing}
              onClick={() => void handleInstall()}
            >
              {status?.installed ? '更新至最新版' : '一键安装 gemini-api'}
            </Button>
          </>
        }
      />

      <div className={styles.telemetryStrip}>
        <div className={styles.telemetryLeft}>
          <div className={styles.statusHero}>
            <StatusDot status={status?.installed ? 'ok' : 'warn'} />
            <span>{status?.installed ? 'CLI 已就绪' : '尚未安装'}</span>
          </div>
          <MetricRow>
            <MetricInline label="版本" value={status?.version || '-'} />
            <MetricInline
              label="API Key"
              value={status?.api_key_configured ? `已配置 (${status.api_key_source})` : '未配置'}
            />
            <MetricInline label="默认超时" value={`${status?.timeout_secs ?? timeoutInput}s`} />
          </MetricRow>
        </div>
        <div className={styles.telemetryRight}>
          {status?.bin_path ? (
            <CopyText text={status.bin_path} mono />
          ) : (
            <StatusChip tone="neutral">待安装</StatusChip>
          )}
        </div>
      </div>

      {!status?.installed && status?.install_dir && (
        <Banner tone="info">
          点击右上角「一键安装 gemini-api」将自动从 GitHub Releases 下载官方单文件至{' '}
          <code className="mb-mono">{status.install_dir}</code> 并校验版本。
        </Banner>
      )}

      <Section
        title="API Key 与运行配置"
        description="API Key 仅在本地加密存储，支持按 Ctrl/Cmd+S 快速保存。"
        actions={
          <div className="mb-row">
            {status?.api_key_source === 'config' && (
              <Popconfirm
                title="确认清除本地保存的 Gemini API Key？"
                okText="确认清除"
                cancelText="取消"
                okButtonProps={{ danger: true }}
                onConfirm={() => void handleSaveConfig(true)}
              >
                <Button size="small" danger icon={<DeleteOutlined />} loading={saving}>
                  清除已存 Key
                </Button>
              </Popconfirm>
            )}
            <Button
              size="small"
              type="primary"
              icon={<SaveOutlined />}
              disabled={!isDirty}
              loading={saving}
              onClick={() => void handleSaveConfig(false)}
            >
              保存配置
            </Button>
          </div>
        }
      >
        <form
          className={styles.surfaceCard}
          onSubmit={(e) => {
            e.preventDefault();
            if (isDirty && !saving) void handleSaveConfig(false);
          }}
        >
          <div className={styles.formField}>
            <span className={styles.fieldLabel}>GEMINI_API_KEY</span>
            <Input.Password
              autoComplete="new-password"
              value={apiKeyInput}
              onChange={(e) => setApiKeyInput(e.target.value)}
              placeholder={
                status?.api_key_configured
                  ? '已加密保存（留空则保持不变，输入新值可覆盖）'
                  : '输入 Google AI Studio 的 GEMINI_API_KEY（本地加密存储）'
              }
            />
          </div>

          <div className={styles.formGrid3}>
            <div className={styles.formField}>
              <span className={styles.fieldLabel}>自定义二进制路径（留空自动探测）</span>
              <Input
                value={binPathInput}
                onChange={(e) => setBinPathInput(e.target.value)}
                placeholder="自动探测安装目录或 PATH"
              />
            </div>
            <div className={styles.formField}>
              <span className={styles.fieldLabel}>默认模型（可选）</span>
              <Input
                value={defaultModelInput}
                onChange={(e) => setDefaultModelInput(e.target.value)}
                placeholder="留空走官方默认模型"
              />
              <div className={styles.quickChipsRow}>
                {['gemini-2.5-flash', 'gemini-2.5-pro', 'gemini-2.5-flash-lite'].map((m) => (
                  <button
                    key={m}
                    type="button"
                    className={`${styles.quickChip} ${defaultModelInput.trim() === m ? styles.modelChipActive : ''}`}
                    onClick={() => setDefaultModelInput(m)}
                  >
                    {m}
                  </button>
                ))}
              </div>
            </div>
            <div className={styles.formField}>
              <span className={styles.fieldLabel}>执行超时 (10-300 秒)</span>
              <InputNumber
                className={styles.fullWidth}
                min={10}
                max={300}
                value={timeoutInput}
                onChange={(v) => setTimeoutInput(v || 120)}
              />
            </div>
          </div>
        </form>
      </Section>

      <Section
        title="白名单子命令能力速查"
        description="点击任意能力卡片即可复制示例命令，用于终端验证或交由 AI 经 gemini_api_run 调用。"
      >
        <div className={styles.capGrid}>
          {CLI_CAPABILITIES.map((cap) => (
            <button
              key={cap.sub}
              type="button"
              className={styles.capCard}
              onClick={() => {
                void navigator.clipboard?.writeText(cap.sample);
                message.success(`已复制示例命令：${cap.sub}`);
              }}
            >
              <div className="mb-row-between">
                <span className={styles.capName}>{cap.sub}</span>
                <CopyOutlined className="mb-text-xs mb-tertiary" />
              </div>
              <span className={styles.capDesc}>{cap.desc}</span>
              <span className={styles.capCmd} title={cap.sample}>
                {cap.sample}
              </span>
            </button>
          ))}
        </div>
      </Section>

      <Section
        title="同步官方 Skill 至本地 AI 客户端"
        description="将 gemini-api 官方 Skill 一键同步至 Claude Code、Codex 或 Cursor，支持先预演检查写入路径。"
      >
        <div className={styles.surfaceCard}>
          <div className={styles.playgroundBar}>
            <div className="mb-row-wrap">
              <Input
                value={agentsInput}
                onChange={(e) => setAgentsInput(e.target.value)}
                placeholder="目标客户端，如 all 或 claude-code,codex"
              />
              <div className="mb-row">
                <Switch size="small" checked={globalSkill} onChange={setGlobalSkill} />
                <span className="mb-text-sm">全局安装 (--global)</span>
              </div>
            </div>
            <div className="mb-row">
              <Button
                size="small"
                icon={<EyeOutlined />}
                loading={skillBusy}
                disabled={!status?.installed}
                onClick={() => void handleInstallSkill(true)}
              >
                预演 (--dry-run)
              </Button>
              <Button
                size="small"
                type="primary"
                icon={<ThunderboltOutlined />}
                loading={skillBusy}
                disabled={!status?.installed}
                onClick={() => void handleInstallSkill(false)}
              >
                一键安装 Skill
              </Button>
            </div>
          </div>

          <div className={styles.quickChipsRow}>
            <span className={styles.fieldHint}>常用客户端预设：</span>
            {['all', 'claude-code', 'codex', 'cursor', 'claude-code,codex'].map((preset) => (
              <button
                key={preset}
                type="button"
                className={`${styles.quickChip} ${agentsInput.trim() === preset ? styles.modelChipActive : ''}`}
                onClick={() => setAgentsInput(preset)}
              >
                {preset}
              </button>
            ))}
          </div>

          {skillOutput && (
            <div className="mb-stack-8">
              <div className="mb-row-between">
                <span className={styles.fieldHint}>命令输出</span>
                <Button size="small" type="text" onClick={() => setSkillOutput('')}>
                  清空输出
                </Button>
              </div>
              <CodeBlock code={skillOutput} language="text" />
            </div>
          )}
        </div>
      </Section>

      <StickySaveBar
        open={isDirty}
        saving={saving}
        summary="Gemini API CLI 配置有未保存的更改"
        onSave={() => void handleSaveConfig(false)}
        onDiscard={handleDiscard}
      />

      <Modal
        title={status?.installed ? '更新官方 gemini-api CLI' : '一键安装官方 gemini-api CLI'}
        open={installModalOpen}
        onCancel={() => {
          if (!installing) setInstallModalOpen(false);
        }}
        closable={!installing}
        maskClosable={!installing}
        width={680}
        footer={
          <Space>
            <Button
              size="small"
              icon={<CopyOutlined />}
              onClick={() => {
                void navigator.clipboard?.writeText(installLogs.join('\n'));
                message.success('已复制安装日志');
              }}
            >
              复制日志
            </Button>
            {installState === 'error' && (
              <Button
                size="small"
                type="primary"
                icon={<CloudDownloadOutlined />}
                loading={installing}
                onClick={() => void handleInstall()}
              >
                重试安装
              </Button>
            )}
            <Button
              size="small"
              type={installState === 'success' ? 'primary' : 'default'}
              disabled={installing}
              onClick={() => setInstallModalOpen(false)}
            >
              {installing ? '安装中...' : '关闭'}
            </Button>
          </Space>
        }
      >
        <div className="mb-stack-12">
          <Alert
            type={
              installState === 'success'
                ? 'success'
                : installState === 'error'
                  ? 'error'
                  : 'info'
            }
            showIcon
            message={
              installState === 'running'
                ? '正在从 Google 官方 GitHub Releases 下载并安装 gemini-api 单文件 CLI...'
                : installState === 'success'
                  ? `安装完成：${installMeta.tagName || '最新版'}（${installMeta.assetName || 'gemini-api'}）`
                  : `安装未完成：${installMeta.error || '请查看下方日志排查网络或代理'}`
            }
            description={
              <div className="mb-stack-4 mb-text-xs">
                <div>
                  执行内容：查询官方最新版本元数据 → 校验官方下载域名白名单 → 下载并安全解压单文件二进制 → 执行{' '}
                  <code className="mb-mono">gemini-api --version</code> 冒烟验证并写入配置。
                </div>
                <div>
                  官方源：<code className="mb-mono">{installMeta.releaseApiUrl}</code>
                </div>
                {installMeta.downloadUrl && (
                  <div>
                    实际下载地址：<code className="mb-mono">{installMeta.downloadUrl}</code>
                    {installMeta.fileSizeBytes > 0
                      ? ` (${(installMeta.fileSizeBytes / 1048576).toFixed(2)} MB)`
                      : ''}
                  </div>
                )}
                {installMeta.binPath && (
                  <div>
                    落盘路径：<code className="mb-mono">{installMeta.binPath}</code>
                  </div>
                )}
              </div>
            }
          />

          <div className="mb-stack-4">
            <span className="mb-text-xs mb-muted">安装日志</span>
            <CodeBlock code={installLogs.join('\n') || '等待输出...'} language="text" />
          </div>
        </div>
      </Modal>
    </div>
  );
}
