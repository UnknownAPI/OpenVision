// Visual groups of nodes: labelled frames drawn behind their members. They
// are layout (`NodeGroup` in the sidecar), so they never change what the
// workflow computes; the frame follows its members as they move.
import type { NodeGroup } from '$lib/bindings/NodeGroup';

/** Room around the members and above them for the label. */
export const GROUP_PADDING = 16;
export const GROUP_LABEL_HEIGHT = 22;
/** Size assumed for a node Svelte Flow has not measured yet. */
const UNMEASURED = { width: 220, height: 100 };

export interface PlacedNode {
  id: string;
  position: { x: number; y: number };
  measured?: { width?: number; height?: number };
}

export interface GroupFrame {
  id: string;
  label: string;
  members: string[];
  x: number;
  y: number;
  width: number;
  height: number;
}

/** The frame of every group with at least one member on the canvas. */
export function groupFrames(groups: { [id: string]: NodeGroup | undefined }, nodes: PlacedNode[]): GroupFrame[] {
  if (Object.keys(groups).length === 0) return [];
  const byId = new Map(nodes.map((node) => [node.id, node]));
  const frames: GroupFrame[] = [];
  for (const [id, group] of Object.entries(groups)) {
    if (!group) continue;
    const members = group.nodes.map((node) => byId.get(node)).filter((node): node is PlacedNode => node !== undefined);
    if (members.length === 0) continue;
    let left = Infinity;
    let top = Infinity;
    let right = -Infinity;
    let bottom = -Infinity;
    for (const node of members) {
      const width = node.measured?.width ?? UNMEASURED.width;
      const height = node.measured?.height ?? UNMEASURED.height;
      left = Math.min(left, node.position.x);
      top = Math.min(top, node.position.y);
      right = Math.max(right, node.position.x + width);
      bottom = Math.max(bottom, node.position.y + height);
    }
    frames.push({
      id,
      label: group.label,
      members: members.map((node) => node.id),
      x: left - GROUP_PADDING,
      y: top - GROUP_PADDING - GROUP_LABEL_HEIGHT,
      width: right - left + 2 * GROUP_PADDING,
      height: bottom - top + 2 * GROUP_PADDING + GROUP_LABEL_HEIGHT,
    });
  }
  return frames;
}

/** Canvas node ids of frames, so that they never mix with workflow node ids. */
export const FRAME_PREFIX = 'group:';

export function isFrame(id: string): boolean {
  return id.startsWith(FRAME_PREFIX);
}

/** An id for a new group that `groups` does not use yet. */
export function freshGroupId(groups: { [id: string]: NodeGroup | undefined }): string {
  let n = 1;
  while (groups[`g${n}`]) n += 1;
  return `g${n}`;
}
