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
