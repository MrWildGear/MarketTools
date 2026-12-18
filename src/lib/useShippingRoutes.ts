import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { ShippingRoute } from './types';

/** Shipping routes, loaded from and saved to the backend. */
export function useShippingRoutes() {
  const [routes, setRoutes] = useState<ShippingRoute[]>([]);

  useEffect(() => {
    invoke<ShippingRoute[]>('load_shipping_routes').then(setRoutes).catch(console.error);
  }, []);

  const saveRoutes = useCallback((next: ShippingRoute[]) => {
    setRoutes(next);
    invoke('save_shipping_routes', { routes: next }).catch(console.error);
  }, []);

  return { routes, saveRoutes };
}

/** The route that delivers to `locationId`, else the default route, if any. */
export function routeForLocation(routes: ShippingRoute[], locationId: number) {
  return (
    routes.find((r) => r.destinationIds.includes(locationId)) ?? routes.find((r) => r.isDefault)
  );
}
