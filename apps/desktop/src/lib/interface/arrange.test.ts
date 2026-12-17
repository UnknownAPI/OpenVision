import { expect, it } from 'vitest';
import { advance, gap, partsOf, place, placePart, regroup, retitle, sectionsOf, step, type Part } from './arrange';

const PARTS: Part[] = partsOf([{ members: ['a', 'b'] }, { title: 'Limits', members: ['c', 'd'] }, { title: 'Fine', advanced: true, members: ['e'] }], ['a', 'b', 'c', 'd', 'e', 'z']);
const said = (parts: Part[] | null) => parts?.map((p) => `${p.title}:${p.members.join('')}`).join(' ') ?? null;

it('has every name once, and what is in no group first', () => {
  expect(said(PARTS)).toBe(':abz Limits:cd Fine:e');
  expect(said(partsOf(undefined, ['b', 'a']))).toBe(':ba');
  expect(said(partsOf([{ title: 'All', members: ['a'] }], ['a']))).toBe(': All:a');
});

it('moves a name within its group, into another and across a heading', () => {
  expect(said(place(PARTS, 'a', '', 1))).toBe(':baz Limits:cd Fine:e');
  expect(said(place(PARTS, 'a', 'Limits', 1))).toBe(':bz Limits:cad Fine:e');
  expect(said(step(PARTS, 'a', 1))).toBe(':baz Limits:cd Fine:e');
  expect(said(step(PARTS, 'z', 1))).toBe(':ab Limits:zcd Fine:e');
  expect(said(step(PARTS, 'c', -1))).toBe(':abzc Limits:d Fine:e');
  expect([step(PARTS, 'a', -1), step(PARTS, 'e', 1)]).toEqual([null, null]);
});

it('moves, renames, joins and dissolves groups, and sends none that is empty', () => {
  expect(said(placePart(PARTS, 'Fine', 0))).toBe(':abz Fine:e Limits:cd');
  expect(said(regroup(PARTS, 'b', ' Names '))).toBe(':az Limits:cd Fine:e Names:b');
  expect(said(retitle(PARTS, 'Limits', 'Tolerances'))).toBe(':abz Tolerances:cd Fine:e');
  expect(said(retitle(PARTS, 'Fine', 'Limits'))).toBe(':abz Limits:cde');
  expect(said(retitle(PARTS, 'Limits', ''))).toBe(':abzcd Fine:e');
  expect(sectionsOf(step(advance(PARTS, 'Fine', false), 'e', -1)!)).toEqual([{ members: ['a', 'b', 'z'] }, { title: 'Limits', members: ['c', 'd', 'e'] }]);
});

it('makes room where the middle of what is held has passed the middle of another', () => {
  const others = [0, 20, 60, 80].map((top) => ({ top, height: 20 })); // it was third, at 40
  expect([50, 69, 71, 95, 31, 29, 9, 300].map((middle) => gap(others, 2, middle))).toEqual([2, 2, 3, 4, 2, 1, 0, 4]);
});
