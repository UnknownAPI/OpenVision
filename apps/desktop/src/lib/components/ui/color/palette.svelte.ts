// The colours that are offered everywhere. The first seven can be told apart
// with any colour vision (Okabe and Ito, 2008); annotation classes get them in turn.
import { hexOf } from './convert';

export const PALETTE = [
  { color: '#e69f00', name: 'Orange' },
  { color: '#56b4e9', name: 'Sky blue' },
  { color: '#009e73', name: 'Green' },
  { color: '#f0e442', name: 'Yellow' },
  { color: '#0072b2', name: 'Blue' },
  { color: '#d55e00', name: 'Vermilion' },
  { color: '#cc79a7', name: 'Pink' },
  { color: '#ef4444', name: 'Red' },
  { color: '#8b5cf6', name: 'Violet' },
  { color: '#14b8a6', name: 'Teal' },
  { color: '#84cc16', name: 'Lime' },
  { color: '#a16207', name: 'Brown' },
  { color: '#ffffff', name: 'White' },
  { color: '#888888', name: 'Grey' },
] as const;

const KEY = 'openvision.colors';
/** The colours a person picked last, on this computer. */
class Recent {
  colors = $state.raw<readonly string[]>(this.#read());
  #read(): string[] {
    try {
      const kept: unknown = JSON.parse(localStorage.getItem(KEY) ?? '[]');
      return Array.isArray(kept) ? kept.filter((c): c is string => typeof c === 'string' && hexOf(c) === c).slice(0, 7) : [];
    } catch {
      return [];
    }
  }
  add(color: string): void {
    if (PALETTE.some((p) => p.color === color)) return;
    this.colors = [color, ...this.colors.filter((c) => c !== color)].slice(0, 7);
    try {
      localStorage.setItem(KEY, JSON.stringify(this.colors));
    } catch {
      // Not kept; nothing depends on it.
    }
  }
}
export const recent = new Recent();
