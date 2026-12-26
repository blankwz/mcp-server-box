import { useCallback, useEffect, useMemo, useState } from 'react';
import { Button, Collapse, Input, Popconfirm, message } from 'antd';
import {
  AppstoreOutlined,
  CodeOutlined,
  CopyOutlined,
  FormatPainterOutlined,
  LinkOutlined,
  PlayCircleOutlined,
  SaveOutlined,
} from '@ant-design/icons';
import { LoadedPlugin, apiFetch, isSafeHttpUrl } from '../../api';
import {
  Banner,
  CodeBlock,
  ListSkeleton,
  PageHeader,
  Section,
  StatusChip,
  StickySaveBar,
} from '../../components/ui';
import { useNavigation } from '../../utils/navigation';
import { MagpieSandboxFrame } from './MagpieSandboxFrame';
import styles from './plugins.module.css';

function buildSampleFromSchema(schema: Record<string, unknown> | undefined): Record<string, unknown> {
  if (!schema || typeof schema !== 'object') return {};
  const props = schema.properties as Record<string, Record<string, unknown>> | undefined;
  if (!props || typeof props !== 'object') return {};
  const out: Record<string, unknown> = {};
  for (const [key, def] of Object.entries(props)) {
    if (!def || typeof def !== 'object') {
      out[key] = '';
      continue;
    }
    if (def.default !== undefined) {
      out[key] = def.default;
    } else if (Array.isArray(def.enum) && def.enum.length > 0) {
      out[key] = def.enum[0];
    } else if (def.type === 'number' || def.type === 'integer') {
      out[key] = 0;
    } else if (def.type === 'boolean') {
      out[key] = false;
    } else if (def.type === 'array') {
      out[key] = [];
    } else if (def.type === 'object') {
      out[key] = {};
    } else {
      out[key] = '';
    }
  }
  return out;
}

interface PluginDetailResp {
  spec: string;
  version: string;
  description: string;
  homepage?: string | null;
  repo_url?: string | null;
  permissions: string[];
  default_options: Record<string, unknown>;
  tools: Array<{
    plugin_id: string;
    tool_name: string;
    full_name: string;
    description: string;
    input_schema: Record<string, unknown>;
  }>;
  readme: string;
}

export interface ExternalPluginWorkbenchProps {
  plugin: LoadedPlugin;
}

