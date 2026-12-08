import React, { useCallback, useEffect, useRef, useState } from 'react';
import { useNavigate, useParams } from 'react-router-dom';
import {
  Sparkles,
  Square,
  Plus,
  Trash2,
  Save,
  Wand2,
  ArrowUpRight,
  X,
} from 'lucide-react';
import { api } from '@/api/client';
import { streamSsePost } from '@/api/sse';
import type { DiffHunk, ShortBeat, ShortStoryPlan } from '@/types/api';
import { useZeroLossDraft } from '@/hooks/useZeroLossDraft';
import { EmotionCurveSvg } from '@/components/EmotionCurveSvg';
import { HunkDiffViewer, type HunkDecision } from '@/components/HunkDiffViewer';
import { SaveStateBadge } from '@/components/StatusBadge';
import { applyAcceptedHunks } from '@/utils/diff';
import { countCjkWords } from '@/utils/format';

function createDefaultShortPlan(): ShortStoryPlan {
  const defaultScores = [2, -3, 4, -5, 1, -7, 6, -4, 8, 5];
  return {
    story_core: '',
    opening_hook: '',
    protagonist_contrast: '',
    beats: defaultScores.map((score, i) => ({
      index: i + 1,
      title: `第 ${i + 1} 节`,
      summary: '',
      emotion_score: score,
      twist: i === 5 || i === 8 ? '关键信息反转' : '',
    })),
    blurb_pack: '',
    draft_content: '',
  };
}

