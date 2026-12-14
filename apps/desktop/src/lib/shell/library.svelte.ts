// What this person likes of the node library: kept for every project. What was
// added last is found again without a search; what is a favourite stands first.
import { flag, list, read, record, soon, sound, text, write } from './kept';

interface Liking {
  favourites: string[];
  recent: string[];
  /** Groups that were opened or folded by hand. */
  open: Record<string, boolean>;
}
const KEY = 'openvision.library';
const VERSION = 1;
const RECENT = 6;
const names = list(text(300), 300);

export class LibraryModel {
  favourites = $state.raw<string[]>([]);
  recent = $state.raw<string[]>([]);
  open = $state.raw<Record<string, boolean>>({});

  constructor() {
    const was = sound<Liking>(read(KEY, VERSION), { favourites: names, recent: names, open: record(flag) }, { favourites: [], recent: [], open: {} });
    this.favourites = was.favourites;
    this.recent = was.recent;
    this.open = was.open;
  }
  #keep(): void {
    soon(KEY, () => write(KEY, VERSION, { favourites: this.favourites, recent: this.recent, open: this.open } satisfies Liking));
  }

  favour(id: string): void {
    this.favourites = this.favourites.includes(id) ? this.favourites.filter((other) => other !== id) : [...this.favourites, id];
    this.#keep();
  }
  /** One more of this was added to a graph. */
  used(id: string): void {
    this.recent = [id, ...this.recent.filter((other) => other !== id)].slice(0, RECENT);
    this.#keep();
  }
  fold(group: string, open: boolean): void {
    this.open = { ...this.open, [group]: open };
    this.#keep();
  }
}
