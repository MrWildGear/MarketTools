import { useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { emit, listen } from '@tauri-apps/api/event';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import type { AutoCopyMode, ExportAnalysis, PipData, Profile, ShippingRoute } from './types';
import { formatOrderPrice } from './calculations';

interface Options {
  profile: Profile;
  /** Only used to re-run the analysis when routes are edited. */
  routes: ShippingRoute[];
  autoCopyEnabled: boolean;
  autoCopyMode: AutoCopyMode;
}

/**
 * The analysis of the last market export (from the backend's analyze_export),
 * plus the things that hang off it whatever tab is open: auto-copy and the
 * price popup feed. Use once, in an always-mounted component.
 */
export function useExportAnalysis({ profile, routes, autoCopyEnabled, autoCopyMode }: Options) {
  const [result, setResult] = useState<{ analysis: ExportAnalysis; version: number } | null>(null);
  const [routeOverride, setRouteOverride] = useState<string | null>(null);
  const [quantity, setQuantity] = useState(1);
  const [version, setVersion] = useState(0);
  const [copiedTag, setCopiedTag] = useState<string | null>(null);
  const request = useRef(0);

  // A new export, or its Jita prices arriving.
  useEffect(() => {
    const unlisten = listen('export-updated', () => setVersion((v) => v + 1));
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  useEffect(() => {
    if (version === 0) return;
    const id = ++request.current;
    invoke<ExportAnalysis | null>('analyze_export', {
      profile,
      routeOverride,
      quantity: Math.max(1, quantity),
    })
      .then((analysis) => {
        // Drop answers that a newer request has overtaken.
        if (id === request.current && analysis) setResult({ analysis, version });
      })
      .catch(console.error);
  }, [version, profile, routes, routeOverride, quantity]);

  const analysis = result?.analysis ?? null;

  const copy = useCallback(async (text: string, tag = 'any') => {
    await writeText(text);
    setCopiedTag(tag);
    setTimeout(() => setCopiedTag((t) => (t === tag ? null : t)), 2000);
  }, []);

  const priceFor = (mode: AutoCopyMode) =>
    analysis ? (mode === 'sell' ? analysis.suggestedSell : analysis.suggestedBuy) : -1;

  // Auto-copy once per export (and again if the price or mode changes).
  const copyPrice = priceFor(autoCopyMode);
  const lastCopied = useRef<string | null>(null);
  useEffect(() => {
    if (!autoCopyEnabled || !result || copyPrice < 0) {
      if (!autoCopyEnabled) lastCopied.current = null;
      return;
    }
    const key = `${result.version}:${autoCopyMode}:${copyPrice}`;
    if (key === lastCopied.current) return;
    lastCopied.current = key;
    copy(formatOrderPrice(copyPrice), autoCopyMode).catch(console.error);
  }, [autoCopyEnabled, autoCopyMode, copyPrice, result, copy]);

  // Feed the price popup window; it asks with `pip-ready` when it opens.
  const pipData: PipData | null = analysis
    ? {
        itemName: analysis.market.itemName,
        typeId: analysis.market.typeId,
        mode: autoCopyMode,
        price: copyPrice,
        jitaSell: analysis.reference?.jita?.bestSell ?? -1,
        jitaBuy: analysis.reference?.jita?.bestBuy ?? -1,
      }
    : null;
  const pipKey = JSON.stringify(pipData);
  const pipRef = useRef(pipData);
  pipRef.current = pipData;
  useEffect(() => {
    emit('pip-data', pipRef.current).catch(console.error);
  }, [pipKey]);
  useEffect(() => {
    const unlisten = listen('pip-ready', () => {
      emit('pip-data', pipRef.current).catch(console.error);
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  return {
    analysis,
    routeOverride,
    setRouteOverride,
    quantity,
    setQuantity,
    copy,
    /** Tag of what was just copied ('sell', 'buy' or 'any'), for 2 seconds. */
    copiedTag,
  };
}

export type ExportAnalysisState = ReturnType<typeof useExportAnalysis>;
