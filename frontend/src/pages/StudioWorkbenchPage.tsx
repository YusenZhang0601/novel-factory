import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useNavigate, useParams } from 'react-router-dom';
import {
  ChevronLeft,
  ChevronRight,
  Lock,
  Sparkles,
  Square,
  Scissors,
  MessageSquarePlus,
  CheckCircle2,
  ShieldCheck,
  Database,
  History,
  Play,
  Pause,
  Send,
  Download,
  Unlock,
  RefreshCw,
  Trash2,
  Save,
  Eye,
  Layers,
} from 'lucide-react';
import { api } from '@/api/client';
import { streamSsePost } from '@/api/sse';
import type {
  ChapterDetail,
  ChapterMeta,
  ContextPack,
  CruiseState,
  DiffHunk,
  ImpactReport,
  InlineAnnotation,
  ReviewReport,
  WorldEvent,
} from '@/types/api';
import { useZeroLossDraft } from '@/hooks/useZeroLossDraft';
import { ChapterStatusBadge, SaveStateBadge, SeverityBadge } from '@/components/StatusBadge';
import { HunkDiffViewer, type HunkDecision } from '@/components/HunkDiffViewer';
import { applyAcceptedHunks } from '@/utils/diff';
import {
  countCjkWords,
  countRule152BlankLines,
  formatDateTime,
  formatPct,
  formatTokens,
  formatUsd,
} from '@/utils/format';

