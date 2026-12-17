import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Card, CardContent, CardHeader, CardTitle } from './ui/card';
import { Input } from './ui/input';
import { Label } from './ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from './ui/select';
import { ImportCalc, MarketData, Profile, ReferencePrices, ShippingRoute } from '@/lib/types';
import { formatISK, formatPercent } from '@/lib/calculations';
import { routeForLocation } from '@/lib/useShippingRoutes';
import { cn } from '@/lib/utils';

interface ImportPanelProps {
  marketData: MarketData;
  reference: ReferencePrices | null;
  routes: ShippingRoute[];
  profile: Profile;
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
  localSell,
  onLandedCost,
}: ImportPanelProps) {
  const [manualRoute, setManualRoute] = useState<string | null>(null);
  const [quantity, setQuantity] = useState(1);
  const [calc, setCalc] = useState<ImportCalc | null>(null);

  const autoRoute = routeForLocation(routes, marketData.sellLocationId);
  const route =
    (manualRoute !== null ? routes.find((r) => r.name === manualRoute) : undefined) ?? autoRoute;

  const jitaSell = reference?.jita?.bestSell ?? -1;
  const volume = reference?.volume ?? null;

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
        <CardTitle>Import from Jita</CardTitle>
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
                    {r === autoRoute ? ' (auto)' : ''}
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
      </CardContent>
    </Card>
  );
}