export function ExternalPluginWorkbench({ plugin }: ExternalPluginWorkbenchProps) {
  const { refreshPlugins, navigate } = useNavigation();
  const [detail, setDetail] = useState<PluginDetailResp | null>(null);
  const [loading, setLoading] = useState(true);
  const initialOptionsText = useMemo(
    () => JSON.stringify(plugin.options || {}, null, 2),
    [plugin.options]
  );
  const [optionsText, setOptionsText] = useState(initialOptionsText);
  const [savingOpts, setSavingOpts] = useState(false);
  const [toolArgsMap, setToolArgsMap] = useState<Record<string, string>>({});
  const [toolResultMap, setToolResultMap] = useState<
    Record<string, { ok: boolean; text: string; latencyMs: number }>
  >({});
  const [runningTool, setRunningTool] = useState<string | null>(null);
  const [toolSearch, setToolSearch] = useState('');

  const optionsDirty = optionsText !== initialOptionsText;
  const optionsJsonValid = useMemo(() => {
    try {
      const parsed = JSON.parse(optionsText);
      return Boolean(parsed && typeof parsed === 'object' && !Array.isArray(parsed));
    } catch {
      return false;
    }
  }, [optionsText]);
  const [authStatus, setAuthStatus] = useState<{
    configured: boolean;
    masked_key: string;
    auth_key_id: string;
  } | null>(null);
  const [apiKeyInput, setApiKeyInput] = useState('');
  const [savingAuth, setSavingAuth] = useState(false);

  const loadAuth = useCallback(() => {
    apiFetch<{ configured: boolean; masked_key: string; auth_key_id: string }>(
      `/api/admin/plugins/${encodeURIComponent(plugin.id)}/auth`
    )
      .then((res) => setAuthStatus(res))
      .catch(() => setAuthStatus(null));
  }, [plugin.id]);

  useEffect(() => {
    setOptionsText(JSON.stringify(plugin.options || {}, null, 2));
    setLoading(true);
    loadAuth();
    apiFetch<PluginDetailResp>(`/api/admin/plugins/detail?spec=${encodeURIComponent(plugin.spec)}`)
      .then((d) => setDetail(d))
      .catch(() => setDetail(null))
      .finally(() => setLoading(false));
  }, [plugin.id, plugin.spec, plugin.options, loadAuth]);

  const handleSaveApiKey = async () => {
    if (!apiKeyInput.trim()) {
      message.warning('请输入 API Key');
      return;
    }
    setSavingAuth(true);
    try {
      const res = await apiFetch<{ configured: boolean; masked_key: string; auth_key_id: string }>(
        `/api/admin/plugins/${encodeURIComponent(plugin.id)}/auth`,
        { method: 'PUT', body: JSON.stringify({ api_key: apiKeyInput.trim() }) }
      );
      setAuthStatus(res);
      setApiKeyInput('');
      message.success('API Key 已保存到 plugin-auth.json 并重载插件');
      await refreshPlugins();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存失败');
    } finally {
      setSavingAuth(false);
    }
  };

  const handleDeleteApiKey = async () => {
    setSavingAuth(true);
    try {
      const res = await apiFetch<{ configured: boolean; masked_key: string; auth_key_id: string }>(
        `/api/admin/plugins/${encodeURIComponent(plugin.id)}/auth`,
        { method: 'DELETE' }
      );
      setAuthStatus(res);
      message.success('已清除该插件的 API Key');
      await refreshPlugins();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '清除失败');
    } finally {
      setSavingAuth(false);
    }
  };

  const handleSaveOpts = async () => {
    let parsed: Record<string, unknown>;
    try {
      parsed = JSON.parse(optionsText);
      if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
        message.error('Options 必须是 JSON 对象');
        return;
      }
    } catch {
      message.error('JSON 格式无效');
      return;
    }
    setSavingOpts(true);
    try {
      await apiFetch(`/api/admin/plugins/${encodeURIComponent(plugin.id)}/options`, {
        method: 'PUT',
        body: JSON.stringify({ options: parsed }),
      });
      message.success('插件选项已保存并重载');
      await refreshPlugins();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存失败');
    } finally {
      setSavingOpts(false);
    }
  };

  const handleRunTool = async (fullName: string) => {
    const rawArgs = toolArgsMap[fullName] || '{}';
    let parsed: Record<string, unknown>;
    try {
      parsed = JSON.parse(rawArgs);
    } catch {
      message.error('调用参数不是合法 JSON');
      return;
    }
    setRunningTool(fullName);
    const t0 = performance.now();
    try {
      const res = await apiFetch<{ ok: boolean; result?: unknown; error?: string }>(
        `/api/admin/plugins/${encodeURIComponent(plugin.id)}/tools/${encodeURIComponent(fullName)}/call`,
        { method: 'POST', body: JSON.stringify({ args: parsed }) }
      );
      const latencyMs = Math.max(1, Math.round(performance.now() - t0));
      setToolResultMap((prev) => ({
        ...prev,
        [fullName]: {
          ok: res.ok !== false && !res.error,
          latencyMs,
          text:
            typeof res.result === 'string'
              ? res.result
              : JSON.stringify(res.result ?? res, null, 2),
        },
      }));
    } catch (e: unknown) {
      const latencyMs = Math.max(1, Math.round(performance.now() - t0));
      setToolResultMap((prev) => ({
        ...prev,
        [fullName]: {
          ok: false,
          latencyMs,
          text: `ERROR: ${e instanceof Error ? e.message : '调用失败'}`,
        },
      }));
    } finally {
      setRunningTool(null);
    }
  };

  const handleFormatOptions = () => {
    try {
      const parsed = JSON.parse(optionsText);
      setOptionsText(JSON.stringify(parsed, null, 2));
    } catch {
      message.error('JSON 格式有误，无法格式化');
    }
  };

  const tools = detail?.tools || [];
  const filteredTools = useMemo(() => {
    const q = toolSearch.trim().toLowerCase();
    if (!q) return tools;
    return tools.filter(
      (t) =>
        t.full_name.toLowerCase().includes(q) ||
        (t.description || '').toLowerCase().includes(q)
    );
  }, [tools, toolSearch]);

  return (
    <div className={styles.workbenchWrap}>
      <PageHeader
        breadcrumb={[
          { label: '插件中心', onClick: () => navigate('plugins') },
          { label: plugin.name },
        ]}
        title={
          <span className="mb-row-wrap">
            <span>{plugin.name}</span>
            <StatusChip tone="accent">{plugin.kind}</StatusChip>
            <StatusChip tone="neutral">v{plugin.version}</StatusChip>
          </span>
        }
        description={plugin.summary_zh || plugin.description || plugin.spec}
        actions={
          <>
            {isSafeHttpUrl(detail?.homepage) && (
              <Button size="small" icon={<LinkOutlined />} href={detail!.homepage!} target="_blank" rel="noopener noreferrer">
                主页
              </Button>
            )}
            {isSafeHttpUrl(detail?.repo_url) && (
              <Button size="small" icon={<LinkOutlined />} href={detail!.repo_url!} target="_blank" rel="noopener noreferrer">
                源码
              </Button>
            )}
            <Button size="small" icon={<AppstoreOutlined />} onClick={() => navigate('plugins')}>
              插件中心
            </Button>
          </>
        }
      />

      {plugin.load_error && <Banner tone="danger">{plugin.load_error}</Banner>}

      {Array.isArray(plugin.panel_urls) && plugin.panel_urls.length > 0 && (
        <div className="mb-stack-16">
          {plugin.panel_urls.map((pn) => {
            const pTitle = pn.titles?.zh || pn.title || plugin.name;
            return (
              <Section key={`panel-${pn.index}`} title={pTitle}>
                <div className={`mb-surface ${styles.panelSurface}`}>
                  <MagpieSandboxFrame plugin={plugin} src={pn.url} title={pTitle} isPanel />
                </div>
              </Section>
            );
          })}
        </div>
      )}

      {loading ? (
        <ListSkeleton rows={3} />
      ) : tools.length > 0 ? (
        <Section
          title={`已暴露的 MCP 工具 (${tools.length})`}
          description="AI 客户端可直接调用，也可在此填入 JSON 参数进行本地调试。"
          actions={
            tools.length >= 4 ? (
              <Input
                size="small"
                allowClear
                placeholder="筛选工具名或描述…"
                value={toolSearch}
                onChange={(e) => setToolSearch(e.target.value)}
              />
            ) : undefined
          }
        >
          <Collapse
            items={filteredTools.map((t) => ({
              key: t.full_name,
              label: (
                <div className="mb-row-wrap">
                  <code className="mb-mono mb-fw-600">{t.full_name}</code>
                  <Button
                    type="text"
                    size="small"
                    icon={<CopyOutlined />}
                    onClick={(e) => {
                      e.stopPropagation();
                      void navigator.clipboard?.writeText(t.full_name);
                      message.success(`已复制 MCP 工具名：${t.full_name}`);
                    }}
                  />
                  <span className="mb-text-xs mb-muted">{t.description}</span>
                </div>
              ),
              children: (
                <div className="mb-stack-12">
                  <div className="mb-stack-4">
                    <span className="mb-text-xs mb-muted">参数 Schema：</span>
                    <pre className={styles.monoPre}>
                      {JSON.stringify(t.input_schema || {}, null, 2)}
                    </pre>
                  </div>
                  <div className="mb-stack-4">
                    <div className={styles.toolTesterBar}>
                      <span className="mb-text-xs mb-muted">调试参数 (JSON，Ctrl/Cmd+Enter 运行)：</span>
                      <div className="mb-row">
                        <Button
                          size="small"
                          type="text"
                          icon={<CodeOutlined />}
                          onClick={() => {
                            const sample = buildSampleFromSchema(t.input_schema);
                            setToolArgsMap((prev) => ({
                              ...prev,
                              [t.full_name]: JSON.stringify(sample, null, 2),
                            }));
                          }}
                        >
                          填充示例
                        </Button>
                        <Button
                          size="small"
                          type="text"
                          icon={<FormatPainterOutlined />}
                          onClick={() => {
                            try {
                              const parsed = JSON.parse(toolArgsMap[t.full_name] || '{}');
                              setToolArgsMap((prev) => ({
                                ...prev,
                                [t.full_name]: JSON.stringify(parsed, null, 2),
                              }));
                            } catch {
                              message.error('参数 JSON 语法错误');
                            }
                          }}
                        >
                          格式化
                        </Button>
                      </div>
                    </div>
                    <Input.TextArea
                      rows={3}
                      value={toolArgsMap[t.full_name] ?? '{}'}
                      onChange={(e) =>
                        setToolArgsMap((prev) => ({ ...prev, [t.full_name]: e.target.value }))
                      }
                      onKeyDown={(e) => {
                        if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
                          e.preventDefault();
                          void handleRunTool(t.full_name);
                        }
                      }}
                      className={styles.monoTextarea}
                    />
                  </div>
                  <div className={styles.toolTesterBar}>
                    <Button
                      size="small"
                      type="primary"
                      icon={<PlayCircleOutlined />}
                      loading={runningTool === t.full_name}
                      onClick={() => void handleRunTool(t.full_name)}
                    >
                      运行测试
                    </Button>
                    {toolResultMap[t.full_name] && (
                      <div className={styles.toolStatusMeta}>
                        <StatusChip tone={toolResultMap[t.full_name].ok ? 'success' : 'danger'}>
                          {toolResultMap[t.full_name].ok ? '执行成功' : '执行失败'}
                        </StatusChip>
                        <span className="mb-text-xs mb-muted mb-mono">
                          {toolResultMap[t.full_name].latencyMs} ms
                        </span>
                      </div>
                    )}
                  </div>
                  {toolResultMap[t.full_name] !== undefined && (
                    <CodeBlock code={toolResultMap[t.full_name].text} language="json" />
                  )}
                </div>
              ),
            }))}
          />
        </Section>
      ) : (
        <Banner tone="info">
          {plugin.kind === 'tools'
            ? '该工具插件当前未导出可调用工具（可能需要先配置 Options / API Key 或安装运行时依赖）。'
            : `该插件类型为「${plugin.kind}」，可在下方编辑插件选项或查阅说明文档。`}
        </Banner>
      )}

      {(plugin.kind === 'tools' || plugin.kind === 'provider') && (
        <Section
          title="API Key 凭证配置"
          description={`以兼容 Magpie 的格式保存在本地 plugin-auth.json（键名：${authStatus?.auth_key_id || plugin.id}）。`}
          actions={
            authStatus?.configured ? (
              <StatusChip tone="success">已配置 {authStatus.masked_key}</StatusChip>
            ) : undefined
          }
        >
          <div className={styles.authRow}>
            <Input.Password
              placeholder="输入该插件所需的 API Key…"
              value={apiKeyInput}
              onChange={(e) => setApiKeyInput(e.target.value)}
              onPressEnter={() => void handleSaveApiKey()}
            />
            <Button loading={savingAuth} onClick={() => void handleSaveApiKey()}>
              保存凭证
            </Button>
            {authStatus?.configured && (
              <Popconfirm
                title="确认清除该插件的 API Key？"
                description="清除后该插件依赖此凭证的工具调用将失效。"
                okText="确认清除"
                cancelText="取消"
                okButtonProps={{ danger: true }}
                onConfirm={() => void handleDeleteApiKey()}
              >
                <Button danger loading={savingAuth}>
                  清除
                </Button>
              </Popconfirm>
            )}
          </div>
        </Section>
      )}

      <Section
        title="插件选项 (plugins.json options)"
        actions={
          <div className="mb-row">
            <StatusChip tone={optionsJsonValid ? 'success' : 'danger'}>
              {optionsJsonValid ? 'JSON 有效' : 'JSON 语法错误'}
            </StatusChip>
            {detail?.default_options && Object.keys(detail.default_options).length > 0 && (
              <Button
                size="small"
                type="text"
                onClick={() => {
                  setOptionsText(JSON.stringify(detail.default_options, null, 2));
                  message.info('已填入插件默认选项（保存后生效）');
                }}
              >
                恢复默认
              </Button>
            )}
            <Button
              size="small"
              icon={<FormatPainterOutlined />}
              onClick={handleFormatOptions}
            >
              格式化
            </Button>
            <Button
              size="small"
              type="primary"
              icon={<SaveOutlined />}
              disabled={!optionsJsonValid}
              loading={savingOpts}
              onClick={() => void handleSaveOpts()}
            >
              保存并重载
            </Button>
          </div>
        }
      >
        <Input.TextArea
          rows={6}
          value={optionsText}
          onChange={(e) => setOptionsText(e.target.value)}
          className={styles.monoTextarea}
        />
      </Section>

      {detail?.readme && (
        <Section title="插件说明文档 (README)">
          <div className={`mb-surface ${styles.readmeSurface}`}>
            <pre className={styles.readmeBox}>{detail.readme}</pre>
          </div>
        </Section>
      )}

      <StickySaveBar
        open={optionsDirty}
        saving={savingOpts}
        summary="插件选项有未保存的更改"
        saveText="保存并重载"
        onSave={() => void handleSaveOpts()}
        onDiscard={() => setOptionsText(initialOptionsText)}
      />
    </div>
  );
}
