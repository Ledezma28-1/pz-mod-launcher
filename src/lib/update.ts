
const REPO = 'https://github.com/Ledezma28-1/pz-mod-launcher';

export const DISCORD: string = '.ledezma.';

export const releaseUrl = (version: string) => `${REPO}/releases/tag/v${version.replace(/^v/i, '')}`;

export function issueUrl(app: string, game: string | null, zb: string | null): string {
  const q = new URLSearchParams({ template: 'bug.yml', app });
  if (game) q.set('game', game);
  if (zb) q.set('zb', zb);
  return `${REPO}/issues/new?${q}`;
}

export const justUpdated = (seen: string | null, current: string) => !!seen && isNewer(current, seen);


function parts(v: string): { nums: number[]; pre: boolean } {
  const [core, pre] = v.trim().replace(/^v/i, '').split('-', 2);
  return { nums: core.split('.').map((n) => Number.parseInt(n, 10) || 0), pre: pre !== undefined };
}

export function isNewer(remote: string, local: string): boolean {
  const a = parts(remote);
  const b = parts(local);
  for (let i = 0; i < Math.max(a.nums.length, b.nums.length); i++) {
    const d = (a.nums[i] ?? 0) - (b.nums[i] ?? 0);
    if (d !== 0) return d > 0;
  }
  return b.pre && !a.pre;
}

const RELEASES_LIST = 'https://api.github.com/repos/Ledezma28-1/pz-mod-launcher/releases?per_page=30';

export async function fetchReleases(fetcher: typeof fetch = fetch): Promise<ReleaseNote[]> {
  const r = await fetcher(RELEASES_LIST, { headers: { Accept: 'application/vnd.github+json' }, signal: AbortSignal.timeout(10_000) });
  if (!r.ok) throw new Error(`GitHub: HTTP ${r.status}`);
  const list = (await r.json()) as { tag_name?: string; published_at?: string | null; body?: string | null; draft?: boolean }[];
  return list.filter((x) => x.tag_name && !x.draft).map((x) => ({ version: x.tag_name!.replace(/^v/i, ''), date: x.published_at ?? null, body: x.body ?? '' }));
}

export type ReleaseNote = { version: string; date: string | null; body: string };

const HEADINGS = { en: 'English', es: 'Español' } as const;

export const needsRefetch = (releases: ReleaseNote[] | null, version: string) => !releases?.some((r) => r.version === version);

type Moment = { profile: string; finished: boolean };

export const updateMoment = (prev: Moment | null, next: Moment) =>
  !prev || prev.profile !== next.profile || prev.finished !== next.finished;

function section(body: string, heading: string): string {
  const lines = body.replace(/\r\n/g, '\n').split('\n');
  const at = lines.findIndex((l) => l.trim() === `## ${heading}`);
  if (at < 0) return '';
  const end = lines.findIndex((l, i) => i > at && l.startsWith('## '));
  return lines.slice(at + 1, end < 0 ? undefined : end).join('\n').trim();
}

export function notesFor(body: string, lang: 'es' | 'en'): string {
  const other = lang === 'es' ? 'en' : 'es';
  return section(body, HEADINGS[lang]) || section(body, HEADINGS[other]) || section(body, 'Changes');
}

export function between(releases: ReleaseNote[], from: string, to: string): ReleaseNote[] {
  return releases
    .filter((r) => !parts(r.version).pre && isNewer(r.version, from) && !isNewer(r.version, to))
    .sort((a, b) => (isNewer(a.version, b.version) ? -1 : 1));
}

export const IMPORTANT_MARK = '<!-- pzmm: important -->';

export const isImportant = (body: string) => body.includes(IMPORTANT_MARK);

export type StarState = { firstUse: number; goodSessions: number; lastShownFor: string | null; off: boolean };

const DAY = 86_400_000;

export function starDue(s: StarState, version: string, now: number, busy: boolean): boolean {
  return !s.off && !busy && s.goodSessions >= 3 && now - s.firstUse >= DAY && s.lastShownFor !== version;
}
