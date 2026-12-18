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
import { useAlerts } from '@/lib/useAlerts';
import { useShippingRoutes } from '@/lib/useShippingRoutes';
import { ProfileSelector } from './ProfileSelector';
import { StatusBar } from './StatusBar';
import { Profile, MarketData, AutoCopyMode, ReferencePrices } from '@/lib/types';
import { Button } from './ui/button';
import { PictureInPicture2, Save } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';

interface MainWindowProps {
  profile: Profile;
  profiles: string[];
  marketData: MarketData | null;
  reference: ReferencePrices | null;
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
  marketData,
  reference,
  status,
  onProfileChange,
  onProfileUpdate,
  onSaveProfile,
  autoCopyEnabled,
  autoCopyMode,
  onAutoCopyChange,
}: MainWindowProps) {
  const [currentTab, setCurrentTab] = useState('overview');
  const { routes, saveRoutes } = useShippingRoutes();
  const alerts = useAlerts();

  return (
    <div className="flex h-screen flex-col">
      {/* Header with Profile Selector */}
      <div className="flex items-center gap-2 border-b p-4">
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
        <Tabs value={currentTab} onValueChange={setCurrentTab} className="h-full">
          <div className="border-b px-4">
            <TabsList>
              <TabsTrigger value="overview">Overview</TabsTrigger>
              <TabsTrigger value="watch">My Orders</TabsTrigger>
              <TabsTrigger value="character">Character Settings</TabsTrigger>
              <TabsTrigger value="trade">Trade Settings</TabsTrigger>
              <TabsTrigger value="range">Range Settings</TabsTrigger>
              <TabsTrigger value="shipping">Shipping</TabsTrigger>
              <TabsTrigger value="alerts">Alerts</TabsTrigger>
              <TabsTrigger value="account">Account</TabsTrigger>
            </TabsList>
          </div>

          {/* Always mounted so auto-copy and the price popup keep working on other tabs. */}
          <TabsContent
            value="overview"
            forceMount
            className="m-0 h-[calc(100vh-200px)] data-[state=inactive]:hidden"
          >
            <OverviewTab 
              marketData={marketData}
              reference={reference}
              routes={routes}
              profile={profile}
              autoCopyEnabled={autoCopyEnabled}
              autoCopyMode={autoCopyMode}
              onAutoCopyChange={onAutoCopyChange}
            />
          </TabsContent>

          <TabsContent value="character" className="m-0 h-[calc(100vh-200px)]">
            <CharacterSettingsTab
              profile={profile}
              onProfileUpdate={onProfileUpdate}
            />
          </TabsContent>

          <TabsContent value="trade" className="m-0 h-[calc(100vh-200px)]">
            <TradeSettingsTab
              profile={profile}
              onProfileUpdate={onProfileUpdate}
            />
          </TabsContent>

          <TabsContent value="watch" className="m-0 h-[calc(100vh-200px)]">
            <WatchTab profile={profile} routes={routes} />
          </TabsContent>

          <TabsContent value="alerts" className="m-0 h-[calc(100vh-200px)]">
            <AlertsTab alerts={alerts} />
          </TabsContent>

          <TabsContent value="account" className="m-0 h-[calc(100vh-200px)]">
            <AccountTab />
          </TabsContent>

          <TabsContent value="shipping" className="m-0 h-[calc(100vh-200px)]">
            <ShippingTab routes={routes} onRoutesChange={saveRoutes} marketData={marketData} />
          </TabsContent>

          <TabsContent value="range" className="m-0 h-[calc(100vh-200px)]">
            <RangeSettingsTab
              profile={profile}
              onProfileUpdate={onProfileUpdate}
            />
          </TabsContent>
        </Tabs>
      </div>

      {/* Status Bar */}
      <StatusBar status={status} />
    </div>
  );
}
