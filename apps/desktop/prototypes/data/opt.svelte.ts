// Every option of the application's Dataset Studio that is not on the face of
// a tab, described as what it is made of: a name, the group it lives in, and
// its fields with what each starts as. From this one description a row says
// what is set, opens to its controls, knows what differs from the start and
// goes back to it, and can be found by any word in it.
//
// The options are the application's (apps/desktop/src/lib/data and
// src/lib/train), taken control by control; their numbers are those of the
// specification's appendix. Where the application asks something the page
// cannot know (the formats of an extension, the devices of a backend) a note
// says so instead of inventing names.
import { MODELS, PUBLISHED, bound, kindOf } from '../live/engine';
import { DATASET, LABELS, classOf, live, nameOf } from '../live/live.svelte';
import { data, type Tab } from './data.svelte';

export interface Item { name: string; values: Rec }
export type Val = string | number | boolean | null | Item[] | Rec | (number | null)[];
export interface Rec { [key: string]: Val }
/** Where a field is read: the class a group is about, and the fields beside it. */
export interface Ctx { scope: string; /** The thing a "for each" asks about. */ thing?: string; get(name: string): Val }
type From<T> = T | ((c: Ctx) => T);

interface Base {
  name: string;
  /** Said in the folded row even while it is as it started. What differs is always said. */
  tell?: boolean;
  /** Shown only while the field of this name has one of these values. */
  when?: [string, ...Val[]];
  hint?: string;
  /** How its value is said in the folded row, where name and value read badly. */
  as?: (v: Val) => string;
  /** What else a change does in the page. */
  set?: (c: Ctx, v: Val) => void;
}
export type Field =
  | (Base & { kind: 'pick'; options: From<string[]>; value: From<string>; bare?: boolean })
  | (Base & { kind: 'switch'; value: boolean; on?: string; off?: string })
  | (Base & { kind: 'number'; value: From<number | null>; unit?: string; min?: number; max?: number; step?: number; none?: string })
  | (Base & { kind: 'range'; value: (number | null)[]; unit?: string; min?: number; max?: number; step?: number })
  | (Base & { kind: 'text'; value: From<string>; long?: boolean })
  | (Base & { kind: 'colour'; value: From<string> })
  /** Things a person adds: named, or chosen from what there is, each with fields of its own. */
  | (Base & { kind: 'list'; value: Item[]; add: string; from?: From<string[]>; auto?: string; item?: Field[] })
  /** The same question for each of the things there are. */
  | (Base & { kind: 'per'; of: From<string[]>; fields: Field[]; value: Rec; none: string })
  | (Base & { kind: 'note'; value: null });

export interface Option {
  id: string;
  group: string;
  name: string;
  /** What changing it means: the dataset at once, values kept for an operation, or only what is shown. */
  kind: 'dataset' | 'operation' | 'view';
  fields: Field[];
  /** What the folded row says when no field speaks. */
  rest: string;
  says?: string;
  /** What in this page does the same. */
  here?: string;
  /** Its buttons; the last one marked is the one that carries it out. */
  acts?: (string | [string, 'main'])[];
}
export interface Group { tab: Tab; title: string; per?: 'class' }

export const GROUPS: Record<string, Group> = {
  pictures: { tab: 'setup', title: 'More about bringing pictures in' },
  class: { tab: 'setup', title: 'A class in full', per: 'class' },
  divide: { tab: 'setup', title: 'More about dividing' },
  dataset: { tab: 'setup', title: 'The dataset itself' },
  shown: { tab: 'label', title: 'Which pictures are shown' },
  suggest: { tab: 'label', title: 'More about where suggestions come from' },
  further: { tab: 'label', title: 'Many at once, and shapes' },
  check: { tab: 'check', title: 'What Check looks at' },
  training: { tab: 'train', title: 'A training in full' },
  trainings: { tab: 'train', title: 'Trainings side by side' },
  model: { tab: 'train', title: 'A model in full' },
  next: { tab: 'train', title: 'What to label next' },
  study: { tab: 'evaluate', title: 'A study that is kept' },
  results: { tab: 'evaluate', title: 'Reading the results' },
  beyond: { tab: 'evaluate', title: 'Beyond one study' },
};

// ---- how fields are written down ----
type More<K extends Field['kind']> = Partial<Omit<Extract<Field, { kind: K }>, 'kind' | 'name'>>;
const P = (name: string, options: From<string[]>, o: More<'pick'> = {}): Field => ({ kind: 'pick', name, options, value: (c) => (typeof options === 'function' ? options(c) : options)[0] ?? '', ...o });
const S = (name: string, value = false, o: More<'switch'> = {}): Field => ({ kind: 'switch', name, value, ...o });
const N = (name: string, value: From<number | null>, o: More<'number'> = {}): Field => ({ kind: 'number', name, value, ...o });
const R = (name: string, o: More<'range'> = {}): Field => ({ kind: 'range', name, value: [null, null], ...o });
const T = (name: string, o: More<'text'> = {}): Field => ({ kind: 'text', name, value: '', ...o });
const L = (name: string, add: string, o: More<'list'> = {}): Field => ({ kind: 'list', name, add, value: [], ...o });
const E = (name: string, of: From<string[]>, fields: Field[], none: string, o: More<'per'> = {}): Field => ({ kind: 'per', name, of, fields, none, value: {}, ...o });
const NOTE = (name: string): Field => ({ kind: 'note', name, value: null });

