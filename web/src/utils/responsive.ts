import { useEffect, useState } from 'react';

export interface ResponsiveState {
  width: number;
  isMobile: boolean;
  isTablet: boolean;
  isDesktop: boolean;
}

const readWidth = () => (typeof window !== 'undefined' ? window.innerWidth : 1280);

export function useResponsive(): ResponsiveState {
  const [width, setWidth] = useState<number>(readWidth);

  useEffect(() => {
    const onResize = () => setWidth(window.innerWidth);
    window.addEventListener('resize', onResize, { passive: true });
    return () => window.removeEventListener('resize', onResize);
  }, []);

  return {
    width,
    isMobile: width < 768,
    isTablet: width >= 768 && width < 1024,
    isDesktop: width >= 1024,
  };
}

const MOBILE_ADV_NAV_KEY = 'mcp_box_mobile_show_advanced_nav';
const MOBILE_ADV_NAV_EVENT = 'mcp-box-mobile-adv-nav-change';

export function readMobileShowAdvancedNav(): boolean {
  try {
    const val = localStorage.getItem(MOBILE_ADV_NAV_KEY);
    if (val === 'false') return false;
    return true;
  } catch {
    return true;
  }
}

export function setMobileShowAdvancedNav(enabled: boolean) {
  try {
    localStorage.setItem(MOBILE_ADV_NAV_KEY, enabled ? 'true' : 'false');
  } catch {
    // ignore
  }
  if (typeof window !== 'undefined') {
    window.dispatchEvent(new CustomEvent(MOBILE_ADV_NAV_EVENT, { detail: enabled }));
  }
}

export function useMobileAdvancedNav(): [boolean, (enabled: boolean) => void] {
  const [enabled, setEnabled] = useState<boolean>(readMobileShowAdvancedNav);

  useEffect(() => {
    const onChange = () => setEnabled(readMobileShowAdvancedNav());
    window.addEventListener(MOBILE_ADV_NAV_EVENT, onChange);
    window.addEventListener('storage', onChange);
    return () => {
      window.removeEventListener(MOBILE_ADV_NAV_EVENT, onChange);
      window.removeEventListener('storage', onChange);
    };
  }, []);

  return [enabled, setMobileShowAdvancedNav];
}
