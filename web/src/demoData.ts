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
        policy_id: 'standard',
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
        policy_id: 'readonly',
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
    cleanPath === '/api/admin/oauth-clients' ||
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
      icon: null,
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
    return { items: [] };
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
      plugin_enabled: true,
      running: false,
      reachable: false,
      port: 18007,
      external_url: '',
      configured_bin_path: '',
      resolved_bin_path: null,
      default_model: '',
      default_thinking_level: '',
      context_limit: null,
      continue_session: true,
      auto_start: false,
      cdp_address: '127.0.0.1:9222',
      timeout_secs: 180,
      accounts: [],
      last_error: null,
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
    return { providers: [], default_provider: '' };
  }

  if (
    cleanPath === '/api/admin/approvals' ||
    cleanPath === '/api/admin/nodes' ||
    cleanPath === '/api/admin/shares' ||
    cleanPath === '/api/admin/previews' ||
    cleanPath === '/api/admin/questions' ||
    cleanPath === '/api/admin/processes' ||
    cleanPath === '/api/admin/upstreams' ||
    cleanPath === '/api/admin/policies' ||
    cleanPath === '/api/admin/tool-groups'
  ) {
    return [];
  }

  if (cleanPath === '/api/admin/bots/templates') {
    return { templates: [] };
  }

  if (
    cleanPath === '/api/admin/bots' ||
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
