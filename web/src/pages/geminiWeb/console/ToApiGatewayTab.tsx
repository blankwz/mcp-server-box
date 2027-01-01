import { useState } from 'react';
import { Alert, Button, Popconfirm, Select, Switch, Tag, Tooltip, message } from 'antd';
import {
  ApiOutlined,
  ChromeOutlined,
  CloudServerOutlined,
  CopyOutlined,
  EyeInvisibleOutlined,
  EyeOutlined,
  QuestionCircleOutlined,
  ReloadOutlined,
  SaveOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../../../api';
import { CopyText, StatusChip, StatusDot } from '../../../components/ui';
import { copyTextToClipboard } from '../../../utils/clipboard';
import type { GeminiWebStatus } from '../geminiWebTypes';
import styles from '../../plugins/pluginWorkbench.module.css';

interface ToApiTestResult {
  ok: boolean;
  engine: string;
  model_count: number;
  sample_models: string[];
  latency_ms: number;
  error?: string | null;
}

interface ToApiGatewayTabProps {
  status: GeminiWebStatus | null;
  actionBusy: boolean;
  saving: boolean;
  isDirty: boolean;
  toApiEnabled: boolean;
  toApiLoopbackNoAuth: boolean;
  toApiSessionMode: string;
  onChangeToApiEnabled: (v: boolean) => void;
  onChangeLoopbackNoAuth: (v: boolean) => void;
  onChangeSessionMode: (v: string) => void;
  onRotateToApiKey: () => void;
  onSaveConfig: () => void;
  onDiscardConfig: () => void;
  onSwitchTab: (tab: 'chrome' | 'sidecar' | 'guide') => void;
}

const SESSION_MODE_OPTIONS = [
  {
    value: 'stateless',
    label: '每次请求新开会话（推荐 · 标准无状态 OpenAI API）',
  },
  {
    value: 'sticky',
    label: '按 X-Magpie-Session / user 粘性复用（同会话只发最新 user）',
  },
  {
    value: 'inherit',
    label: '跟随工作台「默认续接当前标签页对话」设置',
  },
];

function maskKey(raw: string): string {
  if (!raw) return '未生成';
  if (raw.length <= 16) return '••••••••••••••••';
  return `${raw.slice(0, 12)}••••••••••••${raw.slice(-4)}`;
}

export function ToApiGatewayTab({
  status,
  actionBusy,
  saving,
  isDirty,
  toApiEnabled,
  toApiLoopbackNoAuth,
  toApiSessionMode,
  onChangeToApiEnabled,
  onChangeLoopbackNoAuth,
  onChangeSessionMode,
  onRotateToApiKey,
  onSaveConfig,
  onDiscardConfig,
  onSwitchTab,
}: ToApiGatewayTabProps) {
  const [revealKey, setRevealKey] = useState(false);
  const [testingEngine, setTestingEngine] = useState<string | null>(null);
  const [testResults, setTestResults] = useState<Record<string, ToApiTestResult>>({});

  const origin =
    typeof window !== 'undefined' && window.location.origin
      ? window.location.origin
      : `http://127.0.0.1:${status?.listen_port || '8787'}`;

  const endpoints = status?.to_api_endpoints || {
    unified: '/v1/gemini-web',
    chrome: '/v1/bridge/chrome',
    sidecar: '/v1/bridge/sidecar',
  };
  const apiKey = status?.to_api_key || '';
  const extTabs = status?.extension_tabs || [];
  const chromeOnline = Boolean(status?.extension_connected && extTabs.length > 0);
  const sidecarOnline = Boolean(status?.sidecar_reachable);
  const sidecarModels = status?.sidecar_available_models ?? 0;

  const endpointCards = [
    {
      engine: 'unified' as const,
      title: '双引擎聚合入口（推荐 · Magpie 仅配 1 个 Provider）',
      badge: '自动分流',
      badgeTone: 'accent' as const,
      baseUrl: `${origin}${endpoints.unified}`,
      sampleModel: chromeOnline ? 'chrome-auto' : status?.default_model || 'gemini-auto',
      desc: '同时汇聚 Chrome 与 Go 边车在线模型；模型 ID 以 chrome- / gemini-ext- 开头自动走浏览器，其余走 Go 边车。',
      providerName: 'MCPBox Web Bridge',
    },
    {
      engine: 'chrome' as const,
      title: 'Chrome 同步控制专用入口',
      badge: chromeOnline ? `${extTabs.length} 标签页在线` : '待连接浏览器',
      badgeTone: chromeOnline ? ('success' as const) : ('warning' as const),
      baseUrl: `${origin}${endpoints.chrome}`,
      sampleModel: 'chrome-auto',
      desc: '固定直连 Chrome 扩展同步控制，不受对话工作台当前切换模式影响；支持图片 base64（image_url）与多标签页调度。',
      providerName: 'MCPBox Chrome',
    },
    {
      engine: 'sidecar' as const,
      title: 'Go 边车协议专用入口',
      badge: sidecarOnline ? `${sidecarModels} 模型在线` : '边车未运行',
      badgeTone: sidecarOnline ? ('success' as const) : ('warning' as const),
      baseUrl: `${origin}${endpoints.sidecar}`,
      sampleModel: status?.default_model || 'gemini-auto',
      desc: '固定直连本地 Go 边车协议引擎，无需开浏览器窗口；支持完整多账号轮询、思考强度与流式 Tool Calls 校验。',
      providerName: 'MCPBox Go Sidecar',
    },
  ];

  const handleTestEngine = async (engine: 'unified' | 'chrome' | 'sidecar') => {
    setTestingEngine(engine);
    try {
      const res = await apiFetch<ToApiTestResult>('/api/admin/gemini-web/to-api/test', {
        method: 'POST',
        body: JSON.stringify({ engine }),
      });
      setTestResults((prev) => ({ ...prev, [engine]: res }));
      if (res.ok) {
        message.success(`实测通过：发现 ${res.model_count} 个模型（${res.latency_ms}ms）`);
      } else {
        message.warning(res.error || '实测未发现可用模型');
      }
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '实测请求失败');
    } finally {
      setTestingEngine(null);
    }
  };

  const handleCopyMagpieSnippet = async (card: (typeof endpointCards)[number]) => {
    const snippet = JSON.stringify(
      {
        name: card.providerName,
        type: 'openai-compatible',
        base_url: card.baseUrl,
        api_key: apiKey || '<TO_API_KEY>',
        default_model: card.sampleModel,
      },
      null,
      2
    );
    const ok = await copyTextToClipboard(snippet);
    if (ok) message.success(`已复制「${card.providerName}」Magpie 配置 JSON`);
    else message.error('复制失败，请手动复制');
  };

  const handleCopyCurl = async (card: (typeof endpointCards)[number]) => {
    const keyHeader =
      toApiLoopbackNoAuth && !apiKey
        ? ''
        : ` \\\n  -H "Authorization: Bearer ${apiKey || '<YOUR_TO_API_KEY>'}"`;
    const cmd =
      `curl -X POST "${card.baseUrl}/chat/completions" \\\n` +
      `  -H "Content-Type: application/json"${keyHeader} \\\n` +
      `  -d '{"model":"${card.sampleModel}","stream":true,"messages":[{"role":"user","content":"你好，请自我介绍"}]}'`;
    const ok = await copyTextToClipboard(cmd);
    if (ok) message.success('已复制 OpenAI 兼容 cURL 测试命令');
    else message.error('复制失败，请手动复制');
  };

  return (
    <div className="mb-stack-16">
      {/* Dual Engine Live Status Summary */}
      <div className={styles.formGrid2}>
        <div className={styles.surfaceCard}>
          <div className="mb-row-between">
            <div className="mb-row">
              <ChromeOutlined className="mb-accent" />
              <span className="mb-fw-600">Chrome 同步控制引擎</span>
              <StatusDot status={chromeOnline ? 'ok' : status?.extension_connected ? 'warn' : 'idle'} />
              <StatusChip tone={chromeOnline ? 'success' : 'warning'}>
                {chromeOnline
                  ? `在线 · ${extTabs.length} 个标签页`
                  : status?.extension_connected
                    ? '扩展已连 · 待开网页'
                    : '未连接'}
              </StatusChip>
            </div>
            <Button size="small" type="link" onClick={() => onSwitchTab('chrome')}>
              配置与标签页 →
            </Button>
          </div>
          <div className="mb-text-xs mb-muted">
            对外模型 ID：<code>chrome-auto</code>（自动挑空闲标签页）或指定标签页 <code>chrome-tab-&lt;conn&gt;:&lt;tab_id&gt;</code>
          </div>
        </div>

        <div className={styles.surfaceCard}>
          <div className="mb-row-between">
            <div className="mb-row">
              <CloudServerOutlined className="mb-accent" />
              <span className="mb-fw-600">Go 边车协议引擎</span>
              <StatusDot status={sidecarOnline ? 'ok' : status?.sidecar_running ? 'warn' : 'idle'} />
              <StatusChip tone={sidecarOnline ? 'success' : 'warning'}>
                {sidecarOnline
                  ? `在线 · ${sidecarModels} 个模型`
                  : status?.sidecar_running
                    ? '运行中（待核验）'
                    : '未启动'}
              </StatusChip>
            </div>
            <Button size="small" type="link" onClick={() => onSwitchTab('sidecar')}>
              启停与账号管理 →
            </Button>
          </div>
          <div className="mb-text-xs mb-muted">
            {sidecarOnline
              ? `监听地址：${status?.base_url || 'http://127.0.0.1:18007/v1'}，可与 Chrome 同步控制同时给 Magpie 调度`
              : status?.sidecar_last_error || '可在「Go 边车引擎」页一键启动，与 Chrome 扩展并行对外提供 API'}
          </div>
        </div>
      </div>

      {/* 3 OpenAI Compatible Endpoint Cards */}
      <div className={styles.surfaceCard}>
        <div className="mb-row-between">
          <div>
            <div className="mb-fw-600">OpenAI 兼容接入地址（Base URL）</div>
            <div className="mb-text-xs mb-muted">
              将任意一组 Base URL 与下方 To-API Key 填入 Magpie（Provider 类型选 OpenAI Compatible）即可直接调度。
            </div>
          </div>
          <StatusChip tone={toApiEnabled ? 'success' : 'warning'}>
            {toApiEnabled ? 'To-API 服务已开启' : 'To-API 服务已关闭'}
          </StatusChip>
        </div>

        <div className="mb-stack-12">
          {endpointCards.map((card) => {
            const testRes = testResults[card.engine];
            return (
              <div key={card.engine} className={styles.resultCard}>
                <div className={styles.resultHead}>
                  <div className="mb-row-wrap">
                    <ApiOutlined className="mb-accent" />
                    <span className="mb-fw-600">{card.title}</span>
                    <StatusChip tone={card.badgeTone}>{card.badge}</StatusChip>
                  </div>
                  <div className="mb-row-wrap">
                    <Button
                      size="small"
                      icon={<ThunderboltOutlined />}
                      loading={testingEngine === card.engine}
                      onClick={() => void handleTestEngine(card.engine)}
                    >
                      实测 /models
                    </Button>
                    <Button
                      size="small"
                      icon={<CopyOutlined />}
                      onClick={() => void handleCopyMagpieSnippet(card)}
                    >
                      复制 Magpie JSON
                    </Button>
                    <Button
                      size="small"
                      type="text"
                      onClick={() => void handleCopyCurl(card)}
                    >
                      复制 cURL
                    </Button>
                  </div>
                </div>

                <CopyText text={card.baseUrl} mono />
                <div className="mb-text-xs mb-muted">{card.desc}</div>

                {testRes && (
                  <div className="mb-row-wrap">
                    <Tag color={testRes.ok ? 'green' : 'orange'}>
                      {testRes.ok
                        ? `通过 · ${testRes.model_count} 模型 · ${testRes.latency_ms}ms`
                        : `未就绪 · ${testRes.error || '无可用模型'}`}
                    </Tag>
                    {testRes.sample_models.map((mid) => (
                      <Tag key={mid}>{mid}</Tag>
                    ))}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </div>

      {/* Key & Policy Configuration */}
      <div className={styles.surfaceCard}>
        <div className="mb-row-between">
          <span className="mb-fw-600">To-API 鉴权密钥与会话策略</span>
          <div className="mb-row">
            {isDirty && (
              <Button size="small" onClick={onDiscardConfig}>
                放弃更改
              </Button>
            )}
            <Button
              size="small"
              type="primary"
              icon={<SaveOutlined />}
              disabled={!isDirty}
              loading={saving}
              onClick={onSaveConfig}
            >
              保存设置
            </Button>
          </div>
        </div>

        <div className={styles.formGrid2}>
          <div className={styles.formField}>
            <span className={styles.fieldLabel}>
              专属 To-API Key（填入 Magpie API Key，兼容 Bearer 与 x-api-key）
            </span>
            <div className="mb-row-between">
              <CopyText text={apiKey} displayText={revealKey ? apiKey : maskKey(apiKey)} mono />
              <div className="mb-row">
                <Tooltip title={revealKey ? '隐藏明文' : '显示明文'}>
                  <Button
                    size="small"
                    type="text"
                    icon={revealKey ? <EyeInvisibleOutlined /> : <EyeOutlined />}
                    onClick={() => setRevealKey((v) => !v)}
                  />
                </Tooltip>
                <Popconfirm
                  title="确认重新生成 To-API 密钥？"
                  description="重置后旧密钥立即失效，需在 Magpie 中更新为新密钥。"
                  okText="确认重置"
                  cancelText="取消"
                  onConfirm={onRotateToApiKey}
                >
                  <Button size="small" icon={<ReloadOutlined />} loading={actionBusy}>
                    重置 Key
                  </Button>
                </Popconfirm>
              </div>
            </div>
            <span className={styles.fieldHint}>
              同时向下兼容原有 MCP Bearer Token；此专属 Key 仅可调用逆向桥接 OpenAI 端点，不会暴露本机文件/终端 MCP 工具。
            </span>
          </div>

          <div className={styles.formField}>
            <span className={styles.fieldLabel}>
              Chrome To-API 会话策略{' '}
              <Tooltip title="OpenAI 客户端（如 Magpie）每次请求都会附带完整历史 messages[]。推荐选择「每次请求新开会话」避免网页端重复累加上下文，或选「粘性复用」按 X-Magpie-Session 复用同一网页会话。">
                <QuestionCircleOutlined className="mb-muted" />
              </Tooltip>
            </span>
            <Select
              className={styles.fullWidth}
              value={toApiSessionMode}
              options={SESSION_MODE_OPTIONS}
              onChange={onChangeSessionMode}
            />
            <span className={styles.fieldHint}>
              该策略仅影响外部 OpenAI To-API 调用，不干扰对话工作台里手动聊天。
            </span>
          </div>
        </div>

        <div className={styles.toggleGrid}>
          <div className={styles.toggleCard}>
            <div className={styles.toggleCardText}>
              <span className={styles.toggleCardTitle}>开启 OpenAI To-API 服务</span>
              <span className={styles.toggleCardDesc}>
                关闭后所有 /v1/bridge/* 与 /v1/gemini-web/* 端点返回 503
              </span>
            </div>
            <Switch size="small" checked={toApiEnabled} onChange={onChangeToApiEnabled} />
          </div>

          <div className={styles.toggleCard}>
            <div className={styles.toggleCardText}>
              <span className={styles.toggleCardTitle}>允许本机环回（127.0.0.1）免 Key 直连</span>
              <span className={styles.toggleCardDesc}>
                仅限无反向代理头的本机直连；公网穿透或局域网访问仍强制校验 Key
              </span>
            </div>
            <Switch
              size="small"
              checked={toApiLoopbackNoAuth}
              onChange={onChangeLoopbackNoAuth}
            />
          </div>
        </div>

        <Alert
          type="info"
          showIcon
          message="防递归死循环保护已自动生效"
          description="当你在「对话工作台 · 方案 1（API 直连 Magpie）」发消息时，请求会自动附带 X-McpBox-Hop: 1；若 Magpie 路由组误将流量再次指回本机 To-API，服务端会立即以 400 loop_detected 拦截，杜绝死循环。"
        />
      </div>
    </div>
  );
}
