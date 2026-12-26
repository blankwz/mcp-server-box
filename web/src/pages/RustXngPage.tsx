import { useCallback, useEffect, useMemo, useState } from 'react';
import { Button, Input, InputNumber, Popconfirm, Select, Switch, Tooltip, message } from 'antd';
import {
  CopyOutlined,
  PlayCircleOutlined,
  ReloadOutlined,
  SaveOutlined,
  SearchOutlined,
  StopOutlined,
} from '@ant-design/icons';
import { apiFetch, isSafeHttpUrl } from '../api';
import { useVisibilityPolling } from '../utils/useVisibilityPolling';
import {
  Banner,
  CopyText,
  EmptyState,
  MetricInline,
  MetricRow,
  PageHeader,
  Section,
  StatusChip,
  StatusDot,
  StickySaveBar,
} from '../components/ui';
import styles from './plugins/pluginWorkbench.module.css';

interface RustXngConfig {
  auto_start: boolean;
  bin_path: string;
  external_url: string;
  port: number;
  profile: 'standard' | 'clean' | 'full' | string;
  config_path: string;
  max_results: number;
  max_page_chars: number;
  session_url_guard: boolean;
}

interface RustXngBinaryCandidate {
  path: string;
  file_name: string;
  version?: string | null;
}

interface RustXngStatusSnapshot {
  running: boolean;
  managed_by_sidecar: boolean;
  mode: 'sidecar' | 'external' | string;
  base_url: string;
  healthz_ok: boolean;
  readyz_ok: boolean;
  profile: string;
  configured_bin_path: string;
  resolved_bin_path?: string | null;
  candidates: RustXngBinaryCandidate[];
  pid?: number | null;
  auto_start: boolean;
  session_url_guard: boolean;
  cached_session_urls: number;
  last_error?: string | null;
}

interface RustXngStatusResponse {
  plugin_enabled: boolean;
  config: RustXngConfig;
  status: RustXngStatusSnapshot;
}

interface SearchResultItem {
  title: string;
  url: string;
  snippet: string;
  engine: string;
  publishedDate?: string;
}

const DEFAULT_CFG: RustXngConfig = {
  auto_start: false,
  bin_path: '',
  external_url: '',
  port: 29483,
  profile: 'standard',
  config_path: '',
  max_results: 5,
  max_page_chars: 4000,
  session_url_guard: true,
};

const SAMPLE_QUERIES = [
  'tokio runtime documentation',
  'rust axum 0.8 router guide',
  'model context protocol specification',
  'sqlite wal mode pragma tuning',
];

