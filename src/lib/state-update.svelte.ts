
import { api, inTauri, message, onUpdateStatus } from './api';
import { t } from './i18n.svelte';
import { readText, writeText } from './stored';
import { between, fetchReleases, isImportant, justUpdated, needsRefetch, starDue, type ReleaseNote, type StarState } from './update';
import type { AppSettingsData, UpdateMode, UpdateStatus } from './types';

export abstract class UpdateState {
  abstract settings: AppSettingsData | null;
  abstract saveSettings(s: AppSettingsData): Promise<boolean>;
  abstract notify(text: string, kind?: 'ok' | 'error'): void;

  updateStatus = $state<UpdateStatus | null>(null);
  updatePanel = $state(false);
  updateDismissed = $state(readText('update-dismissed'));
  whatsNew = $state<{ from: string | null; notes: ReleaseNote[] | null | undefined } | null>(null);
  star = $state<StarState>(readStar());
  private starOpen = $state(false);
  private releases: ReleaseNote[] | null = null;
  private releasesFor: string | null = null;
  private importantBetween = $state(false);
  private updateTimer: ReturnType<typeof setTimeout> | null = null;
  private sandboxUnsaved = new Set<string>();
  unsavedSandbox = $state(false);
  updateCheck = $state(readText('update-check') !== 'off');

  protected async startUpdates() {
    await onUpdateStatus((s) => this.receiveUpdate(s));
    void this.refreshUpdateStatus();
    if (this.updateCheck) this.updateTimer = setTimeout(() => void this.checkUpdate(false), inTauri ? 60_000 : 0);
    if (!this.star.firstUse) this.saveStar({ ...this.star, firstUse: Date.now() });
    if (!inTauri && new URLSearchParams(location.search).get('star')) this.star = { firstUse: 0, goodSessions: 3, lastShownFor: null, off: false };
    const seen = !inTauri && new URLSearchParams(location.search).get('updated') ? '0.6.0' : readText('seen-version');
    if (seen && justUpdated(seen, __VERSION__)) void this.showWhatsNew(seen);
    writeText('seen-version', __VERSION__);
  }

  receiveUpdate(s: UpdateStatus) {
    this.updateStatus = s;
    if (s.phase.kind === 'ready') void this.refreshUpdateStatus();
  }

  get updateOffer(): string | null {
    const s = this.updateStatus;
    if (!s?.version || s.phase.kind === 'none') return null;
    return this.updateImportant || s.version !== this.updateDismissed ? s.version : null;
  }

  get failedUpdate(): string | null {
    return this.updateStatus?.failed_install ?? null;
  }

  get updateImportant(): boolean {
    return !!this.updateStatus?.important || this.importantBetween;
  }

  get starVisible(): boolean {
    const busy = !!this.whatsNew || !!this.failedUpdate || !!this.updateOffer || this.updatePanel;
    if (this.star.off || busy) return false;
    return this.starOpen || starDue(this.star, __VERSION__, Date.now(), false);
  }

  async checkUpdate(manual: boolean) {
    if (this.updateTimer) clearTimeout(this.updateTimer);
    let failed = false;
    try {
      this.updateStatus = await api.updateCheck(manual);
      failed = this.updateStatus.phase.kind === 'failed';
      const v = this.updateStatus.version;
      if (manual && !v) this.notify(t('update.latest'));
      if (v) {
        const skipped = await this.notesBetween(__VERSION__, v);
        this.importantBetween = !!skipped?.some((r) => isImportant(r.body));
      }
    } catch (e) {
      failed = true;
      if (manual) this.notify(t('update.error', { e: message(e) }), 'error');
    }
    if (this.updateCheck) this.updateTimer = setTimeout(() => void this.checkUpdate(false), (failed ? 6 : 24) * 3_600_000);
  }

  setUpdateCheck(on: boolean) {
    this.updateCheck = on;
    writeText('update-check', on ? 'on' : 'off');
    if (!on && this.updateTimer) clearTimeout(this.updateTimer);
    if (on) void this.checkUpdate(false);
  }

  async setUpdateMode(update_mode: UpdateMode) {
    if (this.settings && (await this.saveSettings({ ...this.settings, update_mode })) && update_mode !== 'avisar') void this.checkUpdate(false);
  }

  async installUpdate() {
    try {
      await api.updateInstall();
    } catch (e) {
      this.notify(t('update.install_error', { e: message(e) }), 'error');
    }
  }

  async retryUpdate() {
    if (!this.updateStatus?.version) await this.checkUpdate(true);
    if (this.updateStatus?.version) await this.installUpdate();
  }

  async refreshUpdateStatus() {
    try {
      this.updateStatus = await api.updateStatus();
    } catch {
    }
  }

  dismissUpdate() {
    const v = this.updateStatus?.version;
    if (!v) return;
    this.updateDismissed = v;
    writeText('update-dismissed', v);
    this.updatePanel = false;
  }

  async releaseNotes(version: string): Promise<ReleaseNote[]> {
    if (!this.releases || (needsRefetch(this.releases, version) && this.releasesFor !== version)) {
      this.releases = inTauri || !__DEMO__ ? await fetchReleases() : (await import('./demo')).demoReleases;
      this.releasesFor = version;
    }
    return this.releases;
  }

  async notesBetween(from: string, to: string): Promise<ReleaseNote[] | null> {
    try {
      return between(await this.releaseNotes(to), from, to);
    } catch {
      return null;
    }
  }

  async showWhatsNew(from: string | null) {
    this.whatsNew = { from, notes: undefined };
    let notes: ReleaseNote[] | null;
    try {
      const all = await this.releaseNotes(__VERSION__);
      notes = from ? between(all, from, __VERSION__) : all.filter((r) => r.version === __VERSION__.replace(/^v/i, ''));
    } catch {
      notes = null;
    }
    if (this.whatsNew?.from === from) this.whatsNew = { from, notes };
  }

  markUnsaved(profile: string, on: boolean) {
    if (on) this.sandboxUnsaved.add(profile);
    else this.sandboxUnsaved.delete(profile);
    const any = this.sandboxUnsaved.size > 0;
    if (any !== this.unsavedSandbox) {
      this.unsavedSandbox = any;
      api.updateUnsaved(any).catch(() => {});
    }
  }

  saveStar(s: StarState) {
    this.star = s;
    writeText('star-estado', JSON.stringify(s));
  }

  starShown() {
    this.starOpen = true;
    if (this.star.lastShownFor !== __VERSION__) this.saveStar({ ...this.star, lastShownFor: __VERSION__ });
  }

  setStarOff(off: boolean) {
    if (off) this.starOpen = false;
    this.saveStar({ ...this.star, off });
  }
}

function readStar(): StarState {
  const empty: StarState = { firstUse: 0, goodSessions: 0, lastShownFor: null, off: false };
  try {
    return { ...empty, ...JSON.parse(readText('star-estado') ?? '{}') };
  } catch {
    return empty;
  }
}
