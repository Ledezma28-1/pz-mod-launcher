
import { fold } from './help-topics';
import type { PlaceView, SaveCopy, SaveInfo } from './types';

export const SAVE_ROW = 44;

export type SaveRow =
  | { kind: 'place'; id: string; place: PlaceView }
  | { kind: 'save'; id: string; place: PlaceView; save: SaveInfo }
  | { kind: 'copy'; id: string; place: PlaceView; save: SaveInfo; copy: SaveCopy };

const played = (s: SaveInfo) => s.changed ?? s.copies[0]?.made ?? 0;

export function saveRows(places: PlaceView[], query: string, open: ReadonlySet<string>): SaveRow[] {
  const q = fold(query.trim());
  const out: SaveRow[] = [];
  for (const place of places) {
    const saves = place.saves.filter((s) => fold(s.name).includes(q) || fold(s.mode).includes(q)).sort((a, b) => played(b) - played(a));
    if (saves.length === 0) continue;
    out.push({ kind: 'place', id: place.place, place });
    for (const save of saves) {
      out.push({ kind: 'save', id: save.key, place, save });
      if (open.has(save.key)) out.push(...save.copies.map((copy): SaveRow => ({ kind: 'copy', id: copy.id, place, save, copy })));
    }
  }
  return out;
}

export function copyLabel(made: number): string {
  const d = new Date(made * 1000);
  const two = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}_${two(d.getHours())}-${two(d.getMinutes())}`;
}
