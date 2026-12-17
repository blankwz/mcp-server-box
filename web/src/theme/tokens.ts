import { theme, type ThemeConfig } from 'antd';

export type ThemeMode = 'light' | 'dark' | 'system';
export type ResolvedTheme = 'light' | 'dark';

export const FONT_FAMILY_DISPLAY =
  "'SF Pro Display', -apple-system, BlinkMacSystemFont, Inter, 'PingFang SC', 'HarmonyOS Sans SC', 'Microsoft YaHei', system-ui, sans-serif";

export const FONT_FAMILY =
  "'SF Pro Text', -apple-system, BlinkMacSystemFont, Inter, 'PingFang SC', 'HarmonyOS Sans SC', 'Microsoft YaHei', system-ui, sans-serif";

export const FONT_FAMILY_CODE =
  "'SF Mono', ui-monospace, 'JetBrains Mono', 'Cascadia Code', Consolas, monospace";

/**
 * Apple Design System Tokens (per DESIGN.md)
 * - Single Action Blue accent (#0066cc light / #2997ff dark links)
 * - Parchment (#f5f5f7) + Pure White (#ffffff) light surfaces; Near-Black tiles (#272729/#2a2a2c/#252527) dark surfaces
 * - Zero decorative shadows or gradients; elevation via surface contrast, hairlines & frosted blur
 * - Strict radius grammar: xs 5px, sm 8px, md 11px, lg 18px, pill 9999px
 */
export const LIGHT_TOKENS = {
  colorPrimary: '#0066cc',
  colorPrimaryHover: '#0071e3',
  colorPrimaryActive: '#0055aa',
  colorSuccess: '#16a34a',
  colorWarning: '#d97706',
  colorError: '#dc2626',
  colorInfo: '#0066cc',
  colorLink: '#0066cc',
  colorLinkHover: '#0071e3',
  colorLinkActive: '#0055aa',
  colorBgLayout: '#f5f5f7',
  colorBgContainer: '#ffffff',
  colorBgElevated: '#ffffff',
  colorBorder: '#e0e0e0',
  colorBorderSecondary: '#e0e0e0',
  colorText: '#1d1d1f',
  colorTextSecondary: '#7a7a7a',
  colorTextTertiary: '#7a7a7a',
  colorFillTertiary: '#fafafc',
  colorFillSecondary: '#f0f0f0',
  borderRadius: 8,
  borderRadiusLG: 18,
  borderRadiusSM: 5,
  fontFamily: FONT_FAMILY,
  fontFamilyCode: FONT_FAMILY_CODE,
  fontSize: 14,
  lineHeight: 1.43,
} as const;

export const DARK_TOKENS = {
  colorPrimary: '#2997ff',
  colorPrimaryHover: '#5cb3ff',
  colorPrimaryActive: '#0071e3',
  colorSuccess: '#22c55e',
  colorWarning: '#f59e0b',
  colorError: '#ef4444',
  colorInfo: '#2997ff',
  colorLink: '#2997ff',
  colorLinkHover: '#5cb3ff',
  colorLinkActive: '#0071e3',
  colorBgLayout: '#000000',
  colorBgContainer: '#272729',
  colorBgElevated: '#2a2a2c',
  colorBorder: '#3a3a3c',
  colorBorderSecondary: '#343437',
  colorText: '#ffffff',
  colorTextSecondary: '#cccccc',
  colorTextTertiary: '#8e8e93',
  colorFillTertiary: '#252527',
  colorFillSecondary: '#2a2a2c',
  borderRadius: 8,
  borderRadiusLG: 18,
  borderRadiusSM: 5,
  fontFamily: FONT_FAMILY,
  fontFamilyCode: FONT_FAMILY_CODE,
  fontSize: 14,
  lineHeight: 1.43,
} as const;

export function getAntdThemeConfig(resolved: ResolvedTheme): ThemeConfig {
  const isDark = resolved === 'dark';
  const base = isDark ? DARK_TOKENS : LIGHT_TOKENS;

  return {
    algorithm: isDark ? theme.darkAlgorithm : theme.defaultAlgorithm,
    token: {
      ...base,
      boxShadow: 'none',
      boxShadowSecondary: 'none',
      boxShadowTertiary: 'none',
    },
    components: {
      Layout: {
        bodyBg: base.colorBgLayout,
        headerBg: isDark ? 'rgba(39, 39, 41, 0.8)' : 'rgba(245, 245, 247, 0.8)',
        siderBg: isDark ? '#1d1d1f' : '#ffffff',
        headerHeight: 52,
        headerPadding: '0 24px',
      },
      Card: {
        paddingLG: 24,
        borderRadiusLG: 18,
        boxShadowTertiary: 'none',
        colorBorderSecondary: base.colorBorderSecondary,
      },
      Table: {
        headerBg: 'transparent',
        headerColor: base.colorTextSecondary,
        headerSplitColor: 'transparent',
        borderColor: base.colorBorderSecondary,
        cellPaddingBlock: 12,
        cellPaddingInline: 14,
        rowHoverBg: base.colorFillTertiary,
      },
      Menu: {
        itemBg: 'transparent',
        subMenuItemBg: 'transparent',
        itemSelectedBg: isDark ? 'rgba(41, 151, 255, 0.14)' : 'rgba(0, 102, 204, 0.08)',
        itemSelectedColor: base.colorPrimary,
        itemHoverBg: base.colorFillTertiary,
        itemBorderRadius: 11,
        itemMarginInline: 10,
        itemHeight: 40,
      },
      Tag: {
        borderRadiusSM: 5,
        defaultBg: base.colorFillSecondary,
        defaultColor: isDark ? '#cccccc' : '#333333',
      },
      Button: {
        borderRadius: 11,
        borderRadiusSM: 8,
        borderRadiusLG: 9999,
        controlHeight: 36,
        controlHeightLG: 44,
        primaryShadow: 'none',
        dangerShadow: 'none',
        defaultShadow: 'none',
        defaultBg: isDark ? '#2a2a2c' : '#fafafc',
        defaultColor: isDark ? '#ffffff' : '#333333',
        defaultBorderColor: isDark ? '#3a3a3c' : '#e0e0e0',
      },
      Input: {
        borderRadius: 8,
        activeShadow: '0 0 0 2px rgba(0, 113, 227, 0.25)',
      },
      Select: {
        borderRadius: 8,
      },
      Segmented: {
        borderRadius: 9999,
        borderRadiusSM: 9999,
        trackBg: isDark ? '#252527' : '#f0f0f0',
      },
      Drawer: {
        colorBgElevated: base.colorBgContainer,
      },
      Modal: {
        contentBg: base.colorBgContainer,
        headerBg: base.colorBgContainer,
        borderRadiusLG: 18,
      },
    },
  };
}
