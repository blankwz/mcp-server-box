import { useCallback, useEffect, useState } from 'react';
import { Button, Collapse, Drawer, Input, InputNumber, Popconfirm, Select, Tag, message } from 'antd';
import {
  DeleteOutlined,
  EditOutlined,
  PauseCircleOutlined,
  PlayCircleOutlined,
  PlusOutlined,
  ReloadOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../api';
import { BotControlDiagram, type BotSyncState } from '../components/BotControlDiagram';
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
  const [syncState, setSyncState] = useState<BotSyncState | null>(null);
  const [loading, setLoading] = useState(false);
  const [workspaceInput, setWorkspaceInput] = useState('');
  const [creatingTpl, setCreatingTpl] = useState<string | null>(null);
  const [editingBot, setEditingBot] = useState<BotBlueprintItem | null>(null);
  const [savingEdit, setSavingEdit] = useState(false);
  const [syncHint, setSyncHint] = useState<{
    text: string;
    action: 'create_schedule' | 'update_schedule' | 'pause_schedule';
    cron?: string;
  } | null>(null);

  const handleSaveEdit = async () => {
    if (!editingBot) return;
    setSavingEdit(true);
    try {
      await apiFetch('/api/admin/bots', {
        method: 'POST',
        body: JSON.stringify({
          bot_id: editingBot.id,
          name: editingBot.name,
          workspace: editingBot.workspace,
          autonomy_level: editingBot.autonomy_level,
          tool_profile: editingBot.tool_profile,
          cooldown_mins: editingBot.cooldown_mins,
          max_failures: editingBot.max_failures,
          notify_condition: editingBot.notify_condition,
          memory_notes: editingBot.memory_notes,
          prompt: editingBot.prompt,
        }),
      });
      message.success(`已保存 ${editingBot.name} (${editingBot.id})`);
      const prevBot = bots.find((b) => b.id === editingBot.id);
      if (prevBot && prevBot.cooldown_mins !== editingBot.cooldown_mins && editingBot.status === 'active') {
        const nextCron =
          editingBot.cooldown_mins <= 90
            ? '0 * * * *'
            : editingBot.cooldown_mins <= 240
              ? '0 */4 * * *'
              : '0 9 * * *';
        if (nextCron !== syncState?.recommended_cron) {
          setSyncHint({
            text: `已调整「${editingBot.name}」冷却时间为 ${editingBot.cooldown_mins} 分钟，建议同步更新对端总心跳频率为 ${nextCron}。`,
            action: 'update_schedule',
            cron: nextCron,
          });
        }
      }
      setEditingBot(null);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '保存失败');
    } finally {
      setSavingEdit(false);
    }
  };

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [tRes, bRes, sRes] = await Promise.all([
        apiFetch<{ templates: BotTemplateItem[] }>('/api/admin/bots/templates'),
        apiFetch<{ items: BotBlueprintItem[] }>('/api/admin/bots'),
        apiFetch<BotSyncState>('/api/admin/bots/sync-state'),
      ]);
      setTemplates(tRes.templates || []);
      setBots(bRes.items || []);
      setSyncState(sRes || null);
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
      if (bots.filter((b) => b.status === 'active').length === 0) {
        setSyncHint({
          text: `已启用首个活跃 Bot「${tpl.name}」，如对端 Web AI 尚未绑定总心跳，可使用上方「复制『创建总心跳』提示词」或入队同步频率。`,
          action: 'update_schedule',
          cron: tpl.cooldown_mins <= 90 ? '0 * * * *' : tpl.cooldown_mins <= 240 ? '0 */4 * * *' : '0 9 * * *',
        });
      }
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
      const remainingActive = bots.filter((b) =>
        b.id === bot.id ? nextStatus === 'active' : b.status === 'active'
      ).length;
      if (remainingActive === 0) {
        setSyncHint({
          text: '当前已无运行中的 Bot，建议入队「暂停对端定时器」指令以节省对端 Web AI 定时额度。',
          action: 'pause_schedule',
        });
      }
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '切换状态失败');
    }
  };

  const handleDeleteBot = async (id: string) => {
    try {
      await apiFetch(`/api/admin/bots/${encodeURIComponent(id)}`, { method: 'DELETE' });
      message.success(`已删除 Bot ${id}`);
      const remainingActive = bots.filter((b) => b.id !== id && b.status === 'active').length;
      if (remainingActive === 0) {
        setSyncHint({
          text: '删除后已无运行中的 Bot，建议入队「暂停对端定时器」指令以节省对端 Web AI 定时额度。',
          action: 'pause_schedule',
        });
      }
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '删除失败');
    }
  };

  const handleApplySyncHint = async () => {
    if (!syncHint) return;
    try {
      await apiFetch('/api/admin/patrol/directives', {
        method: 'POST',
        body: JSON.stringify({
          action: syncHint.action,
          target_schedule: 'McpHome 总巡检',
          cron: syncHint.cron || '',
          reason: syncHint.text,
        }),
      });
      message.success('已写入被动指令队列');
      setSyncHint(null);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '写入队列失败');
    }
  };

  return (
    <div className="mb-stack-16">
      <BotControlDiagram syncState={syncState} loading={loading} onRefresh={() => void load()} />

      {syncHint && (
        <div className="mb-subtle-box mb-row-between">
          <span className="mb-text-xs">{syncHint.text}</span>
          <div className="mb-row-wrap">
            <Button size="small" type="primary" onClick={() => void handleApplySyncHint()}>
              写入被动同步队列
            </Button>
            <Button size="small" onClick={() => setSyncHint(null)}>
              忽略
            </Button>
          </div>
        </div>
      )}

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
                      icon={<EditOutlined />}
                      onClick={() => setEditingBot({ ...bot })}
                    >
                      编辑
                    </Button>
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
            label: '高级控制台：自定义巡检卡片 · 反向定时指令队列 · 无头 CLI Worker',
            children: <PatrolAndWorkersCard onChanged={() => void load()} />,
          },
        ]}
      />

      <Drawer
        title={editingBot ? `编辑 Bot · ${editingBot.id}` : '编辑 Bot'}
        open={editingBot !== null}
        onClose={() => setEditingBot(null)}
        width={480}
        extra={
          <Button type="primary" size="small" loading={savingEdit} onClick={() => void handleSaveEdit()}>
            保存
          </Button>
        }
      >
        {editingBot && (
          <div className="mb-stack-12">
            <div className="mb-stack-4">
              <div className="mb-text-xs mb-muted">名称</div>
              <Input
                value={editingBot.name}
                onChange={(e) => setEditingBot({ ...editingBot, name: e.target.value })}
              />
            </div>
            <div className="mb-stack-4">
              <div className="mb-text-xs mb-muted">绑定工作区（留空表示全局）</div>
              <Input
                value={editingBot.workspace}
                onChange={(e) => setEditingBot({ ...editingBot, workspace: e.target.value })}
                placeholder="如 Seeflow 或 mcp_server_box"
              />
            </div>
            <div className="mb-row-wrap">
              <div className="mb-stack-4">
                <div className="mb-text-xs mb-muted">自治等级</div>
                <Select
                  value={editingBot.autonomy_level}
                  onChange={(v) => setEditingBot({ ...editingBot, autonomy_level: v })}
                  options={[
                    { label: 'L1 只读观察员', value: 'L1' },
                    { label: 'L2 提案审批', value: 'L2' },
                    { label: 'L3 隔离分支托管', value: 'L3' },
                  ]}
                />
              </div>
              <div className="mb-stack-4">
                <div className="mb-text-xs mb-muted">工具集裁剪</div>
                <Select
                  value={editingBot.tool_profile}
                  onChange={(v) => setEditingBot({ ...editingBot, tool_profile: v })}
                  options={[
                    { label: 'full', value: 'full' },
                    { label: 'coding-core', value: 'coding-core' },
                    { label: 'ops-readonly', value: 'ops-readonly' },
                    { label: 'patrol-only', value: 'patrol-only' },
                    { label: 'desktop-rpa', value: 'desktop-rpa' },
                  ]}
                />
              </div>
            </div>
            <div className="mb-row-wrap">
              <div className="mb-stack-4">
                <div className="mb-text-xs mb-muted">冷却时间（分钟）</div>
                <InputNumber
                  min={0}
                  max={10080}
                  value={editingBot.cooldown_mins}
                  onChange={(v) => setEditingBot({ ...editingBot, cooldown_mins: v ?? 60 })}
                />
              </div>
              <div className="mb-stack-4">
                <div className="mb-text-xs mb-muted">熔断失败阈值</div>
                <InputNumber
                  min={1}
                  max={20}
                  value={editingBot.max_failures}
                  onChange={(v) => setEditingBot({ ...editingBot, max_failures: v ?? 3 })}
                />
              </div>
            </div>
            <div className="mb-stack-4">
              <div className="mb-text-xs mb-muted">静默与通知条件（无事静默）</div>
              <Input
                value={editingBot.notify_condition}
                onChange={(e) => setEditingBot({ ...editingBot, notify_condition: e.target.value })}
              />
            </div>
            <div className="mb-stack-4">
              <div className="mb-text-xs mb-muted">执行指令（Prompt）</div>
              <Input.TextArea
                rows={4}
                value={editingBot.prompt}
                onChange={(e) => setEditingBot({ ...editingBot, prompt: e.target.value })}
              />
            </div>
            <div className="mb-stack-4">
              <div className="mb-text-xs mb-muted">专属记忆备忘（抑制重复误报）</div>
              <Input.TextArea
                rows={3}
                value={editingBot.memory_notes}
                onChange={(e) => setEditingBot({ ...editingBot, memory_notes: e.target.value })}
                placeholder="例如：忽略某已知历史告警"
              />
            </div>
          </div>
        )}
      </Drawer>
    </div>
  );
}
