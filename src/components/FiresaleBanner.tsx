import { AlertTriangle, Flame, TrendingDown } from 'lucide-react';
import { FiresaleFlags } from '@/lib/types';
import { formatISK, displayOrderPrice } from '@/lib/calculations';

interface FiresaleBannerProps {
  flags: FiresaleFlags;
  bestSell: number;
  landedCost: number;
  /** Undercut of the flagged lowest order, if you want to chase it anyway. */
  dumpUndercut: number;
  onCopy: (price: number) => void;
}

/** Warnings about an underpriced lowest sell order. Renders nothing if none apply. */
export function FiresaleBanner({ flags, bestSell, landedCost, dumpUndercut, onCopy }: FiresaleBannerProps) {
  if (!flags.belowJitaBuy && !flags.bigGap && !flags.belowImportCost) {
    return null;
  }

  return (
    <div className="space-y-2 rounded-md border border-orange-500 bg-orange-500/10 p-3 text-sm">
      {flags.belowJitaBuy && (
        <div className="flex items-start gap-2 font-semibold text-red-600 dark:text-red-400">
          <Flame className="mt-0.5 h-4 w-4 shrink-0" />
          Lowest sell ({formatISK(bestSell)}) is below the Jita buy price. Buy it out and sell to Jita
          buy orders.
        </div>
      )}
      {flags.bigGap && (
        <div className="flex items-start gap-2 text-orange-600 dark:text-orange-400">
          <TrendingDown className="mt-0.5 h-4 w-4 shrink-0" />
          Lowest sell is {(flags.gapPct * 100).toFixed(1)}% under the next order. Probably a dump.
        </div>
      )}
      {flags.belowImportCost && (
        <div className="flex items-start gap-2 text-orange-600 dark:text-orange-400">
          <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
          Lowest sell is below your import cost ({formatISK(landedCost)}). Undercutting it loses money
          compared with hauling from Jita.
        </div>
      )}
      {flags.skipLowest && dumpUndercut > 0 && (
        <div className="text-xs text-muted-foreground">
          The sell suggestion skips this order.{' '}
          <button className="underline" onClick={() => onCopy(dumpUndercut)}>
            Copy {displayOrderPrice(dumpUndercut)}
          </button>{' '}
          to undercut it anyway.
        </div>
      )}
    </div>
  );
}
