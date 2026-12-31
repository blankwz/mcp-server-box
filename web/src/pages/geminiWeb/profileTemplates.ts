export interface WebAiSiteProfile {
  id: string;
  name: string;
  enabled: boolean;
  host_patterns: string[];
  ignore_path_regex: string;
  conversation_id_regex: string;
  selectors: Record<string, string[]>;
  behavior: {
    input_mode: string;
    submit_fallback_enter: boolean;
    stable_ms: number;
    poll_interval_ms: number;
    click_verify_hit: boolean;
    response_format: string;
    model_filter_regex?: string;
  };
  notes?: string;
}

export interface SelectorProbeEntry {
  matched: number;
  winning_selector: string;
}

export type SelectorProbeReport = Record<string, SelectorProbeEntry>;

export const SELECTOR_LABELS: Array<{ key: string; label: string; tip: string }> = [
  { key: 'input', label: '输入框 (input)', tip: '按优先级每行一个 CSS 选择器，用于定位消息输入框' },
  { key: 'send_button', label: '发送按钮 (send_button)', tip: '用于定位可点击的发送按钮' },
  { key: 'stop_button', label: '停止/生成中指示 (stop_button)', tip: '匹配到即视为 AI 正在输出中' },
  { key: 'user_query', label: '用户消息节点 (user_query)', tip: '用于统计/读取用户提问气泡' },
  { key: 'model_response', label: 'AI 回复节点 (model_response)', tip: '用于采集 AI 回复内容' },
  { key: 'model_label', label: '当前模型名称 (model_label)', tip: '用于读取当前选中的模型显示文本' },
  { key: 'model_switcher', label: '模型切换按钮 (model_switcher)', tip: '点击展开模型选择下拉菜单' },
  { key: 'model_menu_items', label: '模型下拉项 (model_menu_items)', tip: '匹配模型下拉菜单中的每个候选项' },
  { key: 'new_chat_button', label: '新建对话按钮 (new_chat_button)', tip: '点击开启全新空白上下文' },
  { key: 'sidebar_toggle', label: '侧边栏切换按钮 (sidebar_toggle)', tip: '折叠状态下展开历史会话侧边栏' },
  { key: 'sidebar_links', label: '侧边栏会话链接 (sidebar_links)', tip: '抓取左侧历史会话的 <a> 链接' },
  { key: 'sidebar_title', label: '会话标题子节点 (sidebar_title)', tip: '在会话链接内部提取标题文本的选择器' },
  {
    key: 'forbidden_ancestors',
    label: '防误触祖先区域 (forbidden_ancestors)',
    tip: '命中这些祖先容器的元素禁止点击（如底部账号卡）',
  },
];

export function createBlankProfile(index: number): WebAiSiteProfile {
  return {
    id: `custom_web_ai_${index}`,
    name: `自定义 Web AI #${index}`,
    enabled: false,
    host_patterns: ['example.com'],
    ignore_path_regex: '',
    conversation_id_regex: '/chat/([a-zA-Z0-9_-]+)',
    selectors: {
      input: ['textarea', '[contenteditable="true"]'],
      send_button: ['button[type="submit"]'],
      stop_button: ['button[aria-label*="Stop" i]'],
      user_query: [],
      model_response: [],
      model_label: [],
      model_switcher: [],
      model_menu_items: [],
      new_chat_button: [],
      sidebar_toggle: [],
      sidebar_links: [],
      sidebar_title: ['span', 'div'],
      forbidden_ancestors: ['footer', '[role="contentinfo"]'],
    },
    behavior: {
      input_mode: 'textarea',
      submit_fallback_enter: true,
      stable_ms: 1400,
      poll_interval_ms: 400,
      click_verify_hit: true,
      response_format: 'markdown_dom',
      model_filter_regex: '',
    },
    notes: '自定义站点配方；启用前请确认 Chrome 扩展 manifest 已包含该域名权限。',
  };
}
