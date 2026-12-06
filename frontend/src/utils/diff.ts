import type { DiffHunk } from '@/types/api';

/**
 * Apply accepted hunks cleanly from bottom-to-top so line numbers remain stable.
 * Falls back to exact string replacement if line indices have shifted.
 */
export function applyAcceptedHunks(
  originalText: string,
  hunks: DiffHunk[],
  decisions: Record<string, 'accepted' | 'rejected' | 'pending'>,
): string {
  const accepted = hunks
    .filter((h) => decisions[h.id] === 'accepted')
    .sort((a, b) => b.start_line - a.start_line);

  if (accepted.length === 0) return originalText;

  let lines = originalText.split(/\r?\n/);
  for (const hunk of accepted) {
    const startIdx = Math.max(0, (hunk.start_line || 1) - 1);
    const endIdx = Math.max(startIdx, (hunk.end_line || hunk.start_line || 1) - 1);
    const sliceText = lines.slice(startIdx, endIdx + 1).join('\n');

    if (
      hunk.original_text &&
      sliceText.trim() !== hunk.original_text.trim() &&
      lines.join('\n').includes(hunk.original_text)
    ) {
      const joined = lines.join('\n').replace(hunk.original_text, () => hunk.revised_text);
      lines = joined.split('\n');
    } else {
      const replacementLines = hunk.revised_text === '' ? [] : hunk.revised_text.split(/\r?\n/);
      lines.splice(startIdx, endIdx - startIdx + 1, ...replacementLines);
    }
  }
  return lines.join('\n');
}
