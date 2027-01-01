import { useState } from 'react';
import { Button, Segmented, Space, Tag, Tooltip } from 'antd';
import {
  ArrowLeftOutlined,
  BarChartOutlined,
  CloudServerOutlined,
  FileTextOutlined,
  FolderOutlined,
  RightOutlined,
  SlidersOutlined,
  SplitCellsOutlined,
  ToolOutlined,
} from '@ant-design/icons';
import { WorkspaceItem } from '../../api';
import { WorkspaceFileTree } from './WorkspaceFileTree';
import styles from '../devPages.module.css';

export type ToolboxModeView = 'agent' | 'ask' | 'single' | 'compare';

export interface ChatToolsPanelProps {
  mode: 'ask' | 'agent';
  compareMode?: boolean;
  supportsAskAgentMode?: boolean;
  supportsCompareView?: boolean;
  supportsMcpToolsPanel?: boolean;
  onChangeModeView?: (next: ToolboxModeView) => void;
  workspaceObj?: WorkspaceItem;
  mentionFiles: string[];
  mentionTasks: string[];
  onToggleFile?: (path: string) => void;
  onRemoveFile: (path: string) => void;
  onRemoveTask: (taskId: string) => void;
  onClearMentions: () => void;
  toolCallCounts: Record<string, number>;
  sessionStats: {
    totalTokens: number;
    totalCost: number;
    avgHitRate: number | null;
  };
  cliProviders: {
    id: string;
    bin: string;
    label: string;
    installed: boolean;
    path?: string | null;
    login_command: string;
  }[];
  onNavigate: (page: string, params?: Record<string, string>) => void;
}

const TOOL_LABELS: Record<string, { label: string; gated?: boolean }> = {
  fs_tree: { label: '目录树' },
  fs_read: { label: '读文件' },
  fs_search: { label: '代码搜索' },
  task_list: { label: '读任务' },
  sys_overview: { label: '系统状态' },
  fs_patch: { label: '局部修改', gated: true },
  fs_write: { label: '写入文件', gated: true },
  shell_exec: { label: '执行命令', gated: true },
};

function fmtTokens(n: number): string {
  if (!n || n <= 0) return '0';
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return String(n);
}

