import { useEffect, useState } from 'react';
import { emit, listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import { Check, Copy, X } from 'lucide-react';
import { PipData } from '@/lib/types';
import { formatISK, formatOrderPrice, displayOrderPrice } from '@/lib/calculations';

/** Content of the small always-on-top popup window (window label "pip"). */
export function PricePopup() {
  const [data, setData] = useState<PipData | null>(null);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    const unlisten = listen<PipData | null>('pip-data', (e) => setData(e.payload));
    // Ask the main window for what it is showing now.
    unlisten.then(() => emit('pip-ready'));
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  const copy = async () => {
    if (!data || data.price < 0) return;
    await writeText(formatOrderPrice(data.price));
    setCopied(true);
    setTimeout(() => setCopied(false), 1500);
  };

  const isSell = data?.mode !== 'buy';

  return (
    <div
      data-tauri-drag-region
      className="flex h-screen select-none flex-col gap-1 overflow-hidden rounded-md border bg-background px-3 py-2 text-foreground"
    >
      <div data-tauri-drag-region className="flex items-center gap-2">
        <span
          data-tauri-drag-region
          className={
            'rounded px-1 text-[10px] font-semibold ' +
            (isSell ? 'bg-muted text-muted-foreground' : 'bg-blue-600/15 text-blue-500')
          }
        >
          {isSell ? 'SELL' : 'BUY'}
        </span>
        <span data-tauri-drag-region className="flex-1 truncate text-sm font-medium">
          {data?.itemName ?? 'Waiting for an export…'}
        </span>
        <button
          className="text-muted-foreground hover:text-foreground"
          title="Close"
          onClick={() => getCurrentWindow().close()}
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      {data && (
        <>
          <button
            className="flex items-center gap-2 text-left font-mono text-2xl font-bold hover:opacity-80"
            title="Copy price"
            onClick={copy}
            disabled={data.price < 0}
          >
            {data.price >= 0 ? displayOrderPrice(data.price) : 'No orders in range'}
            {data.price >= 0 &&
              (copied ? (
                <Check className="h-4 w-4 text-green-500" />
              ) : (
                <Copy className="h-4 w-4 text-muted-foreground" />
              ))}
          </button>
          <div data-tauri-drag-region className="grid grid-cols-2 text-xs text-muted-foreground">
            <span data-tauri-drag-region>
              Jita sell {data.jitaSell >= 0 ? formatISK(data.jitaSell) : '—'}
            </span>
            <span data-tauri-drag-region className="text-right">
              Jita buy {data.jitaBuy >= 0 ? formatISK(data.jitaBuy) : '—'}
            </span>
          </div>
        </>
      )}
    </div>
  );
}
