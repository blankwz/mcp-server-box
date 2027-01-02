import React from 'react';
import styles from '../pages/plugins/plugins.module.css';
import {
  getPluginIconTone,
  PluginIconKey,
  PluginIconTone,
  resolvePluginIconKey,
} from './pluginIconsMeta';

export { getPluginIconTone, resolvePluginIconKey };
export type { PluginIconKey, PluginIconTone };

const SVG_PROPS: React.SVGProps<SVGSVGElement> = {
  width: '1em',
  height: '1em',
  viewBox: '0 0 24 24',
  fill: 'none',
  stroke: 'currentColor',
  strokeWidth: 1.75,
  strokeLinecap: 'round',
  strokeLinejoin: 'round',
  'aria-hidden': true,
};

function renderVectorMark(key: PluginIconKey): React.ReactNode {
  switch (key) {
    case 'chat-hub':
      return (
        <svg {...SVG_PROPS}>
          <path
            d="M4 6.5A3.5 3.5 0 0 1 7.5 3h9A3.5 3.5 0 0 1 20 6.5v7a3.5 3.5 0 0 1-3.5 3.5H11l-4.2 3.2c-.5.4-1.3 0-1.3-.6V17A3.5 3.5 0 0 1 4 13.5v-7Z"
            fill="currentColor"
            fillOpacity={0.16}
          />
          <path
            d="M12 6.8 13.15 9.65 16 10.8l-2.85 1.15L12 14.8l-1.15-2.85L8 10.8l2.85-1.15L12 6.8Z"
            fill="currentColor"
            fillOpacity={0.28}
          />
        </svg>
      );

    case 'ai-chat':
      return (
        <svg {...SVG_PROPS}>
          <path
            d="M3.5 7A3.5 3.5 0 0 1 7 3.5h7.5A3.5 3.5 0 0 1 18 7v5.2a3.5 3.5 0 0 1-3.5 3.5H9.2l-3.6 2.8c-.45.35-1.1 0-1.1-.55V15.5A3.5 3.5 0 0 1 3.5 12.2V7Z"
            fill="currentColor"
            fillOpacity={0.16}
          />
          <path d="M7.5 8.2h6.5M7.5 11.4h4.2" />
          <path d="M18 9.5h1a2.5 2.5 0 0 1 2.5 2.5v4.2a2.5 2.5 0 0 1-2.5 2.5h-1.2v2.1l-2.6-2.1H13" />
        </svg>
      );

    case 'bot-factory':
      return (
        <svg {...SVG_PROPS}>
          <rect
            x="4.5"
            y="7.5"
            width="15"
            height="12"
            rx="3.8"
            fill="currentColor"
            fillOpacity={0.16}
          />
          <path d="M12 3.5v4" />
          <circle cx="12" cy="3" r="1.2" fill="currentColor" />
          <path d="M2.5 12v3M21.5 12v3" />
          <circle cx="9.2" cy="12.6" r="1.25" fill="currentColor" />
          <circle cx="14.8" cy="12.6" r="1.25" fill="currentColor" />
          <path d="M9.5 16.2h5" />
        </svg>
      );

    case 'sessions-usage':
      return (
        <svg {...SVG_PROPS}>
          <rect
            x="3.5"
            y="3.5"
            width="17"
            height="17"
            rx="4"
            fill="currentColor"
            fillOpacity={0.12}
          />
          <path d="M8 16.5v-3.5M12 16.5v-6.2M16 16.5V8" strokeWidth={2} />
          <path d="M7.5 10.2 11 7.8l2.4 1.4 3.2-2.6" />
          <circle cx="16.6" cy="6.6" r="1.1" fill="currentColor" />
        </svg>
      );

    case 'magpie-gateway':
      return (
        <svg {...SVG_PROPS}>
          <path
            d="M12 7.2 16.8 12 12 16.8 7.2 12 12 7.2Z"
            fill="currentColor"
            fillOpacity={0.2}
          />
          <path d="M5.8 5.8 9.4 9.4M18.2 5.8l-3.6 3.6M5.8 18.2l3.6-3.6M18.2 18.2l-3.6-3.6" />
          <circle cx="4.5" cy="4.5" r="1.6" fill="currentColor" fillOpacity={0.25} />
          <circle cx="19.5" cy="4.5" r="1.6" fill="currentColor" fillOpacity={0.25} />
          <circle cx="4.5" cy="19.5" r="1.6" fill="currentColor" fillOpacity={0.25} />
          <circle cx="19.5" cy="19.5" r="1.6" fill="currentColor" fillOpacity={0.25} />
        </svg>
      );

    case 'quick-phrases':
      return (
        <svg {...SVG_PROPS}>
          <rect
            x="3.5"
            y="3.5"
            width="17"
            height="17"
            rx="4.2"
            fill="currentColor"
            fillOpacity={0.15}
          />
          <path
            d="M13.1 6.8 8.8 12.6h3.3l-.9 4.6 4.5-5.8h-3.3l.7-4.6Z"
            fill="currentColor"
            fillOpacity={0.24}
          />
        </svg>
      );

    case 'tunnel':
      return (
        <svg {...SVG_PROPS}>
          <circle
            cx="11"
            cy="13"
            r="7.5"
            fill="currentColor"
            fillOpacity={0.14}
          />
          <path d="M3.7 13h14.6" />
          <path d="M11 5.5c2.1 2.1 3.2 4.6 3.2 7.5s-1.1 5.4-3.2 7.5c-2.1-2.1-3.2-4.6-3.2-7.5s1.1-5.4 3.2-7.5Z" />
          <path d="M14.2 9.8 20.5 3.5M16.2 3.5h4.3v4.3" strokeWidth={1.9} />
        </svg>
      );

    case 'protocol-bridge':
      return (
        <svg {...SVG_PROPS}>
          <rect
            x="3"
            y="5"
            width="6.5"
            height="6.5"
            rx="1.8"
            fill="currentColor"
            fillOpacity={0.18}
          />
          <circle
            cx="17.5"
            cy="15.8"
            r="3.4"
            fill="currentColor"
            fillOpacity={0.18}
          />
          <path d="M12.5 6.5h6.2a1.8 1.8 0 0 1 1.8 1.8v2.2M17.8 8.8l2.7 1.7-2.7 1.7" />
          <path d="M11.5 17.5H5.3a1.8 1.8 0 0 1-1.8-1.8v-2.2M6.2 15.2l-2.7-1.7 2.7-1.7" />
        </svg>
      );

    case 'rustxng':
      return (
        <svg {...SVG_PROPS}>
          <circle
            cx="10.8"
            cy="10.8"
            r="6.8"
            fill="currentColor"
            fillOpacity={0.15}
          />
          <path
            d="m13.5 8.1-1.5 4.2-4.2 1.5 1.5-4.2 4.2-1.5Z"
            fill="currentColor"
            fillOpacity={0.25}
          />
          <path d="M15.8 15.8 20.5 20.5" strokeWidth={2} />
        </svg>
      );

    case 'ops-toolbox':
      return (
        <svg {...SVG_PROPS}>
          <rect
            x="3"
            y="4"
            width="18"
            height="14"
            rx="3.2"
            fill="currentColor"
            fillOpacity={0.15}
          />
          <path d="M6.2 11.2h2.5l1.6-3.4 2.4 6.4 1.7-3h3.4" />
          <path d="M8.5 20.5h7M12 18v2.5" />
        </svg>
      );

    case 'channels':
      return (
        <svg {...SVG_PROPS}>
          <circle
            cx="6.5"
            cy="12"
            r="3"
            fill="currentColor"
            fillOpacity={0.22}
          />
          <circle
            cx="17.8"
            cy="6"
            r="2.6"
            fill="currentColor"
            fillOpacity={0.16}
          />
          <circle
            cx="18.5"
            cy="12.5"
            r="2.2"
            fill="currentColor"
            fillOpacity={0.16}
          />
          <circle
            cx="17.2"
            cy="18.5"
            r="2.4"
            fill="currentColor"
            fillOpacity={0.16}
          />
          <path d="M9.2 10.6 15.4 7.2M9.5 12.1l6.7.3M9.1 13.5l5.9 3.7" />
        </svg>
      );

    case 'gemini-api':
      return (
        <svg {...SVG_PROPS}>
          <rect
            x="3"
            y="4.5"
            width="18"
            height="15"
            rx="3.5"
            fill="currentColor"
            fillOpacity={0.14}
          />
          <path d="m6.8 9.5 2.8 2.5-2.8 2.5M11.2 15h3.2" />
          <path
            d="M16.4 7.2 17.2 9.1l1.9.8-1.9.8-.8 1.9-.8-1.9-1.9-.8 1.9-.8.8-1.9Z"
            fill="currentColor"
            fillOpacity={0.3}
          />
        </svg>
      );

    case 'gemini-web':
      return (
        <svg {...SVG_PROPS}>
          <rect
            x="3"
            y="4"
            width="18"
            height="15.5"
            rx="3.5"
            fill="currentColor"
            fillOpacity={0.14}
          />
          <path d="M3 8.2h18" />
          <path
            d="M10.8 10.2 11.8 12.6l2.4 1-2.4 1-1 2.4-1-2.4-2.4-1 2.4-1 1-2.4Z"
            fill="currentColor"
            fillOpacity={0.28}
          />
          <path d="M15.8 13.6h2.8m0 0-1.3-1.3m1.3 1.3-1.3 1.3" />
        </svg>
      );

    case 'batch-pipeline':
      return (
        <svg {...SVG_PROPS}>
          <rect
            x="3.5"
            y="4"
            width="7"
            height="4.5"
            rx="1.5"
            fill="currentColor"
            fillOpacity={0.2}
          />
          <rect
            x="8.5"
            y="9.8"
            width="7"
            height="4.5"
            rx="1.5"
            fill="currentColor"
            fillOpacity={0.2}
          />
          <rect
            x="13.5"
            y="15.5"
            width="7"
            height="4.5"
            rx="1.5"
            fill="currentColor"
            fillOpacity={0.2}
          />
          <path d="M7 8.5v2.2c0 .7.6 1.3 1.3 1.3h.2M12 14.3v2.1c0 .7.6 1.3 1.3 1.3h.2" />
        </svg>
      );

    case 'feishu':
      return (
        <svg {...SVG_PROPS}>
          <path
            d="M3.5 11.2 20.2 4.2l-5.8 16.2-3.4-6.8-7.5-2.4Z"
            fill="currentColor"
            fillOpacity={0.18}
          />
          <path d="M11 13.6 20.2 4.2" />
        </svg>
      );

    case 'free-tokens':
      return (
        <svg {...SVG_PROPS}>
          <ellipse
            cx="11"
            cy="8"
            rx="6.5"
            ry="2.8"
            fill="currentColor"
            fillOpacity={0.2}
          />
          <path d="M4.5 8v4c0 1.55 2.9 2.8 6.5 2.8s6.5-1.25 6.5-2.8V8" />
          <path d="M4.5 12v4c0 1.55 2.9 2.8 6.5 2.8s6.5-1.25 6.5-2.8v-4" />
          <path d="M19 4v3M17.5 5.5h3" />
        </svg>
      );

    case 'word-guard':
      return (
        <svg {...SVG_PROPS}>
          <path
            d="M12 3.4 19 6.3v5.4c0 4.5-3 7.9-7 9.1-4-1.2-7-4.6-7-9.1V6.3l7-2.9Z"
            fill="currentColor"
            fillOpacity={0.16}
          />
          <path d="m9.2 12.1 2 2.1 3.8-4" />
        </svg>
      );

    case 'plugin-tools':
      return (
        <svg {...SVG_PROPS}>
          <path
            d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3-3a5.5 5.5 0 0 1-7.4 7.4l-6.2 6.2a1.8 1.8 0 0 1-2.6-2.6l6.2-6.2a5.5 5.5 0 0 1 7.4-7.4l-3.4 2.6Z"
            fill="currentColor"
            fillOpacity={0.16}
          />
        </svg>
      );

    case 'plugin-provider':
      return (
        <svg {...SVG_PROPS}>
          <path
            d="M12 3.5 19.5 7.8v8.4L12 20.5l-7.5-4.3V7.8L12 3.5Z"
            fill="currentColor"
            fillOpacity={0.16}
          />
          <path d="M12 12 19.5 7.8M12 12 4.5 7.8M12 12v8.5" />
        </svg>
      );

    case 'plugin-default':
    default:
      return (
        <svg {...SVG_PROPS}>
          <rect
            x="3.5"
            y="3.5"
            width="7"
            height="7"
            rx="2"
            fill="currentColor"
            fillOpacity={0.16}
          />
          <rect
            x="3.5"
            y="13.5"
            width="7"
            height="7"
            rx="2"
            fill="currentColor"
            fillOpacity={0.16}
          />
          <rect
            x="13.5"
            y="13.5"
            width="7"
            height="7"
            rx="2"
            fill="currentColor"
            fillOpacity={0.16}
          />
          <path
            d="M17 3.2 20.8 7 17 10.8 13.2 7 17 3.2Z"
            fill="currentColor"
            fillOpacity={0.28}
          />
        </svg>
      );
  }
}

export function renderPluginIcon(
  icon?: string | null,
  kind?: string,
  idOrSpec?: string | null
) {
  if (
    icon &&
    (icon.startsWith('https://') || icon.startsWith('http://') || icon.startsWith('data:image/'))
  ) {
    return <img src={icon} alt="" className={styles.iconImg} />;
  }
  const key = resolvePluginIconKey(icon, kind, idOrSpec);
  return renderVectorMark(key);
}
