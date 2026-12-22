<script lang="ts">
  import { api } from '../api';
  import { app } from '../state.svelte';
  import { t } from '../i18n.svelte';
  import type { MeterKind } from '../types';

  const v = $derived(app.view!);
  const options = $derived(v.settings.meter_options ?? []);
  let picked = $state<MeterKind | null>(null);
  const kind = $derived(picked ?? options.find((o) => !o.unavailable)?.kind ?? null);

  function turnOn(e: SubmitEvent) {
    e.preventDefault();
    if (kind) void app.run(() => api.settings(v.id, { ...v.settings, meter: kind }), t('perf.off.done'));
  }
</script>

<form onsubmit={turnOn}>
  <h2 id="meter-title">{t('perf.off.title')}</h2>
  <p>{t('perf.off.text')}</p>
  <div class="options" role="radiogroup" aria-labelledby="meter-title">
    {#each options as o (o.kind)}
      {@const why = o.unavailable}
      <label class:unavailable={!!why}>
        <input type="radio" name="meter" value={o.kind} checked={kind === o.kind} disabled={!!why} onchange={() => (picked = o.kind)} />
        <strong>{t(`settings.meter.${o.kind}`)}</strong>
        <span>
          {t(o.kind === 'lua' ? 'perf.off.lua' : 'perf.off.zb')}
          {#if why}<em>{t('perf.off.cannot', { w: t(`settings.meter_why.${why.kind}`, { v: why.kind === 'other_channel' ? why.installed : '' }) })}</em>{/if}
        </span>
      </label>
    {/each}
  </div>
  <button class="btn primary big" type="submit" disabled={!kind || app.taken}>{t('perf.off.action')}</button>
</form>

<style>
  form {
    display: grid;
    justify-items: start;
    gap: 14px;
    width: min(64ch, 100%);
    margin: 10vh auto 24px;
    padding: 0 24px;
  }
  h2 {
    font-size: var(--t-xl);
  }
  p {
    margin: -6px 0 0;
    color: var(--ink-2);
    line-height: 1.55;
  }
  .options {
    width: 100%;
    border: 1px solid var(--line-strong);
    border-radius: var(--radio);
    overflow: hidden;
  }
  label {
    display: grid;
    grid-template-columns: 20px 1fr;
    gap: 0 8px;
    padding: 10px 12px;
    border-bottom: 1px solid var(--line);
    cursor: pointer;
    transition: background var(--fast) var(--ease);
  }
  label:last-child {
    border-bottom: 0;
  }
  label:has(:checked) {
    background: var(--accent-soft);
  }
  label:has(:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .unavailable {
    cursor: default;
  }
  .unavailable strong {
    color: var(--ink-3);
  }
  input {
    margin: 3px 0 0;
    accent-color: var(--accent);
  }
  strong {
    font-weight: 600;
  }
  label span {
    grid-column: 2;
    color: var(--ink-2);
    font-size: var(--t-s);
  }
  em {
    display: block;
    color: var(--warn);
    font-style: normal;
  }
</style>
