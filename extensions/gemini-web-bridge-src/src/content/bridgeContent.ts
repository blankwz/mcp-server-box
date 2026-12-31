// mcp-server-box Web AI Bridge — Content Script Entrypoint (profile-driven)

import {
  loadStoredSiteProfiles,
  matchSiteProfile,
  type WebAiSiteProfile,
} from '../shared/siteProfiles';
import {
  clickNewChatIfRequested,
  clickStopButton,
  isChatBusy,
  runChat,
} from './bridge/chatRunner';
import { withUiLock } from './bridge/domActions';
import {
  detectModelLabel,
  findInputEl,
  getActiveProfile,
  isGenerating,
  probeActiveSelectors,
  setActiveProfile,
} from './bridge/profileRuntime';
import {
  listWebModels,
  listWebSessions,
  openWebSession,
  readCurrentSessionMessages,
  switchWebModel,
} from './bridge/sessionNav';

export function initGeminiBridgeContent(): void {
  if (
    /\/usage(?:\/|$)/i.test(window.location.pathname) &&
    window.location.hostname === 'gemini.google.com'
  ) {
    return;
  }

  void loadStoredSiteProfiles().then((profiles) => {
    const matched = matchSiteProfile(window.location.href, profiles);
    if (matched) {
      setActiveProfile(matched);
    }
  });

  chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
    if (!msg || typeof msg !== 'object') return false;
    if (msg.type === 'profiles_updated' && Array.isArray(msg.profiles)) {
      const matched = matchSiteProfile(window.location.href, msg.profiles as WebAiSiteProfile[]);
      if (matched) {
        setActiveProfile(matched);
      }
      sendResponse({ ok: true, profile_id: getActiveProfile()?.id || '' });
      return false;
    }
    if (msg.type === 'probe') {
      sendResponse({
        model: detectModelLabel(),
        busy: isChatBusy() || isGenerating(),
        ready: Boolean(findInputEl()),
        site_id: getActiveProfile()?.id || 'gemini',
      });
      return false;
    }
    if (msg.type === 'probe_selectors') {
      sendResponse(probeActiveSelectors());
      return false;
    }
    if (msg.type === 'run_chat') {
      void runChat(
        msg.prompt || '',
        msg.request_id || '',
        Boolean(msg.new_chat),
        msg.timeout_secs,
        Boolean(msg.fire_and_forget),
        Array.isArray(msg.attachments) ? msg.attachments : undefined
      ).then(sendResponse);
      return true;
    }
    if (msg.type === 'stop_chat') {
      const clicked = clickStopButton();
      sendResponse({ ok: clicked, error: clicked ? '' : '当前没有正在生成的回答' });
      return false;
    }
    if (msg.type === 'new_chat') {
      void withUiLock(() => clickNewChatIfRequested(true)).then(() => sendResponse({ ok: true }));
      return true;
    }
    if (msg.type === 'list_models') {
      void withUiLock(() => listWebModels()).then(sendResponse);
      return true;
    }
    if (msg.type === 'switch_model') {
      void withUiLock(() => switchWebModel(msg.model || '')).then(sendResponse);
      return true;
    }
    if (msg.type === 'list_sessions') {
      void withUiLock(() => listWebSessions()).then(sendResponse);
      return true;
    }
    if (msg.type === 'read_messages') {
      sendResponse(readCurrentSessionMessages());
      return false;
    }
    if (msg.type === 'open_session') {
      void withUiLock(() => openWebSession(msg.url || '')).then(sendResponse);
      return true;
    }
    return false;
  });
}
