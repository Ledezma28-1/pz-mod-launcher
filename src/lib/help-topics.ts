
import type { Screen, Tab } from './state.svelte';

export type Go = { screen: Screen; tab?: Tab; label: string };
export type Piece = 'crash' | 'suspect' | 'missing' | 'costs' | 'clash' | 'choose' | 'threads' | 'blocks' | 'warns' | 'map';
type Step = { piece?: Piece; go?: Go; logs?: boolean };
export type Topic = {
  id: string;
  words: string;
  steps: Step[];
  details: number;
  see: string[];
  loose?: boolean;
};

const tab = (name: Tab, label = `profile.tab.${name}`): { go: Go } => ({ go: { screen: 'profile', tab: name, label } });
const screen = (name: Screen, label = `nav.${name}`): { go: Go } => ({ go: { screen: name, label } });
const ORDER = tab('order', 'profile.tab.order_short');

export const TOPICS: Topic[] = [
  {
    id: 'crash',
    words: 'crash crashea cuelga colgado pantalla negra negro no abre error fallo java memoria culpable black screen hang freeze closes memory culprit wont start',
    steps: [{ piece: 'crash' }, { piece: 'suspect' }, tab('console')],
    details: 3,
    see: ['console', 'report'],
  },
  {
    id: 'noload',
    words: 'no aparece no sale no funciona falta requisito dependencia versión incompatible rojo missing requirement dependency not showing broken version red',
    steps: [{ piece: 'missing' }, tab('conflicts'), tab('console')],
    details: 1,
    see: ['conflicts', 'order'],
  },
  {
    id: 'slow',
    words: 'lag laguea tirones fps rendimiento stutter medidor lentitud performance slow meter freeze',
    steps: [tab('performance'), {}, { piece: 'costs' }, {}],
    details: 3,
    see: ['zb', 'order'],
  },
  {
    id: 'clash',
    words: 'conflicto pisan sobrescribe mismo archivo incompatibles gana overwrite override same file conflict wins',
    steps: [{ piece: 'clash' }, { piece: 'choose', ...tab('conflicts') }],
    details: 1,
    see: ['conflicts', 'maps'],
  },
  {
    id: 'profiles',
    words: 'carpeta crear duplicar renombrar borrar folder create duplicate rename delete',
    steps: [screen('home'), {}],
    details: 1,
    see: ['mods', 'play'],
  },
  {
    id: 'mods',
    words: 'descargar suscribirse workshop biblioteca desinstalar borrar añadir download subscribe library uninstall remove add',
    steps: [screen('workshop'), screen('library'), {}, {}],
    details: 2,
    see: ['order', 'noload'],
    loose: true,
  },
  {
    id: 'play',
    words: 'lanzar abrir empezar integridad steam launch start integrity',
    steps: [screen('home'), {}],
    details: 1,
    see: ['crash', 'slow'],
    loose: true,
  },
  {
    id: 'share',
    words: 'compartir exportar importar pzprofile amigo servidor ini share export import friend server',
    steps: [tab('export'), {}, screen('home')],
    details: 2,
    see: ['server', 'profiles'],
  },
  {
    id: 'order',
    words: 'ordenar sección hilos manual arrastrar sort section threads drag',
    steps: [ORDER, { piece: 'threads' }, {}],
    details: 2,
    see: ['conflicts', 'keys'],
  },
  {
    id: 'conflicts',
    words: 'bloquea aviso rojo ocre ciclo blocking warning red ochre cycle',
    steps: [{ piece: 'blocks' }, { piece: 'warns', ...tab('conflicts') }],
    details: 1,
    see: ['noload', 'clash'],
  },
  {
    id: 'maps',
    words: 'mapa celda casilla pueblo se pisan spawn cell square town overlap',
    steps: [{ piece: 'map', ...tab('maps') }, {}, {}],
    details: 2,
    see: ['server', 'clash'],
  },
  { id: 'zb', words: 'java parche patch', steps: [screen('zb', 'nav.zombiebuddy'), {}], details: 2, see: ['backups', 'play'] },
  { id: 'console', words: 'log console.txt lua traza debug error trace', steps: [tab('console'), {}, {}], details: 2, see: ['crash', 'report'] },
  { id: 'server', words: 'ini sandboxvars opciones preset options', steps: [tab('sandbox'), tab('export')], details: 4, see: ['maps', 'share'] },
  {
    id: 'saves',
    words: 'guardar guardado partida perdida recuperar restaurar copia backup save saves lost restore copy',
    steps: [screen('saves'), {}, screen('settings')],
    details: 2,
    see: ['crash', 'backups'],
  },
  { id: 'backups', words: 'restaurar archivos restore files', steps: [screen('install')], details: 0, see: ['saves', 'zb'] },
  { id: 'settings', words: 'ventana minimizar carpetas mantenimiento window minimize folders maintenance', steps: [{}, {}, {}, screen('settings')], details: 0, see: ['updates', 'play'], loose: true },
  { id: 'updates', words: 'versión nueva novedades new version changelog', steps: [screen('settings'), {}], details: 2, see: ['report'] },
  { id: 'keys', words: 'tecla ratón ctrl alt shortcut hotkey', steps: [], details: 0, see: [] },
  { id: 'report', words: 'reportar fallo issue github discord registro contacto bug log contact', steps: [tab('console'), { logs: true }, {}], details: 1, see: ['crash'] },
];

