/**
 * Lightweight fuzzy scorer adapted from Lody's composer fuzzy-match.
 * Scores prefix matches highest, followed by substring matches and
 * ordered subsequence matches with consecutive-character bonuses.
 */
export function fuzzyMatch(query: string, text: string): number | null {
  const q = query.trim().toLowerCase();
  if (q.length === 0) return 0;
  const t = text.toLowerCase();

  const idx = t.indexOf(q);
  if (idx === 0) return 1000 - text.length;
  if (idx > 0) return 600 - idx;

  let qi = 0;
  let score = 0;
  let prevMatch = -2;
  for (let ti = 0; ti < t.length && qi < q.length; ti++) {
    if (t[ti] === q[qi]) {
      if (prevMatch === ti - 1) score += 8;
      score += Math.max(0, 12 - ti);
      prevMatch = ti;
      qi++;
    }
  }
  if (qi < q.length) return null;
  return score;
}

/**
 * Matches a query against multiple candidate fields (e.g. name, alias, path)
 * and returns the best score or null if none match.
 */
export function fuzzyMatchBest(query: string, fields: (string | undefined | null)[]): number | null {
  const q = query.trim();
  if (!q) return 0;
  let best: number | null = null;
  for (let i = 0; i < fields.length; i++) {
    const f = fields[i];
    if (!f) continue;
    const s = fuzzyMatch(q, f);
    if (s !== null) {
      // Slight priority boost for earlier (primary) fields
      const weighted = s - i * 25;
      if (best === null || weighted > best) {
        best = weighted;
      }
    }
  }
  return best;
}
