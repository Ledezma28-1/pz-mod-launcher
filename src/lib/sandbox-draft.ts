
import type { SandboxPage, SandboxValue } from './types';

export type Values = Record<string, SandboxValue>;

export interface Draft {
  origin: string;
  name: string;
  sandbox: Values;
  server: Values;
  saved: { origin: string; sandbox: Values; server: Values };
}

export function unsaved(saved: Values, now: Values): number {
  return Object.keys(now).filter((k) => now[k] !== saved[k]).length;
}

export function withDefaults(pages: SandboxPage[], values: Values): Values {
  const options = pages.flatMap((p) => p.groups.flatMap((g) => g.options));
  return Object.fromEntries(options.map((o) => [o.name, values[o.name] ?? (o.kind.default_value as SandboxValue)]));
}
