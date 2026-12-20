<script lang="ts">
  import { arrows } from '../keys';
  import Copy from '@lucide/svelte/icons/copy';
  import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
  import Radio from '@lucide/svelte/icons/radio';
  import FlaskConical from '@lucide/svelte/icons/flask-conical';
  import EmptyState from './EmptyState.svelte';
  import { api, message } from '../api';
  import { app } from '../state.svelte';
  import { i18n, t } from '../i18n.svelte';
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
    if (before === null || after === null || before === after) {
      comparison = null;
      return;
    }
    api.compareMeasurements(v.id, before, after).then((c) => (comparison = c), (e) => (error = message(e)));
  });

  const nf = (d = 0) => new Intl.NumberFormat(i18n.language, { maximumFractionDigits: d, minimumFractionDigits: d });
  const ms = (ns: number) => nf(ns >= 10_000_000 ? 0 : 1).format(ns / 1e6);
  const perMin = (ns: number) => nf(1).format(ns / 1e6 / Math.max(m?.played_s ?? 60, 1) * 60);
  const pct = (x: number) => `${nf(x < 0.1 ? 1 : 0).format(x * 100)} %`;
  const mb = (b: number) => `${nf(b >= 10 * 1048576 ? 0 : 1).format(b / 1048576)} MB`;
  const clock = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;
  const length = (s: number) => (s >= 60 ? t('perf.minutes', { m: Math.floor(s / 60), s: Math.floor(s % 60) }) : t('perf.seconds', { s: Math.floor(s) }));
  const when = (at: number) => new Date(at * 1000).toLocaleString(i18n.language, { dateStyle: 'short', timeStyle: 'short' });

  function name(c: ModCost | { id: string | null }) {
    if (c.id === 'game') return t('perf.game');
    return c.id ?? t('perf.unknown');
  }

  const mods = $derived(m?.mods ?? []);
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

  async function tryWithout(id: string) {
    await app.run(async () => {
      await api.launchWithout(v.id, id, t('perf.without_name', { p: v.name, m: id }));
      return undefined;
    });
  }

  function copy() {
    if (!m) return;
    const lines = [
      t('perf.copy_head', { p: v.name, m: m.precise ? t('perf.meter_zb_short') : t('perf.meter_lua_short'), t: length(m.elapsed_s) }),
      `${t('perf.fps')}: ${nf(0).format(m.summary.fps)} · ${t('perf.frame_p99')}: ${nf(0).format(m.summary.frame_ms_p99)} ms · ${t('perf.slow_frames')}: ${m.summary.slow_frames}`,
      ...mods.filter((x) => x.key).slice(0, 5).map((x, i) => `${i + 1}. ${name(x)}: ${perMin(x.ns)} ${t('perf.col.ms_min')} (${pct(x.share)})`),
    ];
    navigator.clipboard.writeText(lines.join('\n'));
    app.notify(t('perf.copied'), 'ok');
  }
</script>

