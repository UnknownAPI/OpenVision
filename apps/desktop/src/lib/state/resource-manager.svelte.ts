// Resource files beside workflows (ADR 0042, ADR 0057): create one from a
// source file of another kind (a model file becoming a model resource),
// check the files the document's loader nodes read, reference a file and
// replace the one a node reads. Generic: what can be created, from which
// files and with which options comes from the catalog's resource formats
// (their source and its options' JSON Schema); the backend does every file
// operation and every check, and the frontend keeps no model of its own.

import type { CatalogResourceFormat } from '$lib/bindings/CatalogResourceFormat';
import type { ResourceComparison } from '$lib/bindings/ResourceComparison';
import type { ResourceInfo } from '$lib/bindings/ResourceInfo';
import type { ResourceSummary } from '$lib/bindings/ResourceSummary';
import type { ResourceUse } from '$lib/bindings/ResourceUse';
import type { SourcePreset } from '$lib/bindings/SourcePreset';
import { toBackendError } from '$lib/backend/api';
import type { AppModel } from './app.svelte';

/** How a field of the options is edited, from its JSON Schema. */
export type FieldKind = 'text' | 'choice' | 'lines' | 'numbers' | 'json' | 'number' | 'flag';

export interface OptionField {
  /** The dotted path of the field (`preprocessing.resize.mode`). */
  key: string;
  /** The same as a list of property names. */
  path: string[];
  /** The last property name. */
  label: string;
  kind: FieldKind;
  description: string;
  /**
   * Required by the schema. A nested field is required only when its
   * object is given at all; the backend checks that.
   */
  required: boolean;
  choices: string[];
  /** The schema's default, shown as a hint and never sent. */
  placeholder: string;
}

/** A heading in the form: an object whose fields follow it. */
export interface OptionGroup {
  key: string;
  depth: number;
  description: string;
}

interface JsonSchema {
  type?: string;
  enum?: unknown[];
  description?: string;
  default?: unknown;
  items?: JsonSchema;
  properties?: Record<string, JsonSchema>;
  required?: string[];
}

/**
 * The fields of an options schema, in its order. An object with declared
 * properties is expanded into its own fields (metadata-driven forms, ADR
 * 0058); an object without them (a free map) is edited as JSON.
 */
export function optionFields(schema: unknown): OptionField[] {
  const out: OptionField[] = [];
  const walk = (s: JsonSchema, prefix: string[]) => {
    const required = new Set(s.required ?? []);
    for (const [name, p] of Object.entries(s.properties ?? {})) {
      const path = [...prefix, name];
      if (p.type === 'object' && p.properties && Object.keys(p.properties).length > 0) {
        walk(p, path);
        continue;
      }
      const numeric = (t?: string) => t === 'number' || t === 'integer';
      const kind: FieldKind = p.enum
        ? 'choice'
        : p.type === 'array'
          ? numeric(p.items?.type)
            ? 'numbers'
            : 'lines'
          : p.type === 'object'
            ? 'json'
            : numeric(p.type)
              ? 'number'
              : p.type === 'boolean'
                ? 'flag'
                : 'text';
      out.push({
        key: path.join('.'),
        path,
        label: name,
        kind,
        description: p.description ?? '',
        required: required.has(name),
        choices: (p.enum ?? []).map(String),
        placeholder: p.default === undefined ? '' : typeof p.default === 'string' ? p.default : JSON.stringify(p.default),
      });
    }
  };
  walk((schema ?? {}) as JsonSchema, []);
  return out;
}

/** The object headings of an options schema, by the dotted key of the object. */
export function optionGroups(schema: unknown): Map<string, OptionGroup> {
  const groups = new Map<string, OptionGroup>();
  const walk = (s: JsonSchema, prefix: string[]) => {
    for (const [name, p] of Object.entries(s.properties ?? {})) {
      if (p.type === 'object' && p.properties && Object.keys(p.properties).length > 0) {
        const path = [...prefix, name];
        groups.set(path.join('.'), { key: path.join('.'), depth: path.length, description: p.description ?? '' });
        walk(p, path);
      }
    }
  };
  walk((schema ?? {}) as JsonSchema, []);
  return groups;
}

function setPath(target: Record<string, unknown>, path: string[], value: unknown): void {
  let node = target;
  for (const name of path.slice(0, -1)) {
    const next = node[name];
    if (next === undefined || next === null || typeof next !== 'object' || Array.isArray(next)) node[name] = {};
    node = node[name] as Record<string, unknown>;
  }
  node[path[path.length - 1]!] = value;
}

