import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import { Card, CardContent, CardHeader, CardTitle } from './ui/card';
import { Button } from './ui/button';
import { JitaCompare, Profile, ShippingRoute, WatchedOrder, Standing } from '@/lib/types';
import { routeForLocation } from '@/lib/useShippingRoutes';
import { formatISK, formatOrderPrice, formatPercent, displayOrderPrice } from '@/lib/calculations';
import { cn } from '@/lib/utils';
import { Check, Copy, ExternalLink } from 'lucide-react';

const STANDING_STYLE: Record<Standing, { label: string; className: string }> = {
  top: { label: 'Top', className: 'bg-green-600/15 text-green-600 dark:text-green-400' },
  tied: { label: 'Tied', className: 'bg-orange-500/15 text-orange-600 dark:text-orange-400' },
  beaten: { label: 'Beaten', className: 'bg-red-600/15 text-red-600 dark:text-red-400' },
  unknown: { label: '?', className: 'bg-muted text-muted-foreground' },
};

const JITA_STATION_ID = 60003760;

interface WatchTabProps {
  profile: Profile;
  routes: ShippingRoute[];
}

export function WatchTab({ profile, routes }: WatchTabProps) {
  const [list, setList] = useState<WatchedOrder[] | null>(null);
  const [vsJita, setVsJita] = useState<Map<number, JitaCompare>>(new Map());
  const [copied, setCopied] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    invoke<WatchedOrder[]>('get_watch_list').then(setList).catch(console.error);
    const unlisten = listen<WatchedOrder[]>('watch-list', (e) => setList(e.payload));
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  // Score every order against the Jita option whenever the list or settings change.
  useEffect(() => {
    if (!list || list.length === 0) return;
    let cancelled = false;
    const orders = list
      .filter((w) => w.locationId !== JITA_STATION_ID)
      .map((w) => ({
        orderId: w.orderId,
        isBuyOrder: w.isBuyOrder,
        price: w.price,
        jitaSell: w.jitaSell,
        jitaBuy: w.jitaBuy,
        volume: w.volume,
        quantity: Math.max(1, w.volumeRemain),
        route: routeForLocation(routes, w.locationId) ?? null,
      }));
    invoke<JitaCompare[]>('compare_orders_with_jita', { orders, profile })
      .then((r) => !cancelled && setVsJita(new Map(r.map((c) => [c.orderId, c]))))
      .catch(console.error);
    return () => {
      cancelled = true;
    };
  }, [list, routes, profile]);

  const copy = async (w: WatchedOrder) => {
    await writeText(formatOrderPrice(w.suggested));
    setCopied(w.orderId);
    setTimeout(() => setCopied(null), 2000);
  };

  const openInGame = async (typeId: number, characterName: string) => {
    try {
      await invoke('open_market_in_game', { typeId, characterName });
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  };

  const beaten = list?.filter((w) => w.standing === 'beaten').length ?? 0;

  return (
    <div className="flex flex-col gap-4 p-6">
      <Card>
        <CardHeader>
          <CardTitle>
            Your Orders
            {list && list.length > 0 && (
              <span className="ml-2 text-sm font-normal text-muted-foreground">
                {list.length} open, {beaten} beaten
              </span>
            )}
          </CardTitle>
        </CardHeader>
        <CardContent>
          {error && <p className="mb-2 text-sm text-red-600">{error}</p>}
          {list === null || list.length === 0 ? (
            <p className="text-sm text-muted-foreground">
              {list === null
                ? 'Loading…'
                : 'No open orders yet, or the first check has not finished. Log in on the Account tab; this updates every minute.'}
            </p>
          ) : (
            <table className="w-full text-sm">
              <thead className="text-left text-xs text-muted-foreground">
                <tr>
                  <th className="pb-2">Item</th>
                  <th className="pb-2 text-right">Yours</th>
                  <th className="pb-2 text-right">Best other</th>
                  <th className="pb-2 text-center">Status</th>
                  <th className="pb-2 text-right">Retake at</th>
                  <th />
                </tr>
              </thead>
              <tbody className="divide-y">
                {list.map((w) => {
                  const style = STANDING_STYLE[w.standing];
                  return (
                    <tr key={w.orderId} className="align-top">
                      <td className="py-2">
                        <div className="font-medium">
                          <span
                            className={cn(
                              'mr-1 rounded px-1 text-xs',
                              w.isBuyOrder ? 'bg-blue-600/15 text-blue-600' : 'bg-muted'
                            )}
                          >
                            {w.isBuyOrder ? 'BUY' : 'SELL'}
                          </span>
                          {w.typeName}
                        </div>
                        <div className="text-xs text-muted-foreground">
                          {w.volumeRemain}/{w.volumeTotal} · {w.locationName} · {w.characterName}
                        </div>
                        {w.error && <div className="text-xs text-red-600">{w.error}</div>}
                      </td>
                      <td className="py-2 text-right">{formatISK(w.price)}</td>
                      <td className="py-2 text-right">
                        {w.bestCompetitor >= 0 ? formatISK(w.bestCompetitor) : '—'}
                      </td>
                      <td className="py-2 text-center">
                        <span className={cn('rounded px-2 py-0.5 text-xs font-semibold', style.className)}>
                          {style.label}
                        </span>
                        <JitaBadge order={w} compare={vsJita.get(w.orderId)} />
                      </td>
                      <td className="py-2 text-right">
                        {w.suggested > 0 && (
                          <button
                            className="inline-flex items-center gap-1 font-mono hover:opacity-80"
                            onClick={() => copy(w)}
                            title="Copy price"
                          >
                            {displayOrderPrice(w.suggested)}
                            {copied === w.orderId ? (
                              <Check className="h-3 w-3 text-green-600" />
                            ) : (
                              <Copy className="h-3 w-3" />
                            )}
                          </button>
                        )}
                      </td>
                      <td className="py-2 pl-2 text-right">
                        <Button
                          variant="ghost"
                          size="sm"
                          className="h-7 w-7 p-0"
                          title="Open market in game"
                          onClick={() => openInGame(w.typeId, w.characterName)}
                        >
                          <ExternalLink className="h-4 w-4" />
                        </Button>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          )}
          <p className="mt-3 text-xs text-muted-foreground">
            Market books refresh about every 5 minutes. Orders on your other logged-in characters are
            not counted as competition. Buy orders are compared at the same station only. "vs Jita"
            is green when your order beats the Jita option: for a sell, shipping the stock to Jita
            and listing it there; for a buy, buying in Jita and shipping it here. It includes fees
            and, where a Shipping route serves the station, shipping.
          </p>
        </CardContent>
      </Card>
    </div>
  );
}

/** Green when the order beats the Jita option, red when Jita would be better. */
function JitaBadge({ order, compare }: { order: WatchedOrder; compare?: JitaCompare }) {
  if (order.locationId === JITA_STATION_ID || !compare?.valid) return null;
  const better = compare.pct >= 0;
  const what = order.isBuyOrder
    ? better
      ? 'Cheaper than buying in Jita and shipping it here'
      : 'Dearer than buying in Jita and shipping it here'
    : better
      ? 'Nets more than shipping it to Jita and selling there'
      : 'Nets less than shipping it to Jita and selling there';
  return (
    <div
      className={cn(
        'mt-1 text-xs font-medium',
        better ? 'text-green-600 dark:text-green-400' : 'text-red-600 dark:text-red-400'
      )}
      title={`${what}${compare.shipped ? '' : ' (no shipping route for this station, so shipping is not counted)'}`}
    >
      {better ? '+' : '−'}
      {formatPercent(Math.abs(compare.pct))} vs Jita
      {!compare.shipped && '*'}
    </div>
  );
}
