import React, { useEffect, useState } from 'react';
import {
  Alert,
  Button,
  Form,
  Input,
  InputNumber,
  Select,
  Skeleton,
  Space,
  Switch,
  Tag,
  Typography,
  message,
} from 'antd';
import {
  ApiOutlined,
  CheckCircleOutlined,
  CloudServerOutlined,
  SaveOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../../api';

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

export const MagpieSettingsTab: React.FC = () => {
  const [form] = Form.useForm();
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [testing, setTesting] = useState(false);
  const [hasApiKey, setHasApiKey] = useState(false);
  const [clearApiKey, setClearApiKey] = useState(false);
  const [models, setModels] = useState<MagpieModelItem[]>([]);
  const [testResult, setTestResult] = useState<{ ok: boolean; text: string } | null>(null);

  const loadConfig = async () => {
    setLoading(true);
    try {
      const cfg = await apiFetch<MagpieConfigResponse>('/api/admin/magpie/config');
      setHasApiKey(cfg.has_api_key);
      setClearApiKey(false);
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
    } catch (e: any) {
      message.error(`加载 Magpie 配置失败：${e.message}`);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    loadConfig();
  }, []);

  const handleTest = async () => {
    const vals = form.getFieldsValue();
    setTesting(true);
    setTestResult(null);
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
      setModels(res.models || []);
      setTestResult({
        ok: true,
        text: `连接成功：已从 Magpie 拉取 ${res.count} 个可用模型/路由组`,
      });
      message.success(`Magpie 连通成功，共发现 ${res.count} 个模型`);
    } catch (e: any) {
      setTestResult({
        ok: false,
        text: `连接失败：${e.message}`,
      });
      message.error(`测试失败：${e.message}`);
    } finally {
      setTesting(false);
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
      form.setFieldValue('api_key', '');
      message.success('Magpie 网关配置已保存');
    } catch (e: any) {
      message.error(`保存失败：${e.message}`);
    } finally {
      setSaving(false);
    }
  };

  if (loading) {
    return <Skeleton active paragraph={{ rows: 6 }} />;
  }

  const modelOptions = models.map((m) => ({
    value: m.id,
    label: m.magpie_label ? `${m.id} (${m.magpie_label})` : m.id,
  }));

  return (
    <Space direction="vertical" size={16} style={{ width: '100%', maxWidth: 680 }}>
      <Alert
        type="info"
        showIcon
        message="Gemini 指挥多模型（经本机 Magpie 网关）"
        description="开启后，远端 AI（如 Gemini）可通过 model_list / model_ask 工具调度本机 Magpie 中的其他模型与路由组。所有调用均自动透传 X-Magpie-Session: mcpbox:<workspace>:<session> 并精确记录供应商返回的 Token 与缓存命中率。"
      />

      {testResult && (
        <Alert
          type={testResult.ok ? 'success' : 'error'}
          showIcon
          message={testResult.text}
        />
      )}

      <Form form={form} layout="vertical">
        <Form.Item
          name="enabled"
          label="启用 Magpie 多模型调度"
          valuePropName="checked"
        >
          <Switch checkedChildren="已启用" unCheckedChildren="未启用" />
        </Form.Item>

        <Form.Item
          name="base_url"
          label="Magpie 网关地址"
          rules={[{ required: true, message: '请输入 Magpie 网关地址' }]}
          extra="默认本机端口为 http://127.0.0.1:3425"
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
                onClick={handleTest}
                style={{ padding: 0, height: 'auto' }}
              >
                测试并拉取模型
              </Button>
            }
          />
        </Form.Item>

        <Form.Item
          name="api_key"
          label={
            <Space size={6}>
              <span>网关 API Key（可选）</span>
              {hasApiKey && !clearApiKey && (
                <>
                  <Tag color="green" icon={<CheckCircleOutlined />}>
                    已配置
                  </Tag>
                  <Button
                    type="link"
                    size="small"
                    danger
                    style={{ padding: 0, height: 'auto' }}
                    onClick={() => {
                      setClearApiKey(true);
                      form.setFieldValue('api_key', '');
                    }}
                  >
                    清除已保存 Key
                  </Button>
                </>
              )}
              {clearApiKey && <Tag color="orange">保存后将清除 Key</Tag>}
            </Space>
          }
          extra="本机默认网关通常无需 Key；如需鉴权请填写，留空保持原配置不变。"
        >
          <Input.Password placeholder={hasApiKey ? '已保存（留空则保持不变）' : '可选'} />
        </Form.Item>

        <Form.Item
          name="default_model"
          label="默认调度模型 / 路由组"
          extra="当主 AI 调用 model_ask 未指定 model 时使用，例如 auto/glm-5.4 或 zhipu/glm-5.4"
        >
          {modelOptions.length > 0 ? (
            <Select
              allowClear
              showSearch
              placeholder="从 Magpie 实时列表中选择默认模型"
              options={modelOptions}
            />
          ) : (
            <Input placeholder="例如 auto/glm-5.4（点击上方「测试并拉取模型」可下拉选择）" />
          )}
        </Form.Item>

        <Form.Item
          name="allowed_models"
          label="允许调度的模型白名单（留空表示不限制）"
          extra="支持精确模型 ID 或前缀通配（如 auto/*、zhipu/*）"
        >
          <Select
            mode="tags"
            tokenSeparators={[',']}
            placeholder="留空允许全部 Magpie 模型；可输入如 auto/* 或选择具体模型"
            options={modelOptions}
          />
        </Form.Item>

        <Space size={16} wrap style={{ width: '100%' }}>
          <Form.Item
            name="max_turns_per_session"
            label="单会话最大调度次数"
            tooltip="防止多模型协作死循环，达到上限自动熔断"
          >
            <InputNumber min={1} max={500} style={{ width: 160 }} />
          </Form.Item>

          <Form.Item
            name="max_tokens_per_session"
            label="单会话 Token 熔断上限"
            tooltip="0 表示不限制；按总 Token（含缓存）累计"
          >
            <InputNumber min={0} step={100000} style={{ width: 180 }} />
          </Form.Item>

          <Form.Item
            name="timeout_secs"
            label="单次调用超时（秒）"
            tooltip="深度推理模型建议 180~300 秒"
          >
            <InputNumber min={10} max={1200} style={{ width: 150 }} />
          </Form.Item>
        </Space>

        <Space>
          <Button type="primary" icon={<SaveOutlined />} loading={saving} onClick={handleSave}>
            保存 Magpie 配置
          </Button>
          <Button icon={<ApiOutlined />} loading={testing} onClick={handleTest}>
            测试连接
          </Button>
        </Space>
      </Form>

      <Typography.Text type="secondary" style={{ fontSize: 12 }}>
        提示：权限方案中的 model_list / session_list 默认对只读方案开放，model_ask 默认对中级/高级方案开放，可在「权限方案」页按需微调。
      </Typography.Text>
    </Space>
  );
};
