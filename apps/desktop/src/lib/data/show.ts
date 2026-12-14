// How answers of the dataset service are put into words and charts. What
// is undefined is said to be, never shown as a number.

import type { Condition } from '$lib/bindings/data/Condition';
import type { Header } from '$lib/bindings/data/Header';
import type { FieldValue } from '$lib/bindings/data/FieldValue';
import type { Interval } from '$lib/bindings/data/Interval';
import type { LevelSummary } from '$lib/bindings/data/LevelSummary';
import type { MeasurementReport } from '$lib/bindings/data/MeasurementReport';
import type { Distribution } from '$lib/bindings/data/Distribution';
import type { ResultFilter } from '$lib/bindings/data/ResultFilter';
import type { ScoreDetails } from '$lib/bindings/data/ScoreDetails';
import type { ThresholdAnalysis } from '$lib/bindings/data/ThresholdAnalysis';
import type { VariableReport } from '$lib/bindings/data/VariableReport';
import type { Metric } from '$lib/bindings/Metric';
import type { Plot } from '$lib/bindings/Plot';
import type { PlotSeries } from '$lib/bindings/PlotSeries';

export function number(value: number, digits = 4): string {
  if (Number.isInteger(value)) return String(value);
  return String(Number(value.toPrecision(digits)));
}
export function metric(m: Metric | null | undefined, unit = ''): string {
  if (!m) return '—';
  if ('undefined' in m) return `undefined (${m.undefined.replaceAll('-', ' ')})`;
  return `${number(m.value)}${unit ? ` ${unit}` : ''}`;
}
export const valueOf = (m: Metric | null | undefined): number | null => (m && 'value' in m ? m.value : null);
export function interval(i: Interval | undefined): string {
  return i ? `${number(i.confidence * 100, 3)} %: ${number(i.lower)} to ${number(i.upper)}` : '';
}
export function field(value: FieldValue | undefined): string {
  if (value === undefined) return '';
  if (typeof value === 'object') return `unknown: ${value.unknown}`;
  if (typeof value === 'boolean') return value ? 'yes' : 'no';
  return String(value);
}
export const words = (code: string) => code.replaceAll('_', ' ').replaceAll('-', ' ');
export const percent = (part: number, all: number) => (all > 0 ? `${number((100 * part) / all, 3)} %` : '—');

/** Text typed for a field as its value; `undefined` when it is none. */
export function parseField(kind: string, text: string): FieldValue | null | undefined {
  const t = text.trim();
  if (t === '') return null;
  if (kind === 'integer' || kind === 'number') {
    const n = Number(t);
    return Number.isFinite(n) && (kind === 'number' || Number.isInteger(n)) ? n : undefined;
  }
  if (kind === 'boolean') return t === 'yes' || t === 'true' ? true : t === 'no' || t === 'false' ? false : undefined;
  return t;
}

const line = (id: string, label: string, x: number[], y: (number | null)[], side: 'left' | 'right' = 'left'): PlotSeries => ({ id, label, kind: 'line', side, x, y });

/** A curve over the points both of whose values are defined. */
function curve(id: string, label: string, points: { x: Metric; y: Metric }[]): PlotSeries {
  const at = points.flatMap((p) => ('value' in p.x && 'value' in p.y ? [[p.x.value, p.y.value] as const] : []));
  return line(id, label, at.map((p) => p[0]), at.map((p) => p[1]));
}

export function scorePlots(scores: ScoreDetails): Plot[] {
  const plots: Plot[] = [];
  if (scores.roc.length > 0) {
    plots.push({
      title: 'Detected against falsely rejected (ROC)',
      x_axis: { label: 'good parts rejected' },
      y_axis: { label: 'defective parts found' },
      series: [curve('roc', 'ROC', scores.roc.map((p) => ({ x: p.false_positive_rate, y: p.true_positive_rate })))],
    });
  }
  if (scores.precision_recall.length > 0) {
    plots.push({
      title: 'Precision against recall',
      x_axis: { label: 'recall' },
      y_axis: { label: 'precision' },
      series: [curve('pr', 'Precision', scores.precision_recall.map((p) => ({ x: p.recall, y: { value: p.precision } })))],
    });
  }
  const h = scores.histograms;
  if (h) {
    plots.push({
      title: 'Scores by what is known',
      x_axis: { label: 'score' },
      y_axis: { label: 'samples' },
      series: Object.entries(h.classes).map(([name, c]) => ({
        id: name,
        label: name,
        kind: 'bars' as const,
        side: 'left' as const,
        x: c.bins.map((_, i) => h.lower + (i + 0.5) * h.bin_width),
        y: [...c.bins],
      })),
    });
  }
  return plots;
}

