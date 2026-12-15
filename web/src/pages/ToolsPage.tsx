import React, { useEffect, useState } from 'react';
import {
  Alert,
  Badge,
  Button,
  Card,
  Col,
  InputNumber,
  Row,
  Select,
  Space,
  Switch,
  Tag,
  Typography,
  message,
} from 'antd';
import { SafetyCertificateOutlined, SaveOutlined } from '@ant-design/icons';
import { PoliciesOverview, PolicyProfile, TokenItem, apiFetch } from '../api';
import { ToolNameBadge } from '../components/ToolNameBadge';

const TOOL_GROUPS: { title: string; risk?: string; tools: { name: string; desc: string }[] }[] = [
  {
    title: '工作空间（只读与发现）',
    tools: [
      { name: 'workspace_list', desc: '列出工作空间名称、别名与项目说明' },
      { name: 'fs_tree', desc: '查看目录树' },
      { name: 'fs_read', desc: '按行号或 tail_lines 读取文件' },
      { name: 'fs_read_batch', desc: '单次批量读取最多 10 个文件' },
      { name: 'fs_read_image', desc: '读取工作空间图片供 AI 直接查看' },
      { name: 'fs_search', desc: '正则全文搜索' },
      { name: 'fs_batch_search', desc: '单次并发执行最多 20 条搜索查询' },
      { name: 'fs_quick_outline', desc: '一次提取最多 40 个文件的行号大纲' },
    ],
  },
  {
    title: '工作空间（写入，自动快照）',
    risk: '写入',
    tools: [
      { name: 'fs_patch', desc: 'Diff 增量修改（EOL 归一化 + 次数校验 + 模糊纠错）' },
      { name: 'fs_write', desc: '新建或覆写文件（含先读后改防护）' },
      { name: 'fs_delete', desc: '删除文件（可回滚）' },
      { name: 'fs_move', desc: '移动或重命名文件/目录（可回滚）' },
      { name: 'fs_apply_edits', desc: '原子批量提交多处修改（共享批次一键回滚 + 验证命令）' },
    ],
  },
  {
    title: '开发环境与系统排查（只读）',
    tools: [
      { name: 'env_runtime', desc: '检测运行时版本' },
      { name: 'env_vars', desc: '读取脱敏环境变量' },
      { name: 'env_ports', desc: '查询本机监听端口' },
      { name: 'sys_overview', desc: 'CPU/内存/磁盘概况' },
      { name: 'sys_processes', desc: '进程列表排序过滤' },
      { name: 'sys_log_tail', desc: '日志文件尾部检索' },
      { name: 'local_http_probe', desc: '本机 127.0.0.1 接口自测' },
      { name: 'net_probe', desc: '原生只读 DNS 与多端口 TCP 连通探测（无需 Shell）' },
    ],
  },
  {
    title: '持久交互式终端（高危）',
    risk: '高危',
    tools: [
      { name: 'term_open', desc: '启动持久 Shell/REPL 会话（保留 cwd/venv）' },
      { name: 'term_send', desc: '向会话发送命令并智能等待增量输出' },
      { name: 'term_close', desc: '关闭会话并强杀整个进程树' },
    ],
  },
  {
    title: '桌面轻量控制（AI 控电脑）',
    risk: '桌面',
    tools: [
      { name: 'desktop_windows', desc: '列出当前桌面可见窗口与进程（只读）' },
      { name: 'desktop_screenshot', desc: '截取主屏幕画面供 AI 查看（只读）' },
      { name: 'desktop_clipboard', desc: '读写系统剪贴板文本' },
      { name: 'desktop_open', desc: '用系统默认程序打开 URL 或授权目录文件' },
    ],
  },
  {
    title: '受控命令与后台进程池（高危）',
    risk: '高危',
    tools: [
      { name: 'shell_exec', desc: '白名单短命令执行' },
      { name: 'proc_start', desc: '启动后台长时服务' },
      { name: 'proc_logs', desc: '读取后台进程日志' },
      { name: 'proc_stop', desc: '停止后台进程' },
    ],
  },
];

const TOTAL_TOOLS = TOOL_GROUPS.reduce((sum, g) => sum + g.tools.length, 0);

const LEVEL_META: Record<string, { color: string; badge: string }> = {
  low: { color: 'green', badge: '低档 · 只读' },
  medium: { color: 'orange', badge: '中档 · 开发' },
  full: { color: 'red', badge: '全档 · 运维' },
};