export const StudioWorkbenchPage: React.FC = () => {
  const { id: bookId = '', n: chapterParam = '1' } = useParams<{ id: string; n: string }>();
  const navigate = useNavigate();
  const chapterNum = Math.max(1, Number(chapterParam) || 1);

  const [chapters, setChapters] = useState<ChapterMeta[]>([]);
  const [chapterDetail, setChapterDetail] = useState<ChapterDetail | null>(null);
  const [contextPack, setContextPack] = useState<ContextPack | null>(null);
  const [excludeRecalls, setExcludeRecalls] = useState<string[]>([]);
  const [excludeRefs, setExcludeRefs] = useState<string[]>([]);

  // Mode Switch: Co-Create <-> Auto Cruise
  const [workMode, setWorkMode] = useState<'co_create' | 'auto_cruise'>('co_create');
  const [mobilePane, setMobilePane] = useState<'context' | 'editor' | 'inspector'>('editor');
  const [rightTab, setRightTab] = useState<'immune' | 'events' | 'runs'>('immune');

  // Streaming & Loading
  const [loading, setLoading] = useState(true);
  const [streaming, setStreaming] = useState(false);
  const [streamSteeringNote, setStreamSteeringNote] = useState('');
  const streamAbortRef = useRef<AbortController | null>(null);

  // Editor & Line Jump
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const [highlightedLine, setHighlightedLine] = useState<number | null>(null);

  // Inline Annotations
  const [annotations, setAnnotations] = useState<InlineAnnotation[]>([]);
  const [selQuote, setSelQuote] = useState('');
  const [selStart, setSelStart] = useState(0);
  const [selEnd, setSelEnd] = useState(0);
  const [selComment, setSelComment] = useState('');

  // Red/Green Hunk Diff Session
  const [diffTitle, setDiffTitle] = useState('');
  const [diffSummary, setDiffSummary] = useState('');
  const [diffHunks, setDiffHunks] = useState<DiffHunk[]>([]);
  const [diffDecisions, setDiffDecisions] = useState<Record<string, HunkDecision>>({});
  const [diffOpen, setDiffOpen] = useState(false);
  const [diffSourceAction, setDiffSourceAction] = useState<'cut' | 'annotate' | null>(null);

  // Immune & Review
  const [review, setReview] = useState<ReviewReport | null>(null);
  const [reviewBusy, setReviewBusy] = useState(false);
  const [ackCodes, setAckCodes] = useState<string[]>([]);

  // Event Extraction & Commit
  const [proposedEvents, setProposedEvents] = useState<WorldEvent[]>([]);
  const [selectedEventIds, setSelectedEventIds] = useState<Record<string, boolean>>({});
  const [extractBusy, setExtractBusy] = useState(false);
  const [commitBusy, setCommitBusy] = useState(false);
  const [commitSummary, setCommitSummary] = useState('');

  // Reopen Finalized Impact Guard
  const [reopenModalOpen, setReopenModalOpen] = useState(false);
  const [reopenImpact, setReopenImpact] = useState<ImpactReport | null>(null);
  const [reopenBusy, setReopenBusy] = useState(false);

  // Auto Cruise State
  const [cruise, setCruise] = useState<CruiseState | null>(null);
  const [cruiseStart, setCruiseStart] = useState(chapterNum);
  const [cruiseEnd, setCruiseEnd] = useState(chapterNum + 4);
  const [cruiseMaxTokens, setCruiseMaxTokens] = useState(40000);
  const [cruiseAutoFinalize, setCruiseAutoFinalize] = useState(false);
  const [steeringInput, setSteeringInput] = useState('');
  const [steeringFeedback, setSteeringFeedback] = useState<string | null>(null);

  // Alerts
  const [error, setError] = useState<string | null>(null);
  const [toast, setToast] = useState<string | null>(null);

  const chapterStatus = chapterDetail?.meta.status ?? 'draft';
  const isFrozen = chapterStatus === 'published_frozen';
  const isFinalized = chapterStatus === 'finalized';
  // Guard BOTH published_frozen (permanent) and finalized (must run Impact Analysis + Reopen first)
  const isReadOnly = chapterDetail === null || chapterStatus !== 'draft';
  const loadSeqRef = useRef<number>(0);

  // Immediately abort streams and clear chapter-scoped transient UI state whenever (bookId, chapterNum) changes
  useEffect(() => {
    streamAbortRef.current?.abort();
    streamAbortRef.current = null;
    setStreaming(false);
    setChapterDetail(null);
    setContextPack(null);
    setExcludeRecalls([]);
    setExcludeRefs([]);
    setAnnotations([]);
    setSelQuote('');
    setSelStart(0);
    setSelEnd(0);
    setSelComment('');
    setDiffOpen(false);
    setDiffHunks([]);
    setDiffDecisions({});
    setDiffSourceAction(null);
    setReview(null);
    setAckCodes([]);
    setProposedEvents([]);
    setSelectedEventIds({});
    setCommitSummary('');
    setHighlightedLine(null);
    setStreamSteeringNote('');
    setReopenModalOpen(false);
    setReopenImpact(null);
    setError(null);
  }, [bookId, chapterNum]);

  const handleSaveChapter = useCallback(
    async (content: string) => {
      const targetBook = bookId;
      const targetCh = chapterNum;
      const updated = await api.saveChapter(targetBook, targetCh, {
        title: chapterDetail?.meta.title,
        content,
      });
      setChapterDetail((prev) =>
        prev && prev.meta.chapter_index === targetCh
          ? { ...prev, meta: updated, content }
          : prev,
      );
    },
    [bookId, chapterNum, chapterDetail?.meta.title],
  );

  // Zero-loss prose editor draft (key-isolated per book+chapter)
  const proseDraft = useZeroLossDraft<string>({
    storageKey: `chapter:${bookId}:ch${chapterNum}`,
    remoteValue: chapterDetail?.content ?? '',
    remoteReady: chapterDetail !== null,
    readOnly: isReadOnly,
    debounceMs: 1000,
    onSave: handleSaveChapter,
  });

  const loadChapterData = useCallback(async () => {
    if (!bookId) return;
    const seq = ++loadSeqRef.current;
    setLoading(true);
    setError(null);
    try {
      const [listRes, detailRes, cruiseRes] = await Promise.all([
        api.listChapters(bookId).catch(() => ({ chapters: [] })),
        api.getChapter(bookId, chapterNum).catch(() => null),
        api.getCruiseStatus(bookId).catch(() => null),
      ]);
      if (seq !== loadSeqRef.current) return;
      setChapters(listRes.chapters ?? []);
      if (detailRes) {
        setChapterDetail(detailRes);
        setReview(detailRes.last_review ?? null);
        const pending = detailRes.pending_deltas ?? [];
        setProposedEvents(pending);
        const initSel: Record<string, boolean> = {};
        for (const ev of pending) initSel[ev.id] = true;
        setSelectedEventIds(initSel);
      } else {
        // New chapter stub when not yet created on disk
        setChapterDetail({
          meta: {
            chapter_index: chapterNum,
            title: `第${chapterNum}章`,
            status: 'draft',
            world_time: chapterNum,
            pov: '',
            strand: 'quest',
            word_count: 0,
            sha256: '',
            updated_at: '',
          },
          content: '',
          runs: [],
        });
        setReview(null);
        setProposedEvents([]);
      }
      if (cruiseRes) {
        setCruise(cruiseRes);
        if (cruiseRes.status === 'running' || cruiseRes.status === 'paused') {
          setWorkMode('auto_cruise');
        }
      }
      setCruiseStart(chapterNum);
      setCruiseEnd(chapterNum + 4);
    } catch (err) {
      if (seq !== loadSeqRef.current) return;
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      if (seq === loadSeqRef.current) {
        setLoading(false);
      }
    }
  }, [bookId, chapterNum]);

  const loadContextPack = useCallback(async () => {
    if (!bookId) return;
    try {
      const pack = await api.getContextPack(bookId, chapterNum, {
        excludeRecalls,
        excludeRefs,
      });
      setContextPack(pack);
    } catch {
      // Context pack may not be available if backend offline
    }
  }, [bookId, chapterNum, excludeRecalls, excludeRefs]);

  useEffect(() => {
    void loadChapterData();
  }, [loadChapterData]);

  useEffect(() => {
    void loadContextPack();
  }, [loadContextPack]);

  // Poll Cruise status while running
  useEffect(() => {
    if (cruise?.status !== 'running') return;
    const id = window.setInterval(() => {
      void api
        .getCruiseStatus(bookId)
        .then((st) => setCruise(st))
        .catch(() => {});
    }, 3000);
    return () => window.clearInterval(id);
  }, [bookId, cruise?.status]);

  // Toggle context pack section
  const handleToggleContextSection = (sectionId: string, sourceType: string) => {
    const isRef = sourceType.toLowerCase().includes('ref');
    if (isRef) {
      setExcludeRefs((prev) =>
        prev.includes(sectionId) ? prev.filter((x) => x !== sectionId) : [...prev, sectionId],
      );
    } else {
      setExcludeRecalls((prev) =>
        prev.includes(sectionId) ? prev.filter((x) => x !== sectionId) : [...prev, sectionId],
      );
    }
  };

  // Live SSE Draft Stream
  const handleStreamDraft = async () => {
    if (isReadOnly || streaming) return;
    setStreaming(true);
    setError(null);
    setToast(null);
    const controller = new AbortController();
    streamAbortRef.current = controller;

    let accumulated = '';
    try {
      await streamSsePost(
        `/api/v1/books/${encodeURIComponent(bookId)}/chapters/${chapterNum}/draft`,
        {
          exclude_recalls: excludeRecalls,
          exclude_refs: excludeRefs,
          steering_note: streamSteeringNote.trim() || undefined,
        },
        {
          onEvent: (ev) => {
            try {
              const payload = JSON.parse(ev.data) as Record<string, unknown>;
              if (ev.event === 'token' && typeof payload.text === 'string') {
                accumulated += payload.text;
                proseDraft.setValue(accumulated, { autoSave: false });
              } else if (ev.event === 'done') {
                if (typeof payload.content === 'string') {
                  accumulated = payload.content;
                }
                proseDraft.setValue(accumulated, { autoSave: true });
                setToast(`流式成稿完成（${countCjkWords(accumulated)} 字）`);
              } else if (ev.event === 'error' && typeof payload.message === 'string') {
                setError(payload.message);
              }
            } catch {
              // raw token fallback
              if (ev.event === 'token') {
                accumulated += ev.data;
                proseDraft.setValue(accumulated, { autoSave: false });
              }
            }
          },
        },
        controller.signal,
      );
      if (accumulated) {
        await proseDraft.flushSave(accumulated);
        await loadChapterData();
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      if (accumulated) {
        // Zero-loss: keep partial streamed prose in localStorage & queue save
        proseDraft.setValue(accumulated, { autoSave: true });
      }
    } finally {
      setStreaming(false);
      streamAbortRef.current = null;
    }
  };

  const handleStopStream = () => {
    streamAbortRef.current?.abort();
    setStreaming(false);
    void proseDraft.flushSave();
    setToast('已中断流式生成并自动保存已输出正文。');
  };

  // Capture text selection for inline annotations
  const handleEditorSelect = () => {
    const el = textareaRef.current;
    if (!el) return;
    const start = el.selectionStart ?? 0;
    const end = el.selectionEnd ?? 0;
    if (end > start) {
      setSelStart(start);
      setSelEnd(end);
      setSelQuote(el.value.slice(start, end));
    }
  };

  const handleAddAnnotation = (e: React.FormEvent) => {
    e.preventDefault();
    if (!selQuote.trim() || !selComment.trim()) return;
    let start = selStart;
    let end = selEnd;
    if (end <= start) {
      const idx = proseDraft.value.indexOf(selQuote.trim());
      start = Math.max(0, idx);
      end = start + selQuote.trim().length;
    }
    const item: InlineAnnotation = {
      id: `ann_${Date.now()}_${annotations.length}`,
      start_offset: start,
      end_offset: end,
      selected_text: selQuote.trim(),
      comment: selComment.trim(),
    };
    setAnnotations((prev) => [...prev, item]);
    setSelQuote('');
    setSelComment('');
    setSelStart(0);
    setSelEnd(0);
  };

  const openDiffSession = (
    title: string,
    hunks: DiffHunk[],
    summary: string,
    source: 'cut' | 'annotate',
  ) => {
    setDiffTitle(title);
    setDiffHunks(hunks);
    setDiffSummary(summary);
    setDiffSourceAction(source);
    const init: Record<string, HunkDecision> = {};
    for (const h of hunks) init[h.id] = 'pending';
    setDiffDecisions(init);
    setDiffOpen(true);
  };

  const handleBatchAnnotateRevise = async () => {
    if (isReadOnly || annotations.length === 0) return;
    setError(null);
    setReviewBusy(true);
    try {
      await proseDraft.flushSave();
      const res = await api.annotateReviseChapter(bookId, chapterNum, annotations);
      openDiffSession(
        `按 ${annotations.length} 条划词批注批量修订 Diff`,
        res.hunks ?? [],
        '逐块审阅并采纳，绝不无 Diff 盲覆盖',
        'annotate',
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setReviewBusy(false);
    }
  };

  const handleAdversarialCut = async () => {
    if (isReadOnly) return;
    setError(null);
    setReviewBusy(true);
    try {
      await proseDraft.flushSave();
      const res = await api.cutDiffChapter(bookId, chapterNum, 400);
      openDiffSession(
        '对抗删减 Diff (Adversarial Cut)',
        res.hunks ?? [],
        `建议删减约 ${res.total_words_cut} 字废话/解释腔`,
        'cut',
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setReviewBusy(false);
    }
  };

  const handleApplyDiffHunks = async () => {
    const merged = applyAcceptedHunks(proseDraft.value, diffHunks, diffDecisions);
    proseDraft.setValue(merged, { autoSave: true });
    await proseDraft.flushSave(merged);
    setDiffOpen(false);
    if (diffSourceAction === 'annotate') {
      setAnnotations([]);
    }
    setToast('已应用所选红绿 Diff 修订块并保存。');
  };

  // Run Immune System + Cross-Model Sepia Critic
  const handleRunReview = async (opts: { llm: boolean; reader: boolean }) => {
    setReviewBusy(true);
    setError(null);
    try {
      if (!isReadOnly) await proseDraft.flushSave();
      const res = await api.reviewChapter(bookId, chapterNum, {
        run_llm_critic: opts.llm,
        run_reader_sim: opts.reader,
        ack_advisory_codes: ackCodes,
        proposed_events: proposedEvents.length > 0 ? proposedEvents : undefined,
      });
      setReview(res);
      setRightTab('immune');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setReviewBusy(false);
    }
  };

  // Jump editor cursor to diagnostic line number
  const jumpToLine = (lineNum?: number) => {
    if (!lineNum || lineNum < 1) return;
    setHighlightedLine(lineNum);
    setMobilePane('editor');
    const el = textareaRef.current;
    if (!el) return;
    const lines = el.value.split(/\r?\n/);
    let offset = 0;
    for (let i = 0; i < Math.min(lineNum - 1, lines.length); i++) {
      offset += lines[i].length + 1;
    }
    const lineLen = lines[Math.min(lineNum - 1, lines.length - 1)]?.length ?? 0;
    el.focus();
    el.setSelectionRange(offset, offset + lineLen);
    const approxLineHeight = 24;
    el.scrollTop = Math.max(0, (lineNum - 4) * approxLineHeight);
  };

  // Extract & Commit Events
  const handleExtractEvents = async () => {
    setExtractBusy(true);
    setError(null);
    try {
      if (!isReadOnly) await proseDraft.flushSave();
      const res = await api.extractEvents(bookId, chapterNum);
      setProposedEvents(res.proposed_events ?? []);
      const sel: Record<string, boolean> = {};
      for (const ev of res.proposed_events ?? []) sel[ev.id] = true;
      setSelectedEventIds(sel);
      if (res.solver_check) setReview(res.solver_check);
      setRightTab('events');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setExtractBusy(false);
    }
  };

  const handleCommitChapter = async (finalize: boolean) => {
    if (isReadOnly) return;
    setCommitBusy(true);
    setError(null);
    try {
      await proseDraft.flushSave();
      const chosenEvents = proposedEvents.filter((ev) => selectedEventIds[ev.id] !== false);
      const res = await api.commitChapter(bookId, chapterNum, {
        events: chosenEvents,
        finalize,
        ack_advisory_codes: ackCodes,
        summary: commitSummary.trim() || undefined,
      });
      setToast(
        `原子入账成功：${res.committed_events_count} 条世界事件 · 状态 ${res.chapter_status}`,
      );
      await loadChapterData();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setCommitBusy(false);
    }
  };

  // Guarded Reopen Finalized Chapter
  const handleOpenReopenGuard = async () => {
    setError(null);
    setReopenModalOpen(true);
    try {
      const imp = await api.getImpact(bookId, chapterNum);
      setReopenImpact(imp);
    } catch {
      setReopenImpact({
        chapter_index: chapterNum,
        affected_chapters: [],
        dependent_events_count: 0,
      });
    }
  };

  const handleConfirmReopen = async () => {
    setReopenBusy(true);
    setError(null);
    try {
      await api.reopenChapter(bookId, chapterNum, true);
      setReopenModalOpen(false);
      setToast(`第 ${chapterNum} 章已安全重开为草稿状态。`);
      await loadChapterData();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setReopenBusy(false);
    }
  };

  // Auto Cruise Actions
  const handleCruiseStart = async () => {
    setError(null);
    try {
      const st = await api.startCruise(bookId, {
        start_chapter: cruiseStart,
        end_chapter: cruiseEnd,
        max_tokens_per_chapter: cruiseMaxTokens,
        auto_finalize: cruiseAutoFinalize,
      });
      setCruise(st);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleCruiseControl = async (action: 'pause' | 'resume' | 'stop') => {
    setError(null);
    try {
      const st =
        action === 'pause'
          ? await api.pauseCruise(bookId)
          : action === 'resume'
            ? await api.resumeCruise(bookId)
            : await api.stopCruise(bookId);
      setCruise(st);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleSendSteering = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!steeringInput.trim()) return;
    setError(null);
    try {
      const res = await api.steerCruise(bookId, steeringInput.trim());
      setCruise(res.state);
      setSteeringFeedback(res.impact_note || '导演指令已注入巡航队列');
      setSteeringInput('');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const liveWords = useMemo(() => countCjkWords(proseDraft.value), [proseDraft.value]);
  const rule152Violations = useMemo(
    () => countRule152BlankLines(proseDraft.value),
    [proseDraft.value],
  );

  const prefixSections = useMemo(
    () => (contextPack?.sections ?? []).filter((s) => s.group === 'immutable_prefix'),
    [contextPack?.sections],
  );
  const suffixSections = useMemo(
    () => (contextPack?.sections ?? []).filter((s) => s.group === 'dynamic_suffix'),
    [contextPack?.sections],
  );

  const hasBlockingIssues = Boolean(review && !review.passed_blocking && review.blocking.length > 0);

  return (
    <div className="flex flex-col min-h-[calc(100vh-3.25rem)]">
      {/* Studio Top Bar */}
      <div className="border-b border-[var(--nf-border)] bg-[var(--nf-surface)] px-3 md:px-5 py-2.5 flex flex-wrap items-center justify-between gap-2.5">
        {/* Chapter Navigator & Status */}
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            data-testid="nf-studio-prev-chapter"
            aria-label="切换到上一章"
            disabled={chapterNum <= 1}
            onClick={() =>
              navigate(`/console/books/${encodeURIComponent(bookId)}/chapters/${chapterNum - 1}`)
            }
            className="nf-btn p-1.5"
          >
            <ChevronLeft className="h-4 w-4" />
          </button>

          <select
            data-testid="nf-studio-chapter-select"
            aria-label="选择当前编辑章节"
            value={chapterNum}
            onChange={(e) =>
              navigate(
                `/console/books/${encodeURIComponent(bookId)}/chapters/${Number(e.target.value)}`,
              )
            }
            className="nf-input nf-mono py-1 text-xs"
          >
            {chapters.some((c) => c.chapter_index === chapterNum) ? null : (
              <option value={chapterNum}>第 {chapterNum} 章 (新建)</option>
            )}
            {chapters.map((c) => (
              <option key={c.chapter_index} value={c.chapter_index}>
                Ch #{c.chapter_index} {c.title} [{c.status}]
              </option>
            ))}
          </select>

          <button
            type="button"
            data-testid="nf-studio-next-chapter"
            aria-label="切换到下一章"
            onClick={() =>
              navigate(`/console/books/${encodeURIComponent(bookId)}/chapters/${chapterNum + 1}`)
            }
            className="nf-btn p-1.5"
          >
            <ChevronRight className="h-4 w-4" />
          </button>

          <ChapterStatusBadge status={chapterStatus} testId="nf-studio-status-badge" />

          <SaveStateBadge
            state={proseDraft.saveState}
            error={proseDraft.saveError}
            onRetry={() => void proseDraft.flushSave()}
            onDiscardRecovered={proseDraft.discardRecovered}
            testId="nf-studio-save-state"
          />

          <span
            data-testid="nf-studio-wordcount"
            className="nf-mono text-xs text-[var(--nf-ink-secondary)] px-2 py-0.5 rounded bg-[var(--nf-surface-2)]"
          >
            {liveWords.toLocaleString()} 字
          </span>

          <span
            data-testid="nf-studio-rule152-badge"
            data-state={rule152Violations === 0 ? 'clean' : 'warning'}
            className={`text-[11px] px-2 py-0.5 rounded ${
              rule152Violations === 0
                ? 'bg-[var(--nf-jade-soft)] text-[var(--nf-jade)]'
                : 'bg-[var(--nf-amber-soft)] text-[var(--nf-amber)]'
            }`}
          >
            Rule152: {rule152Violations === 0 ? '0空行' : `${rule152Violations}处空行`}
          </span>
        </div>

        {/* Mode Switch (Co-Create <-> Auto Cruise) + Actions */}
        <div className="flex flex-wrap items-center gap-2">
          <div
            role="group"
            aria-label="创作生产模式一键切换"
            className="inline-flex rounded-lg border border-[var(--nf-border-strong)] p-0.5 bg-[var(--nf-surface-2)]"
          >
            <button
              type="button"
              data-testid="nf-studio-mode-switch"
              data-state={workMode}
              aria-label={
                workMode === 'co_create'
                  ? '当前为精雕共创模式，点击切换到工厂自动巡航模式'
                  : '当前为工厂自动巡航模式，点击切换到精雕共创模式'
              }
              onClick={() =>
                setWorkMode((m) => (m === 'co_create' ? 'auto_cruise' : 'co_create'))
              }
              className="inline-flex items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-semibold cursor-pointer transition-colors bg-[var(--nf-accent)] text-white"
            >
              {workMode === 'co_create' ? '模式：精雕共创 (Co-Create)' : '模式：自动巡航 (Auto Cruise)'}
            </button>
          </div>

          {chapterStatus === 'finalized' && (
            <button
              type="button"
              data-testid="nf-studio-reopen-btn"
              aria-label="重开已定稿章节并先运行下游影响分析"
              onClick={() => void handleOpenReopenGuard()}
              className="nf-btn text-xs"
            >
              <Unlock className="h-3.5 w-3.5" />
              重开修改
            </button>
          )}

          <a
            href={api.getExportUrl(bookId, 'md', chapterNum, chapterNum)}
            download
            data-testid="nf-studio-export-md"
            aria-label="导出本章纯净 Markdown"
            className="nf-btn text-xs no-underline"
          >
            <Download className="h-3.5 w-3.5" />
            导出 MD
          </a>
        </div>
      </div>

      {/* Auto Cruise Bar (visible when mode is auto_cruise) */}
      {workMode === 'auto_cruise' && (
        <section
          data-testid="nf-cruise-bar"
          data-state={cruise?.status ?? 'idle'}
          aria-label="自动巡航批量生产与实时导演干预面板"
          className="border-b border-[var(--nf-border-strong)] bg-[var(--nf-surface-2)] px-4 py-3 flex flex-col gap-3"
        >
          <div className="flex flex-wrap items-end justify-between gap-3">
            <div className="flex flex-wrap items-end gap-2.5">
              <label className="flex flex-col gap-0.5 text-[11px] font-medium">
                起始章
                <input
                  type="number"
                  min={1}
                  data-testid="nf-cruise-start-ch"
                  aria-label="巡航起始章节号"
                  value={cruiseStart}
                  onChange={(e) => setCruiseStart(Math.max(1, Number(e.target.value) || 1))}
                  className="nf-input nf-mono w-20 py-1 text-xs"
                />
              </label>
              <label className="flex flex-col gap-0.5 text-[11px] font-medium">
                结束章
                <input
                  type="number"
                  min={1}
                  data-testid="nf-cruise-end-ch"
                  aria-label="巡航结束章节号"
                  value={cruiseEnd}
                  onChange={(e) => setCruiseEnd(Math.max(1, Number(e.target.value) || 1))}
                  className="nf-input nf-mono w-20 py-1 text-xs"
                />
              </label>
              <label className="flex flex-col gap-0.5 text-[11px] font-medium">
                单章 Token 熔断
                <input
                  type="number"
                  step={5000}
                  data-testid="nf-cruise-max-tokens"
                  aria-label="单章最大 Token 熔断上限"
                  value={cruiseMaxTokens}
                  onChange={(e) => setCruiseMaxTokens(Number(e.target.value) || 40000)}
                  className="nf-input nf-mono w-28 py-1 text-xs"
                />
              </label>
              <label className="inline-flex items-center gap-1.5 text-xs pb-1.5 cursor-pointer">
                <input
                  type="checkbox"
                  data-testid="nf-cruise-auto-finalize"
                  aria-label="通过硬门禁后自动定稿入账"
                  checked={cruiseAutoFinalize}
                  onChange={(e) => setCruiseAutoFinalize(e.target.checked)}
                />
                过门禁自动定稿
              </label>

              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  data-testid="nf-cruise-start-btn"
                  aria-label="启动工厂自动巡航"
                  disabled={cruise?.status === 'running'}
                  onClick={() => void handleCruiseStart()}
                  className="nf-btn nf-btn-primary text-xs"
                >
                  <Play className="h-3.5 w-3.5" />
                  启动巡航
                </button>
                <button
                  type="button"
                  data-testid="nf-cruise-pause-btn"
                  aria-label="暂停自动巡航"
                  disabled={cruise?.status !== 'running'}
                  onClick={() => void handleCruiseControl('pause')}
                  className="nf-btn text-xs"
                >
                  <Pause className="h-3.5 w-3.5" />
                  暂停
                </button>
                {cruise?.status === 'paused' && (
                  <button
                    type="button"
                    data-testid="nf-cruise-resume-btn"
                    aria-label="恢复自动巡航"
                    onClick={() => void handleCruiseControl('resume')}
                    className="nf-btn nf-btn-jade text-xs"
                  >
                    恢复
                  </button>
                )}
                <button
                  type="button"
                  data-testid="nf-cruise-stop-btn"
                  aria-label="停止自动巡航"
                  disabled={!cruise || cruise.status === 'idle' || cruise.status === 'stopped'}
                  onClick={() => void handleCruiseControl('stop')}
                  className="nf-btn nf-btn-danger text-xs"
                >
                  <Square className="h-3.5 w-3.5" />
                  停止
                </button>
              </div>
            </div>

            <div className="nf-mono text-xs text-[var(--nf-ink-secondary)]">
              状态: <strong>{cruise?.status ?? 'idle'}</strong>
              {cruise?.current_chapter ? ` · 当前 Ch#${cruise.current_chapter}` : ''}
              {cruise?.tokens_used ? ` · 已耗 ${formatTokens(cruise.tokens_used)} tok` : ''}
              {cruise?.pause_reason ? ` · 暂停原因: ${cruise.pause_reason}` : ''}
            </div>
          </div>

          {/* Live Director Steering Input */}
          <form onSubmit={handleSendSteering} className="flex flex-wrap items-center gap-2">
            <input
              data-testid="nf-cruise-steering-input"
              aria-label="实时导演干预指令输入框"
              value={steeringInput}
              onChange={(e) => setSteeringInput(e.target.value)}
              placeholder="实时导演干预（无需停机）：例如“下一章把节奏拉紧，让配角提前察觉密信疑点”"
              className="nf-input flex-1 min-w-[240px] text-xs"
            />
            <button
              type="submit"
              data-testid="nf-cruise-steering-send"
              aria-label="发送实时导演干预指令"
              className="nf-btn nf-btn-primary text-xs"
            >
              <Send className="h-3.5 w-3.5" />
              注入导演指令
            </button>
            {steeringFeedback && (
              <span
                data-testid="nf-cruise-steering-feedback"
                className="text-xs text-[var(--nf-jade)]"
              >
                {steeringFeedback}
              </span>
            )}
          </form>
        </section>
      )}

      {/* Alerts */}
      {error && (
        <div
          role="alert"
          data-testid="nf-studio-error"
          className="mx-4 mt-3 rounded-lg border border-[var(--nf-crimson)] bg-[var(--nf-crimson-soft)] px-3 py-2 text-xs text-[var(--nf-crimson)]"
        >
          {error}
        </div>
      )}
      {toast && (
        <div
          role="status"
          data-testid="nf-studio-toast"
          className="mx-4 mt-3 rounded-lg border border-[var(--nf-jade)] bg-[var(--nf-jade-soft)] px-3 py-2 text-xs text-[var(--nf-jade)]"
        >
          {toast}
        </div>
      )}

      {/* Mobile/iPad Pane Selector */}
      <div className="lg:hidden flex border-b border-[var(--nf-border)] bg-[var(--nf-surface)] px-3 py-1.5 gap-1.5">
        {(
          [
            ['context', '左栏：上下文包'],
            ['editor', '中栏：正文与 Diff'],
            ['inspector', '右栏：免疫与入账'],
          ] as const
        ).map(([paneId, label]) => (
          <button
            key={paneId}
            type="button"
            data-testid={`nf-studio-mobile-pane-${paneId}`}
            data-state={mobilePane === paneId ? 'active' : 'inactive'}
            aria-label={`切换到${label}`}
            onClick={() => setMobilePane(paneId)}
            className={`nf-btn flex-1 text-xs py-1 ${
              mobilePane === paneId ? 'nf-btn-primary' : ''
            }`}
          >
            {label}
          </button>
        ))}
      </div>

      {/* Main 3-Pane Responsive Grid */}
      <div className="flex-1 grid grid-cols-1 lg:grid-cols-12 divide-y lg:divide-y-0 lg:divide-x divide-[var(--nf-border)]">
        {/* LEFT PANE: Transparent Context Pack Preview */}
        <aside
          data-testid="nf-studio-context-pane"
          aria-label="Prefix-Cache 透明上下文打包预览栏"
          className={`lg:col-span-3 p-3.5 flex flex-col gap-3 bg-[var(--nf-surface)]/50 overflow-y-auto max-h-[calc(100vh-8rem)] ${
            mobilePane === 'context' ? 'flex' : 'hidden lg:flex'
          }`}
        >
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-1.5">
              <Layers className="h-4 w-4 text-[var(--nf-accent)]" />
              <h2 className="text-xs font-bold uppercase tracking-wide">透明上下文打包器</h2>
            </div>
            <button
              type="button"
              data-testid="nf-context-refresh"
              aria-label="刷新上下文打包预览"
              onClick={() => void loadContextPack()}
              className="nf-btn nf-btn-ghost p-1 text-xs"
            >
              <RefreshCw className="h-3.5 w-3.5" />
            </button>
          </div>

          <div className="grid grid-cols-2 gap-2 text-xs">
            <div className="rounded-lg bg-[var(--nf-prefix-bg)] border border-[var(--nf-prefix-border)] p-2">
              <div className="text-[10px] text-[var(--nf-ink-muted)]">预估总 Tokens</div>
              <div className="nf-mono font-semibold text-sm">
                {formatTokens(contextPack?.estimated_input_tokens)}
              </div>
            </div>
            <div className="rounded-lg bg-[var(--nf-prefix-bg)] border border-[var(--nf-prefix-border)] p-2">
              <div className="text-[10px] text-[var(--nf-ink-muted)]">Cache 命中率</div>
              <div
                data-testid="nf-context-cache-hit"
                className="nf-mono font-semibold text-sm text-[var(--nf-jade)]"
              >
                {formatPct(contextPack?.estimated_cache_hit_pct)}
              </div>
            </div>
          </div>

          {contextPack?.prefix_hash && (
            <div className="nf-mono text-[10px] text-[var(--nf-ink-muted)] truncate">
              Prefix SHA: {contextPack.prefix_hash.slice(0, 16)}
            </div>
          )}

          {/* Immutable Prefix Group */}
          <div className="flex flex-col gap-1.5">
            <div className="text-[11px] font-semibold text-[var(--nf-jade)]">
              [稳态前缀 · IMMUTABLE PREFIX] ({formatTokens(contextPack?.estimated_prefix_tokens)}{' '}
              tok)
            </div>
            {prefixSections.length === 0 ? (
              <div className="text-[11px] text-[var(--nf-ink-muted)]">暂无前缀分段</div>
            ) : (
              prefixSections.map((sec) => (
                <details
                  key={sec.id}
                  data-testid={`nf-context-section-${sec.id}`}
                  className="rounded-lg border border-[var(--nf-prefix-border)] bg-[var(--nf-prefix-bg)] p-2 text-xs"
                >
                  <summary className="cursor-pointer font-medium flex items-center justify-between gap-1">
                    <span className="truncate">{sec.title}</span>
                    <span className="nf-mono text-[10px] text-[var(--nf-ink-muted)] shrink-0">
                      {sec.tokens}t
                    </span>
                  </summary>
                  <pre className="mt-2 whitespace-pre-wrap break-words text-[11px] text-[var(--nf-ink-secondary)] max-h-40 overflow-y-auto m-0">
                    {sec.content}
                  </pre>
                </details>
              ))
            )}
          </div>

          {/* Dynamic Suffix Group (with FTS5 Recall & Reference Checkboxes) */}
          <div className="flex flex-col gap-1.5">
            <div className="text-[11px] font-semibold text-[var(--nf-amber)]">
              [动态后缀 · DYNAMIC SUFFIX]
            </div>
            {suffixSections.length === 0 ? (
              <div className="text-[11px] text-[var(--nf-ink-muted)]">暂无动态后缀分段</div>
            ) : (
              suffixSections.map((sec) => {
                const included = !sec.excluded;
                return (
                  <div
                    key={sec.id}
                    data-testid={`nf-context-section-${sec.id}`}
                    data-state={included ? 'included' : 'excluded'}
                    className={`rounded-lg border p-2 text-xs ${
                      included
                        ? 'border-[var(--nf-suffix-border)] bg-[var(--nf-suffix-bg)]'
                        : 'border-[var(--nf-border)] bg-[var(--nf-surface-2)] opacity-60'
                    }`}
                  >
                    <div className="flex items-center justify-between gap-1.5">
                      <label className="flex items-center gap-1.5 min-w-0 cursor-pointer flex-1">
                        {sec.toggleable && (
                          <input
                            type="checkbox"
                            data-testid={`nf-context-toggle-${sec.id}`}
                            aria-label={`勾选或剔除上下文片段 ${sec.title}`}
                            checked={included}
                            onChange={() => handleToggleContextSection(sec.id, sec.source_type)}
                          />
                        )}
                        <span className="font-medium truncate">{sec.title}</span>
                      </label>
                      <span className="nf-mono text-[10px] text-[var(--nf-ink-muted)] shrink-0">
                        {sec.tokens}t
                      </span>
                    </div>
                    <details className="mt-1">
                      <summary className="cursor-pointer text-[10px] text-[var(--nf-ink-muted)]">
                        预览片段 ({sec.source_type})
                      </summary>
                      <pre className="mt-1 whitespace-pre-wrap break-words text-[11px] text-[var(--nf-ink-secondary)] max-h-40 overflow-y-auto m-0">
                        {sec.content}
                      </pre>
                    </details>
                  </div>
                );
              })
            )}
          </div>
        </aside>

        {/* CENTER PANE: Pure Markdown Prose Editor + SSE Stream + Diff Viewer + Annotations */}
        <section
          data-testid="nf-studio-editor-pane"
          aria-label="主正文编辑与差异审阅区"
          className={`lg:col-span-5 p-4 flex flex-col gap-3 overflow-y-auto max-h-[calc(100vh-8rem)] ${
            mobilePane === 'editor' ? 'flex' : 'hidden lg:flex'
          }`}
        >
          {/* Constitutional Freeze Banner */}
          {isFrozen && (
            <div
              data-testid="nf-studio-frozen-banner"
              data-state="published_frozen"
              className="rounded-lg border border-[var(--nf-frozen)] bg-[var(--nf-frozen-soft)] px-3.5 py-2.5 text-xs text-[var(--nf-frozen)] flex items-start gap-2"
            >
              <Lock className="h-4 w-4 shrink-0 mt-0.5" />
              <div>
                <div className="font-semibold">
                  已发布宪法永久锁定（published_frozen）— 物理只读保护
                </div>
                <div className="nf-mono text-[11px] opacity-90 mt-0.5">
                  SHA-256: {chapterDetail?.meta.sha256 || 'verified'} · 严禁任何 AI 工序或覆写修改
                </div>
              </div>
            </div>
          )}

          {/* Finalized Guard Banner — requires Impact Analysis + Reopen before editing */}
          {isFinalized && (
            <div
              data-testid="nf-studio-finalized-banner"
              data-state="finalized"
              className="rounded-lg border border-[var(--nf-amber)] bg-[var(--nf-amber-soft)] px-3.5 py-2.5 text-xs text-[var(--nf-amber)] flex flex-wrap items-center justify-between gap-2"
            >
              <div className="flex items-start gap-2">
                <Lock className="h-4 w-4 shrink-0 mt-0.5" />
                <div>
                  <div className="font-semibold">
                    本章已定稿并入账世界事件（finalized）— 当前为只读保护状态
                  </div>
                  <div className="text-[11px] opacity-90 mt-0.5">
                    为防止因果链断裂，如需修改请先运行下游影响分析并确认重开为草稿。
                  </div>
                </div>
              </div>
              <button
                type="button"
                data-testid="nf-studio-finalized-reopen-btn"
                aria-label="运行下游影响分析并重开已定稿章节"
                onClick={() => void handleOpenReopenGuard()}
                className="nf-btn text-xs"
              >
                <Unlock className="h-3.5 w-3.5" />
                影响分析并重开
              </button>
            </div>
          )}

          {/* Prose Generation & Revision Action Bar */}
          <div className="flex flex-wrap items-center gap-2">
            {!streaming ? (
              <button
                type="button"
                data-testid="nf-studio-stream-draft"
                data-state="idle"
                aria-label="启动 SSE 实时流式起草本章正文"
                disabled={isReadOnly}
                onClick={() => void handleStreamDraft()}
                className="nf-btn nf-btn-primary text-xs"
              >
                <Sparkles className="h-3.5 w-3.5" />
                流式起草 (SSE)
              </button>
            ) : (
              <button
                type="button"
                data-testid="nf-studio-stop-stream"
                data-state="streaming"
                aria-label="停止流式起草并保留已生成内容"
                onClick={handleStopStream}
                className="nf-btn nf-btn-danger text-xs"
              >
                <Square className="h-3.5 w-3.5" />
                停止流式生成
              </button>
            )}

            <button
              type="button"
              data-testid="nf-studio-cut-diff"
              aria-label="触发异模对抗删减 Diff"
              disabled={isReadOnly || reviewBusy || !proseDraft.value.trim()}
              onClick={() => void handleAdversarialCut()}
              className="nf-btn text-xs"
            >
              <Scissors className="h-3.5 w-3.5" />
              对抗删减 Diff
            </button>

            <button
              type="button"
              data-testid="nf-studio-save-btn"
              aria-label="手动立即保存当前章节正文"
              disabled={isReadOnly}
              onClick={() => void proseDraft.flushSave()}
              className="nf-btn text-xs"
            >
              <Save className="h-3.5 w-3.5" />
              保存正文
            </button>

            {highlightedLine && (
              <span className="nf-mono text-[11px] rounded bg-[var(--nf-accent-soft)] text-[var(--nf-accent)] px-2 py-0.5">
                已定位 L{highlightedLine}
              </span>
            )}
          </div>

          {/* Optional One-Shot Steering Note for Stream Draft */}
          {!isReadOnly && (
            <input
              data-testid="nf-studio-draft-steering"
              aria-label="本次流式起草临时补充指令"
              value={streamSteeringNote}
              onChange={(e) => setStreamSteeringNote(e.target.value)}
              placeholder="本次起草临时导演提示（可选）：如“开场直接切入雨夜审讯对话，减少心理独白”"
              className="nf-input text-xs"
            />
          )}

          {/* Diff Viewer Overlay / Panel */}
          {diffOpen && (
            <HunkDiffViewer
              title={diffTitle}
              hunks={diffHunks}
              decisions={diffDecisions}
              summaryNote={diffSummary}
              readOnly={isReadOnly}
              onDecide={(hunkId, decision) =>
                setDiffDecisions((prev) => ({ ...prev, [hunkId]: decision }))
              }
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
              onApplyAccepted={() => void handleApplyDiffHunks()}
              onDiscard={() => setDiffOpen(false)}
              onRegenerate={
                diffSourceAction === 'cut'
                  ? () => void handleAdversarialCut()
                  : () => void handleBatchAnnotateRevise()
              }
            />
          )}

          {/* Pure Markdown Prose Editor */}
          <div className="flex-1 flex flex-col gap-1.5">
            <div className="flex items-center justify-between text-[11px] text-[var(--nf-ink-muted)]">
              <span>纯净 Markdown 正文（零反链污染）</span>
              <span className="nf-mono">
                {loading ? '加载中…' : `${proseDraft.value.split(/\r?\n/).length} 行`}
              </span>
            </div>
            <textarea
              ref={textareaRef}
              rows={20}
              readOnly={isReadOnly}
              data-testid="nf-studio-prose-editor"
              data-state={isReadOnly ? 'readonly' : streaming ? 'streaming' : 'editable'}
              aria-label="章节纯净 Markdown 正文编辑器"
              value={proseDraft.value}
              onSelect={handleEditorSelect}
              onChange={(e) => proseDraft.setValue(e.target.value)}
              placeholder="在此起草或审修纯净正文。划选任意句段即可添加批注并批量生成红绿 Diff..."
              className="nf-input nf-serif text-[15px] leading-[1.85] w-full flex-1 min-h-[360px] resize-y p-4"
            />
          </div>

          {/* Text-Selection Inline Annotation Composer & List (Human + Agent Dual-Citizen) */}
          <div
            data-testid="nf-studio-annotations-panel"
            aria-label="划词批注与批量修订面板"
            className="rounded-xl border border-[var(--nf-border)] bg-[var(--nf-surface)] p-3 flex flex-col gap-2.5"
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-1.5 text-xs font-semibold">
                <MessageSquarePlus className="h-3.5 w-3.5 text-[var(--nf-accent)]" />
                划词批注队列 ({annotations.length})
              </div>
              <button
                type="button"
                data-testid="nf-studio-annotate-revise"
                aria-label="按已添加的全部批注批量生成修订 Diff"
                disabled={isReadOnly || annotations.length === 0 || reviewBusy}
                onClick={() => void handleBatchAnnotateRevise()}
                className="nf-btn nf-btn-primary text-xs py-1"
              >
                按批注统一修稿 (Diff)
              </button>
            </div>

            {!isReadOnly && (
              <form onSubmit={handleAddAnnotation} className="grid grid-cols-1 sm:grid-cols-12 gap-2">
                <input
                  data-testid="nf-annotation-quote-input"
                  aria-label="批注对应的原文摘录（划词自动填入或手工输入）"
                  value={selQuote}
                  onChange={(e) => setSelQuote(e.target.value)}
                  placeholder="在正文划选文本（或直接粘贴待改原句）"
                  className="nf-input text-xs sm:col-span-5"
                />
                <input
                  data-testid="nf-annotation-comment-input"
                  aria-label="批注修改意见"
                  value={selComment}
                  onChange={(e) => setSelComment(e.target.value)}
                  placeholder="修改批注：如“删去总结腔，改成眼神动作描写”"
                  className="nf-input text-xs sm:col-span-5"
                />
                <button
                  type="submit"
                  data-testid="nf-annotation-add-btn"
                  aria-label="添加一条划词批注到修订队列"
                  disabled={!selQuote.trim() || !selComment.trim()}
                  className="nf-btn text-xs sm:col-span-2"
                >
                  加入批注
                </button>
              </form>
            )}

            {annotations.length > 0 && (
              <ul className="m-0 p-0 list-none flex flex-col gap-1.5">
                {annotations.map((ann, idx) => (
                  <li
                    key={ann.id}
                    data-testid={`nf-annotation-item-${idx}`}
                    className="rounded-lg bg-[var(--nf-surface-2)] px-2.5 py-2 text-xs flex items-start justify-between gap-2"
                  >
                    <div className="min-w-0">
                      <div className="nf-serif text-[11px] text-[var(--nf-ink-muted)] truncate">
                        “{ann.selected_text}”
                      </div>
                      <div className="text-[var(--nf-ink)] font-medium mt-0.5">{ann.comment}</div>
                    </div>
                    <button
                      type="button"
                      data-testid={`nf-annotation-remove-${idx}`}
                      aria-label={`删除第 ${idx + 1} 条批注`}
                      onClick={() =>
                        setAnnotations((prev) => prev.filter((item) => item.id !== ann.id))
                      }
                      className="nf-btn nf-btn-ghost p-1 text-[var(--nf-crimson)] shrink-0"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </section>

        {/* RIGHT PANE: Immune System & Critic / Event Delta Commit / Run History */}
        <aside
          data-testid="nf-studio-inspector-pane"
          aria-label="免疫审校、世界事件入账与运行账单栏"
          className={`lg:col-span-4 p-3.5 flex flex-col gap-3 bg-[var(--nf-surface)]/50 overflow-y-auto max-h-[calc(100vh-8rem)] ${
            mobilePane === 'inspector' ? 'flex' : 'hidden lg:flex'
          }`}
        >
          {/* Right Tabs */}
          <div role="tablist" aria-label="右侧工作面板切换" className="grid grid-cols-3 gap-1.5">
            <button
              type="button"
              role="tab"
              aria-selected={rightTab === 'immune'}
              data-testid="nf-studio-tab-immune"
              data-state={rightTab === 'immune' ? 'active' : 'inactive'}
              aria-label="切换到质量免疫与异模审校面板"
              onClick={() => setRightTab('immune')}
              className={`nf-btn text-xs py-1.5 px-2 ${
                rightTab === 'immune' ? 'nf-btn-primary' : ''
              }`}
            >
              <ShieldCheck className="h-3.5 w-3.5" />
              免疫审校
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={rightTab === 'events'}
              data-testid="nf-studio-tab-events"
              data-state={rightTab === 'events' ? 'active' : 'inactive'}
              aria-label="切换到世界事件提案与原子入账面板"
              onClick={() => setRightTab('events')}
              className={`nf-btn text-xs py-1.5 px-2 ${
                rightTab === 'events' ? 'nf-btn-primary' : ''
              }`}
            >
              <Database className="h-3.5 w-3.5" />
              事件入账
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={rightTab === 'runs'}
              data-testid="nf-studio-tab-runs"
              data-state={rightTab === 'runs' ? 'active' : 'inactive'}
              aria-label="切换到本章运行历史与 Token 指标面板"
              onClick={() => setRightTab('runs')}
              className={`nf-btn text-xs py-1.5 px-2 ${
                rightTab === 'runs' ? 'nf-btn-primary' : ''
              }`}
            >
              <History className="h-3.5 w-3.5" />
              运行账单
            </button>
          </div>

          {/* Right Tab 1: Immune System & Critic */}
          {rightTab === 'immune' && (
            <div className="flex flex-col gap-3">
              <div className="grid grid-cols-2 gap-1.5">
                <button
                  type="button"
                  data-testid="nf-immune-run-mechanical"
                  aria-label="运行 Layer 1 五大物理守恒与机械快检"
                  disabled={reviewBusy}
                  onClick={() => void handleRunReview({ llm: false, reader: false })}
                  className="nf-btn text-xs"
                >
                  L1 物理守恒快检
                </button>
                <button
                  type="button"
                  data-testid="nf-immune-run-sepia"
                  aria-label="运行 Layer 2 异模 Sepia 三遍叙事诊断"
                  disabled={reviewBusy}
                  onClick={() => void handleRunReview({ llm: true, reader: false })}
                  className="nf-btn nf-btn-primary text-xs"
                >
                  L2 异模 Sepia 审校
                </button>
                <button
                  type="button"
                  data-testid="nf-immune-run-readers"
                  aria-label="运行多读者人设模拟评价"
                  disabled={reviewBusy}
                  onClick={() => void handleRunReview({ llm: true, reader: true })}
                  className="nf-btn text-xs"
                >
                  <Eye className="h-3.5 w-3.5" />
                  多读者人设模拟
                </button>
                <button
                  type="button"
                  data-testid="nf-immune-cut-diff"
                  aria-label="执行对抗删减 Diff"
                  disabled={isReadOnly || reviewBusy}
                  onClick={() => void handleAdversarialCut()}
                  className="nf-btn text-xs"
                >
                  <Scissors className="h-3.5 w-3.5" />
                  对抗删减 Diff
                </button>
              </div>

              {!review ? (
                <div className="nf-card p-5 text-center text-xs text-[var(--nf-ink-muted)]">
                  点击上方按钮执行毫秒级 Rust 物理守恒校验或异模 Sepia 去 AI 味诊断。
                </div>
              ) : (
                <div className="flex flex-col gap-3">
                  {/* Gate Summary */}
                  <div
                    data-testid="nf-immune-summary"
                    data-state={review.passed_blocking ? 'passed' : 'blocked'}
                    className={`rounded-lg border p-3 text-xs ${
                      review.passed_blocking
                        ? 'border-[var(--nf-jade)] bg-[var(--nf-jade-soft)] text-[var(--nf-jade)]'
                        : 'border-[var(--nf-crimson)] bg-[var(--nf-crimson-soft)] text-[var(--nf-crimson)]'
                    }`}
                  >
                    <div className="font-semibold">
                      {review.passed_blocking
                        ? '硬阻断门禁通过（0 Blocking）'
                        : `存在 ${review.blocking.length} 项 Blocking 硬阻断违规`}
                    </div>
                    {review.solver_summary && (
                      <div className="mt-1 opacity-90 nf-mono text-[11px]">
                        字数 {review.solver_summary.word_count} · 句长标准差{' '}
                        {review.solver_summary.sentence_length_stddev.toFixed(1)} · AI 套话命中{' '}
                        {review.solver_summary.ai_cliche_hits} · 耗时{' '}
                        {review.solver_summary.elapsed_ms}ms
                      </div>
                    )}
                  </div>

                  {/* Blocking Issues */}
                  {review.blocking.length > 0 && (
                    <div className="flex flex-col gap-2">
                      <h3 className="text-xs font-bold text-[var(--nf-crimson)]">
                        Blocking 硬阻断 ({review.blocking.length})
                      </h3>
                      {review.blocking.map((iss, idx) => (
                        <div
                          key={`${iss.code}-${idx}`}
                          data-testid={`nf-immune-blocking-${idx}`}
                          className="rounded-lg border border-[var(--nf-crimson)]/40 bg-[var(--nf-surface)] p-2.5 text-xs flex flex-col gap-1"
                        >
                          <div className="flex items-center justify-between gap-1.5">
                            <div className="flex items-center gap-1.5">
                              <SeverityBadge severity="blocking" />
                              <span className="nf-mono text-[10px] font-semibold">
                                {iss.solver} / {iss.code}
                              </span>
                            </div>
                            {iss.line && (
                              <button
                                type="button"
                                data-testid={`nf-blocking-jump-${idx}`}
                                aria-label={`跳转到第 ${iss.line} 行`}
                                onClick={() => jumpToLine(iss.line)}
                                className="nf-mono text-[11px] text-[var(--nf-accent)] underline cursor-pointer bg-transparent border-0"
                              >
                                L{iss.line}
                              </button>
                            )}
                          </div>
                          <div className="text-[var(--nf-ink)]">{iss.message}</div>
                          {iss.suggestion && (
                            <div className="text-[11px] text-[var(--nf-ink-muted)]">
                              建议：{iss.suggestion}
                            </div>
                          )}
                        </div>
                      ))}
                    </div>
                  )}

                  {/* Advisory Issues with --ack toggle */}
                  {review.advisory.length > 0 && (
                    <div className="flex flex-col gap-2">
                      <h3 className="text-xs font-bold text-[var(--nf-amber)]">
                        Advisory 软提醒 ({review.advisory.length})
                      </h3>
                      {review.advisory.map((iss, idx) => {
                        const acked = ackCodes.includes(iss.code) || Boolean(iss.acknowledged);
                        return (
                          <div
                            key={`${iss.code}-${idx}`}
                            data-testid={`nf-immune-advisory-${idx}`}
                            data-state={acked ? 'acked' : 'open'}
                            className="rounded-lg border border-[var(--nf-amber)]/40 bg-[var(--nf-surface)] p-2.5 text-xs flex flex-col gap-1"
                          >
                            <div className="flex items-center justify-between gap-1.5">
                              <div className="flex items-center gap-1.5">
                                <SeverityBadge severity="advisory" />
                                <span className="nf-mono text-[10px]">{iss.code}</span>
                              </div>
                              <div className="flex items-center gap-2">
                                {iss.line && (
                                  <button
                                    type="button"
                                    data-testid={`nf-advisory-jump-${idx}`}
                                    aria-label={`跳转到第 ${iss.line} 行`}
                                    onClick={() => jumpToLine(iss.line)}
                                    className="nf-mono text-[11px] text-[var(--nf-accent)] underline cursor-pointer bg-transparent border-0"
                                  >
                                    L{iss.line}
                                  </button>
                                )}
                                <button
                                  type="button"
                                  data-testid={`nf-advisory-ack-${idx}`}
                                  data-state={acked ? 'acked' : 'unacked'}
                                  aria-label={`标记放行软提醒 ${iss.code}`}
                                  onClick={() =>
                                    setAckCodes((prev) =>
                                      prev.includes(iss.code)
                                        ? prev.filter((c) => c !== iss.code)
                                        : [...prev, iss.code],
                                    )
                                  }
                                  className="nf-btn py-0.5 px-1.5 text-[10px]"
                                >
                                  {acked ? '已 --ack 放行' : '放行 --ack'}
                                </button>
                              </div>
                            </div>
                            <div className="text-[var(--nf-ink)]">{iss.message}</div>
                          </div>
                        );
                      })}
                    </div>
                  )}

                  {/* Sepia 3-Pass Diagnostics with Line Jumps */}
                  {(review.sepia_passes ?? []).length > 0 && (
                    <div className="flex flex-col gap-2">
                      <h3 className="text-xs font-bold text-[var(--nf-ink)]">
                        Sepia 三遍叙事诊断（点击行号直达）
                      </h3>
                      {review.sepia_passes?.map((pass, pIdx) => (
                        <div
                          key={pIdx}
                          data-testid={`nf-sepia-pass-${pIdx}`}
                          className="rounded-lg border border-[var(--nf-border)] bg-[var(--nf-surface)] p-2.5 text-xs flex flex-col gap-1.5"
                        >
                          <div className="flex items-center justify-between">
                            <span className="font-semibold">{pass.pass_name}</span>
                            <span className="nf-mono text-[11px] text-[var(--nf-ink-muted)]">
                              {pass.findings?.length ?? 0} 条建议
                            </span>
                          </div>
                          <p className="text-[11px] text-[var(--nf-ink-secondary)] m-0">
                            {pass.summary}
                          </p>
                          {(pass.findings ?? []).map((f, fIdx) => (
                            <div
                              key={fIdx}
                              className="rounded bg-[var(--nf-surface-2)] p-2 text-[11px] flex flex-col gap-1"
                            >
                              <div className="flex items-center justify-between gap-2">
                                <span className="font-medium text-[var(--nf-ink)]">{f.issue}</span>
                                {f.line && (
                                  <button
                                    type="button"
                                    data-testid={`nf-sepia-jump-line-${f.line}`}
                                    aria-label={`跳转到正文第 ${f.line} 行`}
                                    onClick={() => jumpToLine(f.line)}
                                    className="nf-mono rounded bg-[var(--nf-accent-soft)] text-[var(--nf-accent)] px-1.5 py-0.5 text-[10px] font-semibold cursor-pointer border-0 shrink-0"
                                  >
                                    L{f.line}
                                  </button>
                                )}
                              </div>
                              {f.suggestion && (
                                <div className="text-[var(--nf-ink-muted)]">{f.suggestion}</div>
                              )}
                            </div>
                          ))}
                        </div>
                      ))}
                    </div>
                  )}

                  {/* Multi-Reader Persona Reactions */}
                  {(review.reader_reactions ?? []).length > 0 && (
                    <div className="flex flex-col gap-2">
                      <h3 className="text-xs font-bold text-[var(--nf-ink)]">多读者人设反馈</h3>
                      {review.reader_reactions?.map((r, idx) => (
                        <div
                          key={idx}
                          data-testid={`nf-reader-reaction-${idx}`}
                          className="rounded-lg border border-[var(--nf-border)] bg-[var(--nf-surface)] p-2.5 text-xs"
                        >
                          <div className="flex items-center justify-between font-semibold">
                            <span>{r.persona}</span>
                            <span className="nf-mono text-[var(--nf-jade)]">
                              追读力 {r.score}/10{r.drop_risk ? ` · ${r.drop_risk}` : ''}
                            </span>
                          </div>
                          <p className="text-[11px] text-[var(--nf-ink-secondary)] mt-1 mb-0">
                            {r.comment}
                          </p>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              )}
            </div>
          )}

          {/* Right Tab 2: Event Delta Commit Proposal */}
          {rightTab === 'events' && (
            <div className="flex flex-col gap-3">
              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  data-testid="nf-events-extract-btn"
                  aria-label="从当前章节正文自动抽取世界事件 Delta 提案"
                  disabled={extractBusy || !proseDraft.value.trim()}
                  onClick={() => void handleExtractEvents()}
                  className="nf-btn nf-btn-primary text-xs flex-1"
                >
                  <Sparkles className="h-3.5 w-3.5" />
                  {extractBusy ? '抽取验算中…' : '自动抽取事件 Delta'}
                </button>
              </div>

              {proposedEvents.length === 0 ? (
                <div className="nf-card p-5 text-center text-xs text-[var(--nf-ink-muted)]">
                  尚无待入账的事件提案。完成正文后点击“自动抽取事件 Delta”，系统将自动经过五大物理守恒校验器验算。
                </div>
              ) : (
                <div className="flex flex-col gap-2">
                  {proposedEvents.map((ev, idx) => (
                    <label
                      key={ev.id}
                      data-testid={`nf-event-proposal-${idx}`}
                      className="rounded-lg border border-[var(--nf-border)] bg-[var(--nf-surface)] p-2.5 text-xs flex items-start gap-2 cursor-pointer"
                    >
                      <input
                        type="checkbox"
                        disabled={isReadOnly}
                        data-testid={`nf-event-proposal-check-${idx}`}
                        aria-label={`勾选待入账事件 ${ev.summary || ev.id}`}
                        checked={selectedEventIds[ev.id] !== false}
                        onChange={(e) =>
                          setSelectedEventIds((prev) => ({
                            ...prev,
                            [ev.id]: e.target.checked,
                          }))
                        }
                        className="mt-0.5"
                      />
                      <div className="flex-1 min-w-0">
                        <div className="flex items-center gap-1.5 flex-wrap">
                          <span className="nf-mono rounded bg-[var(--nf-surface-2)] px-1.5 py-0.5 text-[10px] font-semibold">
                            {ev.event_type}
                          </span>
                          <span className="nf-mono text-[10px] text-[var(--nf-ink-muted)]">
                            t={ev.world_time}
                          </span>
                        </div>
                        <div className="font-medium mt-0.5">{ev.summary || ev.id}</div>
                        <pre className="nf-mono text-[10px] text-[var(--nf-ink-muted)] mt-1 whitespace-pre-wrap break-all m-0">
                          {JSON.stringify(ev.payload)}
                        </pre>
                      </div>
                    </label>
                  ))}
                </div>
              )}

              <div className="border-t border-[var(--nf-border)] pt-3 flex flex-col gap-2">
                <textarea
                  rows={2}
                  disabled={isReadOnly}
                  data-testid="nf-events-commit-summary"
                  aria-label="本章精炼摘要（入账 CHAPTER_SUMMARY）"
                  value={commitSummary}
                  onChange={(e) => setCommitSummary(e.target.value)}
                  placeholder="可选：200字精炼章摘（留空则由后端保留默认摘要）"
                  className="nf-input text-xs"
                />
                <div className="grid grid-cols-2 gap-2">
                  <button
                    type="button"
                    data-testid="nf-events-commit-draft-btn"
                    aria-label="仅入账选中事件但保持草稿状态"
                    disabled={isReadOnly || commitBusy || hasBlockingIssues}
                    onClick={() => void handleCommitChapter(false)}
                    className="nf-btn text-xs"
                  >
                    仅入账事件
                  </button>
                  <button
                    type="button"
                    data-testid="nf-events-commit-btn"
                    aria-label="一键原子入账事件并定稿本章"
                    disabled={isReadOnly || commitBusy || hasBlockingIssues}
                    onClick={() => void handleCommitChapter(true)}
                    className="nf-btn nf-btn-jade text-xs"
                  >
                    <CheckCircle2 className="h-3.5 w-3.5" />
                    {commitBusy ? '原子提交中…' : '原子入账并定稿'}
                  </button>
                </div>
                {hasBlockingIssues && (
                  <p className="text-[11px] text-[var(--nf-crimson)] m-0">
                    请先修复所有 Blocking 硬阻断违规后，方可原子提交定稿。
                  </p>
                )}
              </div>
            </div>
          )}

          {/* Right Tab 3: Run History & Token/Cache Metrics */}
          {rightTab === 'runs' && (
            <div className="flex flex-col gap-2">
              {(chapterDetail?.runs ?? []).length === 0 ? (
                <div className="nf-card p-5 text-center text-xs text-[var(--nf-ink-muted)]">
                  本章尚无 LLM 流水线调用记录。
                </div>
              ) : (
                (chapterDetail?.runs ?? []).map((run, idx) => {
                  const u = run.usage;
                  const hitRate =
                    u && u.input_tokens > 0 ? (u.cached_tokens || 0) / u.input_tokens : 0;
                  return (
                    <div
                      key={run.run_id || idx}
                      data-testid={`nf-studio-run-${idx}`}
                      className="rounded-lg border border-[var(--nf-border)] bg-[var(--nf-surface)] p-2.5 text-xs flex flex-col gap-1"
                    >
                      <div className="flex items-center justify-between">
                        <span className="font-semibold">
                          {run.step || u?.role} {u?.model ? `· ${u.model}` : ''}
                        </span>
                        <span className="nf-mono text-[11px] text-[var(--nf-accent)]">
                          {formatUsd(u?.cost_usd)}
                        </span>
                      </div>
                      <div className="nf-mono text-[11px] text-[var(--nf-ink-secondary)] flex flex-wrap gap-x-3 gap-y-0.5">
                        <span>In: {formatTokens(u?.input_tokens)}</span>
                        <span className="text-[var(--nf-jade)]">
                          Cache: {formatTokens(u?.cached_tokens)} ({formatPct(hitRate)})
                        </span>
                        <span>Out: {formatTokens(u?.output_tokens)}</span>
                        {u?.latency_ms ? <span>{u.latency_ms}ms</span> : null}
                      </div>
                      <div className="text-[10px] text-[var(--nf-ink-muted)] flex justify-between">
                        <span>{u?.provider || 'default'}</span>
                        <span>{formatDateTime(run.created_at)}</span>
                      </div>
                    </div>
                  );
                })
              )}
            </div>
          )}
        </aside>
      </div>

      {/* Guarded Reopen Finalized Chapter Modal */}
      {reopenModalOpen && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label="重开已定稿章节影响确认"
          data-testid="nf-studio-reopen-modal"
          data-state="open"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
        >
          <div className="nf-card w-full max-w-lg p-5 shadow-xl flex flex-col gap-3">
            <h2 className="text-base font-semibold text-[var(--nf-amber)]">
              重开已定稿第 {chapterNum} 章 · 下游影响分析
            </h2>
            <p className="text-xs text-[var(--nf-ink-secondary)] m-0">
              依赖本章的已入账事件数：{reopenImpact?.dependent_events_count ?? 0}，受波及后续章节数：
              {reopenImpact?.affected_chapters.length ?? 0}。
            </p>
            {(reopenImpact?.affected_chapters ?? []).length > 0 && (
              <ul className="m-0 pl-4 text-xs text-[var(--nf-ink-secondary)] max-h-40 overflow-y-auto">
                {reopenImpact?.affected_chapters.map((ac) => (
                  <li key={ac.chapter_index}>
                    第 {ac.chapter_index} 章：{ac.reasons.join('；')}
                  </li>
                ))}
              </ul>
            )}
            <div className="flex justify-end gap-2 mt-2">
              <button
                type="button"
                data-testid="nf-studio-reopen-cancel"
                aria-label="取消重开章节"
                onClick={() => setReopenModalOpen(false)}
                className="nf-btn text-xs"
              >
                取消
              </button>
              <button
                type="button"
                data-testid="nf-studio-reopen-confirm"
                aria-label="确认知晓下游影响并重开为草稿"
                disabled={reopenBusy}
                onClick={() => void handleConfirmReopen()}
                className="nf-btn nf-btn-primary text-xs"
              >
                {reopenBusy ? '重开中…' : '确认知晓影响并重开'}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
