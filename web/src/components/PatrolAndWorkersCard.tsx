import { useCallback, useEffect, useState } from 'react';
import {
  Button,
  Input,
  InputNumber,
  Popconfirm,
  Select,
  Switch,
  Tabs,
  Tag,
  message,
} from 'antd';
import {
  DeleteOutlined,
  ExportOutlined,
  PauseCircleOutlined,
  PlayCircleOutlined,
  PlusOutlined,
  ReloadOutlined,
  RocketOutlined,
  SendOutlined,
} from '@ant-design/icons';
import { apiFetch, isSafeNavigableUrl } from '../api';
import { Section, StatusChip } from './ui';

interface PatrolCardItem {
  id: string;
  workspace: string;
  title: string;
  check_prompt: string;
  cadence_hint: string;
  priority: string;
  status: string;
  last_checked_at?: string | null;
  last_result?: string | null;
  updated_at: string;
}

interface ScheduleDirectiveItem {
  id: string;
  action: string;
  target_schedule: string;
  cron: string;
  trigger_description: string;
  reason: string;
  status: string;
  ack_note?: string | null;
  created_at: string;
  acked_at?: string | null;
}

interface CliWorkerItem {
  id: string;
  workspace: string;
  engine: string;
  prompt: string;
  task_id: string;
  branch: string;
  status: string;
  exit_code?: number | null;
  output_tail: string;
  preview_url: string;
  created_at: string;
  finished_at?: string | null;
}

const DIRECTIVE_PRESETS = [
  { label: '调整为每小时巡检（0 * * * *）', value: '0 * * * *' },
  { label: '调整为每 4 小时巡检（0 */4 * * *）', value: '0 */4 * * *' },
  { label: '调整为每天早 9 点（0 9 * * *）', value: '0 9 * * *' },
];

