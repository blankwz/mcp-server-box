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
        name: 'claude-code-demo',
        policy_id: 'standard',
        enabled: true,
        allowed_workspaces: ['demo-app'],
        created_at: new Date(Date.now() - 86400 * 3 * 1000).toISOString(),
      },
      {
        name: 'cursor-demo',
        policy_id: 'readonly',
        enabled: true,
        allowed_workspaces: ['demo-app', 'docs-handbook'],
        created_at: new Date(Date.now() - 86400 * 1 * 1000).toISOString(),
      },
    ];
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

  if (cleanPath === '/api/admin/audits' || cleanPath === '/api/admin/inflight') {
    return [];
  }

  if (
    cleanPath === '/api/admin/approvals' ||
    cleanPath === '/api/admin/nodes' ||
    cleanPath === '/api/admin/shares' ||
    cleanPath === '/api/admin/previews' ||
    cleanPath === '/api/admin/questions' ||
    cleanPath === '/api/admin/processes' ||
    cleanPath === '/api/admin/plugins' ||
    cleanPath === '/api/admin/upstreams' ||
    cleanPath === '/api/admin/policies' ||
    cleanPath === '/api/admin/tool-groups'
  ) {
    return [];
  }

  return {};
}
