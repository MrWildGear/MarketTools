import { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Card, CardContent, CardHeader, CardTitle } from './ui/card';
import { Input } from './ui/input';
import { Button } from './ui/button';
import { Switch } from './ui/switch';
import { Label } from './ui/label';
import { TrackedItem } from '@/lib/types';
import { useTrackedItems } from '@/lib/useTrackedItems';
import { Plus, Star, Trash2 } from 'lucide-react';

/** Settings → Tracked: items whose sales and undercuts always alert. */
export function TrackedItemsTab() {
  const { items, save } = useTrackedItems();
  const [name, setName] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const update = (typeId: number, patch: Partial<TrackedItem>) =>
    save(items.map((i) => (i.typeId === typeId ? { ...i, ...patch } : i)));

  const add = async () => {
    if (!name.trim() || busy) return;
    setBusy(true);
    try {
      const found = await invoke<TrackedItem>('find_type_by_name', { name });
      if (items.some((i) => i.typeId === found.typeId)) {
        setError(`${found.name} is already tracked`);
      } else {
        save([...items, found]);
        setName('');
        setError(null);
      }
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex flex-col gap-4 p-6">
      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-2">
            <Star className="h-4 w-4 fill-yellow-400 text-yellow-500" />
            Tracked items
          </CardTitle>
        </CardHeader>
        <CardContent className="space-y-4">
          <p className="text-sm text-muted-foreground">
            Sales and undercuts on these items always alert, even when those alerts are switched off,
            with a ★ in front. They are starred on My Orders, where the ☆ on any order adds or removes
            it here too. A note is added to each alert.
          </p>

          <form
            className="flex gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              add();
            }}
          >
            <Input
              placeholder="Exact item or ship name, e.g. Hulk"
              value={name}
              onChange={(e) => setName(e.target.value)}
              className="max-w-sm"
            />
            <Button type="submit" variant="outline" disabled={busy || !name.trim()}>
              <Plus className="mr-2 h-4 w-4" />
              {busy ? 'Looking up…' : 'Add'}
            </Button>
          </form>
          {error && <p className="text-sm text-red-600">{error}</p>}

          {items.length === 0 ? (
            <p className="text-sm text-muted-foreground">Nothing tracked yet.</p>
          ) : (
            <div className="divide-y rounded-md border">
              {items.map((i) => (
                <div key={i.typeId} className="flex flex-wrap items-center gap-x-6 gap-y-2 px-3 py-2">
                  <span className="w-56 font-medium">★ {i.name}</span>
                  <Toggle id={`ts-${i.typeId}`} label="Sales" checked={i.sales} onChange={(v) => update(i.typeId, { sales: v })} />
                  <Toggle
                    id={`tu-${i.typeId}`}
                    label="Undercuts"
                    checked={i.undercuts}
                    onChange={(v) => update(i.typeId, { undercuts: v })}
                  />
                  <Toggle
                    id={`tp-${i.typeId}`}
                    label="@here on Discord"
                    checked={i.discordPing}
                    onChange={(v) => update(i.typeId, { discordPing: v })}
                  />
                  <Input
                    placeholder="Note (e.g. don't sell under 200M)"
                    defaultValue={i.note}
                    onBlur={(e) => e.target.value !== i.note && update(i.typeId, { note: e.target.value })}
                    className="h-8 min-w-48 flex-1"
                  />
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => save(items.filter((x) => x.typeId !== i.typeId))}
                    aria-label={`Stop tracking ${i.name}`}
                  >
                    <Trash2 className="h-4 w-4" />
                  </Button>
                </div>
              ))}
            </div>
          )}
        </CardContent>
      </Card>
    </div>
  );
}

function Toggle(props: { id: string; label: string; checked: boolean; onChange: (v: boolean) => void }) {
  return (
    <div className="flex items-center gap-2">
      <Switch id={props.id} checked={props.checked} onCheckedChange={props.onChange} />
      <Label htmlFor={props.id} className="text-sm font-normal">
        {props.label}
      </Label>
    </div>
  );
}
