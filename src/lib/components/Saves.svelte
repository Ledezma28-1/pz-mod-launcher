<script lang="ts">
  import Search from '@lucide/svelte/icons/search';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import Pin from '@lucide/svelte/icons/pin';
  import Trash2 from '@lucide/svelte/icons/trash-2';
  import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
  import Confirm from './Confirm.svelte';
  import EmptyState from './EmptyState.svelte';
  import { api, message } from '../api';
  import { app } from '../state.svelte';
  import { i18n, t } from '../i18n.svelte';
  import { ago } from '../time';
  import { size } from '../format';
  import { paintedRows } from '../painted';
  import { copyLabel, saveRows, SAVE_ROW } from '../save-rows';
  import type { PlaceView, RestoreInfo, SaveCopy, SaveInfo } from '../types';

  let places = $state.raw<PlaceView[] | null>(null);
  let error = $state<string | null>(null);
  let search = $state('');
  let open = $state.raw<Set<string> | null>(null);
  let targets = $state<Record<string, string>>({});

  async function load() {
    try {
      const v = await api.saveCopies();
      open ??= new Set(
        saveRows(v, '', new Set())
          .flatMap((r) => (r.kind === 'save' && r.save.copies.length ? [r.id] : []))
          .slice(0, 1),
      );
      places = v;
      error = null;
    } catch (e) {
      error = message(e);
    }
  }
  $effect(() => {
    void app.versionSaves;
    void load();
  });

  const rows = $derived(saveRows(places ?? [], search, open ?? new Set()));
  const kept = $derived((places ?? []).filter((p) => !p.gone));

  let list: HTMLDivElement | undefined = $state();
  let up = $state(0);
  let height = $state(700);
  let focused = $state<string | null>(null);
  const painted = $derived(paintedRows(up, height, rows.length, [rows.findIndex((r) => r.id === focused)], SAVE_ROW));

  $effect(() => {
    void search;
    if (list) list.scrollTop = 0;
    up = 0;
  });

  const PICTURES = 80;
  let thumbs = $state<Record<string, string | null>>({});
  const asked = new Set<string>();
  $effect(() => {
    for (const k of painted) {
      const r = rows[k];
      if (r.kind !== 'save' || asked.has(r.id)) continue;
      asked.add(r.id);
      api
        .saveThumb(r.id)
        .then((x) => (thumbs[r.id] = x))
        .catch(() => {});
    }
    if (asked.size <= PICTURES) return;
    const inView = new Set(painted.map((k) => rows[k].id));
    for (const id of asked) {
      if (asked.size <= PICTURES) break;
      if (inView.has(id)) continue;
      asked.delete(id);
      delete thumbs[id];
    }
  });

  function toggle(key: string) {
    const s = new Set(open);
    if (!s.delete(key)) s.add(key);
    open = s;
  }

  const playing = $derived(app.starting || (!!app.session && !app.session.finished));
  const blocked = $derived(playing || !!app.saveCopy);
  const why = $derived(playing ? t('savecopy.playing') : undefined);

  async function run(f: () => Promise<string | void>) {
    try {
      const said = await f();
      if (said) app.notify(said);
    } catch (e) {
      app.notify(message(e), 'error');
    }
    await load();
  }
  const copyNow = (s: SaveInfo) =>
    run(async () => {
      if (!(await api.saveCopyNow(s.key))) return t('savecopy.cancelled');
      open = new Set(open).add(s.key);
      return t('savecopy.done', { n: s.name });
    });
  const targetOf = (p: PlaceView) => (p.gone ? (targets[p.place] ?? 'juego') : null);
  const restore = (p: PlaceView, c: SaveCopy) =>
    run(async () => {
      const n = await api.saveCopyRestore(c.id, targetOf(p), copyLabel(c.made));
      return n === null ? t('savecopy.cancelled') : t('savecopy.restored', { n });
    });

  let info = $state<RestoreInfo | null>(null);
  let checking = false;
  async function ask(p: PlaceView, c: SaveCopy, request: () => void) {
    if (checking) return;
    checking = true;
    try {
      info = await api.saveCopyCheck(c.id, targetOf(p));
      request();
    } catch (e) {
      app.notify(message(e), 'error');
    } finally {
      checking = false;
    }
  }
  const some = (v: string[]) => (v.length > 4 ? t('savecopy.more', { m: v.slice(0, 3).join(', '), n: v.length - 3 }) : v.join(', '));
  function confirmation(s: SaveInfo): string {
    if (!info) return '';
    if (!info.enough_space) return t('savecopy.confirm_nospace');
    const out = [t(info.writes_game_folder ? 'savecopy.confirm_game' : 'savecopy.confirm', { f: info.folder ?? '', n: s.name })];
    if (info.updated.length) out.push(t('savecopy.updated', { n: info.updated.length, m: some(info.updated) }));
    if (info.missing.length) out.push(t('savecopy.missing', { n: info.missing.length, m: some(info.missing) }));
    return out.join('\n');
  }

  const date = $derived(new Intl.DateTimeFormat(i18n.language, { dateStyle: 'medium', timeStyle: 'short' }));
