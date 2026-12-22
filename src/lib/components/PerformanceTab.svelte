<script lang="ts">
  import { arrows } from '../keys';
  import Copy from '@lucide/svelte/icons/copy';
  import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
  import Radio from '@lucide/svelte/icons/radio';
  import EmptyState from './EmptyState.svelte';
  import MeterChoice from './MeterChoice.svelte';
  import SpikeChart from './SpikeChart.svelte';
  import { api, message } from '../api';
  import { app } from '../state.svelte';
  import { i18n, t } from '../i18n.svelte';
  import { copyText } from '../clipboard';
  import { numberFormat } from '../numbers';
  import type { Comparison, MeasurementHeader, ModCost } from '../types';

  type View = 'summary' | 'mods' | 'calls' | 'spikes' | 'errors' | 'load' | 'memory' | 'system' | 'history';
  const views: View[] = ['summary', 'mods', 'calls', 'spikes', 'errors', 'load', 'memory', 'system', 'history'];
  const asked = new URLSearchParams(location.search).get('perf') as View | null;
  let view = $state<View>(asked && views.includes(asked) ? asked : 'summary');

  const v = $derived(app.view!);
  const live = $derived(!!app.session && !app.session.finished && app.session.profile === v.id);
  let history = $state<MeasurementHeader[]>([]);
  let error = $state<string | null>(null);
  let before = $state<number | null>(null);
  let after = $state<number | null>(null);
  let comparison = $state<Comparison | null>(null);

  const m = $derived(app.meterFor(v.id));
  const last = $derived(history[0] ?? null);

  $effect(() => {
    const id = v.id;
    void app.versionMeasurements;
    error = null;
    if (!live)
      api.profileMeter(id).then(
        (x) => {
          if (x.view) app.receiveMeter({ profile: id, view: x.view });
          error = x.unreadable;
        },
        (e) => (error = message(e)),
      );
    api.measurements(id).then(
      (x) => {
        history = x;
        if (x.length >= 2 && before === null) {
          before = x[1].at;
          after = x[0].at;
        }
      },
      () => (history = []),
    );
  });

  $effect(() => {
    if (app.compare?.profile !== v.id) return;
    view = 'history';
    before = app.compare.before ?? app.compare.after;
    after = app.compare.after;
    app.compare = null;
  });

  $effect(() => {
    if (before === null || after === null || before === after) {
      comparison = null;
      return;
    }
    api.compareMeasurements(v.id, before, after).then((c) => (comparison = c), (e) => (error = message(e)));
  });

  const nf = (d = 0) => numberFormat(i18n.language, d);
  const ms = (ns: number) => nf(ns >= 10_000_000 ? 0 : 1).format(ns / 1e6);
  const perFrame = (ns: number) => nf(2).format(ns / 1e6 / Math.max(m?.summary.frames ?? 1, 1));
  const perMin = (ns: number) => nf(1).format(ns / 1e6 / Math.max(m?.played_s ?? 60, 1) * 60);
  const pct = (x: number) => `${nf(x < 0.1 ? 1 : 0).format(x * 100)} %`;
  const change = (a: number, b: number, d: number) => `${b >= a ? '+' : '−'}${nf(d).format(Math.abs(b - a))}`;
  const mb = (b: number) => `${nf(b >= 10 * 1048576 ? 0 : 1).format(b / 1048576)} MB`;
  const clock = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;
  const length = (s: number) => (s >= 60 ? t('perf.minutes', { m: Math.floor(s / 60), s: Math.floor(s % 60) }) : t('perf.seconds', { s: Math.floor(s) }));
  const when = (at: number) => new Date(at * 1000).toLocaleString(i18n.language, { dateStyle: 'short', timeStyle: 'short' });

  function name(c: ModCost | { id: string | null }) {
    if (c.id === 'game') return t('perf.game');
    return c.id ?? t('perf.unknown');
  }

  const mods = $derived(m?.mods ?? []);
  const javaMods = $derived(live || !last?.jfr?.samples ? [] : last.jfr.java_mods);
  const spikeName = (n: string) => (n === 'game' ? t('perf.game') : n);
  const withBytes = $derived([...mods.filter((x) => x.bytes > 0)].sort((a, b) => b.bytes - a.bytes));
  const errorsByMod = $derived.by(() => {
    if (app.errors.profile !== v.id) return [];
    const counts = new Map<string, number>();
    for (const e of app.errors.list) {
      if (e.severity !== 'error' || e.from_game || e.noise) continue;
      const k = e.mod_id ?? '';
      counts.set(k, (counts.get(k) ?? 0) + e.times);
    }
    return [...counts.entries()].sort((a, b) => b[1] - a[1]);
  });
  const sys = $derived.by(() => {
    const pts = m?.system ?? [];
    const pick = (f: (p: (typeof pts)[number]) => number | null) => {
      const xs = pts.map(f).filter((x): x is number => x !== null && x !== undefined && Number.isFinite(x));
      if (!xs.length) return null;
      return { now: xs[xs.length - 1], max: Math.max(...xs), avg: xs.reduce((a, b) => a + b, 0) / xs.length };
    };
    return {
      heap: pick((p) => p.heap_mb),
      cpu: pick((p) => (p.cpu_process !== null && p.cpu_process !== undefined ? p.cpu_process * 100 : null)),
      cpuMs: pick((p) => p.cpu_ms),
      gpuMs: pick((p) => p.gpu_ms),
      zombies: pick((p) => p.zombies),
    };
  });

  const inProfile = $derived(new Set(v.rows.map((r) => r.id)));
  const canChoose = (c: ModCost) => !!c.id && inProfile.has(c.id);
  const stop = (list: ModCost[]) => (list.find((c) => c.id === app.selection && canChoose(c)) ?? list.find(canChoose))?.id;
  function rowKey(e: KeyboardEvent, c: ModCost) {
    if (e.key === 'Enter') {
      app.selection = c.id;
      if (app.narrow) app.showDetail = true;
      return;
    }
    const rows = [...(e.currentTarget as HTMLElement).closest('tbody')!.querySelectorAll<HTMLElement>('tr[data-mod]')];
    const i = rows.indexOf(e.currentTarget as HTMLElement);
    const to = e.key === 'ArrowDown' ? i + 1 : e.key === 'ArrowUp' ? i - 1 : e.key === 'Home' ? 0 : e.key === 'End' ? rows.length - 1 : -1;
    if (!rows[to]) return;
    e.preventDefault();
    app.selection = rows[to].dataset.mod!;
    rows[to].focus();
  }

  async function copy() {
    if (!m) return;
    const lines = [
      t('perf.copy_head', { p: v.name, m: m.precise ? t('perf.meter_zb_short') : t('perf.meter_lua_short'), t: length(m.elapsed_s) }),
      `${t('perf.fps')}: ${nf(0).format(m.summary.fps)} · ${t('perf.frame_p99')}: ${nf(0).format(m.summary.frame_ms_p99)} ms · ${t('perf.slow_frames', { ms: m.summary.slow_from_ms })}: ${m.summary.slow_frames}`,
      ...mods.filter((x) => x.key).slice(0, 5).map((x, i) => `${i + 1}. ${name(x)}: ${perMin(x.ns)} ${t('perf.col.ms_min')} (${pct(x.share)})`),
    ];
    if (await copyText(lines.join('\n'))) app.notify(t('perf.copied'));
    else app.notify(t('common.not_copied'), 'error');
  }
