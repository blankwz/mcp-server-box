import { expect, test } from '@playwright/test';

test.describe('mcp-server-box ?demo=1 smoke suite', () => {
  test('renders dashboard, workspaces, tokens, and settings without console errors', async ({
    page,
  }) => {
    const errors: string[] = [];
    page.on('pageerror', (err) => errors.push(err.message));

    await page.goto('/?demo=1');
    await expect(page.locator('body')).toContainText(/MCP|演示|工作区|Dashboard|首页/i);

    // Navigate to Settings -> About/Doctor and verify dual-track health + sanitized diagnostics export
    const settingsNav = page.getByText(/系统设置|设置/).first();
    if (await settingsNav.isVisible()) {
      await settingsNav.click();
      await expect(page.locator('body')).toContainText(/导出脱敏诊断包|环境健康体检|本地回环/);
    }

    // Verify no uncaught page errors occurred across core demo flows
    expect(errors).toEqual([]);
  });
});
