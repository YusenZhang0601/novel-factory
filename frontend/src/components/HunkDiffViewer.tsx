import React from 'react';
import { Check, X, RotateCcw, Sparkles } from 'lucide-react';
import type { DiffHunk } from '@/types/api';

export type HunkDecision = 'pending' | 'accepted' | 'rejected';

interface HunkDiffViewerProps {
  title: string;
  hunks: DiffHunk[];
  decisions: Record<string, HunkDecision>;
  onDecide: (hunkId: string, decision: HunkDecision) => void;
  onAcceptAll: () => void;
  onRejectAll: () => void;
  onApplyAccepted: () => void;
  onDiscard: () => void;
  onRegenerate?: () => void;
  readOnly?: boolean;
  summaryNote?: string;
}

export const HunkDiffViewer: React.FC<HunkDiffViewerProps> = ({
  title,
  hunks,
  decisions,
  onDecide,
  onAcceptAll,
  onRejectAll,
  onApplyAccepted,
  onDiscard,
  onRegenerate,
  readOnly = false,
  summaryNote,
}) => {
  const acceptedCount = hunks.filter((h) => decisions[h.id] === 'accepted').length;
  const rejectedCount = hunks.filter((h) => decisions[h.id] === 'rejected').length;

  return (
    <section
      data-testid="nf-diff-viewer"
      data-state={hunks.length > 0 ? 'open' : 'empty'}
      aria-label="红绿差异修订视图"
      className="flex flex-col gap-3 rounded-xl border border-[var(--nf-border-strong)] bg-[var(--nf-surface)] p-4"
    >
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--nf-border)] pb-3">
        <div>
          <h3 className="text-sm font-semibold text-[var(--nf-ink)]">{title}</h3>
          <p className="text-xs text-[var(--nf-ink-muted)] mt-0.5">
            共 {hunks.length} 处修订块 · 已采纳 {acceptedCount} · 已驳回 {rejectedCount}
            {summaryNote ? ` · ${summaryNote}` : ''}
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            data-testid="nf-diff-accept-all"
            aria-label="全部接受修订块"
            disabled={readOnly || hunks.length === 0}
            onClick={onAcceptAll}
            className="nf-btn text-xs"
          >
            <Check className="h-3.5 w-3.5 text-[var(--nf-jade)]" />
            全部接受
          </button>
          <button
            type="button"
            data-testid="nf-diff-reject-all"
            aria-label="全部驳回修订块"
            disabled={readOnly || hunks.length === 0}
            onClick={onRejectAll}
            className="nf-btn text-xs"
          >
            <X className="h-3.5 w-3.5 text-[var(--nf-crimson)]" />
            全部驳回
          </button>
          {onRegenerate && (
            <button
              type="button"
              data-testid="nf-diff-regenerate"
              aria-label="重新生成差异修订"
              disabled={readOnly}
              onClick={onRegenerate}
              className="nf-btn text-xs"
            >
              <Sparkles className="h-3.5 w-3.5" />
              重新生成
            </button>
          )}
          <button
            type="button"
            data-testid="nf-diff-apply"
            aria-label="应用已采纳的修订块到正文"
            disabled={readOnly || acceptedCount === 0}
            onClick={onApplyAccepted}
            className="nf-btn nf-btn-jade text-xs"
          >
            应用已采纳 ({acceptedCount})
          </button>
          <button
            type="button"
            data-testid="nf-diff-discard"
            aria-label="关闭差异视图并放弃未应用修订"
            onClick={onDiscard}
            className="nf-btn nf-btn-ghost text-xs"
          >
            关闭
          </button>
        </div>
      </div>

      {hunks.length === 0 ? (
        <div className="rounded-lg border border-dashed border-[var(--nf-border-strong)] p-6 text-center text-sm text-[var(--nf-ink-muted)]">
          当前没有待审阅的差异块。
        </div>
      ) : (
        <div className="flex flex-col gap-3 max-h-[60vh] overflow-y-auto pr-1">
          {hunks.map((hunk, idx) => {
            const state = decisions[hunk.id] ?? 'pending';
            const borderCls =
              state === 'accepted'
                ? 'border-[var(--nf-jade)]'
                : state === 'rejected'
                  ? 'border-[var(--nf-crimson)] opacity-70'
                  : 'border-[var(--nf-border-strong)]';

            return (
              <article
                key={hunk.id}
                data-testid={`nf-diff-hunk-${idx}`}
                data-state={state}
                className={`rounded-lg border ${borderCls} overflow-hidden bg-[var(--nf-bg)]`}
              >
                <div className="flex flex-wrap items-center justify-between gap-2 bg-[var(--nf-surface-2)] px-3 py-2 text-xs">
                  <div className="flex items-center gap-2">
                    <span className="nf-mono rounded bg-[var(--nf-surface)] px-1.5 py-0.5 text-[11px] font-semibold text-[var(--nf-ink-secondary)]">
                      L{hunk.start_line}–L{hunk.end_line}
                    </span>
                    <span className="font-medium text-[var(--nf-ink)]">
                      {hunk.reason || '修订建议'}
                    </span>
                  </div>
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      data-testid={`nf-diff-hunk-${idx}-accept`}
                      data-state={state === 'accepted' ? 'active' : 'inactive'}
                      aria-label={`接受第 ${idx + 1} 处修订块`}
                      disabled={readOnly}
                      onClick={() => onDecide(hunk.id, 'accepted')}
                      className={`nf-btn py-1 px-2 text-xs ${
                        state === 'accepted' ? 'nf-btn-jade' : ''
                      }`}
                    >
                      <Check className="h-3.5 w-3.5" />
                      接受
                    </button>
                    <button
                      type="button"
                      data-testid={`nf-diff-hunk-${idx}-reject`}
                      data-state={state === 'rejected' ? 'active' : 'inactive'}
                      aria-label={`驳回第 ${idx + 1} 处修订块`}
                      disabled={readOnly}
                      onClick={() => onDecide(hunk.id, 'rejected')}
                      className={`nf-btn py-1 px-2 text-xs ${
                        state === 'rejected' ? 'nf-btn-danger' : ''
                      }`}
                    >
                      <X className="h-3.5 w-3.5" />
                      驳回
                    </button>
                    {state !== 'pending' && (
                      <button
                        type="button"
                        data-testid={`nf-diff-hunk-${idx}-reset`}
                        aria-label={`重置第 ${idx + 1} 处修订块状态`}
                        disabled={readOnly}
                        onClick={() => onDecide(hunk.id, 'pending')}
                        className="nf-btn nf-btn-ghost py-1 px-1.5 text-xs"
                      >
                        <RotateCcw className="h-3.5 w-3.5" />
                      </button>
                    )}
                  </div>
                </div>

                <div className="grid grid-cols-1 md:grid-cols-2 divide-y md:divide-y-0 md:divide-x divide-[var(--nf-border)] nf-serif text-sm leading-relaxed">
                  <div className="p-3 bg-[var(--nf-crimson-soft)]/50">
                    <div className="mb-1 text-[11px] font-semibold uppercase tracking-wide text-[var(--nf-crimson)]">
                      − 原文
                    </div>
                    <pre className="whitespace-pre-wrap break-words font-inherit m-0 text-[var(--nf-ink)]">
                      {hunk.original_text || '（新增内容）'}
                    </pre>
                  </div>
                  <div className="p-3 bg-[var(--nf-jade-soft)]/50">
                    <div className="mb-1 text-[11px] font-semibold uppercase tracking-wide text-[var(--nf-jade)]">
                      + 修订后
                    </div>
                    <pre className="whitespace-pre-wrap break-words font-inherit m-0 text-[var(--nf-ink)]">
                      {hunk.revised_text || '（建议整段删减）'}
                    </pre>
                  </div>
                </div>
              </article>
            );
          })}
        </div>
      )}
    </section>
  );
};
