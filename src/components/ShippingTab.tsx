import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Card, CardContent, CardHeader, CardTitle } from './ui/card';
import { Label } from './ui/label';
import { Input } from './ui/input';
import { Button } from './ui/button';
import { Switch } from './ui/switch';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from './ui/select';
import { RouteEnd, ShippingRoute } from '@/lib/types';
import { ArrowLeftRight, MapPin, Plus, Trash2, X } from 'lucide-react';

interface ShippingTabProps {
  routes: ShippingRoute[];
  onRoutesChange: (routes: ShippingRoute[]) => void;
  /** Station of the last export's best sell, -1 if none. */
  currentLocationId: number;
}

const JITA_END: RouteEnd = {
  locationId: 60003760,
  name: 'Jita IV - Moon 4 - Caldari Navy Assembly Plant',
  systemId: 30000142,
};

const newRoute = (): ShippingRoute => ({
  name: 'New route',
  from: [JITA_END],
  to: [],
  iskPerM3: 1000,
  collateralPct: 0.01,
  minFee: 0,
  isDefault: false,
});

export function ShippingTab({ routes, onRoutesChange, currentLocationId }: ShippingTabProps) {
  const [error, setError] = useState<string | null>(null);
  const [known, setKnown] = useState<RouteEnd[]>([]);

  useEffect(() => {
    invoke<RouteEnd[]>('known_locations').then(setKnown).catch(console.error);
  }, []);

  const update = (index: number, patch: Partial<ShippingRoute>) => {
    onRoutesChange(routes.map((r, i) => (i === index ? { ...r, ...patch } : r)));
  };

  // Only one route can be the default.
  const setDefault = (index: number, on: boolean) => {
    onRoutesChange(routes.map((r, i) => ({ ...r, isDefault: i === index ? on : false })));
  };

  const currentExportEnd = async (): Promise<RouteEnd | null> => {
    if (currentLocationId < 0) return null;
    try {
      const end = await invoke<RouteEnd>('location_info', { locationId: currentLocationId });
      setError(null);
      return end;
    } catch (e) {
      setError(String(e));
      return null;
    }
  };

  return (
    <div className="flex flex-col gap-4 p-6">
      <p className="text-sm text-muted-foreground">
        A route runs between its two ends, both ways, and each end also covers every station in its
        system. The Ship List and My Orders advice only move stock along these routes (or inside one
        system, for free). Shipping cost per unit = volume × ISK/m³ + Jita value × collateral %; the
        minimum fee applies per contract.
      </p>
      {error && <p className="text-sm text-red-600">{error}</p>}

      {routes.map((route, index) => (
        <Card key={index}>
          <CardHeader className="flex flex-row items-center justify-between space-y-0">
            <CardTitle>
              <Input
                value={route.name}
                onChange={(e) => update(index, { name: e.target.value })}
                className="h-8 font-semibold"
              />
            </CardTitle>
            <div className="flex items-center gap-3">
              <div className="flex items-center gap-2">
                <Switch
                  id={`default-route-${index}`}
                  checked={!!route.isDefault}
                  onCheckedChange={(on) => setDefault(index, on)}
                />
                <Label
                  htmlFor={`default-route-${index}`}
                  className="text-sm"
                  title="Used only for the Overview's import estimate at stations no route reaches"
                >
                  Default for Overview
                </Label>
              </div>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => onRoutesChange(routes.filter((_, i) => i !== index))}
              >
                <Trash2 className="h-4 w-4" />
              </Button>
            </div>
          </CardHeader>
          <CardContent className="space-y-4">
            <div className="grid grid-cols-[1fr_auto_1fr] items-start gap-4">
              <EndsEditor
                label="One end"
                ends={route.from}
                known={known}
                onChange={(from) => update(index, { from })}
                currentExportEnd={currentLocationId >= 0 ? currentExportEnd : null}
              />
              <ArrowLeftRight className="mt-8 h-4 w-4 text-muted-foreground" />
              <EndsEditor
                label="Other end"
                ends={route.to}
                known={known}
                onChange={(to) => update(index, { to })}
                currentExportEnd={currentLocationId >= 0 ? currentExportEnd : null}
              />
            </div>

            <div className="grid grid-cols-3 gap-4">
              <div className="space-y-2">
                <Label>ISK per m³</Label>
                <Input
                  type="number"
                  min="0"
                  value={route.iskPerM3}
                  onChange={(e) => update(index, { iskPerM3: parseFloat(e.target.value) || 0 })}
                />
              </div>
              <div className="space-y-2">
                <Label>Collateral (%)</Label>
                <Input
                  type="number"
                  min="0"
                  step="0.1"
                  value={+(route.collateralPct * 100).toFixed(4)}
                  onChange={(e) =>
                    update(index, { collateralPct: (parseFloat(e.target.value) || 0) / 100 })
                  }
                />
              </div>
              <div className="space-y-2">
                <Label>Minimum fee (ISK)</Label>
                <Input
                  type="number"
                  min="0"
                  value={route.minFee}
                  onChange={(e) => update(index, { minFee: parseFloat(e.target.value) || 0 })}
                />
              </div>
            </div>
          </CardContent>
        </Card>
      ))}

      <Button variant="outline" onClick={() => onRoutesChange([...routes, newRoute()])}>
        <Plus className="mr-2 h-4 w-4" />
        Add route
      </Button>
    </div>
  );
}

interface EndsEditorProps {
  label: string;
  ends: RouteEnd[];
  known: RouteEnd[];
  onChange: (ends: RouteEnd[]) => void;
  /** Looks up the current export's station; null when there is no export. */
  currentExportEnd: (() => Promise<RouteEnd | null>) | null;
}

function EndsEditor({ label, ends, known, onChange, currentExportEnd }: EndsEditorProps) {
  const add = (end: RouteEnd | null | undefined) => {
    if (end && !ends.some((e) => e.locationId === end.locationId)) onChange([...ends, end]);
  };
  const choices = known.filter((k) => !ends.some((e) => e.locationId === k.locationId));

  return (
    <div className="space-y-2">
      <Label>{label}</Label>
      <div className="flex flex-wrap gap-2">
        {ends.map((e) => (
          <span key={e.locationId} className="flex items-center gap-1 rounded border px-2 py-1 text-xs">
            {e.name}
            <button
              onClick={() => onChange(ends.filter((x) => x.locationId !== e.locationId))}
              aria-label={`Remove ${e.name}`}
            >
              <X className="h-3 w-3" />
            </button>
          </span>
        ))}
        {ends.length === 0 && <span className="text-xs text-muted-foreground">None yet</span>}
      </div>
      <div className="flex flex-wrap gap-2">
        <Select value="" onValueChange={(v) => add(known.find((k) => String(k.locationId) === v))}>
          <SelectTrigger className="h-8 w-56 text-xs">
            <SelectValue placeholder="Add a place you trade…" />
          </SelectTrigger>
          <SelectContent>
            {choices.map((k) => (
              <SelectItem key={k.locationId} value={String(k.locationId)}>
                {k.name}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        {currentExportEnd && (
          <Button variant="outline" size="sm" onClick={async () => add(await currentExportEnd())}>
            <MapPin className="mr-2 h-4 w-4" />
            Current export
          </Button>
        )}
      </div>
    </div>
  );
}
