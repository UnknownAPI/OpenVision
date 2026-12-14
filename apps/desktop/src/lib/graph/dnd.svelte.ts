// What is dragged from the library onto the canvas.
//
// The browser does not say what is dragged before it is dropped, only its kind.
// It is kept here for as long as the drag lasts, apart from the document:
// nothing is sent to the backend until the hand lets go, and then one command.

/** Drag-and-drop payload type: a node type id dragged from the library. */
export const NODE_MIME = 'application/x-openvision-node';
/** Drag-and-drop payload type: a subgraph id, to add a node that calls it. */
export const SUBGRAPH_MIME = 'application/x-openvision-subgraph';

export interface Held {
  kind: 'node' | 'subgraph';
  id: string;
  /** Where it is over the canvas, in pixels of the window; null elsewhere. */
  over: { x: number; y: number } | null;
}

export const tray = $state<{ held: Held | null }>({ held: null });

export function pickUp(event: DragEvent, kind: Held['kind'], id: string): void {
  if (!event.dataTransfer) return;
  event.dataTransfer.setData(kind === 'node' ? NODE_MIME : SUBGRAPH_MIME, id);
  event.dataTransfer.effectAllowed = 'copy';
  tray.held = { kind, id, over: null };
}

let frame = 0;
/** The pointer moved. Events come more often than pictures: one per frame counts. */
export function carry(over: Held['over']): void {
  cancelAnimationFrame(frame);
  frame = requestAnimationFrame(() => {
    if (tray.held) tray.held = { ...tray.held, over };
  });
}

/** The drag is over, wherever it ended. */
export function letGo(): void {
  cancelAnimationFrame(frame);
  tray.held = null;
}

/** What a drop brings, also from another window, which `held` knows nothing of. */
export function dropped(event: DragEvent): Pick<Held, 'kind' | 'id'> | null {
  const node = event.dataTransfer?.getData(NODE_MIME);
  if (node) return { kind: 'node', id: node };
  const subgraph = event.dataTransfer?.getData(SUBGRAPH_MIME);
  return subgraph ? { kind: 'subgraph', id: subgraph } : null;
}

export function accepts(event: DragEvent): boolean {
  const types = event.dataTransfer?.types;
  return types !== undefined && (types.includes(NODE_MIME) || types.includes(SUBGRAPH_MIME));
}
