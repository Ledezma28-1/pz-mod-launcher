<script lang="ts">
  import { arrows, overflow } from '../keys';
  import Play from '@lucide/svelte/icons/play';
  import PanelRight from '@lucide/svelte/icons/panel-right';
  import ArrowUpDown from '@lucide/svelte/icons/arrow-up-down';
  import CircleX from '@lucide/svelte/icons/circle-x';
  import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
  import Check from '@lucide/svelte/icons/check';
  import LoaderCircle from '@lucide/svelte/icons/loader-circle';
  import StopButton from './StopButton.svelte';
  import { api, message } from '../api';
  import { app, isProblem, type Tab } from '../state.svelte';
  import { t } from '../i18n.svelte';
  import { blockedMods } from '../conflict-groups';

  const v = $derived(app.view!);
  const wontLoad = $derived(blockedMods(v.findings).length);

  async function sort() {
    try {
      await app.proposeOrder();
    } catch (e) {
      app.notify(message(e), 'error');
    }
  }

  const tabs: { id: Tab; key: Parameters<typeof t>[0]; short?: Parameters<typeof t>[0] }[] = [
    { id: 'order', key: 'profile.tab.order', short: 'profile.tab.order_short' },
    { id: 'conflicts', key: 'profile.tab.conflicts' },
    { id: 'maps', key: 'profile.tab.maps' },
    { id: 'export', key: 'profile.tab.export' },
    { id: 'sandbox', key: 'profile.tab.sandbox' },
    { id: 'console', key: 'profile.tab.console' },
    { id: 'performance', key: 'profile.tab.performance' },
    { id: 'settings', key: 'profile.tab.settings', short: 'profile.tab.settings_short' },
  ];

  const consoleErrors = $derived(app.errors.profile === v.id ? app.errors.list.filter(isProblem).length : 0);

  let row: HTMLDivElement | undefined = $state();
  let line = $state<{ x: number; w: number } | null>(null);
  function underline() {
    const tab = row?.querySelector<HTMLElement>('[aria-selected="true"]');
    if (tab) line = { x: tab.offsetLeft, w: tab.offsetWidth };
  }
  $effect(() => {
    void app.tab;
    underline();
  });
  $effect(() => {
    const sizes = new ResizeObserver(underline);
    for (const tab of row?.children ?? []) if (tab.matches('.tab')) sizes.observe(tab);
    return () => sizes.disconnect();
  });

  const playing = $derived(app.starting || (app.session && !app.session.finished && app.session.profile === v.id) || app.trial?.origin === v.id);
  const copying = $derived(app.trial?.origin === v.id && app.trial.phase.kind === 'copying' ? app.trial.phase : null);
</script>

