import type {
  ParsedSiteResult,
  RuntimeMessage,
  RuntimeResponse,
  SyncableBenefitId,
} from '../shared/types';
import { detectBenefitIdFromUrl } from '../shared/utils';
import { initGeminiBridgeContent } from './bridgeContent';
import { aiStudioParser } from './parsers/aiStudio';
import { antigravityParser } from './parsers/antigravity';
import { colabParser } from './parsers/colab';
import { flowParser } from './parsers/flow';
import { geminiParser } from './parsers/gemini';
import { googleOneParser } from './parsers/googleOne';
import { notebookLmParser } from './parsers/notebookLm';
import type { SiteParser } from './parsers/types';
import { buildSanitizedDebugInfo } from './parsers/types';

// 1. Initialize mcp-server-box Gemini Web Bridge content handler on gemini.google.com
initGeminiBridgeContent();

// 2. Initialize Google AI Quota Hub parsers & passive sync
const PARSER_MAP: Record<SyncableBenefitId, SiteParser> = {
  google_one: googleOneParser,
  ai_studio: aiStudioParser,
  flow: flowParser,
  colab: colabParser,
  gemini: geminiParser,
  notebooklm: notebookLmParser,
  antigravity: antigravityParser,
};

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function waitAndParse(
  parser: SiteParser,
  maxWaitMs: number,
  isActiveSync: boolean
): Promise<ParsedSiteResult> {
  const deadline = Date.now() + maxWaitMs;
  let prepared = false;
  let lastResult = parser.parse(document, window.location.href);

  while (Date.now() < deadline) {
    if (lastResult.status === 'unauthenticated') {
      return lastResult;
    }

    if (isActiveSync && !prepared && parser.isReady(document) && parser.prepareForActiveSync) {
      prepared = true;
      try {
        await parser.prepareForActiveSync(document);
      } catch {
        // graceful fallback
      }
      lastResult = parser.parse(document, window.location.href);
      if (lastResult.status === 'synced') {
        return lastResult;
      }
    }

    if (lastResult.status === 'synced' && (!isActiveSync || prepared || !parser.prepareForActiveSync)) {
      return lastResult;
    }

    if (parser.isReady(document)) {
      await sleep(700);
      lastResult = parser.parse(document, window.location.href);
      if (lastResult.status === 'synced' && (!isActiveSync || prepared || !parser.prepareForActiveSync)) {
        return lastResult;
      }
    }
    await sleep(600);
    lastResult = parser.parse(document, window.location.href);
  }

  return lastResult;
}

chrome.runtime.onMessage.addListener(
  (message: RuntimeMessage, _sender, sendResponse: (res: RuntimeResponse) => void) => {
    if (message?.type !== 'EXTRACT_PAGE_DATA') {
      return undefined;
    }

    const parser = PARSER_MAP[message.benefitId];
    if (!parser) {
      sendResponse({ ok: false, error: '未找到对应的站点解析器' });
      return undefined;
    }

    const activeWaitMs =
      window.location.hostname.includes('console.cloud.google.com') ||
      window.location.hostname.includes('antigravity.google.com')
        ? 14500
        : 8500;

    waitAndParse(parser, activeWaitMs, true)
      .then((result) => {
        sendResponse({
          ok: true,
          data: {
            ...result,
            debugInfo:
              result.debugInfo ?? buildSanitizedDebugInfo(window.location.href, result.status),
          },
        });
      })
      .catch(() => {
        sendResponse({
          ok: true,
          data: {
            benefitId: message.benefitId,
            status: 'fallback',
            metrics: {},
            debugInfo: buildSanitizedDebugInfo(window.location.href, 'fallback_parse_failed'),
            message: '页面解析超时，已降级为默认展示',
          },
        });
      });

    return true;
  }
);

function schedulePassiveSync(): void {
  const detected = detectBenefitIdFromUrl(window.location.href);
  if (!detected || !(detected in PARSER_MAP)) return;

  const benefitId = detected as SyncableBenefitId;
  const parser = PARSER_MAP[benefitId];

  const passiveWaitMs = window.location.hostname.includes('console.cloud.google.com')
    ? 12000
    : 4500;
  window.setTimeout(() => {
    waitAndParse(parser, passiveWaitMs, false)
      .then((result) => {
        if (result.status === 'synced' || result.status === 'unauthenticated') {
          chrome.runtime
            .sendMessage({
              type: 'PASSIVE_PARSE_RESULT',
              payload: {
                ...result,
                debugInfo:
                  result.debugInfo ?? buildSanitizedDebugInfo(window.location.href, result.status),
              },
            } satisfies RuntimeMessage)
            .catch(() => {});
        }
      })
      .catch(() => {});
  }, 3000);
}

schedulePassiveSync();
