import { describe, expect, it } from 'vitest';
import type { InsertionOffer } from '$lib/bindings/InsertionOffer';
import { fixtures } from '../../test/fake-backend';
import { freePlace, guidesAt, propose, type Face, type P, type Path, type Spot } from './propose';

const offer = fixtures.insertionOffer();
const face: Face = { w: 224, h: 90, ins: new Map([['image', { x: 0, y: 50 }]]), outs: new Map([['image', { x: 224, y: 75 }]]) };
const spot = (id: string, x: number, y: number, open: string[] = []): Spot => ({ id, x, y, w: 224, h: 90, ins: new Map([['image', { x: 0, y: 50 }]]), outs: new Map([['image', { x: 224, y: 75 }]]), open: new Set(open) });
const line = (from: Spot, to: Spot): Path => {
  const [a, b] = [{ x: from.x + 224, y: from.y + 75 }, { x: to.x, y: to.y + 50 }];
  return { id: `${to.id}:image`, from: from.id, to: to.id, points: Array.from({ length: 21 }, (_, i) => ({ x: a.x + ((b.x - a.x) * i) / 20, y: a.y + ((b.y - a.y) * i) / 20 })) };
};
/** The hand holds the middle of the head. */
const at = (raw: P, spots: Spot[], paths: Path[] = [], was: Parameters<typeof propose>[6] = null, pixel = 1, what: InsertionOffer | null = offer) => propose(raw, { x: raw.x + 112, y: raw.y + 17 }, face, what, spots, paths, was, pixel);

describe('lines', () => {
  it('catch close by, hold longer, and let go', () => {
    const spots = [spot('a', 0, 0)];
    expect(guidesAt({ x: 300, y: 6 }, face, spots, [], 1).at).toEqual({ x: 300, y: 0 });
    expect(guidesAt({ x: 300, y: 9 }, face, spots, [], 1).at).toEqual({ x: 300, y: 9 });
    const held = guidesAt({ x: 300, y: 6 }, face, spots, [], 1).guides;
    expect(held.map((g) => g.axis)).toEqual(['y']);
    expect(guidesAt({ x: 300, y: 9 }, face, spots, held, 1).at.y).toBe(0);
    expect(guidesAt({ x: 300, y: 12 }, face, spots, held, 1).guides).toEqual([]);
  });
  it('are as close to the eye at every zoom', () => {
    expect(guidesAt({ x: 300, y: 12 }, face, [spot('a', 0, 0)], [], 2).at.y).toBe(0);
    expect(guidesAt({ x: 300, y: 6 }, face, [spot('a', 0, 0)], [], 0.5).at.y).toBe(6);
  });
});

describe('a connection', () => {
  const [gray, invert, threshold] = [spot('gray', 0, 0), spot('invert', 320, 0), spot('threshold', 640, 0)];
  const paths = [line(gray, invert), line(invert, threshold)];
  const spots = [gray, invert, threshold];
  it('opens under the node, and what comes after it makes room', () => {
    const found = at({ x: 272 - 112, y: 50 }, spots, paths);
    expect(found).toMatchObject({ kind: 'wire', edge: 'invert:image' });
    expect(found.links).toEqual([
      { from: { node: 'gray', port: 'image' }, to: { node: offer.node, port: 'image' } },
      { from: { node: offer.node, port: 'image' }, to: { node: 'invert', port: 'image' } },
    ]);
    expect([...found.room.ids].sort()).toEqual(['invert', 'threshold']);
    // The node lies between two columns of the usual width.
    expect(found.place.x).toBe(224 + 74);
    expect(found.room.by).toBe(2 * 74 + 224 - 96);
  });
  it('stays open a little further than it opened', () => {
    const near = { x: 272 - 112, y: 50 };
    const was = at(near, spots, paths);
    const further = { x: near.x, y: near.y + 30 };
    expect(at(further, spots, paths).kind).not.toBe('wire');
    expect(at(further, spots, paths, was).kind).toBe('wire');
  });
  it('on which there is room moves nobody', () => {
    const far = spot('invert', 900, 0);
    const found = at({ x: 450, y: 45 }, [gray, far], [line(gray, far)]);
    expect(found).toMatchObject({ kind: 'wire', room: { by: 0 } });
  });
  it('that takes nothing like it is not one', () => {
    expect(at({ x: 272 - 112, y: 50 }, spots, paths, null, 1, { ...offer, connections: [] }).kind).not.toBe('wire');
  });
});

describe('ports close by', () => {
  it('are met by an input that needs something', () => {
    const found = at({ x: 300, y: 30 }, [spot('gray', 0, 0)]);
    expect(found).toMatchObject({ kind: 'near', links: [{ from: { node: 'gray', port: 'image' }, to: { node: offer.node, port: 'image' } }] });
  });
  it('are not those behind it, nor those far away', () => {
    expect(at({ x: -300, y: 30 }, [spot('gray', 0, 0)]).kind).toBe('free');
    expect(at({ x: 500, y: 30 }, [spot('gray', 0, 0)]).kind).toBe('free');
  });
  it('are nothing before the backend has answered', () => {
    expect(at({ x: 300, y: 30 }, [spot('gray', 0, 0)], [], null, 1, null)).toMatchObject({ kind: 'free', links: [] });
  });
});

it('finds a place beside what is there', () => {
  const size = { w: 224, h: 90 };
  expect(freePlace({ x: 0, y: 300 }, size, [spot('a', 0, 0)])).toEqual({ x: 0, y: 300 });
  const beside = freePlace({ x: 0, y: 10 }, size, [spot('a', 0, 0)]);
  expect(beside.y >= 102 || beside.y <= -102).toBe(true);
});