{#snippet modsTable(list: ModCost[], withActions: boolean, once = false)}
  {@const errors = list.some((c) => c.errors > 0)}
  <table>
    <thead>
      <tr>
        <th class="name">{t('perf.col.mod')}</th>
        <th class="n">{once ? t('perf.col.ms_total') : t('perf.col.ms_min')}</th>
        <th class="n">{t('perf.col.share')}</th>
        <th class="n">{once ? t('perf.col.files') : t('perf.col.calls')}</th>
        <th class="n">{t('perf.col.peak')}</th>
        {#if errors}<th class="n">{t('perf.col.errors')}</th>{/if}
        {#if withActions}<th class="act"><span class="sr-only">{t('perf.try_without')}</span></th>{/if}
      </tr>
    </thead>
    <tbody>
      {#each list as c (`${c.key}|${c.id}`)}
        <tr class:dim={!c.key}>
          <td class="name"><span class:mono={!!c.key}>{name(c)}</span>{#if c.few_data && !once}<span class="few" title={t('perf.few_help')}>{t('perf.few')}</span>{/if}</td>
          <td class="n num">{once ? ms(c.ns) : perMin(c.ns)}</td>
          <td class="n num">{pct(c.share)}</td>
          <td class="n num">{nf(0).format(c.calls)}</td>
          <td class="n num">{ms(c.max_ns)} ms</td>
          {#if errors}<td class="n num">{c.errors || ''}</td>{/if}
          {#if withActions}
            <td class="act">
              {#if c.key && c.id && !live}
                <button class="btn subtle mini" aria-label={t('perf.try_without')} title={`${t('perf.try_without')}: ${t('perf.try_without_help')}`} onclick={() => tryWithout(c.id!)}><FlaskConical size={13} strokeWidth={1.75} /></button>
              {/if}
            </td>
          {/if}
        </tr>
      {/each}
    </tbody>
  </table>
{/snippet}

<div class="perf">
  {#if !m && !history.length}
    {#if v.settings.meter === null}
      <EmptyState title={t('perf.off.title')} text={t('perf.off.text')}>
        <button class="btn" onclick={() => (app.tab = 'settings')}>{t('perf.off.action')}</button>
      </EmptyState>
    {:else if error}
      <EmptyState title={t('perf.unreadable')} text={error} error />
    {:else}
      <EmptyState title={t(live ? 'perf.waiting.title' : 'perf.none.title')} text={t(live ? 'perf.waiting.text' : 'perf.none.text')} />
    {/if}
  {:else}
    <div class="bar">
      <div class="views" role="tablist" aria-label={t('perf.views')} use:arrows={'tab'}>
        {#each views as x (x)}
          <button role="tab" aria-selected={view === x} tabindex={view === x ? 0 : -1} onclick={() => (view = x)}>{t(`perf.view.${x}`)}</button>
        {/each}
      </div>
    </div>

    {#if m}
      <div class="meta">
        {#if live}<span class="live"><Radio size={13} strokeWidth={2} />{t('perf.live', { t: length(m.elapsed_s) })}</span>
        {:else}<span>{t('perf.done', { t: length(m.elapsed_s) })}</span>{/if}
        <span class="sep">·</span><span>{m.precise ? t('perf.meter_zb') : t('perf.meter_lua')}</span>
        <span class="sep">·</span><span>{t('perf.overhead', { ms: ms(m.overhead_ns) })}</span>
        <button class="btn subtle copy" onclick={copy}><Copy size={13} strokeWidth={1.75} />{t('perf.copy')}</button>
      </div>
      {#if error}
        <p class="note severity-warning"><TriangleAlert size={13} strokeWidth={2} class="inline-icon" />{t('perf.unreadable_old', { e: error })}</p>
      {/if}
      {#if m.other_list}
        <p class="note severity-warning"><TriangleAlert size={13} strokeWidth={2} class="inline-icon" />{t('perf.other_list')}</p>
      {/if}
    {/if}

    <div class="body">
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
                  <td class="pick"><input type="radio" name="before" aria-label={t('perf.before')} checked={before === h.at} onchange={() => (before = h.at)} /></td>
                  <td class="pick"><input type="radio" name="after" aria-label={t('perf.after')} checked={after === h.at} onchange={() => (after = h.at)} /></td>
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
            <table>
              <thead><tr><th class="name">{t('perf.col.mod')}</th><th class="n">{t('perf.before')}</th><th class="n">{t('perf.after')}</th><th class="n">{t('perf.col.change')}</th></tr></thead>
              <tbody>
                {#each comparison.rows as r (r.id)}
                  {@const a = r.before?.ms_per_min ?? 0}
                  {@const b = r.after?.ms_per_min ?? 0}
                  <tr>
                    <td class="name mono">{r.id === 'game' ? t('perf.game') : r.id}</td>
                    <td class="n num">{r.before ? nf(1).format(a) : '·'}</td>
                    <td class="n num">{r.after ? nf(1).format(b) : '·'}</td>
                    <td class="n num">{r.before && r.after ? `${b >= a ? '+' : '−'}${nf(1).format(Math.abs(b - a))}` : ''}</td>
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
        <dl class="figures">
          <div><dt>{t('perf.fps')}</dt><dd class="num">{nf(0).format(m.summary.fps)}</dd></div>
          <div><dt>{t('perf.frame_avg')}</dt><dd class="num">{nf(1).format(m.summary.frame_ms_avg)} ms</dd></div>
          <div><dt>{t('perf.frame_p99')}</dt><dd class="num">{nf(0).format(m.summary.frame_ms_p99)} ms</dd></div>
          <div><dt>{t('perf.slow_frames')}</dt><dd class="num">{nf(0).format(m.summary.slow_frames)}</dd></div>
          <div><dt>{t('perf.suspect')}</dt><dd class="mono">{m.summary.top ?? '·'}</dd></div>
        </dl>
        {#if !m.summary.frames}<p class="hint">{t('perf.no_frames')}</p>{/if}
        {@render modsTable(mods.filter((x) => x.key).slice(0, 5), false)}
        {#if !m.precise}<p class="hint">{t('perf.lua_limits')}</p>{/if}
      {:else if view === 'mods'}
        {@render modsTable(mods, true)}
      {:else if view === 'calls'}
        <table>
          <thead><tr><th class="name">{t('perf.col.mod')}</th><th class="name">{t('perf.col.function')}</th><th>{t('perf.col.event')}</th><th class="n">{t('perf.col.ms_min')}</th><th class="n">{t('perf.col.calls')}</th><th class="n">{t('perf.col.peak')}</th></tr></thead>
          <tbody>
            {#each m.calls.slice(0, 200) as c, i (i)}
              <tr>
                <td class="name mono">{name(c)}</td>
                <td class="name mono" title={c.call.file}>{c.call.fn ?? ''}{c.call.fn ? ' · ' : ''}{c.call.file.split('/').pop()}:{c.call.line ?? '?'}</td>
                <td class="mono">{c.call.event || '·'}</td>
                <td class="n num">{perMin(c.call.ns)}</td>
                <td class="n num">{nf(0).format(c.call.calls)}</td>
                <td class="n num">{ms(c.call.max_ns)} ms</td>
              </tr>
            {/each}
          </tbody>
        </table>
      {:else if view === 'spikes'}
        {#if !m.spikes.length}
          <p class="empty">{t('perf.spikes_none')}</p>
        {:else}
          <table>
            <thead><tr><th class="n">{t('perf.col.at')}</th><th class="n">{t('perf.col.frame')}</th><th class="name">{t('perf.col.top')}</th></tr></thead>
            <tbody>
              {#each m.spikes as s, i (i)}
                <tr><td class="n num">{clock(s.at_s)}</td><td class="n num">{nf(0).format(s.ms)} ms</td><td class="name mono">{s.top.join(', ') || '·'}</td></tr>
              {/each}
            </tbody>
          </table>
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
          {@render modsTable(m.load, false, true)}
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
            <div><dt>{t('perf.sys.heap_peak')}</dt><dd class="num">{nf(0).format(Math.max(0, ...last.jfr.heap_used_mb.map((p) => p[1])))} / {nf(0).format(last.jfr.heap_max_mb)} MB</dd></div>
            <div><dt>{t('perf.sys.gc')}</dt><dd class="num">{nf(0).format(last.jfr.gc_count)}</dd></div>
            <div><dt>{t('perf.sys.gc_pause')}</dt><dd class="num">{nf(0).format(last.jfr.gc_pause_ms_total)} ms · {t('perf.sys.gc_max', { m: nf(0).format(last.jfr.gc_pause_ms_max) })}</dd></div>
          </dl>
          {#if !last.jfr.cpu_process.length && !sys.cpu}<p class="hint">{t('perf.sys.cpu_none')}</p>{/if}
        {/if}
        {#if !sys.heap && !sys.cpuMs && !sys.zombies && !last?.jfr}<p class="empty">{t('perf.sys.none')}</p>{/if}
      {/if}
      {#if m?.before.length}<p class="hint">{t('perf.before_measured', { n: m.before.length })}</p>{/if}
    </div>
  {/if}
</div>

<style>
  .perf {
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
  th.pick,
  td.pick {
    width: 1%;
    text-align: center;
  }
  td.act {
    width: 1%;
    text-align: right;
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
  dt {
    color: var(--ink-2);
    font-size: var(--t-xs);
  }
  dd {
    margin: 2px 0 0;
    font-size: var(--t-l);
    font-weight: 600;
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
  .mini {
    height: 22px;
    padding: 0 6px;
    font-size: var(--t-xs);
  }
</style>
