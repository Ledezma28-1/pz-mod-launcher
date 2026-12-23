
import { onConsole, onChangedMods, onSession, onViewProgress, onMeter, onMeasurement, onSaveCopy, onTrial, api, inTauri, message } from './api';
import { fixMod, i18n, t, type Key } from './i18n.svelte';
import { steam } from './steam.svelte';
import { channelOf, shouldInstall, updateToNotify, type Channel } from './zb-flow';
import { PALETTES, type Palette } from './palettes';
import { isNarrow } from './layout';
import { UpdateState } from './state-update.svelte';
import { applyMotion, readMotion, type Motion } from './motion';
import { readText, writeText } from './stored';
import { DISCLAIMER_VERSION, shouldShow } from './disclaimer';
import { updateMoment } from './update';
import type { ServerItems, SaveCopyProgress, Trial, Layout, Removed, SaveGap, SteamProfile, AppSettingsData, BisectAnswer, BisectView, Fix, Environment, GameListChange, Issue, SessionState, OrderProposal, ProfileSummary, ProfileView, ViewProgress, WorkshopState, MeterView, MeterEvent } from './types';

export const ZB_IDS: Record<Channel, number> = { estable: 3619862853, beta: 3812624292 };

export type Screen = 'home' | 'help' | 'profile' | 'library' | 'saves' | 'workshop' | 'zb' | 'install' | 'settings';
export type Tab = 'order' | 'conflicts' | 'maps' | 'export' | 'sandbox' | 'console' | 'performance' | 'settings';
export type Theme = 'system' | 'light' | 'dark';
const STORED_THEME: Record<Theme, string> = { system: 'sistema', light: 'claro', dark: 'oscuro' };

class State extends UpdateState {
  environment = $state<Environment | null>(null);
  errorEnvironment = $state<string | null>(null);
  loadingEnvironment = $state(true);

  profiles = $state<ProfileSummary[]>([]);
  bisect = $state<BisectView | null>(null);
  settings = $state<AppSettingsData | null>(null);
  bisectPlayed = $state<number | null>(null);
  unreadable = $state<[string, string, string][]>([]);
  profileId = $state<string | null>(null);
  view = $state.raw<ProfileView | null>(null);
  loadingView = $state(false);
  viewProgress = $state<ViewProgress | null>(null);
  errorView = $state<string | null>(null);
  proposal = $state<OrderProposal | null>(null);
  selection = $state<string | null>(null);
  screen = $state<Screen>('home');
  goWorkshop = $state<{ id: number | null; collection: boolean } | null>(null);
  tab = $state<Tab>('order');
  narrow = $state(false);
  private detailAt = $state<string | null>(null);

  get showDetail(): boolean {
    return this.narrow && this.hasPanel && this.detailAt === `${this.profileId}|${this.tab}`;
  }
  set showDetail(on: boolean) {
    this.detailAt = on ? `${this.profileId}|${this.tab}` : null;
  }

  setWidth(width: number) {
    this.narrow = isNarrow(width, inTauri ? 1 : this.scale);
    if (!this.narrow) this.detailAt = null;
  }

  get hasPanel(): boolean {
    return this.screen === 'profile' && !!this.view && !this.loadingView && this.view.rows.length > 0 && (this.tab === 'order' || this.tab === 'conflicts' || this.tab === 'performance');
  }

  session = $state<SessionState | null>(null);
  meters = $state.raw<Record<string, MeterView>>({});
  versionMeasurements = $state(0);
  trial = $state<Trial | null>(null);
  saveCopy = $state<{ name: string; restoring: boolean; percent: number } | null>(null);
  versionSaves = $state(0);
  trialOpened = false;
  compare = $state<{ profile: string; before: number | null; after: number } | null>(null);
  gameList = $state<GameListChange | null>(null);
  versionMods = $state(0);
  starting = $state(false);
  taken = $state(false);

  state = $state<{
    text: string;
    kind: 'ok' | 'error';
    undo?: () => Promise<unknown>;
    action?: { text: string; f: () => Promise<unknown> };
  } | null>(null);
  theme = $state<Theme>(savedTheme());
  palette = $state<Palette>(savedPalette());
  scale = $state(savedScale());
  steamIdle = $state(savedIdle());

