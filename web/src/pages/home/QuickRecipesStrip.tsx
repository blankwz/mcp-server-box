import { useMemo, useState } from 'react';
import { Button, Input, Modal, Popconfirm, Tooltip, message } from 'antd';
import {
  CameraOutlined,
  CheckOutlined,
  CopyOutlined,
  DeleteOutlined,
  DownOutlined,
  FileImageOutlined,
  FolderOpenOutlined,
  ImportOutlined,
  LinkOutlined,
  MessageOutlined,
  PlusOutlined,
  RollbackOutlined,
  SendOutlined,
  ShareAltOutlined,
  StarOutlined,
  UpOutlined,
} from '@ant-design/icons';
import { StatusChip } from '../../components/ui';
import { copyTextToClipboard } from '../../utils/clipboard';
import { readFoldPref, writeFoldPref } from '../../utils/magpieUx';
import { NavParams } from '../../utils/navigation';
import {
  CustomRecipe,
  decodeRecipeShare,
  encodeRecipeShare,
  loadCustomRecipes,
  renderRecipePrompt,
  saveCustomRecipes,
} from '../../utils/recipeShare';
import styles from '../DashboardPage.module.css';

interface RecipeItem {
  id: string;
  tag: string;
  title: string;
  desc: string;
  prompt: string;
  icon: React.ReactNode;
  isCustom?: boolean;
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
  const [customRecipes, setCustomRecipes] = useState<CustomRecipe[]>(() => loadCustomRecipes());

  const [createOpen, setCreateOpen] = useState(false);
  const [draftTitle, setDraftTitle] = useState('');
  const [draftTag, setDraftTag] = useState('自定义');
  const [draftDesc, setDraftDesc] = useState('');
  const [draftPrompt, setDraftPrompt] = useState('');

  const [importOpen, setImportOpen] = useState(false);
  const [importText, setImportText] = useState('');

  const wsName = defaultWorkspace?.trim() || '我的项目';

  const builtinRecipes = useMemo<RecipeItem[]>(
    () => [
      {
        id: 'organize',
        tag: '文件整理',
        title: '自动归档杂乱目录',
        desc: '让 AI 先扫描再分类整理文件，每次改动自动留快照，改错随时一键撤回。',
        prompt: '帮我查看「{{workspace}}」里的文件列表，先按文件类型给我一份整理归类方案，我确认后再执行移动。',
        icon: <FolderOpenOutlined />,
        routeLabel: pendingUndoCount > 0 ? `查看 ${pendingUndoCount} 条可撤销` : '查看时光机',
        routeTarget: { page: 'activity', params: { filter: 'undoable' } },
      },
      {
        id: 'share',
        tag: '临时外链',
        title: '30 分钟公网临时分享',
        desc: 'AI 处理好的文件、网页或视频，直接生成有时效的链接发给手机或同事。',
        prompt: '把「{{workspace}}」里最新生成的文件创建一个 30 分钟有效期的临时分享链接发给我。',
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
        prompt: '帮我读取「{{workspace}}」里最近修改的一张图片并分析画面细节，给出优化建议。',
        icon: <FileImageOutlined />,
      },
      {
        id: 'chat-hub',
        tag: '本地直聊',
        title: '在控制台直接和 AI 协作',
        desc: '不用切换客户端，直接在统一对话工作台挂载文件夹、发截图并审批操作。',
        prompt: '先帮我读一下「{{workspace}}」的目录结构和最近改动，总结一下当前最值得优先做的 3 件事。',
        icon: <MessageOutlined />,
        routeLabel: '打开对话工作台',
        routeTarget: { page: 'plugin', params: { id: 'chat-hub' } },
      },
    ],
    [pendingUndoCount]
  );

  const allRecipes = useMemo<RecipeItem[]>(() => {
    const customMapped: RecipeItem[] = customRecipes.map((c) => ({
      ...c,
      icon: <StarOutlined />,
      isCustom: true,
    }));
    return [...customMapped, ...builtinRecipes];
  }, [customRecipes, builtinRecipes]);

  const toggleExpanded = () => {
    setExpanded((prev) => {
      const next = !prev;
      writeFoldPref('home-quick-recipes', next);
      return next;
    });
  };

  const handleCopyPrompt = async (item: RecipeItem) => {
    const rendered = renderRecipePrompt(item.prompt, wsName);
    const ok = await copyTextToClipboard(rendered);
    if (ok) {
      setCopiedId(item.id);
      message.success(`已复制「${item.title}」指令，直接粘贴发给 AI 即可`);
      window.setTimeout(() => setCopiedId((cur) => (cur === item.id ? null : cur)), 1800);
    } else {
      message.error('复制失败，请检查浏览器剪贴板权限');
    }
  };

  const handleShareRecipe = async (item: RecipeItem) => {
    const code = encodeRecipeShare(item);
    const ok = await copyTextToClipboard(code);
    if (ok) {
      message.success(`已复制「${item.title}」分享码，发给朋友即可一键导入`);
    } else {
      message.error('复制分享码失败');
    }
  };

