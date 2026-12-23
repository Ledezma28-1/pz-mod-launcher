<script lang="ts">
  import FileUp from '@lucide/svelte/icons/file-up';
  import Plus from '@lucide/svelte/icons/plus';
  import { api, message } from '../api';
  import { app } from '../state.svelte';
  import { t } from '../i18n.svelte';
  import { blankUnused, isSharedProfile, MAX_INI } from '../server-import';
  import type { ServerPreview } from '../types';

  let { onclose }: { onclose: () => void } = $props();

  let text = $state('');
  let preview = $state<ServerPreview | null>(null);
  let name = $state('');
  let error = $state('');
  let busy = $state(false);
  let picker: HTMLInputElement | undefined = $state();
  let nameField: HTMLInputElement | undefined = $state();

  async function read(content: string, file?: string) {
    error = '';
    busy = true;
    try {
      if (isSharedProfile(content, file)) {
        if (await app.importProfile(content)) onclose();
        return;
      }
      preview = await api.serverPreview(content, file?.replace(/\.[^.]*$/, '') ?? null);
      text = blankUnused(content);
      name = preview.name || t('import.default_name');
      queueMicrotask(() => nameField?.select());
    } catch (e) {
      error = message(e);
    } finally {
      busy = false;
    }
  }

  async function choose(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const f = input.files?.[0];
    input.value = '';
    if (!f) return;
    const part = isSharedProfile('', f.name) ? f : f.slice(0, MAX_INI + 1);
    await read(await part.text(), f.name);
  }

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    if (busy) return;
    if (!preview) return read(text);
    busy = true;
    error = (await app.importServer(text, name.trim() || t('import.default_name'))) ?? '';
    busy = false;
    if (!error) onclose();
  }

  const facts = $derived(
    preview
      ? [
          t('import.mods', { n: preview.mods }),
          t('import.installed', { n: preview.installed }),
          t('import.maps', { n: preview.maps }),
          preview.missing_items > 0 && t('import.missing', { n: preview.missing_items }),
        ].filter(Boolean)
      : [],
  );
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<form class="import" onsubmit={submit} onkeydown={(e) => e.key === 'Escape' && onclose()} aria-label={t('share.import')}>
  <h2>{t('share.import')}</h2>
  {#if preview}
    <label for="import-name">{t('home.name_profile')}</label>
    <input id="import-name" class="field" bind:this={nameField} bind:value={name} />
    <p class="num">{facts.join(' · ')}</p>
    {#if preview.skipped > 0}<p class="warn">{t('import.skipped', { n: preview.skipped })}</p>{/if}
    <p class="note">{t('import.only_mods')}</p>
  {:else}
    <div class="pick">
      <!-- svelte-ignore a11y_autofocus -->
      <button class="btn" type="button" autofocus disabled={busy} onclick={() => picker?.click()}><FileUp size={14} strokeWidth={1.75} />{t('import.file')}</button>
      <span class="note">{t('import.hint')}</span>
    </div>
    <label for="import-text">{t('import.paste')}</label>
    <textarea id="import-text" class="field mono" rows="4" spellcheck="false" bind:value={() => text, (v) => (text = blankUnused(v))} placeholder="Mods=…&#10;WorkshopItems=…&#10;Map=…"></textarea>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <div class="actions">
    {#if preview}
      <button class="btn primary" type="submit" disabled={busy}><Plus size={14} strokeWidth={2} />{t('home.create')}</button>
    {:else}
      <button class="btn primary" type="submit" disabled={busy || !text.trim()}>{t('import.continue')}</button>
    {/if}
    <button class="btn" type="button" onclick={onclose}>{t('common.cancel')}</button>
  </div>
  <input bind:this={picker} class="hidden" type="file" accept=".pzprofile,.json,.ini" tabindex="-1" aria-hidden="true" onchange={choose} />
</form>

<style>
  .import {
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-width: 560px;
    margin-top: 12px;
  }
  .pick,
  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .actions {
    margin-top: 4px;
  }
  label,
  .note {
    color: var(--ink-2);
    font-size: var(--t-s);
  }
  h2,
  p {
    margin: 0;
  }
  h2 {
    font-size: var(--t-l);
  }
  .warn {
    color: var(--warn);
    font-size: var(--t-s);
  }
  .error {
    color: var(--danger);
    font-size: var(--t-s);
  }
  #import-name {
    width: 320px;
    max-width: 100%;
    height: 32px;
  }
  textarea {
    width: 100%;
    height: auto;
    min-height: 88px;
    padding: 6px 8px;
    resize: vertical;
  }
  .hidden {
    display: none;
  }
</style>