  console = $state.raw<{ profile: string | null; lines: string[]; dropped: number }>({ profile: null, lines: [], dropped: 0 });
  errors = $state.raw<{ profile: string | null; list: Issue[] }>({ profile: null, list: [] });
  consolePanel = $state(readBool('panel-consola'));
  zbPending = $state<{ channel: Channel; since: number; from: string | null } | null>(null);
  zbError = $state<{ channel: Channel; text: string } | null>(null);
  zbAskUninstall = $state<Channel | null>(null);
  zbLocal = $state<Record<number, WorkshopState>>({});
  steamProfile = $state<SteamProfile | null>(null);
  disclaimerAtStart = $state(shouldShow(readText('disclaimer-hidden')));
  disclaimerOpen = $state(inTauri && shouldShow(readText('disclaimer-hidden')));
  private zbTimer: ReturnType<typeof setInterval> | null = null;
  private reread: ReturnType<typeof setTimeout> | null = null;
  private rereadTook = 0;

  row = $derived(this.view?.rows.find((f) => f.id === this.selection) ?? null);

  receiveMeter(m: MeterEvent) {
    this.meters = { ...this.meters, [m.profile]: m.view };
  }

  sessionStarted(profile: string) {
    const { [profile]: _, ...rest } = this.meters;
    this.meters = rest;
  }

  meterFor(profile: string | null): MeterView | null {
    return profile ? (this.meters[profile] ?? null) : null;
  }

  async start() {
    applyTheme(this.theme);
    applyPalette(this.palette);
    applyScale(this.scale);
    await this.startUpdates();
    api.workshopIdle(this.steamIdle).catch(() => {});
    await onSession((p) => {
      const ended = p.finished && !(this.session?.finished && this.session.profile === p.profile);
      if (ended && p.diagnosis?.end === 'normal') this.saveStar({ ...this.star, goodSessions: this.star.goodSessions + 1 });
      if (this.updateStatus?.version && updateMoment(this.session, p)) void this.refreshUpdateStatus();
      if (!p.finished && (!this.session || this.session.finished || this.session.profile !== p.profile)) this.sessionStarted(p.profile);
      this.session = p;
      this.starting = false;
      if (p.finished) void this.loadSteamProfile();
      if (!p.finished && this.bisect?.profile === p.profile) this.bisectPlayed = this.bisect.round;
      if (p.finished) this.rereadErrors(p.profile, 0);
      if (p.finished && p.profile === this.profileId) void this.loadGameList();
      if (p.finished && p.integrity_skipped) this.notify(t('session.integrity_off'));
      if (p.finished && p.integrity) {
        if (p.integrity.total === 0) this.notify(t('session.intact'));
        else this.notify(t('session.changes', { n: p.integrity.total, e: p.integrity.examples[0] ?? '' }), 'error');
      }
      const d = p.diagnosis;
      if (p.finished && d && d.end !== 'normal' && d.end !== 'stopped_by_user') {
        this.notify(t(`diag.end.${d.end}`, { c: d.code ?? '?' }), 'error', undefined, {
          text: t('diag.show'),
          f: async () => {
            await this.chooseProfile(p.profile);
            this.tab = 'console';
          },
        });
      }
    });
    await onConsole((c) => {
      const same = this.console.profile === c.profile && !c.reset;
      const lines = same ? this.console.lines.concat(c.lines) : c.lines;
      const cut = Math.max(0, lines.length - MAX_LINES);
      const dropped = (same ? this.console.dropped : 0) + cut;
      this.console = { profile: c.profile, lines: cut ? lines.slice(cut) : lines, dropped };
      if (!same) this.errors = { profile: c.profile, list: [] };
      if (c.lines.some((l) => l.includes('ERROR') || l.includes('flushErrorMessage') || l.includes('require('))) this.rereadErrors(c.profile, 1500);
    });
    await onMeter((m) => this.receiveMeter(m));
    await onMeasurement(() => this.versionMeasurements++);
    await onTrial((x) => void this.receiveTrial(x));
    await onSaveCopy((x) => this.receiveSaveCopy(x));
    await onViewProgress((p) => {
      if (!inTauri || (this.loadingView && p.profile === this.profileId)) this.viewProgress = p;
    });
    await onChangedMods(() => {
      this.versionMods++;
      if (this.view) void this.loadView();
      void this.addDownloaded();
      void this.zbAfterChange();
    });
    await this.loadEnvironment();
    void this.addDownloaded();
    this.zbResume();
    void this.zbAfterChange();
    void this.loadSteamProfile();
    if (this.environment) void steam.preload();
  }

  async loadEnvironment() {
    this.loadingEnvironment = true;
    this.errorEnvironment = null;
    i18n.os = await api.osName().catch(() => 'windows' as const);
    try {
      const environment = await api.environment();
      const profiles = await api.profiles();
      this.environment = environment;
      await this.loadProfiles(profiles);
      void this.loadBisect();
      void this.loadSettings();
    } catch (e) {
      this.errorEnvironment = message(e);
    } finally {
      this.loadingEnvironment = false;
    }
  }

