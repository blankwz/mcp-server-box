import {
  ArrowDown,
  ArrowUp,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  ExternalLink,
  Gift,
  MinusCircle,
} from 'lucide-react';
import { useLocale } from '../../shared/i18n';
import type { EcosystemPerk } from '../../shared/plans';

interface EcosystemCardProps {
  perks: EcosystemPerk[];
  collapsed: boolean;
  canMoveUp: boolean;
  canMoveDown: boolean;
  onToggleCollapse: () => void;
  onMoveUp: () => void;
  onMoveDown: () => void;
  onOpenBenefits: () => void;
}

export function EcosystemCard({
  perks,
  collapsed,
  canMoveUp,
  canMoveDown,
  onToggleCollapse,
  onMoveUp,
  onMoveDown,
  onOpenBenefits,
}: EcosystemCardProps) {
  const isEn = useLocale() === 'en';
  const includedCount = perks.filter((p) => p.included).length;

  return (
    <article className="group rounded-2xl border border-black/[0.06] bg-white p-3.5 shadow-[0_1px_3px_rgba(0,0,0,0.03)] transition duration-200 hover:border-black/[0.12] dark:border-white/[0.09] dark:bg-[#161618] dark:shadow-none dark:hover:border-white/[0.16]">
      <div className="flex items-start justify-between gap-2">
        <button
          type="button"
          onClick={onToggleCollapse}
          className="flex min-w-0 flex-1 items-center gap-2 text-left"
        >
          <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-black/[0.045] dark:bg-white/[0.08]">
            <Gift className="h-4 w-4 text-rose-500 dark:text-rose-400" />
          </span>
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-1.5">
              <h2 className="truncate text-[13px] font-semibold tracking-[-0.01em] text-[#1d1d1f] dark:text-[#f5f5f7]">
                {isEn ? 'Ecosystem Perks' : '生态附加福利'}
              </h2>
              <span className="rounded-full bg-black/[0.05] px-2 py-0.5 text-[10px] font-semibold text-[#515154] dark:bg-white/[0.08] dark:text-[#a1a1a6]">
                {isEn ? `${includedCount}/${perks.length} included` : `已含 ${includedCount}/${perks.length}`}
              </span>
            </div>
            {collapsed && (
              <p className="mt-0.5 truncate text-[11px] text-[#6e6e73] dark:text-[#8e8e93]">
                {isEn
                  ? 'Workspace AI, YouTube Premium, Family Sharing & more'
                  : 'Workspace AI、YouTube Premium、家庭组共享等'}
              </p>
            )}
          </div>
          <span className="shrink-0 text-[#8e8e93]">
            {collapsed ? (
              <ChevronRight className="h-4 w-4" />
            ) : (
              <ChevronDown className="h-4 w-4" />
            )}
          </span>
        </button>

        <div className="flex shrink-0 items-center opacity-50 transition group-hover:opacity-100">
          <button
            type="button"
            disabled={!canMoveUp}
            onClick={onMoveUp}
            title={isEn ? 'Move card up' : '上移卡片'}
            className="rounded-md p-1 text-[#8e8e93] hover:bg-black/[0.05] hover:text-[#1d1d1f] active:scale-[0.94] disabled:opacity-25 dark:hover:bg-white/[0.08] dark:hover:text-[#f5f5f7]"
          >
            <ArrowUp className="h-3 w-3" />
          </button>
          <button
            type="button"
            disabled={!canMoveDown}
            onClick={onMoveDown}
            title={isEn ? 'Move card down' : '下移卡片'}
            className="rounded-md p-1 text-[#8e8e93] hover:bg-black/[0.05] hover:text-[#1d1d1f] active:scale-[0.94] disabled:opacity-25 dark:hover:bg-white/[0.08] dark:hover:text-[#f5f5f7]"
          >
            <ArrowDown className="h-3 w-3" />
          </button>
        </div>
      </div>

      {!collapsed && (
        <div className="mt-2.5 space-y-2 border-t border-black/[0.05] pt-2.5 dark:border-white/[0.07]">
          <ul className="space-y-1.5">
            {perks.map((perk) => (
              <li
                key={perk.name}
                className="flex items-start gap-2 rounded-xl border border-black/[0.04] bg-[#f5f5f7]/75 px-2.5 py-1.5 dark:border-white/[0.06] dark:bg-white/[0.04]"
              >
                {perk.included ? (
                  <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0 text-emerald-500" />
                ) : (
                  <MinusCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-slate-400" />
                )}
                <div className="min-w-0">
                  <p
                    className={`text-xs font-medium ${
                      perk.included
                        ? 'text-slate-800 dark:text-slate-100'
                        : 'text-slate-400 dark:text-slate-500'
                    }`}
                  >
                    {perk.name}
                  </p>
                  <p className="text-[11px] text-slate-500 dark:text-slate-400">{perk.detail}</p>
                </div>
              </li>
            ))}
          </ul>

          <div className="flex justify-end pt-1">
            <button
              type="button"
              onClick={onOpenBenefits}
              className="inline-flex items-center gap-1 rounded-full bg-black/[0.05] px-2.5 py-1 text-[11px] font-medium text-[#1d1d1f] transition duration-150 hover:bg-[#0071e3]/10 hover:text-[#0071e3] active:scale-[0.95] dark:bg-white/[0.09] dark:text-[#f5f5f7] dark:hover:bg-[#2997ff]/15 dark:hover:text-[#2997ff]"
            >
              {isEn ? 'Open Google One Benefits' : '前往 Google One 福利页'}
              <ExternalLink className="h-3 w-3" />
            </button>
          </div>
        </div>
      )}
    </article>
  );
}
