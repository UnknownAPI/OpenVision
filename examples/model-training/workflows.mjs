// The workflows of the demonstrations, made with the authoring helper of the
// showcase. The files beside this one are what runs; this only writes them.
//
//   node workflows.mjs
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { cache, here, ov, OV, save } from './lib.mjs';
import { Workflow, c, e, inp, k, list, opt } from '../real-world-showcase/scripts/wf.mjs';
import { alignBoard, locateBoard } from '../real-world-showcase/scripts/library.mjs';

const PATTERN = '../real-world-showcase/cache/patterns/pcb1_board.ovpattern.json';
const IMAGE = '../real-world-showcase/cache/visa/extracted/pcb1/Data/Images/Normal/0000.JPG';

/** As `ov` itself writes it: what saves the file again changes nothing. */
function write(w, name) {
  const path = w.write(join(here, name), OV);
  const { name: title, description } = JSON.parse(readFileSync(path, 'utf8'));
  for (const said of [`${title} `, title]) {
    const operations = [{ op: 'set_metadata', name: said, description }];
    ov('patch', path, save(join(cache, 'definitions', 'name.json'), { format: 'openvision.patch', format_version: 1, policy: 'structural', operations }));
  }
  const places = path.replace('.ovflow.json', '.ovflow.layout.json');
  const text = readFileSync(places, 'utf8').replace('"format_version": 4', '"format_version": 2');
  writeFileSync(places, text.replace(/"viewport": \{[^}]*\}/g, (view) => view.replace(/: (-?\d+)(?=[,\s])/g, ': $1.0')));
}
const boxed = (x, y, width, height) => ({ center: { x, y, frame: 'board' }, width, height, angle: { unit: 'deg', value: 0 } });
/** Where the components of a good board are, in the frame of the board:
 * measured once on the reference picture of the showcase. */
export const COMPONENTS = {
  transducer: [boxed(-272, 24, 352, 392), boxed(276, 25, 354, 390)],
  crystal: [boxed(-2, 153, 222, 92)],
  pin: [boxed(-80, -286, 28, 138), boxed(-30, -286, 28, 138), boxed(23, -286, 28, 138), boxed(77, -286, 28, 138)],
};

