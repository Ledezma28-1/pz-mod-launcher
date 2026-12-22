<script lang="ts">
  import { tick } from 'svelte';
  import Check from '@lucide/svelte/icons/check';
  import ChevronDown from '@lucide/svelte/icons/chevron-down';
  import Ellipsis from '@lucide/svelte/icons/ellipsis';
  import { pop } from '../motion';
  import { app } from '../state.svelte';
  import { t } from '../i18n.svelte';

  let {
    manual,
    toggleManual,
    newSection,
    sections,
    selected,
    assign,
    startOpen = false,
  }: {
    manual: boolean;
    toggleManual: () => void;
    newSection: () => void;
    sections: string[];
    selected: string | null;
    assign: (section: string) => void;
    startOpen?: boolean;
  } = $props();

  // svelte-ignore state_referenced_locally
  let open = $state(startOpen);
  let box: HTMLDivElement | undefined = $state();
  let button: HTMLButtonElement | undefined = $state();

  const options = () => [...(box?.querySelectorAll<HTMLButtonElement>('.option:not(:disabled)') ?? [])];

  async function toggle() {
    open = !open;
    if (!open) return;
    await tick();
    options()[0]?.focus();
  }

  function close() {
    open = false;
    button?.focus();
  }

  function pick(f: () => void) {
    close();
    f();
  }

  function keys(e: KeyboardEvent) {
    if (!open) return;
    if (e.key === 'Escape') {
      e.stopPropagation();
      close();
      return;
    }
    if (e.key === 'Tab') {
      open = false;
      return;
    }
    const items = options();
    const i = items.indexOf(document.activeElement as HTMLButtonElement);
    const n = items.length;
    const j = e.key === 'ArrowDown' ? (i + 1) % n : e.key === 'ArrowUp' ? (i - 1 + n) % n : e.key === 'Home' ? 0 : e.key === 'End' ? n - 1 : -1;
    if (j < 0) return;
    e.preventDefault();
    items[j]?.focus();
  }
</script>

<svelte:window
  onpointerdown={(e) => {
    if (open && box && !box.contains(e.target as Node)) open = false;
  }}
/>

<div class="more" role="presentation" bind:this={box} onkeydown={keys}>
  <button class="btn" aria-haspopup="menu" aria-expanded={open} bind:this={button} onclick={toggle}>
    <Ellipsis size={14} strokeWidth={1.75} />{t('order.more')}<ChevronDown size={13} strokeWidth={2} />
  </button>
  {#if open}
    <div class="menu" role="menu" aria-label={t('order.more')} in:pop out:pop>
      <button class="option" role="menuitemcheckbox" aria-checked={manual} tabindex="-1" title={t('table.manual_help')} onclick={() => pick(toggleManual)}>
        <span class="mark">{#if manual}<Check size={14} strokeWidth={2} />{/if}</span>{t('table.manual')}
      </button>
      <hr />
      <button class="option" role="menuitem" tabindex="-1" title={t('sections.new_help')} disabled={app.taken} onclick={() => pick(newSection)}>
        <span class="mark"></span>{t('sections.new')}
      </button>
      {#if sections.length === 0}
        <button class="option" role="menuitem" tabindex="-1" title={t('sections.from_categories_help')} disabled={app.taken} onclick={() => pick(() => app.sectionsFromCategories())}>
          <span class="mark"></span>{t('sections.from_categories')}
        </button>
      {:else if selected}
        <hr />
        <p class="group" id="more-move">{t('order.move_mod', { m: selected })}</p>
        <div class="list" role="group" aria-labelledby="more-move">
          {#each ['', ...sections] as s (s)}
            <button class="option" role="menuitem" tabindex="-1" disabled={app.taken} onclick={() => pick(() => assign(s))}>
              <span class="mark"></span><span class="text">{s || t('sections.none')}</span>
            </button>
          {/each}
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .more {
    position: relative;
  }
  .menu {
    position: absolute;
    top: calc(100% + 4px);
    right: 0;
    z-index: 10;
    width: 270px;
    padding: 6px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radio);
    background: var(--surface);
    box-shadow: var(--shadow-menu);
    font-size: var(--t-s);
  }
  hr {
    margin: 6px 0;
    border: 0;
    border-top: 1px solid var(--line);
  }
  .option {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    min-height: 28px;
    padding: 0 8px 0 4px;
    border: 0;
    border-radius: var(--radio);
    background: none;
    color: var(--ink);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .option:hover:not(:disabled),
  .option:focus-visible {
    background: var(--surface-2);
  }
  .option:disabled {
    color: var(--ink-3);
    cursor: default;
  }
  .mark {
    flex: none;
    display: grid;
    place-items: center;
    width: 16px;
  }
  .text,
  .group {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .group {
    margin: 0 0 4px;
    padding-left: 26px;
    color: var(--ink-2);
    font-size: var(--t-xs);
  }
  .list {
    max-height: 224px;
    overflow: auto;
  }
</style>
