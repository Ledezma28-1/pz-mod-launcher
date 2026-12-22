
export interface Spike {
  at_s: number;
  ms: number;
  lua_ms: number | null;
}
export interface Bar {
  index: number;
  x: number;
  height: number;
  lua: number | null;
}

const STEPS = [30, 60, 90, 150, 300, 600, 900, 1500, 3000, 6000, 9000, 15000, 30000, 60000];

export function ceiling(ms: number): number {
  return STEPS.find((s) => s >= ms) ?? Math.ceil(ms / 30000) * 30000;
}

export function minuteTicks(seconds: number): number[] {
  const total = Math.floor(seconds / 60);
  const step = [1, 2, 5, 10, 15, 30, 60].find((s) => total / s <= 8) ?? Math.ceil(total / 8);
  return Array.from({ length: Math.floor(total / step) + 1 }, (_, i) => i * step);
}

export function spikeBars(spikes: Spike[], end: number, top: number): Bar[] {
  return spikes
    .map((s, index) => ({
      index,
      x: Math.min(1, Math.max(0, s.at_s / Math.max(end, 1))),
      height: Math.min(1, s.ms / top),
      lua: s.lua_ms === null ? null : Math.min(1, s.lua_ms / Math.max(s.ms, 0.001)),
    }))
    .sort((a, b) => a.x - b.x);
}

export function nearest(bars: Bar[], x: number): number {
  let best = -1;
  for (let i = 0; i < bars.length; i++) if (best < 0 || Math.abs(bars[i].x - x) < Math.abs(bars[best].x - x)) best = i;
  return best;
}
