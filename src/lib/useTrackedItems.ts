import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { TrackedItem } from './types';

const newItem = (typeId: number, name: string): TrackedItem => ({
  typeId,
  name,
  sales: true,
  undercuts: true,
  discordPing: false,
  note: '',
});

/** The tracked-items list, kept in step across tabs. */
export function useTrackedItems() {
  const [items, setItems] = useState<TrackedItem[]>([]);

  useEffect(() => {
    invoke<TrackedItem[]>('load_tracked_items').then(setItems).catch(console.error);
    const unlisten = listen<TrackedItem[]>('tracked-items', (e) => setItems(e.payload));
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  const save = useCallback((next: TrackedItem[]) => {
    setItems(next);
    invoke('save_tracked_items', { items: next }).catch(console.error);
  }, []);

  /** Star or unstar an item. */
  const toggle = useCallback(
    (typeId: number, name: string) => {
      save(
        items.some((i) => i.typeId === typeId)
          ? items.filter((i) => i.typeId !== typeId)
          : [...items, newItem(typeId, name)]
      );
    },
    [items, save]
  );

  return { items, save, toggle };
}
