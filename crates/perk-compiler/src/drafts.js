// Merge a new snapshot against the previous server values. A changed field
// remains local until it is reset or its row leaves the list.
function __refreshDrafts(source, data, reset) {
  for (const [name, src, field, key] of __drafts) {
    if (src !== source) continue;
    const previous = field(__initial[src]), next = field(data), local = $s[name];
    if (reset) {
      $s[name] = structuredClone(next);
    } else if (key && Array.isArray(next) && Array.isArray(previous) && Array.isArray(local)) {
      const before = new Map(previous.map(row => [row[key], row]));
      const edits = new Map(local.map(row => [row[key], row]));
      $s[name] = next.map(row => {
        const old = before.get(row[key]), draft = edits.get(row[key]);
        const merged = structuredClone(row);
        if (old && draft) {
          for (const k of Object.keys(draft)) {
            if (JSON.stringify(draft[k]) !== JSON.stringify(old[k])) merged[k] = draft[k];
          }
        }
        return merged;
      });
    } else if (JSON.stringify(local) === JSON.stringify(previous)) {
      $s[name] = structuredClone(next);
    }
  }
  __initial[source] = structuredClone(data);
}
