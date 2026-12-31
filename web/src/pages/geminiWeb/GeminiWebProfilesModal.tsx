import { useCallback, useEffect, useState } from 'react';
import {
  Alert,
  Button,
  Collapse,
  Input,
  InputNumber,
  Modal,
  Popconfirm,
  Segmented,
  Select,
  Space,
  Switch,
  Tag,
  Tooltip,
  message,
} from 'antd';
import {
  DeleteOutlined,
  PlusOutlined,
  ReloadOutlined,
  SaveOutlined,
  UndoOutlined,
} from '@ant-design/icons';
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
    model_filter_regex?: string;
  };
  notes?: string;
}

const SELECTOR_LABELS: Array<{ key: string; label: string; tip: string }> = [
  { key: 'input', label: '输入框 (input)', tip: '按优先级每行一个 CSS 选择器，用于定位消息输入框' },
  { key: 'send_button', label: '发送按钮 (send_button)', tip: '用于定位可点击的发送按钮' },
  { key: 'stop_button', label: '停止/生成中指示 (stop_button)', tip: '匹配到即视为 AI 正在输出中' },
  { key: 'user_query', label: '用户消息节点 (user_query)', tip: '用于统计/读取用户提问气泡' },
  { key: 'model_response', label: 'AI 回复节点 (model_response)', tip: '用于采集 AI 回复内容' },
  { key: 'model_label', label: '当前模型名称 (model_label)', tip: '用于读取当前选中的模型显示文本' },
  { key: 'model_switcher', label: '模型切换按钮 (model_switcher)', tip: '点击展开模型选择下拉菜单' },
  { key: 'model_menu_items', label: '模型下拉项 (model_menu_items)', tip: '匹配模型下拉菜单中的每个候选项' },
  { key: 'new_chat_button', label: '新建对话按钮 (new_chat_button)', tip: '点击开启全新空白上下文' },
  { key: 'sidebar_toggle', label: '侧边栏切换按钮 (sidebar_toggle)', tip: '折叠状态下展开历史会话侧边栏' },
  { key: 'sidebar_links', label: '侧边栏会话链接 (sidebar_links)', tip: '抓取左侧历史会话的 <a> 链接' },
  { key: 'sidebar_title', label: '会话标题子节点 (sidebar_title)', tip: '在会话链接内部提取标题文本的选择器' },
  { key: 'forbidden_ancestors', label: '防误触祖先区域 (forbidden_ancestors)', tip: '命中这些祖先容器的元素禁止点击（如底部账号卡）' },
];

function createBlankProfile(index: number): WebAiSiteProfile {
  return {
    id: `custom_web_ai_${index}`,
    name: `自定义 Web AI #${index}`,
    enabled: false,
    host_patterns: ['example.com'],
    ignore_path_regex: '',
    conversation_id_regex: '/chat/([a-zA-Z0-9_-]+)',
    selectors: {
      input: ['textarea', '[contenteditable="true"]'],
      send_button: ['button[type="submit"]'],
      stop_button: ['button[aria-label*="Stop" i]'],
      user_query: [],
      model_response: [],
      model_label: [],
      model_switcher: [],
      model_menu_items: [],
      new_chat_button: [],
      sidebar_toggle: [],
      sidebar_links: [],
      sidebar_title: ['span', 'div'],
      forbidden_ancestors: ['footer', '[role="contentinfo"]'],
    },
    behavior: {
      input_mode: 'textarea',
      submit_fallback_enter: true,
      stable_ms: 1400,
      poll_interval_ms: 400,
      click_verify_hit: true,
      response_format: 'markdown_dom',
      model_filter_regex: '',
    },
    notes: '自定义站点配方；启用前请确认 Chrome 扩展 manifest 已包含该域名权限。',
  };
}

interface GeminiWebProfilesModalProps {
  open: boolean;
  onClose: () => void;
}

