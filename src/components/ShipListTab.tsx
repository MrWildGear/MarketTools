import { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import { Card, CardContent, CardHeader, CardTitle } from './ui/card';
import { Button } from './ui/button';
import { Input } from './ui/input';
import { Label } from './ui/label';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from './ui/select';
import { Profile, ShipFilter, ShipList, ShipListSettings, ShipPath, ShipRoute } from '@/lib/types';
import { formatISK, formatQuantity, signedPct } from '@/lib/calculations';
import { cn } from '@/lib/utils';
import { Check, ChevronDown, ChevronRight, ClipboardList, RefreshCw, X } from 'lucide-react';

const EMPTY_SETTINGS: ShipListSettings = { excluded: [], locations: null, cargoM3: null, to: null };
const ALL = 'all';

function dataAge(secs: number): string {
  if (secs < 60) return 'just now';
  if (secs < 3600) return `${Math.floor(secs / 60)} min ago`;
  return `${Math.floor(secs / 3600)} h ago`;
}

function formatM3(v: number): string {
  return `${v.toLocaleString('en-US', { maximumFractionDigits: 1 })} m³`;
}

interface ShipListTabProps {
  profile: Profile;
}

/** What to haul where, from your character and corp hangars (no export needed). */
export function ShipListTab({ profile }: ShipListTabProps) {
  const [settings, setSettings] = useState<ShipListSettings | null>(null);
  const [search, setSearch] = useState('');
  const [debouncedSearch, setDebouncedSearch] = useState('');
  const [list, setList] = useState<ShipList | null>(null);
  // Reading assets and prices (only when you press the button).
  const [fetching, setFetching] = useState(false);
  // Bumped after each fetch so the filtered list is rebuilt from the new data.
  const [dataVersion, setDataVersion] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  const [copied, setCopied] = useState<string | null>(null);
  const request = useRef(0);

  useEffect(() => {
    invoke<ShipListSettings>('load_ship_list_settings')
      .then(setSettings)
      .catch(() => setSettings(EMPTY_SETTINGS));
  }, []);

  useEffect(() => {
    const t = setTimeout(() => setDebouncedSearch(search), 300);
    return () => clearTimeout(t);
  }, [search]);

  const saveSettings = (next: ShipListSettings) => {
    setSettings(next);
    invoke('save_ship_list_settings', { settings: next }).catch(console.error);
  };

  const filter: ShipFilter | null = settings && {
    search: debouncedSearch,
    excludedTypeIds: settings.excluded.map((e) => e.typeId),
    locations: settings.locations,
    cargoM3: settings.cargoM3,
    to: settings.to,
  };
  const filterKey = JSON.stringify(filter);

  // Rebuild the list from the data already read whenever a filter changes.
  // This never reads assets or prices itself.
  useEffect(() => {
    if (!filter) return;
    const id = ++request.current;
    invoke<ShipList | null>('build_ship_list', { profile, filter, refresh: false })
      .then((l) => {
        if (id !== request.current) return;
        setList(l);
        setError(null);
      })
      .catch((e) => id === request.current && setError(String(e)));
    // filterKey stands for filter.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [filterKey, profile, dataVersion]);

  /** Read assets and market prices now (can take a minute). */
  const fetchData = () => {
    if (!filter || fetching) return;
    setFetching(true);
    invoke<ShipList | null>('build_ship_list', { profile, filter, refresh: true })
      .then(() => setDataVersion((v) => v + 1))
      .catch((e) => setError(String(e)))
      .finally(() => setFetching(false));
  };

  const exclude = (typeId: number, name: string) => {
    if (!settings || settings.excluded.some((e) => e.typeId === typeId)) return;
    saveSettings({ ...settings, excluded: [...settings.excluded, { typeId, name }] });
  };

  const fromId = settings?.locations?.length === 1 ? settings.locations[0] : null;

  // Destinations reachable from the chosen stock location (or from any), one entry each.
  const toChoices: ShipPath[] = [];
  for (const p of list?.paths ?? []) {
    if (fromId !== null && p.fromId !== fromId) continue;
    const seen = toChoices.find((c) => c.toId === p.toId);
    if (seen) seen.items += p.items;
    else toChoices.push({ ...p });
  }
  toChoices.sort((a, b) => b.items - a.items || a.toName.localeCompare(b.toName));

  const pickFrom = (value: string) => {
    if (!settings) return;
    const from = value === ALL ? null : Number(value);
    // Keep the destination only if it is still reachable from the new origin.
    const stillValid =
      settings.to !== null &&
      (list?.paths ?? []).some((p) => p.toId === settings.to && (from === null || p.fromId === from));
    saveSettings({ ...settings, locations: from === null ? null : [from], to: stillValid ? settings.to : null });
  };

  const pickTo = (value: string) => {
    if (!settings) return;
    saveSettings({ ...settings, to: value === ALL ? null : Number(value) });
  };

  const copyRoute = async (r: ShipRoute) => {
    const text = r.lines
      .filter((l) => l.fits)
      .map((l) => `${l.typeName}\t${l.quantity}`)
      .join('\n');
    await writeText(text);
    const key = `${r.fromId}-${r.toId}`;
    setCopied(key);
    setTimeout(() => setCopied(null), 2000);
  };

  const toggleRoute = (key: string) => {
    const next = new Set(collapsed);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    setCollapsed(next);
  };

  const totalGain = list?.routes.reduce((sum, r) => sum + r.gainTotal, 0) ?? 0;

  return (
    <div className="flex flex-col gap-4 p-6">
      <Card>
        <CardHeader className="flex flex-row items-center justify-between space-y-0">
          <CardTitle>
            Ship List
            {list && (
              <span className="ml-2 text-sm font-normal text-muted-foreground">
                {list.routes.length} route{list.routes.length === 1 ? '' : 's'}, {formatISK(totalGain)}{' '}
                to gain · {list.checked} stacks checked
                {list.unpriced > 0 && `, ${list.unpriced} without prices`}
              </span>
            )}
          </CardTitle>
          <div className="flex items-center gap-2">
            {list && (
              <span className="text-xs text-muted-foreground">
                Data from {dataAge(list.dataAgeSecs)}
              </span>
            )}
            <Button size="sm" variant="outline" onClick={fetchData} disabled={fetching || !settings}>
              <RefreshCw className={cn('mr-2 h-4 w-4', fetching && 'animate-spin')} />
              {fetching ? 'Reading…' : list ? 'Refresh data' : 'Build list'}
            </Button>
          </div>
        </CardHeader>
        <CardContent className="space-y-4">
          <div className="grid grid-cols-[1fr_auto] gap-4">
            <div className="space-y-1">
              <Label htmlFor="ship-search">Search items</Label>
              <Input
                id="ship-search"
                placeholder="e.g. tritanium, booster, plate"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
              />
            </div>
            <div className="space-y-1">
              <Label htmlFor="ship-cargo">Cargo limit per route (m³)</Label>
              <Input
                id="ship-cargo"
                type="number"
                min="0"
                placeholder="No limit"
                className="w-44"
                value={settings?.cargoM3 ?? ''}
                onChange={(e) =>
                  settings &&
                  saveSettings({
                    ...settings,
                    cargoM3: e.target.value === '' ? null : Math.max(0, parseFloat(e.target.value) || 0),
                  })
                }
              />
            </div>
          </div>

          {list && list.stockLocations.length > 0 && (
            <div className="grid grid-cols-2 gap-4">
              <div className="space-y-1">
                <Label>From (where the stock is)</Label>
                <Select value={fromId === null ? ALL : String(fromId)} onValueChange={pickFrom}>
                  <SelectTrigger>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value={ALL}>All stock locations</SelectItem>
                    {list.stockLocations.map((l) => (
                      <SelectItem key={l.locationId} value={String(l.locationId)}>
                        {l.locationName} ({l.stacks} stacks)
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>
              <div className="space-y-1">
                <Label>To (only places a route reaches)</Label>
                <Select value={settings?.to == null ? ALL : String(settings.to)} onValueChange={pickTo}>
                  <SelectTrigger>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value={ALL}>All destinations</SelectItem>
                    {toChoices.map((p) => (
                      <SelectItem key={p.toId} value={String(p.toId)}>
                        {p.toName} ({p.items} worth moving)
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
                {toChoices.length === 0 && (
                  <p className="text-xs text-orange-600 dark:text-orange-400">
                    No route reaches anywhere from here. Set both ends of a route in Settings → Shipping.
                  </p>
                )}
              </div>
            </div>
          )}

          {settings && settings.excluded.length > 0 && (
            <div className="space-y-1">
              <Label>Excluded items</Label>
              <div className="flex flex-wrap gap-2">
                {settings.excluded.map((e) => (
                  <span key={e.typeId} className="flex items-center gap-1 rounded border px-2 py-1 text-xs">
                    {e.name}
                    <button
                      aria-label={`Include ${e.name} again`}
                      title="Include again"
                      onClick={() =>
                        saveSettings({
                          ...settings,
                          excluded: settings.excluded.filter((x) => x.typeId !== e.typeId),
                        })
                      }
                    >
                      <X className="h-3 w-3" />
                    </button>
                  </span>
                ))}
              </div>
            </div>
          )}

          {error && <p className="text-sm text-red-600">{error}</p>}
          {list?.warnings.map((w) => (
            <p key={w} className="text-sm text-orange-600 dark:text-orange-400">
              {w}
            </p>
          ))}
          {fetching && (
            <p className="text-sm text-muted-foreground">
              Reading your assets and market prices… this can take a minute. Other tabs keep working.
            </p>
          )}
          {!list && !fetching && (
            <p className="text-sm text-muted-foreground">
              Press <span className="font-medium">Build list</span> to read your hangars and market
              prices. Nothing is fetched until you do.
            </p>
          )}
          {list && list.routes.length === 0 && !fetching && (
            <p className="text-sm text-muted-foreground">
              Nothing worth moving with the current filters. The margin that counts as worth moving
              is in Settings → Trade.
            </p>
          )}
        </CardContent>
      </Card>

      {list?.routes.map((r) => {
        const key = `${r.fromId}-${r.toId}`;
        const open = !collapsed.has(key);
        const Chevron = open ? ChevronDown : ChevronRight;
        return (
          <Card key={key}>
            <CardHeader className="flex flex-row items-center justify-between space-y-0 py-3">
              <button className="flex flex-wrap items-center gap-x-3 text-left" onClick={() => toggleRoute(key)}>
                <span className="flex items-center gap-1 font-semibold">
                  <Chevron className="h-4 w-4" />
                  {r.fromName} → {r.toName}
                </span>
                <span className="text-xs text-muted-foreground">
                  {r.items} item{r.items === 1 ? '' : 's'} · {formatM3(r.m3)} · shipping{' '}
                  {formatISK(r.shipCost)} ·{' '}
                  <span className={r.gainTotal >= 0 ? 'text-green-600 dark:text-green-400' : 'text-red-600'}>
                    {r.gainTotal >= 0 ? '+' : '−'}
                    {formatISK(Math.abs(r.gainTotal))}
                  </span>
                </span>
              </button>
              <Button size="sm" variant="ghost" onClick={() => copyRoute(r)} title="Copy item list (name and quantity per line)">
                {copied === key ? (
                  <Check className="mr-2 h-4 w-4 text-green-600" />
                ) : (
                  <ClipboardList className="mr-2 h-4 w-4" />
                )}
                Copy list
              </Button>
            </CardHeader>
            {open && (
              <CardContent>
                <table className="w-full text-sm">
                  <thead className="text-left text-xs text-muted-foreground">
                    <tr>
                      <th className="pb-2">Item</th>
                      <th className="pb-2 text-right">Qty</th>
                      <th className="pb-2 text-right">Volume</th>
                      <th className="pb-2 text-right">Sell here</th>
                      <th className="pb-2 text-right">There</th>
                      <th className="pb-2 text-right">Gain</th>
                      <th className="pb-2 text-right">ISK/m³</th>
                      <th />
                    </tr>
                  </thead>
                  <tbody className="divide-y">
                    {r.lines.map((l) => (
                      <tr
                        key={`${l.owner}-${l.typeId}`}
                        className={cn('align-top', !l.fits && 'opacity-40')}
                        title={l.fits ? undefined : 'Does not fit in the cargo limit'}
                      >
                        <td className="py-2">
                          <div className="font-medium">{l.typeName}</div>
                          <div className="text-xs text-muted-foreground">{l.owner}</div>
                        </td>
                        <td className="py-2 text-right">{formatQuantity(l.quantity)}</td>
                        <td className="py-2 text-right">{formatM3(l.m3)}</td>
                        <td className="py-2 text-right">
                          {l.keepAvailable ? (
                            formatISK(l.keepNet)
                          ) : (
                            <span className="text-xs text-muted-foreground">no market</span>
                          )}
                        </td>
                        <td className="py-2 text-right" title={`Lists at ${formatISK(l.listPrice)}`}>
                          {formatISK(l.netThere)}
                        </td>
                        <td className="py-2 text-right">
                          <div className="font-medium text-green-600 dark:text-green-400">
                            {formatISK(l.gainTotal)}
                          </div>
                          {l.keepAvailable && (
                            <div className="text-xs text-muted-foreground">{signedPct(l.gainPct)}</div>
                          )}
                        </td>
                        <td className="py-2 text-right">{l.m3 > 0 ? formatISK(l.gainPerM3) : '—'}</td>
                        <td className="py-2 pl-2 text-right">
                          <Button
                            variant="ghost"
                            size="sm"
                            className="h-7 px-2 text-xs"
                            onClick={() => exclude(l.typeId, l.typeName)}
                            title="Always leave this item out"
                          >
                            Exclude
                          </Button>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </CardContent>
            )}
          </Card>
        );
      })}

      <p className="px-1 text-xs text-muted-foreground">
        Reads items in your character and corp hangars (and containers there); fitted modules, ship
        cargo, assembled ships and blueprint copies are left out. "Sell here" and "There" are per unit
        after broker fee and sales tax, listing one tick under the best sell; "There" also takes off
        shipping. Each route counts as one contract for the minimum fee. With a cargo limit the best
        ISK per m³ goes first. Asset data from EVE updates about once an hour.
      </p>
    </div>
  );
}
