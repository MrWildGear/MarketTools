import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Card, CardContent, CardHeader, CardTitle } from './ui/card';
import { Input } from './ui/input';
import { Label } from './ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from './ui/select';
import { ExportCalc, ImportCalc, MarketData, Profile, ReferencePrices, ShippingRoute } from '@/lib/types';
import { formatISK, formatPercent } from '@/lib/calculations';
import { routeForLocation } from '@/lib/useShippingRoutes';
import { cn } from '@/lib/utils';

interface ImportPanelProps {
  marketData: MarketData;
  reference: ReferencePrices | null;
  routes: ShippingRoute[];
  profile: Profile;
  /** Fees in Jita (your Trade Settings, without station standings). */
  jitaProfile: Profile;
  /** Price you would list at locally. */
  localSell: number;
  /** Reports the landed cost per unit (-1 when unknown). */
  onLandedCost: (cost: number) => void;
}

/** "Is it worth buying this in Jita and hauling it here?" */
export function ImportPanel({
  marketData,
  reference,
  routes,
  profile,
  jitaProfile,
  localSell,
  onLandedCost,
}: ImportPanelProps) {
  const [exportCalc, setExportCalc] = useState<ExportCalc | null>(null);
  const [manualRoute, setManualRoute] = useState<string | null>(null);
  const [quantity, setQuantity] = useState(1);
  const [calc, setCalc] = useState<ImportCalc | null>(null);

  const autoRoute = routeForLocation(routes, marketData.sellLocationId);
  const route =
    (manualRoute !== null ? routes.find((r) => r.name === manualRoute) : undefined) ?? autoRoute;

  const jitaSell = reference?.jita?.bestSell ?? -1;
  const volume = reference?.volume ?? null;
  const jitaBuy = reference?.jita?.bestBuy ?? -1;
  const inJita = marketData.sellLocationId === JITA_STATION_ID;

  useEffect(() => {
    if (!route || inJita || jitaSell <= 0 || localSell <= 0 || volume === null) {
      setExportCalc(null);
      return;
    }
    let cancelled = false;
    invoke<ExportCalc>('calculate_export', {
      localSell,
      jitaSell,
      jitaBuy,
      volume,
      quantity: Math.max(1, quantity),
      route,
      localProfile: profile,
      jitaProfile,
    })
      .then((c) => !cancelled && setExportCalc(c.valid ? c : null))
      .catch(console.error);
    return () => {
      cancelled = true;
    };
  }, [route, inJita, jitaSell, jitaBuy, volume, localSell, quantity, profile, jitaProfile]);

  useEffect(() => {
    if (!route || jitaSell <= 0 || volume === null) {
      setCalc(null);
      return;
    }
    let cancelled = false;
    invoke<ImportCalc>('calculate_import', {
      jitaSell,
      volume,
      localSell,
      quantity: Math.max(1, quantity),
      route,
      profile,
    })
      .then((c) => !cancelled && setCalc(c))
      .catch(console.error);
    return () => {
      cancelled = true;
    };
  }, [route, jitaSell, volume, localSell, quantity, profile]);

  useEffect(() => {
    onLandedCost(calc ? calc.landedCost : -1);
  }, [calc, onLandedCost]);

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
            <Select
              value={route?.name ?? ''}
              onValueChange={(v) => setManualRoute(v)}
            >
              <SelectTrigger>
                <SelectValue placeholder="No route for this location" />
              </SelectTrigger>
              <SelectContent>
                {routes.map((r) => (
                  <SelectItem key={r.name} value={r.name}>
                    {r.name}
                    {r === autoRoute
                      ? r.destinationIds.includes(marketData.sellLocationId)
                        ? ' (auto)'
                        : ' (default)'
                      : ''}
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
            No shipping route delivers here. Pick one, or add this location in the Shipping tab.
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
                  {formatISK(Math.abs(calc.profitPerUnit))} ({formatPercent(calc.margin)})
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

const JITA_STATION_ID = 60003760;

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
