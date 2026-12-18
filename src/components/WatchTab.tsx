import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import { Card, CardContent, CardHeader, CardTitle } from './ui/card';
import { Button } from './ui/button';
import { JitaCompare, Relocation, OrderSlots, Standing, WatchedOrder } from '@/lib/types';
import { formatISK, formatOrderPrice, displayOrderPrice, signedPct } from '@/lib/calculations';
import { cn, groupBy } from '@/lib/utils';
import { ArrowDown, ArrowUp, Check, ChevronDown, ChevronRight, Copy, ExternalLink, Star } from 'lucide-react';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from './ui/select';
import { useTrackedItems } from '@/lib/useTrackedItems';

const STANDING_STYLE: Record<Standing, { label: string; className: string }> = {
  top: { label: 'Top', className: 'bg-green-600/15 text-green-600 dark:text-green-400' },
  tied: { label: 'Tied', className: 'bg-orange-500/15 text-orange-600 dark:text-orange-400' },
  beaten: { label: 'Beaten', className: 'bg-red-600/15 text-red-600 dark:text-red-400' },
  qtyUndercut: {
    label: 'Qty undercut',
    className: 'bg-red-600/25 text-red-700 ring-1 ring-red-600/50 dark:text-red-300',
  },
  unknown: { label: '?', className: 'bg-muted text-muted-foreground' },
};

const ACTIVE_KEY = 'watch-active-order';
const SORT_KEY = 'myOrders.sort';
/** Sold-out orders stay listed this long (matches the backend). */
const SOLD_OUT_KEEP_SECS = 10 * 60;

type SortKey = 'status' | 'name' | 'type' | 'price' | 'value' | 'move' | 'changed';
interface Sort {
  key: SortKey;
  desc: boolean;
}

const SORT_LABELS: Record<SortKey, string> = {
  status: 'Status (beaten first)',
  name: 'Name A–Z',
  type: 'Sell / buy',
  price: 'Price',
  value: 'Value (price × left)',
  move: 'Move gain',
  changed: 'Recently changed',
};

/** Columns where biggest-first is the natural first click. */
const NUMERIC_DESC = new Set<SortKey>(['price', 'value', 'move', 'changed']);

const STATUS_RANK: Record<Standing, number> = { qtyUndercut: 0, beaten: 1, tied: 2, top: 3, unknown: 4 };

function sortValue(w: WatchedOrder, key: SortKey): number | string {
  switch (key) {
    case 'status':
      return STATUS_RANK[w.standing];
    case 'name':
      return w.typeName.toLowerCase();
    case 'type':
      return w.isBuyOrder ? 1 : 0;
    case 'price':
      return w.price;
    case 'value':
      return w.price * w.volumeRemain;
    case 'move':
      return w.relocation?.bestMove?.gainTotal ?? -Infinity;
    case 'changed':
      return Math.max(w.statusChangedAt, w.soldOutAt);
  }
}

function sortOrders(orders: WatchedOrder[], sort: Sort): WatchedOrder[] {
  const dir = sort.desc ? -1 : 1;
  return [...orders].sort((a, b) => {
    const x = sortValue(a, sort.key);
    const y = sortValue(b, sort.key);
    const c = x < y ? -1 : x > y ? 1 : 0;
    return c * dir || a.typeName.localeCompare(b.typeName);
  });
}

function loadSort(): Sort {
  try {
    const v = JSON.parse(localStorage.getItem(SORT_KEY) ?? '');
    if (v && v.key in SORT_LABELS) return v;
  } catch {
    // fall through
  }
  return { key: 'status', desc: false };
}
const COLLAPSED_KEY = 'myOrders.collapsed';

function loadCollapsed(): Set<string> {
  try {
    return new Set(JSON.parse(localStorage.getItem(COLLAPSED_KEY) ?? '[]'));
  } catch {
    return new Set();
  }
}

interface Summary {
  sells: number;
  buys: number;
  sellValue: number;
  buyValue: number;
  beaten: number;
  moves: number;
}

function summarize(orders: WatchedOrder[]): Summary {
  const s: Summary = { sells: 0, buys: 0, sellValue: 0, buyValue: 0, beaten: 0, moves: 0 };
  for (const w of orders) {
    const value = w.price * w.volumeRemain;
    if (w.isBuyOrder) {
      s.buys++;
      s.buyValue += value;
    } else {
      s.sells++;
      s.sellValue += value;
    }
    if (w.standing === 'beaten' || w.standing === 'qtyUndercut') s.beaten++;
    if (w.relocation?.bestMove) s.moves++;
  }
  return s;
}

