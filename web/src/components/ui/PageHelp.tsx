import { useEffect, useState } from 'react';
import { Button, Popover } from 'antd';
import { CompassOutlined, QuestionCircleOutlined } from '@ant-design/icons';
import { PageKey, useNavigation } from '../../utils/navigation';
import { isChatHubRouteId } from '../../utils/chatHubPluginsMeta';
import { StatusChip } from './StatusChip';
import styles from './ui.module.css';

const HELP_CONTENT: Record<PageKey, { node: string; lines: string[] }> = {
  home: {
    node: '全局总览',
    lines: [
      '把「AI 应用」通过「连接」接进来，按「权限方案」访问「项目文件夹」，所有操作记在「活动记录」里且文件改动可随时「撤销」。',
      '一眼看清今日活跃连接、待处理事项、核心指标与最近活动。',
      '随时点击下方「首次使用向导」分步添加文件夹并接入 AI。',
    ],
  },
  tasks: {
    node: '任务工作台',
    lines: [
      '跨所有项目文件夹统一管理保存在 .mcp-server-box/tasks/ 下的 Markdown 任务。',
      '支持看板拖拽与列表筛选，手机端点击圆环可快速推进状态。',
    ],
  },
  plugins: {
    node: '插件中心',
    lines: [
      '启用或管理内置功能与 Magpie 兼容扩展插件。',
      '已启用的页面插件会自动出现在左侧导航的「插件」分组中。',
    ],
  },
  plugin: {
    node: '插件页面',
    lines: [
      '内置插件以原生工作台渲染，外部页面插件运行在隔离沙箱中并自动同步当前亮/暗主题。',
      '如需启停插件或调整选项，可前往「插件中心」。',
    ],
  },
  connections: {
    node: 'AI 应用 → 连接',
    lines: [
      '把 Claude Code、Cursor、Gemini 网页版等 AI 应用接入本机。',
      '点击任意连接行打开抽屉，可查看实际权限矩阵、一键写入或下载接入配置。',
    ],
  },
  folders: {
    node: '项目文件夹',
    lines: [
      '管理允许 AI 访问的本机代码目录，未添加的目录 AI 看不到。',
      '用开关随时在「只读」与「可修改」间切换，或在「⋯」中配置对 AI 隐藏的敏感文件。',
    ],
  },
  policies: {
    node: '连接 → 权限方案',
    lines: [
      '通过「只看 / 可修改 / 完全控制」三档方案规定 AI 能调用哪些能力与命令。',
      '修改与命令是否生效，还同时受左下角「允许 AI 修改」总开关保护。',
    ],
  },
  activity: {
    node: '活动记录 → 可撤销',
    lines: [
      '按天记录 AI 的每一次查看、修改、命令执行与被拦下的操作。',
      '点「查看改动」审阅差异，点「撤销」恢复文件；点「为什么？」查看拦截原因并一键放行。',
    ],
  },
  settings: {
    node: '系统设置',
    lines: [
      '管理 MCP 名称与图标、服务监听地址、控制台账号与两步验证。',
      '修改监听地址后重启生效；可在「关于」中查看版本并复制数据目录。',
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

export function PageHelp({ page }: { page: PageKey }) {
  const { navigate, params } = useNavigation();
  const isChatHub = page === 'plugin' && isChatHubRouteId(params.id);
  const helpKey = isChatHub ? 'chat-hub' : page;
  const [seen, setSeen] = useState(true);
  const [open, setOpen] = useState(false);

  useEffect(() => {
    try {
      setSeen(localStorage.getItem(`${STORAGE_PREFIX}${helpKey}`) === '1');
    } catch {
      setSeen(true);
    }
  }, [helpKey]);

  const markSeen = () => {
    setSeen(true);
    try {
      localStorage.setItem(`${STORAGE_PREFIX}${helpKey}`, '1');
    } catch {
      // ignore
    }
  };

  const info = isChatHub
    ? {
        node: '对话工作台',
        lines: [
          '左栏「对话」支持两种来源：API 模型（Magpie，可读写项目并带安全审批）与免 API 网页版（Chrome 插件或本地边车，支持贴图）。',
          '左栏「自动任务」用于给项目或 Bot 派发后台审查、修复与定时巡检任务，有待拍板事项时自动亮红点。',
          '点顶栏「怎么用」可随时查看 15 秒上手指南；输入 @ 可挂载文件/任务，输入 / 打开快捷模板。',
        ],
      }
    : HELP_CONTENT[page] || HELP_CONTENT.home;

  return (
    <Popover
      trigger="click"
      placement="bottomLeft"
      open={open}
      onOpenChange={(next) => {
        setOpen(next);
        if (next) markSeen();
      }}
      content={
        <div className={styles.helpPopover}>
          <div className={styles.helpHead}>
            <span className="mb-text-sm mb-fw-600 mb-text">这一页是做什么的</span>
            <StatusChip tone="accent">{info.node}</StatusChip>
          </div>
          <ul className={styles.helpList}>
            {info.lines.map((line) => (
              <li key={line}>{line}</li>
            ))}
          </ul>
          <div className={styles.helpFooter}>
            <Button
              type="link"
              size="small"
              onClick={() => {
                setOpen(false);
                window.dispatchEvent(new Event('mcp-open-shortcuts'));
              }}
            >
              快捷键 (?)
            </Button>
            <Button
              type="link"
              size="small"
              icon={<CompassOutlined />}
              onClick={() => {
                setOpen(false);
                navigate('home', { wizard: '1' });
              }}
            >
              使用向导
            </Button>
          </div>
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
}
