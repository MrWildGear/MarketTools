import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { LocationStandings, Profile } from './types';

/**
 * The profile with corp/faction standings swapped for your real EVE standings
 * toward the owner of `locationId`, when the profile has auto standings on and
 * a linked character. Structures keep the profile values (they set their own
 * broker fee).
 */
export function useStationProfile(profile: Profile, locationId: number | null) {
  const [standings, setStandings] = useState<LocationStandings | null>(null);
  const [error, setError] = useState<string | null>(null);

  const enabled = profile.autoStandings && profile.charId > 0 && locationId !== null && locationId >= 0;

  useEffect(() => {
    if (!enabled) {
      setStandings(null);
      setError(null);
      return;
    }
    let cancelled = false;
    invoke<LocationStandings>('location_standings', {
      characterId: profile.charId,
      locationId,
    })
      .then((s) => {
        if (cancelled) return;
        setStandings(s);
        setError(null);
      })
      .catch((e) => {
        if (cancelled) return;
        setStandings(null);
        setError(String(e));
      });
    return () => {
      cancelled = true;
    };
  }, [enabled, profile.charId, locationId]);

  const effective: Profile =
    enabled && standings && !standings.isStructure && standings.locationId === locationId
      ? { ...profile, corpStanding: standings.corpStanding, factionStanding: standings.factionStanding }
      : profile;

  return { profile: effective, standings: enabled ? standings : null, error: enabled ? error : null };
}