/** Which classes the dataset's file accepts: what their outcome starts as. */
const ACCEPTED = new Set(LABELS.filter((l) => l.accepts).map((l) => l.id));
// ---- what there is to choose from ----
const classes = () => data.labels.map((l) => l.name);
const parts = () => [...(data.divided ? ['To work with', 'Kept for the test'] : []), ...opts.items('O12', 'Partitions').map((i) => i.name)];
const meta = () => opts.items('O11', 'Fields').map((i) => i.name);
const samples = () => data.samples.map(nameOf);
const outputs = () => PUBLISHED.map((p) => p.name);
const models = () => ['None', ...[...MODELS.values()].map((m) => m.title)];
/** The numbers of the open workflow that a person set. */
const settings = () => live.doc.flatMap((n) => kindOf(n).inputs.filter((p) => { const b = bound(n, p); return p.type === 'int' && !!b && 'const' in b; }).map((p) => `${n.title} › ${p.name}`));
const FORMATS = ['COCO', 'YOLO', 'Pascal VOC', 'Masks', 'Folder of images', 'Records (JSON lines)', 'Table (CSV)', 'Batch manifest', 'OpenVision package'];
const TYPES = ['Text', 'Choice', 'Yes / no', 'Number', 'Integer', 'Date and time'];
const TASKS = ['Classification', 'Detection', 'Rotated detection', 'Semantic segmentation', 'Instance segmentation', 'Keypoints', 'Text', 'Anomaly'];
const METRICS = ['False acceptance rate', 'False rejection rate', 'Defect detection rate', 'Average precision', 'Object recall', 'Object precision', 'Classification accuracy', 'Median run time'];
/** What an attribute of a class and a field of a sample both have. */
const ATTRIBUTE: Field[] = [
  P('Type', TYPES, { tell: true, bare: true }), S('Required'), T('Description'),
  T('Values', { when: ['Type', 'Choice'], hint: 'separated by commas' }), T('Unit', { when: ['Type', 'Number', 'Integer'] }), R('Range', { when: ['Type', 'Number', 'Integer'] }),
];
const INPUTS: Field[] = [P('Gets', ['Image', 'Source image', 'Metadata field', 'Constant', 'Default value', 'Not assigned']), P('Field', meta, { when: ['Gets', 'Metadata field'] }), T('Value', { when: ['Gets', 'Constant'], hint: 'edited by its type' })];
const STORED: Field[] = [
  P('Stored as', ['Not stored', 'Annotations', 'Metadata field', 'Measurement']),
  P('Class', () => ['Named by the output', ...classes()], { when: ['Stored as', 'Annotations', 'Measurement'] }),
  N('Minimum score', null, { when: ['Stored as', 'Annotations'], min: 0, max: 1, step: 0.05, none: 'any' }), S('Highest score only', false, { when: ['Stored as', 'Annotations'] }),
  P('Its pixels mean', ['Default mask encoding', 'Single area', 'Class indices', 'Instance indices'], { when: ['Stored as', 'Annotations'] }),
  P('Field', meta, { when: ['Stored as', 'Metadata field'] }), P('Of the value', ['The entire value', 'A part'], { when: ['Stored as', 'Metadata field', 'Measurement'] }),
  T('Quantity', { value: 'width', when: ['Stored as', 'Measurement'] }), T('Unit', { value: 'mm', when: ['Stored as', 'Measurement'] }),
];

