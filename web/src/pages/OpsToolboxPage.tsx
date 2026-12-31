import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Alert,
  Badge,
  Button,
  Card,
  Col,
  Descriptions,
  Drawer,
  Empty,
  Input,
  InputNumber,
  Modal,
  Popconfirm,
  Row,
  Select,
  Space,
  Switch,
  Table,
  Tabs,
  Tag,
  Tooltip,
  Typography,
  message,
} from 'antd';
import {
  BellOutlined,
  CheckCircleOutlined,
  ClockCircleOutlined,
  CodeOutlined,
  DeleteOutlined,
  EditOutlined,
  EyeOutlined,
  FileTextOutlined,
  MailOutlined,
  PlayCircleOutlined,
  PlusOutlined,
  ReloadOutlined,
  RobotOutlined,
  SafetyCertificateOutlined,
  SaveOutlined,
  SendOutlined,
  StopOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import type { ColumnsType } from 'antd/es/table';
import { apiFetch } from '../api';
import { MagpieRequiredBanner } from '../components/MagpieRequiredBanner';
import { useVisibilityPolling } from '../utils/useVisibilityPolling';
import {
  CodeBlock,
  EmptyState,
  FilterBar,
  MetricInline,
  MetricRow,
  PageHeader,
  StatusChip,
  StatusDot,
  StickySaveBar,
} from '../components/ui';
import styles from './devPages.module.css';
import wbStyles from './plugins/pluginWorkbench.module.css';
import { OpsReportDetailDrawer, OpsScriptReviewModal } from './ops/OpsModalsAndDrawer';
import { OpsNotifyTab } from './ops/OpsNotifyTab';
import { OpsTaskFormModal } from './ops/OpsTaskFormModal';
import {
  DEFAULT_TASK_FORM,
  PRESET_TEMPLATES,
  scheduleLabel,
  severityTag,
  statusBadge,
  type OpsOverviewResp,
  type OpsReportRecord,
  type OpsReportRow,
  type OpsScheduleKind,
  type OpsSmtpView,
  type OpsTaskConfig,
  type OpsTaskKind,
  type TaskFormState,
} from './ops/opsTypes';

const { Text, Paragraph } = Typography;

export function OpsToolboxPage() {
  const [loading, setLoading] = useState(false);
  const [overview, setOverview] = useState<OpsOverviewResp | null>(null);
  const [activeTab, setActiveTab] = useState<string>('tasks');

  // Task create/edit modal
  const [taskModalOpen, setTaskModalOpen] = useState(false);
  const [editingTaskId, setEditingTaskId] = useState<string | null>(null);
  const [taskForm, setTaskForm] = useState<TaskFormState>(DEFAULT_TASK_FORM);
  const [savingTask, setSavingTask] = useState(false);

  // Script review / approval modal
  const [reviewTask, setReviewTask] = useState<OpsTaskConfig | null>(null);
  const [generatingId, setGeneratingId] = useState<string | null>(null);
  const [approvingId, setApprovingId] = useState<string | null>(null);

  // Run state
  const [runningId, setRunningId] = useState<string | null>(null);

  // Reports filter & detail drawer
  const [taskSearch, setTaskSearch] = useState('');
  const [taskFilterChip, setTaskFilterChip] = useState<'all' | 'enabled' | 'prompt' | 'script' | 'pending_approval'>('all');
  const [reportTaskFilter, setReportTaskFilter] = useState<string>('all');
  const [reportSearch, setReportSearch] = useState('');
  const [reportRiskChip, setReportRiskChip] = useState<'all' | 'high' | 'medium' | 'ok' | 'error'>('all');
  const [detailReport, setDetailReport] = useState<OpsReportRecord | null>(null);
  const [notifyDirty, setNotifyDirty] = useState(false);

  // Notification settings state
  const [smtpForm, setSmtpForm] = useState<OpsSmtpView>({
    enabled: false,
    host: '',
    port: 587,
    username: '',
    password: '',
    has_password: false,
    from_email: '',
    default_to: '',
    use_starttls: true,
  });
  const [webhookUrl, setWebhookUrl] = useState('');
  const [savingNotify, setSavingNotify] = useState(false);
  const [testingChannel, setTestingChannel] = useState<'email' | 'webhook' | null>(null);

  const loadOverview = useCallback(async (silent = false) => {
    if (!silent) setLoading(true);
    try {
      const data = await apiFetch<OpsOverviewResp>('/api/admin/ops/overview');
      setOverview(data);
      if (!silent) {
        setSmtpForm(data.smtp);
        setWebhookUrl(data.webhook_url || '');
        setNotifyDirty(false);
      }
      // Keep review modal synced if open
      setReviewTask((prev) => (prev ? data.tasks.find((t) => t.id === prev.id) || null : null));
    } catch (err: unknown) {
      if (!silent) {
        const msg = err instanceof Error ? err.message : String(err);
        message.error(`加载运维工具箱失败: ${msg}`);
      }
    } finally {
      if (!silent) setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadOverview();
  }, [loadOverview]);

  useVisibilityPolling(
    () => loadOverview(true),
    20_000,
    !taskModalOpen && !reviewTask && !notifyDirty && !runningId
  );

  const openCreateModal = (preset?: Partial<TaskFormState>) => {
    setEditingTaskId(null);
    setTaskForm({ ...DEFAULT_TASK_FORM, ...preset });
    setTaskModalOpen(true);
  };

  const openEditModal = (task: OpsTaskConfig) => {
    setEditingTaskId(task.id);
    setTaskForm({
      name: task.name,
      description: task.description,
      enabled: task.enabled,
      kind: task.kind,
      scope: task.scope,
      prompt: task.prompt,
      model: task.model,
      script_lang: task.script_lang || 'powershell',
      generated_script: task.generated_script || '',
      schedule_kind: task.schedule_kind,
      schedule_time: task.schedule_time || '03:00',
      interval_minutes: task.interval_minutes || 60,
      notify_email: task.notify_email || '',
      notify_webhook: task.notify_webhook,
    });
    setTaskModalOpen(true);
  };

  const handleSaveTask = async () => {
    if (!taskForm.name.trim()) {
      message.warning('请填写任务名称');
      return;
    }
    setSavingTask(true);
    try {
      if (editingTaskId) {
        await apiFetch(`/api/admin/ops/tasks/${encodeURIComponent(editingTaskId)}`, {
          method: 'PUT',
          body: JSON.stringify(taskForm),
        });
        message.success('任务已更新');
      } else {
        await apiFetch('/api/admin/ops/tasks', {
          method: 'POST',
          body: JSON.stringify(taskForm),
        });
        message.success('任务已创建');
      }
      setTaskModalOpen(false);
      await loadOverview();
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      message.error(`保存失败: ${msg}`);
    } finally {
      setSavingTask(false);
    }
  };

  const handleDeleteTask = async (id: string) => {
    try {
      await apiFetch(`/api/admin/ops/tasks/${encodeURIComponent(id)}`, { method: 'DELETE' });
      message.success('已删除任务');
      await loadOverview();
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      message.error(`删除失败: ${msg}`);
    }
  };

  const handleGenerateScript = async (task: OpsTaskConfig) => {
    setGeneratingId(task.id);
    try {
      const res = await apiFetch<{ ok: boolean; model: string; task: OpsTaskConfig }>(
        `/api/admin/ops/tasks/${encodeURIComponent(task.id)}/generate-script`,
        { method: 'POST', body: JSON.stringify({}) }
      );
      message.success(`脚本已生成（模型: ${res.model}），请人工审核后点击批准启用`);
      await loadOverview();
      setReviewTask(res.task);
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      message.error(`AI 生成脚本失败: ${msg}`);
    } finally {
      setGeneratingId(null);
    }
  };

  const handleApproveScript = async (task: OpsTaskConfig, approved: boolean) => {
    setApprovingId(task.id);
    try {
      await apiFetch(`/api/admin/ops/tasks/${encodeURIComponent(task.id)}/approve`, {
        method: 'POST',
        body: JSON.stringify({ approved }),
      });
      message.success(approved ? '脚本已人工批准启用，现可执行与定时调度' : '已撤销脚本批准');
      await loadOverview();
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      message.error(`操作失败: ${msg}`);
    } finally {
      setApprovingId(null);
    }
  };

  const handleRunTask = async (task: OpsTaskConfig) => {
    setRunningId(task.id);
    try {
      const res = await apiFetch<{ ok: boolean; report: OpsReportRecord }>(
        `/api/admin/ops/tasks/${encodeURIComponent(task.id)}/run`,
        { method: 'POST', body: JSON.stringify({}) }
      );
      message.success(`任务「${task.name}」执行完成（状态: ${res.report.status}）`);
      await loadOverview();
      setDetailReport(res.report);
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      message.error(`执行失败: ${msg}`);
    } finally {
      setRunningId(null);
    }
  };

  const handleDeleteReport = async (id: number) => {
    try {
      await apiFetch(`/api/admin/ops/reports/${id}`, { method: 'DELETE' });
      message.success('已删除报告');
      if (detailReport?.id === id) setDetailReport(null);
      await loadOverview();
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      message.error(`删除失败: ${msg}`);
    }
  };

  const handleSaveNotify = async () => {
    setSavingNotify(true);
    try {
      await apiFetch('/api/admin/ops/notify', {
        method: 'PUT',
        body: JSON.stringify({
          smtp: {
            enabled: smtpForm.enabled,
            host: smtpForm.host,
            port: smtpForm.port,
            username: smtpForm.username,
            password: smtpForm.password,
            from_email: smtpForm.from_email,
            default_to: smtpForm.default_to,
            use_starttls: smtpForm.use_starttls,
          },
          webhook_url: webhookUrl,
        }),
      });
      message.success('通知与邮件配置已保存');
      await loadOverview();
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      message.error(`保存失败: ${msg}`);
    } finally {
      setSavingNotify(false);
    }
  };

  const handleTestNotify = async (channel: 'email' | 'webhook') => {
    setTestingChannel(channel);
    try {
      await apiFetch('/api/admin/ops/notify/test', {
        method: 'POST',
        body: JSON.stringify({
          channel,
          to_email: channel === 'email' ? smtpForm.default_to : undefined,
        }),
      });
      message.success(channel === 'email' ? '测试邮件已发送，请查收收件箱' : '测试 Webhook 已推送');
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      message.error(`测试发送失败: ${msg}`);
    } finally {
      setTestingChannel(null);
    }
  };

  const tasks = overview?.tasks || [];
  const reports = overview?.reports || [];

  const filteredReports = useMemo(() => {
    if (reportTaskFilter === 'all') return reports;
    return reports.filter((r) => r.task_id === reportTaskFilter);
  }, [reports, reportTaskFilter]);

  const taskColumns: ColumnsType<OpsTaskConfig> = [
    {
      title: '任务名称',
      dataIndex: 'name',
      key: 'name',
      render: (_, t) => (
        <div>
          <Space size={6}>
            <Text strong>{t.name}</Text>
            {!t.enabled && <Tag>已禁用</Tag>}
          </Space>
          {t.description && (
            <div className="mb-text-xs mb-muted">{t.description}</div>
          )}
        </div>
      ),
    },
    {
      title: '执行模式',
      key: 'kind',
      width: 190,
      render: (_, t) => (
        <Space direction="vertical" size={2}>
          {t.kind === 'prompt_analysis' ? (
            <Tag icon={<RobotOutlined />} color="purple">
              AI 提示词分析
            </Tag>
          ) : (
            <Tag icon={<CodeOutlined />} color="geekblue">
              AI 审批脚本 ({t.script_lang || 'powershell'})
            </Tag>
          )}
          {t.kind === 'approved_script' &&
            (t.script_approved ? (
              <Tag icon={<CheckCircleOutlined />} color="success">
                已人工批准
              </Tag>
            ) : (
              <Tag icon={<SafetyCertificateOutlined />} color="warning">
                待人工审批
              </Tag>
            ))}
        </Space>
      ),
    },
    {
      title: '作用范围',
      dataIndex: 'scope',
      key: 'scope',
      width: 150,
      render: (scope: string) =>
        scope ? <Tag>{scope}</Tag> : <Text type="secondary">全局主机</Text>,
    },
    {
      title: '定时调度',
      key: 'schedule',
      width: 130,
      render: (_, t) => (
        <Space size={4}>
          <ClockCircleOutlined className="mb-tertiary" />
          <span className="mb-text-xs">{scheduleLabel(t)}</span>
        </Space>
      ),
    },
    {
      title: '最近执行',
      key: 'last',
      width: 150,
      render: (_, t) => (
        <div>
          {statusBadge(t.last_status)}
          {t.last_run_at && (
            <div className="mb-text-xs mb-tertiary">
              {t.last_run_at.replace('T', ' ').slice(0, 19)}
            </div>
          )}
        </div>
      ),
    },
    {
      title: '操作',
      key: 'actions',
      width: 290,
      render: (_, t) => (
        <Space size={4} wrap>
          <Tooltip
            title={
              t.kind === 'approved_script' && !t.script_approved
                ? '脚本任务需先审核并批准才能执行'
                : '立即执行一次并生成报告'
            }
          >
            <Button
              size="small"
              icon={<PlayCircleOutlined />}
              loading={runningId === t.id}
              disabled={t.kind === 'approved_script' && !t.script_approved}
              onClick={() => handleRunTask(t)}
            >
              执行
            </Button>
          </Tooltip>
          {t.kind === 'approved_script' && (
            <Button
              size="small"
              icon={<SafetyCertificateOutlined />}
              onClick={() => setReviewTask(t)}
            >
              脚本/审批
            </Button>
          )}
          <Button size="small" icon={<EditOutlined />} onClick={() => openEditModal(t)} />
          <Popconfirm
            title={`确认删除运维任务「${t.name}」？`}
            okText="删除"
            cancelText="取消"
            okButtonProps={{ danger: true }}
            onConfirm={() => handleDeleteTask(t.id)}
          >
            <Button size="small" danger icon={<DeleteOutlined />} />
          </Popconfirm>
        </Space>
      ),
    },
  ];

  const reportColumns: ColumnsType<OpsReportRecord> = [
    {
      title: '时间',
      dataIndex: 'created_at',
      key: 'created_at',
      width: 165,
      render: (v: string) => <span className="mb-text-xs mb-tabular">{(v || '').replace('T', ' ').slice(0, 19)}</span>,
    },
    {
      title: '任务',
      key: 'task',
      width: 180,
      render: (_, r) => (
        <div>
          <Text strong>{r.task_name}</Text>
          <div className="mb-text-xs mb-tertiary">
            {r.scope || '全局'} · {r.trigger_source}
          </div>
        </div>
      ),
    },
    {
      title: '风险 / 状态',
      key: 'risk',
      width: 135,
      render: (_, r) => (
        <Space size={4}>
          {severityTag(r.risk_level)}
          {statusBadge(r.status)}
        </Space>
      ),
    },
    {
      title: '巡检摘要',
      dataIndex: 'summary',
      key: 'summary',
      ellipsis: true,
    },
    {
      title: '明细 / 通知',
      key: 'meta',
      width: 130,
      render: (_, r) => (
        <Space size={4}>
          <Tag>{r.rows?.length || 0} 条</Tag>
          {r.notified_email && (
            <Tooltip title="已发邮件">
              <MailOutlined className="mb-success" />
            </Tooltip>
          )}
          {r.notified_webhook && (
            <Tooltip title="已推 Webhook">
              <BellOutlined className="mb-accent" />
            </Tooltip>
          )}
        </Space>
      ),
    },
    {
      title: '操作',
      key: 'actions',
      width: 130,
      render: (_, r) => (
        <Space size={4}>
          <Button size="small" icon={<EyeOutlined />} onClick={() => setDetailReport(r)}>
            详情
          </Button>
          <Popconfirm
            title="确认删除这条运维报告？"
            okText="删除"
            cancelText="取消"
            okButtonProps={{ danger: true }}
            onConfirm={() => handleDeleteReport(r.id)}
          >
            <Button size="small" danger icon={<DeleteOutlined />} />
          </Popconfirm>
        </Space>
      ),
    },
  ];

  const rowColumns: ColumnsType<OpsReportRow> = [
    { title: '类别', dataIndex: 'category', key: 'category', width: 120 },
    { title: '目标', dataIndex: 'target', key: 'target', width: 160 },
    {
      title: '级别',
      dataIndex: 'severity',
      key: 'severity',
      width: 85,
      render: (s: string) => severityTag(s),
    },
    { title: '数量', dataIndex: 'count', key: 'count', width: 80 },
    { title: '详情', dataIndex: 'detail', key: 'detail' },
    { title: '处置建议', dataIndex: 'recommendation', key: 'recommendation' },
  ];

  const filteredTasks = useMemo(() => {
    const q = taskSearch.trim().toLowerCase();
    return tasks.filter((t) => {
      if (taskFilterChip === 'enabled' && !t.enabled) return false;
      if (taskFilterChip === 'prompt' && t.kind !== 'prompt_analysis') return false;
      if (taskFilterChip === 'script' && t.kind !== 'approved_script') return false;
      if (taskFilterChip === 'pending_approval' && !(t.kind === 'approved_script' && !t.script_approved)) {
        return false;
      }
      if (!q) return true;
      return (
        t.name.toLowerCase().includes(q) ||
        (t.description || '').toLowerCase().includes(q) ||
        (t.scope || '').toLowerCase().includes(q)
      );
    });
  }, [tasks, taskSearch, taskFilterChip]);

  const enabledTaskCount = useMemo(() => tasks.filter((t) => t.enabled).length, [tasks]);
  const approvedScriptCount = useMemo(
    () => tasks.filter((t) => t.kind === 'approved_script' && t.script_approved).length,
    [tasks]
  );
  const displayedReports = useMemo(() => {
    const q = reportSearch.trim().toLowerCase();
    return filteredReports.filter((r) => {
      if (reportRiskChip === 'high' && r.risk_level !== 'high' && r.risk_level !== 'critical') {
        return false;
      }
      if (reportRiskChip === 'medium' && r.risk_level !== 'medium' && r.risk_level !== 'warning') {
        return false;
      }
      if (reportRiskChip === 'ok' && r.status !== 'ok') return false;
      if (reportRiskChip === 'error' && r.status === 'ok') return false;
      if (!q) return true;
      return (
        (r.task_name || '').toLowerCase().includes(q) ||
        (r.summary || '').toLowerCase().includes(q) ||
        (r.scope || '').toLowerCase().includes(q)
      );
    });
  }, [filteredReports, reportSearch, reportRiskChip]);

  const highRiskReportCount = useMemo(
    () => reports.filter((r) => r.risk_level === 'high' || r.risk_level === 'critical').length,
    [reports]
  );

  return (
    <div className="mb-stack-16">
      <PageHeader
        title="运维工具箱"
        description="定时巡检主机与项目日志，支持 AI 提示词分析与人工审批脚本双模式，自动渲染 HTML 邮件或 Webhook 告警。"
        actions={
          <>
            <Button size="small" icon={<ReloadOutlined />} loading={loading} onClick={() => void loadOverview()}>
              刷新
            </Button>
            <Button size="small" type="primary" icon={<PlusOutlined />} onClick={() => openCreateModal()}>
              新建运维任务
            </Button>
          </>
        }
      />

      <div className={wbStyles.telemetryStrip}>
        <div className={wbStyles.telemetryLeft}>
          <div className={wbStyles.statusHero}>
            <StatusDot status={overview?.plugin_enabled !== false ? 'ok' : 'idle'} />
            <span>{overview?.plugin_enabled !== false ? '调度器就绪' : '插件已停用'}</span>
          </div>
          <MetricRow>
            <MetricInline label="已启用任务" value={`${enabledTaskCount}/${tasks.length}`} />
            <MetricInline label="已审批脚本" value={approvedScriptCount} />
            <MetricInline label="执行报告" value={reports.length} />
            <MetricInline label="高危告警" value={highRiskReportCount} />
          </MetricRow>
        </div>
      </div>

      {overview && !overview.plugin_enabled && (
        <Alert
          type="warning"
          showIcon
          message="运维工具箱插件当前处于禁用状态"
          description="请前往「插件管理」启用运维工具箱后，定时调度器与 MCP 工具（ops_task_list / ops_task_run / ops_report_list）才会生效。"
        />
      )}

      {overview && !overview.magpie_enabled && (
        <MagpieRequiredBanner
          featureName="AI 提示词分析与 AI 生成脚本"
          description="AI 提示词分析与 AI 生成脚本需要开启「Magpie 网关」；纯手工填写的审批脚本仍可正常审批并执行。点击右侧按钮可一键开启并持久化。"
          onEnabled={loadOverview}
        />
      )}

      <Card size="small">
        <Tabs
          activeKey={activeTab}
          onChange={setActiveTab}
          tabBarExtraContent={
            <Space>
              <Button icon={<ReloadOutlined />} loading={loading} onClick={() => void loadOverview()}>
                刷新
              </Button>
              {activeTab === 'tasks' && (
                <Button type="primary" icon={<PlusOutlined />} onClick={() => openCreateModal()}>
                  新建运维任务
                </Button>
              )}
            </Space>
          }
          items={[
            {
              key: 'tasks',
              label: (
                <span>
                  <ThunderboltOutlined /> 运维任务 ({tasks.length})
                </span>
              ),
              children: (
                <div className="mb-stack-12">
                  <div className={styles.subtleToolbar}>
                    <span className="mb-text-xs mb-muted">快速套用预设模板：</span>
                    {PRESET_TEMPLATES.map((tpl) => (
                      <Button
                        key={tpl.key}
                        size="small"
                        onClick={() => openCreateModal(tpl.preset)}
                      >
                        + {tpl.label}
                      </Button>
                    ))}
                  </div>

                  <FilterBar
                    searchValue={taskSearch}
                    searchPlaceholder="搜索任务名称、描述或作用范围…"
                    onSearchChange={setTaskSearch}
                    chips={[
                      { key: 'all', label: '全部', count: tasks.length },
                      { key: 'enabled', label: '已启用', count: enabledTaskCount },
                      {
                        key: 'prompt',
                        label: 'AI 分析',
                        count: tasks.filter((t) => t.kind === 'prompt_analysis').length,
                      },
                      {
                        key: 'script',
                        label: '审批脚本',
                        count: tasks.filter((t) => t.kind === 'approved_script').length,
                      },
                      {
                        key: 'pending_approval',
                        label: '待审批',
                        count: tasks.filter((t) => t.kind === 'approved_script' && !t.script_approved).length,
                      },
                    ]}
                    activeChip={taskFilterChip}
                    onChipChange={(k) =>
                      setTaskFilterChip(
                        k as 'all' | 'enabled' | 'prompt' | 'script' | 'pending_approval'
                      )
                    }
                    hasActiveFilter={taskFilterChip !== 'all' || Boolean(taskSearch.trim())}
                    onClear={() => {
                      setTaskFilterChip('all');
                      setTaskSearch('');
                    }}
                    resultCount={filteredTasks.length}
                    resultUnit="个任务"
                  />

                  <Table
                    rowKey="id"
                    size="small"
                    loading={loading}
                    dataSource={filteredTasks}
                    columns={taskColumns}
                    pagination={{ pageSize: 10, hideOnSinglePage: true }}
                    locale={{
                      emptyText: (
                        <EmptyState
                          title={tasks.length === 0 ? '暂无运维任务' : '没有匹配的运维任务'}
                          description={
                            tasks.length === 0
                              ? '点击上方「新建运维任务」或预设模板快速创建。'
                              : '试试清空筛选条件或调整搜索关键词。'
                          }
                        />
                      ),
                    }}
                  />
                </div>
              ),
            },
            {
              key: 'reports',
              label: (
                <span>
                  <FileTextOutlined /> 执行报告 ({reports.length})
                </span>
              ),
              children: (
                <div className="mb-stack-12">
                  <FilterBar
                    searchValue={reportSearch}
                    searchPlaceholder="搜索报告任务名、摘要或范围…"
                    onSearchChange={setReportSearch}
                    chips={[
                      { key: 'all', label: '全部', count: filteredReports.length },
                      {
                        key: 'high',
                        label: '高危',
                        count: filteredReports.filter(
                          (r) => r.risk_level === 'high' || r.risk_level === 'critical'
                        ).length,
                      },
                      {
                        key: 'medium',
                        label: '中危',
                        count: filteredReports.filter(
                          (r) => r.risk_level === 'medium' || r.risk_level === 'warning'
                        ).length,
                      },
                      {
                        key: 'ok',
                        label: '成功',
                        count: filteredReports.filter((r) => r.status === 'ok').length,
                      },
                      {
                        key: 'error',
                        label: '失败',
                        count: filteredReports.filter((r) => r.status !== 'ok').length,
                      },
                    ]}
                    activeChip={reportRiskChip}
                    onChipChange={(k) =>
                      setReportRiskChip(k as 'all' | 'high' | 'medium' | 'ok' | 'error')
                    }
                    hasActiveFilter={
                      reportRiskChip !== 'all' ||
                      Boolean(reportSearch.trim()) ||
                      reportTaskFilter !== 'all'
                    }
                    onClear={() => {
                      setReportRiskChip('all');
                      setReportSearch('');
                      setReportTaskFilter('all');
                    }}
                    resultCount={displayedReports.length}
                    resultUnit="份报告"
                    extra={
                      <Select
                        size="small"
                        className={styles.w240}
                        value={reportTaskFilter}
                        onChange={setReportTaskFilter}
                        options={[
                          { value: 'all', label: '全部任务' },
                          ...tasks.map((t) => ({ value: t.id, label: t.name })),
                        ]}
                      />
                    }
                  />
                  <Table
                    rowKey="id"
                    size="small"
                    loading={loading}
                    dataSource={displayedReports}
                    columns={reportColumns}
                    pagination={{ pageSize: 15 }}
                    locale={{
                      emptyText: (
                        <EmptyState
                          title="暂无匹配的执行报告"
                          description="运行运维任务后会自动生成结构化巡检报告。"
                        />
                      ),
                    }}
                  />
                </div>
              ),
            },
            {
              key: 'notify',
              label: (
                <span>
                  <MailOutlined /> 通知与邮件对接
                </span>
              ),
              children: (
                <OpsNotifyTab
                  smtpForm={smtpForm}
                  setSmtpForm={setSmtpForm}
                  webhookUrl={webhookUrl}
                  setWebhookUrl={setWebhookUrl}
                  setNotifyDirty={setNotifyDirty}
                  savingNotify={savingNotify}
                  testingChannel={testingChannel}
                  onSaveNotify={() => void handleSaveNotify()}
                  onTestNotify={(ch) => void handleTestNotify(ch)}
                />
              ),
            },
          ]}
        />
      </Card>

      <OpsTaskFormModal
        open={taskModalOpen}
        editingTaskId={editingTaskId}
        taskForm={taskForm}
        setTaskForm={setTaskForm}
        savingTask={savingTask}
        defaultModel={overview?.magpie_default_model}
        onCancel={() => setTaskModalOpen(false)}
        onSave={() => void handleSaveTask()}
      />

      <OpsScriptReviewModal
        task={reviewTask}
        generatingId={generatingId}
        approvingId={approvingId}
        onClose={() => setReviewTask(null)}
        onGenerateScript={() => {
          if (reviewTask) void handleGenerateScript(reviewTask);
        }}
        onApproveScript={(approve) => {
          if (reviewTask) void handleApproveScript(reviewTask, approve);
        }}
      />

      <OpsReportDetailDrawer
        report={detailReport}
        onClose={() => setDetailReport(null)}
        rowColumns={rowColumns}
        renderSeverityTag={severityTag}
        renderStatusBadge={statusBadge}
      />

      <StickySaveBar
        open={activeTab === 'notify' && notifyDirty}
        saving={savingNotify}
        summary="通知与邮件配置有未保存的更改"
        onSave={() => void handleSaveNotify()}
        onDiscard={() => void loadOverview()}
      />
    </div>
  );
}