  async loadProfiles(read?: ProfileSummary[]) {
    this.profiles = read ?? (await api.profiles());
    api
      .profilesUnreadable()
      .then((v) => (this.unreadable = v))
      .catch(() => {});
    if (!this.profileId || !this.profiles.some((p) => p.id === this.profileId)) {
      const recent = [...this.profiles].sort((a, b) => (b.last_use ?? 0) - (a.last_use ?? 0))[0];
      this.profileId = recent?.id ?? null;
    }
    if (this.profileId) await this.loadView();
    else this.view = null;
  }

  async chooseProfile(id: string, display = true) {
    if (display) this.screen = 'profile';
    this.markUsed(id);
    if (id === this.profileId && this.view) return;
    this.profileId = id;
    this.selection = null;
    this.showDetail = false;
    this.proposal = null;
    await this.loadView();
  }

  async loadView() {
    const id = this.profileId;
    if (!id) return;
    this.loadingView = !this.view || this.view.id !== id;
    this.viewProgress = null;
    this.errorView = null;
    const turn = ++this.asked;
    void this.loadGameList();
    try {
      this.show(await api.view(id), turn);
    } catch (e) {
      if (id === this.profileId) this.errorView = message(e);
    } finally {
      if (id === this.profileId) {
        this.loadingView = false;
        this.viewProgress = null;
      }
    }
  }

  private asked = 0;
  private shown = 0;

  private show(v: ProfileView, turn: number) {
    if (v.id !== this.profileId || turn < this.shown) return;
    this.shown = turn;
    this.view = v;
    const r = this.profiles.find((p) => p.id === v.id);
    if (r) {
      r.active = v.counts.active;
      r.total = v.rows.length;
    }
  }

  async loadGameList() {
    const id = this.profileId;
    if (!id) return;
    void this.loadSaveGaps();
    void this.loadServerItems();
    const c = await api.gameList(id).catch(() => null);
    if (id === this.profileId) this.gameList = c;
  }

  saveGaps = $state<SaveGap[]>([]);
  async loadSaveGaps() {
    const id = this.profileId;
    if (!id) return;
    const g = await api.savesGaps(id).catch(() => []);
    if (id === this.profileId) this.saveGaps = g;
  }

  serverItems = $state<ServerItems | null>(null);
  async loadServerItems() {
    const id = this.profileId;
    if (!id) return;
    const s = await api.serverItems(id).catch(() => null);
    if (id === this.profileId) this.serverItems = s;
  }

  subscribing = $state(false);
  async subscribeServer(ids: number[]) {
    this.subscribing = true;
    await this.subscribe(ids, null);
    this.subscribing = false;
    await this.loadServerItems();
  }

  async run(f: () => Promise<unknown>, success?: string, undo?: () => Promise<unknown>): Promise<boolean> {
    this.taken = true;
    const turn = ++this.asked;
    try {
      const v = await f();
      if (success) this.notify(success, 'ok', undo);
      if (isView(v) && v.id === this.profileId) {
        this.show(v, turn);
        void this.loadSaveGaps();
      } else await this.loadView();
      return true;
    } catch (e) {
      this.notify(message(e), 'error');
      return false;
    } finally {
      this.taken = false;
    }
  }

  async removeMods(ids: string[]): Promise<boolean> {
    const v = this.view;
    if (!v || ids.length === 0) return false;
    const name = v.rows.find((f) => f.id === ids[0])?.name ?? ids[0];
    let removed: Removed[] = [];
    const ok = await this.run(
      async () => {
        removed = await api.removeMany(v.id, ids);
      },
      ids.length === 1 ? t('table.removed', { n: name }) : t('table.removed_many', { n: ids.length }),
      () => api.putBack(v.id, removed),
    );
    if (ok && this.selection && ids.includes(this.selection)) this.selection = null;
    return ok;
  }

  closeDisclaimer(hide: boolean) {
    this.disclaimerOpen = false;
    if (hide) this.setDisclaimerAtStart(false);
  }

  setDisclaimerAtStart(show: boolean) {
    this.disclaimerAtStart = show;
    try {
      if (show) localStorage.removeItem('disclaimer-hidden');
      else localStorage.setItem('disclaimer-hidden', String(DISCLAIMER_VERSION));
    } catch {
    }
  }

  async loadSteamProfile() {
    try {
      this.steamProfile = await api.steamProfile();
    } catch {
      this.steamProfile = null;
    }
  }

  async zbSubscribeInstall(channel: Channel) {
    this.zbError = null;
    try {
      const [refused] = await api.workshopSubscribe([ZB_IDS[channel]]);
      if (refused) throw refused[1];
    } catch (e) {
      this.zbError = { channel, text: message(e) };
      return;
    }
    const from = this.environment?.zb.workshop.find((c) => c.channel === channel)?.version ?? null;
    this.zbPending = { channel, since: Date.now(), from };
    writeText('zb-pending', JSON.stringify(this.zbPending));
    this.zbTimer ??= setInterval(() => void this.zbAfterChange(), 2000);
    void this.zbAfterChange();
  }

