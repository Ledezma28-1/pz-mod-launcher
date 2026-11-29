
export type Os = 'windows' | 'linux';

export const WINDOWS_ONLY_KEYS: string[] = ['zb.bat'];

export function textKey(key: string, os: Os, has: (k: string) => boolean): string {
  const linux = `${key}@linux`;
  return os === 'linux' && has(linux) ? linux : key;
}

export function mapBase(os: Os): string {
  return os === 'windows' ? 'http://pzmap.localhost/' : 'pzmap://localhost/';
}