</script>

<section class="screen">
  <header class="head">
    <h1>{t('nav.saves')}</h1>
    {#if app.settings}
      <p class="text">
        {#if app.settings.save_copies}{t('savecopy.auto')} {t('savecopy.keep', { n: app.settings.save_copies_keep })}{:else}{t('savecopy.auto_off')}{/if}
        {t('savecopy.scope')}
        <button class="link hit" onclick={() => (app.screen = 'settings')}>{t('nav.settings')}</button>
      </p>
    {/if}
  </header>

  {#if error}
    <EmptyState title={t('savecopy.error')} text={error} error>
      <button class="btn" onclick={load}>{t('update.retry')}</button>
    </EmptyState>
  {:else if places && places.every((p) => p.saves.length === 0)}
    <EmptyState title={t('savecopy.empty')} text={t('savecopy.empty_text')} />
  {:else}
    <div class="bar">
      <label class="search">
        <Search size={14} strokeWidth={1.75} />
        <input class="field" type="search" bind:value={search} placeholder={t('savecopy.search')} aria-label={t('savecopy.search')} />
      </label>
    </div>
    <div
      class="list"
      aria-busy={!places}
      bind:this={list}
      bind:clientHeight={height}
      onscroll={() => (up = list?.scrollTop ?? 0)}
      onfocusin={(e) => (focused = (e.target as HTMLElement).closest<HTMLElement>('[data-row]')?.dataset.row ?? null)}
      onfocusout={() => (focused = null)}
    >
      {#if !places}
        {#each { length: 8 } as _, i (i)}<div class="row skeleton"><span class="thumb"></span><span class="line"></span></div>{/each}
      {:else if rows.length === 0}
        <p class="msg">{t('savecopy.no_results')}</p>
      {:else}
        <div class="all" style:height="{rows.length * SAVE_ROW}px">
          {#each painted as k (rows[k].id)}
            {@const r = rows[k]}
            <div class="row {r.kind}" data-row={r.id} style:top="{k * SAVE_ROW}px">
              {#if r.kind === 'place'}
                <h2>{r.place.gone ? t('savecopy.gone', { p: r.place.name ?? '' }) : (r.place.name ?? t('savecopy.game_folder'))}</h2>
                {#if r.place.gone}
                  <label class="target">
                    {t('savecopy.restore_in')}
                    <select class="field" value={targets[r.place.place] ?? 'juego'} onchange={(e) => (targets[r.place.place] = e.currentTarget.value)}>
                      {#each kept as p (p.place)}<option value={p.place}>{p.name ?? t('savecopy.game_folder')}</option>{/each}
                    </select>
                  </label>
                {/if}
              {:else if r.kind === 'save'}
                {@const s = r.save}
                {@const isOpen = !!open?.has(s.key)}
                <button class="toggle" disabled={s.copies.length === 0} aria-expanded={isOpen} title={t('savecopy.show', { n: s.name })} onclick={() => toggle(s.key)}>
                  <span class="chevron" class:open={isOpen}>{#if s.copies.length}<ChevronRight size={14} strokeWidth={2} />{/if}</span>
                  <span class="thumb">{#if thumbs[s.key]}<img src={thumbs[s.key]} alt="" />{/if}</span>
                  <span class="name">
                    <span class="title">{s.name}</span>
                    <span class="sub">
                      {s.mode} · {s.changed === null ? t('savecopy.deleted') : ago(s.changed)} · {s.copies.length ? t('savecopy.n', { n: s.copies.length }) : t('savecopy.none')}
                    </span>
                  </span>
                </button>
                {#if s.changed !== null}
                  <button class="btn" disabled={blocked} title={why} aria-label="{t('savecopy.now')}: {s.name}" onclick={() => copyNow(s)}>{t('savecopy.now')}</button>
                {/if}
              {:else}
                {@const c = r.copy}
                {@const when = date.format(c.made * 1000)}
                <span class="when num">{when}</span>
                {#if c.damaged}
                  <span class="damaged"><TriangleAlert size={13} strokeWidth={2} />{t('savecopy.damaged')}</span>
                {:else}
                  <span class="size num">{size(c.bytes, i18n.language)}</span>
                  <span class="mods num">{c.mods === null ? t('savecopy.mods_unknown') : t('savecopy.mods', { n: c.mods })}</span>
                  <span class="pinned">{#if c.pinned}<Pin size={13} strokeWidth={2} />{t('savecopy.pinned')}{/if}</span>
                  <button class="btn subtle" title={t('savecopy.pin_help')} aria-label="{t(c.pinned ? 'savecopy.unpin' : 'savecopy.pin')}: {when}" onclick={() => run(() => api.saveCopyPin(c.id, !c.pinned))}>{t(c.pinned ? 'savecopy.unpin' : 'savecopy.pin')}</button>
                  <Confirm text={confirmation(r.save)} yes={t('savecopy.restore')} danger={false} blocked={!info?.enough_space} onyes={() => restore(r.place, c)}>
                    {#snippet button(request)}
                      <button class="btn" disabled={blocked} title={why} aria-label="{t('savecopy.restore')}: {when}" onclick={() => ask(r.place, c, request)}>{t('savecopy.restore')}</button>
                    {/snippet}
                  </Confirm>
                {/if}
                <Confirm text={t('savecopy.delete_confirm', { n: r.save.name })} yes={t('detail.trash')} onyes={() => run(() => api.saveCopyDelete(c.id))}>
                  {#snippet button(request)}
                    <button class="btn subtle icon trash" title={t('savecopy.delete')} aria-label="{t('savecopy.delete')}: {when}" onclick={request}><Trash2 size={14} strokeWidth={1.75} /></button>
                  {/snippet}
                </Confirm>
              {/if}
            </div>
          {/each}
        </div>
      {/if}
    </div>
  {/if}
</section>

<style>
  .screen {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .head {
    padding: 14px 16px 12px;
    background: var(--surface);
    border-bottom: 1px solid var(--line);
  }
  h1 {
    font-size: var(--t-2xl);
  }
  .text {
    margin: 3px 0 0;
    color: var(--ink-2);
    font-size: var(--t-s);
  }
  .link {
    padding: 0;
    border: 0;
    background: none;
    color: var(--accent);
    font: inherit;
    text-decoration: underline;
    text-underline-offset: 2px;
    cursor: pointer;
  }
  .bar {
    padding: 8px 16px;
    border-bottom: 1px solid var(--line);
  }
  .search {
    position: relative;
    display: flex;
    max-width: 260px;
    align-items: center;
  }
  .search :global(svg) {
    position: absolute;
    left: 8px;
    color: var(--ink-3);
  }
  .search .field {
    width: 100%;
    padding-left: 28px;
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow: auto;
    background: var(--surface);
  }
  .all {
    position: relative;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 44px;
    padding: 0 16px 0 8px;
    border-bottom: 1px solid color-mix(in srgb, var(--line) 55%, transparent);
  }
  .all .row {
    position: absolute;
    right: 0;
    left: 0;
  }
  .row.place {
    padding-left: 16px;
    background: var(--surface-2);
    border-bottom-color: var(--line);
  }
  h2 {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    font-size: var(--t-m);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .target {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--ink-2);
    font-size: var(--t-s);
    white-space: nowrap;
  }
  .toggle {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 8px;
    min-width: 0;
    height: 100%;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .toggle:disabled {
    cursor: default;
  }
  .row.save:hover,
  .row.copy:hover {
    background: color-mix(in srgb, var(--surface-2) 60%, transparent);
  }
  .chevron {
    display: grid;
    flex: none;
    width: 16px;
    place-items: center;
    color: var(--ink-3);
    transition: transform var(--fast) var(--ease);
  }
  .chevron.open {
    transform: rotate(90deg);
  }
  .thumb {
    flex: none;
    width: 34px;
    height: 34px;
    overflow: hidden;
    border: 1px solid var(--line);
    border-radius: var(--radio);
    background: var(--surface-3);
  }
  .thumb img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .name {
    display: grid;
    min-width: 0;
  }
  .title,
  .sub {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title {
    font-weight: 600;
  }
  .sub {
    color: var(--ink-3);
    font-size: var(--t-xs);
  }
  .row.copy {
    padding-left: 74px;
    font-size: var(--t-s);
  }
  .when {
    flex: none;
    width: 170px;
  }
  .size,
  .mods {
    flex: none;
    color: var(--ink-2);
    white-space: nowrap;
  }
  .size {
    width: 64px;
  }
  .pinned,
  .damaged {
    display: inline-flex;
    flex: 1;
    align-items: center;
    gap: 5px;
    min-width: 0;
  }
  .pinned {
    color: var(--ink-2);
  }
  .damaged {
    color: var(--warn);
  }
  .icon {
    padding: 0 6px;
  }
  .trash {
    color: var(--ink-3);
  }
  .trash:hover,
  .trash:focus-visible {
    color: var(--danger);
  }
  .msg {
    margin: 0;
    padding: 24px 16px;
    color: var(--ink-2);
  }
  .skeleton {
    padding-left: 32px;
  }
  .line {
    width: 220px;
    height: 10px;
    border-radius: var(--radio);
    background: var(--surface-2);
  }
</style>