  private zbResume() {
    try {
      const p = JSON.parse(readText('zb-pending') ?? 'null') as { channel: Channel; since: number; from: string | null } | null;
      if (!p || Date.now() - p.since > 86_400_000) {
        writeText('zb-pending', '');
        return;
      }
      this.zbPending = { ...p, since: Date.now() };
      this.zbTimer ??= setInterval(() => void this.zbAfterChange(), 2000);
    } catch {
      writeText('zb-pending', '');
    }
  }

  private zbStop() {
    if (this.zbTimer) clearInterval(this.zbTimer);
    this.zbTimer = null;
    this.zbPending = null;
    writeText('zb-pending', '');
  }

  async zbStates() {
    try {
      const s = await api.workshopStates(Object.values(ZB_IDS));
      this.zbLocal = Object.fromEntries(s.map((x) => [x.id, x]));
    } catch {
    }
  }

  async zbAfterChange() {
    if (!this.environment) return;
    try {
      this.environment = await api.environment();
    } catch {
      return;
    }
    const zb = this.environment.zb;
    const p = this.zbPending;
    if (p) {
      if (shouldInstall(p, zb.workshop, this.zbLocal[ZB_IDS[p.channel]] ?? null)) {
        this.zbStop();
        await this.zbInstall(p.channel);
      } else if (Date.now() - p.since > 180_000) {
        this.zbStop();
        this.zbError = { channel: p.channel, text: t('zb.timeout') };
      } else void this.zbStates();
    }
    const now = this.environment.zb;
    const from = channelOf(now.in_game, now.workshop, readText('zb-channel'));
    const v = updateToNotify(now.in_game, from, now.workshop, readText('zb-notified'));
    if (v && from && !this.zbPending) {
      writeText('zb-notified', v);
      this.notify(t('zb.update_available', { v }), 'ok', undefined, { text: t('zb.update', { v }), f: () => this.zbInstall(from) });
    }
  }

  async zbInstall(channel: Channel) {
    this.zbError = null;
    try {
      const v = await api.installZb(channel);
      writeText('zb-channel', channel);
      this.notify(t('zb.installed_ok', { v }));
      this.environment = await api.environment();
    } catch (e) {
      this.zbError = { channel, text: message(e) };
    }
  }

  async zbUnsubscribe(channel: Channel) {
    this.zbError = null;
    const zb = this.environment?.zb;
    const installed = !!zb && channelOf(zb.in_game, zb.workshop, readText('zb-channel')) === channel;
    try {
      await api.workshopUnsubscribe(ZB_IDS[channel]);
    } catch (e) {
      this.zbError = { channel, text: message(e) };
      return;
    }
    if (this.zbPending?.channel === channel) this.zbStop();
    await this.zbStates();
    if (installed) this.zbAskUninstall = channel;
  }

  notify(text: string, kind: 'ok' | 'error' = 'ok', undo?: () => Promise<unknown>, action?: { text: string; f: () => Promise<unknown> }) {
    this.state = { text, kind, undo, action };
  }

  async acceptAction() {
    const a = this.state?.action;
    if (!a) return;
    this.state = null;
    try {
      await a.f();
    } catch (e) {
      this.notify(message(e), 'error');
    }
  }

  async undo() {
    const f = this.state?.undo;
    if (!f) return;
    this.state = null;
    await this.run(f);
  }

  markUsed(id: string) {
    const r = this.profiles.find((p) => p.id === id);
    if (r) r.last_use = Math.floor(Date.now() / 1000);
    api.profileTouch(id).catch(() => {});
  }

  async loadConsole(profile: string) {
    const alive = this.session && !this.session.finished && this.session.profile === profile;
    if (alive && this.console.profile === profile) return;
    if (this.console.profile === profile && this.errors.profile === profile) return;
    try {
      const [lines, list] = await Promise.all([api.consoleRead(profile), api.consoleIssues(profile)]);
      this.console = { profile, lines, dropped: 0 };
      this.errors = { profile, list };
    } catch (e) {
      this.notify(message(e), 'error');
    }
  }

