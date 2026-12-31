import {
  Button,
  Collapse,
  Input,
  InputNumber,
  Popconfirm,
  Select,
  Space,
  Switch,
  Tag,
  Tooltip,
  message,
} from 'antd';
import { BugOutlined, CopyOutlined, DeleteOutlined, LinkOutlined } from '@ant-design/icons';
import {
  buildAiRepairPrompt,
  SELECTOR_LABELS,
  type SelectorProbeReport,
  type WebAiSiteProfile,
} from './profileTemplates';

interface ProfileVisualEditorProps {
  profiles: WebAiSiteProfile[];
  activeProfile: WebAiSiteProfile | null;
  probeReport: SelectorProbeReport | null;
  onSelectProfile: (id: string) => void;
  onUpdateActiveProfile: (updater: (p: WebAiSiteProfile) => WebAiSiteProfile) => void;
  onDeleteProfile: (id: string) => void;
}

export function ProfileVisualEditor({
  profiles,
  activeProfile,
  probeReport,
  onSelectProfile,
  onUpdateActiveProfile,
  onDeleteProfile,
}: ProfileVisualEditorProps) {
  return (
    <div className="mb-stack-12">
      <div className="mb-row-wrap">
        {profiles.map((p) => {
          const selected = p.id === activeProfile?.id;
          return (
            <Tag
              key={p.id}
              color={selected ? 'blue' : p.enabled ? 'processing' : 'default'}
              style={{ cursor: 'pointer', padding: '2px 8px' }}
              onClick={() => onSelectProfile(p.id)}
            >
              {p.name} ({p.id}) · {p.enabled ? '已启用' : '未启用'}
            </Tag>
          );
        })}
      </div>

      {activeProfile && (
        <div
          className="mb-stack-12"
          style={{ maxHeight: 440, overflowY: 'auto', paddingRight: 4 }}
        >
          <div className="mb-row-between">
            <Space wrap>
              <Switch
                size="small"
                checked={activeProfile.enabled}
                checkedChildren="已启用"
                unCheckedChildren="已停用"
                onChange={(checked) =>
                  onUpdateActiveProfile((p) => ({ ...p, enabled: checked }))
                }
              />
              <Input
                size="small"
                style={{ width: 150 }}
                addonBefore="ID"
                value={activeProfile.id}
                onChange={(e) => {
                  const nextId = e.target.value;
                  onUpdateActiveProfile((p) => ({ ...p, id: nextId }));
                  onSelectProfile(nextId);
                }}
              />
              <Input
                size="small"
                style={{ width: 220 }}
                addonBefore="名称"
                value={activeProfile.name}
                onChange={(e) =>
                  onUpdateActiveProfile((p) => ({ ...p, name: e.target.value }))
                }
              />
            </Space>
            <Space size={6} wrap>
              {activeProfile.host_patterns?.[0] && (
                <Tooltip title={`在新标签页打开 https://${activeProfile.host_patterns[0]}`}>
                  <Button
                    size="small"
                    icon={<LinkOutlined />}
                    onClick={() => {
                      const host = activeProfile.host_patterns[0]
                        .trim()
                        .replace(/^https?:\/\//, '')
                        .replace(/\/.*$/, '');
                      if (host) window.open(`https://${host}/`, '_blank', 'noopener,noreferrer');
                    }}
                  >
                    打开站点
                  </Button>
                </Tooltip>
              )}
              <Tooltip title="打包当前站点配置与 DOM 探测结果，一键复制给 AI（配合 web-ai-bridge-adapter 技能）快速修复失效选择器">
                <Button
                  size="small"
                  icon={<BugOutlined />}
                  onClick={async () => {
                    const text = buildAiRepairPrompt(activeProfile, probeReport);
                    try {
                      await navigator.clipboard.writeText(text);
                      message.success('已复制 AI 修复诊断包，可直接粘贴发给 AI 生成新配方');
                    } catch {
                      message.error('复制失败，请检查浏览器剪贴板权限');
                    }
                  }}
                >
                  复制 AI 修复包
                </Button>
              </Tooltip>
              <Tooltip title="复制当前站点配方的完整 JSON，便于分享或备份">
                <Button
                  size="small"
                  icon={<CopyOutlined />}
                  onClick={async () => {
                    const text = JSON.stringify(activeProfile, null, 2);
                    try {
                      await navigator.clipboard.writeText(text);
                      message.success(`已复制站点「${activeProfile.name}」的 JSON 配置`);
                    } catch {
                      message.error('复制失败，请切换到 JSON 源码模式手动复制');
                    }
                  }}
                >
                  复制 JSON
                </Button>
              </Tooltip>
              {profiles.length > 1 && activeProfile.id !== 'gemini' && (
                <Popconfirm
                  title={`确认删除站点配方「${activeProfile.name}」？`}
                  okText="删除"
                  cancelText="取消"
                  onConfirm={() => onDeleteProfile(activeProfile.id)}
                >
                  <Tooltip title="删除此自定义站点配方">
                    <Button size="small" danger icon={<DeleteOutlined />}>
                      删除
                    </Button>
                  </Tooltip>
                </Popconfirm>
              )}
            </Space>
          </div>

          <div className="mb-row-wrap">
            <Input
              size="small"
              style={{ width: 260 }}
              addonBefore="域名"
              value={(activeProfile.host_patterns || []).join(', ')}
              onChange={(e) =>
                onUpdateActiveProfile((p) => ({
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
                onUpdateActiveProfile((p) => ({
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
                onUpdateActiveProfile((p) => ({ ...p, ignore_path_regex: e.target.value }))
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
                onUpdateActiveProfile((p) => ({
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
                onUpdateActiveProfile((p) => ({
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
                onUpdateActiveProfile((p) => ({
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
                onUpdateActiveProfile((p) => ({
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
                onUpdateActiveProfile((p) => ({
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
                onUpdateActiveProfile((p) => ({
                  ...p,
                  behavior: { ...p.behavior, click_verify_hit: checked },
                }))
              }
            />
          </div>

          <Collapse
            size="small"
            defaultActiveKey={['input', 'send_button', 'model_response']}
            items={SELECTOR_LABELS.map((item) => {
              const probe = probeReport?.[item.key];
              return {
                key: item.key,
                label: (
                  <div className="mb-row-between">
                    <Tooltip title={item.tip}>
                      <span>
                        {item.label} ({(activeProfile.selectors[item.key] || []).length})
                      </span>
                    </Tooltip>
                    {probe && (
                      <Tag
                        color={probe.matched > 0 ? 'success' : 'error'}
                        style={{ marginInlineEnd: 0 }}
                      >
                        {probe.matched > 0 ? `命中 ${probe.matched}` : '未命中'}
                      </Tag>
                    )}
                  </div>
                ),
                children: (
                  <div className="mb-stack-8">
                    {probe && probe.winning_selector && (
                      <div className="mb-muted" style={{ fontSize: 12 }}>
                        当前生效选择器：{probe.winning_selector}
                      </div>
                    )}
                    <Input.TextArea
                      rows={3}
                      spellCheck={false}
                      style={{
                        fontFamily:
                          'ui-monospace, SFMono-Regular, Menlo, Consolas, monospace',
                        fontSize: 12,
                      }}
                      placeholder="每行一个 CSS 选择器（按优先级从高到低）"
                      value={(activeProfile.selectors[item.key] || []).join('\n')}
                      onChange={(e) => {
                        const lines = e.target.value
                          .split(/\r?\n/)
                          .map((s) => s.trim())
                          .filter(Boolean);
                        onUpdateActiveProfile((p) => ({
                          ...p,
                          selectors: { ...p.selectors, [item.key]: lines },
                        }));
                      }}
                    />
                  </div>
                ),
              };
            })}
          />
        </div>
      )}
    </div>
  );
}
