// What a lookup may fill in. A field someone typed in is theirs, however late the answer comes.
export function fillUntouched<D extends { [K in keyof D]: string }>(
  draft: D,
  touched: ReadonlySet<keyof D>,
  found: Partial<D>,
): { draft: D; filled: Set<keyof D> } {
  const next = { ...draft };
  const filled = new Set<keyof D>();
  for (const key of Object.keys(found) as Array<keyof D>) {
    const value = found[key];
    if (!value || touched.has(key)) continue;
    next[key] = value as D[keyof D];
    filled.add(key);
  }
  return { draft: next, filled };
}
