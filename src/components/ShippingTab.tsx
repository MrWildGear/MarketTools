import { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Card, CardContent, CardHeader, CardTitle } from './ui/card';
import { Label } from './ui/label';
import { Input } from './ui/input';
import { Button } from './ui/button';
import { Switch } from './ui/switch';
import { ShippingRoute } from '@/lib/types';
import { Plus, Trash2, MapPin, X } from 'lucide-react';

interface ShippingTabProps {
  routes: ShippingRoute[];
  onRoutesChange: (routes: ShippingRoute[]) => void;
  /** Station of the last export's best sell, -1 if none. */
  currentLocationId: number;
}

const newRoute = (): ShippingRoute => ({
  name: 'New route',
  destinationIds: [],
  destinationNames: [],
  iskPerM3: 1000,
  collateralPct: 0.01,
  minFee: 0,
  isDefault: false,
});

export function ShippingTab({ routes, onRoutesChange, currentLocationId }: ShippingTabProps) {
  const [error, setError] = useState<string | null>(null);

  const update = (index: number, patch: Partial<ShippingRoute>) => {
    onRoutesChange(routes.map((r, i) => (i === index ? { ...r, ...patch } : r)));
  };

  // Only one route can be the default.
  const setDefault = (index: number, on: boolean) => {
    onRoutesChange(routes.map((r, i) => ({ ...r, isDefault: i === index ? on : false })));
  };

  const addCurrentLocation = async (index: number) => {
    const locationId = currentLocationId;
    if (locationId < 0) return;
    const route = routes[index];
    if (route.destinationIds.includes(locationId)) return;
    let name = `Location ${locationId}`;
    try {
      name = await invoke<string>('location_name', { locationId });
      setError(null);
    } catch (e) {
      setError(String(e));
    }
    update(index, {
      destinationIds: [...route.destinationIds, locationId],
      destinationNames: [...route.destinationNames, name],
    });
  };

  const removeDestination = (index: number, d: number) => {
    const route = routes[index];
    update(index, {
      destinationIds: route.destinationIds.filter((_, i) => i !== d),
      destinationNames: route.destinationNames.filter((_, i) => i !== d),
    });
  };

  return (
    <div className="flex flex-col gap-4 p-6">
      <p className="text-sm text-muted-foreground">
        Shipping cost per unit = volume × ISK/m³ + Jita value × collateral %. The minimum fee applies
        per contract. A route is used automatically when an export's best sell order is at one of
        its destinations; stations no route lists use the default route.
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
                <Label htmlFor={`default-route-${index}`} className="text-sm">
                  Default route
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

            <div className="space-y-2">
              <Label>Destinations</Label>
              <div className="flex flex-wrap gap-2">
                {route.destinationIds.map((id, d) => (
                  <span
                    key={id}
                    className="flex items-center gap-1 rounded border px-2 py-1 text-xs"
                  >
                    {route.destinationNames[d] ?? id}
                    <button onClick={() => removeDestination(index, d)} aria-label="Remove">
                      <X className="h-3 w-3" />
                    </button>
                  </span>
                ))}
                {route.destinationIds.length === 0 && (
                  <span className="text-xs text-muted-foreground">None yet</span>
                )}
              </div>
              <Button
                variant="outline"
                size="sm"
                disabled={currentLocationId < 0}
                onClick={() => addCurrentLocation(index)}
              >
                <MapPin className="mr-2 h-4 w-4" />
                Add location of current export
              </Button>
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