export function RustXngPage() {
  const [loading, setLoading] = useState(false);
  const [saving, setSaving] = useState(false);
  const [acting, setActing] = useState(false);
  const [pluginEnabled, setPluginEnabled] = useState(true);
  const [status, setStatus] = useState<RustXngStatusSnapshot | null>(null);
  const [cfg, setCfg] = useState<RustXngConfig>(DEFAULT_CFG);
  const [savedCfg, setSavedCfg] = useState<RustXngConfig>(DEFAULT_CFG);

  const [testQuery, setTestQuery] = useState('tokio runtime documentation');
  const [testing, setTesting] = useState(false);
  const [testResults, setTestResults] = useState<SearchResultItem[]>([]);
  const [engineFilter, setEngineFilter] = useState<string>('ALL');
  const [testLatencyMs, setTestLatencyMs] = useState<number | null>(null);
  const [testError, setTestError] = useState<string | null>(null);

  const isDirty = useMemo(() => JSON.stringify(cfg) !== JSON.stringify(savedCfg), [cfg, savedCfg]);

  const engineCounts = useMemo(() => {
    const map = new Map<string, number>();
    for (const r of testResults) {
      if (r.engine) map.set(r.engine, (map.get(r.engine) || 0) + 1);
    }
    return Array.from(map.entries());
  }, [testResults]);

  const displayedResults = useMemo(
    () =>
      engineFilter === 'ALL'
        ? testResults
        : testResults.filter((r) => r.engine === engineFilter),
    [testResults, engineFilter]
  );

  const load = useCallback(async (silent = false) => {
    if (!silent) setLoading(true);
    try {
      const res = await apiFetch<RustXngStatusResponse>('/api/admin/rustxng/status');
      setPluginEnabled(res.plugin_enabled);
      if (!silent) {
        setCfg(res.config);
        setSavedCfg(res.config);
      }
      setStatus(res.status);
    } catch (e: unknown) {
      if (!silent) {
        message.error(e instanceof Error ? e.message : '加载 RustXNG 状态失败');
      }
    } finally {
      if (!silent) setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  useVisibilityPolling(() => load(true), 20_000, !isDirty && !saving && !acting && !testing);

  const handleSave = async () => {
    setSaving(true);
    try {
      await apiFetch('/api/admin/rustxng/config', {
        method: 'PUT',
        body: JSON.stringify(cfg),
      });
      message.success('RustXNG 配置已保存');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存失败');
    } finally {
      setSaving(false);
    }
  };

  const handleStart = async () => {
    setActing(true);
    try {
      await apiFetch('/api/admin/rustxng/start', { method: 'POST' });
      message.success('RustXNG 边车已启动');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '启动失败');
    } finally {
      setActing(false);
    }
  };

  const handleStop = async () => {
    setActing(true);
    try {
      await apiFetch('/api/admin/rustxng/stop', { method: 'POST' });
      message.success('RustXNG 边车已停止');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '停止失败');
    } finally {
      setActing(false);
    }
  };

  const runSearch = async (queryText: string) => {
    const q = queryText.trim();
    if (!q) return;
    setTesting(true);
    setTestError(null);
    const t0 = performance.now();
    try {
      const res = await apiFetch<{ ok: boolean; result?: { results?: SearchResultItem[] } }>(
        '/api/admin/rustxng/test-search',
        {
          method: 'POST',
          body: JSON.stringify({ query: q, max_results: cfg.max_results }),
        }
      );
      setTestLatencyMs(Math.max(1, Math.round(performance.now() - t0)));
      setTestResults(res.result?.results || []);
      setEngineFilter('ALL');
      await load();
    } catch (e: unknown) {
      setTestLatencyMs(Math.max(1, Math.round(performance.now() - t0)));
      setTestError(e instanceof Error ? e.message : '搜索失败');
      setTestResults([]);
    } finally {
      setTesting(false);
    }
  };

  const endpointUrl = status?.base_url || `http://127.0.0.1:${cfg.port}`;

  return (
    <div className="mb-stack-16">
      <PageHeader
        title="RustXNG 元搜索与正文提取"
        description="向 AI 暴露 3 个只读 MCP 工具：rustxng_search、rustxng_read_page、rustxng_scrape_page，内置 SSRF 拦截与会话 URL 白名单防护。"
        actions={
          <>
            <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={() => void load()}>
              刷新
            </Button>
            {status?.mode !== 'external' &&
              (status?.managed_by_sidecar ? (
                <Popconfirm
                  title="停止本地 RustXNG 边车进程？"
                  okText="确认停止"
                  cancelText="取消"
                  okButtonProps={{ danger: true }}
                  onConfirm={() => void handleStop()}
                >
                  <Button size="small" danger icon={<StopOutlined />} loading={acting}>
                    停止边车
                  </Button>
                </Popconfirm>
              ) : status?.healthz_ok ? (
                <StatusChip tone="accent">检测到外部实例监听中</StatusChip>
              ) : (
                <Button
                  size="small"
                  type="primary"
                  icon={<PlayCircleOutlined />}
                  loading={acting}
                  onClick={() => void handleStart()}
                >
                  启动边车
                </Button>
              ))}
          </>
        }
      />

      {!pluginEnabled && (
        <Banner tone="warning">
          插件「RustXNG 元搜索」当前未启用，AI 客户端暂无法在 MCP tools/list 中发现该组工具。
        </Banner>
      )}

      {status?.last_error && (
        <Banner tone="danger">最近一次边车异常：{status.last_error}</Banner>
      )}

      <div className={styles.telemetryStrip}>
        <div className={styles.telemetryLeft}>
          <div className={styles.statusHero}>
            <StatusDot status={status?.healthz_ok ? 'ok' : 'idle'} />
            <span>
              {status?.healthz_ok
                ? status.mode === 'external'
                  ? '外部实例在线'
                  : `边车运行中 (PID ${status.pid ?? '-'})`
                : '未运行'}
            </span>
          </div>
          <MetricRow>
            <MetricInline
              label="/readyz"
              value={status?.readyz_ok ? '就绪' : '未就绪'}
            />
            <MetricInline label="Profile" value={status?.profile || cfg.profile} />
            <MetricInline label="会话白名单" value={`${status?.cached_session_urls ?? 0} URL`} />
          </MetricRow>
        </div>
        <div className={styles.telemetryRight}>
          <CopyText text={endpointUrl} mono />
        </div>
      </div>

      <Section
        title="边车与安全配置"
        description="修改后按 Ctrl/Cmd+S 或点击底部保存栏立即生效。"
        actions={
          <Button
            size="small"
            type="primary"
            icon={<SaveOutlined />}
            disabled={!isDirty}
            loading={saving}
            onClick={() => void handleSave()}
          >
            保存配置
          </Button>
        }
      >
        <div className={styles.surfaceCard}>
          <div className={styles.formGrid3}>
            <div className={styles.formField}>
              <span className={styles.fieldLabel}>搜索 Profile（数据源合规档位）</span>
              <Select
                className={styles.fullWidth}
                value={cfg.profile}
                onChange={(v) => setCfg({ ...cfg, profile: v })}
                options={[
                  { value: 'standard', label: 'standard（35 个免 Key 公开源）' },
                  { value: 'clean', label: 'clean（纯离线本地索引）' },
                  { value: 'full', label: 'full（含 HTML 源及可选 Exa）' },
                ]}
              />
              <span className={styles.fieldHint}>
                {cfg.profile === 'clean'
                  ? '离线安全档：仅检索本地索引，零公网外联请求。'
                  : cfg.profile === 'full'
                    ? '扩展源档：包含更多网页抓取源与可选付费搜索。'
                    : '推荐默认档：聚合 35 个免 API Key 公开 API / RSS / JSON 源。'}
              </span>
            </div>

            <div className={styles.formField}>
              <span className={styles.fieldLabel}>本地边车端口 (127.0.0.1)</span>
              <InputNumber
                className={styles.fullWidth}
                min={1024}
                max={65535}
                value={cfg.port}
                disabled={Boolean(cfg.external_url.trim())}
                onChange={(v) => setCfg({ ...cfg, port: v || 29483 })}
              />
            </div>

            <div className={styles.formField}>
              <span className={styles.fieldLabel}>默认返回条数 (1-10)</span>
              <InputNumber
                className={styles.fullWidth}
                min={1}
                max={10}
                value={cfg.max_results}
                onChange={(v) => setCfg({ ...cfg, max_results: v || 5 })}
              />
            </div>
          </div>

          <div className={styles.formGrid2}>
            <div className={styles.formField}>
              <span className={styles.fieldLabel}>rustxng 可执行文件路径（留空自动探测）</span>
              <Input
                placeholder={status?.resolved_bin_path || '留空自动探测程序目录 / bin / PATH'}
                value={cfg.bin_path}
                onChange={(e) => setCfg({ ...cfg, bin_path: e.target.value })}
              />
              {status?.candidates && status.candidates.length > 0 && (
                <div className={styles.quickChipsRow}>
                  <span className={styles.fieldHint}>已探测：</span>
                  {status.candidates.slice(0, 3).map((c) => (
                    <button
                      key={c.path}
                      type="button"
                      className={styles.quickChip}
                      onClick={() => setCfg({ ...cfg, bin_path: c.path })}
                    >
                      {c.file_name}
                      {c.version ? ` (${c.version})` : ''}
                    </button>
                  ))}
                </div>
              )}
            </div>

            <div className={styles.formField}>
              <span className={styles.fieldLabel}>外部 RustXNG URL（可选，如 Docker 实例）</span>
              <Input
                placeholder="留空使用本地边车；例如 http://127.0.0.1:29483"
                value={cfg.external_url}
                onChange={(e) => setCfg({ ...cfg, external_url: e.target.value })}
              />
            </div>

            <div className={styles.formField}>
              <span className={styles.fieldLabel}>自定义 settings.toml 路径（可选）</span>
              <Input
                placeholder="透传给 rustxng --config"
                value={cfg.config_path}
                onChange={(e) => setCfg({ ...cfg, config_path: e.target.value })}
              />
            </div>

            <div className={styles.formField}>
              <span className={styles.fieldLabel}>单次读页默认字符预算 (500-20000)</span>
              <InputNumber
                className={styles.fullWidth}
                min={500}
                max={20000}
                step={500}
                value={cfg.max_page_chars}
                onChange={(v) => setCfg({ ...cfg, max_page_chars: v || 4000 })}
              />
            </div>
          </div>

          <div className={styles.toggleGrid}>
            <div className={styles.toggleCard}>
              <div className={styles.toggleCardText}>
                <span className={styles.toggleCardTitle}>随 mcp-server-box 自动启动边车</span>
                <span className={styles.toggleCardDesc}>启动主程序时自动拉起本地 RustXNG 进程</span>
              </div>
              <Switch
                size="small"
                checked={cfg.auto_start}
                onChange={(v) => setCfg({ ...cfg, auto_start: v })}
              />
            </div>
            <div className={styles.toggleCard}>
              <div className={styles.toggleCardText}>
                <span className={styles.toggleCardTitle}>会话 URL 白名单防护</span>
                <span className={styles.toggleCardDesc}>
                  仅允许抓取本次会话搜索返回过的链接（已缓存 {status?.cached_session_urls ?? 0} 个）
                </span>
              </div>
              <Switch
                size="small"
                checked={cfg.session_url_guard}
                onChange={(v) => setCfg({ ...cfg, session_url_guard: v })}
              />
            </div>
          </div>
        </div>
      </Section>

      <Section
        title="在线搜索联调演练场"
        description="即时测试元搜索引擎连通性，并自动将返回链接加入当前会话白名单。"
        actions={
          testLatencyMs !== null ? (
            <div className="mb-row-wrap">
              <StatusChip tone={testError ? 'danger' : 'success'}>
                {testError ? '查询失败' : `${testResults.length} 条结果`}
              </StatusChip>
              <span className="mb-text-xs mb-muted mb-mono">{testLatencyMs} ms</span>
            </div>
          ) : undefined
        }
      >
        <div className={styles.surfaceCard}>
          <div className={styles.searchBarRow}>
            <Input
              placeholder="输入测试关键词，按 Enter 立即搜索…"
              value={testQuery}
              onChange={(e) => setTestQuery(e.target.value)}
              onPressEnter={() => void runSearch(testQuery)}
              allowClear
            />
            <Button
              type="primary"
              icon={<SearchOutlined />}
              loading={testing}
              onClick={() => void runSearch(testQuery)}
            >
              测试搜索
            </Button>
          </div>

          <div className={styles.quickChipsRow}>
            <span className={styles.fieldHint}>快捷示例：</span>
            {SAMPLE_QUERIES.map((q) => (
              <button
                key={q}
                type="button"
                className={styles.quickChip}
                onClick={() => {
                  setTestQuery(q);
                  void runSearch(q);
                }}
              >
                {q}
              </button>
            ))}
          </div>

          {testError && <Banner tone="danger">{testError}</Banner>}

          {engineCounts.length > 0 && (
            <div className={styles.playgroundBar}>
              <div className={styles.quickChipsRow}>
                <span className={styles.fieldHint}>按引擎筛选：</span>
                <button
                  type="button"
                  className={`${styles.quickChip} ${engineFilter === 'ALL' ? styles.modelChipActive : ''}`}
                  onClick={() => setEngineFilter('ALL')}
                >
                  全部 ({testResults.length})
                </button>
                {engineCounts.map(([eng, cnt]) => (
                  <button
                    key={eng}
                    type="button"
                    className={`${styles.quickChip} ${engineFilter === eng ? styles.modelChipActive : ''}`}
                    onClick={() => setEngineFilter(engineFilter === eng ? 'ALL' : eng)}
                  >
                    {eng} · {cnt}
                  </button>
                ))}
              </div>
              <Button
                size="small"
                type="text"
                onClick={() => {
                  setTestResults([]);
                  setTestLatencyMs(null);
                  setEngineFilter('ALL');
                }}
              >
                清空结果
              </Button>
            </div>
          )}

          {displayedResults.length > 0 ? (
            <div className={styles.resultList}>
              {displayedResults.map((item, i) => (
                <div key={`${item.url}-${i}`} className={styles.resultCard}>
                  <div className={styles.resultHead}>
                    <div className="mb-row-wrap">
                      {isSafeHttpUrl(item.url) ? (
                        <a
                          href={item.url}
                          target="_blank"
                          rel="noopener noreferrer"
                          className={styles.resultTitleLink}
                        >
                          {item.title || item.url}
                        </a>
                      ) : (
                        <span className={styles.resultTitleLink}>{item.title || item.url}</span>
                      )}
                      {item.engine && <StatusChip tone="accent">{item.engine}</StatusChip>}
                    </div>
                    <Tooltip title="复制 Markdown 引用链接">
                      <Button
                        size="small"
                        type="text"
                        icon={<CopyOutlined />}
                        onClick={() => {
                          void navigator.clipboard?.writeText(
                            `[${item.title || item.url}](${item.url})`
                          );
                          message.success('已复制 Markdown 引用');
                        }}
                      />
                    </Tooltip>
                  </div>
                  <span className={styles.resultUrl} title={item.url}>
                    {item.url}
                  </span>
                  {item.snippet && <div className={styles.resultSnippet}>{item.snippet}</div>}
                </div>
              ))}
            </div>
          ) : (
            !testing &&
            !testError && (
              <EmptyState
                title="点击示例关键词或输入查询开始联调"
                description="搜索结果会实时展示来源引擎、响应耗时并支持一键复制 Markdown 引用。"
              />
            )
          )}
        </div>
      </Section>

      <StickySaveBar
        open={isDirty}
        saving={saving}
        summary="RustXNG 配置有未保存的更改"
        onSave={() => void handleSave()}
        onDiscard={() => setCfg(savedCfg)}
      />
    </div>
  );
}