export function ChatToolsPanel({
  mode,
  compareMode = false,
  supportsAskAgentMode = true,
  supportsCompareView = true,
  supportsMcpToolsPanel = true,
  onChangeModeView,
  workspaceObj,
  mentionFiles,
  mentionTasks,
  onToggleFile,
  onRemoveFile,
  onRemoveTask,
  onClearMentions,
  toolCallCounts,
  sessionStats,
  cliProviders,
  onNavigate,
}: ChatToolsPanelProps) {
  // File tree stays unmounted by default to avoid fetching/holding tree DOM in memory.
  // Clicking the entry switches to an exclusive file-tree-only view; going back unmounts it.
  const [view, setView] = useState<'overview' | 'files'>('overview');

  const canBrowseFiles = Boolean(supportsMcpToolsPanel && onToggleFile);

  if (view === 'files' && canBrowseFiles && onToggleFile) {
    return (
      <div className={styles.toolboxExclusiveWrap}>
        <div className={styles.toolboxExclusiveHeader}>
          <Button
            size="small"
            type="text"
            icon={<ArrowLeftOutlined />}
            onClick={() => setView('overview')}
          >
            返回
          </Button>
          <span className={styles.toolboxExclusiveTitle}>
            <FolderOutlined className="mb-accent" />
            <span className="mb-truncate">{workspaceObj?.name || '项目文件树'}</span>
          </span>
          {mentionFiles.length > 0 ? (
            <Space size={4}>
              <Tag color="geekblue" className={styles.m0}>
                已选 {mentionFiles.length}
              </Tag>
              <Button type="link" size="small" className={styles.p0} onClick={onClearMentions}>
                清空
              </Button>
            </Space>
          ) : (
            <span className="mb-text-xs mb-tertiary">点选挂载</span>
          )}
        </div>

        <div className={styles.toolboxExclusiveBody}>
          <WorkspaceFileTree
            workspace={workspaceObj?.name || ''}
            selectedFiles={mentionFiles}
            onToggleFile={onToggleFile}
          />
        </div>
      </div>
    );
  }

  const hasMentions = mentionFiles.length > 0 || mentionTasks.length > 0;
  const showModeSection = Boolean(onChangeModeView && (supportsAskAgentMode || supportsCompareView));
  const executedTools = Object.entries(toolCallCounts).filter(([, count]) => count > 0);
  const installedClis = cliProviders.filter((cli) => cli.installed);

  const modeValue: ToolboxModeView = compareMode
    ? 'compare'
    : supportsAskAgentMode
      ? mode
      : 'single';

  const modeDesc =
    modeValue === 'compare'
      ? '同时问 2~4 个模型并排对比回答，择优继续。'
      : modeValue === 'ask'
        ? '仅聊天和讨论方案，不会改动本机项目文件。'
        : modeValue === 'single'
          ? '单模型免 API 边车连续对话。'
          : '默认模式：允许读改本机项目并执行命令，写操作会先弹窗审批。';

  return (
    <div className="mb-stack-12">
      {/* 1. Core control: Conversation Mode */}
      {showModeSection && (
        <div className={styles.toolboxSection}>
          <div className={styles.toolboxSectionHead}>
            <Space size={6}>
              <SlidersOutlined className="mb-accent" />
              <span className={styles.toolboxSectionTitle}>对话模式</span>
            </Space>
          </div>
          <Segmented
            block
            size="small"
            value={modeValue}
            onChange={(v) => onChangeModeView?.(v as ToolboxModeView)}
            options={[
              ...(supportsAskAgentMode
                ? [
                    { label: '协作执行', value: 'agent' },
                    { label: '纯问答', value: 'ask' },
                  ]
                : [{ label: '单模型', value: 'single' }]),
              ...(supportsCompareView
                ? [
                    {
                      label: (
                        <Space size={4}>
                          <SplitCellsOutlined />
                          <span>对比</span>
                        </Space>
                      ),
                      value: 'compare',
                    },
                  ]
                : []),
            ]}
          />
          <div className="mb-text-xs mb-muted">{modeDesc}</div>
        </div>
      )}

      {/* 2. Lazy-loaded exclusive File Tree entry (zero fetch / zero DOM until clicked) */}
      {canBrowseFiles && (
        <button
          type="button"
          className={styles.toolboxEntryBtn}
          onClick={() => setView('files')}
        >
          <span className={styles.toolboxEntryLeft}>
            <span className={styles.toolboxEntryIcon}>
              <FolderOutlined />
            </span>
            <span className={styles.toolboxEntryText}>
              <span className={styles.toolboxEntryTitle}>项目文件树</span>
              <span className={styles.toolboxEntrySub}>
                {workspaceObj
                  ? `${workspaceObj.name} · ${workspaceObj.permission === 'RW' ? '可修改' : '只读'}`
                  : '点击展开并浏览项目文件'}
              </span>
            </span>
          </span>
          <span className={styles.toolboxEntryRight}>
            {mentionFiles.length > 0 && (
              <Tag color="geekblue" className={styles.m0}>
                已选 {mentionFiles.length}
              </Tag>
            )}
            <RightOutlined className="mb-tertiary" />
          </span>
        </button>
      )}

      {/* 3. Active Context: shown ONLY when files or tasks are actually attached */}
      {supportsMcpToolsPanel && hasMentions && (
        <div className={styles.toolboxSection}>
          <div className={styles.toolboxSectionHead}>
            <Space size={6}>
              <FileTextOutlined className="mb-accent" />
              <span className={styles.toolboxSectionTitle}>
                已挂载上下文 ({mentionFiles.length + mentionTasks.length})
              </span>
            </Space>
            <Button type="link" size="small" className={styles.p0} onClick={onClearMentions}>
              清空
            </Button>
          </div>
          <Space size={4} wrap>
            {mentionFiles.map((f) => (
              <Tag
                key={f}
                closable
                color="geekblue"
                className={`mb-truncate ${styles.m0}`}
                onClose={() => onRemoveFile(f)}
              >
                @{f}
              </Tag>
            ))}
            {mentionTasks.map((t) => (
              <Tag
                key={t}
                closable
                color="purple"
                className={styles.m0}
                onClose={() => onRemoveTask(t)}
              >
                @{t}
              </Tag>
            ))}
          </Space>
        </div>
      )}

      {/* 4. Executed MCP Tools: shown ONLY when tools have actually been invoked in this session */}
      {supportsMcpToolsPanel && executedTools.length > 0 && (
        <div className={styles.toolboxSection}>
          <div className={styles.toolboxSectionHead}>
            <Space size={6}>
              <ToolOutlined className="mb-accent" />
              <span className={styles.toolboxSectionTitle}>本次工具调用</span>
            </Space>
          </div>
          <Space size={4} wrap>
            {executedTools.map(([name, count]) => {
              const meta = TOOL_LABELS[name];
              return (
                <Tooltip key={name} title={`${name} · 本会话调用 ${count} 次`}>
                  <Tag color={meta?.gated ? 'orange' : 'cyan'} className={styles.m0}>
                    {meta?.label || name} ×{count}
                  </Tag>
                </Tooltip>
              );
            })}
          </Space>
        </div>
      )}

      {/* 5. Compact Session Usage & Local CLI strip */}
      <div className={styles.toolboxSection}>
        <div className={styles.toolboxSectionHead}>
          <Space size={6}>
            <BarChartOutlined className="mb-accent" />
            <span className={styles.toolboxSectionTitle}>本次用量</span>
          </Space>
          <Button
            type="link"
            size="small"
            className={styles.p0}
            onClick={() => onNavigate('sessions')}
          >
            明细 →
          </Button>
        </div>

        <div className={styles.toolboxMetricGrid}>
          <div className={styles.toolboxMetricCell}>
            <span className="mb-text-xs mb-tertiary">Token</span>
            <span className="mb-mono mb-fw-600 mb-text">
              {fmtTokens(sessionStats.totalTokens)}
            </span>
          </div>
          <div className={styles.toolboxMetricCell}>
            <span className="mb-text-xs mb-tertiary">缓存命中</span>
            <span className="mb-mono mb-fw-600 mb-text">
              {sessionStats.avgHitRate !== null
                ? `${(sessionStats.avgHitRate * 100).toFixed(1)}%`
                : '—'}
            </span>
          </div>
          {sessionStats.totalCost > 0 && (
            <div className={styles.toolboxMetricCell}>
              <span className="mb-text-xs mb-tertiary">预估费用</span>
              <span className="mb-mono mb-fw-600 mb-text">
                ${sessionStats.totalCost.toFixed(4)}
              </span>
            </div>
          )}
        </div>

        {installedClis.length > 0 && (
          <div className={styles.cliSection}>
            <Space size={4} wrap>
              <span className="mb-text-xs mb-tertiary">本机 CLI：</span>
              {installedClis.map((cli) => (
                <Tooltip key={cli.id} title={`${cli.label} (${cli.path || ''})`}>
                  <Tag color="green" icon={<CloudServerOutlined />} className={styles.m0}>
                    {cli.bin}
                  </Tag>
                </Tooltip>
              ))}
            </Space>
          </div>
        )}
      </div>
    </div>
  );
}
