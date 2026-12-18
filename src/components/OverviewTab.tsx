import { useMemo } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Card, CardContent, CardHeader, CardTitle } from './ui/card';
import { Separator } from './ui/separator';
import { RadioGroup, RadioGroupItem } from './ui/radio-group';
import { Label } from './ui/label';
import { Switch } from './ui/switch';
import { AutoCopyMode, Profile, ShippingRoute } from '@/lib/types';
import type { ExportAnalysisState } from '@/lib/useExportAnalysis';
import { FiresaleBanner } from './FiresaleBanner';
import { ImportPanel } from './ImportPanel';
import { formatISK, formatPercent, formatOrderPrice, displayOrderPrice, formatQuantity } from '@/lib/calculations';
import { cn } from '@/lib/utils';
import { Copy, Check, ExternalLink } from 'lucide-react';
import { Button } from './ui/button';

interface OverviewTabProps {
  state: ExportAnalysisState;
  routes: ShippingRoute[];
  profile: Profile;
  autoCopyEnabled: boolean;
  autoCopyMode: AutoCopyMode;
  onAutoCopyChange: (enabled: boolean, mode?: AutoCopyMode) => void;
}

/** View of the last export's analysis (all numbers come from analyze_export). */
export function OverviewTab({
  state,
  routes,
  profile,
  autoCopyEnabled,
  autoCopyMode,
  onAutoCopyChange,
}: OverviewTabProps) {
  const { analysis, copy, copiedTag } = state;
  const marketData = analysis?.market ?? null;
  const reference = analysis?.reference ?? null;
  const flags = analysis?.firesale ?? null;
  const effectiveSell = analysis?.suggestedSell ?? -1;
  const calculated = analysis?.trade ?? null;
  const standings = analysis?.standings ?? null;
  const standingsError = analysis?.standingsError ?? null;
  const copied = copiedTag !== null;
  const copiedMode = copiedTag;

  const handleCopy = (text: string) => copy(text).catch(console.error);

  const getPriceForMode = (mode: AutoCopyMode): string | null => {
    if (!analysis) return null;
    const price = mode === 'sell' ? analysis.suggestedSell : analysis.suggestedBuy;
    return price >= 0 ? formatOrderPrice(price) : null;
  };

  const handleCopyMode = (mode: AutoCopyMode) => {
    const price = getPriceForMode(mode);
    if (price) copy(price, mode).catch(console.error);
  };

  const marginColorClass = useMemo(() => {
    if (!calculated) return '';
    const marginPercent = calculated.margin / 100;
    if (marginPercent >= profile.marginThreshold) {
      return 'border-green-500 text-green-600 dark:text-green-400';
    }
    if (marginPercent > profile.minimumThreshold) {
      return 'border-orange-500 text-orange-600 dark:text-orange-400';
    }
    return 'border-red-500 text-red-600 dark:text-red-400';
  }, [calculated, profile]);

  return (
    <div className="flex flex-col gap-4 p-6">
      {/* Item Name */}
      <div className="mb-4">
        <h2 className="flex items-center gap-2 text-2xl font-bold">
          {marketData?.itemName || 'No item selected'}
          {marketData && (
            <Button
              variant="ghost"
              size="sm"
              className="h-7 w-7 p-0"
              title="Open market in game"
              onClick={() =>
                invoke('open_market_in_game', { typeId: marketData.typeId }).catch((e) =>
                  console.error(e)
                )
              }
            >
              <ExternalLink className="h-4 w-4" />
            </Button>
          )}
        </h2>
      </div>

      {/* Prices */}
      <div className="grid grid-cols-2 gap-4">
        <Card>
          <CardHeader>
            <CardTitle>Sell</CardTitle>
          </CardHeader>
          <CardContent>
            <div
              className="cursor-pointer text-lg font-bold hover:opacity-80"
              onClick={() => {
                const price = getPriceForMode('sell');
                if (price) handleCopy(price);
              }}
            >
              {marketData && marketData.sellPrice >= 0
                ? formatISK(marketData.sellPrice)
                : 'No orders in range'}
            </div>
            {effectiveSell >= 0 && (
              <div className="text-sm">
                List at <span className="font-mono">{displayOrderPrice(effectiveSell)}</span>
                {flags?.skipLowest && (
                  <span className="text-muted-foreground"> (skipping dump)</span>
                )}
              </div>
            )}
            {marketData && marketData.sellPrice >= 0 && (
              <div className="text-sm text-muted-foreground mt-2 space-y-1">
                <div className="flex gap-2">
                  <span>
                    {marketData.sellOrderCount} order{marketData.sellOrderCount !== 1 ? 's' : ''}
                  </span>
                  {marketData.sellTotalQuantity > 0 && (
                    <span>
                      {formatQuantity(marketData.sellTotalQuantity)} units
                    </span>
                  )}
                </div>
                {marketData.sellTotalQuantity > 0 && (
                  <div>
                    {formatISK(marketData.sellTotalIskValue)}
                  </div>
                )}
              </div>
            )}
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardTitle>Buy</CardTitle>
          </CardHeader>
          <CardContent>
            <div
              className="cursor-pointer text-lg font-bold hover:opacity-80"
              onClick={() => {
                const price = getPriceForMode('buy');
                if (price) handleCopy(price);
              }}
            >
              {marketData && marketData.buyPrice >= 0
                ? formatISK(marketData.buyPrice)
                : 'No orders in range'}
            </div>
            {marketData && marketData.suggestedBuy >= 0 && (
              <div className="text-sm">
                List at <span className="font-mono">{displayOrderPrice(marketData.suggestedBuy)}</span>
              </div>
            )}
            {marketData && marketData.buyPrice >= 0 && (
              <div className="text-sm text-muted-foreground mt-2 space-y-1">
                <div className="flex gap-2">
                  <span>
                    {marketData.buyOrderCount} order{marketData.buyOrderCount !== 1 ? 's' : ''}
                  </span>
                  {marketData.buyTotalQuantity > 0 && (
                    <span>
                      {formatQuantity(marketData.buyTotalQuantity)} units
                    </span>
                  )}
                </div>
                {marketData.buyTotalQuantity > 0 && (
                  <div>
                    {formatISK(marketData.buyTotalIskValue)}
                  </div>
                )}
              </div>
            )}
          </CardContent>
        </Card>
      </div>

      {marketData && flags && (
        <FiresaleBanner
          flags={flags}
          bestSell={marketData.sellPrice}
          landedCost={analysis?.import?.landedCost ?? -1}
          dumpUndercut={marketData.suggestedSell}
          onCopy={(p) => handleCopy(formatOrderPrice(p))}
        />
      )}

      {/* Jita reference prices */}
      {marketData && (
        <Card>
          <CardHeader>
            <CardTitle>Jita 4-4</CardTitle>
          </CardHeader>
          <CardContent className="text-sm">
            {reference?.jita ? (
              <div className="grid grid-cols-2 gap-4">
                <div>
                  <div className="text-muted-foreground">Sell</div>
                  <div className="font-bold">
                    {reference.jita.bestSell >= 0 ? formatISK(reference.jita.bestSell) : 'No orders'}
                  </div>
                </div>
                <div>
                  <div className="text-muted-foreground">Buy</div>
                  <div className="font-bold">
                    {reference.jita.bestBuy >= 0 ? formatISK(reference.jita.bestBuy) : 'No orders'}
                  </div>
                </div>
              </div>
            ) : reference ? (
              <div className="text-muted-foreground">{reference.errors.join('; ') || 'Unavailable'}</div>
            ) : (
              <div className="text-muted-foreground">Loading Jita prices…</div>
            )}
          </CardContent>
        </Card>
      )}

      {analysis && <ImportPanel state={state} routes={routes} />}

      {marketData && profile.autoStandings && (
        <p className="text-xs text-muted-foreground">
          {standingsError ? (
            <span className="text-orange-600">Standings: {standingsError}</span>
          ) : !standings ? (
            'Loading standings…'
          ) : standings.isStructure ? (
            `${standings.locationName} is a player structure: broker fee comes from Settings → Trade.`
          ) : (
            <>
              Broker fee uses your standings at {standings.locationName}: {standings.corpName}{' '}
              {standings.corpStanding.toFixed(2)}
              {standings.factionName &&
                `, ${standings.factionName} ${standings.factionStanding.toFixed(2)}`}
            </>
          )}
        </p>
      )}

      {/* Financial Calculations */}
      {calculated && calculated.revenue > 0 && (
        <>
          <Separator />
          <div className="grid grid-cols-2 gap-4">
            <div className="space-y-2">
              <div className="flex justify-between">
                <Label>Revenue</Label>
                <span className="text-sm">
                  {formatISK(calculated.revenue)}
                </span>
              </div>
              <div className="flex justify-between">
                <Label>Cost of Sales</Label>
                <span className="text-sm">
                  {formatISK(calculated.costOfSales)}
                </span>
              </div>
              <div className="flex justify-between font-bold">
                <Label>Profit</Label>
                <span className="text-sm">{formatISK(calculated.profit)}</span>
              </div>
            </div>

            <div className="space-y-2">
              <div className="flex justify-between">
                <Label>Buy Order Cost</Label>
                <span className="text-sm">
                  {formatISK(calculated.buyOrderCost)}
                </span>
              </div>
              <div className="flex justify-between">
                <Label>Sell Order Cost</Label>
                <span className="text-sm">
                  {formatISK(calculated.sellOrderCost)}
                </span>
              </div>
            </div>
          </div>

          <Separator />

          {/* Profit Margin and Markup */}
          <div className="grid grid-cols-2 gap-4">
            <Card className={cn('border-2', marginColorClass)}>
              <CardHeader>
                <CardTitle>Profit Margin</CardTitle>
              </CardHeader>
              <CardContent>
                <div className="text-2xl font-bold">
                  {formatPercent(calculated.margin)}
                </div>
                <p className="text-xs text-muted-foreground">
                  (Profit / Revenue)
                </p>
              </CardContent>
            </Card>

            <Card>
              <CardHeader>
                <CardTitle>Cost Markup</CardTitle>
              </CardHeader>
              <CardContent>
                <div className="text-2xl font-bold">
                  {formatPercent(calculated.markup)}
                </div>
                <p className="text-xs text-muted-foreground">
                  (Profit / Cost of Sales)
                </p>
              </CardContent>
            </Card>
          </div>
        </>
      )}

      {/* Auto Copy Settings */}
      <Separator />
      <Card>
        <CardHeader>
          <CardTitle>Auto Copy</CardTitle>
        </CardHeader>
        <CardContent className="space-y-4">
          <div className="flex items-center justify-between">
            <Label htmlFor="auto-copy">Enable auto copy</Label>
            <Switch
              id="auto-copy"
              checked={autoCopyEnabled}
              onCheckedChange={(checked) => onAutoCopyChange(checked)}
            />
          </div>

          <RadioGroup
            value={autoCopyMode}
            onValueChange={(value) => onAutoCopyChange(autoCopyEnabled, value as AutoCopyMode)}
            className="grid grid-cols-2 gap-3"
          >
            <div className="flex items-center justify-between">
              <div className="flex items-center space-x-2">
                <RadioGroupItem value="sell" id="sell" />
                <Label htmlFor="sell" className="cursor-pointer">
                  Sell price
                </Label>
              </div>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => handleCopyMode('sell')}
                disabled={effectiveSell < 0}
                className="h-7 w-7 p-0"
              >
                {copied && copiedMode === 'sell' ? (
                  <Check className="h-4 w-4 text-green-600" />
                ) : (
                  <Copy className="h-4 w-4" />
                )}
              </Button>
            </div>
            <div className="flex items-center justify-between">
              <div className="flex items-center space-x-2">
                <RadioGroupItem value="buy" id="buy" />
                <Label htmlFor="buy" className="cursor-pointer">
                  Buy price
                </Label>
              </div>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => handleCopyMode('buy')}
                disabled={!marketData || marketData.suggestedBuy < 0}
                className="h-7 w-7 p-0"
              >
                {copied && copiedMode === 'buy' ? (
                  <Check className="h-4 w-4 text-green-600" />
                ) : (
                  <Copy className="h-4 w-4" />
                )}
              </Button>
            </div>
          </RadioGroup>

          {copied && (
            <div className="flex items-center gap-2 text-sm text-green-600 dark:text-green-400">
              <Check className="h-4 w-4" />
              Copied to clipboard
            </div>
          )}
        </CardContent>
      </Card>
    </div>
  );
}
