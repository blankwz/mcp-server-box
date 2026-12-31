import { useCallback, useEffect, useState } from 'react';
import {
  Alert,
  Button,
  Input,
  Modal,
  Popconfirm,
  Segmented,
  Select,
  Space,
  Tooltip,
  message,
} from 'antd';
import {
  BugOutlined,
  PlusOutlined,
  ReloadOutlined,
  SaveOutlined,
  UndoOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../../api';
import {
  buildExtTabQuery,
  findExtTabByKey,
  getExtTabKey,
  type ExtTabInfo,
} from './geminiWebTypes';
import {
  createBlankProfile,
  PRESET_SITE_TEMPLATES,
  type SelectorProbeReport,
  type WebAiSiteProfile,
} from './profileTemplates';
import { ProfileVisualEditor } from './ProfileVisualEditor';
import pageStyles from '../GeminiWebPage.module.css';

interface GeminiWebProfilesModalProps {
  open: boolean;
  onClose: () => void;
  extTabs?: ExtTabInfo[];
}

export function GeminiWebProfilesModal({
  open,
  onClose,
  extTabs = [],
}: GeminiWebProfilesModalProps) {
  const [loading, setLoading] = useState(false);
  const [saving, setSaving] = useState(false);
  const [probing, setProbing] = useState(false);
  const [viewMode, setViewMode] = useState<'visual' | 'json'>('visual');
  const [profiles, setProfiles] = useState<WebAiSiteProfile[]>([]);
  const [activeId, setActiveId] = useState<string>('gemini');
  const [jsonText, setJsonText] = useState('');
  const [filePath, setFilePath] = useState('');
  const [parseError, setParseError] = useState<string | null>(null);
  const [probeTabKey, setProbeTabKey] = useState<string | null>(null);
  const [probeReport, setProbeReport] = useState<SelectorProbeReport | null>(null);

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
      syncProfilesState(Array.isArray(res.profiles) ? res.profiles : []);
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
      setProbeReport(null);
      setProbeTabKey((prev) =>
        prev != null && findExtTabByKey(extTabs, prev)
          ? prev
          : extTabs[0]
            ? getExtTabKey(extTabs[0])
            : null
      );
    }
  }, [open, loadProfiles, extTabs]);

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
        if (!Array.isArray(parsed)) throw new Error('顶层必须为 JSON 数组');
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

  const handleProbeSelectors = async () => {
    const target = findExtTabByKey(extTabs, probeTabKey) || extTabs[0] || null;
    if (!target) {
      message.warning('当前没有已连接的 Chrome 标签页可供体检');
      return;
    }
    setProbing(true);
    try {
      const res = await apiFetch<{
        ok: boolean;
        data?: { report?: SelectorProbeReport; profile_id?: string };
      }>(`/api/admin/gemini-web/extension/tabs/${target.tab_id}/probe-selectors${buildExtTabQuery(target)}`);
      const report = res.data?.report || null;
      setProbeReport(report);
      if (report) {
        const entries = Object.values(report);
        const hits = entries.filter((e) => e.matched > 0).length;
        message.success(
          `标签页 #${target.tab_id} 体检完成：${hits}/${entries.length} 组选择器命中`
        );
      } else {
        message.info('扩展未返回选择器体检报告（请确认已刷新 Chrome 扩展到最新版本）');
      }
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '执行 DOM 选择器体检失败');
    } finally {
      setProbing(false);
    }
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
      }>('/api/admin/gemini-web/extension/profiles/reset', { method: 'POST' });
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
        <div className={`mb-row-between ${pageStyles.modalHeaderRow}`}>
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
          <Space wrap>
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
              <Button
                size="small"
                icon={<PlusOutlined />}
                onClick={() => {
                  const fresh = createBlankProfile(profiles.length + 1);
                  syncProfilesState([...profiles, fresh]);
                  setActiveId(fresh.id);
                  setViewMode('visual');
                }}
              >
                新增站点
              </Button>
            </Tooltip>
            <Select
              size="small"
              className={pageStyles.selectPresetWidth}
              value={null}
              placeholder="从预设模板添加"
              options={PRESET_SITE_TEMPLATES.map((tpl) => ({
                value: tpl.id,
                label: tpl.name,
              }))}
              onSelect={(tplId) => {
                const tpl = PRESET_SITE_TEMPLATES.find((t) => t.id === tplId);
                if (!tpl) return;
                const existing = profiles.find((p) => p.id === tpl.id);
                if (existing) {
                  setActiveId(existing.id);
                  setViewMode('visual');
                  message.info(`已切换到现有站点配方「${existing.name}」`);
                  return;
                }
                const clone: WebAiSiteProfile = JSON.parse(JSON.stringify(tpl));
                syncProfilesState([...profiles, clone]);
                setActiveId(clone.id);
                setViewMode('visual');
                message.success(`已添加预设模板「${clone.name}」（默认停用，启用并保存后热推送生效）`);
              }}
            />
            {extTabs.length > 0 && (
              <>
                <Select
                  size="small"
                  className={pageStyles.selectProbeWidth}
                  value={probeTabKey ?? (extTabs[0] ? getExtTabKey(extTabs[0]) : undefined)}
                  options={extTabs.map((t) => ({
                    value: getExtTabKey(t),
                    label: `${t.browser_label ? `[${t.browser_label}] ` : ''}#${t.tab_id} ${(t.title || 'Web AI').slice(0, 12)}`,
                  }))}
                  onChange={setProbeTabKey}
                />
                <Tooltip title="向选中的 Chrome 标签页实时发送 DOM 探针，检测每组选择器的实际命中数">
                  <Button
                    size="small"
                    icon={<BugOutlined />}
                    loading={probing}
                    onClick={() => void handleProbeSelectors()}
                  >
                    实时体检选择器
                  </Button>
                </Tooltip>
              </>
            )}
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
          <ProfileVisualEditor
            profiles={profiles}
            activeProfile={activeProfile}
            probeReport={probeReport}
            onSelectProfile={setActiveId}
            onUpdateActiveProfile={updateActiveProfile}
            onDeleteProfile={(id) => {
              const next = profiles.filter((p) => p.id !== id);
              if (next.length > 0) syncProfilesState(next);
            }}
          />
        ) : (
          <Input.TextArea
            value={jsonText}
            onChange={(e) => {
              setJsonText(e.target.value);
              if (parseError) setParseError(null);
            }}
            rows={18}
            spellCheck={false}
            className={pageStyles.codeTextarea}
            placeholder="站点动作配方 JSON 数组..."
          />
        )}
      </div>
    </Modal>
  );
}
