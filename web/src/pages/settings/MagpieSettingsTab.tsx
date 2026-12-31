import { useCallback, useEffect, useState } from 'react';
import { Button, Form, Input, InputNumber, Select, Switch, message } from 'antd';
import {
  ApiOutlined,
  CheckCircleOutlined,
  CloudServerOutlined,
  SaveOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../../api';
import { notifyPluginsChanged, toggleMagpieGateway } from '../../utils/magpiePlugins';
import { Banner, CopyText, ListSkeleton, Section, StatusChip, StickySaveBar } from '../../components/ui';
import styles from './settings.module.css';
import wbStyles from '../plugins/pluginWorkbench.module.css';

interface MagpieConfigResponse {
  enabled: boolean;
  base_url: string;
  has_api_key: boolean;
  default_model: string;
  allowed_models: string[];
  max_turns_per_session: number;
  max_tokens_per_session: number;
  timeout_secs: number;
}

interface MagpieModelItem {
  id: string;
  display_name?: string;
  magpie_label?: string;
  owned_by?: string;
  context_length?: number;
}

export function MagpieSettingsTab() {
  const [form] = Form.useForm();
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [toggling, setToggling] = useState(false);
  const [testing, setTesting] = useState(false);
  const [hasApiKey, setHasApiKey] = useState(false);
  const [clearApiKey, setClearApiKey] = useState(false);
  const [dirty, setDirty] = useState(false);
  const [models, setModels] = useState<MagpieModelItem[]>([]);
  const [testResult, setTestResult] = useState<{ ok: boolean; text: string; latencyMs?: number } | null>(null);
  const watchedDefaultModel = Form.useWatch('default_model', form) as string | undefined;
  const watchedBaseUrl = Form.useWatch('base_url', form) as string | undefined;

  const loadConfig = useCallback(async () => {
    setLoading(true);
    try {
      const cfg = await apiFetch<MagpieConfigResponse>('/api/admin/magpie/config');
      setHasApiKey(cfg.has_api_key);
      setClearApiKey(false);
      setDirty(false);
      form.setFieldsValue({
        enabled: cfg.enabled,
        base_url: cfg.base_url || 'http://127.0.0.1:3425',
        api_key: '',
        default_model: cfg.default_model || '',
        allowed_models: cfg.allowed_models || [],
        max_turns_per_session: cfg.max_turns_per_session ?? 40,
        max_tokens_per_session: cfg.max_tokens_per_session ?? 0,
        timeout_secs: cfg.timeout_secs ?? 300,
      });
    } catch (e: unknown) {
      message.error(`加载 Magpie 配置失败：${e instanceof Error ? e.message : '未知错误'}`);
    } finally {
      setLoading(false);
    }
  }, [form]);

  useEffect(() => {
    void loadConfig();
  }, [loadConfig]);

  const handleTest = async () => {
    const vals = form.getFieldsValue();
    setTesting(true);
    setTestResult(null);
    const t0 = performance.now();
    try {
      const res = await apiFetch<{ ok: boolean; count: number; models: MagpieModelItem[] }>(
        '/api/admin/magpie/test',
        {
          method: 'POST',
          body: JSON.stringify({
            base_url: vals.base_url,
            api_key: vals.api_key || undefined,
          }),
        }
      );
      const latencyMs = Math.max(1, Math.round(performance.now() - t0));
      setModels(res.models || []);
      setTestResult({
        ok: true,
        latencyMs,
        text: `连接成功（${latencyMs} ms）：已从 Magpie 拉取 ${res.count} 个可用模型/路由组`,
      });
      message.success(`Magpie 连通成功，共发现 ${res.count} 个模型`);
    } catch (e: unknown) {
      const latencyMs = Math.max(1, Math.round(performance.now() - t0));
      const msg = e instanceof Error ? e.message : '连接失败';
      setTestResult({ ok: false, latencyMs, text: `连接失败（${latencyMs} ms）：${msg}` });
      message.error(`测试失败：${msg}`);
    } finally {
      setTesting(false);
    }
  };

  const handleToggleEnabled = async (checked: boolean) => {
    setToggling(true);
    form.setFieldValue('enabled', checked);
    try {
      const res = await toggleMagpieGateway(checked);
      form.setFieldValue('enabled', res.enabled);
      message.success(res.enabled ? '已开启 Magpie 网关并持久化保存' : '已停用 Magpie 网关并持久化保存');
    } catch (e: unknown) {
      form.setFieldValue('enabled', !checked);
      message.error(`切换失败：${e instanceof Error ? e.message : '未知错误'}`);
    } finally {
      setToggling(false);
    }
  };

  const handleSave = async () => {
    const vals = await form.validateFields();
    setSaving(true);
    try {
      const res = await apiFetch<{ saved: boolean; has_api_key: boolean }>(
        '/api/admin/magpie/config',
        {
          method: 'PUT',
          body: JSON.stringify({
            enabled: !!vals.enabled,
            base_url: vals.base_url,
            api_key: clearApiKey ? undefined : vals.api_key || undefined,
            clear_api_key: clearApiKey,
            default_model: vals.default_model || '',
            allowed_models: vals.allowed_models || [],
            max_turns_per_session: Number(vals.max_turns_per_session || 40),
            max_tokens_per_session: Number(vals.max_tokens_per_session || 0),
            timeout_secs: Number(vals.timeout_secs || 300),
          }),
        }
      );
      setHasApiKey(res.has_api_key);
      setClearApiKey(false);
      setDirty(false);
      form.setFieldValue('api_key', '');
      notifyPluginsChanged();
      message.success('Magpie 网关配置已保存');
    } catch (e: unknown) {
      message.error(`保存失败：${e instanceof Error ? e.message : '未知错误'}`);
    } finally {
      setSaving(false);
    }
  };

  if (loading) {
    return <ListSkeleton rows={4} />;
  }

  const modelOptions = models.map((m) => ({
    value: m.id,
    label: m.magpie_label ? `${m.id} (${m.magpie_label})` : m.id,
  }));

  return (
    <div className={styles.pluginTabWrap}>
      <Banner tone="info">
        全局统一开关（与插件中心「Magpie 网关」双向同步）：开启后，内置「AI 聊天」、MCP 工具{' '}
        <code className="mb-mono">model_list</code> / <code className="mb-mono">model_ask</code>、运维工具箱脚本生成、项目愿景与通知渠道 AI 摘要将统一使用此 Magpie 网关；关闭后以上全部入口同步停用。
      </Banner>

      {testResult && (
        <Banner tone={testResult.ok ? 'info' : 'danger'}>{testResult.text}</Banner>
      )}

      <Section
        title="Magpie 多模型调度网关"
        actions={watchedBaseUrl ? <CopyText text={watchedBaseUrl} mono /> : undefined}
      >
        <div className={styles.sectionCard}>
          <Form form={form} layout="vertical" onValuesChange={(changed) => {
            if (!('enabled' in changed) || Object.keys(changed).length > 1) {
              setDirty(true);
            }
          }}>
            <Form.Item
              name="enabled"
              label="启用 Magpie 多模型调度（切换即自动持久化保存）"
              valuePropName="checked"
            >
              <Switch
                loading={toggling}
                onChange={(checked) => void handleToggleEnabled(checked)}
              />
            </Form.Item>

            <Form.Item
              name="base_url"
              label="Magpie 网关地址"
              rules={[{ required: true, message: '请输入 Magpie 网关地址' }]}
              extra={<span className="mb-text-xs mb-muted">默认本机端口为 http://127.0.0.1:3425</span>}
            >
              <Input
                prefix={<CloudServerOutlined />}
                placeholder="http://127.0.0.1:3425"
                addonAfter={
                  <Button
                    type="link"
                    size="small"
                    icon={<ApiOutlined />}
                    loading={testing}
                    onClick={() => void handleTest()}
                  >
                    测试并拉取模型
                  </Button>
                }
              />
            </Form.Item>

            <Form.Item
              name="api_key"
              label={
                <div className="mb-row-wrap">
                  <span>网关 API Key（可选）</span>
                  {hasApiKey && !clearApiKey && (
                    <>
                      <StatusChip tone="success" icon={<CheckCircleOutlined />}>
                        已配置
                      </StatusChip>
                      <Button
                        type="link"
                        size="small"
                        danger
                        onClick={() => {
                          setClearApiKey(true);
                          setDirty(true);
                          form.setFieldValue('api_key', '');
                        }}
                      >
                        清除已保存 Key
                      </Button>
                    </>
                  )}
                  {clearApiKey && <StatusChip tone="warning">保存后将清除 Key</StatusChip>}
                </div>
              }
              extra={
                <span className="mb-text-xs mb-muted">
                  本机默认网关通常无需 Key；留空保持原配置不变。
                </span>
              }
            >
              <Input.Password placeholder={hasApiKey ? '已保存（留空则保持不变）' : '可选'} />
            </Form.Item>

            <Form.Item
              name="default_model"
              label="默认调度模型 / 路由组"
              extra={
                <span className="mb-text-xs mb-muted">
                  当主 AI 调用 model_ask 未指定 model 时使用
                </span>
              }
            >
              {modelOptions.length > 0 ? (
                <Select
                  allowClear
                  showSearch
                  placeholder="从 Magpie 实时列表中选择默认模型"
                  options={modelOptions}
                />
              ) : (
                <Input placeholder="例如 auto/glm-5.4（点击「测试并拉取模型」可下拉选择）" />
              )}
            </Form.Item>

            <Form.Item
              name="allowed_models"
              label="允许调度的模型白名单（留空表示不限制）"
              extra={
                <span className="mb-text-xs mb-muted">
                  支持精确模型 ID 或前缀通配（如 auto/*）
                </span>
              }
            >
              <Select
                mode="tags"
                tokenSeparators={[',']}
                placeholder="留空允许全部 Magpie 模型"
                options={modelOptions}
              />
            </Form.Item>

            <div className={styles.fieldGrid3}>
              <Form.Item name="max_turns_per_session" label="单会话最大调度次数">
                <InputNumber min={1} max={500} className={wbStyles.fullWidth} />
              </Form.Item>
              <Form.Item name="max_tokens_per_session" label="单会话 Token 上限 (0=不限)">
                <InputNumber min={0} step={100000} className={wbStyles.fullWidth} />
              </Form.Item>
              <Form.Item name="timeout_secs" label="单次调用超时（秒）">
                <InputNumber min={10} max={1200} className={wbStyles.fullWidth} />
              </Form.Item>
            </div>

            {models.length > 0 && (
              <div className="mb-stack-8">
                <span className="mb-text-xs mb-muted">
                  已发现可用模型（点击直接设为默认调度模型）：
                </span>
                <div className={wbStyles.modelChipGrid}>
                  {models.slice(0, 24).map((m) => {
                    const active = watchedDefaultModel === m.id;
                    return (
                      <button
                        key={m.id}
                        type="button"
                        className={`${wbStyles.modelChipBtn} ${active ? wbStyles.modelChipActive : ''}`}
                        onClick={() => {
                          form.setFieldValue('default_model', m.id);
                          setDirty(true);
                        }}
                      >
                        {m.id}
                      </button>
                    );
                  })}
                </div>
              </div>
            )}

            <div className="mb-row">
              <Button
                type="primary"
                icon={<SaveOutlined />}
                loading={saving}
                onClick={() => void handleSave()}
              >
                保存 Magpie 配置
              </Button>
              <Button icon={<ApiOutlined />} loading={testing} onClick={() => void handleTest()}>
                测试连接
              </Button>
            </div>
          </Form>
        </div>
      </Section>

      <StickySaveBar
        open={dirty}
        saving={saving}
        summary="Magpie 网关配置有未保存的更改"
        onSave={() => void handleSave()}
        onDiscard={() => void loadConfig()}
      />
    </div>
  );
}