export const GROUPS: { id: string; topics: string[] }[] = [
  { id: 'problems', topics: ['crash', 'noload', 'slow', 'clash'] },
  { id: 'start', topics: ['profiles', 'mods', 'play', 'saves', 'share'] },
  { id: 'mods', topics: ['order', 'conflicts', 'maps', 'zb'] },
  { id: 'more', topics: ['console', 'server', 'backups', 'settings', 'updates', 'keys', 'report'] },
];

export const PROBLEMS = ['crash', 'noload', 'slow', 'clash', 'share'];
export const FIRST = ['profiles', 'mods', 'order', 'play'];

export const KEYS: { id: string; rows: string[] }[] = [
  { id: 'table', rows: ['choose', 'ends', 'move', 'toggle', 'remove', 'mark', 'range', 'rename'] },
  { id: 'map', rows: ['cell', 'pick', 'zoom', 'all', 'clear'] },
  { id: 'app', rows: ['undo'] },
];

export const fold = (s: string) => s.normalize('NFC').replace(/./gu, (c) => c.normalize('NFD')[0].toLowerCase());
const plain = (s: string) => s.replace(/[`[\]]/g, '');

export function find(query: string, topics: { id: string; title: string; words: string; texts: string[] }[]): { id: string; line: string }[] {
  const terms = fold(query).split(/\s+/).filter(Boolean);
  if (!terms.length) return [];
  const has = (s: string) => terms.every((w) => fold(s).includes(w));
  return topics
    .map((tm) => {
      const texts = tm.texts.map(plain);
      const all = [tm.title, tm.words, ...texts].join(' ');
      const score = has(tm.title) ? 3 : has(`${tm.title} ${tm.words}`) ? 2 : has(all) ? 1 : 0;
      return { id: tm.id, score, line: texts.flatMap((s) => s.split(/(?<=\.) /)).find(has) ?? texts.find(has) ?? texts[0] ?? '' };
    })
    .filter((h) => h.score)
    .sort((a, b) => b.score - a.score)
    .map(({ id, line }) => ({ id, line }));
}

export function cut(text: string, query: string): [string, string, string] {
  const typed = fold(query.trim());
  const q = [typed, ...typed.split(/\s+/)].find((w) => w && fold(text).includes(w));
  if (!q) return [text, '', ''];
  const i = fold(text).indexOf(q);
  return [text.slice(0, i), text.slice(i, i + q.length), text.slice(i + q.length)];
}
