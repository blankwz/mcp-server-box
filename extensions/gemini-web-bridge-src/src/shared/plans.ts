import type { Locale } from './i18n';
import type { BenefitId, PlanId, SyncableBenefitId } from './types';

export interface BenefitPlanMeta {
  /** 该套餐是否包含或推荐使用该项 */
  included: boolean;
  /** 套餐默认配额/权益说明 */
  defaultSummary: string;
  /** 补充提示 */
  defaultSecondary?: string;
  /** 是否属于按月重置、需要防浪费提醒的额度型权益 */
  monthlyReset?: boolean;
}

export interface EcosystemPerk {
  name: string;
  detail: string;
  included: boolean;
}

export interface PlanDefinition {
  id: PlanId;
  name: string;
  shortName: string;
  badgeColor: string;
  tagline: string;
  monthlyPriceHint: string;
  benefits: Record<Exclude<BenefitId, 'ecosystem'>, BenefitPlanMeta>;
  ecosystemPerks: EcosystemPerk[];
}

export interface BenefitCatalogItem {
  id: BenefitId;
  title: string;
  subtitle: string;
  baseUrl: string;
  /** 拼接多账号参数的策略 */
  accountUrlStrategy: 'u_path' | 'authuser_query' | 'none';
  /** 是否支持自动后台标签页同步 */
  syncable: boolean;
  /** 是否在「一键同步」默认队列中 */
  inQuickSyncQueue: boolean;
  /** 队列顺序（越小越先同步，google_one 必须最先） */
  syncPriority: number;
  /** 官网按钮文案 */
  openLabel: string;
  /** 如需手动领取，提供官方直达领取链接 */
  claimUrl?: string;
  /** 领取按钮文案 */
  claimLabel?: string;
  /** 额外提示 */
  helperTip?: string;
}

export const BENEFIT_CATALOG: Record<BenefitId, BenefitCatalogItem> = {
  google_one: {
    id: 'google_one',
    title: 'Google One 云盘 & AI Credits',
    subtitle: '订阅套餐识别、云盘空间与月度 AI Credits 点数',
    baseUrl: 'https://one.google.com/storage',
    accountUrlStrategy: 'u_path',
    syncable: true,
    inQuickSyncQueue: true,
    syncPriority: 1,
    openLabel: '打开 Google One',
  },
  ai_studio: {
    id: 'ai_studio',
    title: 'Google AI Studio / Cloud 赠金',
    subtitle: 'Google Cloud 赠金余额与每月 Developer 抵用金',
    baseUrl: 'https://console.cloud.google.com/billing',
    accountUrlStrategy: 'authuser_query',
    syncable: true,
    inQuickSyncQueue: true,
    syncPriority: 2,
    openLabel: '打开结算页',
    claimUrl: 'https://me.developers.google.com/benefits',
    claimLabel: '直达 Google Builders Hub 领取',
  },
  flow: {
    id: 'flow',
    title: 'Google Flow',
    subtitle: 'Veo 视频/图片/音乐月度点数、每日赠送点数与 AI 点数',
    baseUrl:
      'https://one.google.com/ai/activity?utm_source=flow&utm_medium=web&utm_campaign=flow_ai_credits_page',
    accountUrlStrategy: 'u_path',
    syncable: true,
    inQuickSyncQueue: true,
    syncPriority: 3,
    openLabel: '查看点数明细',
  },
  colab: {
    id: 'colab',
    title: 'Google Colab',
    subtitle: '每月 GPU / TPU 计算单元（Compute Units）余量',
    baseUrl: 'https://colab.research.google.com/notebooks/empty.ipynb',
    accountUrlStrategy: 'authuser_query',
    syncable: true,
    inQuickSyncQueue: true,
    syncPriority: 4,
    openLabel: '打开 Colab',
  },
  gemini: {
    id: 'gemini',
    title: 'Google Gemini Apps',
    subtitle: '旗舰模型对话与 Deep Research（网页 / App / 桌面端共用额度）',
    baseUrl: 'https://gemini.google.com/usage',
    accountUrlStrategy: 'authuser_query',
    syncable: true,
    inQuickSyncQueue: true,
    syncPriority: 5,
    openLabel: '打开用量页',
  },
  notebooklm: {
    id: 'notebooklm',
    title: 'NotebookLM',
    subtitle: '进阶笔记本上限、更多来源与音频播客概览',
    baseUrl: 'https://notebook.google.com/',
    accountUrlStrategy: 'authuser_query',
    syncable: true,
    inQuickSyncQueue: true,
    syncPriority: 6,
    openLabel: '打开 NotebookLM',
  },
  antigravity: {
    id: 'antigravity',
    title: 'Google Antigravity',
    subtitle: 'AI 编码代理额度（Gemini & Claude/GPT 5 小时 + 每周限额）',
    baseUrl: 'https://antigravity.google.com/remote?settingsOpen=true&settingsScreen=Usage',
    accountUrlStrategy: 'none',
    syncable: true,
    inQuickSyncQueue: true,
    syncPriority: 7,
    openLabel: '打开用量页',
  },
  ecosystem: {
    id: 'ecosystem',
    title: '生态附加福利',
    subtitle: 'Workspace AI、YouTube Premium 与家庭组共享等权益',
    baseUrl: 'https://one.google.com/benefits',
    accountUrlStrategy: 'u_path',
    syncable: false,
    inQuickSyncQueue: false,
    syncPriority: 8,
    openLabel: '查看全部福利',
  },
};

