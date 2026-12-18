import { Card, CardContent, CardHeader, CardTitle } from './ui/card';
import { Input } from './ui/input';
import { Label } from './ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from './ui/select';
import { ExportCalc, ShippingRoute } from '@/lib/types';
import type { ExportAnalysisState } from '@/lib/useExportAnalysis';
import { formatISK, formatPercent } from '@/lib/calculations';
import { cn } from '@/lib/utils';

interface ImportPanelProps {
  state: ExportAnalysisState;
  routes: ShippingRoute[];
}

/** Shipping numbers from the analysis, with the route and quantity controls. */
export function ImportPanel({ state, routes }: ImportPanelProps) {
  const { analysis, setRouteOverride, quantity, setQuantity } = state;
  const route = analysis?.route ?? null;
  const calc = analysis?.import ?? null;
  const exportCalc = analysis?.export ?? null;
  const volume = analysis?.reference?.volume ?? null;
  const localSell = analysis?.suggestedSell ?? -1;
  const label = (r: ShippingRoute) =>
    r.name === route?.name && route.source !== 'manual' ? ` (${route.source === 'default' ? 'default' : 'auto'})` : '';

  if (routes.length === 0) {
    return null;
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle>Shipping</CardTitle>
      </CardHeader>
      <CardContent className="space-y-3 text-sm">
        <div className="grid grid-cols-2 gap-4">
          <div className="space-y-1">
            <Label>Route</Label>
            <Select value={route?.name ?? ''} onValueChange={(v) => setRouteOverride(v)}>
              <SelectTrigger>
                <SelectValue placeholder="No route for this location" />
              </SelectTrigger>
              <SelectContent>
                {routes.map((r) => (
                  <SelectItem key={r.name} value={r.name}>
                    {r.name}
                    {label(r)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
          <div className="space-y-1">
            <Label htmlFor="import-qty">Quantity</Label>
            <Input
              id="import-qty"
              type="number"
              min="1"
              value={quantity}
              onChange={(e) => setQuantity(parseInt(e.target.value, 10) || 1)}
            />
          </div>
        </div>

        {!route ? (
          <div className="text-muted-foreground">
            No shipping route delivers here. Pick one, or add this location in Settings → Shipping.
          </div>
        ) : !calc ? (
          <div className="text-muted-foreground">Waiting for Jita prices…</div>
        ) : (
          <div className="grid grid-cols-2 gap-x-4 gap-y-1">
            <span className="col-span-2 font-semibold">Import from Jita</span>
            <span className="text-muted-foreground">Volume</span>
            <span className="text-right">{volume} m³ / unit</span>
            <span className="text-muted-foreground">Shipping / unit</span>
            <span className="text-right">{formatISK(calc.shipCostPerUnit)}</span>
            <span className="text-muted-foreground">Landed cost / unit</span>
            <span className="text-right">{formatISK(calc.landedCost)}</span>
            <span className="text-muted-foreground">Break-even sell</span>
            <span className="text-right">{formatISK(calc.breakEvenSell)}</span>
            <span className="font-semibold" title="Set the % in Settings → Trade">
              Sell for {formatPercent(calc.targetProfit)} on cost
            </span>
            <span className="text-right font-semibold">
              {Number.isFinite(calc.targetSell) ? formatISK(calc.targetSell) : '—'}
              <span className="ml-1 text-xs font-normal text-muted-foreground">
                (+{formatISK(calc.targetProfitPerUnit)} / unit)
              </span>
            </span>
            {localSell > 0 && (
              <>
                <span className="font-bold">Profit / unit</span>
                <span
                  className={cn(
                    'text-right font-bold',
                    calc.profitPerUnit >= 0 ? 'text-green-600' : 'text-red-600'
                  )}
                >
                  {calc.profitPerUnit < 0 ? '−' : ''}
                  {formatISK(Math.abs(calc.profitPerUnit))} ({formatPercent(calc.markup)} on cost)
                </span>
                <span className="col-span-2">
                  <span
                    className={cn(
                      'block rounded-md px-3 py-1 text-xs font-medium',
                      calc.meetsTarget
                        ? 'bg-green-600/10 text-green-600 dark:text-green-400'
                        : 'bg-orange-500/10 text-orange-600 dark:text-orange-400'
                    )}
                  >
                    {calc.meetsTarget
                      ? `The market here (${formatISK(localSell)}) beats your ${formatPercent(calc.targetProfit)} target`
                      : `The market here (${formatISK(localSell)}) is under your ${formatPercent(calc.targetProfit)} target of ${formatISK(calc.targetSell)}`}
                  </span>
                </span>
                <span className="text-muted-foreground">Profit total</span>
                <span className="text-right">
                  {calc.profitTotal < 0 ? '−' : ''}
                  {formatISK(Math.abs(calc.profitTotal))}
                </span>
              </>
            )}
          </div>
        )}

        {exportCalc && <ExportSummary calc={exportCalc} quantity={Math.max(1, quantity)} />}
      </CardContent>
    </Card>
  );
}

function signedISK(v: number): string {
  return `${v < 0 ? '−' : '+'}${formatISK(Math.abs(v))}`;
}

function signedPct(v: number): string {
  return `${v < 0 ? '−' : '+'}${formatPercent(Math.abs(v))}`;
}

/** "Sell it here, or haul it to Jita?" for stock you already hold here. */
function ExportSummary({ calc, quantity }: { calc: ExportCalc; quantity: number }) {
  const jitaBetter = calc.diff > 0;
  return (
    <div className="space-y-2 border-t pt-3">
      <div className="font-semibold">Sell here or ship to Jita?</div>
      <div
        className={cn(
          'rounded-md px-3 py-2 font-medium',
          jitaBetter
            ? 'bg-green-600/10 text-green-600 dark:text-green-400'
            : 'bg-orange-500/10 text-orange-600 dark:text-orange-400'
        )}
      >
        {jitaBetter
          ? `Shipping to Jita makes ${formatISK(calc.diff)} more per unit (${signedPct(calc.diffPct)})`
          : `Selling here makes ${formatISK(-calc.diff)} more per unit (Jita ${signedPct(calc.diffPct)})`}
      </div>
      <div className="grid grid-cols-2 gap-x-4 gap-y-1">
        <span className="text-muted-foreground">Here, after fees</span>
        <span className="text-right">{formatISK(calc.hereNet)}</span>
        <span className="text-muted-foreground">Shipping to Jita / unit</span>
        <span className="text-right">{formatISK(calc.shipCostPerUnit)}</span>
        <span className="text-muted-foreground">
          Jita, listed at {formatISK(calc.jitaList)}
        </span>
        <span className="text-right">
          {formatISK(calc.jitaNet)}{' '}
          <span className={calc.diff >= 0 ? 'text-green-600' : 'text-red-600'}>
            ({signedPct(calc.diffPct)})
          </span>
        </span>
        {calc.instantNet !== 0 && (
          <>
            <span className="text-muted-foreground">Jita, sold to buy orders</span>
            <span className="text-right">
              {formatISK(calc.instantNet)}{' '}
              <span className={calc.instantDiff >= 0 ? 'text-green-600' : 'text-red-600'}>
                ({signedPct(calc.instantDiffPct)})
              </span>
            </span>
          </>
        )}
      </div>
      <p className="text-xs text-muted-foreground">
        Per unit, after broker fee, sales tax and shipping. Assumes your route costs the same back
        to Jita.
        {quantity > 1 && ` For ${quantity} units, Jita is ${signedISK(calc.diff * quantity)} in total.`}
      </p>
    </div>
  );
}