export const OPTIONS: Option[] = [
  // ---- Set up: pictures ----
  { id: 'O1', group: 'pictures', name: 'Where the pictures come from', kind: 'operation', rest: '', acts: ['Choose…'],
    fields: [P('From', ['A folder', 'A file'], { tell: true, bare: true }), P('Format', ['Detect automatically', ...FORMATS], { tell: true }), NOTE('An import format of an extension is listed with the others and brings its own parameters. A file can be json, csv, xml, yaml, txt or jsonl.'), T('File patterns', { long: true, hint: 'one per line' })] },
  { id: 'O2', group: 'pictures', name: 'How imported samples are assigned', kind: 'operation', rest: '',
    fields: [
      P('Partition', () => ['As specified in the files', ...parts()], { tell: true }), P('Duplicate images', ['Skip', 'Merge new data', 'Import as new samples'], { tell: true }),
      P('Group samples by', ['No grouping', 'Folder', 'File name prefix', 'Metadata field'], { tell: true, bare: true }),
      N('Segments of the name', 1, { when: ['Group samples by', 'File name prefix'], min: 1, step: 1 }), T('Separated by', { value: '_', when: ['Group samples by', 'File name prefix'] }), P('Field', meta, { when: ['Group samples by', 'Metadata field'] }),
      T('Tags', { hint: 'separated by commas' }), S('Link images in place instead of copying them'), S('Annotations are confirmed ground truth'),
    ] },
  { id: 'O3', group: 'pictures', name: 'Preview before import', kind: 'operation', rest: 'Always', acts: ['Preview import', ['Import', 'main']],
    says: 'A changed setting asks for the preview again. The preview says how many samples and annotations come in, what is merged, skipped as a duplicate or unreadable, which samples have no annotations, and which metadata fields and partitions are new.',
    fields: [E('Class mapping', () => [], [P('Becomes', () => ['Create new class', 'Exclude', ...classes()])], 'The classes of the files are listed here once files are chosen.')] },
  // ---- Set up: a class ----
  { id: 'O4', group: 'class', name: 'Kind of class', kind: 'dataset', rest: '', says: 'The type can be changed while no annotation uses the class.',
    fields: [P('Annotation type', ['Classification', 'Object', 'Region', 'Ignored region', 'Background'], { tell: true, bare: true }), P('Classifications per sample', ['Several', 'At most one'], { tell: true, as: (v) => (v === 'Several' ? 'several per sample' : 'at most one per sample') })] },
  { id: 'O5', group: 'class', name: 'Name, colour and what it means', kind: 'dataset', rest: '', says: 'Its identifier does not change with the name. The samples of the class are one press away in Label.',
    fields: [
      T('Name', { value: (c) => classOf(c.scope)?.name ?? '', tell: true, as: (v) => String(v) }), { kind: 'colour', name: 'Colour', value: (c) => classOf(c.scope)?.color ?? '#8b949e' }, T('Description', { long: true }),
      P('Parent class', (c) => ['None', ...data.labels.filter((l) => l.id !== c.scope).map((l) => l.name)]),
      P('Inspection outcome', ['Unspecified', 'Accept', 'Reject', 'Rework', 'Manual review', 'Undecided'], { tell: true, value: (c) => (ACCEPTED.has(c.scope) ? 'Accept' : 'Unspecified'), as: (v) => `outcome ${v}`, set: (c, v) => data.accepts(c.scope, v === 'Accept') }),
      P('Geometry', ['Any', 'The types chosen']), NOTE('With "The types chosen": the shapes the annotation editor has, each on or off.'),
    ] },
  { id: 'O6', group: 'class', name: 'Landmarks', kind: 'dataset', rest: 'None', says: 'Named points set on every instance of the class.',
    fields: [L('Landmarks', 'Name a landmark'), L('Connections', '', { auto: 'Connection', item: [P('From', (c) => opts.items(`O6@${c.scope}`, 'Landmarks').map((i) => i.name)), P('To', (c) => opts.items(`O6@${c.scope}`, 'Landmarks').map((i) => i.name))] })] },
  { id: 'O7', group: 'class', name: 'Additional data', kind: 'dataset', rest: 'None',
    fields: [S('Ground truth measurement'), S('Transcription'), L('Attributes', 'Name an attribute', { item: ATTRIBUTE })] },
  { id: 'O8', group: 'class', name: 'Validation rules', kind: 'dataset', rest: 'None', says: 'Check reports what breaks a rule; it changes and rejects nothing.',
    fields: [R('Count per sample', { min: 0, step: 1 }), R('Area', { unit: 'px', min: 0 }), N('Maximum overlap (IoU)', null, { min: 0, max: 1, step: 0.05, none: 'any' })] },
  { id: 'O9', group: 'class', name: 'Deprecate or delete', kind: 'dataset', rest: '', acts: ['Delete class…'],
    fields: [S('Deprecated', false, { tell: true, on: 'Deprecated', off: 'In use' }), P('On deleting, its annotations', ['Are deleted', 'Are reassigned to another class']), P('Reassigned to', (c) => data.labels.filter((l) => l.id !== c.scope).map((l) => l.name), { when: ['On deleting, its annotations', 'Are reassigned to another class'], hint: 'a class of the same kind' })] },
  // ---- Set up: dividing ----
  { id: 'O12', group: 'divide', name: 'Partitions', kind: 'dataset', rest: 'What is kept for the test, above', says: 'Locking and unlocking each need a reason, which is recorded for good. A locked partition cannot be deleted; deleting one leaves its samples.',
    fields: [L('Partitions', 'Name a partition', { item: [P('Purpose', ['Training', 'Validation', 'Test', 'Reference', 'Calibration', 'Development', 'Custom'], { tell: true, bare: true }), S('Locked'), T('Reason', { when: ['Locked', true], hint: 'required' })] })] },
  { id: 'O13', group: 'divide', name: 'How samples are split', kind: 'operation', rest: '', acts: ['Preview split', ['Apply split', 'main']], here: '"Keep of each class" and Divide, above.',
    says: 'The preview says which groups are kept together and what is left out.',
    fields: [
      P('Method', ['Stratified', 'Random', 'By time'], { tell: true, bare: true }), P('By', () => ['Class', ...meta()], { when: ['Method', 'Stratified'], tell: true, as: (v) => `by ${String(v).toLowerCase()}` }), P('Time from', () => ['Import time', ...meta()], { when: ['Method', 'By time'] }),
      E('Share', () => ['Training', 'Validation', 'Test'], [N('Share', (c) => ({ Training: 70, Validation: 15, Test: 15 })[c.thing ?? ''] ?? 0, { unit: '%', min: 0, max: 100, step: 5 })], 'A share for each unlocked partition.'),
      L('Keep together', '', { from: meta }), N('Random seed', 1, { tell: true, as: (v) => `seed ${v}`, step: 1 }), S('Reassign samples that already have a partition'),
    ] },
  { id: 'O14', group: 'divide', name: 'Data leakage', kind: 'operation', rest: '', acts: [['Check for leakage', 'main']], says: 'Looks for images, groups and near-duplicates in more than one partition, and says what was checked and what was not.',
    fields: [S('Include near-duplicates', true, { tell: true, on: 'Near-duplicates included', off: 'Exact duplicates only' })] },
  // ---- Set up: the dataset ----
  { id: 'O10', group: 'dataset', name: 'About the dataset', kind: 'dataset', rest: '',
    fields: [T('Name', { value: DATASET, tell: true, as: (v) => String(v) }), T('Description', { long: true }), T('License'), T('Owner'), T('Source'), T('Attribution')] },
  { id: 'O11', group: 'dataset', name: 'Sample metadata', kind: 'dataset', rest: 'No field', says: 'Fields recorded with every sample. Deleting a field deletes its value in every sample; frozen versions keep both. An extension can suggest fields.',
    fields: [L('Fields', 'Name a field', { item: ATTRIBUTE })] },
  { id: 'O15', group: 'dataset', name: 'Versions', kind: 'operation', rest: '', acts: ['Check files', 'Restore into draft', ['Freeze…', 'main']],
    says: 'A frozen version is read-only. Comparing two says what was added, removed and changed, the confirmed annotations per class and the samples per partition.',
    fields: [P('Shown', ['The draft'], { tell: true, bare: true, hint: 'or a frozen version' }), T('Description of the next version', { hint: 'required to freeze' }), S('Copy linked images into the dataset'), S('Freeze despite errors found by Check'), P('Compare from', ['The draft']), P('to', ['The draft'])] },
  { id: 'O16', group: 'dataset', name: 'Export samples', kind: 'operation', rest: '', acts: [['Export to new folder…', 'main']], says: 'A locked partition is only exported for evaluation. The export says what the format cannot hold.',
    fields: [P('Format', FORMATS, { tell: true, bare: true }), NOTE('A format brings its own parameters, each a line like these.'), P('Purpose', ['Evaluation', 'Training', 'Tuning', 'Threshold selection', 'Reference preparation'], { tell: true, as: (v) => `for ${String(v).toLowerCase()}` }), S('Include images', true, { tell: true, on: 'with images', off: 'without images' }), S('Include unconfirmed annotations')] },
  { id: 'O17', group: 'dataset', name: 'Export training data', kind: 'operation', rest: '', acts: [['Export…', 'main']], says: 'For a training program outside OpenVision, from a frozen version. Locked partitions are listed and never exported.',
    fields: [P('Task', TASKS, { tell: true, bare: true }), P('Training partition', parts), P('Validation', () => ['None', ...parts()])] },
  { id: 'O18', group: 'dataset', name: 'Author, and leaving the dataset', kind: 'dataset', rest: '', acts: ['Close dataset', 'Return to the workflow'],
    says: 'The author is recorded with every change. The progress the application lists (Pictures, Classes, Annotate, Review, Divide, Lock test data, Freeze, Train, Evaluate, Select next samples) is the order of the tabs here; it is a recommendation only.',
    fields: [T('Author', { value: 'Your name', tell: true, as: (v) => String(v) })] },

  // ---- Label ----
  { id: 'O19', group: 'shown', name: 'Find and filter samples', kind: 'view', rest: 'No filter', here: 'The chips above the pictures.',
    fields: [T('Find', { hint: 'a name, a tag or a text' }), L('Conditions', '', { auto: 'Condition', item: [
      P('By', () => ['Text', 'Annotation', 'Status', 'Partition', 'Tag', 'Group', 'Measurement', 'Derived sample', ...meta()], { tell: true, bare: true }), S('Not'),
      P('Class', classes, { when: ['By', 'Annotation'] }), P('Review state', ['Any', 'Proposed', 'In progress', 'Awaiting review', 'Accepted', 'Rejected', 'Needs correction'], { when: ['By', 'Annotation'] }),
      P('Source', ['Any', 'Human', 'Import', 'Classical', 'Model', 'Propagation', 'Reference'], { when: ['By', 'Annotation'] }), R('Score', { when: ['By', 'Annotation'], min: 0, max: 1, step: 0.05 }),
      P('Partition', parts, { when: ['By', 'Partition'] }), T('Is', { when: ['By', 'Text', 'Status', 'Tag', 'Group', 'Measurement', 'Derived sample'] }),
      NOTE('A metadata field is asked by its type: between, during, contains, is, has a value, is marked unknown, has no value.'),
    ] })] },
  { id: 'O20', group: 'shown', name: 'Order, grouping and saved views', kind: 'view', rest: '',
    fields: [P('Order', () => ['Import order', 'Name', 'Added', 'Partition', 'Group', 'Status', 'Annotations', 'Width', 'Height', 'Score', ...meta()], { tell: true, bare: true }), S('Descending'), P('Grouped by', () => ['No grouping', 'Partition', 'Class', 'Status', 'Group', 'Tag', 'Origin', ...meta()], { tell: true, bare: true }), L('Saved views', 'Save this view as…')] },
  { id: 'O21', group: 'suggest', name: 'Which samples a suggestion is for', kind: 'operation', rest: '',
    fields: [P('For', ['The entire dataset', 'Those matching the filter', 'The selected samples'], { tell: true, bare: true })] },
  { id: 'O22', group: 'suggest', name: 'Another workflow as the source', kind: 'operation', rest: '', acts: ['Choose workflow…'], says: 'It says when the workflow uses a model, and what is wrong with it.',
    fields: [P('Workflow', ['The open workflow', 'A workflow file'], { tell: true, bare: true })] },
  { id: 'O23', group: 'suggest', name: 'What its inputs get', kind: 'operation', rest: 'The image',
    fields: [E('Inputs', () => ['Image'], INPUTS, 'The workflow has no input.')] },
  { id: 'O24', group: 'suggest', name: 'Configuration variables', kind: 'operation', rest: 'None modified',
    fields: [E('Variables', () => [], [T('Value')], 'The open workflow has no variable. Each would be a line here, and the folded row counts those that differ.')] },
  { id: 'O25', group: 'suggest', name: 'What each output is stored as', kind: 'operation', rest: 'Not stored', here: 'The outcome of the workflow becomes the suggested label.',
    fields: [E('Outputs', outputs, STORED, 'The workflow publishes no output.')] },
  { id: 'O26', group: 'suggest', name: 'Labels and suggestions that are there already', kind: 'operation', rest: '', here: 'The switch "Also where my label says something else".',
    fields: [P('Existing', ['Replace proposals of this workflow', 'Keep all', 'Skip annotated samples'], { tell: true, bare: true })] },
  { id: 'O27', group: 'suggest', name: 'Preview before anything is stored', kind: 'view', rest: 'Always', fields: [],
    says: 'Says how many annotations and values on how many samples, how many earlier proposals it replaces, what the output mapping leaves out, which samples in locked partitions stay unchanged, which annotated samples are skipped, and which samples had problems.',
    here: 'A suggestion is its own preview: nothing is a label before Accept.' },
  { id: 'O30', group: 'suggest', name: 'Parameters of a format or a step', kind: 'view', rest: 'Defaults', says: 'Each parameter says its range and what it starts as, marks a value that differs, and goes back with one press: as every line here does.',
    fields: [T('Find a parameter'), S('Show only the modified ones')] },
  { id: 'O29', group: 'further', name: 'Review many at once', kind: 'operation', rest: '', acts: ['Accept matching', 'Reject matching', 'Mark for review'], says: 'Each is one undo step.', here: 'The chips, "at least N alike", Enter, X and R.',
    fields: [P('Class', () => ['All classes', ...classes()], { tell: true, bare: true }), P('Source', ['All sources', 'Classical workflow', 'Model', 'Propagation', 'Import'], { tell: true, bare: true }), R('Score', { min: 0, max: 1, step: 0.05, tell: true, as: (v) => { const [a, b] = v as (number | null)[]; return a === null && b === null ? 'any score' : `score ${a ?? 0} to ${b ?? 1}`; } })] },
  { id: 'O28', group: 'further', name: 'Carry shapes from one sample to the others', kind: 'operation', rest: '', acts: [['Carry over', 'main']], says: 'For images of the same scene, shifted or rotated.',
    fields: [P('Source sample', samples), P('Alignment', ['Known offset', 'Registration by a workflow'], { tell: true, bare: true }), N('Offset X', 0, { unit: 'px', when: ['Alignment', 'Known offset'], tell: true, as: (v) => `${v}` }), N('Offset Y', 0, { unit: 'px', when: ['Alignment', 'Known offset'], tell: true, as: (v) => `${v} px` }),
      P('Transform output', outputs, { when: ['Alignment', 'Registration by a workflow'] }), P('Direction', ['Source image to target image', 'Target image to source image'], { when: ['Alignment', 'Registration by a workflow'] })] },

  // ---- Check ----
  { id: 'O31', group: 'check', name: 'Which samples are looked at', kind: 'operation', rest: '', acts: [['Analyze', 'main']], here: 'Everything is looked at again by itself.',
    fields: [P('Samples', ['All', 'Those the filter of Label shows'], { tell: true, bare: true })] },
  { id: 'O32', group: 'check', name: 'Rule checks', kind: 'view', rest: 'Run by itself', fields: [], says: 'Errors and warnings in the annotations, as finding, severity and count, each with its samples. The rules are the validation rules of a class and the fields that are required.' },
  { id: 'O33', group: 'check', name: 'Distribution', kind: 'view', rest: '', says: 'Classes by samples, annotations and partition; a histogram per numeric variable, a table per other one. It counts samples and independent parts, those without a confirmed annotation, and the unreadable.',
    fields: [P('Group by', () => ['None', 'Partition', ...meta()], { tell: true })] },
  { id: 'O34', group: 'check', name: 'Duplicate images', kind: 'operation', rest: '', acts: ['Mark as intended duplicates'], says: 'Groups, and the partitions they are in. Nothing is removed by itself.',
    fields: [S('Include near-duplicates', true, { tell: true, on: 'Near-duplicates included', off: 'Exact duplicates only' })] },
  { id: 'O35', group: 'check', name: 'Confounding', kind: 'view', rest: '', says: 'Per variable: effect size, measure, p-value, the balanced accuracy of this variable alone, samples.',
    fields: [P('Predicted variable', ['Label', 'Inspection outcome', 'Partition', 'Presence of a class'], { tell: true }), P('Class', classes, { when: ['Predicted variable', 'Presence of a class'] })] },
  { id: 'O36', group: 'check', name: 'Annotators', kind: 'operation', rest: 'Not run: it needs two names', acts: [['Compare', 'main']], says: 'Observed agreement, expected by chance and Cohen’s kappa, for sample labels and for the classes of matched annotations; the median overlap; the disagreements.',
    fields: [T('First annotator'), T('Second annotator')] },
  { id: 'O37', group: 'check', name: 'Similarity and outliers', kind: 'view', rest: '', says: 'A map of the samples, the most similar, the outliers, the ten most representative, and where a label differs from similar samples.',
    fields: [P('Compare by', ['Image thumbnail', 'Brightness, contrast, sharpness'], { tell: true }), P('Similar to', () => ['No sample', ...samples()])] },
  { id: 'O38', group: 'check', name: 'More analyses', kind: 'operation', rest: 'None selected', fields: [NOTE('An analysis of an extension is listed here with its description and its parameters. It gives a summary, tables and findings of its own. None is installed in this page.')] },

  // ---- Train ----
  { id: 'O40', group: 'training', name: 'Version, task and architecture', kind: 'operation', rest: '',
    fields: [P('Dataset version', ['The newest frozen version'], { tell: true, bare: true }), NOTE('Task: what the annotations of the version allow, each with its count or the reason it is not possible. Here: the cards above.'), NOTE('Model architecture: those the backend has, each with what it requires, its license and its limits.'), T('Name'), T('Description', { long: true })] },
  { id: 'O41', group: 'training', name: 'Which samples it learns from', kind: 'operation', rest: '', says: 'Locked and test partitions never train. The test partition is shown and never used.',
    fields: [P('Training', () => ['What is not kept for the test', 'All samples', ...parts()], { tell: true, bare: true }), P('Validation', () => ['None', ...parts()]), E('Classes', classes, [P('Is', ['Included', 'Excluded', 'Learned as another class']), P('As', classes, { when: ['Is', 'Learned as another class'] })], 'Name a class first.')] },
  { id: 'O42', group: 'training', name: 'Label filter', kind: 'operation', rest: 'None',
    fields: [S('Only reviewed samples'), S('Exclude annotations marked ambiguous'), S('Include unreviewed proposals', false, { hint: 'training only' }), N('Minimum score', 0.8, { when: ['Include unreviewed proposals', true], min: 0, max: 1, step: 0.05 }), N('Weight beside reviewed annotations', 0.3, { when: ['Include unreviewed proposals', true], min: 0, max: 1, step: 0.05 })] },
  { id: 'O43', group: 'training', name: 'Data augmentation', kind: 'operation', rest: 'None', says: 'Training images only, never validation or test.',
    fields: [L('Steps', 'Name a step', { hint: 'in the application: chosen from those the backend has', item: [N('Probability', 1, { min: 0, max: 1, step: 0.05 }), NOTE('Its parameters, each a line, each number with a random range.')] }), N('Variants per image', 1, { min: 1, step: 1 }), N('Seed', 1, { step: 1 })] },
  { id: 'O44', group: 'training', name: 'Model settings', kind: 'operation', rest: 'Defaults', says: 'Nothing is downloaded.',
    fields: [NOTE('Preset: those of the architecture.'), N('Input width', null, { unit: 'px', min: 1, step: 16, none: 'the model’s' }), N('Input height', null, { unit: 'px', min: 1, step: 16, none: 'the model’s' }), P('Image resizing', ['Default resizing', 'Letterbox (keep aspect ratio)', 'Stretch', 'Fit height']), P('Initial weights', ['Those of the architecture', 'From a file']), NOTE('Best checkpoint by: a metric of the task.'), NOTE('Hyperparameters: each a line; the folded row counts those that differ.')] },
  { id: 'O45', group: 'training', name: 'Compute and limits', kind: 'operation', rest: '',
    fields: [P('Device', ['cpu'], { tell: true, bare: true, hint: 'those the backend finds' }), P('Precision', ['fp32'], { tell: true, bare: true, hint: 'those the backend has' }), N('Random seed', 0, { step: 1 }), N('Threads', null, { min: 1, step: 1, none: 'all' }), N('Time limit', null, { min: 0, none: 'none' }), N('Memory limit', null, { min: 0, none: 'none' }), N('Checkpoints kept', null, { min: 1, step: 1, none: 'all' })] },
  { id: 'O54', group: 'training', name: 'Compute environment', kind: 'view', rest: 'This computer', fields: [], says: 'The backend, its components and devices, and what is not installed, with the command that installs it. Nothing is run from there.' },
  { id: 'O46', group: 'training', name: 'Before it trains', kind: 'operation', rest: '', acts: ['Validate', 'Save without training', ['Train', 'main']],
    says: 'Validate checks the data, the model and the memory without training. On another computer it says what is transferred before anything is; test partitions are not.',
    fields: [P('Trains on', ['This computer', 'Another computer'], { tell: true, bare: true })] },
  { id: 'O49', group: 'training', name: 'Parameter sweep', kind: 'operation', rest: 'Off', acts: [['Create experiments', 'main']],
    fields: [L('Varied parameters', 'Name a parameter', { item: [T('Values', { hint: 'separated by commas' })] }), N('Random combinations', null, { min: 1, step: 1, none: 'all' })] },
  { id: 'O39', group: 'trainings', name: 'Experiments', kind: 'operation', rest: 'None', acts: ['New training…', 'From a file…', 'Train', 'Compare'], fields: [], says: 'Several are marked to train or to compare them. For each: Duplicate…, Export configuration…, Export report…, Delete….' },
  { id: 'O47', group: 'trainings', name: 'While and after it trains', kind: 'view', rest: 'Shown as it runs', acts: ['Stop', 'Continue training from here…'], fields: [],
    says: 'The stage, epoch and step as counts, with the time remaining. A plot per metric with the best epoch, the metrics after the last epoch, the checkpoints, the full configuration and the log.' },
  { id: 'O50', group: 'trainings', name: 'Compare experiments', kind: 'view', rest: 'None marked', acts: ['Export report…'], fields: [], says: 'What differs in their configuration, the best checkpoint on the validation partition, a plot per metric. It says when two used different validation data and cannot be compared.' },
  { id: 'O48', group: 'model', name: 'Export a model', kind: 'operation', rest: '', acts: [['Export', 'main']],
    fields: [P('Checkpoint', ['Best checkpoint'], { tell: true, bare: true, hint: 'or another of the training' }), T('Model identifier'), T('Model version')] },
  { id: 'O51', group: 'model', name: 'Stages, variants and release', kind: 'operation', rest: 'The rungs above', acts: ['Open workflow', 'Show in Model Manager', 'Verify', 'Evaluate on a partition', 'Approve for production', 'Retire model', 'Delete…'],
    says: 'The stages are exported, compatible, evaluated, approved and retired: the rungs of a model above. Verify proves the file with OpenVision’s own runtime. A release needs a reason and is a person’s.',
    fields: [P('Optimized variant', ['None', 'FP16', 'INT8']), T('Reason for the release')] },
  { id: 'O52', group: 'next', name: 'What to label next', kind: 'operation', rest: '', acts: [['Select', 'main']],
    fields: [N('How many', 20, { tell: true, as: (v) => `${v}`, min: 1, step: 1 }), P('Strategy', ['Random'], { tell: true, as: (v) => (v === 'Random' ? 'at random' : String(v)), hint: 'or one of an extension' }), P('Among', () => ['All unannotated samples', 'Samples the filter shows', ...parts().filter((p) => p !== 'Kept for the test')]),
      P('Model', models), P('Second model', models), P('Diversity', ['Not considered', 'Maximize distance', 'One per cluster']), S('Allow near-duplicates'),
      L('Only failures of a study', '', { from: ['Missed something', 'False detection', 'Wrong class', 'Accepted a bad part', 'Rejected a good part', 'Read something else', 'Did not decide'] }), N('Seed', 1, { step: 1 }), T('Name')] },
  { id: 'O53', group: 'next', name: 'A selection to work through', kind: 'view', rest: '', acts: ['Propose annotations', 'Delete'], says: 'For each sample: Annotate, Later, Leave out, Back. Proposing puts the predictions of the model there as unreviewed proposals. Deleting a selection keeps its annotations.',
    fields: [S('Only those still open', true, { tell: true, on: 'Only those still open', off: 'All of the selection' })] },

  // ---- Evaluate ----
  { id: 'O55', group: 'study', name: 'Keep this as a study', kind: 'operation', rest: 'Not kept here', acts: ['Resume', 'Delete', ['New study…', 'main']], says: 'A study is the proof: a frozen version, declared metrics, a report. What this tab shows before it is the open workflow on these pictures.',
    fields: [T('Name'), T('Purpose')] },
  { id: 'O56', group: 'study', name: 'On which samples', kind: 'operation', rest: '', says: 'Locked partitions are marked, and it warns about what using these samples means.',
    fields: [P('Version', ['The newest frozen version'], { hint: 'a frozen version' }), P('Partition', () => ['What is kept for the test', 'All samples', ...parts()], { tell: true, bare: true })] },
  { id: 'O57', group: 'study', name: 'What is evaluated', kind: 'operation', rest: '', says: 'For a workflow: its inputs, configuration variables and what its outputs are stored as, as under Label.',
    fields: [P('Evaluated', ['The open workflow', 'A workflow file', 'A prediction file (jsonl, json)'], { tell: true, bare: true })] },
  { id: 'O58', group: 'study', name: 'Score and decision', kind: 'operation', rest: 'None', says: 'Score: one per image, higher means more likely defective. Decision: the text or yes/no that determines the outcome.',
    fields: [P('Score', () => ['None', ...outputs()]), P('Decision', () => ['None', ...outputs()]), L('Additional outputs', '', { from: outputs }), N('Timeout per run', null, { min: 0, none: 'none' })] },
  { id: 'O59', group: 'study', name: 'Matching and confidence', kind: 'operation', rest: '',
    fields: [N('Minimum overlap (IoU)', 0.5, { tell: true, as: (v) => `IoU ≥ ${v}`, min: 0, max: 1, step: 0.05 }), N('Confidence level', 95, { tell: true, as: (v) => `${v} % confidence`, unit: '%', min: 50, max: 99.9, step: 1 }), N('Bootstrap resamples', 2000, { min: 100, step: 100 })] },
  { id: 'O61', group: 'study', name: 'Acceptance criteria', kind: 'operation', rest: 'None', says: 'A criterion is Passed, Failed, Insufficient evidence or Not applicable.',
    fields: [L('Criteria', '', { auto: 'Criterion', item: [P('Metric', METRICS, { tell: true, bare: true }), N('At least', null, { none: 'no bound' }), N('At most', null, { none: 'no bound' }), N('Minimum parts', 30, { min: 1, step: 1 }), S('Entire confidence interval')] })] },
  { id: 'O67', group: 'study', name: 'Report', kind: 'operation', rest: '', acts: [['Export report…', 'main']],
    fields: [P('Format', ['HTML', 'Markdown', 'CSV', 'JSON'], { tell: true, bare: true, hint: 'or one of an extension' }), T('Conclusion', { long: true, hint: 'in your words' })] },
  { id: 'O62', group: 'results', name: 'The summary in numbers', kind: 'view', rest: 'Under Details', fields: [], here: 'Details, above.',
    says: 'Metric, value, count and confidence interval. The confusion matrix with Abstained and Invalid, where every number lists its results. ROC curve, precision–recall curve, scores by ground truth. The configuration with names, versions and checksums.' },
  { id: 'O63', group: 'results', name: 'Results one by one', kind: 'view', rest: '', acts: ['Select samples to annotate…'], here: 'The mistakes above, each with "Open in the workflow".', says: 'For each result: Run in the workflow, Debug, Show annotations.',
    fields: [P('Which', ['All results', 'False accept', 'False reject', 'Not decided', 'Wrong label', 'Missed detection', 'False detection', 'Misread text', 'Not measured', 'Incorrect conformity decision', 'Run not valid'], { tell: true, bare: true }), P('Sorted by', ['Sample', 'Score', 'Duration', 'Measurement error', 'Overlap'], { tell: true, as: (v) => `by ${String(v).toLowerCase()}` })] },
  { id: 'O64', group: 'results', name: 'Thresholds', kind: 'operation', rest: '', acts: ['Lowest cost', ['Record threshold', 'main']], here: 'The bounds above. Pulling one there does change the workflow, as a step that is undone like any.',
    says: 'Error rates and cost by threshold, with a line to move. Recording a threshold needs a reason and does not change the workflow.',
    fields: [P('Threshold on', ['Image score', 'Score of a class'], { tell: true, bare: true }), P('Class', classes, { when: ['Threshold on', 'Score of a class'] }), S('Include costs', false, { tell: true, on: 'with costs', off: 'costs off' }), N('Cost of a false accept', 10, { when: ['Include costs', true], min: 0 }), N('Cost of a false reject', 1, { when: ['Include costs', true], min: 0 }), T('Reason')] },
  { id: 'O66', group: 'results', name: 'Compare two studies', kind: 'view', rest: '', says: 'On the samples both have: metric, difference and interval; correct in both, incorrect in both, only in one (McNemar); regressions.',
    fields: [P('Compared with', ['Since the last change, here', 'Another completed study'], { tell: true, bare: true })] },
  { id: 'O60', group: 'beyond', name: 'Robustness', kind: 'operation', rest: 'Not tested', acts: [['Test', 'main']], says: 'The results for each condition, and stability over the conditions.',
    fields: [NOTE('Perturbation: those the evaluation has, each with its parameters.'), T('Varied parameter'), T('Values', { hint: 'separated by commas' }), N('Random seed', 1, { step: 1 })] },
  { id: 'O65', group: 'beyond', name: 'Measurement', kind: 'operation', rest: '', acts: ['Import measurements…'],
    fields: [S('Repeatability and reproducibility', true, { tell: true, on: 'Gauge R&R', off: 'No gauge R&R' }), N('Confidence level', 95, { tell: true, as: (v) => `${v} %`, unit: '%', min: 50, max: 99.9, step: 1 }), P('Measurement class', classes), T('Quantity', { value: 'width' }), T('Unit', { value: 'mm' }),
      P('Part ID from', () => ['Not set', ...meta()]), P('Operator from', () => ['Not set', ...meta()]), P('Camera or station from', () => ['Not set', ...meta()]), P('Time from', () => ['Not set', ...meta()]),
      P('Compared', ['Operators', 'Cameras', 'Stations'], { when: ['Repeatability and reproducibility', true] }), P('Study design', ['Crossed', 'Nested', 'Single'], { when: ['Repeatability and reproducibility', true] }), N('Tolerance width', null, { min: 0, none: 'not set' }), S('Linearity'), S('Stability')] },
  { id: 'O68', group: 'beyond', name: 'Optimize parameters', kind: 'operation', rest: '', acts: [['Start the search', 'main']], says: 'A search never sees a locked partition and changes no workflow.',
    fields: [T('Name'), P('Partition', () => ['All that is not locked', ...parts().filter((p) => p !== 'Kept for the test')]), L('Search space', '', { from: settings, item: [N('From', null, { none: 'its least' }), N('To', null, { none: 'its most' })] }),
      L('Objectives', '', { auto: 'Objective', item: [P('Metric', METRICS, { tell: true, bare: true }), P('Aim', ['Improve', 'Minimize', 'Maximize']), P('Over conditions', ['Worst condition', 'Average over conditions', 'Unchanged images only', 'Variation between conditions'])] }),
      N('Trials', 30, { tell: true, as: (v) => `${v} trials`, min: 1, step: 5 }), N('Time limit', null, { min: 0, none: 'none' }), S('Early stopping'), NOTE('Method: those the search has.'), N('Random seed', 1, { tell: true, as: (v) => `seed ${v}`, step: 1 }), N('Maximum failed runs', 5, { unit: '%', min: 0, max: 100, step: 1 })] },
  { id: 'O69', group: 'beyond', name: 'A search and its trials', kind: 'operation', rest: 'None', acts: ['Stop', 'Resume', 'Evaluate on other samples', 'Open workflow with this configuration…', ['Select this configuration', 'main']],
    says: 'Progress and trade-off; the trials with the baseline and the Pareto-optimal; all metrics; a comparison per sample with another trial; how the parameters go together. Selecting a configuration needs a reason. The workflow file is not changed.',
    fields: [N('Additional trials', 20, { min: 1, step: 5 }), T('Reason')] },
];

