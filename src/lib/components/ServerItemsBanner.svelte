<script lang="ts">
  import Download from '@lucide/svelte/icons/download';
  import { api, message } from '../api';
  import { app } from '../state.svelte';
  import { i18n, t } from '../i18n.svelte';
  import { size } from '../format';
  import { downloadPlan } from '../server-import';
  import Confirm from './Confirm.svelte';

  const items = $derived(app.serverItems!);
  const id = $derived(app.profileId!);
  let plan = $state<ReturnType<typeof downloadPlan> | null>(null);
  let asking = $state(false);

  const ask = $derived.by(() => {
    if (!plan) return '';
    const gone = plan.gone > 0 ? t('srvitems.gone', { n: plan.gone }) : '';
    if (plan.ids.length === 0) return gone;
    const s = size(plan.bytes, i18n.language);
    const q = t(plan.atLeast ? 'srvitems.ask_min' : 'srvitems.ask', { n: plan.ids.length, s });
    return gone ? `${q}\n${gone}` : q;
  });

  async function prepare(request: () => void) {
    asking = true;
    try {
      const ids = items.missing;
      plan = downloadPlan(ids, await api.workshopDetails(ids, false));
      request();
    } catch (e) {
      app.notify(message(e), 'error');
    } finally {
      asking = false;
    }
  }

  async function forget() {
    try {
      await api.serverItemsForget(id);
    } catch (e) {
      app.notify(message(e), 'error');
    }
    await app.loadServerItems();
  }
</script>

<section class="banner" aria-label={t('srvitems.title')}>
  <Download size={15} strokeWidth={2} />
  <p>
    {#if items.missing.length > 0}<strong>{t('srvitems.missing', { n: items.missing.length })}</strong>{/if}
    {#if items.downloading > 0}{t('srvitems.downloading', { n: items.downloading })}{/if}
  </p>
  <div class="actions">
    {#if items.missing.length > 0}
      <Confirm text={ask} yes={t('ws.subscribe')} danger={false} blocked={plan?.ids.length === 0} onyes={() => plan && app.subscribeServer(plan.ids)}>
        {#snippet button(request)}
          <button class="btn" disabled={asking || app.subscribing} onclick={() => prepare(request)}>{t('srvitems.subscribe')}</button>
        {/snippet}
      </Confirm>
    {/if}
    <button class="btn subtle" onclick={forget} disabled={app.subscribing} title={t('srvitems.dismiss_help')}>{t('srvitems.dismiss')}</button>
  </div>
</section>

<style>
  .banner {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 10px 16px 0;
    padding: 7px 10px;
    border: 1px solid color-mix(in srgb, var(--warn) 45%, var(--line));
    border-radius: var(--radio);
    background: var(--warn-soft);
    color: var(--ink);
    font-size: var(--t-s);
  }
  .banner > :global(svg) {
    flex: none;
    color: var(--warn);
  }
  p {
    flex: 1;
    min-width: 0;
    margin: 0;
  }
  strong {
    font-weight: 600;
  }
  .actions {
    display: flex;
    flex: none;
    gap: 4px;
  }
</style>
