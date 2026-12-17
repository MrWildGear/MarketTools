import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { Alert } from './types';

/** A short two-note chime, generated so no sound file is needed. */
export function playChime() {
  const ctx = new AudioContext();
  [880, 1320].forEach((freq, i) => {
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.frequency.value = freq;
    osc.type = 'sine';
    const start = ctx.currentTime + i * 0.15;
    gain.gain.setValueAtTime(0.0001, start);
    gain.gain.exponentialRampToValueAtTime(0.25, start + 0.02);
    gain.gain.exponentialRampToValueAtTime(0.0001, start + 0.4);
    osc.connect(gain).connect(ctx.destination);
    osc.start(start);
    osc.stop(start + 0.45);
  });
  setTimeout(() => ctx.close(), 1000);
}

/** Alert log (newest first), kept up to date from backend `alert` events. */
export function useAlerts() {
  const [alerts, setAlerts] = useState<Alert[]>([]);

  useEffect(() => {
    invoke<Alert[]>('load_alert_log').then(setAlerts).catch(console.error);
    const unlisten = listen<[Alert, boolean]>('alert', (event) => {
      const [alert, sound] = event.payload;
      setAlerts((prev) => [alert, ...prev].slice(0, 500));
      if (sound) playChime();
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  return alerts;
}
