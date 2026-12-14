// The paths of a project as folders in folders.
import type { ProjectEntry } from '$lib/bindings/ProjectEntry';

export interface Branch {
  /** `a/b` */
  path: string;
  /** A folder that holds nothing but another one stands in one line with it. */
  name: string;
  depth: number;
  folders: Branch[];
  files: ProjectEntry[];
}

export function treeOf(entries: readonly ProjectEntry[]): Branch {
  const root: Branch = { path: '', name: '', depth: -1, folders: [], files: [] };
  const known = new Map<string, Branch>([['', root]]);
  const at = (path: string): Branch => {
    const there = known.get(path);
    if (there) return there;
    const cut = path.lastIndexOf('/');
    const around = at(cut < 0 ? '' : path.slice(0, cut));
    const made: Branch = { path, name: path.slice(cut + 1), depth: 0, folders: [], files: [] };
    around.folders.push(made);
    known.set(path, made);
    return made;
  };
  for (const entry of entries) at(entry.path.slice(0, Math.max(0, entry.path.lastIndexOf('/')))).files.push(entry);

  const settle = (branch: Branch, depth: number): Branch => {
    let [whole, name] = [branch, branch.name];
    while (whole !== root && whole.files.length === 0 && whole.folders.length === 1) {
      whole = whole.folders[0]!;
      name = `${name}/${whole.name}`;
    }
    const byName = (a: { path: string }, b: { path: string }) => a.path.localeCompare(b.path);
    return { path: whole.path, name, depth, folders: whole.folders.map((f) => settle(f, depth + 1)).sort(byName), files: [...whole.files].sort(byName) };
  };
  return settle(root, -1);
}
