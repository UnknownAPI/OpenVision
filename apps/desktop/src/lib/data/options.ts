// Every setting of Set up, Label and Check beyond the usual way, described as
// data: where it stands, what it is called and found by, what holds now, and
// what a change means. The pages list them from here, the command palette
// finds them here, and a test keeps every one of them reachable
// (docs/specifications/m9.4-live-workflow-and-dataset.md, Appendix A).

import type { ClassDefinition } from '$lib/bindings/data/ClassDefinition';
import type { DataModel, DataTab } from '$lib/state/data.svelte';
import type { CheckPart, Settings } from '$lib/state/studio-forms.svelte';
import { fileName } from '$lib/format';
import { OUTCOMES, roleName, rules } from './classes';
import { describeCondition, titled } from './show';

export const GROUPS = {
  pictures: { tab: 'setup', title: 'More about bringing pictures in' },
  class: { tab: 'setup', title: 'A class in full' },
  divide: { tab: 'setup', title: 'More about dividing' },
  dataset: { tab: 'setup', title: 'The dataset itself' },
  shown: { tab: 'label', title: 'Which pictures are shown' },
  suggest: { tab: 'label', title: 'More about where suggestions come from' },
  many: { tab: 'label', title: 'Many at once, and shapes' },
  check: { tab: 'check', title: 'What Check looks at' },
} as const satisfies Record<string, { tab: DataTab; title: string }>;
export type GroupId = keyof typeof GROUPS;

/** What a change means. */
export const EFFECTS = {
  dataset: 'Changes the dataset at once. Undo takes it back.',
  operation: 'Kept for the next time. Nothing happens before its button.',
  view: 'Changes only what is shown.',
} as const;

export interface Option {
  id: string;
  /** Its number in the specification. */
  code: string;
  group: GroupId;
  name: string;
  /** Other words it is found by: its fields and their choices. */
  also: string;
  effect: keyof typeof EFFECTS;
  /** What holds now, in a few words. */
  says: (data: DataModel) => string;
  /** Whether that is something else than it started with. */
  differs?: (data: DataModel) => boolean;
  /** As it started. */
  reset?: (data: DataModel) => unknown;
}

/** An option of a form: it knows by itself how it started. */
function kept<T extends object>(of: (data: DataModel) => Settings<T>, ...keys: (keyof T)[]): Pick<Option, 'differs' | 'reset'> {
  return { differs: (data) => of(data).differs(...keys), reset: (data) => of(data).reset(...keys) };
}
const list = (...parts: (string | false | null | undefined)[]) => parts.filter(Boolean).join(' · ');
const header = (data: DataModel) => data.overview!.header;
const count = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
const variable = (data: DataModel, id: string) => (data.overview!.variables.find((v) => v.id === id)?.name ?? id).toLowerCase();
const parameters = (values: Record<string, unknown>) => Object.keys(values).length;
const title = (data: DataModel, id: string) => data.contributions.find((c) => c.id === id)?.title ?? id;

/** The class the options of one class are about: the one looked at, else the first. */
export const classOf = (data: DataModel): ClassDefinition | null => {
  const all = data.overview?.header.schema.classes ?? [];
  return all.find((c) => c.id === data.classShown) ?? all[0] ?? null;
};
const ofClass = (says: (c: ClassDefinition, data: DataModel) => string) => (data: DataModel) => {
  const c = classOf(data);
  return c ? says(c, data) : 'No class yet';
};

/** What a check found, in a few words; nothing while it was not made. */
export function found(data: DataModel, part: CheckPart): string {
  const r = data.reports;
  const state = data.forms.check.state(part);
  if (state === 'none') return data.forms.check.lacks[part] ? 'It could not run' : '';
  if (state === 'old') return 'Out of date';
  if (part === 'check') return r.check!.found.errors + r.check!.found.warnings === 0 ? 'Nothing found' : list(count(r.check!.found.errors, 'error'), count(r.check!.found.warnings, 'warning'));
  if (part === 'quality') return count(r.quality!.found.findings.length, 'finding');
  if (part === 'duplicates') return r.duplicates!.found.group_count === 0 ? 'None found' : count(r.duplicates!.found.group_count, 'group');
  if (part === 'associations') return count(r.associations!.found.findings.length, 'finding');
  if (part === 'agreement') return `${count(r.agreement!.found.samples, 'sample')} compared`;
  if (part === 'explore') return count(r.explore!.found.report.unusual.length, 'outlier');
  if (part === 'leakage') return count(r.leakage!.found.findings.length, 'finding');
  return r.analyze!.found.summary;
}

