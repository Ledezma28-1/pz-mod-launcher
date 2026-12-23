<script lang="ts">
  import Download from '@lucide/svelte/icons/download';
  import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
  import ShieldCheck from '@lucide/svelte/icons/shield-check';
  import Star from '@lucide/svelte/icons/star';
  import ExternalLink from '@lucide/svelte/icons/external-link';
  import { api, message } from '../api';
  import { app } from '../state.svelte';
  import { i18n, t } from '../i18n.svelte';
  import { notesFor, releaseUrl, type ReleaseNote } from '../update';

  const REPO = 'https://github.com/Ledezma28-1/pz-mod-launcher';

  const open = (url: string) => api.openUrl(url).catch((e) => app.notify(message(e), 'error'));

  let notes = $state<ReleaseNote[] | null | undefined>(undefined);
  let notesFor_ = '';
  $effect(() => {
    const v = app.updateStatus?.version;
    if (!app.updatePanel || !v || notesFor_ === v) return;
    notesFor_ = v;
    notes = undefined;
    void app.refreshUpdateStatus();
    app.notesBetween(__VERSION__, v).then((n) => (notes = n));
  });

  let unsavedAsk = $state(false);

  function install() {
    if (app.unsavedSandbox && !unsavedAsk) {
      unsavedAsk = true;
      return;
    }
    unsavedAsk = false;
    void app.installUpdate();
  }

  let retrying = $state(false);
  async function retry() {
    if (app.unsavedSandbox && !unsavedAsk) {
      unsavedAsk = true;
      return;
    }
    unsavedAsk = false;
    retrying = true;
    await app.retryUpdate();
    retrying = false;
  }

  const lang = $derived(i18n.language === 'en' ? 'en' : 'es');

  function lines(body: string): { item: boolean; text: string }[] {
    return notesFor(body, lang)
      .split('\n')
      .map((l) => l.trim())
      .filter((l) => l && !l.startsWith('<!--'))
      .map((l) => (l.startsWith('- ') || l.startsWith('* ') ? { item: true, text: l.slice(2) } : { item: false, text: l }));
  }

  let starEl = $state<HTMLElement | null>(null);
  $effect(() => {
    if (starEl) app.starShown();
  });
</script>