function SummaryText({ s }: { s: Summary }) {
  return (
    <span className="text-xs font-normal text-muted-foreground">
      {s.sells} selling ({formatISK(s.sellValue)}) · {s.buys} buying ({formatISK(s.buyValue)})
      {s.beaten > 0 && <span className="text-red-600 dark:text-red-400"> · {s.beaten} beaten</span>}
      {s.moves > 0 && (
        <span className="text-green-600 dark:text-green-400"> · {s.moves} worth moving</span>
      )}
    </span>
  );
}

export function WatchTab() {
  const [list, setList] = useState<WatchedOrder[] | null>(null);
  const [copied, setCopied] = useState<number | null>(null);
  // The order you last copied or opened stays highlighted until you pick another.
  const [active, setActive] = useState<number | null>(() => {
    const v = sessionStorage.getItem(ACTIVE_KEY);
    return v ? Number(v) : null;
  });
  const markActive = (orderId: number) => {
    setActive(orderId);
    sessionStorage.setItem(ACTIVE_KEY, String(orderId));
  };
  const [error, setError] = useState<string | null>(null);
  const [collapsed, setCollapsed] = useState<Set<string>>(loadCollapsed);
  const [slots, setSlots] = useState<OrderSlots[]>([]);
  // When the list shown is last session's (0 once a live check arrives).
  const [savedAt, setSavedAt] = useState(0);
  const [sort, setSortState] = useState<Sort>(loadSort);
  const setSort = (next: Sort) => {
    setSortState(next);
    localStorage.setItem(SORT_KEY, JSON.stringify(next));
  };
  /** Clicking a column sorts by it; clicking it again flips the direction. */
  const sortBy = (key: SortKey) =>
    setSort(sort.key === key ? { key, desc: !sort.desc } : { key, desc: NUMERIC_DESC.has(key) });
  const tracked = useTrackedItems();
  const trackedIds = new Set(tracked.items.map((i) => i.typeId));

  useEffect(() => {
    invoke<WatchedOrder[]>('get_watch_list').then(setList).catch(console.error);
    invoke<OrderSlots[]>('get_order_slots').then(setSlots).catch(console.error);
    invoke<number>('watch_list_saved_at').then(setSavedAt).catch(console.error);
    const unlisten = listen<WatchedOrder[]>('watch-list', (e) => {
      setList(e.payload);
      setSavedAt(0);
    });
    const unlistenSlots = listen<OrderSlots[]>('order-slots', (e) => setSlots(e.payload));
    return () => {
      unlisten.then((fn) => fn());
      unlistenSlots.then((fn) => fn());
    };
  }, []);

  const saveCollapsed = (next: Set<string>) => {
    setCollapsed(next);
    localStorage.setItem(COLLAPSED_KEY, JSON.stringify([...next]));
  };

  const toggle = (key: string) => {
    const next = new Set(collapsed);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    saveCollapsed(next);
  };

  const copy = async (w: WatchedOrder) => {
    markActive(w.orderId);
    await writeText(formatOrderPrice(w.suggested));
    setCopied(w.orderId);
    setTimeout(() => setCopied(null), 2000);
  };

  const openInGame = async (w: WatchedOrder) => {
    markActive(w.orderId);
    try {
      await invoke('open_market_in_game', { typeId: w.typeId, characterName: w.characterName });
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  };

  const now = Math.floor(Date.now() / 1000);
  const everything = list ?? [];
  // Open orders; sold-out ones get their own group under Favourites.
  const all = everything.filter((w) => !w.soldOutAt);
  const soldOut = everything
    .filter((w) => w.soldOutAt && now - w.soldOutAt < SOLD_OUT_KEEP_SECS)
    .sort((a, b) => b.soldOutAt - a.soldOutAt);
  const total = summarize(all);
  const changedLastHour = all.filter(
    (w) => w.statusChangedAt > 0 && now - w.statusChangedAt < 3600
  ).length;
  const characters = groupBy(all, (w) => w.characterName);
  // Tracked items again in their own group at the top, from every character.
  const favourites = all.filter((w) => trackedIds.has(w.typeId));
  const groupKeys = ['fav', 'sold', ...characters.flatMap(([c, orders]) => [
    `c:${c}`,
    ...groupBy(orders, (w) => String(w.locationId)).map(([l]) => `l:${c}:${l}`),
  ])];

  return (
    <div className="flex flex-col gap-4 p-6">
      <Card>
        <CardHeader className="flex flex-row items-center justify-between space-y-0">
          <CardTitle>
            Your Orders
            {all.length > 0 && (
              <span className="ml-2 text-sm font-normal text-muted-foreground">
                {all.length} open, {total.beaten} beaten
                {changedLastHour > 0 && `, ${changedLastHour} changed in the last hour`}
                {total.moves > 0 && `, ${total.moves} worth moving`}
              </span>
            )}
          </CardTitle>
          {all.length > 0 && (
            <div className="flex items-center gap-1">
              <Select value={sort.key} onValueChange={(v) => setSort({ key: v as SortKey, desc: sort.desc })}>
                <SelectTrigger className="h-8 w-48 text-xs">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {(Object.keys(SORT_LABELS) as SortKey[]).map((k) => (
                    <SelectItem key={k} value={k}>
                      Sort: {SORT_LABELS[k]}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => setSort({ ...sort, desc: !sort.desc })}
                title={sort.desc ? 'Descending: click for ascending' : 'Ascending: click for descending'}
              >
                {sort.desc ? <ArrowDown className="h-4 w-4" /> : <ArrowUp className="h-4 w-4" />}
              </Button>
              <Button variant="ghost" size="sm" onClick={() => saveCollapsed(new Set())}>
                Expand all
              </Button>
              <Button variant="ghost" size="sm" onClick={() => saveCollapsed(new Set(groupKeys))}>
                Collapse all
              </Button>
            </div>
          )}
        </CardHeader>
        <CardContent>
          {error && <p className="mb-2 text-sm text-red-600">{error}</p>}
          {savedAt > 0 && (list?.length ?? 0) > 0 && (
            <p className="mb-2 text-sm text-orange-600 dark:text-orange-400">
              Showing your orders from {timeAgo(now - savedAt)} (last session). Checking ESI now; this
              updates within a minute.
            </p>
          )}
          {list === null || list.length === 0 ? (
            <p className="text-sm text-muted-foreground">
              {list === null
                ? 'Loading…'
                : 'No open orders yet, or the first check has not finished. Log in in Settings → Account; this updates every minute.'}
            </p>
          ) : (
            <div className="space-y-4">
              {favourites.length > 0 && (
                <div className="rounded-md border border-yellow-400/60">
                  <GroupHeader
                    open={!collapsed.has('fav')}
                    onToggle={() => toggle('fav')}
                    title={
                      <>
                        <Star className="mr-1 h-4 w-4 fill-yellow-400 text-yellow-500" />
                        Favourites
                      </>
                    }
                    summary={summarize(favourites)}
                    className="bg-yellow-400/10 px-3 py-2 font-semibold"
                  />
                  {!collapsed.has('fav') && (
                    <div className="px-3 pb-3">
                      <OrderTable
                        orders={favourites}
                        now={now}
                        copied={copied}
                        active={active}
                        trackedIds={trackedIds}
                        onToggleTracked={tracked.toggle}
                        sort={sort}
                        onSort={sortBy}
                        onCopy={copy}
                        onOpen={openInGame}
                        showWhere
                      />
                    </div>
                  )}
                </div>
              )}
              {soldOut.length > 0 && (
                <div className="rounded-md border border-green-600/40">
                  <GroupHeader
                    open={!collapsed.has('sold')}
                    onToggle={() => toggle('sold')}
                    title={<>Recently sold out ({soldOut.length})</>}
                    summary={summarize([])}
                    hideSummary
                    className="bg-green-600/10 px-3 py-2 font-semibold"
                  />
                  {!collapsed.has('sold') && (
                    <div className="px-3 pb-3">
                      <p className="pt-2 text-xs text-muted-foreground">
                        Listed as soon as an order leaves your open orders, for 10 minutes, so you can open the market and relist. "Confirming" means ESI's order history hasn't said yet that it sold.
                      </p>
                      <OrderTable
                        orders={soldOut}
                        now={now}
                        copied={copied}
                        active={active}
                        trackedIds={trackedIds}
                        onToggleTracked={tracked.toggle}
                        onCopy={copy}
                        onOpen={openInGame}
                        showWhere
                      />
                    </div>
                  )}
                </div>
              )}
              {characters.map(([character, orders]) => {
                const cKey = `c:${character}`;
                const open = !collapsed.has(cKey);
                const s = slots.find((x) => x.characterName === character);
                return (
                  <div key={character} className="rounded-md border">
                    <GroupHeader
                      open={open}
                      onToggle={() => toggle(cKey)}
                      title={
                        <>
                          {character}
                          {s && <SlotBadge used={s.used} max={s.max} />}
                        </>
                      }
                      summary={summarize(orders)}
                      className="bg-muted/40 px-3 py-2 font-semibold"
                    />
                    {open && (
                      <div className="space-y-2 px-3 pb-3">
                        {groupBy(orders, (w) => String(w.locationId)).map(([location, here]) => {
                          const lKey = `l:${character}:${location}`;
                          const lOpen = !collapsed.has(lKey);
                          return (
                            <div key={location}>
                              <GroupHeader
                                open={lOpen}
                                onToggle={() => toggle(lKey)}
                                title={here[0].locationName}
                                summary={summarize(here)}
                                className="border-b py-1.5 text-sm font-medium"
                              />
                              <MarketNote orders={here} now={now} />
                              {lOpen && (
                                <OrderTable
                                  orders={here}
                                  now={now}
                                  copied={copied}
                                  active={active}
                                  trackedIds={trackedIds}
                                  onToggleTracked={tracked.toggle}
                                  sort={sort}
                                  onSort={sortBy}
                                  onCopy={copy}
                                  onOpen={openInGame}
                                />
                              )}
                            </div>
                          );
                        })}
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          )}
          <p className="mt-3 text-xs text-muted-foreground">
            Market books refresh about every 5 minutes. Orders on your other logged-in characters are
            not counted as competition. Rows changed in the last 15 minutes are highlighted. Advice for
            a sell order compares keeping it with taking it down and selling one tick under the best
            sell at Jita or another market you trade in, after broker fee, sales tax and shipping (the
            current order's broker fee is already paid). Hover over the advice to see every market.
            The margin that counts as worth moving is in Settings → Trade. Buy orders are compared with
            buying in Jita and shipping the items here.
          </p>
        </CardContent>
      </Card>
    </div>
  );
}

interface GroupHeaderProps {
  open: boolean;
  onToggle: () => void;
  title: React.ReactNode;
  summary: Summary;
  hideSummary?: boolean;
  className?: string;
}

function GroupHeader({ open, onToggle, title, summary, hideSummary, className }: GroupHeaderProps) {
  const Chevron = open ? ChevronDown : ChevronRight;
  return (
    <button
      className={cn('flex w-full flex-wrap items-center gap-x-3 text-left', className)}
      onClick={onToggle}
    >
      <span className="flex items-center gap-1">
        <Chevron className="h-4 w-4" />
        {title}
      </span>
      {!hideSummary && <SummaryText s={summary} />}
    </button>
  );
}

/** "12 / 77 slots", amber when 3 or fewer are free, red when full. */
function SlotBadge({ used, max }: { used: number; max: number }) {
  const free = max - used;
  return (
    <span
      className={cn(
        'ml-2 rounded border px-1.5 text-xs font-normal',
        free <= 0
          ? 'border-red-500 text-red-600 dark:text-red-400'
          : free <= 3
            ? 'border-orange-500 text-orange-600 dark:text-orange-400'
            : 'text-muted-foreground'
      )}
      title={`${free} free of ${max} order slots (from Trade, Retail, Wholesale and Tycoon)`}
    >
      {used} / {max} slots
    </span>
  );
}

/** One note per location when its prices are old or missing, instead of per row. */
function MarketNote({ orders, now }: { orders: WatchedOrder[]; now: number }) {
  const from = orders.reduce((m, w) => Math.max(m, w.pricesFrom), 0);
  const errors = [...new Set(orders.map((w) => w.error).filter((e): e is string => !!e))];
  if (from === 0 && errors.length === 0) return null;
  return (
    <div className="space-y-0.5 py-1 text-xs">
      {from > 0 && (
        <div className="text-orange-600 dark:text-orange-400">
          ESI didn't answer: showing prices from {timeAgo(now - from)}.
        </div>
      )}
      {errors.map((e) => (
        <div key={e} className="text-red-600 dark:text-red-400" title={e}>
          No market data for {orders.filter((w) => w.error === e).length} order(s): {shortError(e)}
        </div>
      ))}
    </div>
  );
}

/** "ESI 504 Gateway Timeout for /markets/...: {...}" -> "ESI 504 Gateway Timeout". */
function shortError(e: string): string {
  const m = e.match(/^ESI \d{3}[^/:]*/);
  return m ? m[0].replace(/ for$/, '').trim() : e;
}

function timeAgo(seconds: number): string {
  if (seconds < 60) return 'just now';
  if (seconds < 3600) return `${Math.floor(seconds / 60)} min ago`;
  if (seconds < 86400) return `${Math.floor(seconds / 3600)} h ago`;
  return `${Math.floor(seconds / 86400)} d ago`;
}

interface OrderTableProps {
  orders: WatchedOrder[];
  now: number;
  copied: number | null;
  /** Last copied or opened order, highlighted. */
  active: number | null;
  /** Items on the tracked list (starred). */
  trackedIds: Set<number>;
  onToggleTracked: (typeId: number, name: string) => void;
  /** Show each order's character and location (for mixed lists). */
  showWhere?: boolean;
  /** Sort order and column-click handler; without them rows keep their order. */
  sort?: Sort;
  onSort?: (key: SortKey) => void;
  onCopy: (w: WatchedOrder) => void;
  onOpen: (w: WatchedOrder) => void;
}

function OrderTable({
  orders,
  now,
  copied,
  active,
  trackedIds,
  onToggleTracked,
  showWhere,
  sort,
  onSort,
  onCopy,
  onOpen,
}: OrderTableProps) {
  const rows = sort ? sortOrders(orders, sort) : orders;
  const head = (label: string, key: SortKey, className: string) => (
    <th className={className}>
      {onSort ? (
        <button className="inline-flex items-center gap-0.5 hover:text-foreground" onClick={() => onSort(key)}>
          {label}
          {sort?.key === key &&
            (sort.desc ? <ArrowDown className="h-3 w-3" /> : <ArrowUp className="h-3 w-3" />)}
        </button>
      ) : (
        label
      )}
    </th>
  );
  return (
    <table className="w-full text-sm">
      <thead className="text-left text-xs text-muted-foreground">
        <tr>
          {head('Item', 'name', 'py-2')}
          {head('Yours', 'price', 'py-2 text-right')}
          <th className="py-2 text-right">Best other</th>
          {head('Status', 'status', 'py-2 text-center')}
          <th className="py-2 text-right">Retake at</th>
          {head('Advice', 'move', 'py-2 pl-3')}
          <th />
        </tr>
      </thead>
      <tbody className="divide-y">
        {rows.map((w) => {
          const style = STANDING_STYLE[w.standing];
          const soldAgo = w.soldOutAt ? now - w.soldOutAt : -1;
          const sinceChange = w.statusChangedAt > 0 ? now - w.statusChangedAt : -1;
          const fresh = sinceChange >= 0 && sinceChange < 15 * 60;
          return (
            <tr
              key={w.orderId}
              className={cn(
                'align-top',
                fresh && soldAgo < 0 && 'bg-yellow-500/10',
                soldAgo >= 0 && 'opacity-75',
                trackedIds.has(w.typeId) && 'border-l-4 border-l-yellow-400',
                w.orderId === active && 'bg-sky-500/15 outline outline-2 -outline-offset-2 outline-sky-500'
              )}
            >
              <td className="py-2 pl-1">
                <div className="font-medium">
                  <button
                    onClick={() => onToggleTracked(w.typeId, w.typeName)}
                    className="mr-1 align-[-2px]"
                    title={trackedIds.has(w.typeId) ? 'Tracked: click to stop' : 'Track this item (always alert)'}
                  >
                    <Star
                      className={cn(
                        'h-3.5 w-3.5',
                        trackedIds.has(w.typeId)
                          ? 'fill-yellow-400 text-yellow-500'
                          : 'text-muted-foreground/50 hover:text-yellow-500'
                      )}
                    />
                  </button>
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
                  {w.volumeRemain}/{w.volumeTotal}
                  {showWhere && ` · ${w.characterName} · ${w.locationName}`}
                </div>
              </td>
              <td className="py-2 text-right">
                {formatISK(w.price)}
                {w.volumeRemain > 1 && (
                  <div className="text-xs text-muted-foreground" title="Price × amount left">
                    {formatISK(w.price * w.volumeRemain)}
                  </div>
                )}
              </td>
              <td className="py-2 text-right">
                {w.bestCompetitor >= 0 ? formatISK(w.bestCompetitor) : '—'}
                {w.unitsAhead > 0 && (
                  <div
                    className={cn(
                      'text-xs',
                      w.unitsAhead > w.volumeRemain ? 'font-medium text-red-600 dark:text-red-400' : 'text-muted-foreground'
                    )}
                    title="Units listed at a better price than yours, against what you have left"
                  >
                    {w.unitsAhead.toLocaleString('en-US')} ahead · you {w.volumeRemain.toLocaleString('en-US')}
                  </div>
                )}
              </td>
              <td className="py-2 text-center">
                {soldAgo >= 0 ? (
                  <>
                    {w.closing ? (
                      <span
                        className="rounded bg-muted px-2 py-0.5 text-xs font-semibold text-muted-foreground"
                        title="Gone from your open orders. ESI's order history (updates about hourly) will confirm it sold; it is removed if it was cancelled or expired."
                      >
                        Closed · confirming
                      </span>
                    ) : (
                      <span className="rounded bg-green-600/15 px-2 py-0.5 text-xs font-semibold text-green-600 dark:text-green-400">
                        {w.isBuyOrder ? 'Filled' : 'Sold out'}
                      </span>
                    )}
                    <div className="mt-1 text-xs text-muted-foreground">
                      {timeAgo(soldAgo)} · {Math.max(1, Math.ceil((SOLD_OUT_KEEP_SECS - soldAgo) / 60))} min left
                    </div>
                  </>
                ) : (
                  <span className={cn('rounded px-2 py-0.5 text-xs font-semibold', style.className)}>
                    {style.label}
                  </span>
                )}
                {soldAgo < 0 && sinceChange >= 0 && sinceChange < 86400 && (
                  <div
                    className={cn('mt-1 text-xs', fresh ? 'font-medium' : 'text-muted-foreground')}
                    title={new Date(w.statusChangedAt * 1000).toLocaleString()}
                  >
                    {w.previousStanding ? `was ${STANDING_STYLE[w.previousStanding].label}` : 'new'} ·{' '}
                    {timeAgo(sinceChange)}
                  </div>
                )}
              </td>
              <td className="py-2 text-right">
                {w.suggested > 0 && (
                  <button
                    className="inline-flex items-center gap-1 font-mono hover:opacity-80"
                    onClick={() => onCopy(w)}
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
              <td className="py-2 pl-3">
                {w.isBuyOrder ? (
                  <BuyAdvice compare={w.vsJita} />
                ) : (
                  <SellAdvice relocation={w.relocation} />
                )}
              </td>
              <td className="py-2 pl-2 text-right">
                <Button
                  variant="ghost"
                  size="sm"
                  className="h-7 w-7 p-0"
                  title="Open market in game"
                  onClick={() => onOpen(w)}
                >
                  <ExternalLink className="h-4 w-4" />
                </Button>
              </td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}

/** "Move to X" when another market beats keeping the order by your margin, else "Keep here". */
function SellAdvice({ relocation }: { relocation: Relocation | null }) {
  if (!relocation) {
    return <span className="text-xs text-muted-foreground">—</span>;
  }
  const details = [
    `Keep: nets ${formatISK(relocation.keepNet)} per unit after sales tax`,
    ...relocation.options.map(
      (o) =>
        `${o.locationName}: list at ${formatISK(o.listPrice)}, ship ${formatISK(o.shipPerUnit)}, nets ${formatISK(o.netPerUnit)} (${signedPct(o.gainPct)})`
    ),
  ].join('\n');

  const move = relocation.bestMove;
  if (move) {
    return (
      <div className="text-xs" title={details}>
        <div className="font-semibold text-green-600 dark:text-green-400">
          Move to {move.locationName}
        </div>
        <div className="text-muted-foreground">
          {signedPct(move.gainPct)} · {formatISK(move.gainTotal)} more
        </div>
      </div>
    );
  }
  const best = relocation.options[0];
  return (
    <div className="text-xs" title={details}>
      <div className="font-medium">Keep here</div>
      {best && (
        <div className="text-muted-foreground">
          {best.locationName} {signedPct(best.gainPct)}
        </div>
      )}
    </div>
  );
}

/** Green when the buy order beats buying in Jita and shipping it here. */
function BuyAdvice({ compare }: { compare: JitaCompare | null }) {
  if (!compare?.valid) {
    return <span className="text-xs text-muted-foreground">—</span>;
  }
  const better = compare.pct >= 0;
  return (
    <div
      className={cn(
        'text-xs font-medium',
        better ? 'text-green-600 dark:text-green-400' : 'text-red-600 dark:text-red-400'
      )}
      title={`${better ? 'Cheaper' : 'Dearer'} than buying in Jita and shipping it here${compare.shipped ? '' : ' (no shipping route for this station, so shipping is not counted)'}`}
    >
      {signedPct(compare.pct)} vs Jita import
      {!compare.shipped && '*'}
    </div>
  );
}
