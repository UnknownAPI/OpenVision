import { describe, expect, it } from 'vitest';
import { chosenBox, uncoverShift } from './uncover';

const side = (left: number, top: number, width: number, height: number) => ({ left, top, width, height, right: left + width, bottom: top + height });
const wide = side(0, 0, 1000, 600);

describe('moving the graph for a panel that covers the choice', () => {
  it('does not move when what is chosen is still seen', () => {
    expect(uncoverShift({ left: 100, top: 100, right: 300, bottom: 200 }, wide, side(0, 0, 700, 600))).toEqual({ dx: 0, dy: 0 });
  });
  it('moves just far enough when the right side is taken', () => {
    expect(uncoverShift({ left: 600, top: 100, right: 800, bottom: 200 }, wide, side(0, 0, 700, 600))).toEqual({ dx: -124, dy: 0 });
  });
  it('keeps the left edge of the choice in sight when it is wider than what is left', () => {
    expect(uncoverShift({ left: 60, top: 100, right: 900, bottom: 200 }, wide, side(0, 0, 700, 600))).toEqual({ dx: -36, dy: 0 });
  });
  it('moves in from the left when a panel comes on the left', () => {
    // The canvas begins 300 pixels further right; the choice now lies partly before it.
    expect(uncoverShift({ left: -100, top: 100, right: 50, bottom: 200 }, wide, side(300, 0, 700, 600))).toEqual({ dx: 124, dy: 0 });
  });
  it('moves up when the panel below comes', () => {
    expect(uncoverShift({ left: 100, top: 400, right: 300, bottom: 560 }, wide, side(0, 0, 1000, 400))).toEqual({ dx: 0, dy: -184 });
  });
  it('moves down when something comes above', () => {
    expect(uncoverShift({ left: 100, top: -20, right: 300, bottom: 60 }, wide, side(0, 80, 1000, 520))).toEqual({ dx: 0, dy: 44 });
  });
  it('never moves back when the canvas grows again', () => {
    expect(uncoverShift({ left: 600, top: 100, right: 800, bottom: 200 }, side(0, 0, 700, 600), wide)).toEqual({ dx: 0, dy: 0 });
  });
  it('reads the chosen nodes in canvas pixels', () => {
    const nodes = [{ position: { x: 10, y: 20 }, measured: { width: 100, height: 40 } }, { position: { x: 200, y: 0 } }];
    expect(chosenBox(nodes, { x: 5, y: 7, zoom: 2 })).toEqual({ left: 25, top: 7, right: 805, bottom: 167 });
  });
});
