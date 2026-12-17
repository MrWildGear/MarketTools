import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Card, CardContent, CardHeader, CardTitle } from './ui/card';
import { Button } from './ui/button';
import { LogIn, LogOut, Loader2 } from 'lucide-react';

interface Character {
  characterId: number;
  name: string;
  scopes: string[];
}

export function AccountTab() {
  const [characters, setCharacters] = useState<Character[]>([]);
  const [loggingIn, setLoggingIn] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    invoke<Character[]>('list_characters').then(setCharacters).catch(console.error);
  }, []);

  const login = async () => {
    setLoggingIn(true);
    setError(null);
    try {
      const c = await invoke<Character>('esi_login');
      setCharacters((prev) => [...prev.filter((p) => p.characterId !== c.characterId), c]);
    } catch (e) {
      setError(String(e));
    } finally {
      setLoggingIn(false);
    }
  };

  const logout = async (characterId: number) => {
    try {
      await invoke('esi_logout', { characterId });
      setCharacters((prev) => prev.filter((p) => p.characterId !== characterId));
    } catch (e) {
      setError(String(e));
    }
  };

  return (
    <div className="flex flex-col gap-4 p-6">
      <Card>
        <CardHeader>
          <CardTitle>EVE Online Characters</CardTitle>
        </CardHeader>
        <CardContent className="space-y-4">
          {characters.length === 0 && (
            <p className="text-sm text-muted-foreground">
              No characters logged in. Logging in lets the app read your orders, wallet, skills and
              contracts, and look up player structure markets.
            </p>
          )}
          {characters.map((c) => (
            <div key={c.characterId} className="flex items-center gap-3">
              <img
                src={`https://images.evetech.net/characters/${c.characterId}/portrait?size=64`}
                alt=""
                className="h-10 w-10 rounded"
              />
              <div className="flex-1">
                <div className="font-semibold">{c.name}</div>
                <div className="text-xs text-muted-foreground">{c.scopes.length} scopes granted</div>
              </div>
              <Button variant="outline" size="sm" onClick={() => logout(c.characterId)}>
                <LogOut className="mr-2 h-4 w-4" />
                Log out
              </Button>
            </div>
          ))}

          <Button onClick={login} disabled={loggingIn}>
            {loggingIn ? (
              <Loader2 className="mr-2 h-4 w-4 animate-spin" />
            ) : (
              <LogIn className="mr-2 h-4 w-4" />
            )}
            {loggingIn ? 'Waiting for browser login…' : 'Log in with EVE Online'}
          </Button>
          {error && <p className="text-sm text-red-600">{error}</p>}
        </CardContent>
      </Card>
    </div>
  );
}
