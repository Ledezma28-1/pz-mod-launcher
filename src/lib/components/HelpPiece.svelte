<script lang="ts">
  import CircleX from '@lucide/svelte/icons/circle-x';
  import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
  import type { Piece } from '../help-topics';
  import { i18n, t } from '../i18n.svelte';

  let { piece }: { piece: Piece } = $props();

  const COSTS: [string, number][] = [['TrueActions', 0.41], ['RVInteriorExpansion', 0.22], ['ModOptions', 0.09]];
  const ms = (n: number) => new Intl.NumberFormat(i18n.language, { minimumFractionDigits: 2 }).format(n);
  const MODS = ['Neat UI', 'Moodle Framework', 'Neat Crafting'];
  const LINES = Array.from({ length: 20 }, (_, i) => `M${i * 30 + 15} 0V150`).join('') + [15, 45, 75, 105, 135].map((y) => `M0 ${y}H600`).join('');
</script>

{#snippet bar(kind: 'blocks' | 'warns', text: string, action = '')}
  <div class="bar {kind}">
    {#if kind === 'blocks'}<CircleX size={15} strokeWidth={2} />{:else}<TriangleAlert size={15} strokeWidth={2} />{/if}
    <span class="grow">{text}</span>
    {#if action}<span class="tag">{action}</span>{/if}
  </div>
{/snippet}
{#snippet row(n: number, name: string, selected = false)}
  <div class="row" class:selected>
    <span class="n num">{n}</span><span class="grow">{name}</span>
    {#if selected && piece === 'missing'}<span class="cause"><CircleX size={14} strokeWidth={2} />{t('help.piece.missing')}</span>
    {:else if selected}<span>{t('help.piece.needs')}</span>{/if}
  </div>
{/snippet}

<div class="piece" aria-hidden="true">
  {#if piece === 'crash'}
    {@render bar('blocks', t('diag.end.java_crash'), t('diag.show'))}
  {:else if piece === 'suspect'}
    <div class="bar"><span class="mono">TrueActions</span><span class="grow why">{t('diag.reason.crash_frame')}</span><span class="tag">{t('diag.disable')}</span></div>
  {:else if piece === 'missing'}
    {@render row(4, 'Neat Crafting', true)}
  {:else if piece === 'costs'}
    {#each COSTS as [name, n] (name)}
      <div class="cost"><span class="mono">{name}</span><i style:width="{(n / COSTS[0][1]) * 100}%"></i><span class="num">{ms(n)} ms</span></div>
    {/each}
  {:else if piece === 'clash' || piece === 'warns'}
    {@render bar('warns', t('help.piece.clash'))}
  {:else if piece === 'choose'}
    <div class="bar"><span class="tag">{t('conflict.fix.Win', { d: 'Tomb’s Player Body' })}</span><span class="tag">{t('conflict.fix.Accept')}</span></div>
  {:else if piece === 'blocks'}
    {@render bar('blocks', t('help.piece.blocks'), t('conflict.fix.Enable', { d: 'Neat UI' }))}
  {:else if piece === 'threads'}
    <div class="rows">
      {#each MODS as name, i (name)}{@render row(i + 1, name, i === 2)}{/each}
      <svg width="34" height="90"><path d="M32 75H18Q14 75 14 71V19Q14 15 18 15H32" /></svg>
    </div>
  {:else if piece === 'map'}
    <svg class="map" viewBox="0 0 600 150" preserveAspectRatio="xMidYMid slice">
      <path class="lines" d={LINES} />
      <rect class="one" x="165" y="45" width="120" height="60" />
      <rect class="two" x="255" y="75" width="120" height="60" />
      <rect class="both" x="255" y="75" width="30" height="30" />
    </svg>
    {@render bar('warns', t('maps.cell_shared_one'))}
  {/if}
</div>

<style>
  .piece {
    margin-top: 10px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radio);
    background: var(--surface);
    font-size: var(--t-s);
    overflow: hidden;
    user-select: none;
  }
  .piece :global(svg) {
    flex: none;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 10px;
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .blocks,
  .warns {
    font-weight: 600;
  }
  .blocks .grow::first-letter,
  .warns .grow::first-letter {
    text-transform: uppercase;
  }
  .blocks {
    background: var(--danger-soft);
    color: var(--danger);
  }
  .warns {
    background: var(--warn-soft);
    color: var(--warn);
  }
  .why {
    color: var(--warn);
  }
  .tag {
    display: inline-flex;
    align-items: center;
    height: 24px;
    padding: 0 8px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radio);
    background: var(--surface);
    color: var(--ink);
    font-weight: 500;
    white-space: nowrap;
  }
  .rows {
    position: relative;
  }
  .rows svg {
    position: absolute;
    left: 0;
    top: 0;
    fill: none;
    stroke: var(--thread);
    stroke-width: 1.5;
  }
  .row {
    display: flex;
    align-items: center;
    height: var(--row);
    padding: 0 10px 0 34px;
    border-bottom: 1px solid var(--line);
  }
  .row:nth-last-child(1 of .row) {
    border-bottom: 0;
  }
  .row.selected {
    background: var(--accent-soft);
  }
  .n {
    width: 26px;
    color: var(--ink-3);
  }
  .cause {
    display: flex;
    align-items: center;
    gap: 5px;
    color: var(--danger);
    font-weight: 500;
  }
  .cost {
    display: grid;
    grid-template-columns: 150px minmax(0, 1fr) 60px;
    align-items: center;
    gap: 12px;
    height: var(--row);
    padding: 0 10px;
    border-bottom: 1px solid var(--line);
  }
  .cost:last-child {
    border-bottom: 0;
  }
  .cost i {
    height: 12px;
    background: var(--data);
  }
  .cost .num {
    text-align: right;
  }
  .map {
    display: block;
    width: 100%;
    height: 150px;
    background: var(--surface-2);
    stroke-width: 2;
  }
  .lines {
    fill: none;
    stroke: var(--line);
    stroke-width: 1;
  }
  .one {
    fill: color-mix(in srgb, var(--map-1) 55%, transparent);
    stroke: var(--map-1);
  }
  .two {
    fill: color-mix(in srgb, var(--map-2) 55%, transparent);
    stroke: var(--map-2);
  }
  .both {
    fill: var(--warn-soft);
    stroke: var(--warn);
    stroke-width: 3;
  }
</style>