export const DEFAULT_CARD_ORDER: BenefitId[] = [
  'antigravity',
  'gemini',
  'google_one',
  'ai_studio',
  'flow',
  'colab',
  'notebooklm',
  'ecosystem',
];

export const QUICK_SYNC_QUEUE: SyncableBenefitId[] = [
  'antigravity',
  'gemini',
  'google_one',
  'ai_studio',
  'flow',
  'colab',
  'notebooklm',
];

export const PLAN_DEFINITIONS: Record<PlanId, PlanDefinition> = {
  free: {
    id: 'free',
    name: '免费版（Free）',
    shortName: 'Free',
    badgeColor: 'slate',
    tagline: '基础免费配额，适合轻度体验',
    monthlyPriceHint: '$0 / 月',
    benefits: {
      google_one: {
        included: true,
        defaultSummary: '15 GB 免费云盘空间',
        defaultSecondary: '不含月度 AI Credits',
        monthlyReset: false,
      },
      ai_studio: {
        included: true,
        defaultSummary: '免费层 API 速率限额',
        defaultSecondary: '无月度 Cloud 赠金',
        monthlyReset: false,
      },
      flow: {
        included: false,
        defaultSummary: '基础试用体验',
        defaultSecondary: '升级 AI 订阅可解锁月度点数',
        monthlyReset: false,
      },
      colab: {
        included: true,
        defaultSummary: '免费动态 GPU / CPU 配额',
        defaultSecondary: '不含月度固定 Compute Units',
        monthlyReset: false,
      },
      gemini: {
        included: true,
        defaultSummary: '标准模型对话 + 有限体验次数',
        defaultSecondary: '适合日常问答与轻度写作',
      },
      notebooklm: {
        included: true,
        defaultSummary: '标准版 NotebookLM',
        defaultSecondary: '基础笔记本与播客生成配额',
      },
      antigravity: {
        included: true,
        defaultSummary: '免费基础滚动额度',
        defaultSecondary: '5 小时滚动窗口刷新（桌面端）',
      },
    },
    ecosystemPerks: [
      { name: 'Gmail / Docs / Sheets 中的 Gemini', detail: '需升级 Plus / Pro / Ultra 解锁', included: false },
      { name: 'YouTube Premium 个人会员', detail: '仅部分 Ultra 档位包含', included: false },
      { name: '家庭组共享（最多 5 人）', detail: '免费版仅个人使用', included: false },
    ],
  },

  plus: {
    id: 'plus',
    name: 'Google AI Plus',
    shortName: 'AI Plus',
    badgeColor: 'sky',
    tagline: '高性价比入门 AI 订阅，含基础云盘与月度 AI 点数',
    monthlyPriceHint: '约 $7.99 / 月',
    benefits: {
      google_one: {
        included: true,
        defaultSummary: '200 GB 云盘空间',
        defaultSecondary: '含月度 AI Credits（约 200 点/月）',
        monthlyReset: true,
      },
      ai_studio: {
        included: true,
        defaultSummary: '开发者基础配额',
        defaultSecondary: '以 Google One / AI Studio 账单页为准',
        monthlyReset: false,
      },
      flow: {
        included: true,
        defaultSummary: '共享月度 AI Credits',
        defaultSecondary: '可用于 Flow 创意生成',
        monthlyReset: true,
      },
      colab: {
        included: true,
        defaultSummary: '免费层算力为主',
        defaultSecondary: '可按需单独购买 Compute Units',
        monthlyReset: false,
      },
      gemini: {
        included: true,
        defaultSummary: '更高额度的进阶模型与 Deep Research',
        defaultSecondary: '支持文档分析与多模态创作',
      },
      notebooklm: {
        included: true,
        defaultSummary: 'NotebookLM 进阶配额',
        defaultSecondary: '更高音频概览与笔记本来源上限',
      },
      antigravity: {
        included: true,
        defaultSummary: 'Plus 档位编码额度',
        defaultSecondary: '5 小时滚动窗口刷新（桌面端）',
      },
    },
    ecosystemPerks: [
      { name: 'Google Workspace 中的 Gemini', detail: 'Gmail、Docs、Sheets 等内置 AI 助手', included: true },
      { name: '家庭组共享（最多 5 人）', detail: '支持共享 200 GB 云盘空间', included: true },
      { name: 'YouTube Premium 个人会员', detail: '不包含（Ultra 档位专属）', included: false },
    ],
  },

  pro: {
    id: 'pro',
    name: 'Google AI Pro',
    shortName: 'AI Pro',
    badgeColor: 'indigo',
    tagline: '主力个人 AI 订阅：2 TB 云盘 + AI Credits + 月度赠金',
    monthlyPriceHint: '约 $19.99 / 月',
    benefits: {
      google_one: {
        included: true,
        defaultSummary: '2 TB 云盘空间',
        defaultSecondary: '月度 AI Credits（约 1,000 点/月）',
        monthlyReset: true,
      },
      ai_studio: {
        included: true,
        defaultSummary: '每月 $10 Cloud / AI Studio 赠金',
        defaultSecondary: '记得每月确认领取与使用状态',
        monthlyReset: true,
      },
      flow: {
        included: true,
        defaultSummary: '共享月度 1,000 AI Credits',
        defaultSecondary: '支持 Veo 视频与图片创作',
        monthlyReset: true,
      },
      colab: {
        included: true,
        defaultSummary: '每月含 Colab Pro 计算单元（约 200 单元）',
        defaultSecondary: '以 Colab 资源页显示余量为准',
        monthlyReset: true,
      },
      gemini: {
        included: true,
        defaultSummary: '旗舰 Pro 模型 + 高频 Deep Research',
        defaultSecondary: '支持 1M 上下文与深度分析',
      },
      notebooklm: {
        included: true,
        defaultSummary: 'NotebookLM Plus（5 倍配额）',
        defaultSecondary: '更多笔记本、来源与自定义播客',
      },
      antigravity: {
        included: true,
        defaultSummary: 'Pro 档位编码额度',
        defaultSecondary: '5 小时滚动窗口刷新（桌面端）',
      },
    },
    ecosystemPerks: [
      { name: 'Google Workspace 中的 Gemini', detail: 'Gmail、Docs、Slides、Meet 全套 AI 助手', included: true },
      { name: '家庭组共享（最多 5 人）', detail: '支持共享 2 TB 云盘与部分会员权益', included: true },
      { name: 'YouTube Premium 个人会员', detail: '不包含（Ultra 档位专属）', included: false },
    ],
  },

  ultra_5x: {
    id: 'ultra_5x',
    name: 'Google AI Ultra (5x)',
    shortName: 'Ultra 5x',
    badgeColor: 'violet',
    tagline: '高阶创作者与开发者档位：大额 AI Credits + 30 TB 云盘',
    monthlyPriceHint: 'Ultra 档位',
    benefits: {
      google_one: {
        included: true,
        defaultSummary: '30 TB 云盘空间',
        defaultSecondary: '高额月度 AI Credits（约 12,500+ 点/月）',
        monthlyReset: true,
      },
      ai_studio: {
        included: true,
        defaultSummary: '每月约 $40~$50 Cloud / AI Studio 赠金',
        defaultSecondary: '按月刷新，建议优先消耗',
        monthlyReset: true,
      },
      flow: {
        included: true,
        defaultSummary: '超高月度 Veo / Flow 创作点数',
        defaultSecondary: '支持更高分辨率与优先生成队列',
        monthlyReset: true,
      },
      colab: {
        included: true,
        defaultSummary: '高阶 Colab Pro+ 计算单元（约 500 单元/月）',
        defaultSecondary: '优先分配高显存 GPU',
        monthlyReset: true,
      },
      gemini: {
        included: true,
        defaultSummary: '最高优先级旗舰模型 + Deep Think / Research',
        defaultSecondary: '大幅提升每日调用上限',
      },
      notebooklm: {
        included: true,
        defaultSummary: 'NotebookLM Ultra 最高配额',
        defaultSecondary: '最高来源容量与无水印音频/演示',
      },
      antigravity: {
        included: true,
        defaultSummary: 'Ultra 5x 高频编码额度',
        defaultSecondary: '5 小时滚动窗口刷新，配额显著提升',
      },
    },
    ecosystemPerks: [
      { name: 'Google Workspace 中的 Gemini', detail: '全套 Workspace 最高档 AI 特性', included: true },
      { name: 'YouTube Premium 个人会员', detail: '已包含无广告与后台播放权益', included: true },
      { name: '家庭组共享（最多 5 人）', detail: '支持共享 30 TB 云盘存储空间', included: true },
    ],
  },

  ultra_20x: {
    id: 'ultra_20x',
    name: 'Google AI Ultra (20x)',
    shortName: 'Ultra 20x',
    badgeColor: 'amber',
    tagline: '旗舰顶配订阅：最高 20x 额度、海量创作点数与生态全享',
    monthlyPriceHint: 'Ultra 旗舰档位',
    benefits: {
      google_one: {
        included: true,
        defaultSummary: '30 TB 云盘空间',
        defaultSecondary: '顶配月度 AI Credits（约 25,000+ 点/月）',
        monthlyReset: true,
      },
      ai_studio: {
        included: true,
        defaultSummary: '每月最高 $100 Cloud / AI Studio 赠金',
        defaultSecondary: '按月刷新，避免月底过期浪费',
        monthlyReset: true,
      },
      flow: {
        included: true,
        defaultSummary: '旗舰月度 Veo / Flow 创作点数',
        defaultSecondary: '最高并发与优先渲染通道',
        monthlyReset: true,
      },
      colab: {
        included: true,
        defaultSummary: '旗舰 Colab 计算单元配额',
        defaultSecondary: '高优先级 GPU / TPU 资源访问',
        monthlyReset: true,
      },
      gemini: {
        included: true,
        defaultSummary: '顶配旗舰模型 + Deep Think 最高限额',
        defaultSecondary: '优先体验最新实验能力',
      },
      notebooklm: {
        included: true,
        defaultSummary: 'NotebookLM 顶配上限',
        defaultSecondary: '最高笔记本与音频概览额度',
      },
      antigravity: {
        included: true,
        defaultSummary: 'Ultra 20x 顶配编码额度',
        defaultSecondary: '5 小时滚动窗口刷新，极高并发余量',
      },
    },
    ecosystemPerks: [
      { name: 'Google Workspace 中的 Gemini', detail: '全套 Workspace 顶配 AI 特性', included: true },
      { name: 'YouTube Premium 个人会员', detail: '已包含个人会员权益', included: true },
      { name: '家庭组共享（最多 5 人）', detail: '支持共享 30 TB 云盘存储空间', included: true },
    ],
  },
};