/** How the main numbers change with the condition of a robustness study. */
export function levelPlot(levels: LevelSummary[]): Plot[] {
  const by = levels.map((l, i) => l.value ?? i);
  const ids = ['acceptance.false_acceptance', 'acceptance.false_rejection', 'labels.accuracy', 'objects.recall', 'objects.precision', 'acceptance.agreement'];
  const series = ids.flatMap((id) => {
    const at = levels.map((l) => l.metrics.find((m) => m.id === id));
    const name = at.find((m) => m)?.name;
    return name ? [line(id, name, by, at.map((m) => valueOf(m?.value)))] : [];
  });
  if (series.length === 0) return [];
  return [{ title: 'How it holds', x_axis: { label: 'condition' }, y_axis: { label: 'share' }, series }];
}

/** Shares in one plot and what they cost in another: they have no scale in common. */
export function thresholdPlots(a: ThresholdAnalysis): Plot[] {
  const x = a.points.map((p) => p.threshold);
  const cost = a.points.map((p) => valueOf(p.cost));
  const series = [
    line('acceptance', 'defective accepted', x, a.points.map((p) => valueOf(p.false_acceptance.metric))),
    line('rejection', 'good rejected', x, a.points.map((p) => valueOf(p.false_rejection.metric))),
    line('precision', 'precision', x, a.points.map((p) => valueOf(p.precision.metric))),
    line('recall', 'recall', x, a.points.map((p) => valueOf(p.recall.metric))),
  ];
  const shares: Plot = {
    title: 'What each threshold would mean',
    x_axis: { label: 'threshold' },
    y_axis: { label: 'share' },
    series,
  };
  if (cost.every((c) => c === null)) return [shares];
  return [shares, { title: 'What it would cost', x_axis: { label: 'threshold' }, y_axis: { label: 'cost per part' }, series: [line('cost', 'cost', x, cost)] }];
}

/** Readings against their references, and what stability was looked at. */
export interface SampledPlot {
  plot: Plot;
  /** By series: the sample each of its points is from, where one is known. */
  samples: Record<string, (string | undefined)[]>;
}
export function measurementPlots(r: MeasurementReport): SampledPlot[] {
  const plots: SampledPlot[] = [];
  const pairs = r.records.filter((m) => m.measured !== undefined && m.reference !== undefined);
  if (pairs.length > 0) {
    plots.push({ samples: { error: pairs.map((m) => m.sample) }, plot: {
      title: 'Error against the reference',
      x_axis: { label: 'reference', unit: r.unit },
      y_axis: { label: 'measured − reference', unit: r.unit },
      series: [{ id: 'error', label: 'error', kind: 'points', side: 'left', x: pairs.map((m) => m.reference!), y: pairs.map((m) => m.measured! - m.reference!) }],
      levels: [{ value: 0, side: 'left', label: 'none' }],
    } });
  }
  const read = r.records.filter((m) => m.measured !== undefined);
  if (read.length > 0) {
    const parts = [...new Set(read.map((m) => m.part))];
    const by = new Map<string, typeof read>();
    for (const m of read) {
      const who = m.operator ?? m.camera ?? m.station ?? 'readings';
      by.set(who, [...(by.get(who) ?? []), m]);
    }
    plots.push({ samples: Object.fromEntries([...by].map(([who, all]) => [who, all.map((m) => m.sample)])), plot: {
      title: 'Readings by part',
      x_axis: { label: 'part, in the order of the table' },
      y_axis: { label: r.quantity, unit: r.unit },
      series: [...by].map(([who, all]) => ({
        id: who,
        label: who,
        kind: 'points' as const,
        side: 'left' as const,
        x: all.map((m) => parts.indexOf(m.part) + 1),
        y: all.map((m) => m.measured!),
      })),
      levels: [
        ...(r.lower === undefined ? [] : [{ value: r.lower, side: 'left' as const, label: 'lower limit' }]),
        ...(r.upper === undefined ? [] : [{ value: r.upper, side: 'left' as const, label: 'upper limit' }]),
      ],
    } });
  }
  return plots;
}

