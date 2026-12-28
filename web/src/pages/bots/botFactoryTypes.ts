export interface BotTemplateItem {
  id: string;
  name: string;
  role: string;
  summary: string;
  autonomy_level: string;
  tool_profile: string;
  cadence_hint: string;
  cooldown_mins: number;
  max_failures: number;
  notify_condition: string;
}

export interface BotBlueprintItem {
  id: string;
  name: string;
  role: string;
  workspace: string;
  tool_profile: string;
  autonomy_level: string;
  prompt: string;
  notify_condition: string;
  cadence_hint: string;
  cooldown_mins: number;
  memory_notes: string;
  consecutive_failures: number;
  max_failures: number;
  status: string;
  owner_account?: string;
  last_run_at?: string | null;
  last_outcome?: string | null;
  last_summary?: string | null;
}

export interface PatrolCardItem {
  id: string;
  workspace: string;
  title: string;
  check_prompt: string;
  status: string;
  last_checked_at?: string | null;
  last_result?: string | null;
}

export interface CliWorkerItem {
  id: string;
  workspace: string;
  engine: string;
  prompt: string;
  branch: string;
  status: string;
  preview_url: string;
  created_at: string;
}

export interface AIAccountOption {
  key: string;
  name: string;
  appName: string;
  accountNote: string;
  kind: 'oauth' | 'token' | 'legacy';
}

export const CADENCE_OPTIONS = [
  { label: '每 10 分钟', value: '10m', cron: '*/10 * * * *', mins: 10 },
  { label: '每 30 分钟', value: '30m', cron: '*/30 * * * *', mins: 30 },
  { label: '每 1 小时', value: '1h', cron: '0 * * * *', mins: 60 },
  { label: '每 4 小时', value: '4h', cron: '0 */4 * * *', mins: 240 },
  { label: '每天一次', value: 'daily', cron: '0 9 * * *', mins: 1440 },
] as const;

export type CadenceKey = (typeof CADENCE_OPTIONS)[number]['value'];

export const SIMPLE_TEMPLATE_COPY: Record<string, { title: string; desc: string }> = {
  'sre-watchdog': {
    title: '运维哨兵',
    desc: '自动盯住电脑负载、磁盘空间、端口与报错日志，正常静默，出异常才提醒你。',
  },
  'pm-guardian': {
    title: '项目管家',
    desc: '每天巡检项目进度与任务看板，发现卡住或待确认事项时推给你做选择。',
  },
  'nightly-coder': {
    title: '夜间研发',
    desc: '自动认领高优待办任务，在隔离分支里写代码跑测试，做完附上预览链接。',
  },
  'intel-curator': {
    title: '情报策展',
    desc: '定时收集你关注的技术与开源动态，自动去重后提炼 3 句话摘要。',
  },
  'desktop-rpa': {
    title: '桌面值守',
    desc: '后台静默检查指定软件窗口，不抢鼠标；出现异常弹窗才截图提醒你。',
  },
  'daily-chief-of-staff': {
    title: '晨间跨端参谋',
    desc: '汇总本机项目进度、主机健康与 Gemini 原生日历/邮件，每天生成今日优先行动简报。',
  },
  'ci-incident-responder': {
    title: 'CI / 告警定位',
    desc: '配合邮件秒级唤醒自动拉取工作区日志定位根因，建任务卡并推送一键拍板选项。',
  },
  'dep-radar': {
    title: '依赖与开源雷达',
    desc: '比对本机 Cargo.toml / package.json 与上游开源动态，追踪安全补丁与破坏性升级。',
  },
};
