import { cubicOut } from 'svelte/easing';

export const MOTIONS = ['system', 'on', 'off'] as const;
export type Motion = (typeof MOTIONS)[number];

export function readMotion(saved: string | null): Motion {
  return (MOTIONS as readonly string[]).includes(saved ?? '') ? (saved as Motion) : 'system';
}

export function moves(choice: Motion, systemReduced: boolean): boolean {
  return choice === 'on' || (choice === 'system' && !systemReduced);
}

const reduced = typeof matchMedia === 'function' ? matchMedia('(prefers-reduced-motion: reduce)') : null;
let current: Motion = 'system';

export function applyMotion(choice: Motion) {
  current = choice;
  document.documentElement.dataset.motion = moves(choice, !!reduced?.matches) ? 'on' : 'off';
}
reduced?.addEventListener('change', () => applyMotion(current));

export function milliseconds(time: string): number {
  const n = parseFloat(time) || 0;
  return /[\d.]\s*s\s*$/.test(time) ? n * 1000 : n;
}

export const lasts = (token: '--fast' | '--dur' | '--move') => milliseconds(getComputedStyle(document.documentElement).getPropertyValue(token));

export function pop(_node: Element, _params?: undefined, options?: { direction?: 'in' | 'out' | 'both' }) {
  return {
    duration: lasts('--fast') * (options?.direction === 'out' ? 2 / 3 : 1),
    easing: cubicOut,
    css: (t: number) => `opacity: ${t}; transform: translateY(${(t - 1) * 6}px)`,
  };
}
