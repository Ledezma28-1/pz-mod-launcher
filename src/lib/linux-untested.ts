
import type { Os } from './os';

export type Untested = 'distros' | 'steam_deck' | 'proton' | 'flatpak' | 'steam_closed' | 'minimize';

export const LINUX_UNTESTED: Untested[] = ['distros', 'steam_deck', 'proton', 'flatpak', 'steam_closed', 'minimize'];

export function untestedFor(os: Os): Untested[] {
  return os === 'linux' ? LINUX_UNTESTED : [];
}

type Store = { get(k: string): string | null; set(k: string, v: string): void };

export function noteOnce(key: Untested, os: Os, store: Store): boolean {
  if (!untestedFor(os).includes(key)) return false;
  const k = `sin-probar-visto:${key}`;
  try {
    if (store.get(k)) return false;
    store.set(k, '1');
  } catch {
  }
  return true;
}