  private rereadErrors(profile: string, wait: number) {
    if (this.reread && wait > 0) return;
    if (this.reread) clearTimeout(this.reread);
    this.reread = setTimeout(async () => {
      this.reread = null;
      const start = performance.now();
      try {
        const list = await api.consoleIssues(profile);
        const before = this.errors.profile === profile ? this.errors.list : [];
        const k = (e: Issue) => `${e.kind}|${e.mod_name}|${e.message}|${e.file}|${e.line_file}`;
        const seen = new Set(before.map(k));
        const fresh = list.filter((e) => isProblem(e) && !seen.has(k(e)));
        this.errors = { profile, list };
        if (fresh.length && this.session && !this.session.finished) {
          const e = fresh[fresh.length - 1];
          this.notify(
            fresh.length === 1
              ? t('console.new_error', { m: e.mod_name ?? t('console.no_mod'), e: message(e.message) })
              : t('console.new_errors', { n: fresh.length, m: e.mod_name ?? t('console.no_mod') }),
            'error',
          );
        }
      } catch {
      } finally {
        this.rereadTook = performance.now() - start;
      }
    }, wait && Math.max(wait, this.rereadTook * 10));
  }

  toggleConsolePanel() {
    this.consolePanel = !this.consolePanel;
    try {
      localStorage.setItem('panel-consola', this.consolePanel ? '1' : '0');
    } catch {
    }
  }

  async subscribe(ids: number[], profile: string | null, each?: (id: number) => void): Promise<number[]> {
    const n = ids.length;
    const done: number[] = [];
    const failures: string[] = [];
    let stop = false;
    for (const id of ids) {
      if (stop) break;
      if (n > 1) {
        this.notify(t('ws.subscribing', { c: done.length + failures.length + 1, n }), 'ok', undefined, {
          text: t('ws.subscribe_stop'),
          f: async () => {
            stop = true;
          },
        });
      }
      try {
        const [refused] = await api.workshopSubscribe([id]);
        if (refused) {
          failures.push(message(refused[1]));
          continue;
        }
      } catch (e) {
        failures.push(message(e));
        break;
      }
      done.push(id);
      each?.(id);
      if (profile) {
        this.toAdd.set(id, profile);
        this.saveToAdd();
      }
    }
    void this.addDownloaded();
    if (done.length === n) this.notify(n === 1 ? t('ws.subscribed_ok') : t(profile ? 'share.subscribed' : 'ws.subscribed_many_ok', { n }));
    else {
      const part = n > 1 ? [t('ws.subscribed_part', { c: done.length, n })] : [];
      this.notify([...part, ...failures.slice(0, 1)].join(' '), failures.length ? 'error' : 'ok');
    }
    return done;
  }

  private toAdd = new Map<number, string>(readPendingAdds());

  private saveToAdd() {
    writeText('ws-pending-add', JSON.stringify([...this.toAdd]));
  }

  private async addDownloaded() {
    if (this.toAdd.size === 0) return;
    try {
      const lib = await api.library();
      for (const [ws, profile] of [...this.toAdd]) {
        const mods = lib.filter((m) => m.workshop_id === ws && m.id);
        if (mods.length === 0 || mods.some((m) => m.pending)) continue;
        try {
          await api.add(profile, mods.map((m) => m.key));
          this.toAdd.delete(ws);
          this.saveToAdd();
          const name = this.profiles.find((p) => p.id === profile)?.name ?? '';
          this.notify(t('ws.added_auto', { m: mods[0].name, p: name }));
          if (profile === this.profileId) await this.loadView();
        } catch (e) {
          if ((await api.profiles()).some((p) => p.id === profile)) this.notify(message(e), 'error');
          else {
            this.toAdd.delete(ws);
            this.saveToAdd();
          }
        }
      }
    } catch (e) {
      this.notify(message(e), 'error');
    }
  }

  async importServer(text: string, name: string): Promise<string | null> {
    try {
      const p = await api.serverImport(text, name);
      await this.loadProfiles();
      await this.chooseProfile(p.id);
      this.tab = 'order';
      this.notify(t('share.imported', { p: p.name }));
      return null;
    } catch (e) {
      return message(e);
    }
  }

  async importProfile(text: string): Promise<boolean> {
    try {
      const r = await api.importProfile(text);
      this.profileId = r.profile.id;
      this.markUsed(r.profile.id);
      await this.loadProfiles();
      this.screen = 'profile';
      const ignored = r.ignored.length ? `${t('share.ignored', { a: r.ignored.join(' ') })} ` : '';
      if (r.missing.length) {
        this.notify(ignored + t('share.missing_many', { n: r.missing.length }), r.ignored.length ? 'error' : 'ok', undefined, {
          text: t('ws.subscribe'),
          f: () => this.subscribe(r.missing, r.profile.id),
        });
      } else {
        this.notify(ignored + t('share.imported', { p: r.profile.name }), r.ignored.length ? 'error' : 'ok');
      }
      return true;
    } catch (e) {
      this.notify(message(e), 'error');
      return false;
    }
  }