function getPath(source: Record<string, unknown>, path: string[]): unknown {
  let node: unknown = source;
  for (const name of path) {
    if (node === null || typeof node !== 'object' || Array.isArray(node)) return undefined;
    node = (node as Record<string, unknown>)[name];
  }
  return node;
}

/**
 * The options object from the fields' text: empty fields are left out, a
 * list is one item per line, numbers are separated by commas or spaces, an
 * object is JSON, a dotted key is a nested field. Throws with the field's
 * name when a value is not what its schema says.
 */
export function optionsFrom(fields: OptionField[], text: Record<string, string>): Record<string, unknown> {
  const options: Record<string, unknown> = {};
  for (const field of fields) {
    const value = (text[field.key] ?? '').trim();
    if (value === '') continue;
    let parsed: unknown;
    switch (field.kind) {
      case 'lines': {
        const lines = (text[field.key] ?? '').split(/\r?\n/).map((l) => l.trim());
        while (lines.length > 0 && lines[lines.length - 1] === '') lines.pop();
        parsed = lines;
        break;
      }
      case 'numbers': {
        const numbers = value.split(/[\s,]+/).filter(Boolean).map(Number);
        if (numbers.some((n) => !Number.isFinite(n))) throw new Error(`${field.key}: not a list of numbers`);
        parsed = numbers;
        break;
      }
      case 'json': {
        try {
          parsed = JSON.parse(value);
        } catch (error) {
          throw new Error(`${field.key}: not JSON (${(error as Error).message})`);
        }
        if (parsed === null || typeof parsed !== 'object' || Array.isArray(parsed)) throw new Error(`${field.key}: must be a JSON object`);
        break;
      }
      case 'number': {
        const n = Number(value);
        if (!Number.isFinite(n)) throw new Error(`${field.key}: not a number`);
        parsed = n;
        break;
      }
      case 'flag':
        parsed = value === 'true';
        break;
      default:
        parsed = value;
    }
    setPath(options, field.path, parsed);
  }
  return options;
}

/** The fields' text from an options object (the inverse of `optionsFrom`). */
export function textFrom(fields: OptionField[], options: Record<string, unknown>): Record<string, string> {
  const text: Record<string, string> = {};
  for (const field of fields) {
    const value = getPath(options, field.path);
    if (value === undefined || value === null) continue;
    text[field.key] =
      field.kind === 'lines' && Array.isArray(value)
        ? value.map(String).join('\n')
        : field.kind === 'numbers' && Array.isArray(value)
          ? value.map(String).join(', ')
          : field.kind === 'json'
            ? JSON.stringify(value, null, 2)
            : String(value);
  }
  return text;
}

/**
 * The fields the form cannot show: keys of `options` that no field covers
 * (they would be lost by switching to the form).
 */
export function uncovered(fields: OptionField[], options: Record<string, unknown>): string[] {
  const keys = new Set(fields.map((f) => f.key));
  const out: string[] = [];
  const walk = (o: Record<string, unknown>, prefix: string[]) => {
    for (const [k, v] of Object.entries(o)) {
      const path = [...prefix, k];
      if (keys.has(path.join('.'))) continue;
      if (v !== null && typeof v === 'object' && !Array.isArray(v)) walk(v as Record<string, unknown>, path);
      else out.push(path.join('.'));
    }
  };
  walk(options, []);
  return out;
}

function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

