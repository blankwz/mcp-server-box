import { useEffect, useState } from 'react';

export interface ResponsiveState {
  width: number;
  isMobile: boolean;
  isTablet: boolean;
  isDesktop: boolean;
}

const getBreakpointState = (): ResponsiveState => {
  if (typeof window === 'undefined') {
    return { width: 1280, isMobile: false, isTablet: false, isDesktop: true };
  }
  const isMobile = window.matchMedia('(max-width: 767px)').matches;
  const isDesktop = window.matchMedia('(min-width: 1024px)').matches;
  return {
    width: window.innerWidth,
    isMobile,
    isTablet: !isMobile && !isDesktop,
    isDesktop,
  };
};

export function useResponsive(): ResponsiveState {
  const [state, setState] = useState<ResponsiveState>(getBreakpointState);

  useEffect(() => {
    if (typeof window === 'undefined' || !window.matchMedia) return;
    const mqMobile = window.matchMedia('(max-width: 767px)');
    const mqDesktop = window.matchMedia('(min-width: 1024px)');
    const onChange = () => setState(getBreakpointState());
    mqMobile.addEventListener('change', onChange);
    mqDesktop.addEventListener('change', onChange);
    return () => {
      mqMobile.removeEventListener('change', onChange);
      mqDesktop.removeEventListener('change', onChange);
    };
  }, []);

  return state;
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