const FOUND = list('ai.turned_detection');
const RECTANGLES = list('std.rotated_rectangle');
{
  const w = new Workflow('Where the components should be', 'Finds the board by its pattern and says where its components are if it is a good one. It does not look whether they are there: an aid for annotating good boards, whose answers are proposals.');
  w.input('image', 'core.image', 'The picture.');
  w.input('pattern_path', 'core.string', 'The board pattern of the showcase.', PATTERN);
  locateBoard(w);
  for (const [name, places] of Object.entries(COMPONENTS)) w.variable(name, name, RECTANGLES, places, 'In the frame of the board.');
  w.subgraph('place', 'Place', 'From the board into the picture.', (g) => {
    g.input('rectangle', 'std.rotated_rectangle', '').input('pose', 'std.transform2d', '').input('label', 'core.string', '').input('score', 'core.float', '');
    g.node('placed', 'std.transform.apply_rotated_rectangle', { transform: inp('pose'), rectangle: inp('rectangle') });
    g.node('said', 'ai.turned_detection.make', { index: k(0), class_id: k(0), label: inp('label'), score: inp('score'), rectangle: c('placed.rectangle') });
    g.output('component', 'ai.turned_detection', 'said.value', '');
  });
  w.subgraph('place_all', 'Place all', 'The board was found.', (g) => {
    g.input('best', opt('std.pattern_match'), '');
    g.node('board', 'std.optional.require', { optional: inp('best') });
    g.node('match', 'std.pattern_match.fields', { value: c('board.value') });
    for (const name of Object.keys(COMPONENTS)) {
      g.input(name, RECTANGLES, '');
      g.op(`place_${name}`, { for_each: { body: 'place', item: 'rectangle', max_iterations: 8 } }, { items: inp(name), pose: c('match.pose'), label: k(name), score: c('match.score') });
      g.output(name, FOUND, `place_${name}.component`, '');
    }
  });
  w.subgraph('nothing', 'Not found', 'No board, no proposals.', (g) => {
    for (const name of Object.keys(COMPONENTS)) {
      g.input(name, RECTANGLES, '');
      g.node(`no_${name}`, 'std.value.identity', { value: e('[]') }, { type_args: { t: FOUND } });
      g.output(name, FOUND, `no_${name}.result`, '');
    }
  });
  w.node('pattern', 'std.pattern.load', { path: inp('pattern_path') });
  w.node('gray', 'std.image.to_grayscale', { image: inp('image') });
  w.column();
  w.op('locate', { call: 'locate_board' }, { image: c('gray.image'), model: c('pattern.model'), min_score: k(0.3) });
  w.column();
  w.op('components', { if: { then: 'place_all', else: 'nothing' } }, { condition: c('locate.found'), best: c('locate.best'), ...Object.fromEntries(Object.keys(COMPONENTS).map((n) => [n, { variable: n }])) });
  for (const name of Object.keys(COMPONENTS)) w.output(name, FOUND, `components.${name}`, 'Expected, not seen; the score is that of the board.');
  write(w, 'propose_components.ovflow.json');
}
{
  const w = new Workflow('The board the right way up', 'Finds the board by its pattern and puts it into its own frame, so that every board is seen alike, whichever way up it was photographed.');
  w.input('image_path', 'core.string', 'The picture.', IMAGE).input('pattern_path', 'core.string', 'The board pattern of the showcase.', PATTERN);
  locateBoard(w);
  alignBoard(w);
  w.node('load', 'std.image.load', { path: inp('image_path') });
  w.node('pattern', 'std.pattern.load', { path: inp('pattern_path') });
  w.node('gray', 'std.image.to_grayscale', { image: c('load.image') });
  w.column();
  w.op('locate', { call: 'locate_board' }, { image: c('gray.image'), model: c('pattern.model'), min_score: k(0.3) });
  // Without a board there is no picture of it: the run fails and says so.
  w.node('pose', 'std.optional.require', { optional: c('locate.pose') });
  w.op('board', { call: 'align_board' }, { image: c('load.image'), pose: c('pose.value') });
  w.output('board', 'core.image', 'board.aligned', 'The board in its own frame.').output('found', 'core.bool', 'locate.found', '');
  write(w, 'align_board.ovflow.json');
}
{
  const w = new Workflow('The printed type of a board', 'Finds the board by its pattern, puts it into its own frame and cuts out the line that says what it is, the right way up.');
  w.input('image_path', 'core.string', 'The picture.', IMAGE).input('pattern_path', 'core.string', 'The board pattern of the showcase.', PATTERN)
    .input('marking_region', 'std.rectangle', 'Where the marking is, in the frame of the board.', { center: { x: -5, y: 70, frame: 'board' }, width: 236, height: 56 });
  locateBoard(w);
  alignBoard(w);
  w.node('load', 'std.image.load', { path: inp('image_path') });
  w.node('pattern', 'std.pattern.load', { path: inp('pattern_path') });
  w.node('gray', 'std.image.to_grayscale', { image: c('load.image') });
  w.column();
  w.op('locate', { call: 'locate_board' }, { image: c('gray.image'), model: c('pattern.model'), min_score: k(0.3) });
  w.node('pose', 'std.optional.require', { optional: c('locate.pose') });
  w.op('board', { call: 'align_board' }, { image: c('load.image'), pose: c('pose.value') });
  w.column();
  w.node('crop', 'std.image.crop', { image: c('board.aligned'), rectangle: inp('marking_region') });
  w.node('upright', 'std.image.rotate', { image: c('crop.image'), angle: k({ unit: 'deg', value: 180 }) });
  w.output('marking', 'core.image', 'upright.image', 'One line of text.');
  write(w, 'crop_marking.ovflow.json');
}