const imports = (data: DataModel) => data.forms.import.set;
const split = (data: DataModel) => data.forms.split.set;
const exports = (data: DataModel) => data.forms.export.set;
const suggest = (data: DataModel) => data.forms.suggest.set;
const check = (data: DataModel) => data.forms.check.set;

const EXISTING = { replace_same: 'Replace suggestions of this workflow', keep: 'Keep all', only_unannotated: 'Skip annotated samples' };
const DUPLICATES = { skip: 'duplicates skipped', merge: 'duplicates merged', add: 'duplicates imported as new' };
const SOURCES: Record<string, string> = { '': 'all sources', classical: 'classical workflow', model: 'model', propagation: 'look-alikes and propagation', import: 'import' };

export const OPTIONS: readonly Option[] = [
  // Set up -------------------------------------------------------------------
  {
    id: 'import-source',
    code: 'O1',
    group: 'pictures',
    name: 'Where the pictures come from',
    also: 'folder file format COCO YOLO CSV detect automatically file patterns parameters include',
    effect: 'operation',
    says: (d) => {
      const [form, s] = [d.forms.import, imports(d).now];
      return list(form.source === null ? 'A folder' : fileName(form.source), s.format ? title(d, s.format) : 'format detected automatically', s.include.trim() !== '' && 'only some files', parameters(s.parameters) > 0 && `${count(parameters(s.parameters), 'parameter')} set`);
    },
    ...kept(imports, 'format', 'include', 'parameters'),
  },
  {
    id: 'import-assign',
    code: 'O2',
    group: 'pictures',
    name: 'How imported samples are assigned',
    also: 'partition duplicate images skip merge group by folder file name field tags link in place confirmed ground truth',
    effect: 'operation',
    says: (d) => {
      const s = imports(d).now;
      const partition = header(d).partitions.find((p) => p.id === s.partition)?.name;
      return list(partition ? `All into ${partition}` : 'Partition as the files say', DUPLICATES[s.duplicates], s.grouping ? `grouped by ${{ folder: 'folder', name: 'file name', field: 'field' }[s.grouping]}` : 'no grouping', s.tags.trim() !== '' && 'tagged', s.link && 'linked in place', s.confirmed && 'annotations confirmed');
    },
    ...kept(imports, 'partition', 'duplicates', 'grouping', 'separator', 'parts', 'groupField', 'tags', 'link', 'confirmed'),
  },
  { id: 'import-preview', code: 'O3', group: 'pictures', name: 'Preview before import', also: 'report class mapping messages', effect: 'operation', says: (d) => (d.forms.import.report ? (d.forms.import.report.done ? 'Always · the last one was imported' : `Always · ${count(d.forms.import.report.added, 'sample')} would come in`) : 'Always') },
  {
    id: 'class-kind',
    code: 'O4',
    group: 'class',
    name: 'Kind of class',
    also: 'annotation type classification object region ignored background geometry rectangle polygon mask classifications per sample single several multiclass multi-label',
    effect: 'dataset',
    says: ofClass((c, d) => list(roleName(c.role), c.role === 'label' ? (header(d).schema.single_label ? 'one per sample' : 'several per sample') : c.types?.length ? c.types.map((t) => d.app.types.get(t)?.display_name ?? t).join(', ') : 'any geometry')),
  },
  {
    id: 'class-meaning',
    code: 'O5',
    group: 'class',
    name: 'Name, colour and what it means',
    also: 'rename description parent class inspection outcome accept reject rework review',
    effect: 'dataset',
    says: ofClass((c, d) => list(c.name, c.role === 'label' && `outcome ${OUTCOMES.find((o) => o.outcome === c.acceptance)?.name ?? 'Unspecified'}`, c.parent && `under ${d.className(c.parent)}`)),
  },
  { id: 'class-landmarks', code: 'O6', group: 'class', name: 'Landmarks', also: 'skeleton points keypoints connections', effect: 'dataset', says: ofClass((c) => c.skeleton?.points.map((p) => p.name).join(', ') || (c.role === 'object' ? 'None' : 'Only for objects')) },
  { id: 'class-extra', code: 'O7', group: 'class', name: 'Additional data', also: 'ground truth measurement transcription text attributes', effect: 'dataset', says: ofClass((c) => list(c.measurement && 'Measurement', c.text && 'Transcription', !!c.attributes?.length && count(c.attributes.length, 'attribute')) || 'None') },
  { id: 'class-rules', code: 'O8', group: 'class', name: 'Validation rules', also: 'count per sample area maximum overlap IoU minimum maximum', effect: 'dataset', says: ofClass((c) => rules(c) || 'None') },
  { id: 'class-end', code: 'O9', group: 'class', name: 'Deprecate or delete', also: 'retire reinstate remove class reassign annotations', effect: 'dataset', says: ofClass((c) => (c.retired ? 'Deprecated' : 'In use')) },
  {
    id: 'partitions',
    code: 'O12',
    group: 'divide',
    name: 'Partitions',
    also: 'training validation test reference lock unlock new partition purpose',
    effect: 'dataset',
    says: (d) => header(d).partitions.map((p) => `${p.name}${p.locked ? ' (locked)' : ''}`).join(', ') || 'None',
  },
  {
    id: 'split',
    code: 'O13',
    group: 'divide',
    name: 'How samples are split',
    also: 'method random stratified by time seed shares keep together reassign',
    effect: 'operation',
    says: (d) => {
      const s = split(d).now;
      const by = s.by === 'class' ? 'class' : (header(d).fields.find((f) => `field:${f.id}` === s.by)?.name ?? s.by);
      return list(s.method === 'stratified' ? `Stratified · by ${by}` : s.method === 'temporal' ? 'By time' : 'Random', s.method !== 'temporal' && `seed ${s.seed}`, s.together.length > 0 && `${count(s.together.length, 'field')} kept together`, s.reassign && 'reassigns all');
    },
    ...kept(split, 'method', 'by', 'time', 'seed', 'shares', 'together', 'reassign'),
  },
  { id: 'leakage', code: 'O14', group: 'divide', name: 'Data leakage', also: 'near-duplicates same part in two partitions', effect: 'operation', says: (d) => list(split(d).now.near ? 'Near-duplicates included' : 'Identical images only', found(d, 'leakage')), ...kept(split, 'near') },
  { id: 'about', code: 'O10', group: 'dataset', name: 'About the dataset', also: 'name description license owner source attribution', effect: 'dataset', says: (d) => list(header(d).name || 'No name', header(d).license) },
  { id: 'fields', code: 'O11', group: 'dataset', name: 'Sample metadata', also: 'fields camera line exposure timestamp choice unit', effect: 'dataset', says: (d) => header(d).fields.map((f) => f.name).join(', ') || 'No field' },
  { id: 'versions', code: 'O15', group: 'dataset', name: 'Versions', also: 'frozen compare restore check files integrity draft', effect: 'dataset', says: (d) => list(d.version ?? 'The draft', d.overview!.versions.length > 0 && `${count(d.overview!.versions.length, 'version')} frozen`) },
  {
    id: 'export',
    code: 'O16',
    group: 'dataset',
    name: 'Export samples',
    also: 'format COCO YOLO CSV purpose include images unconfirmed annotations write folder',
    effect: 'operation',
    says: (d) => {
      const s = exports(d).now;
      return list(title(d, s.format), `for ${titled(s.purpose).toLowerCase()}`, s.images ? 'with images' : 'without images', s.unconfirmed && 'with unconfirmed annotations');
    },
    ...kept(exports, 'format', 'parameters', 'images', 'unconfirmed', 'purpose'),
  },
  { id: 'export-training', code: 'O17', group: 'dataset', name: 'Export training data', also: 'task contract manifest training validation external program', effect: 'operation', says: (d) => list(titled(exports(d).now.task), d.version === null && 'needs a frozen version'), ...kept(exports, 'task', 'train', 'validation') },
  { id: 'author', code: 'O18', group: 'dataset', name: 'Author, and leaving the dataset', also: 'your name close dataset return to the workflow', effect: 'view', says: (d) => d.author || 'No name' },

  // Label --------------------------------------------------------------------
  {
    id: 'filter',
    code: 'O19',
    group: 'shown',
    name: 'Find and filter samples',
    also: 'search text annotation status partition tag group measurement derived field score',
    effect: 'view',
    says: (d) => list(d.search.trim() !== '' && `“${d.search.trim()}”`, ...d.conditions.map((c) => describeCondition(c, header(d)))) || 'No filter',
    differs: (d) => d.asked.length > 0,
    reset: (d) => {
      d.search = '';
      return d.filter([]);
    },
  },
  {
    id: 'order',
    code: 'O20',
    group: 'shown',
    name: 'Order, grouping and saved views',
    also: 'sort descending group by save view',
    effect: 'view',
    says: (d) => list(d.sort[0] ? `By ${name(d, d.sort[0].by)}${d.sort[0].descending ? ', descending' : ''}` : 'Import order', d.groupBy ? `grouped by ${name(d, d.groupBy)}` : 'no grouping', header(d).views.length > 0 && count(header(d).views.length, 'saved view')),
    differs: (d) => d.sort.length > 0 || d.groupBy !== null,
    reset: async (d) => {
      if (d.groupBy !== null) await d.group(null);
      if (d.sort.length > 0) await d.order([]);
    },
  },
  { id: 'suggest-scope', code: 'O21', group: 'suggest', name: 'Which samples a suggestion is for', also: 'selected matching the filter entire dataset', effect: 'view', says: (d) => (d.selectedCount <= 1 && d.asked.length === 0 ? 'The entire dataset' : d.forms.suggest.scope) },
  {
    id: 'suggest-workflow',
    code: 'O22',
    group: 'suggest',
    name: 'Another workflow as the source',
    also: 'choose workflow model file propose',
    effect: 'operation',
    says: (d) => (d.proposing.path === null ? 'The open workflow' : list(d.proposing.face?.name || fileName(d.proposing.path), d.proposing.face?.uses_model && 'uses a model')),
    differs: (d) => d.proposing.path !== null,
    reset: (d) => d.proposing.forget(),
  },
  {
    id: 'suggest-inputs',
    code: 'O23',
    group: 'suggest',
    name: 'What its inputs get',
    also: 'image source image metadata field constant assign input',
    effect: 'operation',
    says: (d) => {
      const c = d.proposing;
      if (!c.face) return 'The image';
      return c.missing.length > 0 ? `Not assigned: ${c.missing.join(', ')}` : c.face.inputs.map((i) => `${i.id}: ${c.inputs[i.id] ? INPUTS[c.inputs[i.id]!.from] : 'default value'}`).join(', ') || 'It has no input';
    },
    differs: (d) => d.proposing.face !== null && JSON.stringify(d.proposing.inputs) !== JSON.stringify(d.proposing.usual),
    reset: (d) => (d.proposing.inputs = d.proposing.usual),
  },
  {
    id: 'suggest-variables',
    code: 'O24',
    group: 'suggest',
    name: 'Configuration variables',
    also: 'threshold modified values',
    effect: 'operation',
    says: (d) => (parameters(d.proposing.variables) > 0 ? `${parameters(d.proposing.variables)} modified` : 'None modified'),
    differs: (d) => parameters(d.proposing.variables) > 0,
    reset: (d) => (d.proposing.variables = {}),
  },
  {
    id: 'suggest-outputs',
    code: 'O25',
    group: 'suggest',
    name: 'What each output is stored as',
    also: 'output mapping annotations metadata field measurement class minimum score text mask encoding',
    effect: 'operation',
    says: (d) => Object.entries(d.proposing.becomes).map(([o, t]) => `${o}: ${t.as === 'annotations' ? (t.class ? d.className(t.class) : 'the class it names') : t.as === 'field' ? 'metadata' : 'measurement'}`).join(', ') || 'Not stored',
    differs: (d) => parameters(d.proposing.becomes) > 0,
    reset: (d) => (d.proposing.becomes = {}),
  },
  { id: 'suggest-existing', code: 'O26', group: 'suggest', name: 'Labels and suggestions that are there already', also: 'existing replace keep skip annotated', effect: 'operation', says: (d) => EXISTING[suggest(d).now.existing], ...kept(suggest, 'existing') },
  {
    id: 'suggest-preview',
    code: 'O27',
    group: 'suggest',
    name: 'Preview before anything is stored',
    also: 'proposals counts problems left out locked create',
    effect: 'operation',
    says: (d) => {
      const p = d.reports.proposal?.found;
      return p ? `Always · ${count(p.proposal.annotations, 'suggestion')} ${p.stored ? 'stored' : 'found, not stored'}` : 'Always';
    },
  },
  {
    id: 'suggest-parameters',
    code: 'O30',
    group: 'suggest',
    name: 'Parameters of a format or a step',
    also: 'find a parameter modified only reset advanced import export analysis',
    effect: 'operation',
    says: (d) => {
      const n = parameters(imports(d).now.parameters) + parameters(exports(d).now.parameters) + parameters(check(d).now.parameters);
      return n > 0 ? `${n} modified` : 'Defaults';
    },
    differs: (d) => imports(d).differs('parameters') || exports(d).differs('parameters') || check(d).differs('parameters'),
    reset: (d) => {
      imports(d).reset('parameters');
      exports(d).reset('parameters');
      check(d).reset('parameters');
    },
  },
  {
    id: 'review-many',
    code: 'O29',
    group: 'many',
    name: 'Review many at once',
    also: 'bulk accept reject mark for review class source score minimum maximum',
    effect: 'operation',
    says: (d) => {
      const s = suggest(d).now;
      return list(s.cls ? d.className(s.cls) : 'All classes', SOURCES[s.source], s.least === null && s.most === null ? 'any score' : `score ${s.least ?? '…'} to ${s.most ?? '…'}`);
    },
    ...kept(suggest, 'cls', 'source', 'least', 'most'),
  },
  {
    id: 'propagate',
    code: 'O28',
    group: 'many',
    name: 'Carry shapes from one sample to the others',
    also: 'propagate source sample alignment offset registration transform direction',
    effect: 'operation',
    says: (d) => {
      const s = suggest(d).now;
      return list(s.from && `From ${s.from}`, s.by === 'matrix' ? `Known offset · ${s.dx} · ${s.dy} px` : 'Registration by a workflow');
    },
    ...kept(suggest, 'from', 'by', 'dx', 'dy', 'output', 'inverse'),
  },

  // Check --------------------------------------------------------------------
  {
    id: 'check-scope',
    code: 'O31',
    group: 'check',
    name: 'Which samples are looked at',
    also: 'filter all matching',
    effect: 'view',
    says: (d) => (d.forms.check.filtered ? `${count(d.total, 'sample')} matching the filter` : `All ${d.forms.check.count}`),
    ...kept(check, 'scope'),
  },
  { id: 'check-check', code: 'O32', group: 'check', name: 'Rule checks', also: 'errors warnings missing label overlapping outside image', effect: 'operation', says: (d) => list('Run by itself', found(d, 'check')) },
  { id: 'check-quality', code: 'O33', group: 'check', name: 'Distribution', also: 'balance classes brightness contrast sharpness size histogram group by', effect: 'operation', says: (d) => list(check(d).now.by ? `Grouped by ${variable(d, check(d).now.by)}` : 'Not grouped', found(d, 'quality')), ...kept(check, 'by') },
  { id: 'check-duplicates', code: 'O34', group: 'check', name: 'Duplicate images', also: 'near-duplicates identical intended repeats', effect: 'operation', says: (d) => list(check(d).now.near ? 'Near-duplicates included' : 'Identical images only', found(d, 'duplicates')), ...kept(check, 'near') },
  {
    id: 'check-associations',
    code: 'O35',
    group: 'check',
    name: 'Confounding',
    also: 'association correlation shortcut predicted variable camera lighting label outcome partition',
    effect: 'operation',
    says: (d) => {
      const t = check(d).now.target;
      return list(`Predicted variable: ${t.startsWith('class:') ? `presence of ${d.className(t.slice(6))}` : t === 'acceptance' ? 'inspection outcome' : t}`, found(d, 'associations'));
    },
    ...kept(check, 'target'),
  },
  {
    id: 'check-agreement',
    code: 'O36',
    group: 'check',
    name: 'Annotators',
    also: 'agreement kappa two people first second annotator',
    effect: 'operation',
    says: (d) => list(d.forms.check.ready('agreement') ? `${check(d).now.first.trim()} and ${check(d).now.second.trim()}` : 'Not run: it needs two names', found(d, 'agreement')),
    ...kept(check, 'first', 'second'),
  },
  { id: 'check-explore', code: 'O37', group: 'check', name: 'Similarity and outliers', also: 'map unusual representative similar to doubtful label embedding', effect: 'operation', says: (d) => list(check(d).now.vectors === 'picture' ? 'Compared by image thumbnail' : 'Compared by brightness, contrast, sharpness', check(d).now.similar.trim() !== '' && `similar to ${check(d).now.similar.trim()}`, found(d, 'explore')), ...kept(check, 'vectors', 'similar') },
  { id: 'check-analyze', code: 'O38', group: 'check', name: 'More analyses', also: 'extension analyzer parameters', effect: 'operation', says: (d) => list(check(d).now.analyzer ? title(d, check(d).now.analyzer) : 'None selected', found(d, 'analyze')), ...kept(check, 'analyzer', 'parameters') },
];

const INPUTS: Record<string, string> = { image: 'the image', source_image: 'the source image', field: 'a metadata field', value: 'a constant', positive_points: 'points', negative_points: 'points', box: 'a box', mask: 'an area' };
function name(data: DataModel, by: string): string {
  return header(data).fields.find((f) => `field:${f.id}` === by)?.name ?? by;
}

/** What an option is called and where it stands. */
export function optionOf(id: string): (Option & { tab: DataTab }) | null {
  const option = OPTIONS.find((o) => o.id === id);
  return option ? { ...option, tab: GROUPS[option.group].tab } : null;
}
export const optionsIn = (group: GroupId): readonly Option[] => OPTIONS.filter((o) => o.group === group);
