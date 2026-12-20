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
  tasks: {
    node: '跨项目任务看板',
    lines: [
      '跨所有项目文件夹统一管理保存在 .mcp-server-box/tasks/ 下的 Markdown 任务。',
      '手机端点击左侧状态圆环可一键推进状态，点击任务行可在底部抽屉查看详情或追加快捷提示词。',
      '单 Agent 默认直接在主工作区执行，无需额外建分支。',
    ],
  },
  plugins: {
    node: 'Magpie 兼容插件中心',
    lines: [
      '完整复刻 Magpie 插件体系（plugins.json / package.json magpie.* / _magpie/bridge.js），可直接安装 Magpie 社区插件。',
      'AI 聊天、会话用量、Magpie 网关、常用短语、内网穿透均已插件化，可按需一键启停。',
      '开启的页面插件会自动出现在左侧「插件」分区，停用后立即收起。',
    ],
  },
  plugin: {
    node: '插件页面',
    lines: [
      '内置插件以原生工作台渲染，第三方 Magpie 页面插件运行在严格隔离的 allow-scripts 沙箱中。',
      '如需启停插件、调整 JSON 选项或查看权限声明，可前往「插件中心」。',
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
  __ui: {
    node: '开发模式组件验收',
    lines: [
      '仅在 DEV 模式下开放的设计系统与公共组件展示页。',
      '支持在顶栏头像菜单中切换亮色 / 暗色主题逐项核验对比度与状态。',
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
