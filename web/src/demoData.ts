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
    return { initialized: true, username: 'demo-admin', version: '0.35.0-demo' };
  }

  if (cleanPath === '/api/admin/status') {
    return {
      version: '0.35.0-demo',
      dev_mode: false,
      bind: '127.0.0.1:8787',
      started_at: new Date(Date.now() - 3600 * 4 * 1000).toISOString(),
      uptime_secs: 14400,
      mode: 'readwrite',
      kill_switch: false,
      workspace_count: 2,
      active_token_count: 3,
      running_processes: 1,
      enabled_plugins: ['builtin:bot-factory', 'builtin:ops-toolbox'],
      plugin_count: 2,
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

  if (cleanPath === '/api/admin/plugins') {
    return { plugins: [] };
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
      remote_schedules: [
        {
          id: 'S-001',
          peer_client: 'Web AI',
          remote_id: 'demo-sched-1',
          name: 'McpHome 总巡检',
          cadence: '0 * * * *',
          status: 'active',
          notes: 'Demo synthetic schedule',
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
