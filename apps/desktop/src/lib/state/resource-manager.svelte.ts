// Resource files beside workflows (ADR 0042, ADR 0057): create one from a
// source file of another kind (a model file becoming a model resource),
// check the files the document's loader nodes read, reference a file and
// replace the one a node reads. Generic: what can be created, from which
// files and with which options comes from the catalog's resource formats
// (their source and its options' JSON Schema); the backend does every file
// operation and every check, and the frontend keeps no model of its own.

import type { CatalogResourceFormat } from '$lib/bindings/CatalogResourceFormat';
import type { ResourceInfo } from '$lib/bindings/ResourceInfo';
import type { ResourceSummary } from '$lib/bindings/ResourceSummary';
import type { ResourceUse } from '$lib/bindings/ResourceUse';
import { toBackendError } from '$lib/backend/api';
import type { AppModel } from './app.svelte';

/** How a field of the options is edited, from its JSON Schema. */
export type FieldKind = 'text' | 'choice' | 'lines' | 'json' | 'number' | 'flag';

export interface OptionField {
  key: string;
  kind: FieldKind;
  description: string;
  required: boolean;
  choices: string[];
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

/** The fields of an options schema, in its order. */
export function optionFields(schema: unknown): OptionField[] {
  const s = (schema ?? {}) as JsonSchema;
  const required = new Set(s.required ?? []);
  return Object.entries(s.properties ?? {}).map(([key, p]) => {
    const kind: FieldKind = p.enum
      ? 'choice'
      : p.type === 'array'
        ? 'lines'
        : p.type === 'object'
          ? 'json'
          : p.type === 'integer' || p.type === 'number'
            ? 'number'
            : p.type === 'boolean'
              ? 'flag'
              : 'text';
    return { key, kind, description: p.description ?? '', required: required.has(key), choices: (p.enum ?? []).map(String) };
  });
}

/**
 * The options object from the fields' text: empty fields are left out, a
 * list is one item per line, an object is JSON. Throws with the field's
 * name when a value is not what its schema says.
 */
export function optionsFrom(fields: OptionField[], text: Record<string, string>): Record<string, unknown> {
  const options: Record<string, unknown> = {};
  for (const field of fields) {
    const value = (text[field.key] ?? '').trim();
    if (value === '') continue;
    switch (field.kind) {
      case 'lines': {
        const lines = (text[field.key] ?? '').split(/\r?\n/).map((l) => l.trim());
        while (lines.length > 0 && lines[lines.length - 1] === '') lines.pop();
        options[field.key] = lines;
        break;
      }
      case 'json': {
        let parsed: unknown;
        try {
          parsed = JSON.parse(value);
        } catch (error) {
          throw new Error(`${field.key}: not JSON (${(error as Error).message})`);
        }
        if (parsed === null || typeof parsed !== 'object' || Array.isArray(parsed)) throw new Error(`${field.key}: must be a JSON object`);
        options[field.key] = parsed;
        break;
      }
      case 'number': {
        const n = Number(value);
        if (!Number.isFinite(n)) throw new Error(`${field.key}: not a number`);
        options[field.key] = n;
        break;
      }
      case 'flag':
        options[field.key] = value === 'true';
        break;
      default:
        options[field.key] = value;
    }
  }
  return options;
}

/** The fields' text from an options object (the inverse of `optionsFrom`). */
export function textFrom(fields: OptionField[], options: Record<string, unknown>): Record<string, string> {
  const text: Record<string, string> = {};
  for (const field of fields) {
    const value = options[field.key];
    if (value === undefined || value === null) continue;
    text[field.key] =
      field.kind === 'lines' && Array.isArray(value)
        ? value.map(String).join('\n')
        : field.kind === 'json'
          ? JSON.stringify(value, null, 2)
          : String(value);
  }
  return text;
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
      const missing = this.fields.filter((f) => f.required && (options[f.key] === undefined || options[f.key] === ''));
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

  choose(format: string): void {
    this.format = format;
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
        if (!(await backend.confirm(`${failure.message}\n\nReplace the existing files?`))) return;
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
  async inspect(): Promise<void> {
    const backend = this.#app.backend;
    const path = await backend.pickResourcePath(this.#appCatalogFormats().map((f) => f.suffix));
    if (path === null) return;
    await this.#app.attempt(async () => {
      this.shown = await backend.inspectResource(path);
    });
  }

  /** Shows what a loader node's file holds, as last checked. */
  show(use: ResourceUse): void {
    this.shown = use.info;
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
