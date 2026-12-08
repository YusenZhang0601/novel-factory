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
  Loader2,
  RefreshCw,
} from 'lucide-react';
import { api } from '@/api/client';
import type {
  BranchSet,
  ChapterDetail,
  ChapterMeta,
  ChapterTaskKind,
  ChapterTaskState,
  ChapterWorkspaceState,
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

function directorPromptKey(bookId: string, chapterNum: number): string {
  return `nf_director_prompt:${bookId}:ch${chapterNum}`;
}

function readStoredDirectorPrompt(bookId: string, chapterNum: number): string {
  try {
    return window.localStorage.getItem(directorPromptKey(bookId, chapterNum)) ?? '';
  } catch {
    return '';
  }
}

function writeStoredDirectorPrompt(bookId: string, chapterNum: number, val: string): void {
  try {
    const key = directorPromptKey(bookId, chapterNum);
    if (val) {
      window.localStorage.setItem(key, val);
    } else {
      window.localStorage.removeItem(key);
    }
  } catch {
    // ignore storage quota failures
  }
}

function taskKindLabel(kind: ChapterTaskKind): string {
  switch (kind) {
    case 'forecast':
      return '剧情走向构思';
    case 'draft':
      return '章节起草';
    case 'polish':
      return '精修润色';
    case 'finalize':
      return '定稿入库';
  }
}

/**
 * Surface 1 — 『作家极简模式』写作与阅读台 (`/books/:id/write` & `/books/:id/write/:n`)
 * v0.2.1：全面接入服务端持久化章节任务与跨页/刷新零丢失状态恢复。
 * 切换至「备忘」「书架」或刷新页面绝不中断后台运行中的任务。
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

  // Director Card (persisted per chapter in localStorage)
  const [directorPrompt, setDirectorPrompt] = useState('');
  const [manualEditorMode, setManualEditorMode] = useState(false);
  const [branchSet, setBranchSet] = useState<BranchSet | null>(null);

  // Server-Side Persistent Tasks Hydration & Polling
  const [tasksByKind, setTasksByKind] = useState<Partial<Record<ChapterTaskKind, ChapterTaskState>>>(
    {},
  );
  const [workspaceSyncedAt, setWorkspaceSyncedAt] = useState<number>(() => Date.now());
  const [nowTick, setNowTick] = useState<number>(() => Date.now());
  const [startingTaskKind, setStartingTaskKind] = useState<ChapterTaskKind | null>(null);

  // Guards against stale async responses and duplicate completion handling
  const [loading, setLoading] = useState(true);
  const loadSeqRef = useRef<number>(0);
  const handledTaskIdsRef = useRef<Set<string>>(new Set());
  const activePolishTaskIdRef = useRef<string | null>(null);
  const activeTargetRef = useRef<{ bookId: string; chapter: number | null }>({
    bookId,
    chapter: resolvedChapter,
  });
  activeTargetRef.current = { bookId, chapter: resolvedChapter };

  const isStillActiveTarget = useCallback(
    (b: string, ch: number) =>
      activeTargetRef.current.bookId === b && activeTargetRef.current.chapter === ch,
    [],
  );

  // Plain-Chinese Logic Health & Drawer
  const [blockingIssues, setBlockingIssues] = useState<DiagnosticIssue[]>([]);
  const [advisoryIssues, setAdvisoryIssues] = useState<DiagnosticIssue[]>([]);
  const [hasCheckedHealth, setHasCheckedHealth] = useState(false);
  const [checkingHealth, setCheckingHealth] = useState(false);
  const [issuesDrawerOpen, setIssuesDrawerOpen] = useState(false);

  // Calm Red/Green Diff Panel (hydrated from completed polish task)
  const [diffOpen, setDiffOpen] = useState(false);
  const [diffTitle, setDiffTitle] = useState('');
  const [diffHunks, setDiffHunks] = useState<DiffHunk[]>([]);
  const [diffDecisions, setDiffDecisions] = useState<Record<string, Decision>>({});

  // Inline Selection Revise
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const [selectionQuote, setSelectionQuote] = useState('');
  const [selectionStart, setSelectionStart] = useState(0);
  const [selectionEnd, setSelectionEnd] = useState(0);
  const [selectionComment, setSelectionComment] = useState('');
  const [selectionBarOpen, setSelectionBarOpen] = useState(false);

  // Guarded Reopen for Finalized Non-Frozen Chapter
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

  const forecastTask = tasksByKind.forecast;
  const draftTask = tasksByKind.draft;
  const polishTask = tasksByKind.polish;
  const finalizeTask = tasksByKind.finalize;

  const isForecastRunning = forecastTask?.status === 'running' || startingTaskKind === 'forecast';
  const isDraftRunning = draftTask?.status === 'running' || startingTaskKind === 'draft';
  const isPolishRunning = polishTask?.status === 'running' || startingTaskKind === 'polish';
  const isFinalizeRunning = finalizeTask?.status === 'running' || startingTaskKind === 'finalize';
  const hasAnyRunningTask = Boolean(
    forecastTask?.status === 'running' ||
      draftTask?.status === 'running' ||
      polishTask?.status === 'running' ||
      finalizeTask?.status === 'running',
  );

  const isReadOnly = chapterDetail === null || chapterStatus !== 'draft';
  const isEditorLocked = isReadOnly || isDraftRunning || isFinalizeRunning;

  const computeElapsedSeconds = useCallback(
    (task: ChapterTaskState | undefined): number => {
      if (!task) return 0;
      const extraMs =
        task.status === 'running' ? Math.max(0, nowTick - workspaceSyncedAt) : 0;
      return Math.max(0, Math.floor((task.elapsed_ms + extraMs) / 1000));
    },
    [nowTick, workspaceSyncedAt],
  );

  // Sync URL param into resolvedChapter, or auto-resolve when hitting `/books/:id/write`
  useEffect(() => {
    if (chapterParam) {
      setResolvedChapter(Math.max(1, Number(chapterParam) || 1));
    } else {
      setResolvedChapter(null);
    }
  }, [bookId, chapterParam]);

  // Reset local UI when switching book/chapter — NEVER cancel server-side tasks!
  useEffect(() => {
    setChapterDetail(null);
    setManualEditorMode(false);
    setBranchSet(null);
    setTasksByKind({});
    setStartingTaskKind(null);
    activePolishTaskIdRef.current = null;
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

    if (bookId && resolvedChapter !== null) {
      setDirectorPrompt(readStoredDirectorPrompt(bookId, resolvedChapter));
    } else {
      setDirectorPrompt('');
    }
  }, [bookId, resolvedChapter]);

  const updateDirectorPrompt = (next: string) => {
    setDirectorPrompt(next);
    if (bookId && resolvedChapter !== null) {
      writeStoredDirectorPrompt(bookId, resolvedChapter, next);
    }
  };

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
    readOnly: isEditorLocked,
    debounceMs: 1000,
    onSave: handleSaveDraft,
  });
  const acceptRemoteProse = proseDraft.acceptRemote;

  // Silent L1 mechanical logic check
  const runSilentHealthCheck = useCallback(
    async (targetChOverride?: number) => {
      const ch = targetChOverride ?? resolvedChapter;
      if (!bookId || ch === null) return;
      const targetBook = bookId;
      setCheckingHealth(true);
      try {
        const report = await api.reviewChapter(targetBook, ch, {
          run_llm_critic: false,
          run_reader_sim: false,
        });
        if (!isStillActiveTarget(targetBook, ch)) return;
        setBlockingIssues(report.blocking ?? []);
        setAdvisoryIssues(report.advisory ?? []);
        setHasCheckedHealth(true);
      } catch {
        // stay quiet unless user explicitly checks in drawer
      } finally {
        if (isStillActiveTarget(targetBook, ch)) {
          setCheckingHealth(false);
        }
      }
    },
    [bookId, resolvedChapter, isStillActiveTarget],
  );

  // Sync a freshly fetched ChapterWorkspaceState into local UI cleanly
  const syncWorkspaceState = useCallback(
    async (
      ws: ChapterWorkspaceState,
      targetCh: number,
      opts?: { reloadFullChapter?: () => Promise<void> },
    ) => {
      const targetBook = bookId;
      if (!isStillActiveTarget(targetBook, targetCh)) return;

      const byKind: Partial<Record<ChapterTaskKind, ChapterTaskState>> = {};
      for (const t of ws.tasks ?? []) {
        byKind[t.kind] = t;
      }
      setTasksByKind(byKind);
      setWorkspaceSyncedAt(Date.now());
      setNowTick(Date.now());

      // Hydrate latest valid branches (running/completed forecast or persisted latest_branches)
      const fTask = byKind.forecast;
      if (fTask?.branch_set && fTask.branch_set.options.length > 0) {
        setBranchSet(fTask.branch_set);
      } else if (ws.latest_branches && ws.latest_branches.options.length > 0) {
        setBranchSet(ws.latest_branches);
      }

      // Handle completed forecast (hydrate branches and dismiss task once)
      if (fTask && (fTask.status === 'completed' || fTask.status === 'cancelled')) {
        const key = `${fTask.task_id}:${fTask.status}`;
        if (!handledTaskIdsRef.current.has(key)) {
          handledTaskIdsRef.current.add(key);
          if (fTask.status === 'completed' && fTask.branch_set) {
            setBranchSet(fTask.branch_set);
          }
          void api.dismissChapterTask(targetBook, targetCh, 'forecast').catch(() => {});
        }
      }

      // Handle running / finished draft task
      const dTask = byKind.draft;
      if (dTask?.status === 'running') {
        setManualEditorMode(true);
      } else if (dTask && (dTask.status === 'completed' || dTask.status === 'cancelled')) {
        const key = `${dTask.task_id}:${dTask.status}`;
        if (!handledTaskIdsRef.current.has(key)) {
          handledTaskIdsRef.current.add(key);
          const fresh = await api.getChapter(targetBook, targetCh).catch(() => null);
          if (!isStillActiveTarget(targetBook, targetCh)) return;

          const fallbackPartial = (dTask.partial_content ?? '').trim();
          if (fresh && (fresh.content.trim() || !fallbackPartial)) {
            setChapterDetail(fresh);
            setChapterTitle(fresh.meta.title || `第${targetCh}章`);
            acceptRemoteProse(fresh.content);
            setManualEditorMode(true);
            setChapters((prev) => {
              const exists = prev.some((c) => c.chapter_index === targetCh);
              if (!exists) {
                return [...prev, fresh.meta].sort((a, b) => a.chapter_index - b.chapter_index);
              }
              return prev.map((c) => (c.chapter_index === targetCh ? fresh.meta : c));
            });
          } else if (fallbackPartial) {
            acceptRemoteProse(dTask.partial_content ?? '');
            setManualEditorMode(true);
          }

          if (dTask.status === 'completed') {
            const words = fresh?.content
              ? countCjkWords(fresh.content)
              : dTask.word_count || countCjkWords(dTask.partial_content ?? '');
            setNotice(
              `初稿已完成（约 ${words.toLocaleString('zh-CN')} 字），已为你自动核对前后逻辑。`,
            );
            void runSilentHealthCheck(targetCh);
          } else {
            setNotice('已暂停生成，已写出的段落已为你安全保存。');
          }
          void api.dismissChapterTask(targetBook, targetCh, 'draft').catch(() => {});
          setTasksByKind((prev) => {
            const next = { ...prev };
            delete next.draft;
            return next;
          });
        }
      }

      // Handle completed polish task -> auto-open Red/Green Diff until applied or closed
      const pTask = byKind.polish;
      if (pTask?.status === 'completed') {
        if (activePolishTaskIdRef.current !== pTask.task_id) {
          activePolishTaskIdRef.current = pTask.task_id;
          const hunks = pTask.diff_hunks ?? [];
          setDiffTitle(
            pTask.diff_title ||
              (hunks.length > 0
                ? `精修润色建议（共 ${hunks.length} 处）`
                : '精修检查完成'),
          );
          setDiffHunks(hunks);
          const init: Record<string, Decision> = {};
          for (const h of hunks) init[h.id] = 'pending';
          setDiffDecisions(init);
          setDiffOpen(true);
        }
      } else if (pTask?.status === 'cancelled') {
        const key = `${pTask.task_id}:cancelled`;
        if (!handledTaskIdsRef.current.has(key)) {
          handledTaskIdsRef.current.add(key);
          void api.dismissChapterTask(targetBook, targetCh, 'polish').catch(() => {});
          setTasksByKind((prev) => {
            const next = { ...prev };
            delete next.polish;
            return next;
          });
        }
      }

      // Handle completed finalize task
      const finTask = byKind.finalize;
      if (finTask?.status === 'completed' && finTask.finalize_result) {
        const key = `${finTask.task_id}:completed`;
        if (!handledTaskIdsRef.current.has(key)) {
          handledTaskIdsRef.current.add(key);
          const res = finTask.finalize_result;
          setBlockingIssues(res.blocking_issues ?? []);
          setAdvisoryIssues(res.advisory_issues ?? []);
          setHasCheckedHealth(true);

          void api.dismissChapterTask(targetBook, targetCh, 'finalize').catch(() => {});
          setTasksByKind((prev) => {
            const next = { ...prev };
            delete next.finalize;
            return next;
          });

          if (!res.finalized) {
            setIssuesDrawerOpen(true);
            setNotice('发现几处逻辑或格式问题，请先处理后再定稿。');
          } else {
            setNotice(`第 ${targetCh} 章已定稿，故事脉络与人物状态已自动更新。`);
            if (opts?.reloadFullChapter) {
              await opts.reloadFullChapter();
            } else {
              const fresh = await api.getChapter(targetBook, targetCh).catch(() => null);
              if (!isStillActiveTarget(targetBook, targetCh)) return;
              if (fresh) {
                setChapterDetail(fresh);
                setChapterTitle(fresh.meta.title || `第${targetCh}章`);
                acceptRemoteProse(fresh.content);
                setChapters((prev) =>
                  prev.map((c) => (c.chapter_index === targetCh ? fresh.meta : c)),
                );
              }
            }
          }
        }
      } else if (finTask?.status === 'cancelled') {
        const key = `${finTask.task_id}:cancelled`;
        if (!handledTaskIdsRef.current.has(key)) {
          handledTaskIdsRef.current.add(key);
          void api.dismissChapterTask(targetBook, targetCh, 'finalize').catch(() => {});
          setTasksByKind((prev) => {
            const next = { ...prev };
            delete next.finalize;
            return next;
          });
        }
      }
    },
    [bookId, acceptRemoteProse, runSilentHealthCheck, isStillActiveTarget],
  );

  // Load book + chapter list + chapter detail + persistent workspace state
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
      const sorted = (listRes.chapters ?? [])
        .slice()
        .sort((a, b) => a.chapter_index - b.chapter_index);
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

      const [detail, workspace] = await Promise.all([
        api.getChapter(bookId, targetCh).catch(() => null),
        api.getChapterWorkspaceState(bookId, targetCh).catch(() => null),
      ]);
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

      if (workspace) {
        await syncWorkspaceState(workspace, targetCh);
      }
    } catch {
      if (seq !== loadSeqRef.current) return;
      setError('加载章节内容失败，请稍后刷新页面。');
    } finally {
      if (seq === loadSeqRef.current) {
        setLoading(false);
      }
    }
  }, [bookId, resolvedChapter, navigate, syncWorkspaceState]);

  useEffect(() => {
    void loadData();
  }, [loadData]);

  // Smart Polling: 600ms while draft is running, 1000ms while any other task is running.
  // Unmount ONLY clears local timers — NEVER cancels server-side tasks!
  useEffect(() => {
    if (!bookId || resolvedChapter === null || !hasAnyRunningTask) return;
    const pollMs = draftTask?.status === 'running' ? 600 : 1000;
    const targetCh = resolvedChapter;
    let active = true;

    const pollOnce = async () => {
      try {
        const ws = await api.getChapterWorkspaceState(bookId, targetCh);
        if (!active) return;
        await syncWorkspaceState(ws, targetCh, {
          reloadFullChapter: async () => {
            if (active) await loadData();
          },
        });
      } catch {
        // tolerate transient poll errors smoothly
      }
    };

    const pollTimer = window.setInterval(() => {
      void pollOnce();
    }, pollMs);

    const tickTimer = window.setInterval(() => {
      if (active) setNowTick(Date.now());
    }, 1000);

    return () => {
      active = false;
      window.clearInterval(pollTimer);
      window.clearInterval(tickTimer);
    };
  }, [bookId, resolvedChapter, hasAnyRunningTask, draftTask?.status, syncWorkspaceState, loadData]);

  // Poll auto-run cruise status calmly when running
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

  // Trigger server-side persistent Draft task
  const startDraftTask = async (steeringOverride?: string) => {
    if (isReadOnly || isDraftRunning || resolvedChapter === null) return;
    setStartingTaskKind('draft');
    setError(null);
    setNotice(null);
    const steering = (steeringOverride ?? directorPrompt).trim();
    try {
      const task = await api.startDraftTask(bookId, resolvedChapter, {
        steering_note: steering || undefined,
        title: chapterTitle || `第${resolvedChapter}章`,
      });
      // Clear stored prompt once successfully handed off to server draft task
      if (directorPrompt.trim()) {
        updateDirectorPrompt('');
      }
      setManualEditorMode(true);
      setTasksByKind((prev) => ({ ...prev, draft: task }));
      setWorkspaceSyncedAt(Date.now());
      setNowTick(Date.now());
    } catch (err) {
      setError(err instanceof Error ? err.message : '启动起草失败，请稍后重试。');
    } finally {
      setStartingTaskKind(null);
    }
  };

  // Trigger server-side persistent Forecast task (3 plain-Chinese branches)
  const handleForecastBranches = async () => {
    if (isForecastRunning || resolvedChapter === null) return;
    setStartingTaskKind('forecast');
    setError(null);
    setNotice(null);
    try {
      const task = await api.startForecastTask(bookId, resolvedChapter, {
        num_options: 3,
        prompt_hint: directorPrompt.trim() || undefined,
      });
      setTasksByKind((prev) => ({ ...prev, forecast: task }));
      setWorkspaceSyncedAt(Date.now());
      setNowTick(Date.now());
    } catch (err) {
      setError(err instanceof Error ? err.message : '推演剧情走向失败，请稍后再试。');
    } finally {
      setStartingTaskKind(null);
    }
  };

  const handlePickBranch = async (optionId: string, optionSummary: string) => {
    if (!branchSet || isDraftRunning) return;
    setError(null);
    try {
      await api.selectBranch(bookId, branchSet.id, optionId);
      await startDraftTask(optionSummary);
    } catch {
      setError('选定走向失败，请重试。');
    }
  };

  // Trigger server-side persistent Polish (Cut Fluff) task
  const handlePolishCut = async () => {
    if (isEditorLocked || isPolishRunning || !proseDraft.value.trim()) return;
    setStartingTaskKind('polish');
    setError(null);
    try {
      await proseDraft.flushSave();
      const task = await api.startPolishTask(bookId, chapterNum, {
        mode: 'cut',
        target_cut_words: 400,
      });
      activePolishTaskIdRef.current = null;
      setTasksByKind((prev) => ({ ...prev, polish: task }));
      setWorkspaceSyncedAt(Date.now());
      setNowTick(Date.now());
    } catch (err) {
      setError(err instanceof Error ? err.message : '启动精修去水失败，请稍后再试。');
    } finally {
      setStartingTaskKind(null);
    }
  };

  // Inline Text Selection Revise -> server-side persistent Polish (annotate) task
  const handleProseSelect = () => {
    if (isEditorLocked) return;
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
    if (isEditorLocked || isPolishRunning || !selectionQuote.trim() || !selectionComment.trim()) {
      return;
    }
    setStartingTaskKind('polish');
    setError(null);
    try {
      await proseDraft.flushSave();
      const idx = proseDraft.value.indexOf(selectionQuote.trim());
      const start = selectionEnd > selectionStart ? selectionStart : Math.max(0, idx);
      const end =
        selectionEnd > selectionStart ? selectionEnd : start + selectionQuote.trim().length;
      const task = await api.startPolishTask(bookId, chapterNum, {
        mode: 'annotate',
        annotations: [
          {
            id: `author_rev_${Date.now()}`,
            start_offset: start,
            end_offset: end,
            selected_text: selectionQuote.trim(),
            comment: selectionComment.trim(),
          },
        ],
      });
      activePolishTaskIdRef.current = null;
      setTasksByKind((prev) => ({ ...prev, polish: task }));
      setWorkspaceSyncedAt(Date.now());
      setNowTick(Date.now());
      setSelectionBarOpen(false);
      setSelectionComment('');
    } catch (err) {
      setError(err instanceof Error ? err.message : '启动局部改写失败，请稍后重试。');
    } finally {
      setStartingTaskKind(null);
    }
  };

  const handleCloseDiff = async () => {
    setDiffOpen(false);
    activePolishTaskIdRef.current = null;
    try {
      await api.dismissChapterTask(bookId, chapterNum, 'polish');
    } catch {
      // ignore if already dismissed
    }
    setTasksByKind((prev) => {
      const next = { ...prev };
      delete next.polish;
      return next;
    });
  };

  const handleApplyDiff = async (acceptAllNow = false) => {
    const finalDecisions: Record<string, Decision> = acceptAllNow
      ? Object.fromEntries(diffHunks.map((h) => [h.id, 'accepted']))
      : diffDecisions;
    const merged = applyAcceptedHunks(proseDraft.value, diffHunks, finalDecisions);
    proseDraft.setValue(merged, { autoSave: true });
    await proseDraft.flushSave(merged);
    await handleCloseDiff();
    setNotice('修改已应用到正文并自动保存。');
    void runSilentHealthCheck();
  };

  // Trigger server-side persistent Finalize task
  const handleQuickFinalize = async () => {
    if (isEditorLocked || isFinalizeRunning || !proseDraft.value.trim()) return;
    setStartingTaskKind('finalize');
    setError(null);
    setNotice(null);
    try {
      const task = await api.startFinalizeTask(bookId, chapterNum, {
        content: proseDraft.value,
        title: chapterTitle || `第${chapterNum}章`,
        ack_advisory: true,
      });
      setTasksByKind((prev) => ({ ...prev, finalize: task }));
      setWorkspaceSyncedAt(Date.now());
      setNowTick(Date.now());
    } catch (err) {
      setError(err instanceof Error ? err.message : '定稿失败，请稍后重试。');
    } finally {
      setStartingTaskKind(null);
    }
  };

  const handleCancelTask = async (kind: ChapterTaskKind) => {
    const targetBook = bookId;
    const targetCh = chapterNum;
    try {
      const updated = await api.cancelChapterTask(targetBook, targetCh, kind);
      if (!isStillActiveTarget(targetBook, targetCh)) return;

      if (updated.status === 'running') {
        // e.g. draft saving partial content before flipping to cancelled — keep polling!
        setTasksByKind((prev) => ({ ...prev, [kind]: updated }));
        setWorkspaceSyncedAt(Date.now());
        setNowTick(Date.now());
        return;
      }

      if (updated.status === 'cancelled') {
        if (kind === 'draft') {
          await syncWorkspaceState(
            { book_id: targetBook, chapter_index: targetCh, tasks: [updated] },
            targetCh,
          );
        } else {
          void api.dismissChapterTask(targetBook, targetCh, kind).catch(() => {});
          setTasksByKind((prev) => {
            const next = { ...prev };
            delete next[kind];
            return next;
          });
          setNotice(`已取消${taskKindLabel(kind)}。`);
        }
        return;
      }

      setTasksByKind((prev) => ({ ...prev, [kind]: updated }));
    } catch {
      if (isStillActiveTarget(targetBook, targetCh)) {
        setError(`取消${taskKindLabel(kind)}失败，请重试。`);
      }
    }
  };

  const handleDismissTask = async (kind: ChapterTaskKind) => {
    try {
      await api.dismissChapterTask(bookId, chapterNum, kind);
    } catch {
      // ignore
    }
    setTasksByKind((prev) => {
      const next = { ...prev };
      delete next[kind];
      return next;
    });
  };

  const handleRetryTask = async (kind: ChapterTaskKind) => {
    await handleDismissTask(kind);
    if (kind === 'forecast') {
      await handleForecastBranches();
    } else if (kind === 'draft') {
      await startDraftTask();
    } else if (kind === 'polish') {
      await handlePolishCut();
    } else if (kind === 'finalize') {
      await handleQuickFinalize();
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
      setReopenImpact({
        chapter_index: chapterNum,
        affected_chapters: [],
        dependent_events_count: 0,
      });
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

  const displayedProse =
    draftTask?.status === 'running' ? (draftTask.partial_content ?? '') : proseDraft.value;
  const liveWords = useMemo(
    () =>
      draftTask?.status === 'running'
        ? draftTask.word_count || countCjkWords(displayedProse)
        : countCjkWords(displayedProse),
    [draftTask?.status, draftTask?.word_count, displayedProse],
  );

  const showDirectorCard =
    !loading &&
    chapterStatus === 'draft' &&
    !displayedProse.trim() &&
    !isDraftRunning &&
    !manualEditorMode;

  const humanBlocking = useMemo(() => blockingIssues.map(humanizeDiagnostic), [blockingIssues]);
  const humanAdvisory = useMemo(() => advisoryIssues.map(humanizeDiagnostic), [advisoryIssues]);

  const acceptedDiffCount = diffHunks.filter((h) => diffDecisions[h.id] === 'accepted').length;
  const healthState = !hasCheckedHealth
    ? 'unchecked'
    : blockingIssues.length > 0
      ? 'blocked'
      : 'clean';

  const failedTasks = useMemo(
    () =>
      (['forecast', 'draft', 'polish', 'finalize'] as ChapterTaskKind[])
        .map((k) => tasksByKind[k])
        .filter((t): t is ChapterTaskState => Boolean(t && t.status === 'failed')),
    [tasksByKind],
  );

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
              {!isReadOnly && !isDraftRunning && (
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
                    disabled={isDraftRunning}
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
                    disabled={
                      isPolishRunning ||
                      isDraftRunning ||
                      isFinalizeRunning ||
                      !proseDraft.value.trim()
                    }
                    onClick={() => void handlePolishCut()}
                    className="nf-btn rounded-full px-3 py-1.5 text-xs"
                  >
                    <Scissors className="h-3.5 w-3.5" />
                    {isPolishRunning ? '精修中…' : '一键精修去水'}
                  </button>

                  {/* 3. Inline Selection Revise toggle */}
                  <button
                    type="button"
                    data-testid="nf-write-revise-toggle"
                    data-state={selectionBarOpen ? 'open' : 'closed'}
                    aria-label="按意见局部改写选中段落"
                    disabled={isDraftRunning || isFinalizeRunning || !proseDraft.value.trim()}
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
                    disabled={
                      isFinalizeRunning ||
                      isDraftRunning ||
                      isPolishRunning ||
                      !proseDraft.value.trim()
                    }
                    onClick={() => void handleQuickFinalize()}
                    className="nf-btn nf-btn-jade rounded-full px-4 py-1.5 text-xs"
                  >
                    <Check className="h-3.5 w-3.5" />
                    {isFinalizeRunning ? '定稿中…' : '定稿'}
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
                  正在后台连续创作第 {cruise.current_chapter} 章（计划至第 {cruise.end_chapter}{' '}
                  章）…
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

            {/* Persistent Task Failed Banners (plain Chinese with Retry + Close) */}
            {failedTasks.map((ft) => (
              <div
                key={ft.task_id}
                role="alert"
                data-testid={`nf-write-task-error-${ft.kind}`}
                data-state="failed"
                className="rounded-xl border border-[var(--nf-crimson)]/40 bg-[var(--nf-crimson-soft)] px-4 py-3 text-sm text-[var(--nf-crimson)] flex flex-wrap items-center justify-between gap-3"
              >
                <div className="flex-1 min-w-[200px]">
                  <span className="font-semibold">{taskKindLabel(ft.kind)}未完成：</span>
                  <span>{ft.error || '请稍后重试。'}</span>
                </div>
                <div className="flex items-center gap-2 shrink-0">
                  <button
                    type="button"
                    data-testid={`nf-write-task-retry-${ft.kind}`}
                    aria-label={`重试${taskKindLabel(ft.kind)}`}
                    onClick={() => void handleRetryTask(ft.kind)}
                    className="nf-btn rounded-full px-3 py-1 text-xs"
                  >
                    <RefreshCw className="h-3 w-3" />
                    重试
                  </button>
                  <button
                    type="button"
                    data-testid={`nf-write-task-dismiss-${ft.kind}`}
                    aria-label={`关闭${taskKindLabel(ft.kind)}错误提示`}
                    onClick={() => void handleDismissTask(ft.kind)}
                    className="nf-btn nf-btn-ghost rounded-full px-2.5 py-1 text-xs"
                  >
                    关闭
                  </button>
                </div>
              </div>
            ))}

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

            {/* Persistent Polish Progress Banner */}
            {polishTask?.status === 'running' && (
              <div
                data-testid="nf-write-polish-progress"
                data-state="running"
                aria-label="正在精修润色进度提示"
                className="rounded-xl border border-[var(--nf-accent)]/40 bg-[var(--nf-accent-soft)]/50 px-4 py-3 flex flex-wrap items-center justify-between gap-3 text-xs"
              >
                <div className="flex items-center gap-2 text-[var(--nf-accent)] font-medium">
                  <Loader2 className="h-4 w-4 animate-spin shrink-0" />
                  <span>
                    {polishTask.stage || '正在精修润色…'} 已用时 {computeElapsedSeconds(polishTask)}{' '}
                    秒，切换页面也不会中断
                  </span>
                </div>
                <button
                  type="button"
                  data-testid="nf-write-polish-cancel"
                  aria-label="取消正在进行的精修润色"
                  onClick={() => void handleCancelTask('polish')}
                  className="nf-btn rounded-full py-1 px-3 text-xs"
                >
                  取消
                </button>
              </div>
            )}

            {/* Persistent Finalize Progress Banner */}
            {finalizeTask?.status === 'running' && (
              <div
                data-testid="nf-write-finalize-progress"
                data-state="running"
                aria-label="正在核对逻辑并定稿进度提示"
                className="rounded-xl border border-[var(--nf-jade)]/40 bg-[var(--nf-jade-soft)]/70 px-4 py-3 flex flex-wrap items-center justify-between gap-3 text-xs"
              >
                <div className="flex items-center gap-2 text-[var(--nf-jade)] font-medium">
                  <Loader2 className="h-4 w-4 animate-spin shrink-0" />
                  <span>
                    {finalizeTask.stage || '正在核对逻辑并更新故事记忆…'} 已用时{' '}
                    {computeElapsedSeconds(finalizeTask)} 秒，切换页面也不会中断
                  </span>
                </div>
                <button
                  type="button"
                  data-testid="nf-write-finalize-cancel"
                  aria-label="取消正在进行的定稿流程"
                  onClick={() => void handleCancelTask('finalize')}
                  className="nf-btn rounded-full py-1 px-3 text-xs"
                >
                  取消
                </button>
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
                      !isDraftRunning &&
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
                  onChange={(e) => updateDirectorPrompt(e.target.value)}
                  placeholder="说说这章你想写什么（可留空，AI 会顺着上一章接着写）"
                  className="nf-input nf-serif text-base leading-relaxed w-full p-4"
                />

                <div className="flex flex-wrap items-center gap-3">
                  <button
                    type="button"
                    data-testid="nf-write-start-draft"
                    aria-label="直接写这一章"
                    disabled={isDraftRunning}
                    onClick={() => void startDraftTask()}
                    className="nf-btn nf-btn-primary rounded-full px-6 py-2.5 text-sm"
                  >
                    <Sparkles className="h-4 w-4" />
                    直接写这一章
                  </button>

                  <button
                    type="button"
                    data-testid="nf-write-forecast-btn"
                    aria-label="先看 3 个剧情走向"
                    disabled={isForecastRunning}
                    onClick={() => void handleForecastBranches()}
                    className="nf-btn rounded-full px-5 py-2.5 text-sm"
                  >
                    <Compass className="h-4 w-4" />
                    {isForecastRunning ? '构思走向中…' : '先看 3 个剧情走向'}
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

                {/* Warm Animated Forecast Progress Card (survives navigation & refresh!) */}
                {forecastTask?.status === 'running' && (
                  <div
                    data-testid="nf-write-forecast-progress"
                    data-state="running"
                    aria-label="正在构思剧情走向进度卡片"
                    className="rounded-xl border border-[var(--nf-accent)]/35 bg-[var(--nf-accent-soft)]/35 p-4 flex flex-wrap items-center justify-between gap-3"
                  >
                    <div className="flex items-center gap-3">
                      <Loader2 className="h-5 w-5 animate-spin text-[var(--nf-accent)] shrink-0" />
                      <div className="flex flex-col gap-0.5">
                        <span className="text-sm font-medium text-[var(--nf-ink)]">
                          {forecastTask.stage || '正在结合前文与人物动机，构思 3 个不同走向…'}
                        </span>
                        <span className="text-xs text-[var(--nf-ink-secondary)]">
                          已用时 {computeElapsedSeconds(forecastTask)} 秒，切换页面也不会中断
                        </span>
                      </div>
                    </div>
                    <button
                      type="button"
                      data-testid="nf-write-forecast-cancel"
                      aria-label="取消正在进行的剧情走向构思"
                      onClick={() => void handleCancelTask('forecast')}
                      className="nf-btn rounded-full px-3.5 py-1.5 text-xs"
                    >
                      取消
                    </button>
                  </div>
                )}

                {/* 3 Plain-Chinese Story Direction Cards (persisted across tabs & reloads!) */}
                {branchSet && branchSet.options.length > 0 && (
                  <div className="flex flex-col gap-3 pt-4 border-t border-[var(--nf-border)]">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <span className="text-xs font-medium text-[var(--nf-ink-secondary)]">
                        点选一个你喜欢的剧情走向，将立即按此展开起草：
                      </span>
                      <button
                        type="button"
                        data-testid="nf-write-forecast-retry"
                        aria-label="重新构思 3 个剧情走向"
                        disabled={isForecastRunning}
                        onClick={() => void handleForecastBranches()}
                        className="nf-btn nf-btn-ghost rounded-full px-3 py-1 text-xs text-[var(--nf-ink-muted)]"
                      >
                        <RefreshCw className="h-3.5 w-3.5" />
                        重新构思 3 个走向
                      </button>
                    </div>
                    <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
                      {branchSet.options.map((opt, idx) => {
                        const openingHook =
                          opt.opening_hook || opt.blueprint_draft?.opening_hook || '';
                        const closingHook =
                          opt.closing_hook || opt.blueprint_draft?.closing_hook || '';
                        return (
                          <button
                            key={opt.id || idx}
                            type="button"
                            data-testid={`nf-write-branch-card-${idx}`}
                            aria-label={`选择走向 ${opt.title} 并立即起草`}
                            disabled={isDraftRunning}
                            onClick={() =>
                              void handlePickBranch(opt.id, `${opt.title}：${opt.summary}`)
                            }
                            className="text-left rounded-xl border border-[var(--nf-border-strong)] bg-[var(--nf-bg)] hover:border-[var(--nf-accent)] p-4 flex flex-col justify-between gap-3 cursor-pointer transition-colors"
                          >
                            <div className="flex flex-col gap-2">
                              <div className="nf-serif text-sm font-bold text-[var(--nf-ink)]">
                                {opt.title}
                              </div>
                              <p className="text-xs text-[var(--nf-ink-secondary)] leading-relaxed m-0">
                                {opt.summary}
                              </p>
                              {openingHook && (
                                <p className="text-[11px] text-[var(--nf-ink-muted)] m-0 leading-relaxed">
                                  开篇切入：{openingHook}
                                </p>
                              )}
                              {closingHook && (
                                <p className="text-[11px] text-[var(--nf-accent)] m-0 leading-relaxed">
                                  章末悬念：{closingHook}
                                </p>
                              )}
                            </div>
                            {opt.character_cost && (
                              <div className="text-[11px] text-[var(--nf-ink-muted)] pt-2 border-t border-[var(--nf-border)]">
                                代价：{opt.character_cost}
                              </div>
                            )}
                          </button>
                        );
                      })}
                    </div>
                  </div>
                )}
              </section>
            )}

            {/* Server-Side Live Draft Progress Banner */}
            {draftTask?.status === 'running' && (
              <div
                data-testid="nf-write-streaming-bar"
                data-state="running"
                aria-label="章节正在后台起草进度栏"
                className="rounded-xl border border-[var(--nf-accent)]/40 bg-[var(--nf-accent-soft)]/50 px-4 py-3 flex flex-wrap items-center justify-between gap-3 text-xs"
              >
                <div className="flex items-center gap-2 text-[var(--nf-accent)] font-medium">
                  <Loader2 className="h-4 w-4 animate-spin shrink-0" />
                  <span>
                    正在为你顺笔起草第 {chapterNum} 章… 已写 {liveWords.toLocaleString('zh-CN')} 字 ·
                    已用时 {computeElapsedSeconds(draftTask)} 秒，切换页面不会中断
                  </span>
                </div>
                <button
                  type="button"
                  data-testid="nf-write-stop-stream"
                  aria-label="暂停起草并保留已写内容"
                  onClick={() => void handleCancelTask('draft')}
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
                      onClick={() => void handleCloseDiff()}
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
                                  setDiffDecisions((prev) => ({
                                    ...prev,
                                    [hunk.id]: 'accepted',
                                  }))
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
                                  setDiffDecisions((prev) => ({
                                    ...prev,
                                    [hunk.id]: 'rejected',
                                  }))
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
            {!isEditorLocked && selectionBarOpen && !showDirectorCard && (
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
                    disabled={isPolishRunning || !selectionQuote.trim() || !selectionComment.trim()}
                    className="nf-btn nf-btn-primary rounded-full px-4 py-1.5 text-xs"
                  >
                    {isPolishRunning ? '改写中…' : '按意见改'}
                  </button>
                </div>
              </form>
            )}

            {/* CASE 2: Serene Read-Only Paper View (published_frozen, finalized, or live streaming) */}
            {!loading && !showDirectorCard && (isReadOnly || isDraftRunning) && (
              <article
                data-testid="nf-write-reader-view"
                data-state={isDraftRunning ? 'streaming' : chapterStatus}
                aria-label="章节正文阅读区"
                className="nf-serif text-[18px] leading-[1.9] text-[var(--nf-ink)] whitespace-pre-wrap break-words py-2"
              >
                {displayedProse || (isDraftRunning ? '正在落笔第一段…' : '本章暂无正文。')}
              </article>
            )}

            {/* CASE 3: Calm Paper Prose Editor (editable draft) */}
            {!loading && !showDirectorCard && !isReadOnly && !isDraftRunning && (
              <textarea
                ref={textareaRef}
                rows={24}
                data-testid="nf-write-prose-editor"
                data-state="editable"
                aria-label="章节正文写作区"
                readOnly={isFinalizeRunning}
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