export function GeminiWebProfilesModal({ open, onClose }: GeminiWebProfilesModalProps) {
  const [loading, setLoading] = useState(false);
  const [saving, setSaving] = useState(false);
  const [viewMode, setViewMode] = useState<'visual' | 'json'>('visual');
  const [profiles, setProfiles] = useState<WebAiSiteProfile[]>([]);
  const [activeId, setActiveId] = useState<string>('gemini');
  const [jsonText, setJsonText] = useState('');
  const [filePath, setFilePath] = useState('');
  const [parseError, setParseError] = useState<string | null>(null);

  const syncProfilesState = useCallback((list: WebAiSiteProfile[]) => {
    setProfiles(list);
    setJsonText(JSON.stringify(list, null, 2));
    setActiveId((prev) => (list.some((p) => p.id === prev) ? prev : list[0]?.id || ''));
  }, []);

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
      syncProfilesState(list);
      setFilePath(res.file_path || '');
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '加载站点动作配方失败');
    } finally {
      setLoading(false);
    }
  }, [syncProfilesState]);

  useEffect(() => {
    if (open) {
      void loadProfiles();
    }
  }, [open, loadProfiles]);

  const activeProfile = profiles.find((p) => p.id === activeId) || profiles[0] || null;

  const updateActiveProfile = (updater: (p: WebAiSiteProfile) => WebAiSiteProfile) => {
    if (!activeProfile) return;
    const next = profiles.map((p) => (p.id === activeProfile.id ? updater(p) : p));
    setProfiles(next);
    setJsonText(JSON.stringify(next, null, 2));
    if (parseError) setParseError(null);
  };

  const handleSwitchMode = (nextMode: 'visual' | 'json') => {
    if (nextMode === 'visual' && viewMode === 'json') {
      try {
        const parsed = JSON.parse(jsonText);
        if (!Array.isArray(parsed)) {
          throw new Error('顶层必须为 JSON 数组');
        }
        syncProfilesState(parsed as WebAiSiteProfile[]);
        setParseError(null);
      } catch (e: unknown) {
        setParseError(e instanceof Error ? e.message : 'JSON 格式有误，无法切换到可视化模式');
        return;
      }
    } else if (nextMode === 'json') {
      setJsonText(JSON.stringify(profiles, null, 2));
    }
    setViewMode(nextMode);
  };

  const handleAddProfile = () => {
    const fresh = createBlankProfile(profiles.length + 1);
    const next = [...profiles, fresh];
    setProfiles(next);
    setJsonText(JSON.stringify(next, null, 2));
    setActiveId(fresh.id);
    setViewMode('visual');
  };

  const handleDeleteProfile = (id: string) => {
    const next = profiles.filter((p) => p.id !== id);
    if (next.length === 0) return;
    syncProfilesState(next);
  };

  const handleSave = async () => {
    setParseError(null);
    let payload: WebAiSiteProfile[] = profiles;
    if (viewMode === 'json') {
      try {
        const raw = JSON.parse(jsonText);
        if (!Array.isArray(raw)) {
          throw new Error('顶层必须为 JSON 数组（每个元素对应一个 Web AI 站点配方）');
        }
        payload = raw as WebAiSiteProfile[];
      } catch (e: unknown) {
        setParseError(e instanceof Error ? e.message : 'JSON 解析失败');
        return;
      }
    }

    setSaving(true);
    try {
      const res = await apiFetch<{
        ok: boolean;
        profiles: WebAiSiteProfile[];
        pushed_connections: number;
      }>('/api/admin/gemini-web/extension/profiles', {
        method: 'PUT',
        body: JSON.stringify({ profiles: payload }),
      });
      syncProfilesState(res.profiles || payload);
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
      syncProfilesState(res.profiles || []);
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
      width={860}
      title={
        <div className="mb-row-between" style={{ paddingRight: 24 }}>
          <span>Web AI 站点动作配方（配置化 DOM 操控规则）</span>
          <Segmented
            size="small"
            value={viewMode}
            options={[
              { label: '可视化配置', value: 'visual' },
              { label: '原始 JSON', value: 'json' },
            ]}
            onChange={(val) => handleSwitchMode(val as 'visual' | 'json')}
          />
        </div>
      }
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
            <Tooltip title="新增一个自定义 Web AI 站点配方模板">
              <Button size="small" icon={<PlusOutlined />} onClick={handleAddProfile}>
                新增站点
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
            <Tooltip title="校验并保存配方，同时通过 WebSocket 实时热推送到 Chrome 扩展">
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
          message="当 Gemini 或其他 Web AI 网页改版导致发送、切模型或读取会话失效时，直接修改选择器与行为配置并保存即可热生效，无需重新打包安装 Chrome 扩展。"
          description={
            filePath
              ? `配置文件：${filePath}（配套 AI 维护技能：web-ai-bridge-adapter）`
              : '配套 AI 维护技能：web-ai-bridge-adapter'
          }
        />

        {parseError && <Alert type="error" showIcon message={parseError} />}

        {viewMode === 'visual' ? (
          <div className="mb-stack-12">
            <div className="mb-row-wrap">
              {profiles.map((p) => {
                const selected = p.id === activeProfile?.id;
                return (
                  <Tag
                    key={p.id}
                    color={selected ? 'blue' : p.enabled ? 'processing' : 'default'}
                    style={{ cursor: 'pointer', padding: '2px 8px' }}
                    onClick={() => setActiveId(p.id)}
                  >
                    {p.name} ({p.id}) · {p.enabled ? '已启用' : '未启用'}
                  </Tag>
                );
              })}
            </div>

            {activeProfile && (
              <div className="mb-stack-12" style={{ maxHeight: 460, overflowY: 'auto', paddingRight: 4 }}>
                <div className="mb-row-between">
                  <Space>
                    <Switch
                      size="small"
                      checked={activeProfile.enabled}
                      checkedChildren="已启用"
                      unCheckedChildren="已停用"
                      onChange={(checked) =>
                        updateActiveProfile((p) => ({ ...p, enabled: checked }))
                      }
                    />
                    <Input
                      size="small"
                      style={{ width: 150 }}
                      addonBefore="ID"
                      value={activeProfile.id}
                      onChange={(e) => {
                        const nextId = e.target.value;
                        updateActiveProfile((p) => ({ ...p, id: nextId }));
                        setActiveId(nextId);
                      }}
                    />
                    <Input
                      size="small"
                      style={{ width: 220 }}
                      addonBefore="名称"
                      value={activeProfile.name}
                      onChange={(e) =>
                        updateActiveProfile((p) => ({ ...p, name: e.target.value }))
                      }
                    />
                  </Space>
                  {profiles.length > 1 && activeProfile.id !== 'gemini' && (
                    <Popconfirm
                      title={`确认删除站点配方「${activeProfile.name}」？`}
                      okText="删除"
                      cancelText="取消"
                      onConfirm={() => handleDeleteProfile(activeProfile.id)}
                    >
                      <Tooltip title="删除此自定义站点配方">
                        <Button size="small" danger icon={<DeleteOutlined />}>
                          删除
                        </Button>
                      </Tooltip>
                    </Popconfirm>
                  )}
                </div>

                <div className="mb-row-wrap">
                  <Input
                    size="small"
                    style={{ width: 260 }}
                    addonBefore="域名 (逗号分隔)"
                    value={(activeProfile.host_patterns || []).join(', ')}
                    onChange={(e) =>
                      updateActiveProfile((p) => ({
                        ...p,
                        host_patterns: e.target.value
                          .split(',')
                          .map((s) => s.trim())
                          .filter(Boolean),
                      }))
                    }
                  />
                  <Input
                    size="small"
                    style={{ width: 270 }}
                    addonBefore="会话 ID 正则"
                    value={activeProfile.conversation_id_regex}
                    onChange={(e) =>
                      updateActiveProfile((p) => ({
                        ...p,
                        conversation_id_regex: e.target.value,
                      }))
                    }
                  />
                  <Input
                    size="small"
                    style={{ width: 220 }}
                    addonBefore="忽略路径正则"
                    value={activeProfile.ignore_path_regex}
                    onChange={(e) =>
                      updateActiveProfile((p) => ({ ...p, ignore_path_regex: e.target.value }))
                    }
                  />
                </div>

                <div className="mb-row-wrap">
                  <Select
                    size="small"
                    style={{ width: 190 }}
                    value={activeProfile.behavior.input_mode}
                    options={[
                      { value: 'quill_paragraphs', label: '输入模式: Quill 富文本' },
                      { value: 'contenteditable_text', label: '输入模式: ContentEditable' },
                      { value: 'textarea', label: '输入模式: 原生 Textarea' },
                    ]}
                    onChange={(val) =>
                      updateActiveProfile((p) => ({
                        ...p,
                        behavior: { ...p.behavior, input_mode: val },
                      }))
                    }
                  />
                  <Select
                    size="small"
                    style={{ width: 180 }}
                    value={activeProfile.behavior.response_format}
                    options={[
                      { value: 'markdown_dom', label: '回复提取: Markdown DOM' },
                      { value: 'inner_text', label: '回复提取: 纯文本' },
                    ]}
                    onChange={(val) =>
                      updateActiveProfile((p) => ({
                        ...p,
                        behavior: { ...p.behavior, response_format: val },
                      }))
                    }
                  />
                  <InputNumber
                    size="small"
                    min={100}
                    max={5000}
                    step={50}
                    addonBefore="轮询ms"
                    value={activeProfile.behavior.poll_interval_ms}
                    onChange={(v) =>
                      updateActiveProfile((p) => ({
                        ...p,
                        behavior: { ...p.behavior, poll_interval_ms: Number(v) || 400 },
                      }))
                    }
                  />
                  <InputNumber
                    size="small"
                    min={200}
                    max={15000}
                    step={100}
                    addonBefore="稳定ms"
                    value={activeProfile.behavior.stable_ms}
                    onChange={(v) =>
                      updateActiveProfile((p) => ({
                        ...p,
                        behavior: { ...p.behavior, stable_ms: Number(v) || 1200 },
                      }))
                    }
                  />
                  <Switch
                    size="small"
                    checked={activeProfile.behavior.submit_fallback_enter}
                    checkedChildren="Enter 兜底"
                    unCheckedChildren="仅点按钮"
                    onChange={(checked) =>
                      updateActiveProfile((p) => ({
                        ...p,
                        behavior: { ...p.behavior, submit_fallback_enter: checked },
                      }))
                    }
                  />
                  <Switch
                    size="small"
                    checked={activeProfile.behavior.click_verify_hit}
                    checkedChildren="防遮挡校验"
                    unCheckedChildren="跳过遮挡"
                    onChange={(checked) =>
                      updateActiveProfile((p) => ({
                        ...p,
                        behavior: { ...p.behavior, click_verify_hit: checked },
                      }))
                    }
                  />
                </div>

                <Collapse
                  size="small"
                  defaultActiveKey={['input', 'send_button', 'model_response']}
                  items={SELECTOR_LABELS.map((item) => ({
                    key: item.key,
                    label: (
                      <Tooltip title={item.tip}>
                        <span>
                          {item.label} ({(activeProfile.selectors[item.key] || []).length})
                        </span>
                      </Tooltip>
                    ),
                    children: (
                      <Input.TextArea
                        rows={3}
                        spellCheck={false}
                        style={{
                          fontFamily: 'ui-monospace, SFMono-Regular, Menlo, Consolas, monospace',
                          fontSize: 12,
                        }}
                        placeholder="每行一个 CSS 选择器（按优先级从高到低）"
                        value={(activeProfile.selectors[item.key] || []).join('\n')}
                        onChange={(e) => {
                          const lines = e.target.value
                            .split(/\r?\n/)
                            .map((s) => s.trim())
                            .filter(Boolean);
                          updateActiveProfile((p) => ({
                            ...p,
                            selectors: { ...p.selectors, [item.key]: lines },
                          }));
                        }}
                      />
                    ),
                  }))}
                />
              </div>
            )}
          </div>
        ) : (
          <Input.TextArea
            value={jsonText}
            onChange={(e) => {
              setJsonText(e.target.value);
              if (parseError) setParseError(null);
            }}
            rows={18}
            spellCheck={false}
            style={{
              fontFamily: 'ui-monospace, SFMono-Regular, Menlo, Consolas, monospace',
              fontSize: 12,
            }}
            placeholder="站点动作配方 JSON 数组..."
          />
        )}
      </div>
    </Modal>
  );
}
