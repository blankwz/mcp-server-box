import { expect, test } from '@playwright/test';

test.describe('mcp-server-box ?demo=1 smoke suite', () => {
  test('renders dashboard and settings without uncaught page errors', async ({ page }) => {
    const errors: string[] = [];
    page.on('pageerror', (err) => errors.push(err.message));

    await page.goto('/?demo=1', { waitUntil: 'domcontentloaded' });
    await expect(page.locator('body')).toContainText(/MCP|演示|项目|AI 授权|首页/i, {
      timeout: 15_000,
    });

    // Navigate directly to Settings in demo mode (avoids matching hidden/non-interactive "设置" text)
    await page.goto('/?demo=1#settings', { waitUntil: 'domcontentloaded' });
    await expect(page.locator('body')).toContainText(/系统设置|设置|网络|安全|导出脱敏诊断包|环境健康体检|本地回环/, {
      timeout: 15_000,
    });

    // Verify no uncaught page errors occurred across core demo flows
    expect(errors).toEqual([]);
  });
});
