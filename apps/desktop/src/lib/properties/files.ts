// Which inputs name a file, and which node reads a file: from what the
// definitions and the resource formats say. No node and no kind of file is
// known here.
import type { Catalog } from '$lib/bindings/Catalog';
import type { NodeDefinition } from '$lib/bindings/NodeDefinition';
import type { ProjectEntry } from '$lib/bindings/ProjectEntry';
import type { Item } from '$lib/graph/item';
import { join } from '$lib/shell/project.svelte';
import { pictureOf } from '$lib/shell/sample';
import type { PortId } from '$lib/bindings/PortId';

export interface FilePort {
  definition: NodeDefinition;
  port: PortId;
  /** What the name of the file ends with. */
  suffixes: string[];
  /** A resource: the service checks the file and fixes its version with it. */
  resource: boolean;
}

export function filePorts(catalog: Catalog | null): FilePort[] {
  if (catalog === null) return [];
  const loaders = new Map(catalog.resource_formats.flatMap((format) => (format.loader ? [[`${format.loader.node} ${format.loader.path}`, format.suffix] as const] : [])));
  return catalog.nodes.flatMap(({ definition }) =>
    definition.inputs.flatMap((input) => {
      const suffix = loaders.get(`${definition.id} ${input.id}`);
      const suffixes = suffix !== undefined ? [suffix] : (input.files ?? []);
      return suffixes.length > 0 ? [{ definition, port: input.id, suffixes, resource: suffix !== undefined }] : [];
    }),
  );
}

/** How much of the name says that it is one; 0: it is none. */
const fit = (port: FilePort, file: string) => Math.max(0, ...port.suffixes.map((s) => (file.toLowerCase().endsWith(s.toLowerCase()) ? s.length : 0)));

export const takes = (port: FilePort, file: string) => fit(port, file) > 0;

/** Whether a file in the hand is one for `port`: a resource only for the node that loads it. */
export const reads = (port: FilePort, item: Item) => item.reader !== undefined && takes(port, item.id) && (!port.resource || port.definition.id === item.reader.definition.id);

/** A file of the project as something to carry to a graph or to a property; `null`: nothing reads it. */
export function itemOf(ports: FilePort[], folder: string | null, entry: ProjectEntry): Item | null {
  const reader = folder === null || entry.category === 'workflow' ? null : readerOf(ports, entry.path);
  if (!reader) return null;
  const [file, name] = [join(folder!, entry.path), entry.path.split('/').pop()!];
  return { kind: 'file', id: file, name, definition: reader.definition, reader, ...(entry.category === 'image' ? { picture: pictureOf(file, name) } : {}) };
}

/** The node that reads a file: the one whose kind of name is the most exact, a resource before any file. */
export function readerOf(ports: FilePort[], file: string): FilePort | null {
  const able = ports.filter((port) => takes(port, file));
  return able.sort((a, b) => fit(b, file) - fit(a, file) || Number(b.resource) - Number(a.resource) || a.definition.id.localeCompare(b.definition.id))[0] ?? null;
}