  async duplicateProfile(id: string, name: string) {
    try {
      const p = await api.duplicateProfile(id, t('profile.copy_of', { n: name }));
      this.profileId = p.id;
      this.markUsed(p.id);
      await this.loadProfiles();
      this.screen = 'profile';
      this.notify(t('profile.duplicated', { n: p.name }));
    } catch (e) {
      this.notify(message(e), 'error');
    }
  }

  openInWorkshop(id: number | null, collection: boolean) {
    this.goWorkshop = { id, collection };
    this.screen = 'workshop';
  }

  async createProfile(name: string, doImport: boolean) {
    try {
      const p = await api.createProfile(name, doImport);
      this.profileId = p.id;
      this.markUsed(p.id);
      await this.loadProfiles();
      this.screen = 'profile';
    } catch (e) {
      this.notify(message(e), 'error');
    }
  }

  async play() {
    if (!this.profileId) return;
    this.markUsed(this.profileId);
    this.starting = true;
    this.session = null;
    try {
      await api.launch(this.profileId);
      if (this.bisect?.profile === this.profileId) this.bisectPlayed = this.bisect.round;
    } catch (e) {
      this.starting = false;
      this.notify(message(e), 'error');
    }
  }

  async tryWithout(modId: string) {
    const v = this.view;
    if (!v || this.trial) return;
    this.trialOpened = false;
    this.trial = { origin: v.id, mod_id: modId, phase: { kind: 'copying', done: 0, total: 0 } };
    try {
      const pid = await api.launchWithout(v.id, modId, t('perf.without_name', { p: v.name, m: modId }));
      this.trialOpened = pid !== null;
      if (pid === null) this.trial = null;
    } catch (e) {
      this.trial = null;
      this.starting = false;
      this.notify(message(e), 'error');
    }
  }

  async receiveTrial(x: Trial) {
    if (x.phase.kind !== 'ended') {
      this.trial = x;
      if (x.phase.kind === 'playing' && (!this.session || this.session.finished)) {
        this.starting = true;
        this.session = null;
      }
      return;
    }
    this.trial = null;
    if (!this.trialOpened) return;
    this.trialOpened = false;
    if (x.phase.at === null) {
      this.notify(t('perf.trial_none'), 'error');
      return;
    }
    this.compare = { profile: x.origin, before: x.phase.baseline, after: x.phase.at };
    await this.chooseProfile(x.origin);
    this.tab = 'performance';
    this.showDetail = false;
  }

  receiveSaveCopy({ key, phase }: SaveCopyProgress) {
    const name = key.slice(key.lastIndexOf('/') + 1);
    if (phase.kind !== 'ended') {
      this.saveCopy = { name, restoring: phase.kind === 'restoring', percent: phase.total ? Math.min(100, Math.floor((phase.done / phase.total) * 100)) : 0 };
      return;
    }
    this.saveCopy = null;
    this.versionSaves++;
    if (phase.error) this.notify(t('savecopy.failed', { n: name, e: message(phase.error) }), 'error');
  }

  async openLogs() {
    try {
      await api.openFolder(await api.logsFolder());
    } catch (e) {
      this.notify(message(e), 'error');
    }
  }

  async loadSettings() {
    try {
      this.settings = await api.settingsGet();
    } catch {
      this.settings = null;
    }
  }

  async saveSettings(s: AppSettingsData): Promise<boolean> {
    try {
      await api.settingsSet(s);
      this.settings = s;
      return true;
    } catch (e) {
      this.notify(message(e), 'error');
      return false;
    }
  }

  async loadBisect() {
    try {
      this.bisect = await api.bisectOpen();
    } catch {
      this.bisect = null;
    }
  }

  async startBisect(origin: string, flaky = false) {
    const name = this.profiles.find((p) => p.id === origin)?.name ?? origin;
    try {
      this.bisect = await api.bisectStart(origin, t('bisect.profile_name', { p: name }), flaky);
      await this.loadProfiles();
      await this.chooseProfile(this.bisect.profile);
      this.tab = 'console';
    } catch (e) {
      this.notify(message(e), 'error');
    }
  }

  async answerBisect(answer: BisectAnswer) {
    if (!this.bisect) return;
    try {
      this.bisect = await api.bisectAnswer(this.bisect.profile, answer, this.bisect.round);
      await this.loadView();
    } catch (e) {
      this.notify(message(e), 'error');
    }
  }

  async undoBisect() {
    if (!this.bisect) return;
    try {
      this.bisect = await api.bisectUndo(this.bisect.profile, this.bisect.round);
      await this.loadView();
    } catch (e) {
      this.notify(message(e), 'error');
    }
  }

  async endBisect() {
    const b = this.bisect;
    if (!b) return;
    try {
      await api.bisectCancel(b.profile);
      this.bisect = null;
      await this.loadProfiles();
      await this.chooseProfile(b.origin);
    } catch (e) {
      this.notify(message(e), 'error');
    }
  }