/** Which results are asked for, in words. */
export function describeResults(f: ResultFilter, name: (cls: string) => string): string {
  switch (f.is) {
    case 'expected':
      return f.class === null ? 'not labelled' : `it is ${name(f.class)}`;
    case 'predicted':
      return f.class === null ? 'nothing said' : `said to be ${name(f.class)}`;
    case 'score_between':
      return `score ${number(f.lower)} to ${number(f.upper)}`;
    case 'state':
      return `run ${words(f.state)}`;
    case 'samples':
      return f.samples.length === 1 ? f.samples[0]! : `${f.samples.length} samples`;
    case 'partition':
      return `in ${f.partition}`;
    case 'group':
      return `group ${f.group}`;
    case 'measurement_error':
      return `${name(f.class)} off by ${number(f.at_least)} or more`;
    case 'accepted':
      return `${f.expected ?? 'unknown'}, said ${f.predicted ?? 'nothing'}`;
    default:
      return RESULT_KINDS.find((k) => k.is === f.is)?.text ?? words(f.is);
  }
}
export const RESULT_KINDS: { is: ResultFilter['is']; text: string }[] = [
  { is: 'false_acceptance', text: 'defective, accepted' },
  { is: 'false_rejection', text: 'good, rejected' },
  { is: 'undecided', text: 'not decided' },
  { is: 'wrong_label', text: 'wrong label' },
  { is: 'missed', text: 'something missed' },
  { is: 'false_finding', text: 'something found that is not there' },
  { is: 'wrong_text', text: 'text read wrongly' },
  { is: 'not_measured', text: 'not measured' },
  { is: 'wrong_decision', text: 'wrong conformity' },
  { is: 'invalid', text: 'run not valid' },
];

/** The histogram of a numeric variable, a series per group. */
export function distributionPlot(v: VariableReport): Plot {
  const middle = v.edges.slice(1).map((e, i) => (e + v.edges[i]!) / 2);
  return {
    title: v.variable.name,
    x_axis: { label: v.variable.name, ...(v.variable.unit ? { unit: v.variable.unit } : {}) },
    y_axis: { label: 'samples' },
    series: v.groups.map((g: Distribution) => ({
      id: g.group ?? 'all',
      label: g.group ?? 'all',
      kind: 'bars',
      side: 'left',
      x: middle,
      y: g.histogram,
    })),
  };
}

/** An identifier made from a name: lower case letters, digits and dashes. */
export const identifier = (name: string) =>
  name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-|-$/g, '');

/** A condition in words. */
export function describeCondition(c: Condition, header: Header): string {
  const between = (a?: number, b?: number) => `${a ?? '…'} to ${b ?? '…'}`;
  const again = (of: Condition) => describeCondition(of, header);
  switch (c.is) {
    case 'all':
      return c.of.map(again).join(' and ');
    case 'any':
      return c.of.map(again).join(' or ');
    case 'not':
      return `not (${again(c.of)})`;
    case 'text':
      return `“${c.contains}”`;
    case 'tag':
      return `tag ${c.tag}`;
    case 'partition':
      return c.partition === undefined ? 'in no partition' : `in ${c.partition}`;
    case 'group':
      return c.group === undefined ? 'no group' : `group ${c.group}`;
    case 'status':
      return words(c.status);
    case 'derived':
      return 'derived from another';
    case 'origin':
      return `from ${c.origin}`;
    case 'listed':
      return `${c.samples.length} listed`;
    case 'grouped':
      return `${c.by} = ${c.value ?? 'none'}`;
    case 'size':
      return `size ${between(c.minimum_width, c.maximum_width)} × ${between(c.minimum_height, c.maximum_height)}`;
    case 'annotations': {
      const f = c.filter;
      const parts = [f.class ? (header.schema.classes.find((k) => k.id === f.class)?.name ?? f.class) : 'annotation'];
      if (f.state) parts.push(words(f.state));
      if (f.source) parts.push(`by ${f.source}`);
      if (f.truth !== undefined) parts.push(f.truth ? 'confirmed' : 'unconfirmed');
      if (f.quantity) parts.push(f.quantity);
      if (f.minimum_score !== undefined || f.maximum_score !== undefined) parts.push(`score ${between(f.minimum_score, f.maximum_score)}`);
      if (f.minimum_value !== undefined || f.maximum_value !== undefined) parts.push(`value ${between(f.minimum_value, f.maximum_value)}`);
      return parts.join(', ');
    }
    case 'field': {
      const name = header.fields.find((f) => f.id === c.field)?.name ?? c.field;
      const v = c.value;
      if (v.test === 'one_of') return `${name} = ${v.values.map(field).join(' or ')}`;
      if (v.test === 'between') return `${name} ${between(v.minimum, v.maximum)}`;
      if (v.test === 'during') return `${name} ${v.from ?? '…'} to ${v.to ?? '…'}`;
      if (v.test === 'contains') return `${name} contains “${v.text}”`;
      return `${name} is ${v.test}`;
    }
  }
}

/** The values with one set, or without it. */
export function withValue(values: Record<string, FieldValue>, id: string, value: FieldValue | null): Record<string, FieldValue> {
  const { [id]: _, ...rest } = values;
  return value === null ? rest : { ...rest, [id]: value };
}
