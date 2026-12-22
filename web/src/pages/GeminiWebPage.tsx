import { useCallback, useEffect, useState } from 'react';
import {
  Alert,
  Button,
  Card,
  Input,
  InputNumber,
  Popconfirm,
  Select,
  Space,
  Switch,
  Table,
  Tag,
  Typography,
  message,
} from 'antd';
import {
  ApiOutlined,
  CheckCircleOutlined,
  CloudDownloadOutlined,
  PlayCircleOutlined,
  ReloadOutlined,
  SafetyCertificateOutlined,
  SaveOutlined,
  SendOutlined,
  StopOutlined,
  SyncOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../api';

interface GeminiWebStatus {
  installed: boolean;
  running: boolean;
  managed_by_sidecar: boolean;
  mode: string;
  base_url: string;
  admin_ui_url: string;
  bridge_base_path: string;
  bin_path: string | null;
  configured_bin_path: string;
  auth_dir: string;
  port: number;
  external_url: string;
  default_model: string;
  default_thinking_level: string;
  context_limit: number | null;
  continue_session: boolean;
  auto_start: boolean;
  cdp_address: string;
  timeout_secs: number;
  pid: number | null;
  reachable: boolean;
  total_models: number;
  available_models: number;
  unavailable_models: number;
  last_error: string | null;
}

interface GeminiWebModel {
  id: string;
  display_name: string;
  thinking_levels: string[];
  input_modalities: string[];
  context_window: number | null;
  max_tokens: number | null;
  available_account_count: number | null;
}

interface GeminiWebCatalog {
  models: GeminiWebModel[];
  unavailable: string[];
  excluded_by_limit: string[];
}

const THINKING_OPTIONS = [
  { value: '', label: '默认（跟随模型）' },
  { value: 'off', label: 'off' },
  { value: 'minimal', label: 'minimal' },
  { value: 'low', label: 'low' },
  { value: 'medium', label: 'medium' },
  { value: 'high', label: 'high' },
  { value: 'max', label: 'max' },
];

export function GeminiWebPage() {
  const [status, setStatus] = useState<GeminiWebStatus | null>(null);
  const [catalog, setCatalog] = useState<GeminiWebCatalog | null>(null);
  const [loading, setLoading] = useState(false);
  const [installing, setInstalling] = useState(false);
  const [saving, setSaving] = useState(false);
  const [actionBusy, setActionBusy] = useState(false);
  const [chatBusy, setChatBusy] = useState(false);

  const [portInput, setPortInput] = useState<number>(18007);
  const [externalUrlInput, setExternalUrlInput] = useState('');
  const [binPathInput, setBinPathInput] = useState('');
  const [defaultModelInput, setDefaultModelInput] = useState('');
  const [defaultThinkingInput, setDefaultThinkingInput] = useState('');
  const [contextLimitInput, setContextLimitInput] = useState<number | null>(null);
  const [continueSessionInput, setContinueSessionInput] = useState(true);
  const [autoStartInput, setAutoStartInput] = useState(false);
  const [cdpAddressInput, setCdpAddressInput] = useState('127.0.0.1:9222');
  const [timeoutInput, setTimeoutInput] = useState<number>(180);

  const [testModel, setTestModel] = useState('');
  const [testThinking, setTestThinking] = useState('');
  const [testPrompt, setTestPrompt] = useState('');
  const [testReply, setTestReply] = useState<string>('');

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const data = await apiFetch<GeminiWebStatus>('/api/admin/gemini-web/status');
      setStatus(data);
      setPortInput(data.port || 18007);
      setExternalUrlInput(data.external_url || '');
      setBinPathInput(data.configured_bin_path || '');
      setDefaultModelInput(data.default_model || '');
      setDefaultThinkingInput(data.default_thinking_level || '');
      setContextLimitInput(data.context_limit ?? null);
      setContinueSessionInput(data.continue_session);
      setAutoStartInput(data.auto_start);
      setCdpAddressInput(data.cdp_address || '127.0.0.1:9222');
      setTimeoutInput(data.timeout_secs || 180);

      if (data.reachable) {
        try {
          const cat = await apiFetch<GeminiWebCatalog>('/api/admin/gemini-web/models');
          setCatalog(cat);
        } catch {
          setCatalog(null);
        }
      } else {
        setCatalog(null);
      }
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '加载 Gemini Web 桥接状态失败');
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  const handleInstall = async () => {
    setInstalling(true);
    try {
      const res = await apiFetch<{ ok: boolean; tag_name: string; asset_name: string }>(
        '/api/admin/gemini-web/install',
        { method: 'POST' }
      );
      message.success(`安装成功：${res.tag_name}（${res.asset_name}）`);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '一键安装 Gemini-Web2API 失败');
    } finally {
      setInstalling(false);
    }
  };

  const handleStart = async () => {
    setActionBusy(true);
    try {
      const res = await apiFetch<{ ok: boolean; pid: number }>('/api/admin/gemini-web/start', {
        method: 'POST',
      });
      message.success(`Gemini-Web2API 边车已启动（PID ${res.pid}）`);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '启动边车失败');
    } finally {
      setActionBusy(false);
    }
  };

  const handleStop = async () => {
    setActionBusy(true);
    try {
      await apiFetch('/api/admin/gemini-web/stop', { method: 'POST' });
      message.success('已停止 Gemini-Web2API 边车');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '停止边车失败');
    } finally {
      setActionBusy(false);
    }
  };

  const handleKeepalive = async (force: boolean) => {
    setActionBusy(true);
    try {
      const res = await apiFetch<{
        ok: boolean;
        action: string;
        usable_models_before: number;
        usable_models_after: number;
        stderr: string;
      }>('/api/admin/gemini-web/keepalive', {
        method: 'POST',
        body: JSON.stringify({ force }),
      });
      if (res.action === 'healthy') {
        message.info(`当前已有 ${res.usable_models_after} 个可用模型，无需刷新`);
      } else if (res.ok) {
        message.success(`CDP 会话刷新完成（可用模型：${res.usable_models_before} -> ${res.usable_models_after}）`);
      } else {
        message.warning(`CDP 刷新返回异常：${res.stderr || '请确认本机 Chrome 已开启远程调试端口'}`);
      }
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : 'CDP 保活刷新失败');
    } finally {
      setActionBusy(false);
    }
  };

  const handleDoctor = async () => {
    setActionBusy(true);
    try {
      const res = await apiFetch<{
        ok: boolean;
        drift_detected?: boolean;
        live_models?: number;
        unavailable_models?: number;
        error?: string;
      }>('/api/admin/gemini-web/doctor');
      if (res.ok) {
        message.success(
          `目录核验通过：在线 ${res.live_models ?? 0} 个可用模型，${res.unavailable_models ?? 0} 个无账号模型${
            res.drift_detected ? '（检测到目录变更，已刷新缓存）' : ''
          }`
        );
      } else {
        message.error(`目录核验失败：${res.error || '未知错误'}`);
      }
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : 'Doctor 核验失败');
    } finally {
      setActionBusy(false);
    }
  };

  const handleSaveConfig = async () => {
    setSaving(true);
    try {
      await apiFetch('/api/admin/gemini-web/config', {
        method: 'PUT',
        body: JSON.stringify({
          port: portInput,
          external_url: externalUrlInput.trim(),
          bin_path: binPathInput.trim(),
          default_model: defaultModelInput.trim(),
          default_thinking_level: defaultThinkingInput.trim(),
          context_limit: contextLimitInput ?? undefined,
          clear_context_limit: contextLimitInput == null,
          continue_session: continueSessionInput,
          auto_start: autoStartInput,
          cdp_address: cdpAddressInput.trim(),
          timeout_secs: timeoutInput,
        }),
      });
      message.success('Gemini Web 插件配置已保存');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存配置失败');
    } finally {
      setSaving(false);
    }
  };

  const handleQuickChat = async () => {
    if (!testPrompt.trim()) {
      message.warning('请输入测试提示词');
      return;
    }
    setChatBusy(true);
    setTestReply('');
    try {
      const res = await apiFetch<{
        model: string;
        finish_reason: string;
        content: string;
        reasoning_content?: string | null;
      }>('/api/admin/gemini-web/chat', {
        method: 'POST',
        body: JSON.stringify({
          prompt: testPrompt.trim(),
          model: testModel.trim() || undefined,
          reasoning_effort: testThinking.trim() || undefined,
        }),
      });
      const out = res.reasoning_content
        ? `[Thinking]\n${res.reasoning_content}\n\n[Reply · ${res.model} · ${res.finish_reason}]\n${res.content}`
        : `[${res.model} · ${res.finish_reason}]\n${res.content}`;
      setTestReply(out);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '直控测试调用失败');
    } finally {
      setChatBusy(false);
    }
  };

  return (
    <Space direction="vertical" style={{ width: '100%' }} size={16}>
      <Alert
        type="warning"
        showIcon
        message="非官方网页协议风险提示"
        description="本插件通过本机环回托管 Gemini-Web2API 复用 Google 网页版会话。Cookie 仅保存在本机 Gemini-Web2API 认证目录，不写入 mcp-server-box 配置文件；请仅在受信任的单用户设备上使用。"
      />

      <Card
        size="small"
        title={
          <Space size={8}>
            <ApiOutlined />
            <span>Gemini-Web2API 边车状态与一键安装</span>
          </Space>
        }
        extra={
          <Space size={8}>
            <Button size="small" icon={<SafetyCertificateOutlined />} loading={actionBusy} onClick={handleDoctor}>
              目录核验 (Doctor)
            </Button>
            <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={load}>
              刷新
            </Button>
          </Space>
        }
      >
        <Space direction="vertical" style={{ width: '100%' }} size={12}>
          <Space wrap size={8}>
            <Tag color={status?.installed ? 'success' : 'default'}>
              {status?.installed ? '已安装二进制' : '未安装二进制'}
            </Tag>
            <Tag color={status?.reachable ? 'success' : status?.running ? 'processing' : 'default'}>
              {status?.reachable
                ? `在线（${status.available_models} 个可用模型）`
                : status?.running
                  ? '启动中'
                  : '未运行'}
            </Tag>
            <Tag color="blue">模式：{status?.mode === 'external' ? '外部环回实例' : '内置边车'}</Tag>
            {status?.pid ? <Tag>PID: {status.pid}</Tag> : null}
            <Tag>桥接路径：{status?.bridge_base_path || '/v1/gemini-web'}</Tag>
          </Space>

          {status?.last_error && !status.reachable && (
            <Typography.Text type="secondary" style={{ fontSize: 12 }}>
              状态说明：{status.last_error}
            </Typography.Text>
          )}

          <Space wrap size={8}>
            <Button
              type="primary"
              icon={<CloudDownloadOutlined />}
              loading={installing}
              onClick={handleInstall}
            >
              {status?.installed ? '更新 Gemini-Web2API' : '一键下载并安装 Gemini-Web2API'}
            </Button>
            {status?.mode !== 'external' && (
              <>
                <Button
                  icon={<PlayCircleOutlined />}
                  loading={actionBusy}
                  disabled={!status?.installed || status?.managed_by_sidecar}
                  onClick={handleStart}
                >
                  启动边车
                </Button>
                <Popconfirm
                  title="确认停止 Gemini-Web2API 边车进程？"
                  onConfirm={handleStop}
                  okText="确认停止"
                  cancelText="取消"
                >
                  <Button
                    danger
                    icon={<StopOutlined />}
                    loading={actionBusy}
                    disabled={!status?.managed_by_sidecar}
                  >
                    停止边车
                  </Button>
                </Popconfirm>
              </>
            )}
            <Button
              icon={<SyncOutlined />}
              loading={actionBusy}
              disabled={!status?.installed}
              onClick={() => handleKeepalive(false)}
            >
              CDP 保活检查
            </Button>
            {status?.admin_ui_url && (
              <Button
                href={status.admin_ui_url}
                target="_blank"
                rel="noopener noreferrer"
              >
                打开账号管理页（导入 Cookie / Chrome）
              </Button>
            )}
          </Space>
        </Space>
      </Card>

      <Card
        size="small"
        title="桥接与边车配置"
        extra={
          <Button type="primary" size="small" icon={<SaveOutlined />} loading={saving} onClick={handleSaveConfig}>
            保存配置
          </Button>
        }
      >
        <Space direction="vertical" style={{ width: '100%' }} size={10}>
          <Space wrap size={16}>
            <div>
              <Typography.Text type="secondary" style={{ display: 'block', fontSize: 12 }}>
                边车监听端口（127.0.0.1）
              </Typography.Text>
              <InputNumber
                min={1024}
                max={65535}
                value={portInput}
                onChange={(v) => setPortInput(Number(v) || 18007)}
              />
            </div>
            <div style={{ minWidth: 260 }}>
              <Typography.Text type="secondary" style={{ display: 'block', fontSize: 12 }}>
                外部环回地址（留空使用内置边车，例如 http://127.0.0.1:8007/v1）
              </Typography.Text>
              <Input
                value={externalUrlInput}
                onChange={(e) => setExternalUrlInput(e.target.value)}
                placeholder="留空则托管内置边车"
              />
            </div>
            <div style={{ minWidth: 200 }}>
              <Typography.Text type="secondary" style={{ display: 'block', fontSize: 12 }}>
                默认模型 ID
              </Typography.Text>
              <Input
                value={defaultModelInput}
                onChange={(e) => setDefaultModelInput(e.target.value)}
                placeholder="gemini-auto"
              />
            </div>
            <div style={{ minWidth: 160 }}>
              <Typography.Text type="secondary" style={{ display: 'block', fontSize: 12 }}>
                默认思考强度
              </Typography.Text>
              <Select
                style={{ width: 160 }}
                value={defaultThinkingInput}
                options={THINKING_OPTIONS}
                onChange={setDefaultThinkingInput}
              />
            </div>
          </Space>

          <Space wrap size={16}>
            <div>
              <Typography.Text type="secondary" style={{ display: 'block', fontSize: 12 }}>
                上下文窗口上限（Tokens，留空不限流）
              </Typography.Text>
              <InputNumber
                style={{ width: 180 }}
                min={8192}
                max={2000000}
                value={contextLimitInput}
                onChange={(v) => setContextLimitInput(v == null ? null : Number(v))}
                placeholder="例如 131072"
              />
            </div>
            <div>
              <Typography.Text type="secondary" style={{ display: 'block', fontSize: 12 }}>
                CDP 保活地址
              </Typography.Text>
              <Input
                style={{ width: 180 }}
                value={cdpAddressInput}
                onChange={(e) => setCdpAddressInput(e.target.value)}
                placeholder="127.0.0.1:9222"
              />
            </div>
            <div>
              <Typography.Text type="secondary" style={{ display: 'block', fontSize: 12 }}>
                请求超时（秒）
              </Typography.Text>
              <InputNumber
                min={15}
                max={600}
                value={timeoutInput}
                onChange={(v) => setTimeoutInput(Number(v) || 180)}
              />
            </div>
            <div style={{ minWidth: 240 }}>
              <Typography.Text type="secondary" style={{ display: 'block', fontSize: 12 }}>
                自定义二进制路径（留空自动探测）
              </Typography.Text>
              <Input
                value={binPathInput}
                onChange={(e) => setBinPathInput(e.target.value)}
                placeholder="自动探测 <config_dir>/bin/gemini-web2api"
              />
            </div>
          </Space>

          <Space wrap size={24} style={{ paddingTop: 4 }}>
            <Space size={8}>
              <Switch checked={continueSessionInput} onChange={setContinueSessionInput} />
              <Typography.Text>启用增量会话续传（GEMINI_CONTINUE_SESSION）</Typography.Text>
            </Space>
            <Space size={8}>
              <Switch checked={autoStartInput} onChange={setAutoStartInput} />
              <Typography.Text>随 mcp-server-box 自动启动边车</Typography.Text>
            </Space>
          </Space>
        </Space>
      </Card>

      {catalog && catalog.models.length > 0 && (
        <Card
          size="small"
          title={
            <Space size={8}>
              <CheckCircleOutlined style={{ color: '#52c41a' }} />
              <span>实时可用模型目录（{catalog.models.length}）</span>
            </Space>
          }
        >
          <Table
            size="small"
            rowKey="id"
            pagination={false}
            dataSource={catalog.models}
            columns={[
              { title: '模型 ID', dataIndex: 'id', key: 'id' },
              { title: '显示名称', dataIndex: 'display_name', key: 'display_name' },
              {
                title: '思考强度',
                dataIndex: 'thinking_levels',
                key: 'thinking_levels',
                render: (levels: string[]) =>
                  levels?.length ? levels.map((l) => <Tag key={l}>{l}</Tag>) : '-',
              },
              {
                title: '上下文窗口',
                dataIndex: 'context_window',
                key: 'context_window',
                render: (v: number | null) => (v ? v.toLocaleString() : '客户端默认'),
              },
              {
                title: '可用账号',
                dataIndex: 'available_account_count',
                key: 'available_account_count',
                render: (v: number | null) => (v != null ? v : '-'),
              },
            ]}
          />
        </Card>
      )}

      <Card size="small" title="直控模型快速测试（走内置协议校验网关）">
        <Space direction="vertical" style={{ width: '100%' }} size={10}>
          <Space wrap size={12}>
            <Input
              style={{ width: 220 }}
              value={testModel}
              onChange={(e) => setTestModel(e.target.value)}
              placeholder="模型 ID（留空使用默认）"
            />
            <Select
              style={{ width: 160 }}
              value={testThinking}
              options={THINKING_OPTIONS}
              onChange={setTestThinking}
            />
            <Button
              type="primary"
              icon={<SendOutlined />}
              loading={chatBusy}
              disabled={!status?.reachable}
              onClick={handleQuickChat}
            >
              发送测试
            </Button>
          </Space>
          <Input.TextArea
            rows={2}
            value={testPrompt}
            onChange={(e) => setTestPrompt(e.target.value)}
            placeholder="输入一段测试提示词，验证 Gemini Web 逆向通道与元数据校验..."
          />
          {testReply && (
            <pre
              style={{
                margin: 0,
                padding: 12,
                borderRadius: 6,
                background: 'rgba(0,0,0,0.04)',
                whiteSpace: 'pre-wrap',
                wordBreak: 'break-word',
                maxHeight: 260,
                overflow: 'auto',
                fontSize: 12,
              }}
            >
              {testReply}
            </pre>
          )}
        </Space>
      </Card>
    </Space>
  );
}
