import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Card, CardContent, CardHeader, CardTitle } from './ui/card';
import { Label } from './ui/label';
import { Input } from './ui/input';
import { Switch } from './ui/switch';
import { Button } from './ui/button';
import { Alert, AlertKind, AlertSettings } from '@/lib/types';
import {
  Bell,
  CheckCircle2,
  FileText,
  Package,
  ShoppingCart,
  SquarePlus,
  TrendingDown,
  Truck,
  XCircle,
} from 'lucide-react';
import { cn } from '@/lib/utils';

interface AlertsTabProps {
  alerts: Alert[];
}

const ICONS: Record<AlertKind, typeof Bell> = {
  orderTraded: ShoppingCart,
  orderFilled: CheckCircle2,
  orderExpired: Package,
  undercut: TrendingDown,
  orderSlotOpen: SquarePlus,
  contractNew: FileText,
  contractAccepted: FileText,
  contractFinished: Truck,
  contractFailed: XCircle,
  test: Bell,
};

function timeAgo(unix: number): string {
  const s = Math.floor(Date.now() / 1000) - unix;
  if (s < 60) return 'just now';
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  return new Date(unix * 1000).toLocaleDateString();
}

export function AlertsTab({ alerts }: AlertsTabProps) {
  const [settings, setSettings] = useState<AlertSettings | null>(null);
  const [testing, setTesting] = useState(false);

  useEffect(() => {
    invoke<AlertSettings>('load_alert_settings').then(setSettings).catch(console.error);
  }, []);

  const update = (patch: Partial<AlertSettings>) => {
    if (!settings) return;
    const next = { ...settings, ...patch };
    setSettings(next);
    invoke('save_alert_settings', { settings: next }).catch(console.error);
  };

  const sendTest = async () => {
    setTesting(true);
    try {
      await invoke('test_alert');
    } finally {
      setTesting(false);
    }
  };

  const toggle = (id: string, label: string, key: keyof AlertSettings) => (
    <div className="flex items-center justify-between">
      <Label htmlFor={id}>{label}</Label>
      <Switch
        id={id}
        checked={Boolean(settings?.[key])}
        onCheckedChange={(checked) => update({ [key]: checked })}
      />
    </div>
  );

  return (
    <div className="flex flex-col gap-4 p-6">
      {settings && (
        <Card>
          <CardHeader>
            <CardTitle>Alert Settings</CardTitle>
          </CardHeader>
          <CardContent className="space-y-4">
            <div className="grid grid-cols-2 gap-x-8 gap-y-3">
              {toggle('alert-sales', 'Order sales', 'sales')}
              {toggle('alert-toast', 'Windows notification', 'toast')}
              {toggle('alert-contracts', 'Contracts', 'contracts')}
              {toggle('alert-sound', 'Sound', 'sound')}
              {toggle('alert-undercuts', 'Undercut / outbid', 'undercuts')}
              {toggle('alert-discord', 'Discord', 'discord')}
              {toggle('alert-slots', 'Order slot opens', 'slots')}
            </div>
            {settings.discord && (
              <div className="space-y-2">
                <Label htmlFor="discord-webhook">Discord webhook URL</Label>
                <Input
                  id="discord-webhook"
                  type="password"
                  placeholder="https://discord.com/api/webhooks/…"
                  value={settings.discordWebhook}
                  onChange={(e) => update({ discordWebhook: e.target.value })}
                />
                <p className="text-xs text-muted-foreground">
                  In Discord: channel settings → Integrations → Webhooks → New Webhook → Copy URL.
                </p>
              </div>
            )}
            <p className="text-xs text-muted-foreground">
              EVE updates your orders about every 20 minutes and contracts about every 5, so alerts
              can lag by that much. The app has to be running to send alerts.
            </p>
            <Button variant="outline" size="sm" onClick={sendTest} disabled={testing}>
              <Bell className="mr-2 h-4 w-4" />
              Send test alert
            </Button>
          </CardContent>
        </Card>
      )}

      <Card>
        <CardHeader>
          <CardTitle>Alert Log</CardTitle>
        </CardHeader>
        <CardContent>
          {alerts.length === 0 ? (
            <p className="text-sm text-muted-foreground">
              No alerts yet. The first check after login only records your current orders and
              contracts; changes after that raise alerts.
            </p>
          ) : (
            <ul className="divide-y">
              {alerts.map((a, i) => {
                const Icon = ICONS[a.kind] ?? Bell;
                return (
                  <li key={`${a.time}-${i}`} className="flex gap-3 py-2 text-sm">
                    <Icon
                      className={cn(
                        'mt-0.5 h-4 w-4 shrink-0',
                        a.kind === 'contractFailed' ? 'text-red-600' : 'text-muted-foreground'
                      )}
                    />
                    <div className="flex-1">
                      <div className="flex justify-between gap-2">
                        <span className="font-semibold">{a.title}</span>
                        <span className="shrink-0 text-xs text-muted-foreground">
                          {timeAgo(a.time)}
                        </span>
                      </div>
                      <div className="whitespace-pre-line text-muted-foreground">{a.body}</div>
                      <div className="text-xs text-muted-foreground">{a.characterName}</div>
                    </div>
                  </li>
                );
              })}
            </ul>
          )}
        </CardContent>
      </Card>
    </div>
  );
}
