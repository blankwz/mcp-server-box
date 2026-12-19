import React from 'react';
import { Button, Card, Space, Tag, Tooltip } from 'antd';
import {
  BarChartOutlined,
  BugOutlined,
  CheckSquareOutlined,
  CloudServerOutlined,
  CodeOutlined,
  EditOutlined,
  FileSearchOutlined,
  FileTextOutlined,
  SafetyCertificateOutlined,
  SettingOutlined,
  ThunderboltOutlined,
  ToolOutlined,
} from '@ant-design/icons';
import { WorkspaceItem } from '../../api';

export interface ChatToolsPanelProps {
  mode: 'ask' | 'agent';
  workspaceObj?: WorkspaceItem;
  mentionFiles: string[];
  mentionTasks: string[];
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
  onQuickPrompt: (prompt: string, targetMode: 'ask' | 'agent') => void;
  onOpenInstructions: () => void;
  onNavigate: (page: string, params?: Record<string, string>) => void;
}

const READONLY_TOOLS = [
  { name: 'fs_tree', label: '目录树' },
  { name: 'fs_read', label: '读文件' },
  { name: 'fs_search', label: '代码搜索' },
  { name: 'task_list', label: '读任务' },
  { name: 'sys_overview', label: '系统状态' },
];

const GATED_TOOLS = [
  { name: 'fs_patch', label: '局部修改' },
  { name: 'fs_write', label: '写入文件' },
  { name: 'shell_exec', label: '执行命令' },
];

function fmtTokens(n: number): string {
  if (!n || n <= 0) return '0';
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return String(n);
}

