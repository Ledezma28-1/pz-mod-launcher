
export const ROW = 30;
export const HEAD = 28;

export function paintedRows(up: number, height: number, total: number, keep: number[], row = ROW, margin = 10): number[] {
  const first = Math.max(0, Math.floor(up / row) - margin);
  const last = Math.min(total - 1, Math.ceil((up + height) / row) + margin);
  const out = new Set(keep.filter((k) => k >= 0 && k < total));
  for (let k = first; k <= last; k++) out.add(k);
  return [...out].sort((a, b) => a - b);
}

export function revealTop(k: number, up: number, height: number): number {
  const top = k * ROW;
  if (top < up) return top;
  return Math.max(up, HEAD + top + ROW - height);
}

export function travel(from: number, to: number, up: number, height: number): number {
  const above = up - ROW;
  const below = up + height;
  if (to < above || to > below) return 0;
  return Math.min(below, Math.max(above, from)) - to;
}
