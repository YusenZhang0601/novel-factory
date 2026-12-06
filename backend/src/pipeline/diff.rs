use crate::models::review::DiffHunk;
use similar::{ChangeTag, TextDiff};

/// Computes deterministic line-level Red/Green Hunk Diffs between `original` and `revised`
/// so humans and agents can accept/reject each hunk cleanly without blind overwrites.
pub fn compute_diff_hunks(original: &str, revised: &str, default_reason: &str) -> Vec<DiffHunk> {
    let diff = TextDiff::from_lines(original, revised);
    let mut hunks = Vec::new();
    let mut hunk_idx = 0usize;

    for group in diff.grouped_ops(0) {
        let mut orig_lines = Vec::new();
        let mut rev_lines = Vec::new();
        let mut start_line = usize::MAX;
        let mut end_line = 0usize;

        for op in group {
            for change in diff.iter_changes(&op) {
                match change.tag() {
                    ChangeTag::Delete => {
                        let ln = change.old_index().map(|i| i + 1).unwrap_or(1);
                        start_line = start_line.min(ln);
                        end_line = end_line.max(ln);
                        orig_lines.push(change.value().trim_end_matches('\n').to_string());
                    }
                    ChangeTag::Insert => {
                        let ln = change.new_index().map(|i| i + 1).unwrap_or(1);
                        if start_line == usize::MAX {
                            start_line = ln;
                        }
                        end_line = end_line.max(ln);
                        rev_lines.push(change.value().trim_end_matches('\n').to_string());
                    }
                    ChangeTag::Equal => {}
                }
            }
        }

        let orig_joined = orig_lines.join("\n");
        let rev_joined = rev_lines.join("\n");
        if orig_joined.trim().is_empty() && rev_joined.trim().is_empty() {
            continue;
        }
        if !orig_lines.is_empty() || !rev_lines.is_empty() {
            hunk_idx += 1;
            hunks.push(DiffHunk {
                id: format!("hunk_{:03}", hunk_idx),
                start_line: if start_line == usize::MAX { 1 } else { start_line },
                end_line: end_line.max(1),
                original_text: orig_joined,
                revised_text: rev_joined,
                reason: default_reason.to_string(),
            });
        }
    }

    hunks
}