const same = (a: Val, b: Val) => JSON.stringify(a) === JSON.stringify(b);
const of = <T,>(from: From<T>, c: Ctx): T => (typeof from === 'function' ? (from as (c: Ctx) => T)(c) : from);
/** What a field starts as, where it is read. */
export const start = (f: Field, c: Ctx): Val => of(f.value as From<Val>, c);
export const choices = (f: Extract<Field, { kind: 'pick' }>, c: Ctx): string[] => of(f.options, c);
export const shows = (f: Field, c: Ctx): boolean => !f.when || f.when.slice(1).some((v) => same(c.get(f.when![0]), v as Val));

/** A value alone, where what it is of was said already. */
function plain(f: Field, v: Val): string {
  if (f.kind === 'number') return v === null ? (f.none ?? 'not set') : `${v}${f.unit ? ` ${f.unit}` : ''}`;
  if (f.kind === 'switch') return v ? 'on' : 'off';
  return f.kind === 'pick' || f.kind === 'text' ? String(v).toLowerCase() : says(f, v);
}
/** How one field says its value in a folded row. */
export function says(f: Field, v: Val): string {
  if (f.as) return f.as(v);
  switch (f.kind) {
    case 'pick': return f.bare ? String(v) : `${f.name}: ${v}`;
    case 'switch': return v ? (f.on ?? f.name) : (f.off ?? `${f.name}: off`);
    case 'number': return v === null ? `${f.name}: ${f.none ?? 'not set'}` : `${f.name} ${v}${f.unit ? ` ${f.unit}` : ''}`;
    case 'range': { const [a, b] = v as (number | null)[]; return a == null && b == null ? `${f.name}: any` : `${f.name} ${a ?? '…'} to ${b ?? '…'}${f.unit ? ` ${f.unit}` : ''}`; }
    case 'text': { const t = String(v); return t ? `${f.name}: ${t.length > 28 ? `${t.slice(0, 27)}…` : t}` : `${f.name}: empty`; }
    case 'colour': return `${f.name} ${v}`;
    case 'list': { const items = v as Item[]; return !items.length ? `${f.name}: none` : items.length <= 3 ? `${f.name}: ${items.map((i) => i.name).join(', ')}` : `${items.length} ${f.name.toLowerCase()}`; }
    case 'per': {
      // Each thing that was set says what: its one value, or its fields by name.
      const set = Object.entries(v as Rec).map(([thing, mine]) => `${thing} ${Object.entries(mine as Rec).map(([name, x]) => { const inner = f.fields.find((i) => i.name === name); return !inner ? '' : f.fields.length === 1 ? plain(inner, x) : says(inner, x); }).join(', ')}`);
      return set.length <= 2 ? set.join(', ') : `${f.name}: ${set.length} set`;
    }
    case 'note': return '';
  }
}

