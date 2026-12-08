import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Link, useNavigate, useParams } from 'react-router-dom';
import {
  PanelLeft,
  Lock,
  CheckCircle2,
  FileEdit,
  Plus,
  Sparkles,
  Compass,
  Scissors,
  Check,
  MoreHorizontal,
  ChevronLeft,
  ChevronRight,
  Square,
  X,
  RotateCcw,
  Download,
  Settings2,
  Play,
  MessageSquare,
} from 'lucide-react';
import { api } from '@/api/client';
import { streamSsePost } from '@/api/sse';
import type {
  BranchSet,
  ChapterDetail,
  ChapterMeta,
  CruiseState,
  DiagnosticIssue,
  DiffHunk,
  ImpactReport,
} from '@/types/api';
import { useZeroLossDraft } from '@/hooks/useZeroLossDraft';
import { SaveStateBadge } from '@/components/StatusBadge';
import { applyAcceptedHunks } from '@/utils/diff';
import { countCjkWords } from '@/utils/format';
import { humanizeDiagnostic } from '@/utils/authorCopy';

type Decision = 'pending' | 'accepted' | 'rejected';

/**
 * Surface 1 — 『作家极简模式』写作与阅读台 (`/books/:id/write` & `/books/:id/write/:n`)
 * 温润纸感双栏布局：左侧可折叠目录 + 中央宽阔阅读/写作柱 (`max-w-[740px]`, 18px, 1.9 行距)。
 * 严禁展示任何内部代码、solver 标识、world_time、Token/Cache 或原始 JSON。
 */
