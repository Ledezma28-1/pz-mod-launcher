<script module lang="ts">
  import { inTauri } from '../api';

  let topic = $state(inTauri ? '' : (new URLSearchParams(location.search).get('topic') ?? ''));
</script>

<script lang="ts">
  import { tick } from 'svelte';
  import ArrowRight from '@lucide/svelte/icons/arrow-right';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import CircleX from '@lucide/svelte/icons/circle-x';
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import Gauge from '@lucide/svelte/icons/gauge';
  import Package from '@lucide/svelte/icons/package';
  import Search from '@lucide/svelte/icons/search';
  import Share from '@lucide/svelte/icons/share';
  import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
  import Contact from './Contact.svelte';
  import HelpPiece from './HelpPiece.svelte';
  import { cut, find, FIRST, GROUPS, KEYS, PROBLEMS, TOPICS, type Go, type Topic } from '../help-topics';
  import { app } from '../state.svelte';
  import { t } from '../i18n.svelte';

  type Key = Parameters<typeof t>[0];
  const ICONS: Record<string, typeof CircleX> = { crash: CircleX, noload: Package, slow: Gauge, clash: TriangleAlert, share: Share };

  const text = (key: string) => t(`help.${key}` as Key);
  const steps = (tm: Topic) => tm.steps.map((s, i) => ({ ...s, title: text(`${tm.id}.s${i + 1}`), body: text(`${tm.id}.s${i + 1}p`) }));
  const details = (tm: Topic) => Array.from({ length: tm.details }, (_, i) => text(`${tm.id}.d${i + 1}`));
  const texts = (tm: Topic) =>
    tm.id === 'keys'
      ? KEYS.flatMap((g) => g.rows.map((r) => text(`keys.${r}`)))
      : [text(`${tm.id}.lead`), ...steps(tm).flatMap((s) => [s.title, s.body]), ...details(tm)];

  let query = $state('');
  let heading: HTMLHeadingElement | undefined = $state();
  let page: HTMLElement | undefined = $state();
  let index: HTMLElement | undefined = $state();
  const q = $derived(query.trim());
  const open = $derived(TOPICS.find((tm) => tm.id === topic));
  const hits = $derived(q ? find(q, TOPICS.map((tm) => ({ id: tm.id, title: text(`${tm.id}.t`), words: tm.words, texts: texts(tm) }))) : []);
  const title = $derived(q ? (hits.length ? t('help.results', { q }) : t('help.none')) : open ? text(`${open.id}.t`) : t('help.title'));

  function parts(s: string) {
    return s.split(/(`[^`]+`|\[[^\]\s][^\]]*\])/).map((v) =>
      v.startsWith('`') ? { kind: 'code', v: v.slice(1, -1) } : v.startsWith('[') ? { kind: 'kbd', v: v.slice(1, -1) } : { kind: 'text', v },
    );
  }

  async function show(id: string, fromPage = false) {
    topic = id;
    query = '';
    await tick();
    page?.scrollTo(0, 0);
    index?.querySelector('[aria-current]')?.scrollIntoView({ block: 'nearest' });
    if (fromPage) heading?.focus();
  }

  const canGo = (g: Go) => !g.tab || !!app.profileId;
  async function go(g: Go) {
    if (g.tab && app.profileId) {
      await app.chooseProfile(app.profileId);
      app.tab = g.tab;
    } else app.screen = g.screen;
  }
</script>

{#snippet rich(s: string)}{#each parts(s) as part, j (j)}{#if part.kind === 'code'}<code>{part.v}</code>{:else if part.kind === 'kbd'}<kbd>{part.v}</kbd>{:else}{part.v}{/if}{/each}{/snippet}
{#snippet found(s: string)}{@const [before, match, after] = cut(s, q)}{before}{#if match}<mark>{match}</mark>{/if}{after}{/snippet}

<section class="screen">
  <aside class="side">
    <nav bind:this={index} aria-label={t('help.index')}>
      <button class="topic" aria-current={!q && !open ? 'page' : undefined} onclick={() => show('')}>{t('help.title')}</button>
      {#each GROUPS as g (g.id)}
        <h2>{text(`group.${g.id}`)}</h2>
        {#each g.topics as id (id)}
          <button class="topic" aria-current={!q && topic === id ? 'page' : undefined} onclick={() => show(id)}>{text(`${id}.t`)}</button>
        {/each}
      {/each}
    </nav>
    <div class="ask">
      <p>{t('help.ask')}</p>
      <Contact />
    </div>
  </aside>

  <div class="page" bind:this={page}>
    <header>
      <h1 bind:this={heading} tabindex="-1">{title}</h1>
      <label class="find">
        <Search size={16} strokeWidth={1.75} />
        <input
          type="search"
          bind:value={query}
          placeholder={t('help.filter')}
          aria-label={t('help.filter_label')}
          onkeydown={(e) => e.key === 'Escape' && (query = '')}
        />
      </label>
    </header>

    <div role="status" class="sr-only">{q ? title : ''}</div>
    {#if q}
      {#if hits.length}
        <ul class="list">
          {#each hits as h (h.id)}
            <li>
              <button onclick={() => show(h.id, true)}>
                <span class="grow"><strong>{@render found(text(`${h.id}.t`))}</strong><span>{@render found(h.line)}</span></span>
                <ChevronRight size={16} strokeWidth={1.75} />
              </button>
            </li>
          {/each}
        </ul>
      {:else}
        <p class="lead">{t('help.no_results', { q })}</p>
      {/if}
    {:else if !open}
      <ul class="list">
        {#each PROBLEMS as id (id)}
          {@const Icon = ICONS[id]}
          <li>
            <button onclick={() => show(id, true)}>
              <span class="icon {id}"><Icon size={20} strokeWidth={1.75} /></span>
              <span class="grow"><strong>{text(`${id}.t`)}</strong><span>{text(`${id}.hint`)}</span></span>
              <ChevronRight size={16} strokeWidth={1.75} />
            </button>
          </li>
        {/each}
      </ul>
      <h2 class="first">{t('help.first')}</h2>
      <div class="links">
        {#each FIRST as id (id)}<button class="link" onclick={() => show(id, true)}>{text(`${id}.t`)}</button>{/each}
      </div>
    {:else if open.id === 'keys'}
      <div class="keys">
        {#each KEYS as g (g.id)}
          <section>
            <h2>{text(`keys.${g.id}`)}</h2>
            <dl>
              {#each g.rows as r (r)}<div><dt>{text(`keys.${r}`)}</dt><dd>{@render rich(text(`keys.${r}.k`))}</dd></div>{/each}
            </dl>
          </section>
        {/each}
      </div>
    {:else}
      <p class="lead">{text(`${open.id}.lead`)}</p>
      <svelte:element this={open.loose ? 'ul' : 'ol'} class="steps" class:loose={open.loose}>
        {#each steps(open) as s, i (`${open.id}${i}`)}
          <li>
            <h2>{s.title}</h2>
            <p>{@render rich(s.body)}</p>
            {#if s.piece}<HelpPiece piece={s.piece} />{/if}
            {#if s.go && canGo(s.go)}
              {@const g = s.go}
              <button class="btn" onclick={() => go(g)}>{t('help.go', { s: t(g.label as Key) })}<ArrowRight size={14} strokeWidth={1.75} /></button>
            {/if}
            {#if s.logs}
              <button class="btn" onclick={() => app.openLogs()}><FolderOpen size={14} strokeWidth={1.75} />{t('settings.logs_open')}</button>
            {/if}
          </li>
        {/each}
      </svelte:element>
      {#if open.details}
        {#key open.id}
          <details>
            <summary>{t('help.more')}</summary>
            {#each details(open) as d, i (i)}<p>{@render rich(d)}</p>{/each}
          </details>
        {/key}
      {/if}
      <div class="links see">
        <span>{t('help.see')}</span>
        {#each open.see as id (id)}<button class="link" onclick={() => show(id, true)}>{text(`${id}.t`)}</button>{/each}
      </div>
    {/if}
  </div>
</section>

<style>
  .screen {
    display: grid;
    grid-template-columns: clamp(200px, 21%, 236px) minmax(0, 1fr);
    height: 100%;
  }
  .side {
    display: flex;
    flex-direction: column;
    min-height: 0;
    border-right: 1px solid var(--line);
    background: var(--surface);
  }
  nav {
    flex: 1;
    min-height: 0;
    padding: 8px;
    overflow: auto;
  }
  nav h2 {
    margin: 0;
    padding: 9px 8px 2px;
    color: var(--ink-3);
    font-size: var(--t-xs);
    font-weight: 600;
  }
  .topic {
    display: block;
    width: 100%;
    min-height: 25px;
    padding: 2px 8px;
    border: 0;
    border-radius: var(--radio);
    background: none;
    color: var(--ink-2);
    font: inherit;
    font-size: var(--t-s);
    text-align: left;
    cursor: pointer;
    transition: background var(--fast) var(--ease);
  }
  .topic:hover {
    background: var(--surface-2);
    color: var(--ink);
  }
  .topic[aria-current] {
    background: var(--accent-soft);
    color: var(--ink);
    font-weight: 600;
  }
  .ask {
    display: grid;
    gap: 6px;
    padding: 10px 12px 12px;
    border-top: 1px solid var(--line);
  }
  .ask p {
    margin: 0;
    color: var(--ink-2);
    font-size: var(--t-s);
  }
  .page {
    min-width: 0;
    padding: 0 clamp(20px, 3%, 32px) 48px;
    overflow: auto;
  }
  header {
    position: sticky;
    top: 0;
    z-index: 1;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px 16px;
    padding: 14px 0 12px;
    background: var(--ground);
  }
  h1 {
    flex: 1 1 260px;
    min-width: 0;
    font-size: var(--t-2xl);
    line-height: 1.2;
    overflow-wrap: anywhere;
  }
  h1:focus {
    outline: none;
  }
  .find {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: 0 1 300px;
    height: 32px;
    padding: 0 10px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radio);
    background: var(--surface);
    color: var(--ink-3);
  }
  .find:focus-within {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .find input {
    flex: 1;
    min-width: 0;
    border: 0;
    outline: 0;
    background: none;
    color: var(--ink);
    font: inherit;
  }
  .find input::placeholder {
    color: var(--ink-3);
  }
  .list {
    max-width: 900px;
    margin: 0;
    padding: 0;
    border: 1px solid var(--line-strong);
    border-radius: var(--radio);
    background: var(--surface);
    list-style: none;
    overflow: hidden;
  }
  .list li + li {
    border-top: 1px solid var(--line);
  }
  .list button {
    display: flex;
    align-items: center;
    gap: 14px;
    width: 100%;
    padding: 12px 16px;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
    transition: background var(--fast) var(--ease);
  }
  .list button:hover {
    background: var(--surface-2);
  }
  .list button:focus-visible {
    outline-offset: -2px;
  }
  .list :global(svg) {
    flex: none;
  }
  .grow {
    display: grid;
    flex: 1;
    gap: 2px;
    min-width: 0;
  }
  .grow > span {
    color: var(--ink-2);
    font-size: var(--t-s);
  }
  .grow strong {
    font-size: var(--t-l);
    font-weight: 600;
  }
  .icon {
    display: grid;
    color: var(--ink-2);
  }
  .icon.crash {
    color: var(--danger);
  }
  .icon.clash {
    color: var(--warn);
  }
  mark {
    background: var(--warn-soft);
    color: var(--warn);
    font-weight: 600;
  }
  .first {
    margin: 26px 0 8px;
    font-size: var(--t-l);
    font-weight: 600;
  }
  .links {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 4px 20px;
  }
  .see {
    margin-top: 22px;
    color: var(--ink-2);
  }
  .link {
    padding: 2px 0;
    border: 0;
    background: none;
    color: var(--accent);
    font: inherit;
    text-decoration: underline;
    text-underline-offset: 3px;
    cursor: pointer;
  }
  .lead {
    max-width: 62ch;
    margin: 0 0 20px;
    color: var(--ink-2);
    font-size: var(--t-l);
  }
  .steps {
    display: grid;
    gap: 20px;
    max-width: 720px;
    margin: 0;
    padding: 0;
    list-style: none;
    counter-reset: step;
  }
  .steps li {
    position: relative;
    padding-left: 38px;
    counter-increment: step;
  }
  .steps li::before {
    content: counter(step);
    position: absolute;
    left: 0;
    top: 0;
    color: var(--ink-3);
    font-size: var(--t-xl);
    font-weight: 600;
    line-height: 1.15;
  }
  .steps.loose li {
    padding-left: 0;
  }
  .steps.loose li::before {
    content: none;
  }
  .steps h2 {
    margin: 0;
    font-size: var(--t-l);
    font-weight: 600;
    line-height: 1.4;
  }
  .steps p,
  details p {
    max-width: 68ch;
    margin: 0;
    color: var(--ink-2);
    line-height: 1.55;
  }
  .steps .btn {
    margin-top: 8px;
  }
  details {
    max-width: 720px;
    margin-top: 26px;
    padding-top: 12px;
    border-top: 1px solid var(--line);
  }
  summary {
    width: fit-content;
    font-weight: 600;
    cursor: pointer;
  }
  details p {
    margin-top: 8px;
  }
  .keys {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(300px, 1fr));
    gap: 24px 40px;
    max-width: 900px;
  }
  .keys h2 {
    margin: 0;
    padding-bottom: 6px;
    border-bottom: 1px solid var(--line-strong);
    font-size: var(--t-l);
    font-weight: 600;
  }
  dl {
    margin: 0;
  }
  dl div {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    min-height: 32px;
    border-bottom: 1px solid var(--line);
  }
  dt {
    color: var(--ink-2);
  }
  dd {
    margin: 0;
    white-space: nowrap;
  }
  code {
    padding: 0 3px;
    border: 1px solid var(--line);
    border-radius: 3px;
    background: var(--surface);
    overflow-wrap: anywhere;
  }
  kbd {
    display: inline-block;
    min-width: 1.8em;
    padding: 0 5px;
    border: 1px solid var(--line-strong);
    border-bottom-width: 2px;
    border-radius: 3px;
    background: var(--surface);
    color: var(--ink);
    font: inherit;
    font-size: var(--t-s);
    font-weight: 500;
    line-height: 1.5;
    text-align: center;
  }
</style>
