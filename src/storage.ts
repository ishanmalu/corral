// What the Storage page lists, and its sums (the scan is corral-core/src/storage.rs).

export interface StorageItem {
  path: string;
  kind: "build" | "worktree";
  /** The project's main folder. */
  project: string;
  name: string;
  /** A worktree's size includes the build folders in it. */
  bytes: number;
  /** Unix seconds. */
  lastUsed: number;
  /** Why it can't be deleted now. */
  locked: string | null;
  /** The worktree that holds this build folder. */
  inside: string | null;
}
export interface Cleared { freed: number; failed: { path: string; reason: string }[] }

/** The size of these items together: what lies in another one here (a build folder, or a worktree in a worktree) is not counted again. */
export function total(items: StorageItem[]): number {
  return items.reduce((n, i) => n + (items.some((o) => i.path.startsWith(o.path + "/")) ? 0 : i.bytes), 0);
}

/** Goes with its picked worktree. */
export const included = (i: StorageItem, picked: Set<string>) => !!i.inside && picked.has(i.inside);

/** What to delete: picked, not locked, and not already going with its worktree. */
export const toClear = (items: StorageItem[], picked: Set<string>) =>
  items.filter((i) => picked.has(i.path) && !i.locked && !included(i, picked));

/** Nothing in it changed for 30 days. Not when its age is unknown. */
export const isOld = (i: StorageItem, now = Date.now()) => i.lastUsed > 0 && now / 1000 - i.lastUsed >= 30 * 86400;

/** By project, largest first, both the projects and what is in them. */
export function byProject(items: StorageItem[]): { project: string; bytes: number; items: StorageItem[] }[] {
  const groups = new Map<string, StorageItem[]>();
  for (const i of items) groups.set(i.project, [...(groups.get(i.project) ?? []), i]);
  return [...groups]
    .map(([project, all]) => ({ project, bytes: total(all), items: all.sort((a, b) => b.bytes - a.bytes) }))
    .sort((a, b) => b.bytes - a.bytes);
}

/** Decimal units, like Finder. */
export function sizeText(bytes: number): string {
  if (bytes >= 999.5e6) return `${(bytes / 1e9).toFixed(1)} GB`;
  if (bytes >= 1e6) return `${Math.round(bytes / 1e6)} MB`;
  return bytes > 0 ? "under 1 MB" : "0 MB";
}