export const PLAN_LIST: PlanDefinition[] = [
  PLAN_DEFINITIONS.free,
  PLAN_DEFINITIONS.plus,
  PLAN_DEFINITIONS.pro,
  PLAN_DEFINITIONS.ultra_5x,
  PLAN_DEFINITIONS.ultra_20x,
];

const BENEFIT_CATALOG_EN_TEXT: Record<
  BenefitId,
  Pick<BenefitCatalogItem, 'title' | 'subtitle' | 'openLabel' | 'claimLabel'>
> = {
  google_one: {
    title: 'Google One Storage & AI Credits',
    subtitle: 'Plan detection, cloud storage & monthly AI Credits',
    openLabel: 'Open Google One',
  },
  ai_studio: {
    title: 'Google AI Studio / Cloud Credits',
    subtitle: 'Cloud billing credits & monthly Developer credit',
    openLabel: 'Open Billing',
    claimLabel: 'Claim on Google Builders Hub',
  },
  flow: {
    title: 'Google Flow',
    subtitle: 'Monthly Veo video/image/music credits & daily bonus',
    openLabel: 'View Credits',
  },
  colab: {
    title: 'Google Colab',
    subtitle: 'Monthly GPU / TPU Compute Units balance',
    openLabel: 'Open Colab',
  },
  gemini: {
    title: 'Google Gemini Apps',
    subtitle: 'Flagship models & Deep Research (shared across web / app / desktop)',
    openLabel: 'Open Usage',
  },
  notebooklm: {
    title: 'NotebookLM',
    subtitle: 'Higher notebook limits, sources & Audio Overviews',
    openLabel: 'Open NotebookLM',
  },
  antigravity: {
    title: 'Google Antigravity',
    subtitle: 'AI coding agent quotas (Gemini & Claude/GPT 5h + weekly)',
    openLabel: 'Open Usage',
  },
  ecosystem: {
    title: 'Ecosystem Perks',
    subtitle: 'Workspace AI, YouTube Premium & Family Sharing',
    openLabel: 'View All Perks',
  },
};