<header class="header">
  <div class="row1">
    <div class="title">
      <h1>{v.name}</h1>
      <div class="summary num">
        <span>{t('profile.active', { n: v.counts.active })} <span class="dim">{t('profile.of', { n: v.rows.length })}</span></span>
        {#if v.counts.blocks > 0}
          <button class="state hit severity-blocks" onclick={() => (app.tab = 'conflicts')}>
            <CircleX size={14} strokeWidth={2} />{wontLoad ? t('profile.wont_load', { n: wontLoad }) : t('profile.block', { n: v.counts.blocks })}
          </button>
        {/if}
        {#if v.counts.warning > 0}
          <button class="state hit severity-warning" onclick={() => (app.tab = 'conflicts')}>
            <TriangleAlert size={14} strokeWidth={2} />{t('profile.warnings', { n: v.counts.warning })}
          </button>
        {/if}
        {#if v.counts.blocks === 0 && v.counts.warning === 0}
          <span class="state ok"><Check size={14} strokeWidth={2} />{t('profile.all_fine')}</span>
        {/if}
      </div>
    </div>

    <div class="actions">
      {#if app.narrow && app.hasPanel}
        <button class="btn" aria-pressed={app.showDetail} onclick={() => (app.showDetail = !app.showDetail)}>
          <PanelRight size={15} strokeWidth={1.75} />{t('detail.title')}
        </button>
      {/if}
      <button class="btn" onclick={sort} disabled={app.taken || v.rows.length === 0}>
        <ArrowUpDown size={15} strokeWidth={1.75} />{t('profile.sort')}
      </button>
      {#if copying}
        <div class="session num" role="status">
          <LoaderCircle size={15} strokeWidth={2} class="rotates" />
          <span>{t('perf.trial_copying', { n: copying.total ? Math.floor((copying.done / copying.total) * 100) : 0 })}</span>
        </div>
        <button class="btn" onclick={() => void api.trialCancel()}>{t('common.cancel')}</button>
      {:else if playing}
        <div class="session" role="status">
          {#if app.trial?.origin === v.id}
            <span class="trial" title={app.trial.mod_id}>{t('perf.trial_playing', { m: app.trial.mod_id })}</span>
          {:else if app.session && !app.session.loading}
            <span>{t('session.running')}</span>
          {:else}
            <LoaderCircle size={15} strokeWidth={2} class="rotates" />
            <span>{app.session?.loaded ? t('session.loading', { c: app.session.loaded, p: app.session.requested }) : t('session.starting')}</span>
          {/if}
        </div>
        <StopButton />
      {:else}
        <button class="btn primary play" onclick={() => app.play()}>
          <Play size={16} strokeWidth={2} fill="currentColor" />{t('profile.play')}
        </button>
      {/if}
    </div>
  </div>

  <div class="tabs" role="tablist" aria-label={t('profile.tabs')} use:arrows={'tab'} use:overflow bind:this={row}>
    {#each tabs as p (p.id)}
      <button role="tab" class="tab" id="tab-{p.id}" aria-controls="profile-panel" title={p.short ? t(p.key) : undefined} aria-label={p.short ? t(p.key) : undefined} aria-selected={app.tab === p.id} tabindex={app.tab === p.id ? 0 : -1} onclick={() => (app.tab = p.id)}>
        {t(p.short ?? p.key)}
        {#if p.id === 'console' && consoleErrors > 0}
          <span class="counter num red" title={t('console.n_errors', { n: consoleErrors })}>{consoleErrors}</span>
        {/if}
        {#if p.id === 'conflicts' && v.counts.blocks + v.counts.warning > 0}
          <span class="counter num" class:red={v.counts.blocks > 0} title={t('profile.counter', { b: v.counts.blocks, w: v.counts.warning, i: v.counts.info })}>{v.counts.blocks + v.counts.warning}<span class="sr-only"> ({t('profile.counter', { b: v.counts.blocks, w: v.counts.warning, i: v.counts.info })})</span></span>
        {/if}
      </button>
    {/each}
    {#if line}<span class="line" style:transform="translateX({line.x}px) scaleX({line.w / 100})"></span>{/if}
  </div>
</header>

<style>
  .header {
    container-type: inline-size;
    background: var(--shell);
    color: var(--shell-ink);
    border-bottom: 1px solid var(--shell-line);
    padding: 12px 16px 0;
    --ink: var(--shell-ink);
    --ink-2: var(--shell-ink-2);
    --ink-3: var(--shell-ink-2);
    --surface: var(--shell-2);
    --surface-2: var(--shell-3);
    --surface-3: var(--shell-3);
    --line-strong: var(--shell-line-strong);
    --danger: var(--shell-danger);
    --warn: var(--shell-warn);
    --ok: var(--shell-ok);
    --accent: var(--shell-accent);
  }
  .row1 {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
  }
  h1 {
    font-size: var(--t-2xl);
    line-height: 1.2;
  }
  .summary {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 14px;
    margin-top: 3px;
    color: var(--ink-2);
    font-size: var(--t-s);
  }
  .dim {
    color: var(--ink-3);
  }
  .state {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 0;
    border: 0;
    background: none;
    font-size: var(--t-s);
    font-weight: 500;
  }
  button.state {
    cursor: pointer;
  }
  button.state:hover {
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .state.ok {
    color: var(--ok);
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: none;
  }
  .play {
    height: 40px;
    padding: 0 20px;
    font-size: var(--t-l);
    font-weight: 600;
  }
  .session {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 32px;
    padding: 0 4px 0 12px;
    border: 1px solid var(--accent);
    border-radius: var(--radio);
    color: var(--accent);
    font-size: var(--t-s);
    font-weight: 500;
  }
  .trial {
    max-width: 220px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .session :global(.rotates) {
    animation: rotate 900ms linear infinite;
  }
  @keyframes rotate {
    to {
      transform: rotate(360deg);
    }
  }
  .tabs {
    position: relative;
    display: flex;
    gap: 2px;
    margin-top: 10px;
    overflow-x: auto;
    scrollbar-width: thin;
  }
  .tab {
    flex-shrink: 0;
    white-space: nowrap;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 32px;
    padding: 0 12px;
    border: 0;
    background: none;
    color: var(--ink-2);
    font-size: var(--t-s);
    font-weight: 500;
    cursor: pointer;
  }
  .tab:hover {
    color: var(--ink);
  }
  .tabs:global(.more) {
    mask-image: linear-gradient(to right, #000 calc(100% - 32px), transparent);
  }
  @container (max-width: 730px) {
    .tab {
      padding: 0 8px;
    }
  }
  @container (max-width: 664px) {
    .tabs {
      gap: 3px;
    }
    .tab {
      padding: 0 3px;
      font-size: var(--t-xs);
    }
  }
  .tab[aria-selected='true'] {
    color: var(--ink);
  }
  .line {
    position: absolute;
    bottom: 0;
    left: 0;
    width: 100px;
    height: 2px;
    background: var(--accent);
    transform-origin: 0 0;
    transition: transform var(--dur) var(--ease);
    pointer-events: none;
  }
  .counter {
    padding: 0 6px;
    border-radius: var(--radio-pill);
    background: var(--surface-3);
    color: var(--ink-2);
    font-size: var(--t-xs);
    line-height: 17px;
  }
  .counter.red {
    background: color-mix(in srgb, var(--danger) 22%, transparent);
    color: var(--danger);
  }
</style>
