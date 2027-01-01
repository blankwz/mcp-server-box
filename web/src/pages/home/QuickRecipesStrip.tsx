import { useMemo, useState } from 'react';
import { Button, message } from 'antd';
import {
  CameraOutlined,
  CheckOutlined,
  CopyOutlined,
  DownOutlined,
  FileImageOutlined,
  FolderOpenOutlined,
  LinkOutlined,
  MessageOutlined,
  RollbackOutlined,
  SendOutlined,
  UpOutlined,
} from '@ant-design/icons';
import { StatusChip } from '../../components/ui';
import { copyTextToClipboard } from '../../utils/clipboard';
import { readFoldPref, writeFoldPref } from '../../utils/magpieUx';
import { NavParams } from '../../utils/navigation';
import styles from '../DashboardPage.module.css';

interface RecipeItem {
  id: string;
  tag: string;
  title: string;
  desc: string;
  prompt: string;
  icon: React.ReactNode;
  routeLabel?: string;
  routeTarget?: { page: string; params?: NavParams };
}

export interface QuickRecipesStripProps {
  defaultWorkspace?: string;
  pendingUndoCount: number;
  onNavigate: (page: string, params?: NavParams) => void;
}

export function QuickRecipesStrip({
  defaultWorkspace,
  pendingUndoCount,
  onNavigate,
}: QuickRecipesStripProps) {
  const [expanded, setExpanded] = useState<boolean>(() =>
    readFoldPref('home-quick-recipes', true)
  );
  const [copiedId, setCopiedId] = useState<string | null>(null);

  const wsName = defaultWorkspace?.trim() || '我的项目';

  const recipes = useMemo<RecipeItem[]>(
    () => [
      {
        id: 'organize',
        tag: '文件整理',
        title: '自动归档杂乱目录',
        desc: '让 AI 先扫描再分类整理文件，每次改动自动留快照，改错随时一键撤回。',
        prompt: `帮我查看「${wsName}」里的文件列表，先按文件类型给我一份整理归类方案，我确认后再执行移动。`,
        icon: <FolderOpenOutlined />,
        routeLabel: pendingUndoCount > 0 ? `查看 ${pendingUndoCount} 条可撤销` : '查看时光机',
        routeTarget: { page: 'activity', params: { filter: 'undoable' } },
      },
      {
        id: 'share',
        tag: '临时外链',
        title: '30 分钟公网临时分享',
        desc: 'AI 处理好的文件、网页或视频，直接生成有时效的链接发给手机或同事。',
        prompt: `把「${wsName}」里最新生成的文件创建一个 30 分钟有效期的临时分享链接发给我。`,
        icon: <LinkOutlined />,
      },
      {
        id: 'remote-watch',
        tag: '远程看屏',
        title: '出门在外看电脑进度',
        desc: '截屏查看家里电脑下载、渲染或程序运行状态，不用开远程桌面。',
        prompt: '帮我截一张当前电脑屏幕的图，并汇报一下现在的 CPU、内存和主要运行程序。',
        icon: <CameraOutlined />,
      },
      {
        id: 'im-remote',
        tag: '零公网 IP',
        title: '飞书 / 钉钉 / TG 遥控电脑',
        desc: '免买云服务器，直接把常用聊天软件变成 24 小时待命的私人电脑助理。',
        prompt: '把当前任务的处理结果和关键截图直接发送到我配置好的 IM 渠道。',
        icon: <SendOutlined />,
        routeLabel: '去配 IM 渠道',
        routeTarget: { page: 'plugin', params: { id: 'channels' } },
      },
      {
        id: 'image-sync',
        tag: '双向传图',
        title: 'AI 审图与高清图直存',
        desc: '让 AI 直接读取本机截图分析，或把生成的封面图一步落盘到项目目录。',
        prompt: `帮我读取「${wsName}」里最近修改的一张图片并分析画面细节，给出优化建议。`,
        icon: <FileImageOutlined />,
      },
      {
        id: 'chat-hub',
        tag: '本地直聊',
        title: '在控制台直接和 AI 协作',
        desc: '不用切换客户端，直接在统一对话工作台挂载文件夹、发截图并审批操作。',
        prompt: `先帮我读一下「${wsName}」的目录结构和最近改动，总结一下当前最值得优先做的 3 件事。`,
        icon: <MessageOutlined />,
        routeLabel: '打开对话工作台',
        routeTarget: { page: 'plugin', params: { id: 'chat-hub' } },
      },
    ],
    [wsName, pendingUndoCount]
  );

  const toggleExpanded = () => {
    setExpanded((prev) => {
      const next = !prev;
      writeFoldPref('home-quick-recipes', next);
      return next;
    });
  };

  const handleCopyPrompt = async (item: RecipeItem) => {
    const ok = await copyTextToClipboard(item.prompt);
    if (ok) {
      setCopiedId(item.id);
      message.success(`已复制「${item.title}」指令，直接粘贴发给 AI 即可`);
      window.setTimeout(() => setCopiedId((cur) => (cur === item.id ? null : cur)), 1800);
    } else {
      message.error('复制失败，请检查浏览器剪贴板权限');
    }
  };

  return (
    <div className={styles.recipesSection}>
      <div className={styles.recipesHeader}>
        <div className={styles.recipesTitleGroup}>
          <span className="mb-section-title">开箱即用玩法</span>
          <StatusChip tone="accent">点一下复制给 AI</StatusChip>
          {pendingUndoCount > 0 && (
            <Button
              type="link"
              size="small"
              icon={<RollbackOutlined />}
              onClick={() => onNavigate('activity', { filter: 'undoable' })}
            >
              时光机（{pendingUndoCount} 项可撤销）
            </Button>
          )}
        </div>
        <Button
          type="text"
          size="small"
          icon={expanded ? <UpOutlined /> : <DownOutlined />}
          onClick={toggleExpanded}
        >
          {expanded ? '收起' : '展开 6 个常用场景'}
        </Button>
      </div>

      {expanded && (
        <div className={styles.recipesGrid}>
          {recipes.map((item) => {
            const isCopied = copiedId === item.id;
            return (
              <div key={item.id} className={styles.recipeCard}>
                <div className={styles.recipeTop}>
                  <span className={styles.recipeTitle}>
                    <span className="mb-accent">{item.icon}</span>
                    <span>{item.title}</span>
                  </span>
                  <StatusChip tone="neutral">{item.tag}</StatusChip>
                </div>
                <p className={styles.recipeDesc}>{item.desc}</p>
                <div className={styles.recipePrompt} title={item.prompt}>
                  {item.prompt}
                </div>
                <div className={styles.recipeFooter}>
                  <Button
                    size="small"
                    type={isCopied ? 'default' : 'primary'}
                    ghost={!isCopied}
                    icon={isCopied ? <CheckOutlined /> : <CopyOutlined />}
                    onClick={() => void handleCopyPrompt(item)}
                  >
                    {isCopied ? '已复制' : '复制指令'}
                  </Button>
                  {item.routeTarget && item.routeLabel && (
                    <Button
                      size="small"
                      type="link"
                      onClick={() => onNavigate(item.routeTarget!.page, item.routeTarget!.params)}
                    >
                      {item.routeLabel} →
                    </Button>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