export const AuthorWritePage: React.FC = () => {
  const { id: bookId = '', n: chapterParam } = useParams<{ id: string; n?: string }>();
  const navigate = useNavigate();

  const [bookTitle, setBookTitle] = useState('');
  const [chapters, setChapters] = useState<ChapterMeta[]>([]);
  const [resolvedChapter, setResolvedChapter] = useState<number | null>(
    chapterParam ? Math.max(1, Number(chapterParam) || 1) : null,
  );
  const [chapterDetail, setChapterDetail] = useState<ChapterDetail | null>(null);
  const [chapterTitle, setChapterTitle] = useState('');
  const [sidebarOpen, setSidebarOpen] = useState(true);

  // Director Card (for empty draft chapters)
  const [directorPrompt, setDirectorPrompt] = useState('');
  const [manualEditorMode, setManualEditorMode] = useState(false);
  const [branchSet, setBranchSet] = useState<BranchSet | null>(null);
  const [forecasting, setForecasting] = useState(false);

  // Streaming & Busy flags
  const [loading, setLoading] = useState(true);
  const [streaming, setStreaming] = useState(false);
  const streamAbortRef = useRef<AbortController | null>(null);
  const loadSeqRef = useRef<number>(0);

  // Plain-Chinese Logic Health & Drawer
  const [blockingIssues, setBlockingIssues] = useState<DiagnosticIssue[]>([]);
  const [advisoryIssues, setAdvisoryIssues] = useState<DiagnosticIssue[]>([]);
  const [hasCheckedHealth, setHasCheckedHealth] = useState(false);
  const [checkingHealth, setCheckingHealth] = useState(false);
  const [issuesDrawerOpen, setIssuesDrawerOpen] = useState(false);

  // Calm Red/Green Diff Panel (for 一键精修去水 & 划词改写)
  const [diffOpen, setDiffOpen] = useState(false);
  const [diffTitle, setDiffTitle] = useState('');
  const [diffHunks, setDiffHunks] = useState<DiffHunk[]>([]);
  const [diffDecisions, setDiffDecisions] = useState<Record<string, Decision>>({});
  const [polishing, setPolishing] = useState(false);

  // Inline Selection Revise
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const [selectionQuote, setSelectionQuote] = useState('');
  const [selectionStart, setSelectionStart] = useState(0);
  const [selectionEnd, setSelectionEnd] = useState(0);
  const [selectionComment, setSelectionComment] = useState('');
  const [selectionBarOpen, setSelectionBarOpen] = useState(false);

  // Finalize & Reopen
  const [finalizing, setFinalizing] = useState(false);
  const [reopenModalOpen, setReopenModalOpen] = useState(false);
  const [reopenImpact, setReopenImpact] = useState<ImpactReport | null>(null);
  const [reopening, setReopening] = useState(false);

  // Subtle "More" Menu & Simple Auto-Run
  const [moreOpen, setMoreOpen] = useState(false);
  const [cruise, setCruise] = useState<CruiseState | null>(null);

  // Calm Notices
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const chapterNum = resolvedChapter ?? 1;
  const chapterStatus = chapterDetail?.meta.status ?? 'draft';
  const isFrozen = chapterStatus === 'published_frozen';
  const isFinalized = chapterStatus === 'finalized';
  const isReadOnly = chapterDetail === null || chapterStatus !== 'draft';

  // Sync URL param into resolvedChapter, or auto-resolve when hitting `/books/:id/write`
  useEffect(() => {
    if (chapterParam) {
      setResolvedChapter(Math.max(1, Number(chapterParam) || 1));
    } else {
      setResolvedChapter(null);
    }
  }, [bookId, chapterParam]);

  // Reset all chapter-scoped transient UI immediately when switching book or chapter
  useEffect(() => {
    streamAbortRef.current?.abort();
    streamAbortRef.current = null;
    setStreaming(false);
    setChapterDetail(null);
    setManualEditorMode(false);
    setDirectorPrompt('');
    setBranchSet(null);
    setBlockingIssues([]);
    setAdvisoryIssues([]);
    setHasCheckedHealth(false);
    setIssuesDrawerOpen(false);
    setDiffOpen(false);
    setDiffHunks([]);
    setDiffDecisions({});
    setSelectionQuote('');
    setSelectionComment('');
    setSelectionBarOpen(false);
    setReopenModalOpen(false);
    setReopenImpact(null);
    setMoreOpen(false);
    setNotice(null);
    setError(null);
  }, [bookId, resolvedChapter]);

  // Save handler bound to current chapter
  const handleSaveDraft = useCallback(
    async (content: string) => {
      if (!bookId || resolvedChapter === null) return;
      const targetCh = resolvedChapter;
      const updated = await api.saveChapter(bookId, targetCh, {
        title: chapterTitle || `第${targetCh}章`,
        content,
      });
      setChapterDetail((prev) =>
        prev && prev.meta.chapter_index === targetCh
          ? { ...prev, meta: updated, content }
          : prev,
      );
      setChapters((prev) => {
        const exists = prev.some((c) => c.chapter_index === targetCh);
        if (!exists) return [...prev, updated].sort((a, b) => a.chapter_index - b.chapter_index);
        return prev.map((c) => (c.chapter_index === targetCh ? updated : c));
      });
    },
    [bookId, resolvedChapter, chapterTitle],
  );

  const proseDraft = useZeroLossDraft<string>({
    storageKey: `chapter:${bookId}:ch${chapterNum}`,
    remoteValue: chapterDetail?.content ?? '',
    remoteReady: chapterDetail !== null && resolvedChapter !== null,
    readOnly: isReadOnly,
    debounceMs: 1000,
    onSave: handleSaveDraft,
  });

  // Load book + chapter list + chapter detail
  const loadData = useCallback(async () => {
    if (!bookId) return;
    const seq = ++loadSeqRef.current;
    setLoading(true);
    setError(null);
    try {
      const [bookRes, listRes, cruiseRes] = await Promise.all([
        api.getBook(bookId).catch(() => null),
        api.listChapters(bookId).catch(() => ({ chapters: [] })),
        api.getCruiseStatus(bookId).catch(() => null),
      ]);
      if (seq !== loadSeqRef.current) return;
      if (bookRes) setBookTitle(bookRes.summary.title);
      const sorted = (listRes.chapters ?? []).slice().sort((a, b) => a.chapter_index - b.chapter_index);
      setChapters(sorted);
      if (cruiseRes) setCruise(cruiseRes);

      let targetCh = resolvedChapter;
      if (targetCh === null) {
        const openDraft = sorted.find((c) => c.status === 'draft');
        targetCh = openDraft
          ? openDraft.chapter_index
          : Math.max(1, (sorted[sorted.length - 1]?.chapter_index ?? 0) + 1);
        setResolvedChapter(targetCh);
        navigate(`/books/${encodeURIComponent(bookId)}/write/${targetCh}`, { replace: true });
        return;
      }

      const detail = await api.getChapter(bookId, targetCh).catch(() => null);
      if (seq !== loadSeqRef.current) return;

      if (detail) {
        setChapterDetail(detail);
        setChapterTitle(detail.meta.title || `第${targetCh}章`);
        if (detail.last_review) {
          setBlockingIssues(detail.last_review.blocking ?? []);
          setAdvisoryIssues(detail.last_review.advisory ?? []);
          setHasCheckedHealth(true);
        }
      } else {
        setChapterDetail({
          meta: {
            chapter_index: targetCh,
            title: `第${targetCh}章`,
            status: 'draft',
            world_time: targetCh,
            pov: '',
            strand: 'quest',
            word_count: 0,
            sha256: '',
            updated_at: '',
          },
          content: '',
          runs: [],
        });
        setChapterTitle(`第${targetCh}章`);
      }
    } catch {
      if (seq !== loadSeqRef.current) return;
      setError('加载章节内容失败，请稍后刷新页面。');
    } finally {
      if (seq === loadSeqRef.current) {
        setLoading(false);
      }
    }
  }, [bookId, resolvedChapter, navigate]);

  useEffect(() => {
    void loadData();
  }, [loadData]);

  // Poll auto-run status calmly when running
  useEffect(() => {
    if (cruise?.status !== 'running') return;
    const id = window.setInterval(() => {
      void api
        .getCruiseStatus(bookId)
        .then((st) => setCruise(st))
        .catch(() => {});
    }, 3500);
    return () => window.clearInterval(id);
  }, [bookId, cruise?.status]);

  // Silent L1 mechanical logic check
  const runSilentHealthCheck = useCallback(async () => {
    if (!bookId || resolvedChapter === null) return;
    setCheckingHealth(true);
    try {
      const report = await api.reviewChapter(bookId, resolvedChapter, {
        run_llm_critic: false,
        run_reader_sim: false,
      });
      setBlockingIssues(report.blocking ?? []);
      setAdvisoryIssues(report.advisory ?? []);
      setHasCheckedHealth(true);
    } catch {
      // keep quiet unless author explicitly opened drawer
    } finally {
      setCheckingHealth(false);
    }
  }, [bookId, resolvedChapter]);

  // Stream draft (used by both "直接写这一章" and choosing one of 3 story branches)
  const startDraftStream = async (steeringOverride?: string) => {
    if (isReadOnly || streaming || resolvedChapter === null) return;
    setStreaming(true);
    setManualEditorMode(true);
    setBranchSet(null);
    setError(null);
    setNotice(null);

    const controller = new AbortController();
    streamAbortRef.current = controller;
    let accumulated = '';
    const steering = (steeringOverride ?? directorPrompt).trim();

    try {
      await streamSsePost(
        `/api/v1/books/${encodeURIComponent(bookId)}/chapters/${resolvedChapter}/draft`,
        { steering_note: steering || undefined },
        {
          onEvent: (ev) => {
            try {
              const payload = JSON.parse(ev.data) as Record<string, unknown>;
              if (ev.event === 'token' && typeof payload.text === 'string') {
                accumulated += payload.text;
                proseDraft.setValue(accumulated, { autoSave: false });
              } else if (ev.event === 'done') {
                if (typeof payload.content === 'string') accumulated = payload.content;
                proseDraft.setValue(accumulated, { autoSave: true });
              } else if (ev.event === 'error' && typeof payload.message === 'string') {
                setError(payload.message);
              }
            } catch {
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
        setNotice(`初稿已完成（约 ${countCjkWords(accumulated).toLocaleString('zh-CN')} 字），正在自动核对前后逻辑…`);
        await runSilentHealthCheck();
      }
    } catch {
      if (controller.signal.aborted) return;
      setError('生成过程中断，已写出的段落已为你保留。');
      if (accumulated) {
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
    setNotice('已暂停生成，当前正文已自动保存。');
  };

  // Forecast 3 story directions
  const handleForecastBranches = async () => {
    if (forecasting || resolvedChapter === null) return;
    setForecasting(true);
    setError(null);
    try {
      const res = await api.forecastBranches(bookId, {
        chapter_index: resolvedChapter,
        num_options: 3,
        prompt_hint: directorPrompt.trim() || undefined,
      });
      setBranchSet(res);
    } catch {
      setError('推演剧情走向失败，请稍后再试。');
    } finally {
      setForecasting(false);
    }
  };

  const handlePickBranch = async (optionId: string, optionSummary: string) => {
    if (!branchSet) return;
    setError(null);
    try {
      await api.selectBranch(bookId, branchSet.id, optionId);
      await startDraftStream(optionSummary);
    } catch {
      setError('选定走向失败，请重试。');
    }
  };

  // Polish / Cut Fluff -> Calm Red/Green Diff
  const handlePolishCut = async () => {
    if (isReadOnly || polishing || !proseDraft.value.trim()) return;
    setPolishing(true);
    setError(null);
    try {
      await proseDraft.flushSave();
      const res = await api.cutDiffChapter(bookId, chapterNum, 400);
      const hunks = res.hunks ?? [];
      setDiffTitle(
        hunks.length > 0
          ? `精修去水建议（可精简约 ${res.total_words_cut} 字冗余描写）`
          : '精修检查完成',
      );
      setDiffHunks(hunks);
      const init: Record<string, Decision> = {};
      for (const h of hunks) init[h.id] = 'pending';
      setDiffDecisions(init);
      setDiffOpen(true);
    } catch {
      setError('精修建议生成失败，请稍后再试。');
    } finally {
      setPolishing(false);
    }
  };

  // Inline Text Selection Revise
  const handleProseSelect = () => {
    if (isReadOnly) return;
    const el = textareaRef.current;
    if (!el) return;
    const start = el.selectionStart ?? 0;
    const end = el.selectionEnd ?? 0;
    if (end > start) {
      const selected = el.value.slice(start, end).trim();
      if (selected.length > 0) {
        setSelectionStart(start);
        setSelectionEnd(end);
        setSelectionQuote(selected);
        setSelectionBarOpen(true);
      }
    }
  };

  const handleSelectionRevise = async (e: React.FormEvent) => {
    e.preventDefault();
    if (isReadOnly || !selectionQuote.trim() || !selectionComment.trim()) return;
    setPolishing(true);
    setError(null);
    try {
      await proseDraft.flushSave();
      const idx = proseDraft.value.indexOf(selectionQuote.trim());
      const start = selectionEnd > selectionStart ? selectionStart : Math.max(0, idx);
      const end =
        selectionEnd > selectionStart ? selectionEnd : start + selectionQuote.trim().length;
      const res = await api.annotateReviseChapter(bookId, chapterNum, [
        {
          id: `author_rev_${Date.now()}`,
          start_offset: start,
          end_offset: end,
          selected_text: selectionQuote.trim(),
          comment: selectionComment.trim(),
        },
      ]);
      const hunks = res.hunks ?? [];
      setDiffTitle('按你的意见生成的改写方案');
      setDiffHunks(hunks);
      const init: Record<string, Decision> = {};
      for (const h of hunks) init[h.id] = 'pending';
      setDiffDecisions(init);
      setDiffOpen(true);
      setSelectionBarOpen(false);
      setSelectionComment('');
    } catch {
      setError('局部改写失败，请稍后重试。');
    } finally {
      setPolishing(false);
    }
  };

  const handleApplyDiff = async (acceptAllNow = false) => {
    const finalDecisions: Record<string, Decision> = acceptAllNow
      ? Object.fromEntries(diffHunks.map((h) => [h.id, 'accepted']))
      : diffDecisions;
    const merged = applyAcceptedHunks(proseDraft.value, diffHunks, finalDecisions);
    proseDraft.setValue(merged, { autoSave: true });
    await proseDraft.flushSave(merged);
    setDiffOpen(false);
    setNotice('修改已应用到正文并自动保存。');
    void runSilentHealthCheck();
  };

  // 1-Click Quick Finalize (Silent Background Event Extraction + Commit)
  const handleQuickFinalize = async () => {
    if (isReadOnly || finalizing || !proseDraft.value.trim()) return;
    setFinalizing(true);
    setError(null);
    setNotice(null);
    try {
      const res = await api.quickFinalizeChapter(bookId, chapterNum, {
        content: proseDraft.value,
        title: chapterTitle || `第${chapterNum}章`,
        ack_advisory: true,
      });
      setBlockingIssues(res.blocking_issues ?? []);
      setAdvisoryIssues(res.advisory_issues ?? []);
      setHasCheckedHealth(true);

      if (!res.finalized) {
        setIssuesDrawerOpen(true);
        setNotice('发现几处逻辑或格式问题，请先处理后再定稿。');
        return;
      }

      setNotice(`第 ${chapterNum} 章已定稿，故事脉络与人物状态已自动更新。`);
      await loadData();
    } catch {
      setError('定稿失败，请稍后重试。');
    } finally {
      setFinalizing(false);
    }
  };

  // Guarded Reopen for Finalized Non-Frozen Chapter
  const handleOpenReopen = async () => {
    setMoreOpen(false);
    setReopenModalOpen(true);
    try {
      const imp = await api.getImpact(bookId, chapterNum);
      setReopenImpact(imp);
    } catch {
      setReopenImpact({ chapter_index: chapterNum, affected_chapters: [], dependent_events_count: 0 });
    }
  };

  const handleConfirmReopen = async () => {
    setReopening(true);
    setError(null);
    try {
      await api.reopenChapter(bookId, chapterNum, true);
      setReopenModalOpen(false);
      setNotice(`第 ${chapterNum} 章已重新开启编辑。`);
      await loadData();
    } catch {
      setError('重开章节失败，请重试。');
    } finally {
      setReopening(false);
    }
  };

  const nextNewChapter = useMemo(() => {
    const maxCh = chapters.reduce((acc, c) => Math.max(acc, c.chapter_index), 0);
    return Math.max(1, maxCh + 1);
  }, [chapters]);

  // Simple Auto-Run (3 or 5 chapters) tucked in "More" menu
  const handleStartAutoRun = async (count: number) => {
    setMoreOpen(false);
    setError(null);
    const startCh = isReadOnly ? nextNewChapter : chapterNum;
    const endCh = startCh + count - 1;
    try {
      const st = await api.startCruise(bookId, {
        start_chapter: startCh,
        end_chapter: endCh,
        auto_finalize: false,
      });
      setCruise(st);
      setNotice(`已开始连续创作第 ${startCh} 至第 ${endCh} 章。`);
    } catch {
      setError('启动连续创作失败，请稍后重试。');
    }
  };

  const handleStopAutoRun = async () => {
    setMoreOpen(false);
    try {
      const st = await api.stopCruise(bookId);
      setCruise(st);
      setNotice('已停止连续创作。');
    } catch {
      setError('停止连续创作失败。');
    }
  };

  const jumpToLine = (lineNum?: number) => {
    if (!lineNum || lineNum < 1) return;
    setIssuesDrawerOpen(false);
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
    el.scrollTop = Math.max(0, (lineNum - 4) * 32);
  };

  const liveWords = useMemo(() => countCjkWords(proseDraft.value), [proseDraft.value]);
  const showDirectorCard =
    !loading &&
    chapterStatus === 'draft' &&
    !proseDraft.value.trim() &&
    !streaming &&
    !manualEditorMode;

  const humanBlocking = useMemo(() => blockingIssues.map(humanizeDiagnostic), [blockingIssues]);
  const humanAdvisory = useMemo(() => advisoryIssues.map(humanizeDiagnostic), [advisoryIssues]);

  const acceptedDiffCount = diffHunks.filter((h) => diffDecisions[h.id] === 'accepted').length;
  const healthState = !hasCheckedHealth
    ? 'unchecked'
    : blockingIssues.length > 0
      ? 'blocked'
      : 'clean';

  return (
    <div className="flex min-h-[calc(100vh-3.5rem)] bg-[var(--nf-bg)]">
      {/* Left Collapsible Slim Chapter Sidebar */}
      {sidebarOpen && (
        <aside
          data-testid="nf-write-sidebar"
          aria-label="章节目录侧边栏"
          className="w-64 shrink-0 border-r border-[var(--nf-border)] bg-[var(--nf-surface)] flex flex-col max-h-[calc(100vh-3.5rem)] sticky top-14"
        >
          <div className="px-4 py-3 border-b border-[var(--nf-border)] flex items-center justify-between gap-2">
            <div className="min-w-0">
              <div className="nf-serif text-sm font-bold text-[var(--nf-ink)] truncate">
                {bookTitle || '作品目录'}
              </div>
              <div className="text-[11px] text-[var(--nf-ink-muted)] mt-0.5">
                共 {chapters.length} 章
              </div>
            </div>
            <button
              type="button"
              data-testid="nf-write-sidebar-close"
              aria-label="收起章节目录"
              onClick={() => setSidebarOpen(false)}
              className="nf-btn nf-btn-ghost p-1.5"
            >
              <X className="h-4 w-4" />
            </button>
          </div>

          <div className="flex-1 overflow-y-auto px-2 py-2 flex flex-col gap-0.5">
            {chapters.map((c) => {
              const active = c.chapter_index === chapterNum;
              const StatusIcon =
                c.status === 'published_frozen'
                  ? Lock
                  : c.status === 'finalized'
                    ? CheckCircle2
                    : FileEdit;
              const statusHint =
                c.status === 'published_frozen'
                  ? '已发布'
                  : c.status === 'finalized'
                    ? '已定稿'
                    : '草稿';
              return (
                <Link
                  key={c.chapter_index}
                  to={`/books/${encodeURIComponent(bookId)}/write/${c.chapter_index}`}
                  data-testid={`nf-write-ch-link-${c.chapter_index}`}
                  data-state={active ? 'active' : c.status}
                  aria-label={`打开第 ${c.chapter_index} 章 ${c.title}（${statusHint}）`}
                  className={`flex items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-xs no-underline transition-colors ${
                    active
                      ? 'bg-[var(--nf-accent-soft)] text-[var(--nf-accent)] font-semibold'
                      : 'text-[var(--nf-ink-secondary)] hover:bg-[var(--nf-surface-2)] hover:text-[var(--nf-ink)]'
                  }`}
                >
                  <span className="truncate">
                    第{c.chapter_index}章 {c.title.replace(/^第\d+章\s*/, '')}
                  </span>
                  <StatusIcon
                    className={`h-3.5 w-3.5 shrink-0 ${
                      c.status === 'published_frozen'
                        ? 'text-[var(--nf-frozen)] opacity-70'
                        : c.status === 'finalized'
                          ? 'text-[var(--nf-jade)]'
                          : 'text-[var(--nf-amber)]'
                    }`}
                  />
                </Link>
              );
            })}
          </div>

          <div className="p-3 border-t border-[var(--nf-border)]">
            <button
              type="button"
              data-testid="nf-write-new-chapter-btn"
              aria-label={`新建并写第 ${nextNewChapter} 章`}
              onClick={() =>
                navigate(`/books/${encodeURIComponent(bookId)}/write/${nextNewChapter}`)
              }
              className="nf-btn nf-btn-primary w-full rounded-full py-2 text-xs"
            >
              <Plus className="h-3.5 w-3.5" />
              写第 {nextNewChapter} 章
            </button>
          </div>
        </aside>
      )}

      {/* Main Centered Editorial Column */}
      <div className="flex-1 flex flex-col min-w-0">
        {/* Minimal Sticky Top Bar */}
        <div className="sticky top-14 z-20 border-b border-[var(--nf-border)]/80 bg-[var(--nf-bg)]/95 backdrop-blur px-4 md:px-6 py-2.5">
          <div className="max-w-[740px] mx-auto flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              {!sidebarOpen && (
                <button
                  type="button"
                  data-testid="nf-write-sidebar-open"
                  aria-label="展开章节目录"
                  onClick={() => setSidebarOpen(true)}
                  className="nf-btn nf-btn-ghost p-1.5"
                >
                  <PanelLeft className="h-4 w-4" />
                </button>
              )}
              <span className="text-xs text-[var(--nf-ink-muted)]">
                第 {chapterNum} 章 · {liveWords.toLocaleString('zh-CN')} 字
              </span>
              {!isReadOnly && (
                <SaveStateBadge
                  state={proseDraft.saveState}
                  error={proseDraft.saveError}
                  onRetry={() => void proseDraft.flushSave()}
                  onDiscardRecovered={proseDraft.discardRecovered}
                  testId="nf-write-save-state"
                />
              )}
            </div>

            {/* Right Actions: ONLY 4 human controls for Drafts + Subtle More Menu */}
            <div className="flex flex-wrap items-center gap-2 relative">
              {isFrozen ? (
                <span
                  data-testid="nf-write-frozen-pill"
                  data-state="published_frozen"
                  className="inline-flex items-center gap-1.5 rounded-full bg-[var(--nf-frozen-soft)] text-[var(--nf-frozen)] px-3 py-1 text-xs font-medium"
                >
                  <Lock className="h-3.5 w-3.5" />
                  已发布定稿（只读）
                </span>
              ) : isFinalized ? (
                <button
                  type="button"
                  data-testid="nf-write-reopen-btn"
                  aria-label="重开本章修改"
                  onClick={() => void handleOpenReopen()}
                  className="nf-btn rounded-full px-3.5 py-1.5 text-xs"
                >
                  <RotateCcw className="h-3.5 w-3.5" />
                  重开修改
                </button>
              ) : !showDirectorCard ? (
                <>
                  {/* 1. Simple Health Pill */}
                  <button
                    type="button"
                    data-testid="nf-write-health-pill"
                    data-state={healthState}
                    aria-label="查看本章逻辑一致性检查结果"
                    onClick={() => {
                      if (!hasCheckedHealth) {
                        void runSilentHealthCheck().then(() => setIssuesDrawerOpen(true));
                      } else {
                        setIssuesDrawerOpen(true);
                      }
                    }}
                    className={`nf-btn rounded-full px-3 py-1.5 text-xs ${
                      healthState === 'unchecked'
                        ? ''
                        : healthState === 'blocked'
                          ? 'nf-btn-danger'
                          : 'border-[var(--nf-jade)]/40 bg-[var(--nf-jade-soft)] text-[var(--nf-jade)]'
                    }`}
                  >
                    {checkingHealth
                      ? '检查中…'
                      : !hasCheckedHealth
                        ? '检查逻辑'
                        : blockingIssues.length > 0
                          ? `🔴 发现 ${blockingIssues.length} 处穿帮`
                          : '🟢 逻辑无穿帮'}
                  </button>

                  {/* 2. 一键精修去水 */}
                  <button
                    type="button"
                    data-testid="nf-write-polish-btn"
                    aria-label="一键精修去水"
                    disabled={polishing || streaming || !proseDraft.value.trim()}
                    onClick={() => void handlePolishCut()}
                    className="nf-btn rounded-full px-3 py-1.5 text-xs"
                  >
                    <Scissors className="h-3.5 w-3.5" />
                    {polishing ? '精修中…' : '一键精修去水'}
                  </button>

                  {/* 3. Inline Selection Revise toggle (also auto-opens on text selection) */}
                  <button
                    type="button"
                    data-testid="nf-write-revise-toggle"
                    data-state={selectionBarOpen ? 'open' : 'closed'}
                    aria-label="按意见局部改写选中段落"
                    disabled={streaming || !proseDraft.value.trim()}
                    onClick={() => setSelectionBarOpen((v) => !v)}
                    className="nf-btn rounded-full px-3 py-1.5 text-xs"
                  >
                    <MessageSquare className="h-3.5 w-3.5" />
                    按意见改
                  </button>

                  {/* 4. 1-Click Quick Finalize */}
                  <button
                    type="button"
                    data-testid="nf-write-finalize-btn"
                    aria-label="一键定稿本章"
                    disabled={finalizing || streaming || !proseDraft.value.trim()}
                    onClick={() => void handleQuickFinalize()}
                    className="nf-btn nf-btn-jade rounded-full px-4 py-1.5 text-xs"
                  >
                    <Check className="h-3.5 w-3.5" />
                    {finalizing ? '定稿中…' : '定稿'}
                  </button>
                </>
              ) : null}

              {/* Subtle ⋯ More Menu */}
              <button
                type="button"
                data-testid="nf-write-more-btn"
                data-state={moreOpen ? 'open' : 'closed'}
                aria-label="打开更多操作菜单"
                onClick={() => setMoreOpen((v) => !v)}
                className="nf-btn nf-btn-ghost p-1.5 rounded-full"
              >
                <MoreHorizontal className="h-4 w-4" />
              </button>

              {moreOpen && (
                <div
                  data-testid="nf-write-more-menu"
                  className="absolute right-0 top-10 z-30 w-52 nf-card p-1.5 shadow-lg flex flex-col gap-0.5"
                >
                  {cruise?.status === 'running' ? (
                    <button
                      type="button"
                      data-testid="nf-write-autorun-stop"
                      aria-label="停止自动连续创作"
                      onClick={() => void handleStopAutoRun()}
                      className="nf-btn nf-btn-ghost justify-start text-xs text-[var(--nf-crimson)] w-full"
                    >
                      <Square className="h-3.5 w-3.5" />
                      停止连写（当前第 {cruise.current_chapter} 章）
                    </button>
                  ) : (
                    <>
                      <button
                        type="button"
                        data-testid="nf-write-autorun-3"
                        aria-label="连续自动写 3 章草稿"
                        onClick={() => void handleStartAutoRun(3)}
                        className="nf-btn nf-btn-ghost justify-start text-xs w-full"
                      >
                        <Play className="h-3.5 w-3.5" />
                        连续写 3 章
                      </button>
                      <button
                        type="button"
                        data-testid="nf-write-autorun-5"
                        aria-label="连续自动写 5 章草稿"
                        onClick={() => void handleStartAutoRun(5)}
                        className="nf-btn nf-btn-ghost justify-start text-xs w-full"
                      >
                        <Play className="h-3.5 w-3.5" />
                        连续写 5 章
                      </button>
                    </>
                  )}

                  {isFinalized && (
                    <button
                      type="button"
                      data-testid="nf-write-more-reopen"
                      aria-label="重开已定稿章节"
                      onClick={() => void handleOpenReopen()}
                      className="nf-btn nf-btn-ghost justify-start text-xs w-full"
                    >
                      <RotateCcw className="h-3.5 w-3.5" />
                      重开修改
                    </button>
                  )}

                  <a
                    href={api.getExportUrl(bookId, 'md', chapterNum, chapterNum)}
                    download
                    data-testid="nf-write-export-md"
                    aria-label="导出本章纯净正文"
                    onClick={() => setMoreOpen(false)}
                    className="nf-btn nf-btn-ghost justify-start text-xs w-full no-underline"
                  >
                    <Download className="h-3.5 w-3.5" />
                    导出本章正文
                  </a>

                  <Link
                    to={`/console/books/${encodeURIComponent(bookId)}/chapters/${chapterNum}`}
                    data-testid="nf-write-goto-console"
                    aria-label="在引擎后台查看本章详细参数"
                    onClick={() => setMoreOpen(false)}
                    className="nf-btn nf-btn-ghost justify-start text-xs w-full no-underline border-t border-[var(--nf-border)] mt-1 pt-2 rounded-none"
                  >
                    <Settings2 className="h-3.5 w-3.5" />
                    在引擎后台查看本章
                  </Link>
                </div>
              )}
            </div>
          </div>
        </div>

        {/* Calm Writing / Reading Body */}
        <div className="flex-1 px-4 md:px-8 py-8 md:py-10">
          <div className="max-w-[740px] mx-auto flex flex-col gap-6">
            {/* Active Auto-Run Banner */}
            {cruise?.status === 'running' && (
              <div
                data-testid="nf-write-autorun-banner"
                className="rounded-xl border border-[var(--nf-accent)]/30 bg-[var(--nf-accent-soft)]/50 px-4 py-3 text-xs flex items-center justify-between gap-3"
              >
                <span>
                  正在后台连续创作第 {cruise.current_chapter} 章（计划至第 {cruise.end_chapter} 章）…
                </span>
                <button
                  type="button"
                  data-testid="nf-write-autorun-banner-stop"
                  aria-label="暂停连续创作"
                  onClick={() => void handleStopAutoRun()}
                  className="nf-btn text-xs py-1"
                >
                  停止
                </button>
              </div>
            )}

            {/* Calm Notice & Error */}
            {error && (
              <div
                role="alert"
                data-testid="nf-write-error"
                className="rounded-xl border border-[var(--nf-crimson)]/40 bg-[var(--nf-crimson-soft)] px-4 py-3 text-sm text-[var(--nf-crimson)]"
              >
                {error}
              </div>
            )}
            {notice && (
              <div
                role="status"
                data-testid="nf-write-notice"
                className="rounded-xl border border-[var(--nf-jade)]/40 bg-[var(--nf-jade-soft)] px-4 py-3 text-sm text-[var(--nf-jade)] flex flex-wrap items-center justify-between gap-2"
              >
                <span>{notice}</span>
                {isFinalized && (
                  <button
                    type="button"
                    data-testid="nf-write-next-after-finalize"
                    aria-label={`开始写第 ${chapterNum + 1} 章`}
                    onClick={() =>
                      navigate(`/books/${encodeURIComponent(bookId)}/write/${chapterNum + 1}`)
                    }
                    className="nf-btn nf-btn-jade rounded-full px-3 py-1 text-xs"
                  >
                    继续写第 {chapterNum + 1} 章
                  </button>
                )}
              </div>
            )}

            {/* Chapter Heading */}
            <header className="flex flex-col gap-2">
              {isReadOnly ? (
                <h1 className="nf-serif text-2xl md:text-3xl font-bold text-[var(--nf-ink)] m-0 leading-snug">
                  {chapterTitle || `第 ${chapterNum} 章`}
                </h1>
              ) : (
                <input
                  data-testid="nf-write-title-input"
                  aria-label="章节标题"
                  value={chapterTitle}
                  onChange={(e) => setChapterTitle(e.target.value)}
                  onBlur={() => {
                    if (
                      !isReadOnly &&
                      chapterTitle.trim() &&
                      chapterTitle !== chapterDetail?.meta.title
                    ) {
                      void handleSaveDraft(proseDraft.value).catch(() => {
                        setError('保存章节标题失败，请重试。');
                      });
                    }
                  }}
                  placeholder={`第 ${chapterNum} 章 标题`}
                  className="nf-serif text-2xl md:text-3xl font-bold text-[var(--nf-ink)] bg-transparent border-0 border-b border-transparent focus:border-[var(--nf-border-strong)] focus:outline-none pb-1 w-full"
                />
              )}
            </header>

            {/* Finalized Non-Frozen Gentle Guard */}
            {isFinalized && (
              <div
                data-testid="nf-write-finalized-banner"
                data-state="finalized"
                className="rounded-xl border border-[var(--nf-jade)]/35 bg-[var(--nf-jade-soft)]/70 px-4 py-3 text-sm text-[var(--nf-jade)] flex flex-wrap items-center justify-between gap-2"
              >
                <span>本章已定稿并记入故事脉络。如需调整内容，可点击右侧重开修改。</span>
                <button
                  type="button"
                  data-testid="nf-write-finalized-reopen"
                  aria-label="重开已定稿章节进行修改"
                  onClick={() => void handleOpenReopen()}
                  className="nf-btn rounded-full px-3.5 py-1 text-xs"
                >
                  重开修改
                </button>
              </div>
            )}

            {/* CASE 1: Empty New Draft -> Clean Director Card */}
            {showDirectorCard && (
              <section
                data-testid="nf-write-director-card"
                aria-label="新章节创作引导卡片"
                className="nf-card p-6 md:p-8 flex flex-col gap-5 shadow-sm"
              >
                <div>
                  <h2 className="nf-serif text-lg font-semibold text-[var(--nf-ink)] m-0">
                    准备动笔第 {chapterNum} 章
                  </h2>
                  <p className="text-sm text-[var(--nf-ink-secondary)] mt-1 mb-0">
                    留空即可让助手承接上一章自动续写，或者先看 3 个不同走向再挑一条。
                  </p>
                </div>

                <textarea
                  rows={4}
                  data-testid="nf-write-director-prompt"
                  aria-label="说说这章你想写什么"
                  value={directorPrompt}
                  onChange={(e) => setDirectorPrompt(e.target.value)}
                  placeholder="说说这章你想写什么（可留空，AI 会顺着上一章接着写）"
                  className="nf-input nf-serif text-base leading-relaxed w-full p-4"
                />

                <div className="flex flex-wrap items-center gap-3">
                  <button
                    type="button"
                    data-testid="nf-write-start-draft"
                    aria-label="直接写这一章"
                    onClick={() => void startDraftStream()}
                    className="nf-btn nf-btn-primary rounded-full px-6 py-2.5 text-sm"
                  >
                    <Sparkles className="h-4 w-4" />
                    直接写这一章
                  </button>

                  <button
                    type="button"
                    data-testid="nf-write-forecast-btn"
                    aria-label="先看 3 个剧情走向"
                    disabled={forecasting}
                    onClick={() => void handleForecastBranches()}
                    className="nf-btn rounded-full px-5 py-2.5 text-sm"
                  >
                    <Compass className="h-4 w-4" />
                    {forecasting ? '构思走向中…' : '先看 3 个剧情走向'}
                  </button>

                  <button
                    type="button"
                    data-testid="nf-write-manual-start"
                    aria-label="自己从空白稿纸开始写"
                    onClick={() => setManualEditorMode(true)}
                    className="nf-btn nf-btn-ghost text-xs text-[var(--nf-ink-muted)] ml-auto"
                  >
                    我自己先动笔
                  </button>
                </div>

                {/* 3 Plain-Chinese Story Direction Cards */}
                {branchSet && branchSet.options.length > 0 && (
                  <div className="flex flex-col gap-3 pt-4 border-t border-[var(--nf-border)]">
                    <div className="text-xs font-medium text-[var(--nf-ink-secondary)]">
                      点选一个你喜欢的剧情走向，将立即按此展开起草：
                    </div>
                    <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
                      {branchSet.options.map((opt, idx) => (
                        <button
                          key={opt.id}
                          type="button"
                          data-testid={`nf-write-branch-card-${idx}`}
                          aria-label={`选择走向 ${opt.title} 并立即起草`}
                          onClick={() => void handlePickBranch(opt.id, `${opt.title}：${opt.summary}`)}
                          className="text-left rounded-xl border border-[var(--nf-border-strong)] bg-[var(--nf-bg)] hover:border-[var(--nf-accent)] p-4 flex flex-col justify-between gap-3 cursor-pointer transition-colors"
                        >
                          <div className="flex flex-col gap-1.5">
                            <div className="nf-serif text-sm font-bold text-[var(--nf-ink)]">
                              {opt.title}
                            </div>
                            <p className="text-xs text-[var(--nf-ink-secondary)] leading-relaxed m-0">
                              {opt.summary}
                            </p>
                          </div>
                          {opt.character_cost && (
                            <div className="text-[11px] text-[var(--nf-ink-muted)] pt-2 border-t border-[var(--nf-border)]">
                              代价：{opt.character_cost}
                            </div>
                          )}
                        </button>
                      ))}
                    </div>
                  </div>
                )}
              </section>
            )}

            {/* Streaming Stop Bar */}
            {streaming && (
              <div
                data-testid="nf-write-streaming-bar"
                className="rounded-xl border border-[var(--nf-accent)]/40 bg-[var(--nf-accent-soft)]/50 px-4 py-2.5 flex items-center justify-between text-xs"
              >
                <span className="text-[var(--nf-accent)] font-medium">
                  正在为你顺笔起草第 {chapterNum} 章…
                </span>
                <button
                  type="button"
                  data-testid="nf-write-stop-stream"
                  aria-label="暂停起草并保留已写内容"
                  onClick={handleStopStream}
                  className="nf-btn nf-btn-danger rounded-full py-1 px-3 text-xs"
                >
                  <Square className="h-3 w-3" />
                  暂停生成
                </button>
              </div>
            )}

            {/* Calm Plain-Chinese Red/Green Diff Comparison View */}
            {diffOpen && (
              <section
                data-testid="nf-write-diff-panel"
                aria-label="精修与改写对比视图"
                className="nf-card p-5 flex flex-col gap-4 border-[var(--nf-accent)]/40"
              >
                <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--nf-border)] pb-3">
                  <div>
                    <h2 className="nf-serif text-base font-bold text-[var(--nf-ink)] m-0">
                      {diffTitle}
                    </h2>
                    <p className="text-xs text-[var(--nf-ink-muted)] mt-0.5 mb-0">
                      共 {diffHunks.length} 处改动，可逐段决定采纳或保留原句。
                    </p>
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    {diffHunks.length > 0 && (
                      <button
                        type="button"
                        data-testid="nf-write-diff-accept-all"
                        aria-label="全部采纳并应用到正文"
                        onClick={() => void handleApplyDiff(true)}
                        className="nf-btn nf-btn-jade rounded-full px-4 py-1.5 text-xs"
                      >
                        <Check className="h-3.5 w-3.5" />
                        全部采纳
                      </button>
                    )}
                    {acceptedDiffCount > 0 && (
                      <button
                        type="button"
                        data-testid="nf-write-diff-apply"
                        aria-label="应用已勾选的改动"
                        onClick={() => void handleApplyDiff(false)}
                        className="nf-btn nf-btn-primary rounded-full px-4 py-1.5 text-xs"
                      >
                        应用已选 ({acceptedDiffCount})
                      </button>
                    )}
                    <button
                      type="button"
                      data-testid="nf-write-diff-close"
                      aria-label="关闭改写对比视图"
                      onClick={() => setDiffOpen(false)}
                      className="nf-btn nf-btn-ghost rounded-full px-3 py-1.5 text-xs"
                    >
                      关闭
                    </button>
                  </div>
                </div>

                {diffHunks.length === 0 ? (
                  <p className="text-sm text-[var(--nf-ink-secondary)] text-center py-4 m-0">
                    这一章行文已经很凝练，暂未发现明显可删减的水分。
                  </p>
                ) : (
                  <div className="flex flex-col gap-3 max-h-[55vh] overflow-y-auto pr-1">
                    {diffHunks.map((hunk, idx) => {
                      const state = diffDecisions[hunk.id] ?? 'pending';
                      return (
                        <article
                          key={hunk.id}
                          data-testid={`nf-write-diff-item-${idx}`}
                          data-state={state}
                          className={`rounded-xl border p-4 flex flex-col gap-3 ${
                            state === 'accepted'
                              ? 'border-[var(--nf-jade)] bg-[var(--nf-jade-soft)]/25'
                              : state === 'rejected'
                                ? 'border-[var(--nf-border)] opacity-60'
                                : 'border-[var(--nf-border-strong)] bg-[var(--nf-bg)]'
                          }`}
                        >
                          <div className="flex flex-wrap items-center justify-between gap-2">
                            <span className="text-xs font-medium text-[var(--nf-ink-secondary)]">
                              {hunk.reason || `第 ${idx + 1} 处修改建议`}
                            </span>
                            <div className="flex items-center gap-1.5">
                              <button
                                type="button"
                                data-testid={`nf-write-diff-accept-${idx}`}
                                data-state={state === 'accepted' ? 'active' : 'inactive'}
                                aria-label={`采纳第 ${idx + 1} 处改法`}
                                onClick={() =>
                                  setDiffDecisions((prev) => ({ ...prev, [hunk.id]: 'accepted' }))
                                }
                                className={`nf-btn rounded-full py-1 px-3 text-xs ${
                                  state === 'accepted' ? 'nf-btn-jade' : ''
                                }`}
                              >
                                采纳此改法
                              </button>
                              <button
                                type="button"
                                data-testid={`nf-write-diff-keep-${idx}`}
                                data-state={state === 'rejected' ? 'active' : 'inactive'}
                                aria-label={`保留第 ${idx + 1} 处原句`}
                                onClick={() =>
                                  setDiffDecisions((prev) => ({ ...prev, [hunk.id]: 'rejected' }))
                                }
                                className={`nf-btn rounded-full py-1 px-3 text-xs ${
                                  state === 'rejected' ? 'nf-btn-danger' : ''
                                }`}
                              >
                                保留原句
                              </button>
                            </div>
                          </div>

                          <div className="flex flex-col gap-2 nf-serif text-[16px] leading-[1.8]">
                            {hunk.original_text && (
                              <div className="rounded-lg bg-[var(--nf-crimson-soft)]/55 px-3.5 py-2.5 text-[var(--nf-ink)] line-through decoration-[var(--nf-crimson)]/60">
                                {hunk.original_text}
                              </div>
                            )}
                            <div className="rounded-lg bg-[var(--nf-jade-soft)]/60 px-3.5 py-2.5 text-[var(--nf-ink)]">
                              {hunk.revised_text || '（建议整段删去）'}
                            </div>
                          </div>
                        </article>
                      );
                    })}
                  </div>
                )}
              </section>
            )}

            {/* Inline Text Selection Revise Sticky Bar */}
            {!isReadOnly && selectionBarOpen && !showDirectorCard && (
              <form
                onSubmit={handleSelectionRevise}
                data-testid="nf-write-selection-bar"
                aria-label="按意见改写选中段落"
                className="nf-card p-4 border-[var(--nf-accent)]/40 flex flex-col gap-2.5 shadow-sm"
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="text-xs font-medium text-[var(--nf-ink-secondary)]">
                    划词局部改写（可在正文中拖选句段，或直接粘贴要改的句子）
                  </span>
                  <button
                    type="button"
                    data-testid="nf-write-selection-close"
                    aria-label="收起局部改写栏"
                    onClick={() => setSelectionBarOpen(false)}
                    className="nf-btn nf-btn-ghost p-1"
                  >
                    <X className="h-3.5 w-3.5" />
                  </button>
                </div>
                <input
                  data-testid="nf-write-selection-quote"
                  aria-label="待修改的原句摘录"
                  value={selectionQuote}
                  onChange={(e) => setSelectionQuote(e.target.value)}
                  placeholder="在正文中选中一段话，或粘贴要改的句子"
                  className="nf-input nf-serif text-xs"
                />
                <div className="flex flex-wrap gap-2">
                  <input
                    data-testid="nf-write-selection-comment"
                    aria-label="写一句修改意见"
                    value={selectionComment}
                    onChange={(e) => setSelectionComment(e.target.value)}
                    placeholder="写一句修改意见……（例如：把心理描写改成动作和眼神）"
                    className="nf-input text-sm flex-1 min-w-[200px]"
                  />
                  <button
                    type="submit"
                    data-testid="nf-write-selection-submit"
                    aria-label="按意见改写"
                    disabled={polishing || !selectionQuote.trim() || !selectionComment.trim()}
                    className="nf-btn nf-btn-primary rounded-full px-4 py-1.5 text-xs"
                  >
                    {polishing ? '改写中…' : '按意见改'}
                  </button>
                </div>
              </form>
            )}

            {/* CASE 2: Serene Read-Only Paper View (published_frozen or finalized) */}
            {!loading && !showDirectorCard && isReadOnly && (
              <article
                data-testid="nf-write-reader-view"
                data-state={chapterStatus}
                aria-label="章节正文阅读区"
                className="nf-serif text-[18px] leading-[1.9] text-[var(--nf-ink)] whitespace-pre-wrap break-words py-2"
              >
                {proseDraft.value || '本章暂无正文。'}
              </article>
            )}

            {/* CASE 3: Calm Paper Prose Editor (draft) */}
            {!loading && !showDirectorCard && !isReadOnly && (
              <textarea
                ref={textareaRef}
                rows={24}
                data-testid="nf-write-prose-editor"
                data-state={streaming ? 'streaming' : 'editable'}
                aria-label="章节正文写作区"
                value={proseDraft.value}
                onSelect={handleProseSelect}
                onChange={(e) => proseDraft.setValue(e.target.value)}
                placeholder="在这里安安静静地写故事……选中任意段落即可写一句修改意见让助手帮忙润色。"
                className="nf-serif text-[18px] leading-[1.9] text-[var(--nf-ink)] bg-transparent border-0 focus:outline-none w-full min-h-[60vh] resize-y p-0"
              />
            )}

            {/* Prev / Next Chapter Footer Navigation */}
            <footer className="flex items-center justify-between pt-8 mt-4 border-t border-[var(--nf-border)]/70">
              <button
                type="button"
                data-testid="nf-write-prev-ch"
                aria-label="阅读上一章"
                disabled={chapterNum <= 1}
                onClick={() =>
                  navigate(`/books/${encodeURIComponent(bookId)}/write/${chapterNum - 1}`)
                }
                className="nf-btn rounded-full px-4 py-2 text-xs"
              >
                <ChevronLeft className="h-4 w-4" />
                上一章
              </button>

              <button
                type="button"
                data-testid="nf-write-next-ch"
                aria-label="前往下一章"
                onClick={() =>
                  navigate(`/books/${encodeURIComponent(bookId)}/write/${chapterNum + 1}`)
                }
                className="nf-btn rounded-full px-4 py-2 text-xs"
              >
                下一章
                <ChevronRight className="h-4 w-4" />
              </button>
            </footer>
          </div>
        </div>
      </div>

      {/* Plain-Chinese Logic Health Drawer */}
      {issuesDrawerOpen && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label="逻辑一致性检查详情"
          data-testid="nf-write-issues-drawer"
          data-state="open"
          className="fixed inset-0 z-50 flex justify-end bg-black/40"
        >
          <div className="w-full max-w-md bg-[var(--nf-surface)] h-full shadow-2xl border-l border-[var(--nf-border)] p-5 flex flex-col gap-4 overflow-y-auto">
            <div className="flex items-center justify-between border-b border-[var(--nf-border)] pb-3">
              <h2 className="nf-serif text-base font-bold text-[var(--nf-ink)] m-0">
                逻辑与衔接检查
              </h2>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  data-testid="nf-write-issues-recheck"
                  aria-label="重新检查本章逻辑"
                  disabled={checkingHealth}
                  onClick={() => void runSilentHealthCheck()}
                  className="nf-btn rounded-full px-3 py-1 text-xs"
                >
                  {checkingHealth ? '检查中…' : '重新检查'}
                </button>
                <button
                  type="button"
                  data-testid="nf-write-issues-close"
                  aria-label="关闭逻辑检查抽屉"
                  onClick={() => setIssuesDrawerOpen(false)}
                  className="nf-btn nf-btn-ghost p-1 rounded-full"
                >
                  <X className="h-4 w-4" />
                </button>
              </div>
            </div>

            {humanBlocking.length === 0 && humanAdvisory.length === 0 ? (
              <div className="rounded-xl bg-[var(--nf-jade-soft)] text-[var(--nf-jade)] p-5 text-sm leading-relaxed">
                未发现时间线、人物行踪或设定的前后穿帮，放心定稿吧。
              </div>
            ) : (
              <div className="flex flex-col gap-3">
                {humanBlocking.length > 0 && (
                  <div className="flex flex-col gap-2">
                    <div className="text-xs font-semibold text-[var(--nf-crimson)]">
                      需先处理（共 {humanBlocking.length} 处）
                    </div>
                    {humanBlocking.map((item, idx) => (
                      <div
                        key={idx}
                        data-testid={`nf-write-issue-blocking-${idx}`}
                        className="rounded-xl border border-[var(--nf-crimson)]/40 bg-[var(--nf-crimson-soft)]/40 p-3.5 text-xs flex flex-col gap-1.5"
                      >
                        <div className="flex items-center justify-between gap-2">
                          <span className="font-semibold text-[var(--nf-crimson)]">
                            {item.title}
                          </span>
                          {item.line && (
                            <button
                              type="button"
                              data-testid={`nf-write-issue-jump-${idx}`}
                              aria-label={`跳到第 ${item.line} 行`}
                              onClick={() => jumpToLine(item.line)}
                              className="text-[var(--nf-accent)] underline bg-transparent border-0 cursor-pointer text-xs"
                            >
                              第 {item.line} 行
                            </button>
                          )}
                        </div>
                        <p className="text-[var(--nf-ink)] m-0 leading-relaxed">{item.detail}</p>
                        {item.suggestion && (
                          <p className="text-[var(--nf-ink-secondary)] m-0">
                            建议：{item.suggestion}
                          </p>
                        )}
                      </div>
                    ))}
                  </div>
                )}

                {humanAdvisory.length > 0 && (
                  <div className="flex flex-col gap-2">
                    <div className="text-xs font-semibold text-[var(--nf-amber)]">
                      润色小提醒（不影响定稿，共 {humanAdvisory.length} 条）
                    </div>
                    {humanAdvisory.map((item, idx) => (
                      <div
                        key={idx}
                        data-testid={`nf-write-issue-advisory-${idx}`}
                        className="rounded-xl border border-[var(--nf-amber)]/35 bg-[var(--nf-amber-soft)]/40 p-3.5 text-xs flex flex-col gap-1"
                      >
                        <div className="font-semibold text-[var(--nf-amber)]">{item.title}</div>
                        <p className="text-[var(--nf-ink-secondary)] m-0 leading-relaxed">
                          {item.detail}
                        </p>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            )}
          </div>
        </div>
      )}

      {/* Plain-Chinese Reopen Confirmation Modal */}
      {reopenModalOpen && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label="确认重开章节修改"
          data-testid="nf-write-reopen-modal"
          data-state="open"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4"
        >
          <div className="nf-card w-full max-w-md p-6 shadow-xl flex flex-col gap-4">
            <h2 className="nf-serif text-lg font-bold text-[var(--nf-ink)] m-0">
              重开第 {chapterNum} 章修改？
            </h2>
            <p className="text-sm text-[var(--nf-ink-secondary)] m-0 leading-relaxed">
              {(reopenImpact?.affected_chapters.length ?? 0) > 0
                ? `修改本章内容后，以下后续章节的衔接可能需要一并留意：第 ${reopenImpact?.affected_chapters
                    .map((c) => c.chapter_index)
                    .join('、')} 章。`
                : '重开后你可以自由编辑这一章，完成后再点“定稿”即可更新故事记忆。'}
            </p>
            <div className="flex justify-end gap-2 pt-2">
              <button
                type="button"
                data-testid="nf-write-reopen-cancel"
                aria-label="取消重开"
                onClick={() => setReopenModalOpen(false)}
                className="nf-btn rounded-full px-4 py-2 text-xs"
              >
                取消
              </button>
              <button
                type="button"
                data-testid="nf-write-reopen-confirm"
                aria-label="确认重开修改"
                disabled={reopening}
                onClick={() => void handleConfirmReopen()}
                className="nf-btn nf-btn-primary rounded-full px-5 py-2 text-xs"
              >
                {reopening ? '正在重开…' : '确认重开'}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
