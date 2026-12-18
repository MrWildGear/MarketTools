import { Card, CardContent, CardHeader, CardTitle } from './ui/card';
import { Label } from './ui/label';
import { Input } from './ui/input';
import { Switch } from './ui/switch';
import { Button } from './ui/button';
import { Profile } from '@/lib/types';

interface TradeSettingsTabProps {
  profile: Profile;
  onProfileUpdate: (profile: Profile) => void;
}

export function TradeSettingsTab({
  profile,
  onProfileUpdate,
}: TradeSettingsTabProps) {
  const updateField = <K extends keyof Profile>(key: K, value: Profile[K]) => {
    onProfileUpdate({ ...profile, [key]: value });
  };

  const resetToDefaults = () => {
    onProfileUpdate({
      ...profile,
      marginThreshold: 0.1,
      minimumThreshold: 0.02,
      useBuyCustomBroker: false,
      buyCustomBroker: 0.01,
      useSellCustomBroker: false,
      sellCustomBroker: 0.01,
      firesaleGap: 0.2,
      moveMinGain: 5,
      importTargetProfit: 20,
    });
  };

  return (
    <div className="flex flex-col gap-4 p-6">
      <Card>
        <CardHeader>
          <CardTitle>Firesale Detection</CardTitle>
        </CardHeader>
        <CardContent className="space-y-2">
          <Label htmlFor="firesale-gap">Flag lowest sell when it is this far under the next order</Label>
          <div className="flex items-center gap-2">
            <Input
              id="firesale-gap"
              type="number"
              min="0"
              max="100"
              step="1"
              value={+(profile.firesaleGap * 100).toFixed(2)}
              onChange={(e) => updateField('firesaleGap', (parseFloat(e.target.value) || 0) / 100)}
              className="w-20"
            />
            <Label>%</Label>
          </div>
          <p className="text-xs text-muted-foreground">
            Orders below the Jita buy price are always flagged. Set 0 to turn off gap detection.
          </p>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>Move Orders</CardTitle>
        </CardHeader>
        <CardContent className="space-y-2">
          <Label htmlFor="move-min-gain">
            Suggest taking a sell order down and selling elsewhere when it nets more than
          </Label>
          <div className="flex items-center gap-2">
            <Input
              id="move-min-gain"
              type="number"
              min="0"
              step="1"
              value={profile.moveMinGain}
              onChange={(e) => updateField('moveMinGain', parseFloat(e.target.value) || 0)}
              className="w-20"
            />
            <Label>%</Label>
          </div>
          <p className="text-xs text-muted-foreground">
            Compared after broker fee, sales tax and shipping, on the My Orders tab. The broker fee
            already paid on the current order is not refunded, so keeping it only costs sales tax.
            Takes effect after you save the profile.
          </p>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>Import from Jita</CardTitle>
        </CardHeader>
        <CardContent className="space-y-2">
          <Label htmlFor="import-target-profit">Profit wanted on cost</Label>
          <div className="flex items-center gap-2">
            <Input
              id="import-target-profit"
              type="number"
              min="0"
              step="1"
              value={profile.importTargetProfit}
              onChange={(e) => updateField('importTargetProfit', parseFloat(e.target.value) || 0)}
              className="w-20"
            />
            <Label>%</Label>
          </div>
          <p className="text-xs text-muted-foreground">
            Cost is the Jita sell price plus shipping. The Overview's Shipping card shows the lowest
            sell price that still leaves this much profit after broker fee and sales tax.
          </p>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>Broker Settings</CardTitle>
        </CardHeader>
        <CardContent className="space-y-4">
          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <Label htmlFor="use-buy-custom">Use custom broker fee for buys</Label>
              <Switch
                id="use-buy-custom"
                checked={profile.useBuyCustomBroker}
                onCheckedChange={(checked) =>
                  updateField('useBuyCustomBroker', checked)
                }
              />
            </div>
            {profile.useBuyCustomBroker && (
              <div className="flex items-center gap-2">
                <Input
                  type="number"
                  min="0"
                  max="100"
                  step="0.01"
                  value={profile.buyCustomBroker * 100}
                  onChange={(e) =>
                    updateField(
                      'buyCustomBroker',
                      parseFloat(e.target.value) / 100 || 0
                    )
                  }
                  className="w-20"
                />
                <Label>%</Label>
              </div>
            )}
          </div>

          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <Label htmlFor="use-sell-custom">Use custom broker fee for sells</Label>
              <Switch
                id="use-sell-custom"
                checked={profile.useSellCustomBroker}
                onCheckedChange={(checked) =>
                  updateField('useSellCustomBroker', checked)
                }
              />
            </div>
            {profile.useSellCustomBroker && (
              <div className="flex items-center gap-2">
                <Input
                  type="number"
                  min="0"
                  max="100"
                  step="0.01"
                  value={profile.sellCustomBroker * 100}
                  onChange={(e) =>
                    updateField(
                      'sellCustomBroker',
                      parseFloat(e.target.value) / 100 || 0
                    )
                  }
                  className="w-20"
                />
                <Label>%</Label>
              </div>
            )}
          </div>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>Margins</CardTitle>
        </CardHeader>
        <CardContent className="space-y-4">
          <div className="grid grid-cols-2 gap-4">
            <div className="space-y-2">
              <Label htmlFor="preferred-margin">Preferred Margin</Label>
              <div className="flex items-center gap-2">
                <Input
                  id="preferred-margin"
                  type="number"
                  min="0"
                  max="100"
                  step="0.01"
                  value={profile.marginThreshold * 100}
                  onChange={(e) =>
                    updateField(
                      'marginThreshold',
                      parseFloat(e.target.value) / 100 || 0
                    )
                  }
                  className="w-20"
                />
                <Label>%</Label>
              </div>
            </div>

            <div className="space-y-2">
              <Label htmlFor="minimum-margin">Minimum Margin</Label>
              <div className="flex items-center gap-2">
                <Input
                  id="minimum-margin"
                  type="number"
                  min="0"
                  max="100"
                  step="0.01"
                  value={profile.minimumThreshold * 100}
                  onChange={(e) =>
                    updateField(
                      'minimumThreshold',
                      parseFloat(e.target.value) / 100 || 0
                    )
                  }
                  className="w-20"
                />
                <Label>%</Label>
              </div>
            </div>
          </div>
        </CardContent>
      </Card>

      <div className="flex justify-end">
        <Button onClick={resetToDefaults} variant="outline">
          Default settings
        </Button>
      </div>
    </div>
  );
}
