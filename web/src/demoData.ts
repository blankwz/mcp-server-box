import { buildDefaultDesktopPolicy, buildRecommendedPolicyReset } from './pages/tools/policyHelpers';

/**
 * Synthetic-only demo data for `?demo=1` URL mode.
 * Returns zero real workspace paths, device names, tokens, or network calls.
 */
export function resolveDemoApiResponse(path: string, method: string): unknown {
  const cleanPath = path.split('?')[0];
  const upperMethod = (method || 'GET').toUpperCase();

  if (upperMethod !== 'GET' && upperMethod !== 'HEAD') {
    throw new Error('演示模式 (?demo=1) 下已禁止写操作，不会修改真实服务状态');
  }

  if (cleanPath === '/api/admin/auth-status') {
    return { initialized: true, username: 'demo-admin', version: '0.43.30-demo' };
  }

  if (cleanPath === '/api/admin/status') {
    return {
      version: '0.43.30-demo',
      dev_mode: false,
      bind: '127.0.0.1:8787',
      started_at: new Date(Date.now() - 3600 * 4 * 1000).toISOString(),
      uptime_secs: 14400,
      mode: 'readwrite',
      kill_switch: false,
      workspace_count: 2,
      active_token_count: 3,
      running_processes: 1,
      enabled_plugins: [
        'builtin:ai-chat',
        'builtin:sessions-usage',
        'builtin:magpie-gateway',
        'builtin:quick-phrases',
        'builtin:tunnel',
        'builtin:protocol-bridge',
        'builtin:rustxng',
        'builtin:ops-toolbox',
        'builtin:channels',
        'builtin:bot-factory',
        'builtin:gemini-api',
        'builtin:gemini-web',
      ],
      plugin_count: 12,
      tunnel: {
        running: true,
        auto_start: true,
        public_url: 'https://demo-home.example.com',
        tunnel_state: 'connected',
      },
    };
  }

  if (cleanPath === '/api/admin/settings') {
    return {
      username: 'demo-admin',
      session_ttl_hours: 24,
      bind: '127.0.0.1:8787',
      host: '127.0.0.1',
      port: 8787,
      active_bind: '127.0.0.1:8787',
      restart_required: false,
      ip_whitelist: ['127.0.0.1/32'],
      lan_interfaces: [],
      config_path: '/demo/config.toml',
      db_path: '/demo/state.sqlite',
      os: 'windows',
      arch: 'x86_64',
      mcp_title: 'McpHome Demo',
    };
  }

  if (cleanPath === '/api/admin/workspaces') {
    return [
      {
        name: 'demo-app',
        path: '/demo/workspaces/demo-app',
        permission: 'RW',
        description: 'Synthetic demo web application workspace',
        aliases: ['demo'],
      },
      {
        name: 'docs-handbook',
        path: '/demo/workspaces/docs-handbook',
        permission: 'RO',
        description: 'Read-only documentation archive',
        aliases: ['docs'],
      },
    ];
  }

  if (cleanPath === '/api/admin/tokens') {
    return [
      {
        id: 'tok_demo_1',
        name: 'claude-code-demo',
        policy_id: 'medium',
        enabled: true,
        revoked: false,
        allow_url_token: false,
        allow_basic_auth: false,
        allowed_workspaces: ['demo-app'],
        created_at: new Date(Date.now() - 86400 * 3 * 1000).toISOString(),
      },
      {
        id: 'tok_demo_2',
        name: 'cursor-demo',
        policy_id: 'low',
        enabled: true,
        revoked: false,
        allow_url_token: true,
        allow_basic_auth: false,
        allowed_workspaces: ['demo-app', 'docs-handbook'],
        created_at: new Date(Date.now() - 86400 * 1 * 1000).toISOString(),
      },
    ];
  }

  if (cleanPath === '/api/admin/diagnostics/health') {
    return {
      local_ok: true,
      local_port: 8787,
      local_status: 'healthy',
      public_mode: 'local_only',
      public_configured: false,
      public_tunnel_connected: false,
      public_discovery_ok: null,
      public_status: 'local_only',
      checked_at: new Date().toISOString(),
    };
  }

  if (cleanPath === '/api/admin/diagnostics/export') {
    return {
      schema_version: '1.0',
      exported_at: new Date().toISOString(),
      app_version: '0.38.0',
      os: 'demo',
      arch: 'x86_64',
      privacy_notice:
        'Excludes raw logs, local paths, public URLs/IPs, credentials, commands, and tool inputs/outputs.',
      dual_health: {
        local_ok: true,
        local_port: 8787,
        local_status: 'healthy',
        public_mode: 'local_only',
        public_configured: false,
        public_tunnel_connected: false,
        public_discovery_ok: null,
        public_status: 'local_only',
        checked_at: new Date().toISOString(),
      },
      config_summary: {
        schema_version: 2,
        security_mode: 'readonly',
        kill_switch_active: false,
        workspace_count: 2,
        token_count: 2,
        active_token_count: 2,
        url_token_enabled_count: 1,
        basic_auth_enabled_count: 0,
        tunnel_mode: 'local_only',
      },
      checks: [
        { code: 'local_healthz', level: 'pass', passed: true },
        { code: 'workspaces_configured', level: 'pass', passed: true },
        { code: 'active_tokens_present', level: 'pass', passed: true },
        { code: 'mcp_schema_valid', level: 'pass', passed: true },
      ],
      audit_summary_24h: { window_hours: 24, total_calls: 12, error_calls: 0, blocked_calls: 0 },
    };
  }

  if (cleanPath === '/api/admin/tunnel/status') {
    return {
      mode: 'local_only',
      external_public_url: '',
      running: false,
      configured_bin_path: '',
      resolved_bin_path: null,
      candidates: [],
      data_dir: './tunnel-data',
      allow_origin: '*',
      auto_start: false,
      local_port: 8787,
      public_url: null,
      tunnel_state: 'local_only',
      configured_protocol: 'auto',
      effective_protocol: 'local_only',
      fallback_to_http2: false,
      restart_attempts: 0,
    };
  }

  if (cleanPath === '/api/admin/diagnostics/wire') {
    return {
      armed: false,
      armed_at: null,
      note: null,
      last_capture: {
        captured_at: new Date(Date.now() - 120 * 1000).toISOString(),
        method: 'POST',
        path: '/mcp',
        status: 200,
        duration_ms: 18,
        header_names: ['accept', 'authorization', 'content-type', 'mcp-session-id'],
        has_mcp_session_id: true,
        request_content_type: 'application/json',
        response_content_type: 'text/event-stream',
        request_content_length: 256,
        note: 'Synthetic demo capture',
      },
    };
  }

  if (
    cleanPath === '/api/admin/audits' ||
    cleanPath === '/api/admin/inflight' ||
    cleanPath === '/api/admin/snapshots'
  ) {
    return [];
  }

  if (cleanPath === '/api/admin/sessions') {
    return { sessions: [] };
  }

  if (cleanPath === '/api/admin/sessions/usage') {
    return {
      totals: {
        calls: 0,
        errors: 0,
        input_tokens: 0,
        output_tokens: 0,
        cache_read: 0,
        cache_write: 0,
        cache_write_1h: 0,
        reasoning_tokens: 0,
        all_tokens: 0,
        no_cache_tokens: 0,
        cache_covered_calls: 0,
        cache_unknown_calls: 0,
        hit_rate: null,
        cost_usd: 0,
      },
      by_model: [],
      by_day: [],
    };
  }

  if (cleanPath === '/api/admin/sessions/requests') {
    return { items: [], total: 0 };
  }

  if (cleanPath === '/api/admin/plugins') {
    const mkBuiltin = (id: string, name: string, summary_zh: string, kind = 'page') => ({
      id,
      spec: `builtin:${id}`,
      name,
      version: '0.43.30',
      description: summary_zh,
      summary_zh,
      kind,
      builtin: true,
      enabled: true,
      icon: id,
      page: { path: `/${id}`, title: name },
      panels: [],
      panel_urls: [],
      permissions: [],
      options: {},
      default_options: {},
      page_token: null,
      page_url: null,
      tools: [],
      source_type: 'builtin',
      load_error: null,
    });
    return {
      plugins: [
        mkBuiltin('ai-chat', 'AI 对话', '多模型对话与工具调用工作台'),
        mkBuiltin('sessions-usage', '会话与用量', 'MCP 会话树与 Token 费用统计'),
        mkBuiltin('magpie-gateway', 'Magpie 网关', '本地多模型路由与额度网关', 'provider'),
        mkBuiltin('quick-phrases', '快捷短语', '全局热键与常用指令短语展开'),
        mkBuiltin('tunnel', '内网穿透', 'Cloudflare 隧道、端口预览与外链分享'),
        mkBuiltin('protocol-bridge', '协议桥接', 'OpenAPI / REST 与 SSE 协议桥接'),
        mkBuiltin('rustxng', 'RustXNG 搜索', '本地自托管多引擎聚合搜索边车', 'tools'),
        mkBuiltin('ops-toolbox', '运维工具箱', 'AI 巡检任务、人工审批脚本与报告中心'),
        mkBuiltin('channels', 'IM 渠道', 'Telegram、飞书、钉钉、企业微信双向消息渠道'),
        mkBuiltin('bot-factory', 'Bot 工厂', '多角色巡检蓝图与定时调度中心'),
        mkBuiltin('gemini-api', 'Gemini API CLI', '本地 Gemini 官方 CLI 与媒体生成'),
        mkBuiltin('gemini-web', 'Gemini Web 桥接', '本地 Gemini Web 多账号桥接边车', 'provider'),
      ],
    };
  }

  if (cleanPath === '/api/admin/plugins/meta') {
    return { plugins_dir: '/demo/plugins', plugin_count: 12 };
  }

  if (cleanPath === '/api/admin/plugins/discover') {
    return {
      source: '内置离线目录',
      mirrors_cn: false,
      npm_registry: '',
      items: [
        {
          spec: '@magpie-community/page-feishu-sidebar',
          name: 'Feishu Sidebar 飞书侧边栏',
          description: '生成 AppLink 在飞书桌面端左侧边栏直接打开与使用网关。',
          summary_zh: '生成 AppLink 在飞书桌面端左侧边栏直接打开与使用网关。',
          kind: 'page',
          icon: 'feishu',
          installed: false,
          official: true,
        },
        {
          spec: '@magpie-community/page-chat',
          name: 'Magpie Chat 多模型对话',
          description: '支持连接本地 MCP 工具、指令与技能进行多模型流式对话。',
          summary_zh: '支持连接本地 MCP 工具、指令与技能进行多模型流式对话。',
          kind: 'page',
          icon: 'ai-chat',
          installed: false,
          official: true,
        },
        {
          spec: '@magpie-community/page-usage',
          name: 'Usage Glance 用量速览',
          description: '展示今日/7天/30天调用量、Token、费用与 Top 模型排行。',
          summary_zh: '展示今日/7天/30天调用量、Token、费用与 Top 模型排行。',
          kind: 'page',
          icon: 'sessions-usage',
          installed: false,
          official: true,
        },
        {
          spec: '@magpie-community/page-free-tokens',
          name: 'Free Tokens 免费额度',
          description: '汇总可用免费 Token 额度与快速配置指引。',
          summary_zh: '汇总可用免费 Token 额度与快速配置指引。',
          kind: 'page',
          icon: 'free-tokens',
          installed: false,
          official: true,
        },
        {
          spec: '@magpie-community/tools-search1api',
          name: 'Search1API 搜索工具',
          description: '为所有 MCP 客户端提供联网搜索与网页抓取工具。',
          summary_zh: '为所有 MCP 客户端提供联网搜索与网页抓取工具。',
          kind: 'tools',
          icon: 'rustxng',
          installed: false,
          official: true,
        },
        {
          spec: '@magpie-community/middleware-word-guard',
          name: 'Word Guard 敏感词过滤',
          description: '对请求与响应中的敏感词和正则模式进行拦截或脱敏。',
          summary_zh: '对请求与响应中的敏感词和正则模式进行拦截或脱敏。',
          kind: 'middleware',
          icon: 'word-guard',
          installed: false,
          official: true,
        },
      ],
    };
  }

  if (cleanPath === '/api/admin/plugins/local-magpie') {
    return { found: false, plugins: [] };
  }

  if (cleanPath === '/api/admin/ops/overview') {
    return {
      tasks: [],
      reports: [],
      smtp: {
        enabled: false,
        host: '',
        port: 587,
        username: '',
        password: '',
        has_password: false,
        from_email: '',
        default_to: '',
        use_starttls: true,
      },
      webhook_url: '',
      magpie_configured: false,
      models: [],
    };
  }

  if (cleanPath === '/api/admin/channels/overview') {
    return {
      channels: [],
      messages: [],
      magpie_channel_plugins: [],
    };
  }

  if (cleanPath === '/api/admin/channels/market') {
    return { items: [], installed_specs: [] };
  }

  if (cleanPath === '/api/admin/rustxng/status') {
    return {
      plugin_enabled: true,
      config: {
        enabled: false,
        port: 18080,
        auto_start: false,
        bin_path: '',
        external_url: '',
        timeout_secs: 15,
      },
      status: {
        running: false,
        reachable: false,
        url: 'http://127.0.0.1:18080',
        pid: null,
        resolved_bin: null,
        last_error: null,
      },
    };
  }

  if (cleanPath === '/api/admin/gemini-web/status') {
    return {
      installed: true,
      running: true,
      managed_by_sidecar: false,
      mode: 'extension',
      backend_mode: 'extension',
      extension_connected: true,
      extension_tabs: [
        {
          tab_id: 101,
          url: 'https://gemini.google.com/app/demo_session_1',
          title: 'Gemini · Demo Workspace',
          model: '2.5 Pro',
          busy: false,
          connection_id: 'conn_demo_1',
          client_id: 'chrome_demo_1',
          browser_label: 'Chrome · Demo',
          site_id: 'gemini',
          queue_depth: 0,
        },
      ],
      extension_token: 'demo-ext-token',
      extension_ws_url: 'ws://127.0.0.1:8787/ws/gemini-web',
      base_url: 'http://127.0.0.1:18007',
      admin_ui_url: 'http://127.0.0.1:18007/admin',
      bridge_base_path: '/v1/gemini-web',
      bin_path: null,
      configured_bin_path: '',
      auth_dir: '/demo/gemini-web-auth',
      port: 18007,
      external_url: '',
      default_model: 'gemini-2.5-pro',
      default_thinking_level: 'medium',
      context_limit: null,
      continue_session: true,
      auto_start: false,
      cdp_address: '127.0.0.1:9222',
      timeout_secs: 180,
      pid: null,
      reachable: true,
      total_models: 3,
      available_models: 3,
      unavailable_models: 0,
      last_error: null,
    };
  }

  if (cleanPath === '/api/admin/gemini-web/models') {
    return {
      models: [
        {
          id: 'gemini-2.5-pro',
          display_name: 'Gemini 2.5 Pro (Web)',
          thinking_levels: ['low', 'medium', 'high'],
          input_modalities: ['text', 'image'],
          context_window: 1000000,
          max_tokens: 65536,
          available_account_count: 1,
        },
        {
          id: 'gemini-2.5-flash',
          display_name: 'Gemini 2.5 Flash (Web)',
          thinking_levels: ['off', 'low', 'medium'],
          input_modalities: ['text', 'image'],
          context_window: 1000000,
          max_tokens: 65536,
          available_account_count: 1,
        },
      ],
      unavailable: [],
      excluded_by_limit: [],
    };
  }

  if (cleanPath === '/api/admin/gemini-web/accounts') {
    return {
      total: 1,
      available: 1,
      accounts: [
        {
          account_id: 'demo_acc_1',
          email: 'demo@example.com',
          tier: 'Pro',
          state: 'ready',
          enabled: true,
          models: ['gemini-2.5-pro', 'gemini-2.5-flash'],
        },
      ],
    };
  }

  if (cleanPath === '/api/admin/gemini-web/gems') {
    return { items: [] };
  }

  if (cleanPath === '/api/admin/gemini-web/doctor') {
    return {
      ok: true,
      drift_detected: false,
      live_models: 3,
      unavailable_models: 0,
    };
  }

  if (cleanPath === '/api/admin/gemini-web/extension/profiles') {
    return {
      ok: true,
      file_path: '/demo/web_ai_profiles.json',
      profiles: [
        {
          id: 'gemini',
          name: 'Google Gemini (Demo)',
          enabled: true,
          host_patterns: ['gemini.google.com'],
          ignore_path_regex: '^/(settings|updates)',
          conversation_id_regex: '/app/([a-zA-Z0-9_-]+)',
          selectors: {
            input: ['rich-textarea .ql-editor'],
            send_button: ['button.send-button'],
            stop_button: ['button.stop-button'],
            user_query: ['user-query'],
            model_response: ['model-response'],
            model_label: ['[data-test-id="bard-mode-menu-button"]'],
            model_switcher: ['[data-test-id="bard-mode-menu-button"]'],
            model_menu_items: ['[role="menuitem"]'],
            new_chat_button: ['[data-test-id="new-chat-button"]'],
            sidebar_toggle: ['[data-test-id="side-nav-menu-button"]'],
            sidebar_links: ['a[href*="/app/"]'],
            sidebar_title: ['span', 'div'],
            forbidden_ancestors: ['footer', '[role="contentinfo"]'],
          },
          behavior: {
            input_mode: 'quill_paragraphs',
            submit_fallback_enter: true,
            stable_ms: 1400,
            poll_interval_ms: 400,
            click_verify_hit: true,
            response_format: 'markdown_dom',
            model_filter_regex: '',
          },
          notes: '演示站点配方',
        },
      ],
    };
  }

  if (/^\/api\/admin\/gemini-web\/extension\/tabs\/\d+\/sessions$/.test(cleanPath)) {
    return {
      ok: true,
      data: {
        current_cid: 'demo_session_1',
        current_url: 'https://gemini.google.com/app/demo_session_1',
        sessions: [
          {
            id: 'demo_session_1',
            title: 'Demo Gemini Web 对话',
            url: 'https://gemini.google.com/app/demo_session_1',
            active: true,
          },
          {
            id: 'demo_session_2',
            title: '架构评审记录',
            url: 'https://gemini.google.com/app/demo_session_2',
            active: false,
          },
        ],
      },
    };
  }

  if (/^\/api\/admin\/gemini-web\/extension\/tabs\/\d+\/messages$/.test(cleanPath)) {
    return {
      ok: true,
      data: {
        cid: 'demo_session_1',
        title: 'Demo Gemini Web 对话',
        messages: [
          { role: 'user', content: '@McpHome 请帮我检查 demo-app 的整体状态。' },
          {
            role: 'assistant',
            content: '已通过 Chrome 扩展直连读取演示状态：`demo-app` 运行正常，无阻塞告警。',
          },
        ],
      },
    };
  }

  if (/^\/api\/admin\/gemini-web\/extension\/tabs\/\d+\/models$/.test(cleanPath)) {
    return {
      ok: true,
      data: {
        current: '2.5 Pro',
        models: ['2.5 Pro', '2.5 Flash', 'Thinking'],
      },
    };
  }

  if (cleanPath === '/api/admin/gemini-api/status') {
    return {
      plugin_enabled: true,
      installed: false,
      version: null,
      binary_path: null,
      api_key_configured: false,
      default_model: 'gemini-2.5-flash',
      timeout_secs: 120,
    };
  }

  if (cleanPath === '/api/admin/protocol-bridge/rest-tools') {
    return [];
  }

  if (cleanPath === '/api/admin/quick-phrases') {
    return { enabled: true, hotkey: 'Ctrl+Alt+Space', items: [] };
  }

  if (cleanPath === '/api/admin/magpie/config') {
    return {
      enabled: false,
      base_url: 'http://127.0.0.1:3425',
      has_api_key: false,
      default_model: '',
      allowed_models: [],
    };
  }

  if (cleanPath === '/api/admin/magpie/toggle') {
    return {
      saved: true,
      enabled: true,
      base_url: 'http://127.0.0.1:3425',
    };
  }

  if (cleanPath === '/api/admin/chat/providers') {
    return {
      magpie_enabled: true,
      magpie_ok: true,
      magpie_error: null,
      base_url: 'http://127.0.0.1:3425',
      default_model: 'gemini-2.5-pro',
      custom_instructions: '',
      models: [
        { id: 'gemini-2.5-pro', display_name: 'Gemini 2.5 Pro', magpie_label: 'Magpie' },
        { id: 'claude-3-7-sonnet', display_name: 'Claude 3.7 Sonnet', magpie_label: 'Magpie' },
        { id: 'gpt-4o', display_name: 'GPT-4o', magpie_label: 'Magpie' },
      ],
      cli_providers: [],
    };
  }

  if (cleanPath === '/api/admin/chat/threads') {
    return { threads: [] };
  }

  if (/^\/api\/admin\/workspaces\/[^/]+\/tasks$/.test(cleanPath)) {
    return {
      tasks: [
        {
          id: 'T-001',
          title: '统一 Chat Hub 对话工作台验收',
          status: 'in_progress',
          priority: 'high',
        },
      ],
    };
  }

  if (/^\/api\/admin\/workspaces\/[^/]+\/files$/.test(cleanPath)) {
    return {
      files: [
        { path: 'README.md', size: 2048 },
        { path: 'src/main.ts', size: 4096 },
      ],
    };
  }

  if (cleanPath === '/api/admin/oauth-clients') {
    return [
      {
        client_id: 'demo_oauth_1',
        name: 'Gemini Web AI',
        app_name: 'Gemini 网页版',
        account: 'demo@example.com',
        client_secret_prefix: 'mcp_demo_****',
        default_policy_id: 'full',
        allowed_workspaces: ['demo-app'],
        redirect_uris: ['https://gemini.google.com/callback'],
        auto_approve: false,
        created_at: new Date(Date.now() - 86400 * 5 * 1000).toISOString(),
        last_used_at: new Date(Date.now() - 600 * 1000).toISOString(),
        today_calls: 12,
        total_calls: 128,
      },
    ];
  }

  if (cleanPath === '/api/admin/bots/messages') {
    const now = new Date().toISOString();
    return {
      items: [
        {
          id: 1,
          dispatch_id: 'D-DEMO-001',
          workspace: 'demo-app',
          bot_id: 'BOT-DEMO-1',
          bot_name: '项目管家',
          stage: 'prompt',
          sender: 'user',
          content: '检查 demo-app 今日构建与待办任务状态',
          status: 'done',
          created_at: now,
        },
        {
          id: 2,
          dispatch_id: 'D-DEMO-001',
          workspace: 'demo-app',
          bot_id: 'BOT-DEMO-1',
          bot_name: '项目管家',
          stage: 'done',
          sender: 'bot',
          content: '演示巡检完成：demo-app 构建正常，1 项任务进行中。',
          status: 'done',
          created_at: now,
        },
      ],
    };
  }

  if (cleanPath === '/api/admin/policies') {
    const mk = (id: 'low' | 'medium' | 'full', name: string, description: string) =>
      buildRecommendedPolicyReset({
        id,
        name,
        level: id,
        description,
        enabled_tools: {},
        shell_whitelist: [],
        proc_whitelist: [],
        allowed_apps: [],
        allowed_services: [],
        desktop_policy: buildDefaultDesktopPolicy(id),
        default_upstream_mode: 'deny_all',
        upstream_rules: {},
      });
    return {
      max_output_bytes: 32768,
      shell_timeout_secs: 30,
      blocked_command_patterns: ['npm publish', 'docker rm'],
      policies: [
        mk('low', '低权限 · 只读排查', '仅允许只读文件检索、环境检查与系统排查，禁止一切写入与命令执行。'),
        mk('medium', '中权限 · 日常开发', '开放代码读写与增量补丁（每次写入自动快照可回滚），可按需放行开发命令。'),
        mk('full', '全权限 · 完整运维', '开放读写、白名单命令与持久终端、后台服务及受控桌面操作。'),
      ],
    };
  }

  if (cleanPath === '/api/admin/approvals') {
    return { enabled: true, pending: [] };
  }

  if (cleanPath === '/api/admin/security/guards') {
    return {
      redaction: {
        enabled: true,
        redact_secrets: true,
        redact_pii: true,
        custom_patterns: [],
        allowlist: [],
      },
      approval: {
        enabled: true,
        timeout_secs: 60,
        require_approval_tools: ['fs_delete', 'desktop_input', 'sys_service_control'],
        require_approval_keywords: ['rm -rf', '--force'],
        desktop_notify: true,
        webhook_url: '',
        notify_im: true,
        allow_oneshot_whitelist_override: true,
      },
      sandbox: {
        protect_escape_paths: true,
        allow_git_config_write: false,
        extra_protected_paths: [],
        structured_violation_feedback: true,
        mode: 'off',
        apply_to_shell: true,
        apply_to_workers: true,
        apply_to_upstreams: true,
        srt_binary: 'srt',
        deny_read_paths: ['~/.ssh', '~/.aws'],
        allow_write_extra: [],
        outbound_proxy: {
          enabled: false,
          bind_port: 0,
          allowed_domains: ['github.com', '*.github.com', 'registry.npmjs.org'],
          denied_domains: [],
          block_private_ips: true,
          ask_via_approval: true,
        },
      },
      sandbox_capabilities: {
        os: 'windows',
        seatbelt_available: false,
        bwrap_available: false,
        srt_available: false,
        srt_binary: 'srt',
        native_recommended: false,
        proxy_running: false,
        proxy_addr: null,
        notes: 'Windows 默认采用应用层高危路径防篡改与本机出站代理保护',
      },
      sandbox_proxy_events: [],
      max_requests_per_minute: 0,
      allowed_hosts: [],
      local_nic_ips: ['127.0.0.1', '192.168.1.10'],
      max_output_bytes: 32768,
      desktop_blocked_window_keywords: ['网银', '支付宝', '微信支付', '密码管理', 'online banking'],
      pending_approvals: [],
      session_approved: [],
    };
  }

  if (cleanPath === '/api/admin/skills') {
    return {
      enabled: true,
      paths: ['~/.mcp-server-box/skills'],
      disabled_skills: [],
      managed_dir: '~/.mcp-server-box/skills',
      skills: [
        {
          name: 'release-checklist',
          description: '发版前自动执行类型检查、单元测试与构建核验清单',
          path: '~/.mcp-server-box/skills/release-checklist/SKILL.md',
          source_dir: '~/.mcp-server-box/skills',
          workspace: null,
          files: ['SKILL.md'],
          enabled: true,
          managed: true,
        },
      ],
    };
  }

  if (cleanPath === '/api/admin/security/tool-pins') {
    return {
      tampered_count: 0,
      pins: [],
    };
  }

  if (cleanPath === '/api/admin/tool-groups/budgets') {
    return {
      total_available_tools: 46,
      total_estimated_tokens: 8420,
      total_budget_level: 'healthy',
      groups: [],
      profiles: [
        {
          profile: 'coding-core',
          tool_count: 26,
          schema_bytes: 16200,
          estimated_tokens: 4100,
          budget_level: 'healthy',
        },
        {
          profile: 'ops-readonly',
          tool_count: 15,
          schema_bytes: 9400,
          estimated_tokens: 2350,
          budget_level: 'healthy',
        },
      ],
    };
  }

  if (
    cleanPath === '/api/admin/nodes' ||
    cleanPath === '/api/admin/shares' ||
    cleanPath === '/api/admin/previews' ||
    cleanPath === '/api/admin/questions' ||
    cleanPath === '/api/admin/processes' ||
    cleanPath === '/api/admin/upstreams' ||
    cleanPath === '/api/admin/tool-groups'
  ) {
    return [];
  }

  if (cleanPath === '/api/admin/bots/templates') {
    return {
      templates: [
        {
          id: 'workflow-review-fix-commit',
          name: 'Review → 修复 → 提交',
          role: 'workflow_review_fix',
          bot_kind: 'workflow',
          summary: '审查最近改动、修复高优问题并跑测试',
          autonomy_level: 'L2',
          tool_profile: 'dev',
          cadence_hint: '按需触发',
          cooldown_mins: 0,
          max_failures: 3,
          notify_condition: '任务完成或遇到阻塞时汇报',
        },
      ],
    };
  }

  if (cleanPath === '/api/admin/bots') {
    return {
      items: [
        {
          id: 'BOT-DEMO-1',
          name: 'demo-app · 项目管家',
          role: 'pm-guardian',
          bot_kind: 'patrol',
          workspace: 'demo-app',
          tool_profile: 'readonly',
          autonomy_level: 'L1',
          prompt: '定时检查 demo-app 项目进度、构建健康与高优待办任务。',
          notify_condition: '仅异常时通知',
          cadence_hint: '每 1 小时',
          cooldown_mins: 60,
          memory_notes: '演示记忆：demo-app 处于稳定迭代阶段。',
          consecutive_failures: 0,
          max_failures: 3,
          status: 'active',
          owner_account: 'oauth:demo_oauth_1',
          last_run_at: new Date(Date.now() - 15 * 60 * 1000).toISOString(),
          last_outcome: 'ok',
          last_summary: '全部检查项健康',
        },
      ],
    };
  }

  if (
    cleanPath === '/api/admin/patrol/cards' ||
    cleanPath === '/api/admin/patrol/directives' ||
    cleanPath === '/api/admin/workers'
  ) {
    return { items: [] };
  }

  if (cleanPath === '/api/admin/bots/sync-state') {
    const now = new Date().toISOString();
    return {
      server_time_utc: now,
      heartbeat_meta: {
        last_heartbeat_at: new Date(Date.now() - 18 * 60 * 1000).toISOString(),
        last_peer_client: 'Web AI',
        total_heartbeats: 12,
      },
      account_heartbeats: [],
      remote_schedules: [
        {
          id: 'S-001',
          peer_client: 'Web AI',
          remote_id: 'demo-sched-1',
          name: 'McpHome 总巡检',
          cadence: '0 * * * *',
          status: 'active',
          notes: 'Demo synthetic schedule',
          owner_account: '',
          bot_ids: '',
          last_synced_at: now,
          created_at: now,
          updated_at: now,
        },
      ],
      pending_directives: [],
      all_directives: [],
      active_bot_count: 1,
      total_bot_count: 1,
      min_cooldown_mins: 60,
      recommended_cron: '0 * * * *',
      recommended_cadence: '每小时一次（适配高频 Bot）',
      loop_health: 'active',
      deadlock_warning: false,
    };
  }

  return {};
}