export const ShortStoryPage: React.FC = () => {
  const { id: bookId = '' } = useParams<{ id: string }>();
  const navigate = useNavigate();

  const [remotePlan, setRemotePlan] = useState<ShortStoryPlan>(createDefaultShortPlan());
  const [ready, setReady] = useState(false);
  const [selectedBeatIdx, setSelectedBeatIdx] = useState<number>(0);

  const [streaming, setStreaming] = useState(false);
  const streamAbortRef = useRef<AbortController | null>(null);
  const [polishing, setPolishing] = useState(false);
  const [diffOpen, setDiffOpen] = useState(false);
  const [diffHunks, setDiffHunks] = useState<DiffHunk[]>([]);
  const [diffDecisions, setDiffDecisions] = useState<Record<string, HunkDecision>>({});

  // Promote to Long-Form Modal
  const [promoteOpen, setPromoteOpen] = useState(false);
  const [promoteId, setPromoteId] = useState(`${bookId}_long`);
  const [promoteTitle, setPromoteTitle] = useState('');
  const [promoting, setPromoting] = useState(false);

  const [error, setError] = useState<string | null>(null);
  const [toast, setToast] = useState<string | null>(null);

  const loadPlan = useCallback(async () => {
    if (!bookId) return;
    setReady(false);
    try {
      const data = await api.getShortPlan(bookId);
      setRemotePlan({
        ...createDefaultShortPlan(),
        ...data,
        beats: data.beats && data.beats.length > 0 ? data.beats : createDefaultShortPlan().beats,
      });
    } catch {
      setRemotePlan(createDefaultShortPlan());
    } finally {
      setReady(true);
    }
  }, [bookId]);

  useEffect(() => {
    void loadPlan();
  }, [loadPlan]);

  const draft = useZeroLossDraft<ShortStoryPlan>({
    storageKey: `short:${bookId}`,
    remoteValue: remotePlan,
    remoteReady: ready,
    onSave: async (plan) => {
      await api.saveShortPlan(bookId, plan);
    },
  });

  const plan = draft.value;

  const updatePlan = (patch: Partial<ShortStoryPlan>) => {
    draft.setValue((prev) => ({ ...prev, ...patch }));
  };

  const updateBeat = (idx: number, patch: Partial<ShortBeat>) => {
    draft.setValue((prev) => {
      const next = [...prev.beats];
      next[idx] = { ...next[idx], ...patch };
      return { ...prev, beats: next };
    });
  };

  const handleStreamShortDraft = async () => {
    if (streaming) return;
    setStreaming(true);
    setError(null);
    setToast(null);
    await draft.flushSave();

    const controller = new AbortController();
    streamAbortRef.current = controller;
    let accumulated = '';

    try {
      await streamSsePost(
        `/api/v1/books/${encodeURIComponent(bookId)}/short/draft`,
        {},
        {
          onEvent: (ev) => {
            try {
              const payload = JSON.parse(ev.data) as Record<string, unknown>;
              if (ev.event === 'token' && typeof payload.text === 'string') {
                accumulated += payload.text;
                draft.setValue((prev) => ({ ...prev, draft_content: accumulated }), {
                  autoSave: false,
                });
              } else if (ev.event === 'done') {
                if (typeof payload.content === 'string') accumulated = payload.content;
                draft.setValue((prev) => ({ ...prev, draft_content: accumulated }), {
                  autoSave: true,
                });
                setToast(`短篇整篇流式成稿完成（${countCjkWords(accumulated)} 字）`);
              } else if (ev.event === 'error' && typeof payload.message === 'string') {
                setError(payload.message);
              }
            } catch {
              if (ev.event === 'token') {
                accumulated += ev.data;
                draft.setValue((prev) => ({ ...prev, draft_content: accumulated }), {
                  autoSave: false,
                });
              }
            }
          },
        },
        controller.signal,
      );
      if (accumulated) {
        await draft.flushSave();
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setStreaming(false);
      streamAbortRef.current = null;
    }
  };

  const handlePolish = async () => {
    setPolishing(true);
    setError(null);
    try {
      await draft.flushSave();
      const res = await api.polishShort(bookId);
      if (res.blurb_pack) {
        updatePlan({ blurb_pack: res.blurb_pack });
      }
      setDiffHunks(res.hunks ?? []);
      const init: Record<string, HunkDecision> = {};
      for (const h of res.hunks ?? []) init[h.id] = 'pending';
      setDiffDecisions(init);
      setDiffOpen(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setPolishing(false);
    }
  };

  const handleApplyPolish = async () => {
    const merged = applyAcceptedHunks(plan.draft_content || '', diffHunks, diffDecisions);
    updatePlan({ draft_content: merged });
    await draft.flushSave();
    setDiffOpen(false);
    setToast('已应用短篇精修修订块。');
  };

  const handlePromote = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!promoteId.trim() || !promoteTitle.trim()) return;
    setPromoting(true);
    setError(null);
    try {
      const created = await api.promoteShort(bookId, {
        new_book_id: promoteId.trim(),
        title: promoteTitle.trim(),
      });
      setPromoteOpen(false);
      navigate(`/console/books/${encodeURIComponent(created.summary.id)}/planner`);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setPromoting(false);
    }
  };

  return (
    <div className="max-w-7xl mx-auto px-4 md:px-6 py-5 flex flex-col gap-5">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-xl font-bold text-[var(--nf-ink)]">
            独立短篇工坊（{bookId}）
          </h1>
          <p className="text-xs text-[var(--nf-ink-muted)] mt-0.5">
            专为 1–15 章高密度反转短篇打造：故事核 · 8–12 节情绪过山车 · 整篇流式成稿与去 AI 味精修
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <SaveStateBadge
            state={draft.saveState}
            error={draft.saveError}
            onRetry={() => void draft.flushSave()}
            onDiscardRecovered={draft.discardRecovered}
            testId="nf-short-save-state"
          />
          <button
            type="button"
            data-testid="nf-short-save-btn"
            aria-label="保存短篇方案与正文"
            onClick={() => void draft.flushSave()}
            className="nf-btn text-xs"
          >
            <Save className="h-3.5 w-3.5" />
            保存
          </button>
          <button
            type="button"
            data-testid="nf-short-promote-btn"
            aria-label="一键延展成长篇世界模拟作品"
            onClick={() => {
              setPromoteId(`${bookId}_long`);
              setPromoteOpen(true);
            }}
            className="nf-btn nf-btn-jade text-xs"
          >
            <ArrowUpRight className="h-3.5 w-3.5" />
            延展成长篇
          </button>
        </div>
      </div>

      {error && (
        <div
          role="alert"
          data-testid="nf-short-error"
          className="rounded-lg border border-[var(--nf-crimson)] bg-[var(--nf-crimson-soft)] px-4 py-2 text-xs text-[var(--nf-crimson)]"
        >
          {error}
        </div>
      )}
      {toast && (
        <div
          role="status"
          data-testid="nf-short-toast"
          className="rounded-lg border border-[var(--nf-jade)] bg-[var(--nf-jade-soft)] px-4 py-2 text-xs text-[var(--nf-jade)]"
        >
          {toast}
        </div>
      )}

      {/* Story Core */}
      <section className="nf-card p-4 grid grid-cols-1 md:grid-cols-3 gap-3">
        <label className="flex flex-col gap-1 text-xs font-medium">
          故事核与核心冲突 (Story Core)
          <textarea
            rows={3}
            data-testid="nf-short-story-core"
            aria-label="短篇故事核"
            value={plan.story_core}
            onChange={(e) => updatePlan({ story_core: e.target.value })}
            placeholder="一句话交代极端处境、核心反转与情感炸点..."
            className="nf-input text-xs"
          />
        </label>
        <label className="flex flex-col gap-1 text-xs font-medium">
          开篇第一屏抓手 (Opening Hook)
          <textarea
            rows={3}
            data-testid="nf-short-opening-hook"
            aria-label="开篇第一屏抓手"
            value={plan.opening_hook}
            onChange={(e) => updatePlan({ opening_hook: e.target.value })}
            placeholder="前 300 字如何制造信息差与悬念抓手..."
            className="nf-input text-xs"
          />
        </label>
        <label className="flex flex-col gap-1 text-xs font-medium">
          主角人设反差 (Protagonist Contrast)
          <textarea
            rows={3}
            data-testid="nf-short-protagonist-contrast"
            aria-label="主角人设反差"
            value={plan.protagonist_contrast}
            onChange={(e) => updatePlan({ protagonist_contrast: e.target.value })}
            placeholder="表面身份 vs 真实底牌 / 隐忍 vs 爆发..."
            className="nf-input text-xs"
          />
        </label>
      </section>

      {/* 8-12 Beat Emotion Curve Editor */}
      <section
        data-testid="nf-short-emotion-section"
        aria-label="8 至 12 节情绪过山车曲线编辑器"
        className="nf-card p-4 flex flex-col gap-3"
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 className="text-sm font-semibold">
              8–12 节情绪过山车曲线（-9 绝望压抑 ~ +9 极致爽点反转）
            </h2>
            <p className="text-xs text-[var(--nf-ink-muted)]">
              当前共 {plan.beats.length} 节 · 金色圆点标注信息反转节点
            </p>
          </div>
          <button
            type="button"
            data-testid="nf-short-beat-add"
            aria-label="新增一个情绪节拍"
            disabled={plan.beats.length >= 15}
            onClick={() =>
              updatePlan({
                beats: [
                  ...plan.beats,
                  {
                    index: plan.beats.length + 1,
                    title: `第 ${plan.beats.length + 1} 节`,
                    summary: '',
                    emotion_score: 0,
                    twist: '',
                  },
                ],
              })
            }
            className="nf-btn text-xs"
          >
            <Plus className="h-3.5 w-3.5" />
            新增节拍
          </button>
        </div>

        <EmotionCurveSvg
          beats={plan.beats}
          selectedIndex={selectedBeatIdx}
          onSelectBeat={setSelectedBeatIdx}
        />

        <div className="grid grid-cols-1 md:grid-cols-2 gap-2.5 max-h-[340px] overflow-y-auto pr-1">
          {plan.beats.map((b, idx) => (
            <div
              key={idx}
              data-testid={`nf-short-beat-${idx}`}
              data-state={selectedBeatIdx === idx ? 'selected' : 'idle'}
              onClick={() => setSelectedBeatIdx(idx)}
              className={`rounded-lg border p-2.5 text-xs flex flex-col gap-2 ${
                selectedBeatIdx === idx
                  ? 'border-[var(--nf-accent)] bg-[var(--nf-accent-soft)]/25'
                  : 'border-[var(--nf-border)] bg-[var(--nf-bg)]'
              }`}
            >
              <div className="flex items-center gap-2">
                <span className="nf-mono font-bold text-[11px] text-[var(--nf-ink-muted)]">
                  B{idx + 1}
                </span>
                <input
                  data-testid={`nf-short-beat-${idx}-title`}
                  aria-label={`第 ${idx + 1} 节标题`}
                  value={b.title}
                  onChange={(e) => updateBeat(idx, { title: e.target.value })}
                  className="nf-input text-xs py-1 flex-1"
                />
                <input
                  type="range"
                  min={-9}
                  max={9}
                  step={1}
                  data-testid={`nf-short-beat-${idx}-score`}
                  aria-label={`第 ${idx + 1} 节情绪值 (-9 到 +9)`}
                  value={b.emotion_score}
                  onChange={(e) => updateBeat(idx, { emotion_score: Number(e.target.value) })}
                  className="w-20 accent-[var(--nf-accent)]"
                />
                <span className="nf-mono font-semibold w-7 text-right">
                  {b.emotion_score > 0 ? `+${b.emotion_score}` : b.emotion_score}
                </span>
                <button
                  type="button"
                  data-testid={`nf-short-beat-${idx}-remove`}
                  aria-label={`删除第 ${idx + 1} 节`}
                  disabled={plan.beats.length <= 2}
                  onClick={(e) => {
                    e.stopPropagation();
                    updatePlan({
                      beats: plan.beats
                        .filter((_, i) => i !== idx)
                        .map((item, i) => ({ ...item, index: i + 1 })),
                    });
                  }}
                  className="nf-btn nf-btn-ghost p-1 text-[var(--nf-crimson)]"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>
              <input
                data-testid={`nf-short-beat-${idx}-summary`}
                aria-label={`第 ${idx + 1} 节剧情摘要`}
                value={b.summary}
                onChange={(e) => updateBeat(idx, { summary: e.target.value })}
                placeholder="本节具体事件推进..."
                className="nf-input text-xs py-1"
              />
              <input
                data-testid={`nf-short-beat-${idx}-twist`}
                aria-label={`第 ${idx + 1} 节反转点标注（可选）`}
                value={b.twist || ''}
                onChange={(e) => updateBeat(idx, { twist: e.target.value })}
                placeholder="反转点标注（留空表示常规推进）"
                className="nf-input text-xs py-1"
              />
            </div>
          ))}
        </div>
      </section>

      {/* Full Streaming Draft & Polish */}
      <section className="nf-card p-4 flex flex-col gap-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <h2 className="text-sm font-semibold">整篇连贯正文</h2>
            <span className="nf-mono text-xs text-[var(--nf-ink-muted)]">
              {countCjkWords(plan.draft_content || '').toLocaleString()} 字
            </span>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {!streaming ? (
              <button
                type="button"
                data-testid="nf-short-stream-draft"
                aria-label="启动短篇整篇流式起草"
                onClick={() => void handleStreamShortDraft()}
                className="nf-btn nf-btn-primary text-xs"
              >
                <Sparkles className="h-3.5 w-3.5" />
                整篇流式起草 (SSE)
              </button>
            ) : (
              <button
                type="button"
                data-testid="nf-short-stop-stream"
                aria-label="停止短篇流式生成"
                onClick={() => {
                  streamAbortRef.current?.abort();
                  setStreaming(false);
                }}
                className="nf-btn nf-btn-danger text-xs"
              >
                <Square className="h-3.5 w-3.5" />
                停止生成
              </button>
            )}
            <button
              type="button"
              data-testid="nf-short-polish-btn"
              aria-label="执行全局一致性与去 AI 味精修"
              disabled={polishing || !(plan.draft_content || '').trim()}
              onClick={() => void handlePolish()}
              className="nf-btn text-xs"
            >
              <Wand2 className="h-3.5 w-3.5" />
              {polishing ? '精修分析中…' : '全局精修 & 卖点包'}
            </button>
          </div>
        </div>

        {diffOpen && (
          <HunkDiffViewer
            title="短篇全局一致性与去 AI 味精修 Diff"
            hunks={diffHunks}
            decisions={diffDecisions}
            onDecide={(id, d) => setDiffDecisions((prev) => ({ ...prev, [id]: d }))}
            onAcceptAll={() => {
              const next: Record<string, HunkDecision> = {};
              for (const h of diffHunks) next[h.id] = 'accepted';
              setDiffDecisions(next);
            }}
            onRejectAll={() => {
              const next: Record<string, HunkDecision> = {};
              for (const h of diffHunks) next[h.id] = 'rejected';
              setDiffDecisions(next);
            }}
            onApplyAccepted={() => void handleApplyPolish()}
            onDiscard={() => setDiffOpen(false)}
          />
        )}

        <textarea
          rows={18}
          data-testid="nf-short-draft-editor"
          aria-label="短篇完整正文编辑器"
          value={plan.draft_content || ''}
          onChange={(e) => updatePlan({ draft_content: e.target.value })}
          placeholder="点击“整篇流式起草”或在此直接撰写短篇全文..."
          className="nf-input nf-serif text-[15px] leading-[1.85] w-full p-4"
        />

        {plan.blurb_pack && (
          <div
            data-testid="nf-short-blurb-pack"
            className="rounded-lg border border-[var(--nf-border)] bg-[var(--nf-surface-2)] p-3 text-xs"
          >
            <div className="font-semibold mb-1">简介与卖点推荐包 (Blurb Pack)</div>
            <pre className="whitespace-pre-wrap break-words font-inherit m-0 text-[var(--nf-ink-secondary)]">
              {plan.blurb_pack}
            </pre>
          </div>
        )}
      </section>

      {/* Promote to Long-Form Modal */}
      {promoteOpen && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label="将短篇延展为长篇作品"
          data-testid="nf-short-promote-modal"
          data-state="open"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
        >
          <div className="nf-card w-full max-w-md p-5 shadow-xl">
            <div className="flex items-center justify-between mb-3">
              <h2 className="text-base font-semibold">一键延展成长篇作品</h2>
              <button
                type="button"
                data-testid="nf-short-promote-close"
                aria-label="关闭延展成长篇对话框"
                onClick={() => setPromoteOpen(false)}
                className="nf-btn nf-btn-ghost p-1"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <p className="text-xs text-[var(--nf-ink-muted)] mb-3">
              系统将创建一部全新的长篇世界模拟作品，自动承接本短篇的故事核与正文作为开篇，并完整保留原短篇。
            </p>
            <form onSubmit={handlePromote} className="flex flex-col gap-3">
              <label className="flex flex-col gap-1 text-xs font-medium">
                新长篇书目 ID
                <input
                  required
                  data-testid="nf-short-promote-id"
                  aria-label="新长篇书目 ID"
                  value={promoteId}
                  onChange={(e) => setPromoteId(e.target.value)}
                  className="nf-input nf-mono"
                />
              </label>
              <label className="flex flex-col gap-1 text-xs font-medium">
                新长篇书名
                <input
                  required
                  data-testid="nf-short-promote-title"
                  aria-label="新长篇书名"
                  value={promoteTitle}
                  onChange={(e) => setPromoteTitle(e.target.value)}
                  placeholder="输入新长篇书名"
                  className="nf-input"
                />
              </label>
              <div className="flex justify-end gap-2 mt-2">
                <button
                  type="button"
                  data-testid="nf-short-promote-cancel"
                  aria-label="取消延展"
                  onClick={() => setPromoteOpen(false)}
                  className="nf-btn text-xs"
                >
                  取消
                </button>
                <button
                  type="submit"
                  data-testid="nf-short-promote-submit"
                  aria-label="确认创建延展长篇作品"
                  disabled={promoting}
                  className="nf-btn nf-btn-jade text-xs"
                >
                  {promoting ? '创建中…' : '创建并进入长篇规划台'}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}
    </div>
  );
};