</script>

{#snippet modsTable(list: ModCost[], once = false, bars = false)}
  {@const most = Math.max(1, ...list.map((c) => c.ns))}
  {@const errors = list.some((c) => c.errors > 0)}
  {@const first = stop(list)}
  <table role="grid" class:bars aria-label={t('perf.view.mods')}>
    <thead>
      <tr>
        <th class="name">{t('perf.col.mod')}</th>
        {#if bars}<th class="bar-cell"></th>{:else}<th class="n">{once ? t('perf.col.ms_total') : t('perf.col.ms_min')}</th>{/if}
        {#if !once}<th class="n">{t('perf.col.ms_frame')}</th>{/if}
        <th class="n">{t('perf.col.share')}</th>
        {#if !bars}<th class="n wide">{once ? t('perf.col.files') : t('perf.col.calls')}</th>{/if}
        <th class="n">{t('perf.col.peak')}</th>
        {#if errors}<th class="n">{t('perf.col.errors')}</th>{/if}
      </tr>
    </thead>
    <tbody>
      {#each list as c (`${c.key}|${c.id}`)}
        {@const own = canChoose(c)}
        <tr
          class:dim={!c.key}
          class:own
          class:chosen={own && c.id === app.selection}
          data-mod={own ? c.id : undefined}
          tabindex={own ? (c.id === first ? 0 : -1) : undefined}
          aria-selected={own ? c.id === app.selection : undefined}
          onclick={own ? () => (app.selection = c.id) : undefined}
          onkeydown={own ? (e) => rowKey(e, c) : undefined}
        >
          <td class="name"><span class:mono={!!c.key}>{name(c)}</span>{#if c.few_data && !once}<span class="few" title={t('perf.few_help')}>{t('perf.few')}</span>{/if}</td>
          {#if bars}<td class="bar-cell"><span class="cost" style:transform="scaleX({c.ns / most})"></span></td>{:else}<td class="n num">{once ? ms(c.ns) : perMin(c.ns)}</td>{/if}
          {#if !once}<td class="n num">{perFrame(c.ns)}</td>{/if}
          <td class="n num">{pct(c.share)}</td>
          {#if !bars}<td class="n num wide">{nf(0).format(c.calls)}</td>{/if}
          <td class="n num">{ms(c.max_ns)} ms</td>
          {#if errors}<td class="n num">{c.errors || ''}</td>{/if}
        </tr>
      {/each}
    </tbody>
  </table>
{/snippet}

<div class="perf">
  {#if !m && !history.length}
    {#if v.settings.meter === null}
      <MeterChoice />
    {:else if error}
      <EmptyState title={t('perf.unreadable')} text={error} error />
    {:else}
      <EmptyState title={t(live ? 'perf.waiting.title' : 'perf.none.title')} text={t(live ? 'perf.waiting.text' : 'perf.none.text')} />
    {/if}
  {:else}
    <div class="bar">
      <div class="views" role="tablist" aria-label={t('perf.views')} use:arrows={'tab'}>
        {#each views as x (x)}
          <button role="tab" id="perf-tab-{x}" aria-controls="perf-panel" aria-selected={view === x} tabindex={view === x ? 0 : -1} onclick={() => (view = x)}>{t(`perf.view.${x}`)}</button>
        {/each}
      </div>
    </div>

    {#if m}
      <div class="meta">
        {#if live}<span class="live"><Radio size={13} strokeWidth={2} />{t('perf.live', { t: length(m.elapsed_s) })}</span>
        {:else}<span>{t('perf.done', { t: length(m.elapsed_s) })}</span>{/if}
        <span class="sep">·</span><span>{m.precise ? t('perf.meter_zb') : t('perf.meter_lua')}</span>
        <span class="sep wide">·</span><span class="wide">{t('perf.overhead', { ms: ms(m.overhead_ns) })}</span>
        <button class="btn subtle copy" onclick={copy}><Copy size={13} strokeWidth={1.75} />{t('perf.copy')}</button>
      </div>
      {#if error}
        <p class="note severity-warning"><TriangleAlert size={13} strokeWidth={2} class="inline-icon" />{t('perf.unreadable_old', { e: error })}</p>
      {/if}
      {#if m.other_list}
        <p class="note severity-warning"><TriangleAlert size={13} strokeWidth={2} class="inline-icon" />{t('perf.other_list')}</p>
      {/if}
    {/if}

    <div class="body" role="tabpanel" id="perf-panel" aria-labelledby="perf-tab-{view}">
      {#if view === 'history'}
        {#if !history.length}
          <p class="empty">{t('perf.history_none')}</p>
        {:else}
          <table>
            <thead>
              <tr><th class="pick">{t('perf.before')}</th><th class="pick">{t('perf.after')}</th><th class="name">{t('perf.col.when')}</th><th>{t('perf.col.meter')}</th><th class="n">{t('perf.col.length')}</th><th class="n">{t('perf.fps')}</th><th class="name">{t('perf.col.note')}</th></tr>
            </thead>
            <tbody>
              {#each history as h (h.at)}
                <tr>
                  <td class="pick"><input type="radio" name="before" aria-label={t('perf.pick', { w: t('perf.before'), d: when(h.at) })} checked={before === h.at} onchange={() => (before = h.at)} /></td>
                  <td class="pick"><input type="radio" name="after" aria-label={t('perf.pick', { w: t('perf.after'), d: when(h.at) })} checked={after === h.at} onchange={() => (after = h.at)} /></td>
                  <td class="name num">{when(h.at)}</td>
                  <td>{h.precise ? t('perf.meter_zb_short') : t('perf.meter_lua_short')}</td>
                  <td class="n num">{clock(h.played_s)}</td>
                  <td class="n num">{nf(0).format(h.fps)}</td>
                  <td class="name">{#if h.without}{t('perf.without_tag', { m: h.without })}{/if}</td>
                </tr>
              {/each}
            </tbody>
          </table>
          {#if comparison}
            <h3 class="sub">{t('perf.compare')}</h3>
            {#each comparison.warnings as w (w)}
              <p class="note severity-warning"><TriangleAlert size={13} strokeWidth={2} class="inline-icon" />{t(`perf.warn.${w}`)}</p>
            {/each}
            {#if comparison.before && comparison.after}
              {@const x = comparison.before}
              {@const y = comparison.after}
              <table class="apart">
                <thead><tr><th class="name">{t('perf.col.metric')}</th><th class="n">{t('perf.before')}</th><th class="n">{t('perf.after')}</th><th class="n">{t('perf.col.change')}</th></tr></thead>
                <tbody>
                  {#each [['perf.fps', x.fps, y.fps, 0], ['perf.frame_p99', x.frame_ms_p99, y.frame_ms_p99, 0], ['perf.slow_per_min', x.slow_per_min, y.slow_per_min, 1]] as const as [label, a, b, d] (label)}
                    <tr><td class="name">{t(label)}</td><td class="n num">{nf(d).format(a)}</td><td class="n num">{nf(d).format(b)}</td><td class="n num">{change(a, b, d)}</td></tr>
                  {/each}
                </tbody>
              </table>
            {/if}
            <table>
              <thead><tr><th class="name">{t('perf.col.ms_mod')}</th><th class="n">{t('perf.before')}</th><th class="n">{t('perf.after')}</th><th class="n">{t('perf.col.change')}</th></tr></thead>
              <tbody>
                {#each comparison.rows as r (r.id)}
                  {@const a = r.before?.ms_per_min ?? 0}
                  {@const b = r.after?.ms_per_min ?? 0}
                  <tr>
                    <td class="name mono">{r.id === 'game' ? t('perf.game') : r.id}</td>
                    <td class="n num">{r.before ? nf(1).format(a) : '·'}</td>
                    <td class="n num">{r.after ? nf(1).format(b) : '·'}</td>
                    <td class="n num">{r.before && r.after ? change(a, b, 1) : ''}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          {:else if history.length < 2}
            <p class="hint">{t('perf.compare_need_two')}</p>
          {/if}
        {/if}
      {:else if !m}
        <p class="empty">{error ? `${t('perf.unreadable')}: ${error}` : t('perf.none.text')}</p>
      {:else if view === 'summary'}
        <dl class="figures main">
          <div class="lead"><dt>{t('perf.fps')}</dt><dd class="num">{nf(0).format(m.summary.fps)}</dd></div>
          <div><dt>{t('perf.frame_avg')}</dt><dd class="num">{nf(1).format(m.summary.frame_ms_avg)} ms</dd></div>
          <div><dt>{t('perf.frame_p99')}</dt><dd class="num">{nf(0).format(m.summary.frame_ms_p99)} ms</dd></div>
          <div><dt>{t('perf.slow_frames', { ms: m.summary.slow_from_ms })}</dt><dd class="num">{nf(0).format(m.summary.slow_frames)}</dd></div>
        </dl>
        {#if !m.summary.frames}<p class="hint">{t('perf.no_frames')}</p>{/if}
        {#if m.spikes.length}
          <section class="block"><SpikeChart spikes={m.spikes} seconds={m.elapsed_s} format={(n, d = 0) => nf(d).format(n)} {clock} nameOf={spikeName} /></section>
        {:else if m.summary.frames}
          <p class="hint">{t('perf.spikes_none', { ms: m.summary.slow_from_ms })}</p>
        {/if}
        {@const top = mods.filter((x) => x.key).slice(0, 5)}
        {#if top.length}
          <section class="block"><h2>{t('perf.cost.title')}</h2></section>
          {@render modsTable(top, false, true)}
        {/if}
        {#if !m.precise}<p class="hint">{t('perf.lua_limits')}</p>{/if}
      {:else if view === 'mods'}
        {@render modsTable(mods)}
        {#if javaMods.length && last?.jfr}
          <h3 class="sub">{t('perf.java')}</h3>
          <table>
            <thead><tr><th class="name">{t('perf.col.mod')}</th><th class="n">{t('perf.col.java')}</th></tr></thead>
            <tbody>
              {#each javaMods as j (j.id)}
                <tr><td class="name mono">{j.id}</td><td class="n num">{pct(j.samples / last.jfr.samples)}</td></tr>
              {/each}
            </tbody>
          </table>
          <p class="hint">{t('perf.java_help')}</p>
        {/if}
      {:else if view === 'calls'}
        <table>
          <thead><tr><th class="mod">{t('perf.col.mod')}</th><th class="name">{t('perf.col.function')}</th><th>{t('perf.col.event')}</th><th class="n">{t('perf.col.ms_min')}</th><th class="n wide">{t('perf.col.calls')}</th><th class="n wide">{t('perf.col.peak')}</th></tr></thead>
          <tbody>
            {#each m.calls.slice(0, 200) as c, i (i)}
              <tr>
                <td class="mod mono" title={name(c)}>{name(c)}</td>
                <td class="name mono" title={c.call.file}>{c.call.fn ?? ''}{c.call.fn ? ' · ' : ''}{c.call.file.split('/').pop()}:{c.call.line ?? '?'}</td>
                <td class="mono">{c.call.event || '·'}</td>
                <td class="n num">{perMin(c.call.ns)}</td>
                <td class="n num wide">{nf(0).format(c.call.calls)}</td>
                <td class="n num wide">{ms(c.call.max_ns)} ms</td>
              </tr>
            {/each}
          </tbody>
        </table>
      {:else if view === 'spikes'}
        {#if !m.spikes.length}
          <p class="empty">{t('perf.spikes_none', { ms: m.summary.slow_from_ms })}</p>
        {:else}
          <table>
            <thead><tr><th class="n">{t('perf.col.at')}</th><th class="n">{t('perf.col.frame')}</th><th class="n">{t('perf.col.lua')}</th><th class="name">{t('perf.col.top')}</th></tr></thead>
            <tbody>
              {#each m.spikes as s, i (i)}
                <tr><td class="n num">{clock(s.at_s)}</td><td class="n num">{nf(0).format(s.ms)} ms</td><td class="n num">{s.lua_ms === null ? '·' : `${nf(0).format(s.lua_ms)} ms`}</td><td class="name">{#each s.costs as c, k (c.name)}{k ? ' · ' : ''}<span class:mono={c.name !== 'game'}>{spikeName(c.name)}</span> <span class="num">{nf(c.ms < 10 ? 1 : 0).format(c.ms)} ms</span>{:else}{s.lua_ms === null ? '·' : t('perf.spikes_game')}{/each}</td></tr>
              {/each}
            </tbody>
          </table>
          <p class="hint">{t('perf.spikes_help')}</p>
        {/if}
      {:else if view === 'errors'}
        {#if !errorsByMod.length}
          <p class="empty">{t('perf.errors_none')}</p>
        {:else}
          <table>
            <thead><tr><th class="name">{t('perf.col.mod')}</th><th class="n">{t('perf.col.errors')}</th></tr></thead>
            <tbody>
              {#each errorsByMod as [mod, n] (mod)}
                <tr><td class="name mono">{mod || t('perf.unknown')}</td><td class="n num">{n}</td></tr>
              {/each}
            </tbody>
          </table>
          <button class="btn subtle more" onclick={() => (app.tab = 'console')}>{t('perf.errors_go')}</button>
        {/if}
      {:else if view === 'load'}
        <dl class="figures">
          <div><dt>{t('perf.load_mods')}</dt><dd class="num">{last?.mods_loaded_s != null ? `${nf(0).format(last.mods_loaded_s)} s` : '·'}</dd></div>
          <div><dt>{t('perf.load_game')}</dt><dd class="num">{m.game_start_s != null ? `${nf(0).format(m.game_start_s)} s` : '·'}</dd></div>
        </dl>
        {#if m.load.length}
          {@render modsTable(m.load, true)}
        {:else}
          <p class="hint">{m.precise ? t('perf.load_empty') : t('perf.load_lua')}</p>
        {/if}
      {:else if view === 'memory'}
        {#if !m.precise}
          <p class="empty">{t('perf.memory_lua')}</p>
        {:else if !withBytes.length}
          <p class="empty">{t('perf.memory_off')}</p>
        {:else}
          <table>
            <thead><tr><th class="name">{t('perf.col.mod')}</th><th class="n">{t('perf.col.bytes')}</th><th class="n">{t('perf.col.bytes_min')}</th></tr></thead>
            <tbody>
              {#each withBytes as c (`${c.key}|${c.id}`)}
                <tr><td class="name mono">{name(c)}</td><td class="n num">{mb(c.bytes)}</td><td class="n num">{mb((c.bytes / Math.max(m.played_s, 1)) * 60)}</td></tr>
              {/each}
            </tbody>
          </table>
        {/if}
      {:else if view === 'system'}
        <table>
          <thead><tr><th class="name">{t('perf.col.metric')}</th><th class="n">{t('perf.col.now')}</th><th class="n">{t('perf.col.avg')}</th><th class="n">{t('perf.col.max')}</th></tr></thead>
          <tbody>
            {#if sys.heap}<tr><td class="name">{t('perf.sys.heap')}</td><td class="n num">{nf(0).format(sys.heap.now)} MB</td><td class="n num">{nf(0).format(sys.heap.avg)} MB</td><td class="n num">{nf(0).format(sys.heap.max)} MB</td></tr>{/if}
            {#if sys.cpu}<tr><td class="name">{t('perf.sys.cpu')}</td><td class="n num">{nf(0).format(sys.cpu.now)} %</td><td class="n num">{nf(0).format(sys.cpu.avg)} %</td><td class="n num">{nf(0).format(sys.cpu.max)} %</td></tr>{/if}
            {#if sys.cpuMs}<tr><td class="name">{t('perf.sys.cpu_ms')}</td><td class="n num">{nf(1).format(sys.cpuMs.now)} ms</td><td class="n num">{nf(1).format(sys.cpuMs.avg)} ms</td><td class="n num">{nf(1).format(sys.cpuMs.max)} ms</td></tr>{/if}
            {#if sys.gpuMs}<tr><td class="name">{t('perf.sys.gpu_ms')}</td><td class="n num">{nf(1).format(sys.gpuMs.now)} ms</td><td class="n num">{nf(1).format(sys.gpuMs.avg)} ms</td><td class="n num">{nf(1).format(sys.gpuMs.max)} ms</td></tr>{/if}
            {#if sys.zombies}<tr><td class="name">{t('perf.sys.zombies')}</td><td class="n num">{nf(0).format(sys.zombies.now)}</td><td class="n num">{nf(0).format(sys.zombies.avg)}</td><td class="n num">{nf(0).format(sys.zombies.max)}</td></tr>{/if}
          </tbody>
        </table>
        {#if last?.jfr && !live}
          <h3 class="sub">{t('perf.sys.jfr')}</h3>
          <dl class="figures">
            <div><dt>{t('perf.sys.heap_peak')}</dt><dd class="num">{nf(0).format(last.jfr.heap_peak_mb)} / {nf(0).format(last.jfr.heap_max_mb)} MB</dd></div>
            <div><dt>{t('perf.sys.gc')}</dt><dd class="num">{nf(0).format(last.jfr.gc_count)}</dd></div>
            <div><dt>{t('perf.sys.stalls')}</dt><dd class="num">{last.jfr.stall_count ? [nf(0).format(last.jfr.stall_count), t('perf.sys.gc_max', { m: nf(0).format(last.jfr.stall_ms_max) }), t('perf.sys.stalls_game', { n: nf(0).format(last.jfr.stall_game_count) })].join(' · ') : 0}</dd></div>
            <div><dt>{t('perf.sys.gc_pause')}</dt><dd class="num">{nf(0).format(last.jfr.gc_pause_ms_total)} ms · {t('perf.sys.gc_max', { m: nf(0).format(last.jfr.gc_pause_ms_max) })}</dd></div>
          </dl>
          {#if !last.jfr.has_cpu && !sys.cpu}<p class="hint">{t('perf.sys.cpu_none')}</p>{/if}
        {/if}
        {#if !sys.heap && !sys.cpuMs && !sys.zombies && !last?.jfr}<p class="empty">{t('perf.sys.none')}</p>{/if}
      {/if}
      {#if m?.before.length}<p class="hint">{t('perf.before_measured', { n: m.before.length })}</p>{/if}
    </div>
  {/if}
</div>

<style>
  .perf {
    container-type: inline-size;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--surface);
  }
  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 12px;
    padding: 6px 12px;
    border-bottom: 1px solid var(--line);
    background: var(--ground);
  }
  .views {
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
  }
  .views button {
    height: 26px;
    padding: 0 10px;
    border: 1px solid transparent;
    border-radius: var(--radio);
    background: none;
    color: var(--ink-2);
    font: inherit;
    font-size: var(--t-s);
    font-weight: 500;
    cursor: pointer;
  }
  .views button[aria-selected='true'] {
    background: var(--surface);
    border-color: var(--line);
    color: var(--ink);
  }
  @container (max-width: 640px) {
    .bar {
      padding: 6px 8px;
    }
    .views {
      flex-wrap: nowrap;
      gap: 0;
    }
    .views button {
      padding: 0 5px;
    }
    .wide {
      display: none;
    }
    th.mod,
    td.mod {
      width: 110px;
      min-width: 110px;
      max-width: 110px;
    }
  }
  .copy {
    margin-left: auto;
  }
  .meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 6px 12px;
    border-bottom: 1px solid var(--line);
    color: var(--ink-2);
    font-size: var(--t-s);
  }
  .live {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--ink);
  }
  .live :global(svg) {
    color: var(--accent);
  }
  .sep {
    color: var(--ink-3);
  }
  .note {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    padding: 6px 12px;
    border-bottom: 1px solid var(--line);
    background: var(--warn-soft);
    color: var(--warn);
    font-size: var(--t-s);
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding-bottom: 16px;
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font-size: var(--t-m);
  }
  thead th {
    position: sticky;
    top: 0;
    z-index: 1;
    height: 28px;
    padding: 0 10px;
    background: var(--surface-2);
    border-bottom: 1px solid var(--line);
    color: var(--ink-2);
    font-size: var(--t-xs);
    font-weight: 600;
    text-align: left;
    white-space: nowrap;
  }
  td {
    height: var(--row);
    padding: 0 10px;
    border-bottom: 1px solid color-mix(in srgb, var(--line) 55%, transparent);
    white-space: nowrap;
  }
  th.n,
  td.n {
    text-align: right;
  }
  td.name,
  th.name {
    width: 100%;
    min-width: 110px;
    max-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  th.mod,
  td.mod {
    width: 150px;
    min-width: 150px;
    max-width: 150px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  tr.own {
    cursor: default;
  }
  tr.own:focus-visible {
    outline-offset: -2px;
  }
  tbody tr.chosen td,
  tbody tr.chosen:hover td {
    background: var(--accent-soft);
  }
  th.pick,
  td.pick {
    width: 1%;
    text-align: center;
  }
  tr.dim td {
    color: var(--ink-2);
  }
  tbody tr:hover td {
    background: var(--surface-2);
  }
  .few {
    margin-left: 8px;
    color: var(--ink-3);
    font-size: var(--t-xs);
  }
  .figures {
    display: flex;
    flex-wrap: wrap;
    gap: 0;
    margin: 0;
    border-bottom: 1px solid var(--line);
  }
  .figures div {
    padding: 10px 16px;
    border-right: 1px solid var(--line);
  }
  .figures.main {
    align-items: flex-end;
    gap: 8px 36px;
    padding: 12px 16px 16px;
    border-bottom: 0;
  }
  .figures.main div {
    padding: 0;
    border: 0;
  }
  .main dt {
    font-size: var(--t-s);
  }
  .main dd {
    margin: 0;
    font-size: var(--t-xl);
    line-height: 1.25;
  }
  .main .lead dd {
    font-size: 34px;
    line-height: 1.05;
  }
  .block {
    padding: 14px 16px 0;
    border-top: 1px solid var(--line);
  }
  .block h2 {
    margin-bottom: 8px;
    font-size: var(--t-l);
  }
  .bars td:first-child,
  .bars th:first-child {
    padding-left: 16px;
  }
  .bars .name {
    width: 40%;
  }
  .bar-cell {
    width: 60%;
    min-width: 60px;
  }
  .cost {
    display: block;
    height: 12px;
    background: var(--data);
    transform-origin: 0 50%;
    transition: transform var(--move) var(--ease);
    animation: widen var(--move) var(--ease) backwards;
  }
  @keyframes widen {
    from {
      transform: scaleX(0);
    }
  }
  dt {
    color: var(--ink-2);
    font-size: var(--t-xs);
  }
  dd {
    margin: 2px 0 0;
    font-size: var(--t-l);
    font-weight: 600;
  }
  .apart {
    margin-bottom: 16px;
  }
  .sub {
    margin: 18px 12px 6px;
    font-size: var(--t-m);
  }
  .empty,
  .hint {
    margin: 0;
    padding: 12px;
    color: var(--ink-2);
    font-size: var(--t-s);
  }
  .empty {
    padding: 24px 12px;
  }
  .more {
    margin: 10px 12px;
  }
</style>
