import { useCallback, useEffect, useState } from 'react';
import { Alert, Button, Input, Modal, Popconfirm, Space, Tag, Tooltip, message } from 'antd';
import { ReloadOutlined, SaveOutlined, UndoOutlined } from '@ant-design/icons';
import { apiFetch } from '../../api';

export interface WebAiSiteProfile {
  id: string;
  name: string;
  enabled: boolean;
  host_patterns: string[];
  ignore_path_regex: string;
  conversation_id_regex: string;
  selectors: Record<string, string[]>;
  behavior: {
    input_mode: string;
    submit_fallback_enter: boolean;
    stable_ms: number;
    poll_interval_ms: number;
    click_verify_hit: boolean;
    response_format: string;
  };
  notes?: string;
}

interface GeminiWebProfilesModalProps {
  open: boolean;
  onClose: () => void;
}

export function GeminiWebProfilesModal({ open, onClose }: GeminiWebProfilesModalProps) {
  const [loading, setLoading] = useState(false);
  const [saving, setSaving] = useState(false);
  const [profiles, setProfiles] = useState<WebAiSiteProfile[]>([]);
  const [jsonText, setJsonText] = useState('');
  const [filePath, setFilePath] = useState('');
  const [parseError, setParseError] = useState<string | null>(null);

  const loadProfiles = useCallback(async () => {
    setLoading(true);
    setParseError(null);
    try {
      const res = await apiFetch<{
        ok: boolean;
        profiles: WebAiSiteProfile[];
        file_path?: string;
      }>('/api/admin/gemini-web/extension/profiles');
      const list = Array.isArray(res.profiles) ? res.profiles : [];
      setProfiles(list);
      setJsonText(JSON.stringify(list, null, 2));
      setFilePath(res.file_path || '');
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '加载站点动作配方失败');
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    if (open) {
      void loadProfiles();
    }
  }, [open, loadProfiles]);

  const handleSave = async () => {
    setParseError(null);
    let parsed: WebAiSiteProfile[];
    try {
      const raw = JSON.parse(jsonText);
      if (!Array.isArray(raw)) {
        throw new Error('顶层必须为 JSON 数组（每个元素对应一个 Web AI 站点配方）');
      }
      parsed = raw as WebAiSiteProfile[];
    } catch (e: unknown) {
      setParseError(e instanceof Error ? e.message : 'JSON 解析失败');
      return;
    }

    setSaving(true);
    try {
      const res = await apiFetch<{
        ok: boolean;
        profiles: WebAiSiteProfile[];
        pushed_connections: number;
      }>('/api/admin/gemini-web/extension/profiles', {
        method: 'PUT',
        body: JSON.stringify({ profiles: parsed }),
      });
      setProfiles(res.profiles || parsed);
      setJsonText(JSON.stringify(res.profiles || parsed, null, 2));
      message.success(
        `站点配方已保存并热推送至 ${res.pushed_connections ?? 0} 个已连接扩展（无需重装插件）`
      );
    } catch (e: unknown) {
      const errText = e instanceof Error ? e.message : '保存站点配方失败';
      setParseError(errText);
      message.error(errText);
    } finally {
      setSaving(false);
    }
  };

  const handleReset = async () => {
    setSaving(true);
    setParseError(null);
    try {
      const res = await apiFetch<{
        ok: boolean;
        profiles: WebAiSiteProfile[];
        pushed_connections: number;
      }>('/api/admin/gemini-web/extension/profiles/reset', {
        method: 'POST',
      });
      setProfiles(res.profiles || []);
      setJsonText(JSON.stringify(res.profiles || [], null, 2));
      message.success(
        `已恢复默认站点配方并热推送至 ${res.pushed_connections ?? 0} 个已连接扩展`
      );
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '恢复默认站点配方失败');
    } finally {
      setSaving(false);
    }
  };

  return (
    <Modal
      open={open}
      onCancel={onClose}
      width={820}
      title="Web AI 站点动作配方（配置化 DOM 操控规则）"
      footer={
        <div className="mb-row-between">
          <Space>
            <Tooltip title="从磁盘重新读取当前站点动作配方">
              <Button
                size="small"
                icon={<ReloadOutlined />}
                loading={loading}
                onClick={() => void loadProfiles()}
              >
                重新读取
              </Button>
            </Tooltip>
            <Popconfirm
              title="确认恢复所有站点配方为内置默认值？"
              description="当前自定义修改将被覆盖并立即热推送给已连接的 Chrome 扩展。"
              okText="恢复默认"
              cancelText="取消"
              onConfirm={() => void handleReset()}
            >
              <Tooltip title="将所有站点选择器与行为参数重置为内置默认值">
                <Button size="small" danger icon={<UndoOutlined />} loading={saving}>
                  恢复默认
                </Button>
              </Tooltip>
            </Popconfirm>
          </Space>
          <Space>
            <Button size="small" onClick={onClose}>
              关闭
            </Button>
            <Tooltip title="校验并保存 JSON 配方，同时通过 WebSocket 实时热推送到 Chrome 扩展">
              <Button
                size="small"
                type="primary"
                icon={<SaveOutlined />}
                loading={saving}
                onClick={() => void handleSave()}
              >
                保存并热推送
              </Button>
            </Tooltip>
          </Space>
        </div>
      }
    >
      <div className="mb-stack-12">
        <Alert
          type="info"
          showIcon
          message="热更新说明：当 Gemini 或其他 Web AI 网页改版导致发送、切模型或读取会话失效时，直接修改下方选择器与行为配置并保存即可立即生效，无需重新打包安装 Chrome 扩展。"
          description={
            filePath
              ? `配置文件路径：${filePath}（配套 AI 维护技能：web-ai-bridge-adapter）`
              : '配套 AI 维护技能：web-ai-bridge-adapter'
          }
        />

        <div className="mb-row-wrap">
          {profiles.map((p) => (
            <Tag key={p.id} color={p.enabled ? 'processing' : 'default'}>
              {p.name} ({p.id}) · {p.enabled ? '已启用' : '模板未启用'}
            </Tag>
          ))}
        </div>

        {parseError && <Alert type="error" showIcon message={parseError} />}

        <Input.TextArea
          value={jsonText}
          onChange={(e) => {
            setJsonText(e.target.value);
            if (parseError) setParseError(null);
          }}
          rows={18}
          spellCheck={false}
          style={{ fontFamily: 'ui-monospace, SFMono-Regular, Menlo, Consolas, monospace', fontSize: 12 }}
          placeholder="站点动作配方 JSON 数组..."
        />
      </div>
    </Modal>
  );
}