const PLAN_EN_OVERRIDES: Record<
  PlanId,
  {
    name: string;
    tagline: string;
    monthlyPriceHint: string;
    benefits: Record<Exclude<BenefitId, 'ecosystem'>, { defaultSummary: string; defaultSecondary?: string }>;
    ecosystemPerks: Array<{ name: string; detail: string }>;
  }
> = {
  free: {
    name: 'Free',
    tagline: 'Basic free quotas for light usage',
    monthlyPriceHint: '$0 / mo',
    benefits: {
      google_one: { defaultSummary: '15 GB free storage', defaultSecondary: 'No monthly AI Credits' },
      ai_studio: { defaultSummary: 'Free tier API rate limits', defaultSecondary: 'No monthly Cloud credits' },
      flow: { defaultSummary: 'Basic trial access', defaultSecondary: 'Upgrade to unlock monthly credits' },
      colab: { defaultSummary: 'Free dynamic GPU / CPU', defaultSecondary: 'No fixed monthly Compute Units' },
      gemini: { defaultSummary: 'Standard models + limited trials', defaultSecondary: 'For everyday Q&A and writing' },
      notebooklm: { defaultSummary: 'Standard NotebookLM', defaultSecondary: 'Basic notebooks & audio limits' },
      antigravity: { defaultSummary: 'Free rolling quota', defaultSecondary: '5-hour rolling window (desktop)' },
    },
    ecosystemPerks: [
      { name: 'Gemini in Gmail / Docs / Sheets', detail: 'Requires Plus / Pro / Ultra' },
      { name: 'YouTube Premium Individual', detail: 'Included in select Ultra tiers' },
      { name: 'Family Sharing (up to 5)', detail: 'Individual only on Free' },
    ],
  },
  plus: {
    name: 'Google AI Plus',
    tagline: 'Entry AI subscription with cloud storage & monthly AI credits',
    monthlyPriceHint: '~$7.99 / mo',
    benefits: {
      google_one: { defaultSummary: '200 GB storage', defaultSecondary: 'Monthly AI Credits (~200 / mo)' },
      ai_studio: { defaultSummary: 'Developer starter quota', defaultSecondary: 'See Google One / Cloud billing' },
      flow: { defaultSummary: 'Shared monthly AI Credits', defaultSecondary: 'Usable in Flow creative tools' },
      colab: { defaultSummary: 'Free tier compute', defaultSecondary: 'Compute Units available pay-as-you-go' },
      gemini: { defaultSummary: 'Higher limits & Deep Research', defaultSecondary: 'Document & multimodal workflows' },
      notebooklm: { defaultSummary: 'NotebookLM Plus quotas', defaultSecondary: 'Higher audio & source limits' },
      antigravity: { defaultSummary: 'Plus coding quota', defaultSecondary: '5-hour rolling window (desktop)' },
    },
    ecosystemPerks: [
      { name: 'Gemini in Google Workspace', detail: 'Built-in AI for Gmail, Docs, Sheets' },
      { name: 'Family Sharing (up to 5)', detail: 'Share 200 GB storage' },
      { name: 'YouTube Premium Individual', detail: 'Not included (Ultra only)' },
    ],
  },
  pro: {
    name: 'Google AI Pro',
    tagline: 'Mainstream AI plan: 2 TB storage + AI Credits + monthly credits',
    monthlyPriceHint: '~$19.99 / mo',
    benefits: {
      google_one: { defaultSummary: '2 TB storage', defaultSecondary: 'Monthly AI Credits (~1,000 / mo)' },
      ai_studio: { defaultSummary: '$10 / mo Cloud & AI Studio credit', defaultSecondary: 'Remember to claim & use monthly' },
      flow: { defaultSummary: '1,000 shared monthly AI Credits', defaultSecondary: 'Supports Veo video & image generation' },
      colab: { defaultSummary: 'Colab Pro Compute Units (~200 / mo)', defaultSecondary: 'Check Colab resources for live balance' },
      gemini: { defaultSummary: 'Flagship Pro models + Deep Research', defaultSecondary: '1M context & deep analysis' },
      notebooklm: { defaultSummary: 'NotebookLM Plus (5x limits)', defaultSecondary: 'More notebooks, sources & podcasts' },
      antigravity: { defaultSummary: 'Pro coding quota', defaultSecondary: '5-hour rolling window (desktop)' },
    },
    ecosystemPerks: [
      { name: 'Gemini in Google Workspace', detail: 'AI across Gmail, Docs, Slides & Meet' },
      { name: 'Family Sharing (up to 5)', detail: 'Share 2 TB storage & eligible perks' },
      { name: 'YouTube Premium Individual', detail: 'Not included (Ultra only)' },
    ],
  },
  ultra_5x: {
    name: 'Google AI Ultra (5x)',
    tagline: 'Power creators & developers: large AI Credits + 30 TB storage',
    monthlyPriceHint: 'Ultra tier',
    benefits: {
      google_one: { defaultSummary: '30 TB storage', defaultSecondary: 'High monthly AI Credits (~12,500+ / mo)' },
      ai_studio: { defaultSummary: '~$40–$50 / mo Cloud & AI Studio credit', defaultSecondary: 'Resets monthly — use before expiry' },
      flow: { defaultSummary: 'High monthly Veo / Flow credits', defaultSecondary: 'Higher resolution & priority queue' },
      colab: { defaultSummary: 'Colab Pro+ Compute Units (~500 / mo)', defaultSecondary: 'Priority high-VRAM GPUs' },
      gemini: { defaultSummary: 'Top-priority models + Deep Think / Research', defaultSecondary: 'Significantly higher daily limits' },
      notebooklm: { defaultSummary: 'NotebookLM Ultra limits', defaultSecondary: 'Highest source capacity & clean exports' },
      antigravity: { defaultSummary: 'Ultra 5x coding quota', defaultSecondary: '5-hour rolling window with higher limits' },
    },
    ecosystemPerks: [
      { name: 'Gemini in Google Workspace', detail: 'Full top-tier Workspace AI suite' },
      { name: 'YouTube Premium Individual', detail: 'Ad-free & background playback included' },
      { name: 'Family Sharing (up to 5)', detail: 'Share 30 TB cloud storage' },
    ],
  },
  ultra_20x: {
    name: 'Google AI Ultra (20x)',
    tagline: 'Flagship tier: 20x quotas, massive creative credits & all perks',
    monthlyPriceHint: 'Ultra flagship',
    benefits: {
      google_one: { defaultSummary: '30 TB storage', defaultSecondary: 'Top monthly AI Credits (~25,000+ / mo)' },
      ai_studio: { defaultSummary: 'Up to $100 / mo Cloud & AI Studio credit', defaultSecondary: 'Resets monthly — avoid unused expiry' },
      flow: { defaultSummary: 'Flagship monthly Veo / Flow credits', defaultSecondary: 'Highest concurrency & priority rendering' },
      colab: { defaultSummary: 'Flagship Colab Compute Units', defaultSecondary: 'Top-priority GPU / TPU access' },
      gemini: { defaultSummary: 'Flagship models + max Deep Think limits', defaultSecondary: 'Early access to experimental features' },
      notebooklm: { defaultSummary: 'NotebookLM top-tier limits', defaultSecondary: 'Max notebooks & Audio Overview quota' },
      antigravity: { defaultSummary: 'Ultra 20x coding quota', defaultSecondary: '5-hour rolling window with max headroom' },
    },
    ecosystemPerks: [
      { name: 'Gemini in Google Workspace', detail: 'Full flagship Workspace AI features' },
      { name: 'YouTube Premium Individual', detail: 'Individual membership included' },
      { name: 'Family Sharing (up to 5)', detail: 'Share 30 TB cloud storage' },
    ],
  },
};