export const ChatToolsPanel: React.FC<ChatToolsPanelProps> = ({
  mode,
  workspaceObj,
  mentionFiles,
  mentionTasks,
  onRemoveFile,
  onRemoveTask,
  onClearMentions,
  toolCallCounts,
  sessionStats,
  cliProviders,
  onQuickPrompt,
  onOpenInstructions,
  onNavigate,
}) => {
  const hasMentions = mentionFiles.length > 0 || mentionTasks.length > 0;

  return (
    <Space direction="vertical" size={12} style={{ width: '100%' }}>
      {/* Card 1: Current Context */}
      <Card
        size="small"
        title={
          <Space size={6}>
            <FileTextOutlined className="text-accent" />
            <span className="text-12 fw-600">当前上下文</span>
          </Space>
        }
        extra={
          hasMentions ? (
            <Button type="link" size="small" style={{ padding: 0, fontSize: 11 }} onClick={onClearMentions}>
              清空
            </Button>
          ) : null
        }
      >
        <Space direction="vertical" size={8} style={{ width: '100%' }}>
          {workspaceObj && (
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <span className="text-12 text-secondary">空间：{workspaceObj.name}</span>
              <Tag color={workspaceObj.permission === 'RW' ? 'orange' : 'green'} style={{ margin: 0, fontSize: 10 }}>
                {workspaceObj.permission === 'RW' ? '可修改' : '只读'}
              </Tag>
            </div>
          )}
          {hasMentions ? (
            <Space size={4} wrap>
              {mentionFiles.map((f) => (
                <Tag
                  key={f}
                  closable
                  color="geekblue"
                  style={{ margin: 0, fontSize: 11, maxWidth: '100%', overflow: 'hidden', textOverflow: 'ellipsis' }}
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
                  style={{ margin: 0, fontSize: 11 }}
                  onClose={() => onRemoveTask(t)}
                >
                  @{t}
                </Tag>
              ))}
            </Space>
          ) : (
            <div className="text-11 text-secondary">
              在左侧树形目录点击文件，或输入 <code className="font-mono">@</code> 挂载文件与任务。
            </div>
          )}
        </Space>
      </Card>

      {/* Card 2: MCP Tools & Safety Gate (Claude Desktop style) */}
      <Card
        size="small"
        title={
          <Space size={6}>
            <ToolOutlined className="text-accent" />
            <span className="text-12 fw-600">功能工具（MCP）</span>
          </Space>
        }
        extra={
          <Tag color={mode === 'agent' ? 'purple' : 'blue'} style={{ margin: 0, fontSize: 10 }}>
            {mode === 'agent' ? 'Agent 已启用' : 'Ask 只读'}
          </Tag>
        }
      >
        <Space direction="vertical" size={8} style={{ width: '100%' }}>
          <div>
            <div className="text-11 text-secondary" style={{ marginBottom: 4 }}>
              只读探索（自动放行）：
            </div>
            <Space size={4} wrap>
              {READONLY_TOOLS.map((t) => {
                const count = toolCallCounts[t.name] || 0;
                return (
                  <Tooltip key={t.name} title={`${t.name}${count > 0 ? ` · 本会话已调用 ${count} 次` : ''}`}>
                    <Tag
                      color={count > 0 ? 'cyan' : undefined}
                      style={{ margin: 0, fontSize: 11, opacity: mode === 'agent' ? 1 : 0.6 }}
                    >
                      {t.label}
                      {count > 0 ? ` ×${count}` : ''}
                    </Tag>
                  </Tooltip>
                );
              })}
            </Space>
          </div>
          <div>
            <div className="text-11 text-secondary" style={{ marginBottom: 4 }}>
              <SafetyCertificateOutlined /> 写操作与命令（审批门拦截）：
            </div>
            <Space size={4} wrap>
              {GATED_TOOLS.map((t) => {
                const count = toolCallCounts[t.name] || 0;
                return (
                  <Tooltip key={t.name} title={`${t.name}（执行前弹窗审批）`}>
                    <Tag
                      color={count > 0 ? 'orange' : undefined}
                      style={{ margin: 0, fontSize: 11, opacity: mode === 'agent' ? 1 : 0.55 }}
                    >
                      {t.label}
                      {count > 0 ? ` ×${count}` : ''}
                    </Tag>
                  </Tooltip>
                );
              })}
            </Space>
          </div>
        </Space>
      </Card>

      {/* Card 3: Quick Action Workflows */}
      <Card
        size="small"
        title={
          <Space size={6}>
            <ThunderboltOutlined className="text-accent" />
            <span className="text-12 fw-600">快捷工作流</span>
          </Space>
        }
      >
        <Space direction="vertical" size={6} style={{ width: '100%' }}>
          <Button
            size="small"
            block
            icon={<FileSearchOutlined />}
            style={{ textAlign: 'left' }}
            onClick={() =>
              onQuickPrompt(
                mentionFiles.length > 0
                  ? '请阅读我挂载的文件，总结它们的核心职责、调用关系和关键逻辑。'
                  : '请先查看当前项目空间的目录结构，帮我梳理核心模块和入口文件。',
                'agent'
              )
            }
          >
            {mentionFiles.length > 0 ? '解读已选文件' : '梳理项目结构'}
          </Button>
          <Button
            size="small"
            block
            icon={<BugOutlined />}
            style={{ textAlign: 'left' }}
            onClick={() =>
              onQuickPrompt(
                mentionFiles.length > 0
                  ? '请审查我挂载的文件，指出潜在 Bug、边界条件或可优化点，暂不直接修改。'
                  : '请检查当前项目中的关键配置与核心逻辑，指出可能存在的风险或优化点。',
                'agent'
              )
            }
          >
            代码审查与排障
          </Button>
          <Button
            size="small"
            block
            icon={<CheckSquareOutlined />}
            style={{ textAlign: 'left' }}
            onClick={() =>
              onQuickPrompt('请列出当前项目空间里待办和进行中的任务，按优先级给出下一步建议。', 'agent')
            }
          >
            查看项目待办任务
          </Button>
          <Button
            size="small"
            block
            icon={<CodeOutlined />}
            style={{ textAlign: 'left' }}
            onClick={() => onOpenInstructions()}
          >
            配置自定义指令
          </Button>
        </Space>
      </Card>

      {/* Card 4: Session Telemetry & Local CLIs */}
      <Card
        size="small"
        title={
          <Space size={6}>
            <BarChartOutlined className="text-accent" />
            <span className="text-12 fw-600">会话用量与环境</span>
          </Space>
        }
        extra={
          <Button
            type="link"
            size="small"
            style={{ padding: 0, fontSize: 11 }}
            onClick={() => onNavigate('sessions')}
          >
            详情 →
          </Button>
        }
      >
        <Space direction="vertical" size={8} style={{ width: '100%' }}>
          <div style={{ display: 'flex', justifyContent: 'space-between' }} className="text-12">
            <span className="text-secondary">累计 Token</span>
            <span className="font-mono fw-600 text-primary">{fmtTokens(sessionStats.totalTokens)}</span>
          </div>
          <div style={{ display: 'flex', justifyContent: 'space-between' }} className="text-12">
            <span className="text-secondary">缓存命中率</span>
            <span className="font-mono fw-600 text-primary">
              {sessionStats.avgHitRate !== null ? `${(sessionStats.avgHitRate * 100).toFixed(1)}%` : '—'}
            </span>
          </div>
          {sessionStats.totalCost > 0 && (
            <div style={{ display: 'flex', justifyContent: 'space-between' }} className="text-12">
              <span className="text-secondary">预估费用</span>
              <span className="font-mono fw-600 text-primary">${sessionStats.totalCost.toFixed(4)}</span>
            </div>
          )}
          {cliProviders.length > 0 && (
            <div style={{ paddingTop: 6, borderTop: '1px solid var(--border-secondary)' }}>
              <div className="text-11 text-secondary" style={{ marginBottom: 4 }}>
                本机 CLI 环境：
              </div>
              <Space size={4} wrap>
                {cliProviders.map((cli) => (
                  <Tooltip
                    key={cli.id}
                    title={
                      cli.installed
                        ? `已安装 ${cli.label} (${cli.path || ''})`
                        : `未检测到 ${cli.bin}`
                    }
                  >
                    <Tag
                      color={cli.installed ? 'green' : 'default'}
                      icon={<CloudServerOutlined />}
                      style={{ margin: 0, fontSize: 10 }}
                    >
                      {cli.bin}
                    </Tag>
                  </Tooltip>
                ))}
              </Space>
            </div>
          )}
          <div style={{ display: 'flex', gap: 6, paddingTop: 4 }}>
            <Button
              size="small"
              icon={<EditOutlined />}
              style={{ flex: 1 }}
              onClick={onOpenInstructions}
            >
              指令
            </Button>
            <Button
              size="small"
              icon={<SettingOutlined />}
              style={{ flex: 1 }}
              onClick={() => onNavigate('settings', { tab: 'magpie' })}
            >
              网关
            </Button>
          </div>
        </Space>
      </Card>
    </Space>
  );
};
