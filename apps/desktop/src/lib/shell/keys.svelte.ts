// The keys of the commands as this person has them. A command says which keys
// it usually has; only what differs from that is kept, so that a key which is
// changed in a later version still comes to those who never touched it.
import type { Command } from '$lib/extensibility/registry';
import { list, read, record, text, write } from './kept';

const KEY = 'openvision.keys';
const VERSION = 1;
const own = record(list(text(40), 4), 400);

/** The key as a command names it: `Ctrl+Shift+S`. */
export function keysOf(event: KeyboardEvent): string {
  // With Option on a Mac a digit types a sign (Option 1 is ¡): the key is the digit all the same.
  const digit = event.altKey && /^Digit\d$/.test(event.code ?? '') ? event.code.slice(5) : null;
  const key = digit ?? (event.key.length === 1 ? event.key.toUpperCase() : event.key);
  return [event.ctrlKey || event.metaKey ? 'Ctrl+' : '', event.altKey ? 'Alt+' : '', event.shiftKey ? 'Shift+' : '', key].join('');
}

const ONLY_HELD = ['Control', 'Shift', 'Alt', 'AltGraph', 'Meta', 'Dead', 'Process', 'CapsLock'];
/** Still only Ctrl, Shift or Alt is held: more is to come. */
export const unfinished = (event: KeyboardEvent): boolean => ONLY_HELD.includes(event.key);

/** Keys the picture has for its tools and its size: a command that is held may have any other letter. */
const OF_THE_PICTURE = ['V', 'D', 'M', 'P', 'F'];

/** Why a command cannot have these keys; null: it can. `held`: it lasts as long as its key. */
export function unfit(keys: string, typing: boolean, held = false): string | null {
  const parts = keys.split('+');
  const key = keys.endsWith('++') ? '+' : parts.at(-1)!;
  const modified = keys.includes('Ctrl+') || keys.includes('Alt+');
  if (key === '') return 'That is no key.';
  if (keys === 'Alt+F4') return 'Alt F4 closes the window.';
  if (['Escape', 'Enter', 'Tab', ' ', 'Backspace', 'Delete'].includes(key) && !modified) return 'That key has its meaning everywhere already.';
  if (key.startsWith('Arrow') && !modified) return 'The arrow keys move what is chosen.';
  if (/^F\d+$/.test(key) || modified) return null;
  if (typing) return 'This one works while one writes too: it needs Ctrl, Alt or a function key.';
  if (held && /^[A-Z]$/.test(keys) && !OF_THE_PICTURE.includes(keys)) return null;
  if (!keys.startsWith('Shift+')) return 'A key by itself chooses a tool of the picture: hold Ctrl, Alt or Shift with it.';
  return null;
}

export class Keys {
  #own = $state.raw<Record<string, string[]>>({});

  constructor() {
    const kept = read(KEY, VERSION);
    this.#own = own(kept) ? kept : {};
  }
  #keep(all: Record<string, string[]>): void {
    this.#own = all;
    write(KEY, VERSION, all);
  }

  of(command: Command): readonly string[] {
    return this.#own[command.id] ?? command.keys ?? [];
  }
  changed(command: Command): boolean {
    return this.#own[command.id] !== undefined;
  }
  get any(): boolean {
    return Object.keys(this.#own).length > 0;
  }

  /** Which other command has these keys. */
  holder(keys: string, all: readonly Command[], but: Command): Command | null {
    return all.find((c) => c.id !== but.id && this.of(c).includes(keys)) ?? null;
  }

  /** The command has these keys from now on, and no other has them any more. */
  set(command: Command, keys: string[], all: readonly Command[]): void {
    const next = { ...this.#own, [command.id]: keys };
    for (const other of all) {
      if (other.id === command.id) continue;
      const left = this.of(other).filter((k) => !keys.includes(k));
      if (left.length < this.of(other).length) next[other.id] = left;
    }
    if (JSON.stringify(keys) === JSON.stringify(command.keys ?? [])) delete next[command.id];
    this.#keep(next);
  }
  /** Its usual keys again; another that has got one of them meanwhile gives it back. */
  usual(command: Command, all: readonly Command[]): void {
    this.set(command, command.keys ?? [], all);
  }
  usualForAll(): void {
    this.#keep({});
  }
}

/** As it stands in a menu: `Ctrl ⇧ S`. */
export const shown = (keys: string): string => {
  const plus = keys.endsWith('++');
  return (plus ? keys.slice(0, -1) : keys)
    .split('+')
    .filter(Boolean)
    .concat(plus ? ['+'] : [])
    .map((k) => ({ Shift: '⇧', ArrowLeft: '←', ArrowRight: '→', ArrowUp: '↑', ArrowDown: '↓', PageUp: 'Page ↑', PageDown: 'Page ↓' })[k] ?? k)
    .join(' ');
};
