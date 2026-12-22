<script lang="ts">
  import { t } from '../i18n.svelte';
  import { ceiling, minuteTicks, nearest, spikeBars, type Bar } from '../spike-chart';
  import type { MeterView } from '../types';

  let { spikes, seconds, format, clock, nameOf }: {
    spikes: MeterView['spikes'];
    seconds: number;
    format: (n: number, decimals?: number) => string;
    clock: (s: number) => string;
    nameOf: (id: string) => string;
  } = $props();

  const H = 150;
  const LEFT = 48;
  const RIGHT = 12;
  const TOP = 8;
  const BOTTOM = 22;
  const HALF = 4;
  let width = $state(600);
  const plot = $derived(Math.max(1, width - LEFT - RIGHT));
  const base = H - BOTTOM;
  const tall = base - TOP;

  const end = $derived(Math.max(1, seconds, ...spikes.map((s) => s.at_s)));
  const top = $derived(ceiling(Math.max(...spikes.map((s) => s.ms))));
  const bars = $derived(spikeBars(spikes, end, top));

  let chosen = $state<string | null>(null);
  const idOf = (b: Bar) => `${spikes[b.index].at_s} ${spikes[b.index].ms}`;
  const reading = $derived.by(() => {
    const i = bars.findIndex((b) => idOf(b) === chosen);
    return i >= 0 ? i : bars.reduce((m, b, k) => (b.height > bars[m].height ? k : m), 0);
  });
  const s = $derived(spikes[bars[reading].index]);
  const choose = (i: number) => (chosen = idOf(bars[i]));

  function point(e: PointerEvent) {
    const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
    choose(nearest(bars, (((e.clientX - box.left) / box.width) * width - LEFT) / plot));
  }
  function key(e: KeyboardEvent) {
    const last = bars.length - 1;
    const to = { ArrowRight: reading + 1, ArrowLeft: reading - 1, Home: 0, End: last }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    choose(Math.min(last, Math.max(0, to)));
  }

  const headline = $derived(t('perf.spike.head', { m: clock(s.at_s), f: format(s.ms) }));
  const split = $derived.by(() => {
    if (s.lua_ms === null) return t('perf.spike.unknown');
    if (s.lua_ms < 0.5) return t('perf.spike.game');
    const who = s.costs.map((c) => `${nameOf(c.name)} ${format(c.ms, c.ms < 10 ? 1 : 0)} ms`).join(', ');
    return t('perf.spike.split', { l: format(s.lua_ms), w: who ? ` (${who})` : '', g: format(Math.max(0, s.ms - s.lua_ms)) });
  });
</script>

<div class="top">
  <h2 id="spikes-title">{t('perf.spike.title')}</h2>
  <span class="key"><i class="lua"></i>Lua</span>
  <span class="key"><i class="rest"></i>{t('perf.spike.rest')}</span>
</div>
<div
  class="chart"
  role="slider"
  tabindex="0"
  aria-labelledby="spikes-title"
  aria-valuemin={1}
  aria-valuemax={bars.length}
  aria-valuenow={reading + 1}
  aria-valuetext="{headline} {split}"
  bind:clientWidth={width}
  onpointermove={point}
  onpointerdown={point}
  onkeydown={key}
>
  <svg {width} height={H} aria-hidden="true">
    {#each [0, 1, 2, 3] as k (k)}
      {@const y = base - (tall * k) / 3}
      <line x1={LEFT} x2={width} y1={y} y2={y} />
      <text x={LEFT - 8} y={y + 4} text-anchor="end">{format((top * k) / 3)}{k === 3 ? ' ms' : ''}</text>
    {/each}
    {#each minuteTicks(end) as m (m)}
      <text x={LEFT + ((m * 60) / end) * plot} y={H - 4} text-anchor="middle">{t('perf.spike.minute', { m })}</text>
    {/each}
    <rect class="hot" x={LEFT + bars[reading].x * plot - HALF * 2} y={TOP} width={HALF * 4} height={tall} />
    {#each bars as b, i (i)}
      {@const x = LEFT + b.x * plot - HALF}
      {@const h = Math.max(2, b.height * tall)}
      {@const lua = h * (b.lua ?? 0)}
      <g class="grow">
        <rect class="rest" {x} y={base - h} width={HALF * 2} height={h} rx="2" />
        {#if lua >= 1}<rect class="lua" {x} y={base - lua} width={HALF * 2} height={lua} />{/if}
      </g>
    {/each}
  </svg>
</div>
<p class="read"><b class="num">{headline}</b> {split}</p>

<style>
  .top {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 4px 16px;
  }
  h2 {
    margin-right: auto;
    font-size: var(--t-l);
  }
  .key {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--ink-2);
    font-size: var(--t-s);
  }
  .key i {
    width: 10px;
    height: 10px;
    border-radius: 2px;
  }
  .key .lua {
    background: var(--data);
  }
  .key .rest {
    background: var(--data-rest);
  }
  .chart {
    margin-top: 6px;
    overflow: hidden;
    border-radius: var(--radio);
    cursor: default;
  }
  svg {
    display: block;
  }
  line {
    stroke: var(--line);
  }
  text {
    fill: var(--ink-3);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }
  .hot {
    fill: var(--surface-3);
  }
  rect.lua {
    fill: var(--data);
  }
  rect.rest {
    fill: var(--data-rest);
  }
  .grow {
    animation: grow var(--move) var(--ease) backwards;
    transform-box: fill-box;
    transform-origin: 0 100%;
  }
  @keyframes grow {
    from {
      transform: scaleY(0);
    }
  }
  .read {
    min-height: 40px;
    margin: 0;
    padding: 6px 0 12px;
    color: var(--ink-2);
    font-size: var(--t-s);
  }
  .read b {
    color: var(--ink);
    font-weight: 600;
  }
</style>