  const handleCreateCustom = () => {
    const title = draftTitle.trim();
    const prompt = draftPrompt.trim();
    if (!title || !prompt) {
      message.warning('请填写玩法名称和指令内容');
      return;
    }
    const nextItem: CustomRecipe = {
      id: `custom_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
      tag: draftTag.trim() || '自定义',
      title,
      desc: draftDesc.trim() || '自定义常用玩法，支持 {{workspace}} 自动替换当前项目名。',
      prompt,
    };
    const nextList = [nextItem, ...customRecipes];
    setCustomRecipes(nextList);
    saveCustomRecipes(nextList);
    setCreateOpen(false);
    setDraftTitle('');
    setDraftTag('自定义');
    setDraftDesc('');
    setDraftPrompt('');
    message.success(`已保存自定义玩法「${title}」`);
  };

  const handleImportRecipes = () => {
    try {
      const imported = decodeRecipeShare(importText);
      const existingTitles = new Set(customRecipes.map((c) => c.title));
      const deduped = imported.filter((r) => !existingTitles.has(r.title));
      if (deduped.length === 0) {
        message.info('这些玩法配方已经在你的列表中了');
        return;
      }
      const nextList = [...deduped, ...customRecipes];
      setCustomRecipes(nextList);
      saveCustomRecipes(nextList);
      setImportOpen(false);
      setImportText('');
      message.success(`已成功导入 ${deduped.length} 个玩法配方`);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '导入失败');
    }
  };

  const handleDeleteCustom = (id: string) => {
    const nextList = customRecipes.filter((c) => c.id !== id);
    setCustomRecipes(nextList);
    saveCustomRecipes(nextList);
    message.success('已删除该自定义玩法');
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
        <div className={styles.statusActions}>
          <Button size="small" icon={<PlusOutlined />} onClick={() => setCreateOpen(true)}>
            新建玩法
          </Button>
          <Button size="small" icon={<ImportOutlined />} onClick={() => setImportOpen(true)}>
            导入配方
          </Button>
          <Button
            type="text"
            size="small"
            icon={expanded ? <UpOutlined /> : <DownOutlined />}
            onClick={toggleExpanded}
          >
            {expanded ? '收起' : `展开 ${allRecipes.length} 个玩法`}
          </Button>
        </div>
      </div>

      {expanded && (
        <div className={styles.recipesGrid}>
          {allRecipes.map((item) => {
            const isCopied = copiedId === item.id;
            const renderedPrompt = renderRecipePrompt(item.prompt, wsName);
            return (
              <div key={item.id} className={styles.recipeCard}>
                <div className={styles.recipeTop}>
                  <span className={styles.recipeTitle}>
                    <span className="mb-accent">{item.icon}</span>
                    <span>{item.title}</span>
                  </span>
                  <StatusChip tone={item.isCustom ? 'accent' : 'neutral'}>{item.tag}</StatusChip>
                </div>
                <p className={styles.recipeDesc}>{item.desc}</p>
                <div className={styles.recipePrompt} title={renderedPrompt}>
                  {renderedPrompt}
                </div>
                <div className={styles.recipeFooter}>
                  <div className={styles.statusActions}>
                    <Button
                      size="small"
                      type={isCopied ? 'default' : 'primary'}
                      ghost={!isCopied}
                      icon={isCopied ? <CheckOutlined /> : <CopyOutlined />}
                      onClick={() => void handleCopyPrompt(item)}
                    >
                      {isCopied ? '已复制' : '复制指令'}
                    </Button>
                    <Tooltip title="复制配方分享码，发给朋友一键导入">
                      <Button
                        size="small"
                        type="text"
                        icon={<ShareAltOutlined />}
                        aria-label={`分享 ${item.title}`}
                        onClick={() => void handleShareRecipe(item)}
                      />
                    </Tooltip>
                    {item.isCustom && (
                      <Popconfirm
                        title="删除这个自定义玩法？"
                        okText="删除"
                        cancelText="取消"
                        onConfirm={() => handleDeleteCustom(item.id)}
                      >
                        <Button
                          size="small"
                          type="text"
                          danger
                          icon={<DeleteOutlined />}
                          aria-label={`删除 ${item.title}`}
                        />
                      </Popconfirm>
                    )}
                  </div>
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

      <Modal
        title="新建自定义玩法配方"
        open={createOpen}
        onOk={handleCreateCustom}
        onCancel={() => setCreateOpen(false)}
        okText="保存玩法"
        cancelText="取消"
      >
        <div className="mb-stack-12">
          <Input
            value={draftTitle}
            onChange={(e) => setDraftTitle(e.target.value)}
            placeholder="玩法名称（例如：每天下班总结今日代码改动）"
            maxLength={48}
          />
          <Input
            value={draftTag}
            onChange={(e) => setDraftTag(e.target.value)}
            placeholder="分类标签（例如：日报、整理、运维）"
            maxLength={16}
          />
          <Input
            value={draftDesc}
            onChange={(e) => setDraftDesc(e.target.value)}
            placeholder="一句话说明这个玩法能做什么（可选）"
            maxLength={160}
          />
          <Input.TextArea
            rows={4}
            value={draftPrompt}
            onChange={(e) => setDraftPrompt(e.target.value)}
            placeholder="发给 AI 的提示词（可用 {{workspace}} 自动替换为你当前的项目文件夹名）"
            maxLength={2000}
          />
        </div>
      </Modal>

      <Modal
        title="导入他人分享的玩法配方"
        open={importOpen}
        onOk={handleImportRecipes}
        onCancel={() => setImportOpen(false)}
        okText="一键导入"
        cancelText="取消"
      >
        <div className="mb-stack-8">
          <span className="mb-text-xs mb-muted">
            粘贴以 <code className="mb-mono">MCPBOX_RECIPE_V1:</code> 开头的分享码，或标准 JSON 配方即可导入首页。
          </span>
          <Input.TextArea
            rows={5}
            value={importText}
            onChange={(e) => setImportText(e.target.value)}
            placeholder='MCPBOX_RECIPE_V1:{"v":1,"tag":"效率","title":"...","desc":"...","prompt":"..."}'
          />
        </div>
      </Modal>
    </div>
  );
}