export function PatrolAndWorkersCard({ onChanged }: { onChanged?: () => void } = {}) {
  const [cards, setCards] = useState<PatrolCardItem[]>([]);
  const [directives, setDirectives] = useState<ScheduleDirectiveItem[]>([]);
  const [workers, setWorkers] = useState<CliWorkerItem[]>([]);
  const [loading, setLoading] = useState(false);

  // Patrol card creation state
  const [cardWorkspace, setCardWorkspace] = useState('');
  const [cardTitle, setCardTitle] = useState('');
  const [cardPrompt, setCardPrompt] = useState('');
  const [cardPriority, setCardPriority] = useState('normal');
  const [submittingCard, setSubmittingCard] = useState(false);

  // Reverse directive creation state
  const [dirAction, setDirAction] = useState('update_schedule');
  const [dirTarget, setDirTarget] = useState('McpHome 总巡检');
  const [dirCron, setDirCron] = useState('0 * * * *');
  const [dirReason, setDirReason] = useState('');
  const [submittingDir, setSubmittingDir] = useState(false);

  // CLI worker dispatch state
  const [workerWorkspace, setWorkerWorkspace] = useState('');
  const [workerEngine, setWorkerEngine] = useState('claude');
  const [workerPrompt, setWorkerPrompt] = useState('');
  const [workerUseWorktree, setWorkerUseWorktree] = useState(true);
  const [workerPreviewPort, setWorkerPreviewPort] = useState<number | null>(null);
  const [submittingWorker, setSubmittingWorker] = useState(false);

  const loadAll = useCallback(async () => {
    setLoading(true);
    try {
      const [cRes, dRes, wRes] = await Promise.all([
        apiFetch<{ items: PatrolCardItem[] }>('/api/admin/patrol/cards'),
        apiFetch<{ items: ScheduleDirectiveItem[] }>('/api/admin/patrol/directives'),
        apiFetch<{ items: CliWorkerItem[] }>('/api/admin/workers'),
      ]);
      setCards(cRes.items || []);
      setDirectives(dRes.items || []);
      setWorkers(wRes.items || []);
    } catch {
      // ignore transient polling errors
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const handleCreateCard = async () => {
    if (!cardTitle.trim() || !cardPrompt.trim()) {
      message.warning('请填写检测卡片标题和巡检要求');
      return;
    }
    setSubmittingCard(true);
    try {
      await apiFetch('/api/admin/patrol/cards', {
        method: 'POST',
        body: JSON.stringify({
          workspace: cardWorkspace.trim(),
          title: cardTitle.trim(),
          check_prompt: cardPrompt.trim(),
          priority: cardPriority,
          status: 'active',
        }),
      });
      message.success('已创建巡检检测卡片');
      setCardTitle('');
      setCardPrompt('');
      await loadAll();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '创建卡片失败');
    } finally {
      setSubmittingCard(false);
    }
  };

  const handleToggleCardStatus = async (card: PatrolCardItem) => {
    const nextStatus = card.status === 'active' ? 'paused' : 'active';
    try {
      await apiFetch('/api/admin/patrol/cards', {
        method: 'POST',
        body: JSON.stringify({ card_id: card.id, status: nextStatus }),
      });
      message.success(nextStatus === 'active' ? `已恢复卡片 ${card.id}` : `已暂停卡片 ${card.id}`);
      await loadAll();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '更新状态失败');
    }
  };

  const handleDeleteCard = async (id: string) => {
    try {
      await apiFetch(`/api/admin/patrol/cards/${encodeURIComponent(id)}`, { method: 'DELETE' });
      message.success(`已删除检测卡片 ${id}`);
      await loadAll();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '删除失败');
    }
  };

  const handleCreateDirective = async () => {
    setSubmittingDir(true);
    try {
      const needsCron = dirAction === 'update_schedule' || dirAction === 'create_schedule';
      const desc = needsCron
        ? dirCron === '0 * * * *'
          ? '每小时整点左右巡检一次'
          : dirCron === '0 */4 * * *'
            ? '每 4 小时左右巡检一次'
            : `按 ${dirCron} 巡检`
        : '';
      await apiFetch('/api/admin/patrol/directives', {
        method: 'POST',
        body: JSON.stringify({
          action: dirAction,
          target_schedule: dirTarget.trim() || 'McpHome 总巡检',
          cron: needsCron ? dirCron : '',
          trigger_description: desc,
          reason: dirReason.trim() || '由 Web 管理端手动下发',
        }),
      });
      message.success('反向定时指令已入队，对端 Web AI 下次心跳将自动执行并回执');
      setDirReason('');
      await loadAll();
      onChanged?.();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '下发指令失败');
    } finally {
      setSubmittingDir(false);
    }
  };

  const handleDeleteDirective = async (id: string) => {
    try {
      await apiFetch(`/api/admin/patrol/directives/${encodeURIComponent(id)}`, { method: 'DELETE' });
      message.success(`已删除指令 ${id}`);
      await loadAll();
      onChanged?.();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '删除指令失败');
    }
  };

  const handleDispatchWorker = async () => {
    if (!workerWorkspace.trim() || !workerPrompt.trim()) {
      message.warning('请填写目标工作区名称和编码任务说明');
      return;
    }
    setSubmittingWorker(true);
    try {
      await apiFetch('/api/admin/workers', {
        method: 'POST',
        body: JSON.stringify({
          workspace: workerWorkspace.trim(),
          engine: workerEngine,
          prompt: workerPrompt.trim(),
          use_worktree: workerUseWorktree,
          preview_port: workerPreviewPort || undefined,
          notify_im: true,
        }),
      });
      message.success(`已后台派发 ${workerEngine} 无头 CLI Worker`);
      setWorkerPrompt('');
      await loadAll();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '派发 Worker 失败');
    } finally {
      setSubmittingWorker(false);
    }
  };

  const pendingDirCount = directives.filter((d) => d.status === 'pending').length;
  const runningWorkerCount = workers.filter((w) => w.status === 'running').length;

  return (
    <Section
      title="主动巡检卡片、反向定时指令队列与无头 CLI Worker"
      description="配置对端 Web AI 定时巡检卡片，通过被动队列通知对端（Gemini / ChatGPT / Claude 等）增删改停定时器，或后台派发本机无头编码 CLI。"
      actions={
        <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={() => void loadAll()}>
          刷新
        </Button>
      }
    >
      <Tabs
        defaultActiveKey="cards"
        items={[
          {
            key: 'cards',
            label: `检测卡片 (${cards.filter((c) => c.status === 'active').length}/${cards.length})`,
            children: (
              <div className="mb-stack-12">
                <div className="mb-subtle-box mb-stack-8">
                  <div className="mb-row-wrap">
                    <Input
                      value={cardWorkspace}
                      onChange={(e) => setCardWorkspace(e.target.value)}
                      placeholder="工作区（可选，如 Seeflow）"
                    />
                    <Input
                      value={cardTitle}
                      onChange={(e) => setCardTitle(e.target.value)}
                      placeholder="卡片标题（如 检查磁盘与待办）"
                    />
                    <Select
                      value={cardPriority}
                      onChange={setCardPriority}
                      options={[
                        { label: '低优', value: 'low' },
                        { label: '普通', value: 'normal' },
                        { label: '高优', value: 'high' },
                        { label: '紧急', value: 'urgent' },
                      ]}
                    />
                  </div>
                  <div className="mb-row-wrap">
                    <Input
                      value={cardPrompt}
                      onChange={(e) => setCardPrompt(e.target.value)}
                      placeholder="巡检要求（Gemini 每次定时巡检时按此说明检查并回写结果）"
                    />
                    <Button
                      type="primary"
                      icon={<PlusOutlined />}
                      loading={submittingCard}
                      onClick={() => void handleCreateCard()}
                    >
                      新增检测卡片
                    </Button>
                  </div>
                </div>

                {cards.length === 0 ? (
                  <div className="mb-text-xs mb-muted">暂无巡检检测卡片，新增后 Gemini 定时巡检会自动拉取。</div>
                ) : (
                  <div className="mb-stack-8">
                    {cards.map((card) => (
                      <div key={card.id} className="mb-subtle-box mb-stack-4">
                        <div className="mb-row-between">
                          <div className="mb-row-wrap">
                            <Tag>{card.id}</Tag>
                            <strong>{card.title}</strong>
                            {card.workspace && <Tag color="blue">{card.workspace}</Tag>}
                            <StatusChip tone={card.status === 'active' ? 'success' : 'neutral'}>
                              {card.status === 'active' ? '激活中' : card.status}
                            </StatusChip>
                          </div>
                          <div className="mb-row-wrap">
                            <Button
                              size="small"
                              icon={card.status === 'active' ? <PauseCircleOutlined /> : <PlayCircleOutlined />}
                              onClick={() => void handleToggleCardStatus(card)}
                            >
                              {card.status === 'active' ? '暂停' : '恢复'}
                            </Button>
                            <Popconfirm
                              title={`确认删除检测卡片 ${card.id}？`}
                              onConfirm={() => void handleDeleteCard(card.id)}
                            >
                              <Button size="small" danger icon={<DeleteOutlined />}>
                                删除
                              </Button>
                            </Popconfirm>
                          </div>
                        </div>
                        <div className="mb-text-xs mb-muted">{card.check_prompt}</div>
                        {card.last_result && (
                          <div className="mb-text-xs">
                            最近结果：{card.last_result}
                            {card.last_checked_at ? `（${card.last_checked_at}）` : ''}
                          </div>
                        )}
                      </div>
                    ))}
                  </div>
                )}
              </div>
            ),
          },
          {
            key: 'directives',
            label: `反向定时器指令${pendingDirCount > 0 ? ` (${pendingDirCount} 待执行)` : ''}`,
            children: (
              <div className="mb-stack-12">
                <div className="mb-subtle-box mb-stack-8">
                  <div className="mb-row-wrap">
                    <Select
                      value={dirAction}
                      onChange={setDirAction}
                      options={[
                        { label: '新建对端定时器 (create_schedule)', value: 'create_schedule' },
                        { label: '调整巡检频率 (update_schedule)', value: 'update_schedule' },
                        { label: '暂停对端定时器 (pause_schedule)', value: 'pause_schedule' },
                        { label: '恢复对端定时器 (resume_schedule)', value: 'resume_schedule' },
                        { label: '删除对端定时器 (delete_schedule)', value: 'delete_schedule' },
                        { label: '追加一次性巡检 (create_one_off)', value: 'create_one_off' },
                      ]}
                    />
                    <Input
                      value={dirTarget}
                      onChange={(e) => setDirTarget(e.target.value)}
                      placeholder="目标定时名称（默认 McpHome 总巡检）"
                    />
                    {(dirAction === 'update_schedule' || dirAction === 'create_schedule') && (
                      <Select value={dirCron} onChange={setDirCron} options={DIRECTIVE_PRESETS} />
                    )}
                    <Input
                      value={dirReason}
                      onChange={(e) => setDirReason(e.target.value)}
                      placeholder="变更原因（如 发现新紧急卡片）"
                    />
                    <Button
                      type="primary"
                      icon={<SendOutlined />}
                      loading={submittingDir}
                      onClick={() => void handleCreateDirective()}
                    >
                      入队反向指令
                    </Button>
                  </div>
                </div>

                {directives.length === 0 ? (
                  <div className="mb-text-xs mb-muted">暂无反向定时器指令记录。</div>
                ) : (
                  <div className="mb-stack-8">
                    {directives.map((d) => (
                      <div key={d.id} className="mb-subtle-box mb-stack-4">
                        <div className="mb-row-between">
                          <div className="mb-row-wrap">
                            <Tag>{d.id}</Tag>
                            <strong>{d.action}</strong>
                            {d.target_schedule && <Tag>{d.target_schedule}</Tag>}
                            {d.cron && <Tag color="purple">{d.cron}</Tag>}
                            <StatusChip
                              tone={d.status === 'acked' ? 'success' : d.status === 'pending' ? 'warning' : 'neutral'}
                            >
                              {d.status === 'acked' ? '已回执' : d.status === 'pending' ? '待对端拉取' : d.status}
                            </StatusChip>
                          </div>
                          <div className="mb-row-wrap">
                            <span className="mb-text-xs mb-muted">{d.created_at}</span>
                            <Popconfirm
                              title={`确认删除指令 ${d.id}？`}
                              onConfirm={() => void handleDeleteDirective(d.id)}
                            >
                              <Button size="small" danger icon={<DeleteOutlined />} />
                            </Popconfirm>
                          </div>
                        </div>
                        {d.reason && <div className="mb-text-xs mb-muted">原因：{d.reason}</div>}
                        {d.ack_note && <div className="mb-text-xs">回执：{d.ack_note}</div>}
                      </div>
                    ))}
                  </div>
                )}
              </div>
            ),
          },
          {
            key: 'workers',
            label: `无头 CLI Worker${runningWorkerCount > 0 ? ` (${runningWorkerCount} 运行中)` : ''}`,
            children: (
              <div className="mb-stack-12">
                <div className="mb-subtle-box mb-stack-8">
                  <div className="mb-row-wrap">
                    <Input
                      value={workerWorkspace}
                      onChange={(e) => setWorkerWorkspace(e.target.value)}
                      placeholder="目标 RW 工作区（如 Seeflow）"
                    />
                    <Select
                      value={workerEngine}
                      onChange={setWorkerEngine}
                      options={[
                        { label: 'Claude Code CLI', value: 'claude' },
                        { label: 'Codex CLI', value: 'codex' },
                        { label: 'Gemini CLI', value: 'gemini' },
                      ]}
                    />
                    <InputNumber
                      min={1}
                      max={65535}
                      value={workerPreviewPort}
                      onChange={(v) => setWorkerPreviewPort(v)}
                      placeholder="完成后暴露端口（可选）"
                    />
                    <span className="mb-text-xs">
                      Worktree 隔离{' '}
                      <Switch size="small" checked={workerUseWorktree} onChange={setWorkerUseWorktree} />
                    </span>
                  </div>
                  <div className="mb-row-wrap">
                    <Input
                      value={workerPrompt}
                      onChange={(e) => setWorkerPrompt(e.target.value)}
                      placeholder="输入完整的编码任务指令，后台将自动拉起无头 CLI 执行"
                    />
                    <Button
                      type="primary"
                      icon={<RocketOutlined />}
                      loading={submittingWorker}
                      onClick={() => void handleDispatchWorker()}
                    >
                      派发 Worker
                    </Button>
                  </div>
                </div>

                {workers.length === 0 ? (
                  <div className="mb-text-xs mb-muted">暂无 CLI Worker 派发记录。</div>
                ) : (
                  <div className="mb-stack-8">
                    {workers.map((w) => (
                      <div key={w.id} className="mb-subtle-box mb-stack-4">
                        <div className="mb-row-between">
                          <div className="mb-row-wrap">
                            <Tag>{w.id}</Tag>
                            <Tag color="geekblue">{w.engine}</Tag>
                            <strong>{w.workspace}</strong>
                            {w.branch && <Tag>{w.branch}</Tag>}
                            <StatusChip
                              tone={w.status === 'completed' ? 'success' : w.status === 'failed' ? 'danger' : 'warning'}
                            >
                              {w.status === 'running' ? '运行中' : w.status === 'completed' ? '已完成' : '失败'}
                            </StatusChip>
                          </div>
                          {w.preview_url && (
                            <Button
                              size="small"
                              icon={<ExportOutlined />}
                              href={isSafeNavigableUrl(w.preview_url) ? w.preview_url : undefined}
                              target="_blank"
                              rel="noopener noreferrer"
                            >
                              打开预览
                            </Button>
                          )}
                        </div>
                        <div className="mb-text-xs mb-muted">{w.prompt}</div>
                        {w.output_tail && (
                          <details>
                            <summary className="mb-text-xs">查看输出日志</summary>
                            <pre className="mb-text-xs">{w.output_tail}</pre>
                          </details>
                        )}
                      </div>
                    ))}
                  </div>
                )}
              </div>
            ),
          },
        ]}
      />
    </Section>
  );
}