export const ToolsPage: React.FC = () => {
  const [overview, setOverview] = useState<PoliciesOverview | null>(null);
  const [tokens, setTokens] = useState<TokenItem[]>([]);
  const [activeId, setActiveId] = useState<string>('low');
  const [saving, setSaving] = useState(false);

  const load = async () => {
    try {
      const [polData, tokData] = await Promise.all([
        apiFetch<PoliciesOverview>('/api/admin/policies'),
        apiFetch<TokenItem[]>('/api/admin/tokens'),
      ]);
      setOverview(polData);
      setTokens(tokData);
      if (polData.policies.length > 0 && !polData.policies.some((p) => p.id === activeId)) {
        setActiveId(polData.policies[0].id);
      }
    } catch (e: any) {
      message.error(e.message);
    }
  };

  useEffect(() => {
    load();
  }, []);

  if (!overview) return null;

  const activePolicy = overview.policies.find((p) => p.id === activeId) || overview.policies[0];
  if (!activePolicy) return null;

  const updateActivePolicy = (updater: (p: PolicyProfile) => PolicyProfile) => {
    setOverview({
      ...overview,
      policies: overview.policies.map((p) => (p.id === activePolicy.id ? updater(p) : p)),
    });
  };

  const handleSavePolicy = async () => {
    setSaving(true);
    try {
      await apiFetch(`/api/admin/policies/${encodeURIComponent(activePolicy.id)}`, {
        method: 'PUT',
        body: JSON.stringify({
          name: activePolicy.name,
          description: activePolicy.description,
          enabled_tools: activePolicy.enabled_tools,
          shell_whitelist: activePolicy.shell_whitelist,
          proc_whitelist: activePolicy.proc_whitelist,
        }),
      });
      await apiFetch('/api/admin/limits', {
        method: 'PUT',
        body: JSON.stringify({
          max_output_bytes: overview.max_output_bytes,
          shell_timeout_secs: overview.shell_timeout_secs,
          blocked_command_patterns: overview.blocked_command_patterns || [],
        }),
      });
      message.success(`策略「${activePolicy.name}」与全局限制已保存并实时生效`);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setSaving(false);
    }
  };

  const boundTokens = tokens.filter((t) => !t.revoked && t.policy_id === activePolicy.id);

  return (
    <Space direction="vertical" size="large" style={{ width: '100%' }}>
      <Alert
        type="info"
        showIcon
        icon={<SafetyCertificateOutlined />}
        message="三层权限清晰分工：最终生效 = 右上角全局总闸 ∩ 凭证策略档位 ∩ 工作空间 RO/RW 锁"
        description="① 右上角全局总闸（只读/写入/熔断）是你此刻的物理总电闸，切换实时生效无需 AI 重连；② 凭证策略档位（低/中/全）决定该 AI 账号可用哪些工具；③ 工作空间 RO/RW 锁决定某个具体目录本身允不允许被修改。注意：白名单中包含 python/node 等脚本解释器时等同于具备通用脚本执行能力，请配合高危黑名单与全局只读总闸使用。"
      />

      <Row gutter={16}>
        {overview.policies.map((p) => {
          const meta = LEVEL_META[p.level] || { color: 'blue', badge: p.level };
          const count = tokens.filter((t) => !t.revoked && t.policy_id === p.id).length;
          const enabledCount = Object.values(p.enabled_tools).filter(Boolean).length;
          const isSelected = p.id === activePolicy.id;
          return (
            <Col span={8} key={p.id}>
              <Card
                hoverable
                onClick={() => setActiveId(p.id)}
                style={{
                  borderColor: isSelected ? '#1677ff' : undefined,
                  borderWidth: isSelected ? 2 : 1,
                  background: isSelected ? '#f0f7ff' : '#fff',
                }}
              >
                <Space direction="vertical" size={6} style={{ width: '100%' }}>
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                    <Typography.Text strong style={{ fontSize: 15 }}>
                      {p.name}
                    </Typography.Text>
                    <Tag color={meta.color}>{meta.badge}</Tag>
                  </div>
                  <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                    {p.description}
                  </Typography.Text>
                  <div style={{ display: 'flex', justifyContent: 'space-between', marginTop: 4 }}>
                    <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                      已启用工具：<strong>{enabledCount}</strong> / {TOTAL_TOOLS}
                    </Typography.Text>
                    <Badge
                      count={`已绑定 ${count} 个 Token`}
                      style={{ backgroundColor: count > 0 ? '#1677ff' : '#bfbfbf' }}
                    />
                  </div>
                </Space>
              </Card>
            </Col>
          );
        })}
      </Row>

      <Card
        title={
          <Space>
            <span>当前编辑策略：{activePolicy.name}</span>
            <Tag color={(LEVEL_META[activePolicy.level] || { color: 'blue' }).color}>
              {activePolicy.id}
            </Tag>
            {boundTokens.length > 0 && (
              <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                （关联凭证：{boundTokens.map((t) => t.name).join('、')}）
              </Typography.Text>
            )}
          </Space>
        }
        extra={
          <Button type="primary" icon={<SaveOutlined />} loading={saving} onClick={handleSavePolicy}>
            保存当前档位策略
          </Button>
        }
      >
        <Row gutter={[16, 16]}>
          {TOOL_GROUPS.map((g) => (
            <Col span={12} key={g.title}>
              <Card
                size="small"
                title={
                  <Space>
                    <span>{g.title}</span>
                    {g.risk && (
                      <Tag color={g.risk === '高危' ? 'red' : g.risk === '桌面' ? 'purple' : 'orange'}>
                        {g.risk}
                      </Tag>
                    )}
                  </Space>
                }
              >
                <Space direction="vertical" style={{ width: '100%' }}>
                  {g.tools.map((t) => (
                    <div
                      key={t.name}
                      style={{
                        display: 'flex',
                        justifyContent: 'space-between',
                        alignItems: 'center',
                      }}
                    >
                      <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                        <ToolNameBadge name={t.name} />
                        <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                          {t.desc}
                        </Typography.Text>
                      </div>
                      <Switch
                        checked={!!activePolicy.enabled_tools[t.name]}
                        onChange={(checked) =>
                          updateActivePolicy((p) => ({
                            ...p,
                            enabled_tools: { ...p.enabled_tools, [t.name]: checked },
                          }))
                        }
                      />
                    </div>
                  ))}
                </Space>
              </Card>
            </Col>
          ))}
        </Row>
      </Card>

      <Card title={`命令白名单（${activePolicy.name}）与全局执行限制`}>
        <Space direction="vertical" size="middle" style={{ width: '100%' }}>
          <div>
            <Typography.Text strong>shell_exec 命令白名单（仅当前策略档位生效）：</Typography.Text>
            <Select
              mode="tags"
              style={{ width: '100%', marginTop: 8 }}
              value={activePolicy.shell_whitelist}
              placeholder="留空表示不允许执行任何命令"
              onChange={(vals) =>
                updateActivePolicy((p) => ({ ...p, shell_whitelist: vals }))
              }
            />
          </div>
          <div>
            <Typography.Text strong>proc_start 后台进程命令白名单（仅当前策略档位生效）：</Typography.Text>
            <Select
              mode="tags"
              style={{ width: '100%', marginTop: 8 }}
              value={activePolicy.proc_whitelist}
              placeholder="留空表示不允许启动任何后台进程"
              onChange={(vals) =>
                updateActivePolicy((p) => ({ ...p, proc_whitelist: vals }))
              }
            />
          </div>
          <div>
            <Typography.Text strong>
              高危命令全局黑名单（最高优先级，覆盖 shell_exec / proc_start / 持久终端）：
            </Typography.Text>
            <Alert
              type="warning"
              showIcon
              style={{ marginTop: 8, marginBottom: 8 }}
              message="已内置不可绕过的硬拦截规则（参考 Claude Code / Cursor 实践）"
              description="自动拦截 Shell 注入/管道重定向（; && || | > < $(））、毁灭性删除/格式化/关机（rm -rf / Remove-Item / diskpart / shutdown）、提权与编码绕过（sudo / iex / -enc）、高危 Git（push -f / reset --hard / clean -f / branch -D）、危险解释器内联（python -c rmtree / node -e child_process）以及读取 config.toml / SSH 私钥。"
            />
            <Select
              mode="tags"
              style={{ width: '100%' }}
              value={overview.blocked_command_patterns || []}
              placeholder="可追加自定义拦截关键词（忽略大小写），例如：docker rm、kubectl delete、npm publish、DROP TABLE"
              onChange={(vals) => setOverview({ ...overview, blocked_command_patterns: vals })}
            />
          </div>
          <Space size="large">
            <div>
              <Typography.Text strong>全局单次输出截断上限 (Bytes)：</Typography.Text>
              <InputNumber
                min={1024}
                max={524288}
                step={4096}
                value={overview.max_output_bytes}
                onChange={(v) => setOverview({ ...overview, max_output_bytes: v || 32768 })}
                style={{ marginLeft: 8 }}
              />
            </div>
            <div>
              <Typography.Text strong>全局 shell_exec 超时强杀 (秒)：</Typography.Text>
              <InputNumber
                min={1}
                max={300}
                value={overview.shell_timeout_secs}
                onChange={(v) => setOverview({ ...overview, shell_timeout_secs: v || 30 })}
                style={{ marginLeft: 8 }}
              />
            </div>
          </Space>
        </Space>
      </Card>
    </Space>
  );
};
