<script lang="ts">
  import Bug from '@lucide/svelte/icons/bug';
  import Copy from '@lucide/svelte/icons/copy';
  import { api, message } from '../api';
  import { copyText } from '../clipboard';
  import { app } from '../state.svelte';
  import { t } from '../i18n.svelte';
  import { DISCORD, issueUrl } from '../update';

  function report() {
    const env = app.environment;
    api.openUrl(issueUrl(__VERSION__, env?.game.version ?? null, env?.zb.in_game ?? null)).catch((e) => app.notify(message(e), 'error'));
  }
  async function copy() {
    if (await copyText(DISCORD)) app.notify(t('contact.copied', { u: DISCORD }));
    else app.notify(t('common.not_copied'), 'error');
  }
</script>

<button class="btn" onclick={report}><Bug size={14} strokeWidth={1.75} />{t('help.report')}</button>
{#if DISCORD}
  <button class="btn" title={t('contact.copy')} onclick={copy}>
    <Copy size={14} strokeWidth={1.75} />Discord: <span class="mono">{DISCORD}</span>
  </button>
{/if}
