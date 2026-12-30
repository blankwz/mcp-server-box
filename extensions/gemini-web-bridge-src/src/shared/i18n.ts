import { createContext, useContext } from 'react';
import type { LanguageMode } from './types';

export type Locale = 'zh' | 'en';

export const LocaleContext = createContext<Locale>('zh');

export function detectSystemLocale(): Locale {
  try {
    if (typeof chrome !== 'undefined' && chrome.i18n?.getUILanguage) {
      const uiLang = chrome.i18n.getUILanguage();
      if (uiLang) return uiLang.toLowerCase().startsWith('zh') ? 'zh' : 'en';
    }
  } catch {
    // ignore outside extension runtime
  }
  try {
    const lang =
      (typeof navigator !== 'undefined' &&
        (navigator.languages?.[0] || navigator.language)) ||
      '';
    if (lang) return lang.toLowerCase().startsWith('zh') ? 'zh' : 'en';
  } catch {
    // ignore
  }
  return 'en';
}

export function resolveLocale(mode?: LanguageMode): Locale {
  if (mode === 'zh' || mode === 'en') return mode;
  return detectSystemLocale();
}

export function useLocale(): Locale {
  return useContext(LocaleContext);
}

export function pickText(locale: Locale, zh: string, en: string): string {
  return locale === 'en' ? en : zh;
}

/**
 * 将解析器与后台生成的中文摘要、重置时间与状态提示在英文界面下转为自然英文。
 * 中文模式下原样返回，避免破坏已缓存的展示习惯。
 */