  changeIdle(seconds: number) {
    this.steamIdle = seconds;
    api.workshopIdle(seconds).catch((e) => this.notify(message(e), 'error'));
    try {
      localStorage.setItem('steam-inactivo', String(seconds));
    } catch {
    }
  }

  async fix(a: Fix) {
    const id = this.profileId;
    if (!id) return;
    const done = (k: 'Enable' | 'Disable' | 'Win' | 'Accept') => t(`conflict.done.${k}`, { d: fixMod(a) });
    switch (a.action) {
      case 'Enable': {
        const listed = this.view?.rows.some((r) => bareId(r.id) === a.data);
        return this.run(() => api.setEnabled(id, a.data, true), done('Enable'), () => (listed ? api.setEnabled(id, a.data, false) : api.removeMany(id, [a.data])));
      }
      case 'Disable':
        return this.run(() => api.setEnabled(id, a.data, false), done('Disable'), () => api.setEnabled(id, a.data, true));
      case 'UseId':
        return this.run(() => api.changeId(id, a.data[0], a.data[1]), t('conflict.done.UseId', { d: a.data[1] }));
      case 'OpenWorkshop':
        this.openInWorkshop(a.data, false);
        return;
      case 'UpdateZb':
        this.screen = 'zb';
        return;
      case 'Win':
        return this.layoutEdit((id) => api.win(id, a.data[0], a.data[1]), done('Win'));
      case 'Accept':
        return this.layoutEdit((id) => api.accept(id, a.data), done('Accept'));
      case 'MoveToSection':
        return this.sectionAssign([a.data[0]], a.data[1] || null, true);
      case 'Keep': {
        const rivals = (this.view?.rows ?? []).filter((r) => r.enabled && a.data[1].includes(bareId(r.id))).map((r) => r.id);
        return this.run(
          () => api.setEnabledMany(id, rivals, false),
          t('conflict.done.Keep', { d: a.data[0], r: a.data[1].map((x) => `«${x}»`).join(', ') }),
          () => api.setEnabledMany(id, rivals, true),
        );
      }
      case 'RemoveCopy': {
        const ws = /^ws:(\d+)\//.exec(a.data);
        return this.run(() => (ws ? api.workshopUnsubscribe(Number(ws[1])) : api.modTrash(a.data)));
      }
    }
  }

  async setEnabledMany(ids: string[], on: boolean, success = t(on ? 'select.done_on' : 'select.done_off', { n: ids.length })) {
    const id = this.profileId;
    if (!id || ids.length === 0) return;
    await this.run(() => api.setEnabledMany(id, ids, on), success, () => api.setEnabledMany(id, ids, !on));
  }

  private async layoutEdit(f: (id: string) => Promise<Layout>, success: string): Promise<boolean> {
    const id = this.profileId;
    if (!id) return false;
    let prev: Layout;
    const ok = await this.run(
      async () => {
        prev = await f(id);
      },
      success,
      () => api.restoreLayout(id, prev),
    );
    const r = this.profiles.find((p) => p.id === id);
    if (ok && r && this.view?.id === id) r.sections = this.view.sections;
    return ok;
  }

  sectionCreate(name: string, atMod: string | null) {
    return this.layoutEdit((id) => api.sectionCreate(id, name, atMod), t('sections.done.create', { s: name.trim() }));
  }

  sectionRename(old: string, name: string) {
    return this.layoutEdit((id) => api.sectionRename(id, old, name), t('sections.done.rename'));
  }

  sectionMove(name: string, to: number) {
    return this.layoutEdit((id) => api.sectionMove(id, name, to), t('sections.done.move'));
  }

  sectionDelete(name: string) {
    return this.layoutEdit((id) => api.sectionDelete(id, name), t('sections.done.delete', { s: name }));
  }

  sectionAssign(ids: string[], name: string | null, first = false) {
    return this.layoutEdit(
      (id) => api.sectionAssign(id, ids, name, first),
      ids.length === 1
        ? t('sections.done.assign_one', { d: this.view?.rows.find((r) => r.id === ids[0])?.name ?? ids[0], s: name ?? t('sections.none') })
        : t('sections.done.assign', { n: ids.length, s: name ?? t('sections.none') }),
    );
  }

  moveMod(from: number, to: number, section: string | null, success?: string) {
    return this.layoutEdit((id) => api.moveTo(id, from, to, section), success ?? t('sections.done.move_mod'));
  }

