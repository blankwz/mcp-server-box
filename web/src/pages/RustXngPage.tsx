import React, { useCallback, useEffect, useState } from 'react';
import {
  Alert,
  Button,
  Card,
  Col,
  Divider,
  Input,
  InputNumber,
  List,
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
  CheckCircleOutlined,
  CloseCircleOutlined,
  PlayCircleOutlined,
  ReloadOutlined,
  SafetyOutlined,
  SaveOutlined,
  SearchOutlined,
  StopOutlined,
} from '@ant-design/icons';
import { apiFetch, isSafeHttpUrl } from '../api';
import styles from './devPages.module.css';

const { Text, Paragraph } = Typography;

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

export function RustXngPage() {
  const [loading, setLoading] = useState(false);
  const [saving, setSaving] = useState(false);
  const [acting, setActing] = useState(false);
  const [pluginEnabled, setPluginEnabled] = useState(true);
  const [status, setStatus] = useState<RustXngStatusSnapshot | null>(null);
  const [cfg, setCfg] = useState<RustXngConfig>({
    auto_start: false,
    bin_path: '',
    external_url: '',
    port: 29483,
    profile: 'standard',
    config_path: '',
    max_results: 5,
    max_page_chars: 4000,
    session_url_guard: true,
  });

  const [testQuery, setTestQuery] = useState('tokio runtime documentation');
  const [testing, setTesting] = useState(false);
  const [testResults, setTestResults] = useState<SearchResultItem[]>([]);
  const [testError, setTestError] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const res = await apiFetch<RustXngStatusResponse>('/api/admin/rustxng/status');
      setPluginEnabled(res.plugin_enabled);
      setCfg(res.config);
      setStatus(res.status);
    } catch (e: any) {
      message.error(e.message || '加载 RustXNG 状态失败');
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  const handleSave = async () => {
    setSaving(true);
    try {
      await apiFetch('/api/admin/rustxng/config', {
        method: 'PUT',
        body: JSON.stringify(cfg),
      });
      message.success('RustXNG 配置已保存');
      await load();
    } catch (e: any) {
      message.error(e.message);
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
    } catch (e: any) {
      message.error(e.message);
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
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setActing(false);
    }
  };

  const handleTestSearch = async () => {
    if (!testQuery.trim()) return;
    setTesting(true);
    setTestError(null);
    try {
      const res = await apiFetch<{ ok: boolean; result?: { results?: SearchResultItem[] } }>(
        '/api/admin/rustxng/test-search',
        {
          method: 'POST',
          body: JSON.stringify({ query: testQuery.trim(), max_results: cfg.max_results }),
        }
      );
      setTestResults(res.result?.results || []);
      await load();
    } catch (e: any) {
      setTestError(e.message || '搜索失败');
      setTestResults([]);
    } finally {
      setTesting(false);
    }
  };

  return (
    <div className="mb-stack-16">
      <Card
        title={
          <Space>
            <SearchOutlined />
            <span>RustXNG 自托管元搜索与网页正文提取</span>
            {status?.healthz_ok ? (
              <Tag icon={<CheckCircleOutlined />} color="success">
                在线 ({status.mode === 'external' ? '外部实例' : `PID ${status.pid ?? '-'}`})
              </Tag>
            ) : (
              <Tag icon={<CloseCircleOutlined />} color="default">
                未运行
              </Tag>
            )}
            {status && (
              <Tag color={status.readyz_ok ? 'blue' : 'warning'}>
                /readyz: {status.readyz_ok ? '就绪' : '未就绪'}
              </Tag>
            )}
          </Space>
        }
        extra={
          <Space>
            <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={load}>
              刷新
            </Button>
            {status?.mode !== 'external' &&
              (status?.managed_by_sidecar ? (
                <Popconfirm title="停止本地 RustXNG 边车进程？" onConfirm={handleStop}>
                  <Button size="small" danger icon={<StopOutlined />} loading={acting}>
                    停止边车
                  </Button>
                </Popconfirm>
              ) : status?.healthz_ok ? (
                <Tag color="cyan">检测到外部 RustXNG 正在监听该端口</Tag>
              ) : (
                <Button
                  size="small"
                  icon={<PlayCircleOutlined />}
                  loading={acting}
                  onClick={handleStart}
                >
                  启动边车
                </Button>
              ))}
          </Space>
        }
      >
        {!pluginEnabled && (
          <Alert
            type="warning"
            showIcon
            className={styles.mb16}
            message="插件「RustXNG 元搜索」当前未启用"
            description="请先在插件中心启用此插件，AI 客户端才能在 MCP tools/list 中发现并调用 rustxng_search / rustxng_read_page / rustxng_scrape_page。"
          />
        )}

        <Alert
          type="info"
          showIcon
          icon={<SafetyOutlined />}
          className={styles.mb16}
          message="向 AI 暴露 3 个只读 MCP 工具：rustxng_search、rustxng_read_page、rustxng_scrape_page"
          description="借鉴 RustXNG 安全设计：出站强校验 SSRF（拦截内网/回环/IPv6-mapped/NAT64），默认开启「会话 URL 白名单」仅允许抓取本次会话搜索返回过的链接，返回文本附带不可信外部数据提示并受全局字符与字节预算控制。"
        />

        {status?.last_error && (
          <Alert
            type="error"
            showIcon
            className={styles.mb16}
            message="最近一次边车异常"
            description={status.last_error}
          />
        )}

        <Row gutter={[16, 12]}>
          <Col xs={24} md={12}>
            <Text strong className={styles.blockLabel}>
              搜索 Profile（数据源合规档位）
            </Text>
            <Select
              className={styles.fullWidth}
              value={cfg.profile}
              onChange={(v) => setCfg({ ...cfg, profile: v })}
              options={[
                { value: 'standard', label: 'standard（默认：35 个免 Key 公开 API/RSS/JSON 源）' },
                { value: 'clean', label: 'clean（纯离线：仅搜索本地 Tantivy / Wikipedia 索引）' },
                { value: 'full', label: 'full（含额外 HTML 源及可选付费 Exa Search）' },
              ]}
            />
          </Col>

          <Col xs={24} md={6}>
            <Text strong className={styles.blockLabel}>
              本地边车端口 (127.0.0.1)
            </Text>
            <InputNumber
              className={styles.fullWidth}
              min={1024}
              max={65535}
              value={cfg.port}
              disabled={!!cfg.external_url.trim()}
              onChange={(v) => setCfg({ ...cfg, port: v || 29483 })}
            />
          </Col>

          <Col xs={24} md={6}>
            <Text strong className={styles.blockLabel}>
              默认返回条数 (1-10)
            </Text>
            <InputNumber
              className={styles.fullWidth}
              min={1}
              max={10}
              value={cfg.max_results}
              onChange={(v) => setCfg({ ...cfg, max_results: v || 5 })}
            />
          </Col>

          <Col xs={24} md={12}>
            <Text strong className={styles.blockLabel}>
              rustxng 可执行文件路径（留空自动探测）
            </Text>
            <Input
              placeholder={status?.resolved_bin_path || '留空自动探测程序目录 / bin / PATH'}
              value={cfg.bin_path}
              onChange={(e) => setCfg({ ...cfg, bin_path: e.target.value })}
            />
            {status?.candidates && status.candidates.length > 0 && (
              <div className={styles.mt4}>
                <Text type="secondary" className="mb-text-xs">
                  已探测到：{status.candidates[0].path}{' '}
                  {status.candidates[0].version ? `(${status.candidates[0].version})` : ''}
                </Text>
              </div>
            )}
          </Col>

          <Col xs={24} md={12}>
            <Text strong className={styles.blockLabel}>
              外部 RustXNG URL（可选，如 Docker 实例）
            </Text>
            <Input
              placeholder="留空使用本地边车；例如 http://127.0.0.1:29483"
              value={cfg.external_url}
              onChange={(e) => setCfg({ ...cfg, external_url: e.target.value })}
            />
          </Col>

          <Col xs={24} md={12}>
            <Text strong className={styles.blockLabel}>
              自定义 settings.toml 路径（可选）
            </Text>
            <Input
              placeholder="透传给 rustxng --config"
              value={cfg.config_path}
              onChange={(e) => setCfg({ ...cfg, config_path: e.target.value })}
            />
          </Col>

          <Col xs={24} md={12}>
            <Text strong className={styles.blockLabel}>
              单次读页默认字符预算 (500-20000)
            </Text>
            <InputNumber
              className={styles.fullWidth}
              min={500}
              max={20000}
              step={500}
              value={cfg.max_page_chars}
              onChange={(v) => setCfg({ ...cfg, max_page_chars: v || 4000 })}
            />
          </Col>

          <Col xs={24}>
            <Space size={24} wrap>
              <Space>
                <Switch
                  checked={cfg.auto_start}
                  onChange={(v) => setCfg({ ...cfg, auto_start: v })}
                />
                <span>随 mcp-server-box 自动启动边车</span>
              </Space>
              <Space>
                <Switch
                  checked={cfg.session_url_guard}
                  onChange={(v) => setCfg({ ...cfg, session_url_guard: v })}
                />
                <span>
                  会话 URL 白名单防护（已缓存 {status?.cached_session_urls ?? 0} 个搜索 URL）
                </span>
              </Space>
            </Space>
          </Col>
        </Row>

        <Divider className={styles.dividerCompact} />
        <Space>
          <Button type="primary" icon={<SaveOutlined />} loading={saving} onClick={handleSave}>
            保存配置
          </Button>
          <Text type="secondary" className="mb-text-xs">
            当前接入点：{status?.base_url || `http://127.0.0.1:${cfg.port}`}
          </Text>
        </Space>
      </Card>

      <Card title="在线搜索联调测试">
        <Space.Compact className={`${styles.fullWidth} ${styles.mb12}`}>
          <Input
            placeholder="输入测试关键词，例如 tokio runtime documentation"
            value={testQuery}
            onChange={(e) => setTestQuery(e.target.value)}
            onPressEnter={handleTestSearch}
          />
          <Button
            icon={<SearchOutlined />}
            loading={testing}
            onClick={handleTestSearch}
          >
            测试搜索
          </Button>
        </Space.Compact>

        {testError && <Alert type="error" showIcon message={testError} className={styles.mb12} />}

        {testResults.length > 0 && (
          <List
            size="small"
            bordered
            dataSource={testResults}
            renderItem={(item) => (
              <List.Item>
                <div className={styles.fullWidth}>
                  <Space wrap size={6}>
                    {isSafeHttpUrl(item.url) ? (
                      <a href={item.url} target="_blank" rel="noopener noreferrer">
                        <Text strong>{item.title || item.url}</Text>
                      </a>
                    ) : (
                      <Text strong>{item.title || item.url}</Text>
                    )}
                    {item.engine && <Tag>{item.engine}</Tag>}
                  </Space>
                  <Paragraph
                    type="secondary"
                    className={`mb-text-xs ${styles.mt4} ${styles.m0}`}
                    ellipsis={{ rows: 2 }}
                  >
                    {item.snippet}
                  </Paragraph>
                </div>
              </List.Item>
            )}
          />
        )}
      </Card>
    </div>
  );
}