export function getBenefitCatalog(locale: Locale): Record<BenefitId, BenefitCatalogItem> {
  if (locale === 'zh') return BENEFIT_CATALOG;
  const out = {} as Record<BenefitId, BenefitCatalogItem>;
  for (const id of DEFAULT_CARD_ORDER) {
    out[id] = {
      ...BENEFIT_CATALOG[id],
      ...BENEFIT_CATALOG_EN_TEXT[id],
    };
  }
  return out;
}

export function getPlanDefinition(planId: PlanId, locale: Locale): PlanDefinition {
  const base = PLAN_DEFINITIONS[planId];
  if (locale === 'zh') return base;
  const en = PLAN_EN_OVERRIDES[planId];
  const benefits = {} as Record<Exclude<BenefitId, 'ecosystem'>, BenefitPlanMeta>;
  for (const key of Object.keys(base.benefits) as Array<Exclude<BenefitId, 'ecosystem'>>) {
    benefits[key] = {
      ...base.benefits[key],
      ...en.benefits[key],
    };
  }
  return {
    ...base,
    name: en.name,
    tagline: en.tagline,
    monthlyPriceHint: en.monthlyPriceHint,
    benefits,
    ecosystemPerks: base.ecosystemPerks.map((perk, idx) => ({
      ...perk,
      name: en.ecosystemPerks[idx]?.name ?? perk.name,
      detail: en.ecosystemPerks[idx]?.detail ?? perk.detail,
    })),
  };
}

export function getPlanList(locale: Locale): PlanDefinition[] {
  return PLAN_LIST.map((p) => getPlanDefinition(p.id, locale));
}
