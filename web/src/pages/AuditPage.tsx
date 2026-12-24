import { Button, Pagination, Segmented, Select, Tooltip } from 'antd';
import {
  DeleteOutlined,
  DownloadOutlined,
  MessageOutlined,
  ReloadOutlined,
  StopOutlined,
  UnorderedListOutlined,
} from '@ant-design/icons';
import {
  ActionMenu,
  Banner,
  EmptyState,
  FilterBar,
  PageHeader,
  RelativeTime,
  StatusDot,
} from '../components/ui';
import { useListKeyboardNav } from '../utils/useListKeyboardNav';
import { ActivityTimeline } from './audit/ActivityTimeline';
import { AgentLogsTimeline } from './audit/AgentLogsTimeline';
import { AuditDetailDrawer } from './audit/AuditDetailDrawer';
import { InflightRequestsBox } from './audit/InflightRequestsBox';
import { SnapshotDiffDrawer } from './audit/SnapshotDiffDrawer';
import {
  AUDIT_CHIPS,
  ChipFilter,
  StatusFilter,
  TimeRange,
  useAuditController,
} from './audit/useAuditController';
import styles from './audit/audit.module.css';

export function AuditPage() {
  const ctrl = useAuditController();
  const kbdNav = useListKeyboardNav({
    items: ctrl.pagedEntries,
    enabled: ctrl.viewTab === 'activity' && !ctrl.detailAudit && !ctrl.diffOpen,
    onOpen: (entry) => {
      if (entry.kind === 'audit') {
        ctrl.setDetailAudit(entry.record);
      } else if (entry.items[0]) {
        void ctrl.handleOpenDiff(entry.items[0].id);
      }
    },
  });
  const selectedEntryKey =
    kbdNav.activeIndex >= 0 ? ctrl.pagedEntries[kbdNav.activeIndex]?.key ?? null : null;

  return (
    <div className="mb-stack-16">
      <PageHeader
        title="活动记录"
        description={
          <span className="mb-row-wrap mb-tabular">
            <span>成功率 {ctrl.stats.rate}%</span>
            <span>·</span>
            <span>平均耗时 {ctrl.stats.avgMs} ms</span>
            <span>·</span>
            <span>可撤销 {ctrl.stats.undoable} 处改动</span>
            <span>·</span>
            <StatusDot
              status={ctrl.wsConnected ? 'ok' : 'idle'}
              label={ctrl.wsConnected ? '实时同步中' : '自动同步'}
              muted
            />
          </span>
        }
        actions={
          <>
            <Segmented
              size="small"
              value={ctrl.viewTab}
              onChange={(v) => {
                const next = v as 'activity' | 'conversations';
                ctrl.setViewTab(next);
                ctrl.syncUrlParams({ tab: next, page: 1 });
              }}
              options={[
                { label: '工具活动', value: 'activity', icon: <UnorderedListOutlined /> },
                { label: '远端对话', value: 'conversations', icon: <MessageOutlined /> },
              ]}
            />
            <Tooltip title="立即刷新">
              <Button
                icon={<ReloadOutlined />}
                loading={ctrl.loading}
                onClick={() => void ctrl.loadAll()}
              />
            </Tooltip>
            <ActionMenu
              size="middle"
              ariaLabel="导出与清理操作"
              items={[
                {
                  key: 'export_csv',
                  icon: <DownloadOutlined />,
                  label: '导出审计日志 (CSV)',
                  onClick: () => void ctrl.downloadServerExport('csv'),
                },
                {
                  key: 'export_jsonl',
                  icon: <DownloadOutlined />,
                  label: '导出审计日志 (JSONL / SIEM)',
                  onClick: () => void ctrl.downloadServerExport('jsonl'),
                },
                {
                  key: 'export',
                  icon: <DownloadOutlined />,
                  label: '导出当前页 (JSON)',
                  onClick: ctrl.exportJson,
                },
                {
                  key: 'purge',
                  icon: <DeleteOutlined />,
                  label: '清理旧记录',
                  danger: true,
                  onClick: ctrl.openPurgeModal,
                },
              ]}
            />
          </>
        }
      />

      {ctrl.viewTab === 'conversations' ? (
        <AgentLogsTimeline />
      ) : (
        <>
          <InflightRequestsBox />

          {ctrl.runningProcs.length > 0 && (
            <div className={styles.procBox}>
              <div className="mb-text-sm mb-fw-600">
                运行中的后台程序 ({ctrl.runningProcs.length})
              </div>
              {ctrl.runningProcs.map((p) => (
                <div key={p.id} className={styles.procRow}>
                  <div className="mb-row-wrap">
                    <StatusDot status="ok" label="运行中" muted />
                    <span className="mb-text-sm mb-fw-500">{p.workspace}</span>
                    <code className="mb-mono mb-text-xs mb-muted">{p.command}</code>
                    <RelativeTime value={p.started_at} />
                  </div>
                  <Button
                    size="small"
                    danger
                    icon={<StopOutlined />}
                    onClick={() => void ctrl.handleStopProc(p.id)}
                  >
                    停止
                  </Button>
                </div>
              ))}
            </div>
          )}

          <FilterBar
            searchValue={ctrl.keywordInput}
            searchPlaceholder="搜索文件名、工具名、命令或报错…"
            onSearchChange={(v) => {
              ctrl.setKeywordInput(v);
              ctrl.setPage(1);
            }}
            chips={AUDIT_CHIPS.map((c) => ({
              key: c.key,
              label: c.label,
              count: ctrl.chipCounts[c.key],
            }))}
            activeChip={ctrl.chip}
            onChipChange={(k) => {
              const next = k as ChipFilter;
              ctrl.setChip(next);
              ctrl.setPage(1);
              ctrl.syncUrlParams({ filter: next, page: 1 });
            }}
            filters={
              <>
                <Select
                  showSearch
                  optionFilterProp="label"
                  popupMatchSelectWidth={false}
                  allowClear
                  className={styles.filterSelect}
                  value={ctrl.connFilter || undefined}
                  onChange={(v) => {
                    const next = v || '';
                    ctrl.setConnFilter(next);
                    ctrl.setPage(1);
                    ctrl.syncUrlParams({ conn: next, page: 1 });
                  }}
                  placeholder="全部连接"
                  options={ctrl.connections.map((c) => ({ value: c, label: c }))}
                />
                <Select
                  showSearch
                  optionFilterProp="label"
                  popupMatchSelectWidth={false}
                  allowClear
                  className={styles.filterSelect}
                  value={ctrl.folderFilter || undefined}
                  onChange={(v) => {
                    const next = v || '';
                    ctrl.setFolderFilter(next);
                    ctrl.setPage(1);
                    ctrl.syncUrlParams({ folder: next, page: 1 });
                  }}
                  placeholder="全部项目"
                  options={ctrl.folders.map((f) => ({ value: f, label: f }))}
                />
                <Select
                  popupMatchSelectWidth={false}
                  allowClear
                  className={styles.filterSelect}
                  value={ctrl.statusFilter || undefined}
                  onChange={(v) => {
                    const next = (v || '') as StatusFilter;
                    ctrl.setStatusFilter(next);
                    ctrl.setPage(1);
                    ctrl.syncUrlParams({ outcome: next, page: 1 });
                  }}
                  placeholder="全部状态"
                  options={[
                    { value: 'ok', label: '执行成功' },
                    { value: 'blocked', label: '已被拦下' },
                    { value: 'error', label: '执行报错' },
                  ]}
                />
                <Select
                  popupMatchSelectWidth={false}
                  allowClear
                  className={styles.filterSelect}
                  value={ctrl.timeRange || undefined}
                  onChange={(v) => {
                    const next = (v || '') as TimeRange;
                    ctrl.setTimeRange(next);
                    ctrl.setPage(1);
                    ctrl.syncUrlParams({ time: next, page: 1 });
                  }}
                  placeholder="全部时间"
                  options={[
                    { value: '1h', label: '近 1 小时' },
                    { value: '24h', label: '近 24 小时' },
                    { value: '7d', label: '近 7 天' },
                    { value: '30d', label: '近 30 天' },
                  ]}
                />
              </>
            }
            hasActiveFilter={ctrl.hasActiveFilters}
            onClear={ctrl.handleResetFilters}
            resultCount={ctrl.timelineEntries.length}
            resultUnit="条记录"
          />

          {ctrl.pendingLiveAudits.length > 0 && (
            <Banner
              tone="info"
              actions={
                <Button type="link" size="small" onClick={ctrl.handleFlushLiveAudits}>
                  回到第 1 页查看 →
                </Button>
              }
            >
              收到 <strong>{ctrl.pendingLiveAudits.length}</strong> 条新活动（为避免打断翻页已暂存）
            </Banner>
          )}

          <div ref={ctrl.listCardRef} className="mb-surface">
            {ctrl.loadError ? (
              <EmptyState
                error
                title="加载活动记录失败"
                description={ctrl.loadError}
                onRetry={() => void ctrl.loadAll()}
              />
            ) : (
              <>
                <ActivityTimeline
                  entries={ctrl.pagedEntries}
                  loading={ctrl.loading}
                  hasActiveFilters={ctrl.hasActiveFilters}
                  selectedKey={selectedEntryKey}
                  onResetFilters={ctrl.handleResetFilters}
                  onSelectAudit={ctrl.setDetailAudit}
                  onOpenDiff={(id) => void ctrl.handleOpenDiff(id)}
                  onUndoSingle={ctrl.handleUndoSingle}
                  onUndoBatch={ctrl.handleUndoBatch}
                  onRefresh={() => void ctrl.loadAll()}
                />

                {ctrl.timelineEntries.length > 0 && (
                  <div className={styles.paginationBar}>
                    <Pagination
                      current={ctrl.safePage}
                      pageSize={ctrl.pageSize}
                      total={ctrl.timelineEntries.length}
                      pageSizeOptions={['20', '50', '100']}
                      showSizeChanger
                      showQuickJumper={ctrl.timelineEntries.length > ctrl.pageSize * 3}
                      showTotal={(total, range) => `第 ${range[0]}-${range[1]} 条 / 共 ${total} 条`}
                      onChange={(nextPage, nextSize) => {
                        if (nextSize !== ctrl.pageSize) {
                          ctrl.setPageSize(nextSize);
                          ctrl.setPage(1);
                          ctrl.syncUrlParams({ page: 1 });
                        } else {
                          ctrl.setPage(nextPage);
                          ctrl.syncUrlParams({ page: nextPage });
                        }
                        if (nextPage === 1 && ctrl.pendingLiveAudits.length > 0) {
                          ctrl.setAudits((prev) =>
                            [...ctrl.pendingLiveAudits, ...prev].slice(0, 500)
                          );
                          ctrl.setPendingLiveAudits([]);
                        }
                        ctrl.listCardRef.current?.scrollIntoView({
                          behavior: 'smooth',
                          block: 'start',
                        });
                      }}
                    />
                  </div>
                )}
              </>
            )}
          </div>
        </>
      )}

      <AuditDetailDrawer
        record={ctrl.detailAudit}
        onClose={() => ctrl.setDetailAudit(null)}
      />

      <SnapshotDiffDrawer
        open={ctrl.diffOpen}
        loading={ctrl.diffLoading}
        data={ctrl.diffData}
        onClose={() => ctrl.setDiffOpen(false)}
        onRollback={(id) =>
          void ctrl.handleUndoSingle(id, ctrl.diffData?.summary.rel_path || '')
        }
      />
    </div>
  );
}