class Options {
  /** What was set, by option and by the class it is about. Only what differs from the start is kept. */
  values = $state<Record<string, Rec>>({});
  /** The option that is open. One at a time. */
  open = $state<string | null>(null);
  unfolded = $state<Record<string, boolean>>({});
  /** The class the group "A class in full" is about. */
  cls = $state('');
  finding = $state(false);

  get scope(): string { return data.classes.includes(this.cls) ? this.cls : (data.classes[0] ?? ''); }
  key(o: Option, scope = this.scope): string { return GROUPS[o.group]?.per ? `${o.id}@${scope}` : o.id; }
  ctx(o: Option, scope = this.scope): Ctx { const key = this.key(o, scope); return { scope, get: (name) => this.read(key, o.fields, name) }; }
  /** A field of an option, as it is set or as it starts. */
  read(key: string, fields: Field[], name: string): Val {
    const set = this.values[key]?.[name];
    if (set !== undefined) return set;
    const f = fields.find((x) => x.name === name);
    return f ? start(f, { scope: key.split('@')[1] ?? '', get: (n) => this.read(key, fields, n) }) : null;
  }
  write(o: Option, f: Field, v: Val, scope = this.scope) {
    const key = this.key(o, scope);
    const c = this.ctx(o, scope);
    const now = { ...(this.values[key] ?? {}) };
    f.set?.(c, v);
    // After what else the change did, a value that is the start again is no longer one that was set.
    if (same(v, start(f, c))) delete now[f.name]; else now[f.name] = v;
    const all = { ...this.values };
    if (Object.keys(now).length) all[key] = now; else delete all[key];
    this.values = all;
  }
  /** Whether a part of a class is accepted, said on its chip: it is the class's outcome. */
  accept(cls: string, on: boolean) {
    const o = OPTIONS.find((x) => x.id === 'O5')!;
    this.write(o, o.fields.find((f) => f.name === 'Inspection outcome')!, on ? 'Accept' : 'Unspecified', cls);
  }
  /** The things of a list, wherever it is asked from. */
  items(key: string, name: string): Item[] { return (this.values[key]?.[name] as Item[] | undefined) ?? []; }
  changed(o: Option): number { return Object.keys(this.values[this.key(o)] ?? {}).length; }
  reset(o: Option) {
    const all = { ...this.values };
    const c = this.ctx(o);
    for (const f of o.fields) if (all[this.key(o)]?.[f.name] !== undefined) f.set?.(c, start(f, c));
    delete all[this.key(o)];
    this.values = all;
    data.said = `${o.name}: as it started.`;
  }
  /** What a folded row says: what is always said, and everything that differs from the start. */
  tell(o: Option): string {
    const c = this.ctx(o);
    const set = this.values[this.key(o)] ?? {};
    const parts = o.fields.filter((f) => f.kind !== 'note' && shows(f, c) && (f.tell || set[f.name] !== undefined)).map((f) => says(f, c.get(f.name)));
    return parts.join(' · ') || o.rest;
  }
  in(group: string): Option[] { return OPTIONS.filter((o) => o.group === group); }
  /** To an option from anywhere: its tab, its group unfolded, the row open and in view. */
  go(id: string) {
    const o = OPTIONS.find((x) => x.id === id);
    const g = o && GROUPS[o.group];
    if (!o || !g) return;
    data.tab = g.tab;
    // In Label one group shows at a time.
    const beside = g.tab === 'label' ? Object.fromEntries(Object.entries(GROUPS).filter(([, x]) => x.tab === 'label').map(([name]) => [name, false])) : {};
    this.unfolded = { ...this.unfolded, ...beside, [o.group]: true };
    this.open = id;
    this.finding = false;
    requestAnimationFrame(() => requestAnimationFrame(() => {
      const row = document.querySelector<HTMLElement>(`[data-testid="opt-${id}"]`);
      row?.scrollIntoView({ block: 'center', behavior: 'smooth' });
      row?.querySelector<HTMLElement>('button')?.focus({ preventScroll: true });
    }));
  }
  /** A button of an option. The page carries nothing out; it says what would be used. */
  act(o: Option, label: string) { data.said = `${label.replace('…', '')}: not in this page. It would use what "${o.name}" says: ${this.tell(o) || 'as it started'}.`; }
  /** The options a word finds: in a name, a group, a field, a choice or what it says. */
  find(text: string): { o: Option; where: string; by: string }[] {
    const words = text.trim().toLowerCase().split(/\s+/).filter(Boolean);
    const out: { o: Option; where: string; by: string; rank: number }[] = [];
    for (const o of OPTIONS) {
      const g = GROUPS[o.group]!;
      const c = this.ctx(o);
      const deep = (fs: Field[]): string[] => fs.flatMap((f) => [f.name, ...(f.kind === 'pick' ? choices(f, c) : []), ...(f.kind === 'list' ? deep(f.item ?? []) : []), ...(f.kind === 'per' ? deep(f.fields) : [])]);
      const inside = deep(o.fields);
      const hay = [o.name, g.title, ...inside, o.says ?? '', ...(o.acts ?? []).map((a) => (typeof a === 'string' ? a : a[0]))];
      if (!words.every((w) => hay.some((h) => h.toLowerCase().includes(w)))) continue;
      const named = words.every((w) => o.name.toLowerCase().includes(w));
      const by = named ? '' : (inside.find((h) => words.some((w) => h.toLowerCase().includes(w))) ?? '');
      out.push({ o, where: `${tabName(g.tab)} › ${g.title}`, by, rank: named ? 0 : by ? 1 : 2 });
    }
    return out.sort((a, b) => a.rank - b.rank).slice(0, words.length ? 9 : 0);
  }
}
const TAB: Record<Tab, string> = { setup: 'Set up', label: 'Label', check: 'Check', train: 'Train', evaluate: 'Evaluate' };
export const tabName = (t: Tab) => TAB[t];
export const opts = new Options();
