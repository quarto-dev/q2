export function collectionLabel(doc: unknown, isRoot: boolean): string {
  const rawName = doc && typeof doc === 'object'
    ? (doc as { name?: unknown }).name
    : undefined;
  const name = typeof rawName === 'string' && rawName.trim() ? rawName : null;
  const base = name ?? 'Collection';
  return isRoot ? `${base} (root)` : base;
}
