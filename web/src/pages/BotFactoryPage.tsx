import { useCallback, useEffect, useState } from 'react';
import { Button, Collapse, Input, Popconfirm, Tag, message } from 'antd';
import {
  DeleteOutlined,
  PauseCircleOutlined,
  PlayCircleOutlined,
  PlusOutlined,
  ReloadOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../api';
import { PatrolAndWorkersCard } from '../components/PatrolAndWorkersCard';
import { Section, StatusChip } from '../components/ui';

interface BotTemplateItem {
  id: string;
  name: string;
  role: string;
  summary: string;
  autonomy_level: string;
  tool_profile: string;
  cadence_hint: string;
  cooldown_mins: number;
  max_failures: number;
  notify_condition: string;
}

interface BotBlueprintItem {
  id: string;
  name: string;
  role: string;
  workspace: string;
  tool_profile: string;
  autonomy_level: string;
  prompt: string;
  notify_condition: string;
  cooldown_mins: number;
  memory_notes: string;
  consecutive_failures: number;
  max_failures: number;
  status: string;
  last_run_at?: string | null;
  last_outcome?: string | null;
  last_summary?: string | null;
}

/**
 * 极简 Bot 工厂插件页（前端尽可能精简，后台保持完整能力）：
 * - 第一屏只展示「一键启用预设 Bot」与「运行中的 Bot 精简列表」；
 * - 巡检卡片、反向定时器指令与无头 CLI Worker 收纳在底部折叠区，不喧宾夺主。
 */
export function BotFactoryPage() {
  const [templates, setTemplates] = useState<BotTemplateItem[]>([]);
  const [bots, setBots] = useState<BotBlueprintItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [workspaceInput, setWorkspaceInput] = useState('');
  const [creatingTpl, setCreatingTpl] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [tRes, bRes] = await Promise.all([
        apiFetch<{ templates: BotTemplateItem[] }>('/api/admin/bots/templates'),
        apiFetch<{ items: BotBlueprintItem[] }>('/api/admin/bots'),
      ]);
      setTemplates(tRes.templates || []);
      setBots(bRes.items || []);
    } catch {
      // ignore transient errors
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const handleEnableTemplate = async (tpl: BotTemplateItem) => {
    setCreatingTpl(tpl.id);
    try {
      await apiFetch('/api/admin/bots', {
        method: 'POST',
        body: JSON.stringify({
          template_id: tpl.id,
          workspace: workspaceInput.trim() || undefined,
        }),
      });
      message.success(`已启用「${tpl.name}」`);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '启用 Bot 失败');
    } finally {
      setCreatingTpl(null);
    }
  };

  const handleToggleBot = async (bot: BotBlueprintItem) => {
    const nextStatus = bot.status === 'active' ? 'paused' : 'active';
    try {
      await apiFetch('/api/admin/bots', {
        method: 'POST',
        body: JSON.stringify({ bot_id: bot.id, status: nextStatus }),
      });
      message.success(
        nextStatus === 'active'
          ? `已恢复 ${bot.name}（失败计数已清零）`
          : `已暂停 ${bot.name}`
      );
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '切换状态失败');
    }
  };

  const handleDeleteBot = async (id: string) => {
    try {
      await apiFetch(`/api/admin/bots/${encodeURIComponent(id)}`, { method: 'DELETE' });
      message.success(`已删除 Bot ${id}`);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '删除失败');
    }
  };

  return (
    <div className="mb-stack-16">
      <Section
        title="一键启用预设 Bot"
        description="选择角色模板即可启用，后台自动绑定 Tool Profile、自治等级（L1/L2/L3）、冷却去重与失败熔断。"
        actions={
          <div className="mb-row-wrap">
            <Input
              size="small"
              value={workspaceInput}
              onChange={(e) => setWorkspaceInput(e.target.value)}
              placeholder="可选：绑定工作区（如 Seeflow）"
            />
            <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={() => void load()}>
              刷新
            </Button>
          </div>
        }
      >
        <div className="mb-stack-8">
          {templates.map((tpl) => (
            <div key={tpl.id} className="mb-subtle-box mb-row-between">
              <div className="mb-stack-4">
                <div className="mb-row-wrap">
                  <strong>{tpl.name}</strong>
                  <Tag color="blue">{tpl.autonomy_level}</Tag>
                  <Tag>{tpl.tool_profile}</Tag>
                  <span className="mb-text-xs mb-muted">冷却 {tpl.cooldown_mins} 分钟</span>
                </div>
                <div className="mb-text-xs mb-muted">{tpl.summary}</div>
              </div>
              <Button
                size="small"
                type="primary"
                icon={<PlusOutlined />}
                loading={creatingTpl === tpl.id}
                onClick={() => void handleEnableTemplate(tpl)}
              >
                启用
              </Button>
            </div>
          ))}
        </div>
      </Section>

      <Section
        title={`我的 Bot (${bots.filter((b) => b.status === 'active').length}/${bots.length})`}
        description="正常时静默记录，触发条件或熔断时主动通知。"
      >
        {bots.length === 0 ? (
          <div className="mb-text-xs mb-muted">暂未启用任何 Bot，可从上方模板一键创建。</div>
        ) : (
          <div className="mb-stack-8">
            {bots.map((bot) => (
              <div key={bot.id} className="mb-subtle-box mb-stack-4">
                <div className="mb-row-between">
                  <div className="mb-row-wrap">
                    <Tag>{bot.id}</Tag>
                    <strong>{bot.name}</strong>
                    <Tag color="blue">{bot.autonomy_level}</Tag>
                    <Tag>{bot.tool_profile}</Tag>
                    {bot.workspace && <Tag color="geekblue">{bot.workspace}</Tag>}
                    <StatusChip
                      tone={
                        bot.status === 'active'
                          ? 'success'
                          : bot.status === 'tripped'
                            ? 'danger'
                            : 'neutral'
                      }
                    >
                      {bot.status === 'active'
                        ? '运行中'
                        : bot.status === 'tripped'
                          ? `已熔断 (${bot.consecutive_failures}/${bot.max_failures})`
                          : '已暂停'}
                    </StatusChip>
                  </div>
                  <div className="mb-row-wrap">
                    <Button
                      size="small"
                      icon={bot.status === 'active' ? <PauseCircleOutlined /> : <PlayCircleOutlined />}
                      onClick={() => void handleToggleBot(bot)}
                    >
                      {bot.status === 'active' ? '暂停' : '恢复'}
                    </Button>
                    <Popconfirm
                      title={`确认删除 Bot ${bot.name} (${bot.id})？`}
                      onConfirm={() => void handleDeleteBot(bot.id)}
                    >
                      <Button size="small" danger icon={<DeleteOutlined />}>
                        删除
                      </Button>
                    </Popconfirm>
                  </div>
                </div>
                {bot.last_summary && (
                  <div className="mb-text-xs">
                    最近运行：{bot.last_summary}
                    {bot.last_run_at ? `（${bot.last_run_at}）` : ''}
                  </div>
                )}
              </div>
            ))}
          </div>
        )}
      </Section>

      <Collapse
        items={[
          {
            key: 'advanced',
            label: '高级控制台：自定义巡检卡片 · 反向控制 Gemini 定时器 · 无头 CLI Worker',
            children: <PatrolAndWorkersCard />,
          },
        ]}
      />
    </div>
  );
}