export class ResourceModel {
  readonly #app: AppModel;
  /** Formats that can be created from a source file. */
  creatable = $derived<CatalogResourceFormat[]>((this.#appCatalogFormats()).filter((f) => f.source));
  /** The format chosen to create (`null`: the first that can be). */
  format = $state<string | null>(null);
  chosen = $derived<CatalogResourceFormat | null>(this.creatable.find((f) => f.format === this.format) ?? this.creatable[0] ?? null);
  fields = $derived<OptionField[]>(optionFields(this.chosen?.source?.options));
  groups = $derived<Map<string, OptionGroup>>(optionGroups(this.chosen?.source?.options));
  /** The chosen format's presets: option sets that fill the form (ADR 0058). */
  presets = $derived<SourcePreset[]>(this.chosen?.source?.presets ?? []);
  /** The preset applied last (the form may have been edited since). */
  preset = $state<string | null>(null);
  /** The test workflow written last (ADR 0058). */
  starter = $state<string | null>(null);
  /** The source file chosen. */
  source = $state<string | null>(null);
  /** The options as the person typed them, by field. */
  text = $state<Record<string, string>>({});
  /** Whether the options are edited as one JSON object instead of a form. */
  raw = $state(false);
  rawText = $state('{}');
  /** Why the options cannot be sent, as the person typed them. */
  optionsError = $state<string | null>(null);
  /** What creating would give, for the source and options it was asked for. */
  preview = $state.raw<ResourceSummary | null>(null);
  /** The file created last. */
  created = $state.raw<ResourceInfo | null>(null);
  /** The document's loader nodes and their files, checked when asked. */
  uses = $state.raw<ResourceUse[]>([]);
  /** The document revision `uses` were checked at. */
  usesRevision = $state<number | null>(null);
  /** A resource file read and checked to be shown. */
  shown = $state.raw<ResourceInfo | null>(null);
  /** What the one shown differs in from another one of its kind. */
  comparison = $state.raw<ResourceComparison | null>(null);
  /** Something new is being made of a file, instead of looking at one. */
  making = $state(false);

  constructor(app: AppModel) {
    this.#app = app;
  }

  #appCatalogFormats(): CatalogResourceFormat[] {
    return this.#app.catalog?.resource_formats ?? [];
  }

  /** The options to send, or `null` with `optionsError` set. */
  options(): Record<string, unknown> | null {
    try {
      let options: Record<string, unknown>;
      if (this.raw) {
        const parsed: unknown = JSON.parse(this.rawText.trim() === '' ? '{}' : this.rawText);
        if (parsed === null || typeof parsed !== 'object' || Array.isArray(parsed)) throw new Error('the options must be a JSON object');
        options = parsed as Record<string, unknown>;
      } else {
        options = optionsFrom(this.fields, this.text);
      }
      const missing = this.fields.filter((f) => f.required && f.path.length === 1 && (options[f.key] === undefined || options[f.key] === ''));
      if (missing.length > 0) throw new Error(`required: ${missing.map((f) => f.key).join(', ')}`);
      this.optionsError = null;
      return options;
    } catch (error) {
      this.optionsError = (error as Error).message;
      return null;
    }
  }

  /** Switches between the form and the JSON text, carrying the options over. */
  setRaw(raw: boolean): void {
    if (raw === this.raw) return;
    if (raw) {
      try {
        this.rawText = JSON.stringify(optionsFrom(this.fields, this.text), null, 2);
      } catch (error) {
        this.optionsError = (error as Error).message;
        return;
      }
    } else {
      try {
        const parsed = JSON.parse(this.rawText) as Record<string, unknown>;
        this.text = textFrom(this.fields, parsed);
      } catch (error) {
        this.optionsError = `the JSON text: ${(error as Error).message}`;
        return;
      }
    }
    this.optionsError = null;
    this.raw = raw;
  }

  /**
   * Fills the form with a preset's options. What the person typed for
   * fields the preset does not set (identity, version, labels) is kept;
   * every value stays visible and editable.
   */
  applyPreset(id: string): boolean {
    const preset = this.presets.find((p) => p.id === id);
    if (!preset) return false;
    let current: Record<string, unknown> = {};
    try {
      current = this.raw ? (JSON.parse(this.rawText) as Record<string, unknown>) : optionsFrom(this.fields, this.text);
    } catch {
      current = {};
    }
    const merged = { ...current, ...(preset.options as Record<string, unknown>) };
    this.text = textFrom(this.fields, merged);
    this.rawText = JSON.stringify(merged, null, 2);
    this.preset = id;
    this.preview = null;
    this.optionsError = null;
    return true;
  }

  /**
   * Writes the starter workflow of a resource file (by default the one
   * created last) where the person chooses and opens it: testing a model
   * is running an ordinary workflow (ADR 0058).
   */
  async createStarter(resource?: string): Promise<string | null> {
    const main = resource ?? this.created?.files[0] ?? this.shown?.files[0];
    if (main === undefined) return null;
    const backend = this.#app.backend;
    const stem = fileName(main).split('.')[0] ?? 'model';
    const path = await backend.pickSavePath(`try_${stem}.ovflow.json`);
    if (path === null) return null;
    let written: string | null = null;
    await this.#app.attempt(async () => {
      try {
        written = await backend.createStarter(main, path, false);
      } catch (error) {
        const failure = toBackendError(error);
        if (failure.diagnostics[0]?.code !== 'workflow-exists') throw failure;
        if (!(await backend.confirm(`Replace the workflow? ${failure.message}`, { action: 'Replace', danger: true }))) return;
        written = await backend.createStarter(main, path, true);
      }
    });
    if (written === null) return null;
    this.starter = written;
    await this.#app.bench.open(written);
    return written;
  }

  choose(format: string): void {
    this.format = format;
    this.preset = null;
    this.source = null;
    this.text = {};
    this.rawText = '{}';
    this.preview = null;
    this.created = null;
  }

  setField(key: string, value: string): void {
    this.text = { ...this.text, [key]: value };
    this.preview = null;
  }

  async pickSource(): Promise<void> {
    const format = this.chosen;
    if (!format?.source) return;
    const path = await this.#app.backend.pickSourcePath(format.source.suffixes);
    if (path === null) return;
    this.source = path;
    this.preview = null;
    this.created = null;
  }

  /** Asks the backend what creating would give; nothing is written. */
  async runPreview(): Promise<boolean> {
    const format = this.chosen;
    const options = this.options();
    if (!format || this.source === null || options === null) return false;
    const backend = this.#app.backend;
    const source = this.source;
    this.preview = null;
    return this.#app.attempt(async () => {
      this.preview = await backend.previewResource(format.format, source, options);
    });
  }

  /**
   * Creates the resource where the person chooses; existing files are
   * replaced only after they say so.
   */
  async create(): Promise<ResourceInfo | null> {
    const format = this.chosen;
    const options = this.options();
    if (!format || this.source === null || options === null) return null;
    const backend = this.#app.backend;
    const stem = typeof options.id === 'string' && options.id !== '' ? options.id.split('.').pop()! : fileName(this.source).split('.')[0]!;
    const path = await backend.pickResourceSavePath(`${stem}${format.suffix}`, format.suffix);
    if (path === null) return null;
    const source = this.source;
    let info: ResourceInfo | null = null;
    await this.#app.attempt(async () => {
      try {
        info = await backend.createResource(source, options, path, false);
      } catch (error) {
        const failure = toBackendError(error);
        if (failure.diagnostics[0]?.code !== 'resource-exists') throw failure;
        if (!(await backend.confirm(`Replace the existing files? ${failure.message}`, { action: 'Replace', danger: true }))) return;
        info = await backend.createResource(source, options, path, true);
      }
    });
    this.created = info;
    if (info !== null) this.shown = info;
    return info;
  }

  /** References the file created last from the graph that is shown. */
  async useCreated(): Promise<void> {
    const main = this.created?.files[0];
    if (main === undefined) return;
    await this.#app.useResourceFile(main);
    await this.refresh();
  }

  /** Checks the files the document's loader nodes read, now. */
  async refresh(): Promise<void> {
    const backend = this.#app.backend;
    const revision = this.#app.doc?.revision ?? null;
    await this.#app.attempt(async () => {
      this.uses = await backend.resourceUses();
      this.usesRevision = revision;
    });
  }

  /** Reads and checks a resource file the person picks, to show it. */
  async inspect(file?: string): Promise<void> {
    const backend = this.#app.backend;
    const path = file ?? (await backend.pickResourcePath(this.#appCatalogFormats().map((f) => f.suffix)));
    if (path === null) return;
    await this.#app.attempt(async () => {
      this.shown = await backend.inspectResource(path);
      this.comparison = null;
      this.making = false;
    });
  }

  /** What the one shown and another file of its format differ in; the service compares. */
  async compare(other: string): Promise<void> {
    const before = this.shown?.files[0];
    if (before === undefined) return;
    await this.#app.attempt(async () => {
      const found = await this.#app.backend.workbench({ op: 'compare_resources', before, after: other });
      if (this.shown?.files[0] === before) this.comparison = found;
    });
  }

  /** Shows what a loader node's file holds, as last checked. */
  show(use: ResourceUse): void {
    this.shown = use.info;
    this.comparison = null;
    this.making = false;
  }

  /**
   * Makes a loader node read another file of its format, which the person
   * picks: checked by the backend, applied as one change, undoable.
   */
  async replace(use: ResourceUse): Promise<boolean> {
    const format = this.#appCatalogFormats().find((f) => f.loader?.node === use.node_type);
    if (!format) return false;
    const backend = this.#app.backend;
    const path = await backend.pickResourcePath([format.suffix]);
    if (path === null) return false;
    let commands: Awaited<ReturnType<typeof backend.replaceResource>>['commands'] | null = null;
    const checked = await this.#app.attempt(async () => {
      commands = (await backend.replaceResource(use.subgraph ?? null, use.node, path)).commands;
    });
    if (!checked || commands === null) return false;
    const done = await this.#app.edit(commands, { unscoped: true });
    if (done) await this.refresh();
    return done;
  }
}
