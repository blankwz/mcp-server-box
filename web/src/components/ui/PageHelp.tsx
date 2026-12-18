import React, { useEffect, useState } from 'react';
import { Button, Popover, Tag } from 'antd';
import { QuestionCircleOutlined } from '@ant-design/icons';
import { PageKey } from '../../utils/navigation';

const HELP_CONTENT: Record<PageKey, { node: string; lines: string[] }> = {
  home: {
    node: '全局总览',
    lines: [
      '在这里一眼看清服务状态、连接数量与最近 AI 做了什么。',
      '点击关系图上的任意节点，即可直接跳到对应的设置页面。',
      '有需要处理的拦截、过期连接或后台程序时，会自动提醒你。',
    ],
  },
  chat: {
    node: '内置 AI 聊天工作台',
    lines: [
      '直连本机 Magpie 网关模型，支持 Ask（只读问答）与 Agent（工具执行 + 风险审批门）双模式。',
      '可通过 @提及 挂载工作区文件或任务卡；所有对话自动计入「会话与用量」统计真实 Token 与缓存命中率。',
      '可设置本机自定义指令（不越权覆盖审批门），并实时探测本机 Claude Code / Codex / OpenCode CLI 状态。',
    ],
  },
  tasks: {
    node: '跨项目任务看板',
    lines: [
      '跨所有项目文件夹统一管理保存在 .mcp-server-box/tasks/ 下的 Markdown 任务。',
      '手机端点击左侧状态圆环可一键推进状态，点击任务行可在底部抽屉查看详情或追加快捷提示词。',
      '单 Agent 默认直接在主工作区执行，无需额外建分支。',
    ],
  },
  sessions: {
    node: 'MCP 会话与 Magpie 用量',
    lines: [
      '仅统计通过本 MCP 连接与经本机 Magpie 网关调度的多模型会话，不扫描无关本机工具。',
      'Token 与缓存命中率严格对齐 Magpie 互斥分桶口径，支持切换含缓存 / 不含缓存排行。',
      '点击任意会话可展开「主 AI 指挥归档 + Worker 子线程」两级会话树，并支持导出 CSV。',
    ],
  },
  connections: {
    node: 'AI 所在电脑 → 连接',
    lines: [
      '把运行在其他电脑或云端的 AI（Claude Code / Cursor / Gemini）接入本机。',
      '配置包需放到「AI 所在电脑」的会话文件夹（或 ~），跨机使用时请下载 ZIP 传过去。',
      '每张卡片点开可查看本机实际权限、调整有效期或随时停用/恢复。',
    ],
  },
  folders: {
    node: '本机（被控端）文件夹',
    lines: [
      '这里管理的是本机（MCP Box 所在电脑）上允许 AI 访问的代码目录，未添加的目录 AI 看不到。',
      '用右侧开关可随时在「只读」与「可修改」之间切换。',
      '在「⋯」里可设置对 AI 隐藏的敏感文件（如 .env、私钥）。',
    ],
  },
  policies: {
    node: '连接 → 权限方案',
    lines: [
      '预设「只看 / 可修改 / 完全控制」三档，规定 AI 能调用哪些能力。',
      '展开「运行命令与程序」可管理允许运行的命令列表。',
      '修改与命令是否生效，还同时受左侧「允许 AI 修改」总开关约束。',
    ],
  },
  activity: {
    node: '活动记录 → 可撤销',
    lines: [
      '按时间线记录 AI 的每一次查看、修改、运行命令与被拦下的操作。',
      '点「查看改动」可看修改前后的差异，点「撤销」可一键恢复文件。',
      '遇到被拦下的操作，点「为什么？」即可查看原因并一键放开。',
    ],
  },
  settings: {
    node: '系统设置',
    lines: [
      '管理本机控制台的登录账号、密码与会话有效期。',
      '修改服务监听地址或端口后，重启 MCP Box 即可生效。',
      '可在这里查看版本、系统环境并复制本地数据库路径。',
    ],
  },
};

const STORAGE_PREFIX = 'mcp_box_help_seen_';

export const PageHelp: React.FC<{ page: PageKey }> = ({ page }) => {
  const [seen, setSeen] = useState(true);

  useEffect(() => {
    try {
      setSeen(localStorage.getItem(`${STORAGE_PREFIX}${page}`) === '1');
    } catch {
      setSeen(true);
    }
  }, [page]);

  const markSeen = () => {
    setSeen(true);
    try {
      localStorage.setItem(`${STORAGE_PREFIX}${page}`, '1');
    } catch {
      // ignore
    }
  };

  const info = HELP_CONTENT[page] || HELP_CONTENT.home;

  return (
    <Popover
      trigger="click"
      placement="bottomLeft"
      onOpenChange={(open) => {
        if (open) markSeen();
      }}
      content={
        <div style={{ maxWidth: 300 }}>
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: 8 }}>
            <span className="text-13 fw-600 text-primary">这一页是做什么的</span>
            <Tag color="geekblue" style={{ margin: 0 }}>
              {info.node}
            </Tag>
          </div>
          <ul className="text-12 text-secondary" style={{ margin: 0, paddingLeft: 16 }}>
            {info.lines.map((line) => (
              <li key={line} style={{ marginBottom: 4 }}>
                {line}
              </li>
            ))}
          </ul>
        </div>
      }
    >
      <span className="help-btn-wrap">
        <Button
          type="text"
          size="small"
          aria-label="查看这一页的使用说明"
          icon={<QuestionCircleOutlined />}
        />
        {!seen && <span className="help-unread-dot" />}
      </span>
    </Popover>
  );
};