export function localizeMetricText(
  text: string | undefined,
  locale: Locale
): string | undefined {
  if (!text || locale === 'zh') return text;

  return text
    // 1. 整句 / 固定长文案（优先匹配，防止被短词拆碎或重复拼接）
    .replace(
      /来自 Gemini 官方用量限额页（网页 \/ App \/ 桌面端共用）/g,
      'From Gemini official usage page (shared across Web / App / Desktop)'
    )
    .replace(/Gemini (Ultra|Pro|Plus) 权益已激活/g, 'Gemini $1 Active')
    .replace(/Google Gemini Apps 已登录/g, 'Google Gemini Apps signed in')
    .replace(/NotebookLM 已登录/g, 'NotebookLM signed in')
    .replace(
      /对话与音频播客共享滚动算力窗口 · 单来源上限 200 MB \/ 50 万字/g,
      'Shared rolling quota for chat & Audio Overviews · up to 200 MB / 500k words per source'
    )
    .replace(/来自官方用量对话框/g, 'From official usage dialog')
    .replace(/来自 Google Cloud 结算赠金明细页/g, 'From Google Cloud billing credits')
    .replace(/来自 Google Cloud 结算页/g, 'From Google Cloud Billing')
    .replace(/含每月 Developer 赠金/g, 'Includes monthly Developer credit')
    .replace(/含 \$300 欢迎\/试用赠金/g, 'Includes $300 welcome/trial credit')
    .replace(
      /需先创建\/绑定 Google Cloud 结算账号后返回福利页激活/g,
      'Create/link a Google Cloud billing account, then activate on Benefits page'
    )
    .replace(
      /打开 Cloud 结算赠金页可自动同步 \$300 \/ \$10 等精确余额/g,
      'Open Cloud Billing credits page to auto-sync exact balance'
    )
    .replace(
      /打开 Google Cloud 结算赠金页可顺路同步精确美元余额/g,
      'Open Google Cloud Billing credits page to sync exact USD balance'
    )
    .replace(/来自 AI Studio 页面可见信息/g, 'From AI Studio page')
    .replace(/建议月底前消耗，避免过期浪费/g, 'Use before month-end to avoid expiry')
    .replace(/来自 Google Flow 活动记录页/g, 'From Google Flow activity page')
    .replace(/来自 Google Flow 头像浮层实时余额/g, 'From Google Flow live balance')
    .replace(/来自 Antigravity Web (?:Models & )?Usage 实时额度/g, 'From Antigravity Web Usage')
    .replace(/（优先消耗·每日重置）/g, ' (used first · resets daily)')
    .replace(/Google 免费版 \(15 GB\)/g, 'Google Free (15 GB)')
    .replace(
      /Veo 视频 \/ 图片 \/ 音乐创作可用点数/g,
      'Usable for Veo video, image & music generation'
    )
    .replace(/请先在 Chrome 登录 Google 账号/g, 'Please sign in to Google in Chrome first')
    .replace(
      /页面结构暂未匹配到具体数值，可点击直达官网查看或手动校准/g,
      'Could not match exact values on this page. Click Open to check or Edit manually.'
    )
    .replace(
      /未读到赠金余额，可打开 Google Cloud 结算赠金页自动同步/g,
      'Credit balance not found. Open Google Cloud Billing credits to sync.'
    )
    .replace(
      /未读到 Antigravity (?:Models & )?Usage 额度，请点击「直达」查看/g,
      'Could not read Antigravity Usage. Click Open to check.'
    )
    .replace(
      /当前打开的是通用 AI 点数页，未包含 Flow 明细，请点「刷新」重新同步/g,
      'General AI credits page detected without Flow breakdown. Click Sync to retry.'
    )
    .replace(
      /未检测到 Flow 点数明细，可点击直达查看/g,
      'Flow credit breakdown not found. Click Open to check.'
    )
    .replace(
      /已访问 Gemini 用量页，可点击直达查看详情/g,
      'Visited Gemini usage page. Click Open for details.'
    )
    .replace(
      /未展开 Colab 资源面板，点击「刷新」或打开 Colab → 右上角「其他连接选项 → 查看资源」自动同步/g,
      'Colab resources panel not expanded. Click Sync or open Colab → View resources.'
    )
    .replace(
      /已访问 NotebookLM，暂未读取到用量信息/g,
      'Visited NotebookLM, usage info not detected yet.'
    )
    .replace(/正在自动跳转至 Cloud 赠金明细页…/g, 'Redirecting to Cloud billing credits…')
    .replace(
      /未能从后台标签页读取到内容，可点击直达官网查看/g,
      'Could not read background tab. Click Open to view directly.'
    )
    .replace(
      /后台同步中断，可点击直达官网查看/g,
      'Background sync interrupted. Click Open to view directly.'
    )
    .replace(/准备开始同步…/g, 'Preparing sync…')
    .replace(/同步完成/g, 'Sync complete')
    .replace(/同步过程发生异常/g, 'Sync encountered an error')
    .replace(/正在同步 (\d+\/\d+)[:：]\s*/g, 'Syncing $1: ')

    // 2. 带变量的解析器模板
    .replace(/Cloud 试用赠金剩余[:：]\s*/g, 'Cloud Trial Credit left: ')
    .replace(/Cloud 赠金剩余[:：]\s*/g, 'Cloud Credits left: ')
    .replace(/Cloud 有效赠金合计[:：]\s*/g, 'Active Cloud Credits: ')
    .replace(/（(\d+)\s*笔）/g, ' ($1 credits)')
    .replace(/试用剩\s*(\d+)\s*天/g, '$1d trial left')
    .replace(
      /待领取[:：]\s*每月\s*(.+?)\s*生成式 AI 与 Cloud 赠金/g,
      'Claimable: $1/mo GenAI & Cloud credit'
    )
    .replace(
      /已激活[:：]\s*每月\s*(.+?)\s*生成式 AI 与 Cloud 赠金/g,
      'Active: $1/mo GenAI & Cloud credit'
    )
    .replace(
      /可享每月\s*(.+?)\s*生成式 AI 与 Cloud 赠金/g,
      'Eligible for $1/mo GenAI & Cloud credit'
    )
    .replace(/赠金余额[:：]\s*/g, 'Credit balance: ')
    .replace(/可用赠金[:：]\s*/g, 'Available credit: ')
    .replace(/有效期至\s*/g, 'Valid until ')
    .replace(/当前订阅[:：]\s*/g, 'Current plan: ')
    .replace(/Flow 总可用点数[:：]\s*/g, 'Flow total available: ')
    .replace(/月度\s*([\d,]+\/[\d,]+)/g, 'Monthly $1')
    .replace(/Claude \/ GPT 模型[:：]\s*/g, 'Claude / GPT Models: ')
    .replace(/5h\s*剩\s*(\d{1,3})%/g, '5h $1% left')
    .replace(/每周剩\s*(\d{1,3})%/g, 'Weekly $1% left')
    .replace(/剩余\s*([\d,]+)\s*个\s*Google Flow\s*点数/g, '$1 Google Flow credits left')
    .replace(/可用[:：]\s*([\d.,]+)\s*个计算单元/g, 'Available: $1 Compute Units')
    .replace(/已订阅\s*/g, 'Subscribed: ')
    .replace(/使用率[:：]\s*/g, 'Usage rate: ')
    .replace(/您有\s*(\d+)\s*个有效会话/g, '$1 active session(s)')
    .replace(/已建\s*(\d+)\s*\/\s*(\d+)\s*个笔记本/g, '$1 / $2 notebooks')
    .replace(/当前已用\s*(\d+)%\s*\/\s*本周\s*(\d+)%/g, 'Current $1% used · Weekly $2% used')
    .replace(/当前已用\s*(\d+)%/g, 'Current $1% used')
    .replace(/每月\s*(\d{1,2})\s*日重置/g, 'Resets monthly on day $1')
    .replace(/\(来自 Gemini 页面\)/g, '(from Gemini)')

    // 3. 重置时间前缀（严格先匹配完整复合词，避免 "Weekly reset:Resets:" 重复）
    .replace(/当前窗口重置[:：]\s*/g, '5h reset: ')
    .replace(/每周限额重置[:：]\s*/g, 'Weekly reset: ')
    .replace(/当前重置[:：]\s*/g, 'Current reset: ')
    .replace(/每日重置[:：]\s*/g, 'Daily reset: ')
    .replace(/每周重置[:：]\s*/g, 'Weekly reset: ')
    .replace(/5h\s*重置[:：]\s*/g, '5h reset: ')
    .replace(/5h\s*窗口\s*/g, '5h reset: ')
    .replace(/每周限额\s*/g, 'Weekly reset: ')
    .replace(/下次重置[:：]\s*/g, 'Next reset: ')
    .replace(/重置时间[:：]\s*/g, 'Resets: ')

    // 4. 日期与相对时长（日期紧跟时钟时补空格，防止 12月3日1:43 -> 12/31:43）
    .replace(/(\d{1,2})\s*月\s*(\d{1,2})\s*日\s*(\d{1,2}:\d{2})/g, '$1/$2 $3')
    .replace(/(\d{1,2})\s*月\s*(\d{1,2})\s*日/g, '$1/$2')
    .replace(/预计\s*(\d{1,2}:\d{2})\s*前逐步恢复/g, 'est. recovery by $1')
    .replace(/(\d+)\s*天\s*(\d+)\s*小时后(?:恢复|重置)?/g, 'in $1d $2h')
    .replace(/(\d+)\s*小时\s*(\d+)\s*分钟?后(?:恢复|重置)?/g, 'in $1h $2m')
    .replace(/(\d+)\s*天后(?:恢复|重置)?/g, 'in $1d')
    .replace(/(\d+)\s*小时后(?:恢复|重置)?/g, 'in $1h')
    .replace(/(\d+)\s*分钟?后(?:恢复|重置)?/g, 'in $1m')
    .replace(/(\d+)\s*秒后(?:恢复|重置)?/g, 'in $1s')
    .replace(/后恢复/g, '')

    // 5. 剩余短词兜底
    .replace(/本月已用\s*/g, 'Used this month: ')
    .replace(/已用\s*/g, 'Used ')
    .replace(/剩余\s*(\d+)\s*天/g, '$1d left')
    .replace(/剩余\s*/g, 'Remaining ')
    .replace(/总可用\s*/g, 'Total available ')
    .replace(/总计\s*/g, 'Total ')
    .replace(/待领取\s*/g, 'Claimable ')
    .replace(/今日赠送/g, 'Daily bonus')
    .replace(/月度点数/g, 'Monthly credits')
    .replace(/额外\s*AI\s*点数/g, 'Extra AI credits')
    .replace(/计算单元/g, 'Compute Units')
    .replace(/云盘空间/g, 'storage')
    .replace(/个人笔记本/g, 'notebooks')
    .replace(/个笔记本/g, ' notebooks')
    .replace(/点数/g, ' credits')
    .replace(/点/g, ' credits')
    .replace(/单元/g, ' units')
    .replace(/5\s*小时滚动窗口/g, '5h rolling window')
    .replace(/5\s*小时窗口/g, '5h window')
    .replace(/当前窗口/g, 'Current window')
    .replace(/\/小时/g, '/hr')
    .replace(/\/分钟/g, '/min')
    .replace(/\/天/g, '/day')
    .replace(/\/月/g, '/mo')
    .replace(/：/g, ': ')
    .replace(/（/g, ' (')
    .replace(/）/g, ')')
    .replace(/\s+/g, ' ')
    .trim();
}
