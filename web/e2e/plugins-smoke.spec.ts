import { expect, test } from '@playwright/test';

const BUILTIN_PLUGINS: Array<{ id: string; expectedText: RegExp }> = [
  { id: 'ai-chat', expectedText: /AI|对话|模型|聊天|会话|演示/i },
  { id: 'sessions-usage', expectedText: /会话|用量|Token|请求|统计|演示/i },
  { id: 'magpie-gateway', expectedText: /Magpie|网关|模型|路由|演示/i },
  { id: 'quick-phrases', expectedText: /快捷|短语|常用|模板|演示/i },
  { id: 'tunnel', expectedText: /内网穿透|Tunnel|端口|分享|演示/i },
  { id: 'protocol-bridge', expectedText: /协议|桥接|OpenAPI|SSE|演示/i },
  { id: 'rustxng', expectedText: /RustXNG|搜索|引擎|演示/i },
  { id: 'ops-toolbox', expectedText: /运维|工具箱|任务|报告|巡检|演示/i },
  { id: 'channels', expectedText: /渠道|Telegram|飞书|钉钉|企业微信|演示/i },
  { id: 'bot-factory', expectedText: /Bot|工厂|巡检|蓝图|模板|演示/i },
  { id: 'gemini-api', expectedText: /Gemini|API|CLI|密钥|演示/i },
  { id: 'gemini-web', expectedText: /Gemini|Web|桥接|账号|演示/i },
];

test.describe('mcp-server-box built-in plugins ?demo=1 smoke suite', () => {
  test('renders Plugin Center and all 12 built-in plugins without console or page errors', async ({
    page,
  }) => {
    const pageErrors: string[] = [];
    const consoleErrors: string[] = [];

    page.on('pageerror', (err) => pageErrors.push(err.message));
    page.on('console', (msg) => {
      if (msg.type() === 'error') {
        consoleErrors.push(msg.text());
      }
    });

    await page.setViewportSize({ width: 1280, height: 800 });
    await page.goto('/?demo=1#/plugins', { waitUntil: 'domcontentloaded' });
    await expect(page.locator('body')).toContainText(/插件|内置|扩展|启用/i, {
      timeout: 15_000,
    });

    for (const plugin of BUILTIN_PLUGINS) {
      await page.goto(`/?demo=1#/plugin?id=${encodeURIComponent(plugin.id)}`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(page.locator('body')).toContainText(plugin.expectedText, {
        timeout: 15_000,
      });
    }

    expect(pageErrors, 'Expected zero uncaught page errors').toEqual([]);
    expect(consoleErrors, 'Expected zero console.error messages').toEqual([]);
  });

  test('renders built-in plugins on 390px mobile viewport without horizontal overflow', async ({
    page,
  }) => {
    const pageErrors: string[] = [];
    page.on('pageerror', (err) => pageErrors.push(err.message));

    await page.setViewportSize({ width: 390, height: 844 });

    const mobileTargets = [
      '/?demo=1#/plugins',
      '/?demo=1#/plugin?id=ops-toolbox',
      '/?demo=1#/plugin?id=channels',
      '/?demo=1#/plugin?id=bot-factory',
      '/?demo=1#/plugin?id=rustxng',
      '/?demo=1#/plugin?id=gemini-web',
      '/?demo=1#/plugin?id=tunnel',
    ];

    for (const url of mobileTargets) {
      await page.goto(url, { waitUntil: 'domcontentloaded' });
      await expect(page.locator('body')).toContainText(/插件|运维|渠道|Bot|搜索|Gemini|内网穿透|演示/i, {
        timeout: 15_000,
      });
      await page.waitForTimeout(300);
      const overflowPx = await page.evaluate(
        () => document.documentElement.scrollWidth - window.innerWidth
      );
      expect(overflowPx, `Horizontal overflow on ${url}`).toBeLessThanOrEqual(2);
    }

    expect(pageErrors).toEqual([]);
  });
});
