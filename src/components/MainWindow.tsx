import { useState } from 'react';
import { Tabs, TabsContent, TabsList, TabsTrigger } from './ui/tabs';
import { OverviewTab } from './OverviewTab';
import { CharacterSettingsTab } from './CharacterSettingsTab';
import { TradeSettingsTab } from './TradeSettingsTab';
import { RangeSettingsTab } from './RangeSettingsTab';
import { ShippingTab } from './ShippingTab';
import { AccountTab } from './AccountTab';
import { AlertsTab } from './AlertsTab';
import { WatchTab } from './WatchTab';
import { TrackedItemsTab } from './TrackedItemsTab';
import { ShipListTab } from './ShipListTab';
import { useAlerts } from '@/lib/useAlerts';
import { useShippingRoutes } from '@/lib/useShippingRoutes';
import { useExportAnalysis } from '@/lib/useExportAnalysis';
import { ProfileSelector } from './ProfileSelector';
import { StatusBar } from './StatusBar';
import { Profile, AutoCopyMode } from '@/lib/types';
import { Button } from './ui/button';
import { PictureInPicture2, Save, Settings } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';

interface MainWindowProps {
  profile: Profile;
  profiles: string[];
  status: string;
  onProfileChange: (profileName: string) => void;
  onProfileUpdate: (profile: Profile) => void;
  onSaveProfile: () => void;
  autoCopyEnabled: boolean;
  autoCopyMode: AutoCopyMode;
  onAutoCopyChange: (enabled: boolean, mode?: AutoCopyMode) => void;
}

export function MainWindow({
  profile,
  profiles,
  status,
  onProfileChange,
  onProfileUpdate,
  onSaveProfile,
  autoCopyEnabled,
  autoCopyMode,
  onAutoCopyChange,
}: MainWindowProps) {
  const [currentTab, setCurrentTab] = useState('overview');
  const [settingsTab, setSettingsTab] = useState('character');
  const { routes, saveRoutes } = useShippingRoutes();
  const alerts = useAlerts();
  // Lives here, not in the Overview tab, so auto-copy and the popup work on every tab.
  const exportState = useExportAnalysis({ profile, routes, autoCopyEnabled, autoCopyMode });

  return (
    <Tabs value={currentTab} onValueChange={setCurrentTab} className="flex h-screen flex-col gap-0">
      {/* Header: profile, save, then the main tabs */}
      <div className="flex flex-wrap items-center gap-2 border-b p-4">
        <ProfileSelector
          profiles={profiles}
          currentProfile={profile.profileName}
          onProfileChange={onProfileChange}
          onProfileUpdate={onProfileUpdate}
          profile={profile}
        />
        <Button onClick={onSaveProfile} size="sm" variant="outline">
          <Save className="mr-2 h-4 w-4" />
          Save
        </Button>
        <TabsList className="ml-2">
          <TabsTrigger value="overview">Overview</TabsTrigger>
          <TabsTrigger value="watch">My Orders</TabsTrigger>
          <TabsTrigger value="shiplist">Ship List</TabsTrigger>
          <TabsTrigger value="alerts">Alerts</TabsTrigger>
          <TabsTrigger value="settings" title="Settings" aria-label="Settings">
            <Settings className="h-4 w-4" />
          </TabsTrigger>
        </TabsList>
        <Button
          onClick={() => invoke('toggle_price_popup').catch(console.error)}
          size="sm"
          variant="outline"
          className="ml-auto"
          title="Small always-on-top window with the latest export's price"
        >
          <PictureInPicture2 className="mr-2 h-4 w-4" />
          Price popup
        </Button>
      </div>

      {/* Main Content */}
      <div className="flex-1 overflow-auto">
        <TabsContent value="overview" className="m-0">
          <OverviewTab
            state={exportState}
            routes={routes}
            profile={profile}
            autoCopyEnabled={autoCopyEnabled}
            autoCopyMode={autoCopyMode}
            onAutoCopyChange={onAutoCopyChange}
          />
        </TabsContent>

        <TabsContent value="watch" className="m-0">
          <WatchTab />
        </TabsContent>

        <TabsContent value="shiplist" className="m-0">
          <ShipListTab profile={profile} />
        </TabsContent>

        <TabsContent value="alerts" className="m-0">
          <AlertsTab alerts={alerts} />
        </TabsContent>

        {/* Everything you set up once, grouped behind the gear. */}
        <TabsContent value="settings" className="m-0">
          <Tabs value={settingsTab} onValueChange={setSettingsTab} className="gap-0">
            <div className="px-6 pt-4">
              <TabsList>
                <TabsTrigger value="character">Character</TabsTrigger>
                <TabsTrigger value="trade">Trade</TabsTrigger>
                <TabsTrigger value="range">Range</TabsTrigger>
                <TabsTrigger value="shipping">Shipping</TabsTrigger>
                <TabsTrigger value="tracked">Tracked</TabsTrigger>
                <TabsTrigger value="account">Account</TabsTrigger>
              </TabsList>
            </div>
            <TabsContent value="character" className="m-0">
              <CharacterSettingsTab profile={profile} onProfileUpdate={onProfileUpdate} />
            </TabsContent>
            <TabsContent value="trade" className="m-0">
              <TradeSettingsTab profile={profile} onProfileUpdate={onProfileUpdate} />
            </TabsContent>
            <TabsContent value="range" className="m-0">
              <RangeSettingsTab profile={profile} onProfileUpdate={onProfileUpdate} />
            </TabsContent>
            <TabsContent value="shipping" className="m-0">
              <ShippingTab
                routes={routes}
                onRoutesChange={saveRoutes}
                currentLocationId={exportState.analysis?.market.sellLocationId ?? -1}
              />
            </TabsContent>
            <TabsContent value="tracked" className="m-0">
              <TrackedItemsTab />
            </TabsContent>
            <TabsContent value="account" className="m-0">
              <AccountTab />
            </TabsContent>
          </Tabs>
        </TabsContent>
      </div>

      {/* Status Bar */}
      <StatusBar status={status} />
    </Tabs>
  );
}
