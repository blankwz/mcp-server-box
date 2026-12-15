import React, { useState } from 'react';
import { Button, Card, Col, Row, Space, Tag, Typography } from 'antd';
import {
  CheckCircleFilled,
  CompassOutlined,
  DownOutlined,
  ExclamationCircleFilled,
  UpOutlined,
} from '@ant-design/icons';

interface Props {
  onNavigate?: (page: string) => void;
}

export const OverviewGuideCard: React.FC<Props> = ({ onNavigate }) => {
  const [expanded, setExpanded] = useState(false);

  return (
    <Card
      size="small"
      title={
        <Space size={8} wrap>
          <CompassOutlined style={{ color: '#1677ff' }} />
          <span>一图看懂 mcp-server-box：它是干嘛的、怎么做、优缺点</span>
          <Tag color="blue" style={{ margin: 0 }}>
            新手速览
          </Tag>
        </Space>
      }
      extra={
        <Button
          type="link"
          size="small"
          icon={expanded ? <UpOutlined /> : <DownOutlined />}
          onClick={() => setExpanded((v) => !v)}
        >
          {expanded ? '收起图解' : '展开图解'}
        </Button>
      }
    >
      {/* 一句话说明：这是干嘛的 */}
      <div
        style={{
          background: 'linear-gradient(90deg, #f0f7ff 0%, #f6ffed 100%)',
          border: '1px solid #d6e4ff',
          borderRadius: 8,
          padding: '10px 14px',
          marginBottom: expanded ? 14 : 0,
          display: 'flex',
          flexWrap: 'wrap',
          justifyContent: 'space-between',
          alignItems: 'center',
          gap: 8,
        }}
      >
        <Typography.Text style={{ fontSize: 13 }}>
          <strong>一句话看懂：</strong>
          把你的个人电脑/服务器变成云端 AI（Gemini / Claude Code / Cursor）可远程操控的
          <Typography.Text strong style={{ color: '#1677ff' }}>
            「安全受控工具箱」
          </Typography.Text>
          ——<strong>智能在云端，执行在本地，权限、快照与一键熔断全握在你手里</strong>。
        </Typography.Text>
        <Space size={6} wrap>
          <Tag color="geekblue" style={{ margin: 0 }}>
            单文件 ~7.7MB
          </Tag>
          <Tag color="green" style={{ margin: 0 }}>
            5 层安全护栏
          </Tag>
          <Tag color="purple" style={{ margin: 0 }}>
            28 项工具能力
          </Tag>
        </Space>
      </div>

      {expanded && (
        <Space direction="vertical" size="middle" style={{ width: '100%' }}>
          {/* 泳道图：做了什么 & 怎么做的 */}
          <div
            style={{
              border: '1px solid #f0f0f0',
              borderRadius: 8,
              background: '#fafafa',
              padding: '12px 12px 8px',
              overflowX: 'auto',
            }}
          >
            <div
              style={{
                display: 'flex',
                justifyContent: 'space-between',
                alignItems: 'center',
                marginBottom: 8,
              }}
            >
              <Typography.Text strong style={{ fontSize: 13 }}>
                工作流程泳道图（它做了什么 &amp; 怎么做的）
              </Typography.Text>
              <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                从左到右：发指令 → 加密鉴权 → 5 层安检 → 本地执行 → 自动留档与回传
              </Typography.Text>
            </div>

            <svg
              viewBox="0 0 1040 330"
              style={{ width: '100%', minWidth: 780, height: 'auto', display: 'block' }}
              role="img"
              aria-label="mcp-server-box 四泳道工作流程图"
            >
              <defs>
                <marker
                  id="arrow-blue"
                  viewBox="0 0 10 10"
                  refX="8"
                  refY="5"
                  markerWidth="6"
                  markerHeight="6"
                  orient="auto-start-reverse"
                >
                  <path d="M 0 1 L 10 5 L 0 9 z" fill="#1677ff" />
                </marker>
                <marker
                  id="arrow-green"
                  viewBox="0 0 10 10"
                  refX="8"
                  refY="5"
                  markerWidth="6"
                  markerHeight="6"
                  orient="auto-start-reverse"
                >
                  <path d="M 0 1 L 10 5 L 0 9 z" fill="#52c41a" />
                </marker>
              </defs>

              {/* 泳道 1：你 & 云端 AI */}
              <rect x="4" y="8" width="1032" height="72" rx="8" fill="#f0f5ff" stroke="#adc6ff" />
              <rect x="4" y="8" width="136" height="72" rx="8" fill="#1677ff" />
              <text x="72" y="39" textAnchor="middle" fill="#fff" fontSize="13" fontWeight="700">
                ① 你 &amp; 云端 AI
              </text>
              <text x="72" y="59" textAnchor="middle" fill="#e6f4ff" fontSize="11">
                Gemini / Claude / Cursor
              </text>

              {/* 节点 1 */}
              <rect x="160" y="18" width="215" height="52" rx="7" fill="#fff" stroke="#1677ff" strokeWidth="1.5" />
              <text x="267" y="38" textAnchor="middle" fill="#1f1f1f" fontSize="12" fontWeight="600">
                1. 你用自然语言提需求
              </text>
              <text x="267" y="56" textAnchor="middle" fill="#595959" fontSize="11">
                “看下 gTool 项目 / 改代码 / 截屏”
              </text>

              {/* 节点 6（回传结果） */}
              <rect x="765" y="18" width="250" height="52" rx="7" fill="#f6ffed" stroke="#52c41a" strokeWidth="1.5" />
              <text x="890" y="38" textAnchor="middle" fill="#135200" fontSize="12" fontWeight="600">
                6. AI 收到结果并回复你
              </text>
              <text x="890" y="56" textAnchor="middle" fill="#389e0d" fontSize="11">
                代码内容 / Diff / 屏幕截图 / 终端输出
              </text>

              {/* 泳道 2：公网加密通道 */}
              <rect x="4" y="90" width="1032" height="66" rx="8" fill="#f9f0ff" stroke="#d3adf7" />
              <rect x="4" y="90" width="136" height="66" rx="8" fill="#722ed1" />
              <text x="72" y="119" textAnchor="middle" fill="#fff" fontSize="13" fontWeight="700">
                ② 加密传输层
              </text>
              <text x="72" y="138" textAnchor="middle" fill="#f9f0ff" fontSize="11">
                HTTPS / 反代隧道
              </text>

              {/* 节点 2 */}
              <rect x="245" y="99" width="320" height="48" rx="7" fill="#fff" stroke="#722ed1" strokeWidth="1.5" />
              <text x="405" y="118" textAnchor="middle" fill="#1f1f1f" fontSize="12" fontWeight="600">
                2. OAuth 2.1 授权 + 真实源 IP 透传
              </text>
              <text x="405" y="135" textAnchor="middle" fill="#595959" fontSize="11">
                推荐 zt-tunnel-gui 隧道转发至 127.0.0.1:8787
              </text>

              {/* 泳道 3：mcp-server-box 安全安检与审计 */}
              <rect x="4" y="166" width="1032" height="74" rx="8" fill="#fff7e6" stroke="#ffd591" />
              <rect x="4" y="166" width="136" height="74" rx="8" fill="#fa8c16" />
              <text x="72" y="198" textAnchor="middle" fill="#fff" fontSize="13" fontWeight="700">
                ③ 本工具安全层
              </text>
              <text x="72" y="217" textAnchor="middle" fill="#fff7e6" fontSize="11">
                mcp-server-box 护栏
              </text>

              {/* 节点 3：5层护栏 */}
              <rect x="156" y="176" width="404" height="54" rx="7" fill="#fff" stroke="#fa8c16" strokeWidth="1.5" />
              <text x="358" y="196" textAnchor="middle" fill="#1f1f1f" fontSize="12" fontWeight="600">
                3. 五层安全安检（任一层不通过即拦截）
              </text>
              <text x="358" y="215" textAnchor="middle" fill="#873800" fontSize="10.5">
                紧急熔断 → Token/IP鉴权 → 只读/读写 → 三档策略 → 路径沙箱 &amp; 高危命令拦截
              </text>

              {/* 节点 5：快照与审计 */}
              <rect x="655" y="176" width="360" height="54" rx="7" fill="#fff" stroke="#52c41a" strokeWidth="1.5" />
              <text x="835" y="196" textAnchor="middle" fill="#1f1f1f" fontSize="12" fontWeight="600">
                5. 自动留档（防误改可反悔）
              </text>
              <text x="835" y="215" textAnchor="middle" fill="#595959" fontSize="11">
                改/删/移前自动写入 SQLite 快照（支持 Diff 回滚）+ 审计日志实时推送
              </text>

              {/* 泳道 4：你的电脑资源 */}
              <rect x="4" y="250" width="1032" height="72" rx="8" fill="#f6ffed" stroke="#b7eb8f" />
              <rect x="4" y="250" width="136" height="72" rx="8" fill="#389e0d" />
              <text x="72" y="281" textAnchor="middle" fill="#fff" fontSize="13" fontWeight="700">
                ④ 你的电脑本地
              </text>
              <text x="72" y="300" textAnchor="middle" fill="#f6ffed" fontSize="11">
                28 项受控能力
              </text>

              {/* 节点 4：4大能力分组 */}
              <rect x="160" y="261" width="195" height="50" rx="6" fill="#fff" stroke="#52c41a" />
              <text x="257" y="281" textAnchor="middle" fill="#1f1f1f" fontSize="12" fontWeight="600">
                4A. 文件与图片
              </text>
              <text x="257" y="298" textAnchor="middle" fill="#595959" fontSize="10.5">
                批量读/搜/改/移/看图/别名路由
              </text>

              <rect x="370" y="261" width="195" height="50" rx="6" fill="#fff" stroke="#52c41a" />
              <text x="467" y="281" textAnchor="middle" fill="#1f1f1f" fontSize="12" fontWeight="600">
                4B. 持久终端 &amp; 进程
              </text>
              <text x="467" y="298" textAnchor="middle" fill="#595959" fontSize="10.5">
                保留 cwd/venv · 进程树一键强杀
              </text>

              <rect x="580" y="261" width="210" height="50" rx="6" fill="#fff" stroke="#52c41a" />
              <text x="685" y="281" textAnchor="middle" fill="#1f1f1f" fontSize="12" fontWeight="600">
                4C. 轻量桌面控制
              </text>
              <text x="685" y="298" textAnchor="middle" fill="#595959" fontSize="10.5">
                截屏看画面 / 剪贴板 / 窗口 / 打开应用
              </text>

              <rect x="805" y="261" width="210" height="50" rx="6" fill="#fff" stroke="#52c41a" />
              <text x="910" y="281" textAnchor="middle" fill="#1f1f1f" fontSize="12" fontWeight="600">
                4D. 环境与系统排查
              </text>
              <text x="910" y="298" textAnchor="middle" fill="#595959" fontSize="10.5">
                CPU/内存/端口/日志/本机接口探测
              </text>

              {/* 连接箭头（请求流：蓝，返回流：绿） */}
              {/* 1 -> 2 */}
              <path d="M 267 70 L 267 84 L 350 84 L 350 97" fill="none" stroke="#1677ff" strokeWidth="2" markerEnd="url(#arrow-blue)" />
              {/* 2 -> 3 */}
              <path d="M 405 147 L 405 158 L 350 158 L 350 174" fill="none" stroke="#1677ff" strokeWidth="2" markerEnd="url(#arrow-blue)" />
              {/* 3 -> 4 */}
              <path d="M 350 230 L 350 243 L 467 243 L 467 259" fill="none" stroke="#1677ff" strokeWidth="2" markerEnd="url(#arrow-blue)" />
              {/* 4 -> 5 */}
              <path d="M 685 261 L 685 245 L 780 245 L 780 232" fill="none" stroke="#52c41a" strokeWidth="2" markerEnd="url(#arrow-green)" />
              {/* 5 -> 6 */}
              <path d="M 890 176 L 890 72" fill="none" stroke="#52c41a" strokeWidth="2" markerEnd="url(#arrow-green)" />
            </svg>
          </div>

          {/* 优点与缺点对比 */}
          <Row gutter={[16, 12]}>
            <Col xs={24} md={12}>
              <div
                style={{
                  background: '#f6ffed',
                  border: '1px solid #b7eb8f',
                  borderRadius: 8,
                  padding: '12px 14px',
                  height: '100%',
                }}
              >
                <Space style={{ marginBottom: 8 }}>
                  <CheckCircleFilled style={{ color: '#52c41a' }} />
                  <Typography.Text strong style={{ color: '#135200' }}>
                    核心优点（为什么用它）
                  </Typography.Text>
                </Space>
                <ul style={{ margin: 0, paddingLeft: 18, fontSize: 12.5, lineHeight: 1.8, color: '#262626' }}>
                  <li>
                    <strong>单文件开箱即用</strong>：Rust 编译约 7.7MB，内置本管理面板与 SQLite，无需装 Node/Python/数据库。
                  </li>
                  <li>
                    <strong>安全可控、改错能反悔</strong>：5 层护栏 + 顶部「紧急熔断」秒杀全部终端/进程；每次改/删/移文件自动留档快照，支持一键 Diff 回滚，且对未读过的已有文件默认拦截全量覆写。
                  </li>
                  <li>
                    <strong>专为远程 AI 提速</strong>：原生支持 OAuth 2.1 + JSON-direct 直返、一次批量读 10 个文件、直接看图/看屏幕、持久终端保留目录与虚拟环境。
                  </li>
                  <li>
                    <strong>说人话就能找对项目</strong>：在「工作空间管理」给目录配好别名和说明，直接对 AI 说“查下 XXX 项目”即可精准定位。
                  </li>
                </ul>
              </div>
            </Col>
            <Col xs={24} md={12}>
              <div
                style={{
                  background: '#fffbe6',
                  border: '1px solid #ffe58f',
                  borderRadius: 8,
                  padding: '12px 14px',
                  height: '100%',
                }}
              >
                <Space style={{ marginBottom: 8 }}>
                  <ExclamationCircleFilled style={{ color: '#faad14' }} />
                  <Typography.Text strong style={{ color: '#874d00' }}>
                    局限与注意事项（使用前须知）
                  </Typography.Text>
                </Space>
                <ul style={{ margin: 0, paddingLeft: 18, fontSize: 12.5, lineHeight: 1.8, color: '#262626' }}>
                  <li>
                    <strong>云端 AI 接入需配内网穿透</strong>：为保安全默认只监听本机 <code>127.0.0.1:8787</code>，给 Gemini Web 等公网 AI 使用时推荐搭配{' '}
                    <Typography.Link
                      href="https://github.com/blankwz/zt-tunnel-gui"
                      target="_blank"
                      rel="noreferrer"
                    >
                      zt-tunnel-gui
                    </Typography.Link>
                    （可视化隧道工具）一键映射为公网 HTTPS。
                  </li>
                  <li>
                    <strong>桌面工具依赖图形界面</strong>：截屏、剪贴板、窗口列表在无桌面的纯命令行 Linux 服务器上不可用。
                  </li>
                  <li>
                    <strong>高危能力仍需按需开放</strong>：持久终端与 Shell 命令虽然受白名单和熔断保护，日常仍建议保持「只读排查模式」或低/中档策略，需要改动时再开启。
                  </li>
                  <li>
                    <strong>重启后内存会话会重置</strong>：服务端重启会清空管理员登录态与运行中的持久终端（配置、审计日志和回滚快照均持久化在 SQLite 不会丢失）。
                  </li>
                </ul>
              </div>
            </Col>
          </Row>

          {/* 新手 3 步上手引导 */}
          <div
            style={{
              display: 'flex',
              flexWrap: 'wrap',
              alignItems: 'center',
              justifyContent: 'space-between',
              gap: 8,
              paddingTop: 4,
              borderTop: '1px dashed #e8e8e8',
              fontSize: 12.5,
              color: '#595959',
            }}
          >
            <span>
              <strong>3 步上手：</strong>① 添加目录并写上项目别名 → ② 按需选择低/中/全策略 → ③ 复制凭证或 OAuth 接入 Gemini / Claude
            </span>
            <Space size={8} wrap>
              <Button size="small" type="link" style={{ padding: 0 }} onClick={() => onNavigate?.('workspaces')}>
                去配工作空间 →
              </Button>
              <Button size="small" type="link" style={{ padding: 0 }} onClick={() => onNavigate?.('tools')}>
                去看 28 项工具 →
              </Button>
              <Button size="small" type="link" style={{ padding: 0 }} onClick={() => onNavigate?.('tokens')}>
                去接入 AI →
              </Button>
            </Space>
          </div>
        </Space>
      )}
    </Card>
  );
};