  sectionsFromCategories() {
    const keys = ['coreRequirement', 'tweaks', 'resource', 'map', 'vehicle', 'code', 'clothes', 'ui', 'other', 'translation', 'undefined'];
    const names = Object.fromEntries(keys.map((k) => [k, t(`cat.${k}` as Key)]));
    return this.layoutEdit((id) => api.sectionsFromCategories(id, names), t('sections.done.categories'));
  }

  async sectionToggle(name: string | null) {
    const rows = this.view?.rows.filter((r) => (r.section ?? null) === name) ?? [];
    if (rows.length === 0) return;
    const on = !rows.every((r) => r.enabled);
    const changed = rows.filter((r) => r.enabled !== on).map((r) => r.id);
    const s = name ?? t('sections.none');
    await this.setEnabledMany(changed, on, t(on ? 'sections.done.toggle_on' : 'sections.done.toggle_off', { n: changed.length, s }));
  }

  proposalSection = $state<string | null>(null);

  async proposeOrder(section: string | null = null) {
    if (!this.profileId) return;
    try {
      this.proposalSection = section;
      this.proposal = await api.sort(this.profileId, false, section);
      this.tab = 'order';
    } catch (e) {
      this.notify(message(e), 'error');
    }
  }

  changeScale(e: number) {
    this.scale = Math.min(SCALE_MAX, Math.max(SCALE_MIN, e));
    applyScale(this.scale);
    try {
      localStorage.setItem('escala', String(this.scale));
    } catch {
    }
  }

  motion = $state<Motion>(readMotion(readText('motion')));
  changeMotion(m: Motion) {
    this.motion = m;
    applyMotion(m);
    writeText('motion', m);
  }
  changePalette(p: Palette) {
    this.palette = p;
    applyPalette(p);
    writeText('palette', p);
  }

  changeTheme(t: Theme) {
    this.theme = t;
    applyTheme(t);
    try {
      localStorage.setItem('tema', STORED_THEME[t]);
    } catch {
    }
  }
}

const MAX_LINES = 20_000;

const isView = (x: unknown): x is ProfileView => typeof x === 'object' && x !== null && 'rows' in x && 'findings' in x;

export const isProblem = (e: Issue) => e.severity === 'error' && !e.from_game && !e.noise;

export const bareId = (id: string) => id.trim().replace(/^\\+/, '').trim();

function readPendingAdds(): [number, string][] {
  try {
    const v = JSON.parse(readText('ws-pending-add') ?? '[]') as unknown;
    return Array.isArray(v) ? v.filter((x): x is [number, string] => Array.isArray(x) && typeof x[0] === 'number' && typeof x[1] === 'string') : [];
  } catch {
    return [];
  }
}

function readBool(k: string): boolean {
  try {
    return localStorage.getItem(k) === '1';
  } catch {
    return false;
  }
}

function savedIdle(): number {
  try {
    const v = Number(localStorage.getItem('steam-inactivo'));
    if (Number.isFinite(v) && v >= 10) return v;
  } catch {
  }
  return 60;
}

export const SCALE_MIN = 0.9;
export const SCALE_MAX = 1.5;

function savedScale(): number {
  try {
    const v = Number(localStorage.getItem('escala'));
    if (Number.isFinite(v) && v >= SCALE_MIN && v <= SCALE_MAX) return v;
  } catch {
  }
  return 1;
}

function applyScale(e: number) {
  if (inTauri) {
    import('@tauri-apps/api/webview').then((m) => m.getCurrentWebview().setZoom(e)).catch(() => {});
  } else {
    document.documentElement.style.zoom = String(e);
  }
}

function savedTheme(): Theme {
  try {
    const t = localStorage.getItem('tema');
    const found = (Object.keys(STORED_THEME) as Theme[]).find((k) => STORED_THEME[k] === t);
    if (found) return found;
  } catch {
  }
  return 'system';
}

function savedPalette(): Palette {
  const p = readText('palette');
  return (PALETTES as readonly string[]).includes(p ?? '') ? (p as Palette) : 'launcher';
}
export function applyPalette(p: Palette) {
  const r = document.documentElement;
  if (p === 'launcher') delete r.dataset.palette;
  else r.dataset.palette = p;
}
const systemDark = typeof matchMedia === 'function' ? matchMedia('(prefers-color-scheme: dark)') : null;
let followed: Theme = 'system';
function applyTheme(t: Theme) {
  followed = t;
  const r = document.documentElement;
  if (t === 'system') delete r.dataset.theme;
  else r.dataset.theme = t;
  r.dataset.mode = t === 'system' ? (systemDark?.matches ? 'dark' : 'light') : t;
}
systemDark?.addEventListener('change', () => applyTheme(followed));

export const app = new State();
if (typeof document !== 'undefined') {
  applyTheme(app.theme);
  applyPalette(app.palette);
  applyMotion(app.motion);
}
