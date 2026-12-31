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
    notes: '自定义站点配方；启用前请确认 Chrome 扩展已获该域名权限（扩展将自动动态注册脚本）。',
  };
}

export const PRESET_SITE_TEMPLATES: WebAiSiteProfile[] = [
  {
    id: 'chatgpt',
    name: 'ChatGPT Web',
    enabled: false,
    host_patterns: ['chatgpt.com', 'chat.openai.com'],
    ignore_path_regex: '^/(auth|gpts|settings)',
    conversation_id_regex: '/c/([a-zA-Z0-9_-]+)',
    selectors: {
      input: ['#prompt-textarea', 'div[contenteditable="true"][id="prompt-textarea"]', 'textarea'],
      send_button: ['button[data-testid="send-button"]', 'button[aria-label*="Send" i]'],
      stop_button: ['button[data-testid="stop-button"]', 'button[aria-label*="Stop" i]'],
      user_query: ['[data-message-author-role="user"]'],
      model_response: ['[data-message-author-role="assistant"] .markdown', '[data-message-author-role="assistant"]'],
      model_label: ['button[data-testid="model-switcher-dropdown-button"]'],
      model_switcher: ['button[data-testid="model-switcher-dropdown-button"]'],
      model_menu_items: ['[role="menuitem"]'],
      new_chat_button: ['a[href="/"]', 'button[aria-label*="New chat" i]'],
      sidebar_toggle: ['button[aria-label*="sidebar" i]'],
      sidebar_links: ['nav a[href*="/c/"]'],
      sidebar_title: ['div', 'span'],
      forbidden_ancestors: ['footer', '[data-testid="profile-button"]'],
    },
    behavior: {
      input_mode: 'contenteditable',
      submit_fallback_enter: true,
      stable_ms: 1500,
      poll_interval_ms: 400,
      click_verify_hit: true,
      response_format: 'markdown_dom',
      model_filter_regex: '',
    },
    notes: 'ChatGPT 预设模板（默认停用）。启用后请在扩展弹窗或站点页授予权限并使用「探测 DOM」校准。',
  },
  {
    id: 'claude',
    name: 'Claude Web',
    enabled: false,
    host_patterns: ['claude.ai'],
    ignore_path_regex: '^/(login|settings)',
    conversation_id_regex: '/chat/([a-zA-Z0-9_-]+)',
    selectors: {
      input: ['div.ProseMirror[contenteditable="true"]', '[contenteditable="true"]'],
      send_button: ['button[aria-label*="Send" i]', 'button[type="submit"]'],
      stop_button: ['button[aria-label*="Stop" i]'],
      user_query: ['[data-testid="user-message"]'],
      model_response: ['.font-claude-message', '[data-testid="assistant-message"]'],
      model_label: ['button[data-testid="model-selector-dropdown"]'],
      model_switcher: ['button[data-testid="model-selector-dropdown"]'],
      model_menu_items: ['[role="menuitem"]', '[role="option"]'],
      new_chat_button: ['a[href="/new"]', 'button[aria-label*="New chat" i]'],
      sidebar_toggle: ['button[aria-label*="sidebar" i]'],
      sidebar_links: ['nav a[href*="/chat/"]'],
      sidebar_title: ['span', 'div'],
      forbidden_ancestors: ['footer'],
    },
    behavior: {
      input_mode: 'contenteditable',
      submit_fallback_enter: true,
      stable_ms: 1500,
      poll_interval_ms: 400,
      click_verify_hit: true,
      response_format: 'markdown_dom',
      model_filter_regex: '',
    },
    notes: 'Claude 预设模板（默认停用）。启用后可使用「探测 DOM」一键核验选择器命中情况。',
  },
  {
    id: 'deepseek',
    name: 'DeepSeek Chat',
    enabled: false,
    host_patterns: ['chat.deepseek.com'],
    ignore_path_regex: '^/(sign_in|login)',
    conversation_id_regex: '/a/chat/s/([a-zA-Z0-9_-]+)',
    selectors: {
      input: ['textarea#chat-input', 'textarea'],
      send_button: ['div[role="button"][aria-disabled="false"]:has(svg)', 'button[type="submit"]'],
      stop_button: ['button[aria-label*="Stop" i]', 'button[aria-label*="停止"]'],
      user_query: ['.fbb737a4', '[data-role="user"]'],
      model_response: ['.ds-markdown', '.markdown-body'],
      model_label: [],
      model_switcher: [],
      model_menu_items: [],
      new_chat_button: ['a[href="/"]', 'div[role="button"][aria-label*="新对话"]'],
      sidebar_toggle: [],
      sidebar_links: ['a[href*="/a/chat/s/"]'],
      sidebar_title: ['div', 'span'],
      forbidden_ancestors: ['footer'],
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
    notes: 'DeepSeek 预设模板（默认停用）。',
  },
  {
    id: 'kimi',
    name: 'Kimi Web',
    enabled: false,
    host_patterns: ['www.kimi.com', 'kimi.moonshot.cn'],
    ignore_path_regex: '^/(login|settings)',
    conversation_id_regex: '/chat/([a-zA-Z0-9_-]+)',
    selectors: {
      input: ['div.chat-input-editor[contenteditable="true"]', '[contenteditable="true"]', 'textarea'],
      send_button: ['button.send-button', 'button[type="submit"]'],
      stop_button: ['button[aria-label*="停止"]', 'button[aria-label*="Stop" i]'],
      user_query: ['.segment-user', '[data-role="user"]'],
      model_response: ['.markdown', '.segment-assistant'],
      model_label: [],
      model_switcher: [],
      model_menu_items: [],
      new_chat_button: ['button[aria-label*="新建"]', 'a[href="/"]'],
      sidebar_toggle: [],
      sidebar_links: ['a[href*="/chat/"]'],
      sidebar_title: ['span', 'div'],
      forbidden_ancestors: ['footer'],
    },
    behavior: {
      input_mode: 'contenteditable',
      submit_fallback_enter: true,
      stable_ms: 1400,
      poll_interval_ms: 400,
      click_verify_hit: true,
      response_format: 'markdown_dom',
      model_filter_regex: '',
    },
    notes: 'Kimi 预设模板（默认停用）。',
  },
  {
    id: 'doubao',
    name: '豆包 Web',
    enabled: false,
    host_patterns: ['www.doubao.com'],
    ignore_path_regex: '^/(login|settings)',
    conversation_id_regex: '/chat/([a-zA-Z0-9_-]+)',
    selectors: {
      input: ['textarea[data-testid="chat_input_input"]', 'textarea', '[contenteditable="true"]'],
      send_button: ['button[data-testid="chat_input_send_button"]', 'button[type="submit"]'],
      stop_button: ['button[data-testid="chat_input_local_break_button"]', 'button[aria-label*="停止"]'],
      user_query: ['[data-testid="send_message"]'],
      model_response: ['[data-testid="receive_message"] .markdown', '[data-testid="receive_message"]'],
      model_label: [],
      model_switcher: [],
      model_menu_items: [],
      new_chat_button: ['[data-testid="create_conversation_button"]'],
      sidebar_toggle: [],
      sidebar_links: ['a[href*="/chat/"]'],
      sidebar_title: ['span', 'div'],
      forbidden_ancestors: ['footer'],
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
    notes: '豆包 Web 预设模板（默认停用）。',
  },
];

export function buildAiRepairPrompt(
  profile: WebAiSiteProfile,
  probeReport: SelectorProbeReport | null
): string {
  const host = (profile.host_patterns && profile.host_patterns[0]) || 'example.com';
  const failedKeys: string[] = [];
  const matchedSummary: string[] = [];
  if (probeReport) {
    for (const [k, entry] of Object.entries(probeReport)) {
      if (entry.matched === 0) {
        failedKeys.push(k);
      } else {
        matchedSummary.push(`- ${k}: matched=${entry.matched} (${entry.winning_selector || 'fallback'})`);
      }
    }
  }
  return [
    `请根据 web-ai-bridge-adapter 技能规范，帮我修复 mcp-server-box 的 Web AI 逆向桥接站点配方。`,
    ``,
    `目标站点：${profile.name} (id: ${profile.id}, host: https://${host})`,
    probeReport
      ? `DOM 实时探测未命中项（需优先修复）：${failedKeys.length > 0 ? failedKeys.join(', ') : '无（全部已命中）'}`
      : `提示：尚未运行实时 DOM 探测，请结合目标网页当前 DOM 结构全面核对选择器。`,
    ...(matchedSummary.length > 0 ? [`已命中项：\n${matchedSummary.join('\n')}`] : []),
    ``,
    `当前站点配方 JSON：`,
    '```json',
    JSON.stringify(profile, null, 2),
    '```',
    ``,
    `要求：`,
    `1. 保持 JSON 结构与字段名完全兼容 WebAiSiteProfile。`,
    `2. 优先使用稳定的语义属性（aria-label / data-testid / role / custom-element），避免脆弱哈希类名。`,
    `3. 直接输出更新后的完整单站点 JSON，方便我粘贴回控制台保存并热推送到 Chrome 扩展。`,
  ].join('\n');
}