{#snippet noteList(list: ReleaseNote[] | null | undefined, allOpen: boolean)}
  {#if list === undefined}
    <p class="muted">{t('whatsnew.loading')}</p>
  {:else if list === null || list.length === 0}
    <p class="muted">
      {list === null ? t('update.notes_offline') : t('update.notes_none')}
      <button class="link hit" onclick={() => open(`${REPO}/releases`)}>{t('update.notes_github')}<ExternalLink size={12} strokeWidth={1.75} /></button>
    </p>
  {:else}
    {#each list as n, i (n.version)}
      <details class="version" open={allOpen || i === 0}>
        <summary><span class="mono">{n.version}</span>{#if n.date}<span class="date">{new Date(n.date).toLocaleDateString(i18n.language)}</span>{/if}</summary>
        {#if lines(n.body).length}
          <ul>
            {#each lines(n.body) as l, j (j)}
              <li class:para={!l.item}>{l.text}</li>
            {/each}
          </ul>
        {:else}
          <p class="muted"><button class="link hit" onclick={() => open(releaseUrl(n.version))}>{t('update.notes_github')}<ExternalLink size={12} strokeWidth={1.75} /></button></p>
        {/if}
      </details>
    {/each}
  {/if}
{/snippet}

{#if app.failedUpdate && !app.updatePanel}
  {@const v = app.failedUpdate}
  <section class="notice failed" aria-labelledby="failed-t">
    <div class="head">
      <TriangleAlert size={16} strokeWidth={2} />
      <h2 id="failed-t">{t('update.not_installed', { v, a: __VERSION__ })}</h2>
    </div>
    {#if unsavedAsk}<p class="warn">{t('update.panel.unsaved')}</p>{/if}
    <div class="actions">
      <button class="btn" disabled={retrying || app.updateStatus?.reason === 'game_open'} onclick={retry}>{unsavedAsk ? t('update.panel.unsaved_go') : t('update.retry')}</button>
      <button class="btn subtle" onclick={() => open(releaseUrl(v))}>{t('update.download_it')}<ExternalLink size={13} strokeWidth={1.75} /></button>
      {#if app.updateStatus?.reason === 'game_open'}<span class="muted">{t('update.panel.reason.game_open')}</span>{/if}
    </div>
  </section>
{:else if app.updatePanel && app.updateStatus?.version}
  {@const s = app.updateStatus}
  {@const important = app.updateImportant}
  {@const v = s.version!}
  {@const mode = app.settings?.update_mode ?? 'instalar'}
  <section class="notice" class:important aria-labelledby="update-t">
    <div class="head">
      {#if important}<TriangleAlert size={16} strokeWidth={2} />{:else}<Download size={16} strokeWidth={1.75} />{/if}
      <h2 id="update-t">
        {#if s.phase.kind === 'ready'}{t('update.panel.ready', { v })}
        {:else if s.phase.kind === 'downloading'}{t('update.panel.downloading', { v })}
        {:else}{t('update.panel.available', { v })}{/if}
      </h2>
      <span class="versions mono">{t('update.panel.versions', { a: __VERSION__, b: v })}</span>
    </div>
    {#if important}<p class="strong">{t('update.important')}</p>{/if}
    {#if s.phase.kind === 'downloading'}
      {@const p = s.phase.total ? Math.min(100, Math.round((s.phase.done / s.phase.total) * 100)) : null}
      <div class="bar" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow={p ?? undefined}><span style:width={p === null ? '30%' : `${p}%`}></span></div>
    {:else if s.phase.kind === 'failed'}
      <p class="muted">{t('update.panel.failed', { v })}</p>
    {:else if s.phase.kind === 'ready'}
      <p class="verified"><ShieldCheck size={14} strokeWidth={1.75} />{t('update.panel.verified')}</p>
    {/if}
    <div class="notes">{@render noteList(notes, false)}</div>
    {#if unsavedAsk}<p class="warn">{t('update.panel.unsaved')}</p>{/if}
    <div class="actions">
      {#if s.reason === 'not_appimage' || s.reason === 'dev_build'}
        <button class="btn primary" onclick={() => open(releaseUrl(v))}>{t('update.panel.download_page')}<ExternalLink size={13} strokeWidth={1.75} /></button>
        <span class="muted">{t(`update.panel.reason.${s.reason}`)}</span>
      {:else}
        <button class="btn primary" disabled={s.reason === 'game_open' || s.phase.kind === 'downloading'} onclick={install}>
          {unsavedAsk ? t('update.panel.unsaved_go') : s.phase.kind === 'ready' ? t('update.panel.install') : t('update.panel.download_install')}
        </button>
        {#if s.reason === 'game_open'}<span class="muted">{t('update.panel.reason.game_open')}</span>
        {:else if mode === 'instalar' && s.phase.kind === 'ready'}<span class="muted">{t('update.panel.auto_hint')}</span>{/if}
      {/if}
      <span class="spacer"></span>
      <button class="btn subtle" onclick={() => (app.updatePanel = false)}>{t('update.panel.later')}</button>
      {#if !important}<button class="btn subtle" onclick={() => app.dismissUpdate()}>{t('update.panel.dismiss')}</button>{/if}
    </div>
  </section>
{:else if app.whatsNew}
  {@const w = app.whatsNew}
  <section class="notice" aria-labelledby="whatsnew-t">
    <div class="head">
      <h2 id="whatsnew-t">{w.from ? t('whatsnew.title', { a: w.from, b: __VERSION__ }) : t('settings.whats_new')}</h2>
    </div>
    <div class="notes">{@render noteList(w.notes, true)}</div>
    <div class="actions">
      <button class="btn primary" onclick={() => (app.whatsNew = null)}>{t('whatsnew.ok')}</button>
    </div>
  </section>
{:else if app.starVisible}
  <section class="notice star" bind:this={starEl}>
    <Star size={16} strokeWidth={1.75} />
    <p>{t('star.text')}</p>
    <span class="spacer"></span>
    <button
      class="btn"
      onclick={() => {
        void open(REPO);
        app.setStarOff(true);
      }}>{t('star.give')}</button
    >
    <button class="btn subtle" onclick={() => app.setStarOff(true)}>{t('star.never')}</button>
  </section>
{/if}

<style>
  .notice {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 14px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radio);
    background: var(--surface);
  }
  .notice.important {
    border-color: var(--danger);
  }
  .notice.failed .head :global(svg) {
    color: var(--warn);
  }
  .notice.important .head :global(svg),
  .strong {
    color: var(--danger);
  }
  .strong {
    margin: 0;
    font-weight: 600;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .head :global(svg) {
    color: var(--accent);
    flex: none;
  }
  h2 {
    margin: 0;
    font-size: var(--t-l);
    font-weight: 600;
  }
  .versions {
    margin-left: auto;
    color: var(--ink-2);
    font-size: var(--t-s);
  }
  .bar {
    height: 4px;
    border-radius: 2px;
    background: var(--line);
    overflow: hidden;
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--accent-fill);
    transition: width var(--dur) var(--ease);
  }
  .verified {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    color: var(--ok);
    font-size: var(--t-s);
  }
  .notes {
    max-height: 260px;
    overflow: auto;
  }
  .version + .version {
    border-top: 1px solid var(--line);
  }
  summary {
    display: flex;
    gap: 10px;
    padding: 6px 0;
    cursor: pointer;
    font-weight: 600;
  }
  .date {
    color: var(--ink-2);
    font-weight: 400;
    font-size: var(--t-s);
  }
  ul {
    margin: 0 0 8px;
    padding-left: 18px;
  }
  li.para {
    margin: 0 0 4px -18px;
    list-style: none;
  }
  li {
    margin: 2px 0;
  }
  .muted {
    margin: 0;
    color: var(--ink-2);
    font-size: var(--t-s);
  }
  .warn {
    margin: 0;
    padding: 6px 10px;
    border-radius: var(--radio);
    background: var(--warn-soft);
    color: var(--warn);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .spacer {
    flex: 1;
  }
  .star {
    flex-direction: row;
    align-items: center;
  }
  .star p {
    margin: 0;
  }
  .star :global(svg) {
    color: var(--accent);
    flex: none;
  }
  .link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    border: 0;
    padding: 0;
    background: none;
    color: var(--accent);
    font: inherit;
    cursor: pointer;
  }
</style>
