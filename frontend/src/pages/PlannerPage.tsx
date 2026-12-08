import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { Link, useParams } from 'react-router-dom';
import {
  Compass,
  GitBranch,
  Sparkles,
  Clock,
  Plus,
  Trash2,
  Check,
  PenTool,
  Layers,
  Save,
  AlertCircle,
} from 'lucide-react';
import { api } from '@/api/client';
import type {
  ArcPlan,
  BranchSet,
  NarrativeMode,
  PlansBundle,
  SceneBlueprint,
  SceneItem,
  SceneOutcome,
  StrandType,
  VolumePlan,
  WorldTickProposal,
} from '@/types/api';
import { useZeroLossDraft } from '@/hooks/useZeroLossDraft';
import { SaveStateBadge } from '@/components/StatusBadge';
import { HOOK_TYPES } from '@/utils/format';

function createEmptyBlueprint(chapterIndex: number): SceneBlueprint {
  return {
    chapter_index: chapterIndex,
    title: `第${chapterIndex}章`,
    world_time: chapterIndex,
    world_time_label: `Day ${chapterIndex}`,
    narrative_mode: 'chronological',
    pov: '',
    strand: 'quest',
    target_words: 5500,
    location_id: '',
    cast: [],
    scenes: [
      { title: '场景一', summary: '', outcome: 'yes_but', in_scene_ratio: 0.75 },
      { title: '场景二', summary: '', outcome: 'no_and', in_scene_ratio: 0.75 },
    ],
    opening_hook: '',
    closing_hook: '',
    hook_type: HOOK_TYPES[0],
    active_foreshadow_ids: [],
    forbidden_disclosures: [],
    notes: '',
  };
}

export const PlannerPage: React.FC = () => {
  const { id: bookId = '' } = useParams<{ id: string }>();

  const [plans, setPlans] = useState<PlansBundle | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [activeTab, setActiveTab] = useState<'compass' | 'blueprint' | 'branches' | 'worldtick'>(
    'blueprint',
  );

  // Selected chapter blueprint
  const [selectedChapter, setSelectedChapter] = useState<number>(1);
  const [remoteBlueprint, setRemoteBlueprint] = useState<SceneBlueprint>(createEmptyBlueprint(1));
  const [blueprintReady, setBlueprintReady] = useState(false);

  // Volume / Arc form states
  const [volTitle, setVolTitle] = useState('');
  const [volSummary, setVolSummary] = useState('');
  const [arcVolumeId, setArcVolumeId] = useState('vol_1');
  const [arcFocus, setArcFocus] = useState('');
  const [arcChapters, setArcChapters] = useState(8);
  const [generatingArc, setGeneratingArc] = useState(false);

  // Branch Forecast state
  const [branchHint, setBranchHint] = useState('');
  const [branchNum, setBranchNum] = useState(3);
  const [forecasting, setForecasting] = useState(false);
  const [selectingBranch, setSelectingBranch] = useState<string | null>(null);

  // WorldTick state
  const [tickFrom, setTickFrom] = useState(0);
  const [tickTo, setTickTo] = useState(7);
  const [tickFactions, setTickFactions] = useState('');
  const [tickReason, setTickReason] = useState('');
  const [runningTick, setRunningTick] = useState(false);
  const [selectedTickEvents, setSelectedTickEvents] = useState<Record<string, Record<string, boolean>>>({});

  const loadPlans = useCallback(async () => {
    if (!bookId) return;
    setLoading(true);
    setError(null);
    try {
      const data = await api.getPlans(bookId);
      setPlans(data);
      if (data.volumes?.length && !arcVolumeId) {
        setArcVolumeId(data.volumes[0].id);
      }
      const nextCh =
        data.blueprints && data.blueprints.length > 0
          ? data.blueprints[data.blueprints.length - 1].chapter_index
          : 1;
      setSelectedChapter((prev) => (prev > 1 ? prev : nextCh));
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }, [bookId, arcVolumeId]);

  useEffect(() => {
    void loadPlans();
  }, [loadPlans]);

  // Load selected chapter blueprint
  useEffect(() => {
    if (!bookId) return;
    let active = true;
    setBlueprintReady(false);
    void api
      .getBlueprint(bookId, selectedChapter)
      .then((bp) => {
        if (!active) return;
        setRemoteBlueprint(bp);
        setBlueprintReady(true);
      })
      .catch(() => {
        if (!active) return;
        const found = plans?.blueprints?.find((b) => b.chapter_index === selectedChapter);
        setRemoteBlueprint(found ?? createEmptyBlueprint(selectedChapter));
        setBlueprintReady(true);
      });
    return () => {
      active = false;
    };
  }, [bookId, selectedChapter, plans?.blueprints]);

  // Zero-loss Compass draft
  const compassDraft = useZeroLossDraft<string>({
    storageKey: `compass:${bookId}`,
    remoteValue: plans?.compass_md ?? '',
    remoteReady: plans !== null,
    onSave: async (md) => {
      await api.saveCompass(bookId, md);
    },
  });

  // Zero-loss Blueprint draft
  const bpDraft = useZeroLossDraft<SceneBlueprint>({
    storageKey: `blueprint:${bookId}:ch${selectedChapter}`,
    remoteValue: remoteBlueprint,
    remoteReady: blueprintReady,
    onSave: async (bp) => {
      await api.saveBlueprint(bookId, selectedChapter, bp);
    },
  });

  const bp = bpDraft.value;

  const updateBp = (patch: Partial<SceneBlueprint>) => {
    bpDraft.setValue((prev) => ({ ...prev, ...patch }));
  };

  const updateScene = (idx: number, patch: Partial<SceneItem>) => {
    bpDraft.setValue((prev) => {
      const nextScenes = [...(prev.scenes ?? [])];
      nextScenes[idx] = { ...nextScenes[idx], ...patch };
      return { ...prev, scenes: nextScenes };
    });
  };

  const handleAddVolume = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!volTitle.trim()) return;
    const id = `vol_${(plans?.volumes?.length ?? 0) + 1}`;
    const vol: VolumePlan = {
      id,
      title: volTitle.trim(),
      summary: volSummary.trim(),
      status: 'active',
    };
    try {
      await api.saveVolume(bookId, vol);
      setVolTitle('');
      setVolSummary('');
      await loadPlans();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleGenerateArc = async () => {
    setGeneratingArc(true);
    setError(null);
    try {
      await api.generateArc(bookId, {
        volume_id: arcVolumeId || undefined,
        focus: arcFocus.trim() || undefined,
        num_chapters: arcChapters,
      });
      setArcFocus('');
      await loadPlans();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setGeneratingArc(false);
    }
  };

  const handleForecastBranches = async () => {
    setForecasting(true);
    setError(null);
    try {
      await api.forecastBranches(bookId, {
        chapter_index: selectedChapter,
        num_options: branchNum,
        prompt_hint: branchHint.trim() || undefined,
      });
      await loadPlans();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setForecasting(false);
    }
  };

  const handleSelectBranch = async (branchSet: BranchSet, optionId: string) => {
    setSelectingBranch(optionId);
    setError(null);
    try {
      const res = await api.selectBranch(bookId, branchSet.id, optionId);
      if (res.blueprint) {
        bpDraft.acceptRemote(res.blueprint);
      }
      await loadPlans();
      setActiveTab('blueprint');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSelectingBranch(null);
    }
  };

  const handleTriggerWorldTick = async () => {
    setRunningTick(true);
    setError(null);
    try {
      const proposal = await api.triggerWorldTick(bookId, {
        from_world_time: tickFrom,
        to_world_time: tickTo,
        focus_factions: tickFactions
          .split(/[,，]/)
          .map((s) => s.trim())
          .filter(Boolean),
        trigger_reason: tickReason.trim() || undefined,
      });
      const defaults: Record<string, boolean> = {};
      for (const ev of proposal.proposed_events ?? []) {
        defaults[ev.id] = true;
      }
      setSelectedTickEvents((prev) => ({ ...prev, [proposal.id]: defaults }));
      await loadPlans();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setRunningTick(false);
    }
  };

  const handleApproveWorldTick = async (tick: WorldTickProposal) => {
    setError(null);
    const chosenMap = selectedTickEvents[tick.id];
    const eventIds = tick.proposed_events
      .filter((ev) => (chosenMap ? chosenMap[ev.id] !== false : true))
      .map((ev) => ev.id);
    try {
      await api.approveWorldTick(bookId, tick.id, eventIds);
      await loadPlans();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const latestBranches = useMemo(
    () => (plans?.branches ?? []).slice().reverse(),
    [plans?.branches],
  );
  const worldTicks = useMemo(
    () => (plans?.world_ticks ?? []).slice().reverse(),
    [plans?.world_ticks],
  );

  return (
    <div className="max-w-7xl mx-auto px-4 md:px-6 py-5 flex flex-col gap-5">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-xl font-bold text-[var(--nf-ink)]">
            滚动规划台 &amp; 离屏世界演进（{bookId}）
          </h1>
          <p className="text-xs text-[var(--nf-ink-muted)] mt-0.5">
            终局指南针 · 卷弧滚动展开 · 双时间轴倒叙蓝图 · 分支推演对比 · WorldTick 离屏演化
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <div className="flex items-center gap-1.5 text-xs">
            <label htmlFor="nf-planner-ch-input" className="text-[var(--nf-ink-secondary)]">
              目标章节 #
            </label>
            <input
              id="nf-planner-ch-input"
              type="number"
              min={1}
              data-testid="nf-planner-chapter-select"
              aria-label="选择目标规划章节号"
              value={selectedChapter}
              onChange={(e) => setSelectedChapter(Math.max(1, Number(e.target.value) || 1))}
              className="nf-input nf-mono w-20 py-1 text-xs"
            />
          </div>
          <Link
            to={`/console/books/${encodeURIComponent(bookId)}/chapters/${selectedChapter}`}
            data-testid="nf-planner-goto-studio"
            aria-label={`进入第 ${selectedChapter} 章主写作室`}
            className="nf-btn nf-btn-primary text-xs no-underline"
          >
            <PenTool className="h-3.5 w-3.5" />
            去写作室写第 {selectedChapter} 章
          </Link>
        </div>
      </div>

      {error && (
        <div
          role="alert"
          data-testid="nf-planner-error"
          className="rounded-lg border border-[var(--nf-crimson)] bg-[var(--nf-crimson-soft)] px-4 py-2.5 text-xs text-[var(--nf-crimson)]"
        >
          {error}
        </div>
      )}

      {/* Sub-Tabs */}
      <div role="tablist" aria-label="规划台功能模块切换" className="flex flex-wrap gap-2">
        {[
          { id: 'compass', label: '指南针 & 卷弧树', icon: Compass },
          { id: 'blueprint', label: `单章蓝图 (#${selectedChapter})`, icon: Layers },
          { id: 'branches', label: `分支推演 (${latestBranches.length})`, icon: GitBranch },
          { id: 'worldtick', label: `WorldTick 离屏演化 (${worldTicks.length})`, icon: Clock },
        ].map((tab) => {
          const Icon = tab.icon;
          const active = activeTab === tab.id;
          return (
            <button
              key={tab.id}
              type="button"
              role="tab"
              aria-selected={active}
              data-testid={`nf-planner-tab-${tab.id}`}
              data-state={active ? 'active' : 'inactive'}
              aria-label={`切换到${tab.label}`}
              onClick={() => setActiveTab(tab.id as typeof activeTab)}
              className={`nf-btn text-xs ${active ? 'nf-btn-primary' : ''}`}
            >
              <Icon className="h-3.5 w-3.5" />
              {tab.label}
            </button>
          );
        })}
      </div>

      {loading && !plans ? (
        <div className="nf-card p-8 text-center text-sm text-[var(--nf-ink-muted)]">
          加载规划数据中…
        </div>
      ) : null}

      {/* Tab 1: Compass + Volume/Arc Tree */}
      {activeTab === 'compass' && (
        <div className="grid grid-cols-1 lg:grid-cols-12 gap-5">
          <section className="lg:col-span-7 nf-card p-4 flex flex-col gap-3">
            <div className="flex items-center justify-between gap-2">
              <div>
                <h2 className="text-sm font-semibold">终局指南针 (compass.md)</h2>
                <p className="text-xs text-[var(--nf-ink-muted)]">
                  记录核心命题、终局走向与活跃长线，不锁死僵化细纲
                </p>
              </div>
              <div className="flex items-center gap-2">
                <SaveStateBadge
                  state={compassDraft.saveState}
                  error={compassDraft.saveError}
                  onRetry={() => void compassDraft.flushSave()}
                  onDiscardRecovered={compassDraft.discardRecovered}
                  testId="nf-planner-compass-save-state"
                />
                <button
                  type="button"
                  data-testid="nf-planner-compass-save"
                  aria-label="立即保存指南针"
                  onClick={() => void compassDraft.flushSave()}
                  className="nf-btn text-xs"
                >
                  <Save className="h-3.5 w-3.5" />
                  保存
                </button>
              </div>
            </div>
            <textarea
              rows={18}
              data-testid="nf-planner-compass-editor"
              aria-label="终局指南针 Markdown 编辑器"
              value={compassDraft.value}
              onChange={(e) => compassDraft.setValue(e.target.value)}
              placeholder="# 终局指南针\n\n## 核心命题\n...\n## 活跃长线\n..."
              className="nf-input nf-serif text-sm leading-relaxed w-full"
            />
          </section>

          <section className="lg:col-span-5 flex flex-col gap-4">
            {/* Volume & Arc Tree */}
            <div className="nf-card p-4 flex flex-col gap-3">
              <h2 className="text-sm font-semibold">卷 / 弧滚动树</h2>
              {(plans?.volumes ?? []).length === 0 && (plans?.arcs ?? []).length === 0 ? (
                <p className="text-xs text-[var(--nf-ink-muted)]">
                  尚无卷/弧规划。先添加当前卷，或直接让模型滚动生成下一小弧（5–12 章）。
                </p>
              ) : (
                <div className="flex flex-col gap-2.5 max-h-72 overflow-y-auto">
                  {(plans?.volumes ?? []).map((vol) => {
                    const childArcs = (plans?.arcs ?? []).filter((a) => a.volume_id === vol.id);
                    return (
                      <div
                        key={vol.id}
                        data-testid={`nf-planner-volume-${vol.id}`}
                        className="rounded-lg border border-[var(--nf-border)] p-3 bg-[var(--nf-surface-2)]"
                      >
                        <div className="flex items-center justify-between">
                          <span className="text-xs font-semibold text-[var(--nf-ink)]">
                            {vol.title}
                          </span>
                          <span className="nf-mono text-[10px] text-[var(--nf-ink-muted)]">
                            {vol.id}
                          </span>
                        </div>
                        {vol.summary && (
                          <p className="text-xs text-[var(--nf-ink-secondary)] mt-1">
                            {vol.summary}
                          </p>
                        )}
                        {childArcs.length > 0 && (
                          <div className="mt-2 pl-3 border-l-2 border-[var(--nf-accent)]/40 flex flex-col gap-1.5">
                            {childArcs.map((arc: ArcPlan) => (
                              <div
                                key={arc.id}
                                data-testid={`nf-planner-arc-${arc.id}`}
                                className="rounded bg-[var(--nf-surface)] px-2.5 py-1.5 text-xs"
                              >
                                <div className="font-medium text-[var(--nf-ink)]">
                                  {arc.title}
                                  {arc.start_chapter && arc.end_chapter
                                    ? ` (Ch ${arc.start_chapter}–${arc.end_chapter})`
                                    : ''}
                                </div>
                                <div className="text-[11px] text-[var(--nf-ink-muted)] mt-0.5">
                                  {arc.summary}
                                </div>
                              </div>
                            ))}
                          </div>
                        )}
                      </div>
                    );
                  })}
                  {/* Orphan arcs if no volume created yet */}
                  {(plans?.arcs ?? [])
                    .filter((a) => !(plans?.volumes ?? []).some((v) => v.id === a.volume_id))
                    .map((arc) => (
                      <div
                        key={arc.id}
                        data-testid={`nf-planner-arc-${arc.id}`}
                        className="rounded-lg border border-[var(--nf-border)] p-3 bg-[var(--nf-surface-2)] text-xs"
                      >
                        <div className="font-semibold">{arc.title}</div>
                        <div className="text-[var(--nf-ink-secondary)] mt-1">{arc.summary}</div>
                      </div>
                    ))}
                </div>
              )}

              {/* Add Volume Form */}
              <form onSubmit={handleAddVolume} className="border-t border-[var(--nf-border)] pt-3 flex flex-col gap-2">
                <div className="text-xs font-semibold">新增卷</div>
                <input
                  data-testid="nf-planner-vol-title"
                  aria-label="新卷标题"
                  value={volTitle}
                  onChange={(e) => setVolTitle(e.target.value)}
                  placeholder="例如：第一卷 潜龙入局"
                  className="nf-input text-xs"
                />
                <input
                  data-testid="nf-planner-vol-summary"
                  aria-label="新卷摘要"
                  value={volSummary}
                  onChange={(e) => setVolSummary(e.target.value)}
                  placeholder="本卷核心目标与里程碑"
                  className="nf-input text-xs"
                />
                <button
                  type="submit"
                  data-testid="nf-planner-vol-add"
                  aria-label="保存新卷"
                  className="nf-btn text-xs self-start"
                >
                  <Plus className="h-3.5 w-3.5" />
                  添加卷
                </button>
              </form>
            </div>

            {/* Rolling Arc Generator */}
            <div className="nf-card p-4 flex flex-col gap-2.5">
              <h2 className="text-sm font-semibold">滚动生成下一小弧 (AI Arc Planner)</h2>
              <div className="grid grid-cols-2 gap-2">
                <label className="flex flex-col gap-1 text-xs">
                  所属卷 ID
                  <input
                    data-testid="nf-planner-arc-vol-id"
                    aria-label="滚动弧所属卷 ID"
                    value={arcVolumeId}
                    onChange={(e) => setArcVolumeId(e.target.value)}
                    className="nf-input nf-mono text-xs"
                  />
                </label>
                <label className="flex flex-col gap-1 text-xs">
                  规划章数
                  <input
                    type="number"
                    min={3}
                    max={15}
                    data-testid="nf-planner-arc-chapters"
                    aria-label="滚动弧规划章数"
                    value={arcChapters}
                    onChange={(e) => setArcChapters(Number(e.target.value) || 8)}
                    className="nf-input nf-mono text-xs"
                  />
                </label>
              </div>
              <textarea
                rows={2}
                data-testid="nf-planner-arc-focus"
                aria-label="本弧重点推进方向"
                value={arcFocus}
                onChange={(e) => setArcFocus(e.target.value)}
                placeholder="本弧重点冲突、要回收的伏笔或主题焦点..."
                className="nf-input text-xs"
              />
              <button
                type="button"
                data-testid="nf-planner-arc-generate"
                aria-label="生成下一小弧滚动规划"
                disabled={generatingArc}
                onClick={() => void handleGenerateArc()}
                className="nf-btn nf-btn-primary text-xs self-start"
              >
                <Sparkles className="h-3.5 w-3.5" />
                {generatingArc ? '生成中…' : '滚动生成小弧'}
              </button>
            </div>
          </section>
        </div>
      )}

      {/* Tab 2: Scene Blueprint Editor (Dual-Timeline Flashback + Strand + Scenes) */}
      {activeTab === 'blueprint' && (
        <section
          data-testid="nf-planner-blueprint-form"
          aria-label="单章场景蓝图表单"
          className="nf-card p-5 flex flex-col gap-4"
        >
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--nf-border)] pb-3">
            <div>
              <h2 className="text-base font-semibold">
                第 {selectedChapter} 章 · 场景蓝图与叙事镜头
              </h2>
              <p className="text-xs text-[var(--nf-ink-muted)]">
                支持双时间轴倒叙/插叙切片：调整 World Time 后，引擎将严格按该历史时刻回放人物年龄与世界事实
              </p>
            </div>
            <div className="flex items-center gap-2">
              <SaveStateBadge
                state={bpDraft.saveState}
                error={bpDraft.saveError}
                onRetry={() => void bpDraft.flushSave()}
                onDiscardRecovered={bpDraft.discardRecovered}
                testId="nf-blueprint-save-state"
              />
              <button
                type="button"
                data-testid="nf-blueprint-save"
                aria-label="立即保存单章场景蓝图"
                onClick={() => void bpDraft.flushSave()}
                className="nf-btn nf-btn-primary text-xs"
              >
                <Save className="h-3.5 w-3.5" />
                保存蓝图
              </button>
            </div>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-4 gap-3">
            <label className="md:col-span-2 flex flex-col gap-1 text-xs font-medium">
              章节标题
              <input
                data-testid="nf-blueprint-title"
                aria-label="章节标题"
                value={bp.title}
                onChange={(e) => updateBp({ title: e.target.value })}
                className="nf-input"
              />
            </label>
            <label className="flex flex-col gap-1 text-xs font-medium">
              叙事镜头模式 (Narrative Mode)
              <select
                data-testid="nf-blueprint-narrative-mode"
                aria-label="选择叙事镜头模式"
                value={bp.narrative_mode}
                onChange={(e) => updateBp({ narrative_mode: e.target.value as NarrativeMode })}
                className="nf-input"
              >
                <option value="chronological">顺叙 (chronological)</option>
                <option value="flashback">倒叙闪回 (flashback)</option>
                <option value="intercut">插叙交错 (intercut)</option>
                <option value="parallel">多地并行双线 (parallel)</option>
              </select>
            </label>
            <label className="flex flex-col gap-1 text-xs font-medium">
              Strand 三股绳标签
              <select
                data-testid="nf-blueprint-strand"
                aria-label="选择 Strand 标签"
                value={bp.strand}
                onChange={(e) => updateBp({ strand: e.target.value as StrandType })}
                className="nf-input"
              >
                <option value="quest">quest · 主线推进</option>
                <option value="fire">fire · 人物情感/羁绊</option>
                <option value="constellation">constellation · 格局世界观</option>
              </select>
            </label>
          </div>

          {/* Dual-Timeline World Time Flashback Picker */}
          <div
            data-testid="nf-blueprint-world-time-box"
            data-state={bp.narrative_mode}
            className="grid grid-cols-1 md:grid-cols-4 gap-3 rounded-lg border border-[var(--nf-border)] bg-[var(--nf-surface-2)] p-3"
          >
            <label className="flex flex-col gap-1 text-xs font-medium">
              物理时刻 World Time (天/刻度)
              <input
                type="number"
                step="0.5"
                data-testid="nf-blueprint-world-time"
                aria-label="本章拍摄的物理时刻 world_time"
                value={bp.world_time}
                onChange={(e) => updateBp({ world_time: Number(e.target.value) })}
                className="nf-input nf-mono"
              />
            </label>
            <label className="flex flex-col gap-1 text-xs font-medium">
              纪年标签 (World Time Label)
              <input
                data-testid="nf-blueprint-world-time-label"
                aria-label="纪年时刻标签"
                value={bp.world_time_label}
                onChange={(e) => updateBp({ world_time_label: e.target.value })}
                placeholder="如：永乐三年冬 · 三年前旧事"
                className="nf-input"
              />
            </label>
            <label className="flex flex-col gap-1 text-xs font-medium">
              主视角人物 (POV)
              <input
                data-testid="nf-blueprint-pov"
                aria-label="本章主视角人物 POV"
                value={bp.pov}
                onChange={(e) => updateBp({ pov: e.target.value })}
                placeholder="角色 ID 或姓名"
                className="nf-input"
              />
            </label>
            <label className="flex flex-col gap-1 text-xs font-medium">
              主场景地点 ID &amp; 目标字数
              <div className="flex gap-1.5">
                <input
                  data-testid="nf-blueprint-location"
                  aria-label="主场景地点 ID"
                  value={bp.location_id}
                  onChange={(e) => updateBp({ location_id: e.target.value })}
                  placeholder="location_id"
                  className="nf-input nf-mono w-1/2"
                />
                <input
                  type="number"
                  step={500}
                  data-testid="nf-blueprint-target-words"
                  aria-label="目标字数"
                  value={bp.target_words}
                  onChange={(e) => updateBp({ target_words: Number(e.target.value) || 5000 })}
                  className="nf-input nf-mono w-1/2"
                />
              </div>
            </label>
          </div>

          {/* Scenes with Yes,but / No,and Outcomes */}
          <div className="flex flex-col gap-2.5">
            <div className="flex items-center justify-between">
              <h3 className="text-xs font-semibold uppercase tracking-wide text-[var(--nf-ink-secondary)]">
                实时场景列表（建议 2–3 个场景，In-Scene 占比 ≥ 70%）
              </h3>
              <button
                type="button"
                data-testid="nf-blueprint-scene-add"
                aria-label="新增场景"
                onClick={() =>
                  updateBp({
                    scenes: [
                      ...(bp.scenes ?? []),
                      {
                        title: `场景${(bp.scenes?.length ?? 0) + 1}`,
                        summary: '',
                        outcome: 'yes_but',
                        in_scene_ratio: 0.75,
                      },
                    ],
                  })
                }
                className="nf-btn text-xs py-1"
              >
                <Plus className="h-3.5 w-3.5" />
                添加场景
              </button>
            </div>
            {(bp.scenes ?? []).map((sc, idx) => (
              <div
                key={idx}
                data-testid={`nf-blueprint-scene-${idx}`}
                className="rounded-lg border border-[var(--nf-border)] p-3 flex flex-col gap-2 bg-[var(--nf-bg)]"
              >
                <div className="grid grid-cols-1 md:grid-cols-12 gap-2 items-center">
                  <input
                    data-testid={`nf-blueprint-scene-${idx}-title`}
                    aria-label={`第 ${idx + 1} 场景标题`}
                    value={sc.title}
                    onChange={(e) => updateScene(idx, { title: e.target.value })}
                    className="nf-input text-xs md:col-span-4"
                    placeholder="场景标题"
                  />
                  <select
                    data-testid={`nf-blueprint-scene-${idx}-outcome`}
                    aria-label={`第 ${idx + 1} 场景结果公式`}
                    value={sc.outcome}
                    onChange={(e) => updateScene(idx, { outcome: e.target.value as SceneOutcome })}
                    className="nf-input text-xs md:col-span-4"
                  >
                    <option value="yes_but">Yes, but... (达成但有代价)</option>
                    <option value="no_and">No, and... (失败且更糟)</option>
                    <option value="no_but">No, but... (失败但获意外线索)</option>
                    <option value="yes_and">Yes, and... (大胜/爽点兑现)</option>
                  </select>
                  <label className="md:col-span-3 flex items-center gap-1.5 text-xs">
                    In-Scene
                    <input
                      type="number"
                      min={0}
                      max={1}
                      step={0.05}
                      data-testid={`nf-blueprint-scene-${idx}-ratio`}
                      aria-label={`第 ${idx + 1} 场景实时描写占比`}
                      value={sc.in_scene_ratio}
                      onChange={(e) =>
                        updateScene(idx, { in_scene_ratio: Number(e.target.value) || 0.7 })
                      }
                      className="nf-input nf-mono text-xs w-20"
                    />
                  </label>
                  <button
                    type="button"
                    data-testid={`nf-blueprint-scene-${idx}-remove`}
                    aria-label={`移除第 ${idx + 1} 个场景`}
                    onClick={() =>
                      updateBp({ scenes: bp.scenes.filter((_, i) => i !== idx) })
                    }
                    className="nf-btn nf-btn-ghost p-1.5 text-[var(--nf-crimson)] md:col-span-1 justify-self-end"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
                <textarea
                  rows={2}
                  data-testid={`nf-blueprint-scene-${idx}-summary`}
                  aria-label={`第 ${idx + 1} 场景具体戏剧冲突与动作`}
                  value={sc.summary}
                  onChange={(e) => updateScene(idx, { summary: e.target.value })}
                  placeholder="场景动作、对抗张力、人物台词与关键细节..."
                  className="nf-input text-xs"
                />
              </div>
            ))}
          </div>

          {/* Hooks, Cast, Foreshadows, Forbidden */}
          <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
            <label className="flex flex-col gap-1 text-xs font-medium">
              开篇钩子 (Opening Hook)
              <input
                data-testid="nf-blueprint-opening-hook"
                aria-label="开篇钩子"
                value={bp.opening_hook}
                onChange={(e) => updateBp({ opening_hook: e.target.value })}
                className="nf-input text-xs"
              />
            </label>
            <label className="flex flex-col gap-1 text-xs font-medium">
              章末钩子 (Closing Hook)
              <input
                data-testid="nf-blueprint-closing-hook"
                aria-label="章末钩子"
                value={bp.closing_hook}
                onChange={(e) => updateBp({ closing_hook: e.target.value })}
                className="nf-input text-xs"
              />
            </label>
            <label className="flex flex-col gap-1 text-xs font-medium">
              13 类章末钩子技法
              <select
                data-testid="nf-blueprint-hook-type"
                aria-label="选择章末钩子技法类别"
                value={bp.hook_type}
                onChange={(e) => updateBp({ hook_type: e.target.value })}
                className="nf-input text-xs"
              >
                {HOOK_TYPES.map((h) => (
                  <option key={h} value={h}>
                    {h}
                  </option>
                ))}
              </select>
            </label>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
            <label className="flex flex-col gap-1 text-xs font-medium">
              出场人物 ID（逗号分隔）
              <input
                data-testid="nf-blueprint-cast"
                aria-label="本章出场人物列表"
                value={(bp.cast ?? []).join(', ')}
                onChange={(e) =>
                  updateBp({
                    cast: e.target.value
                      .split(/[,，]/)
                      .map((s) => s.trim())
                      .filter(Boolean),
                  })
                }
                placeholder="protagonist, mentor, rival"
                className="nf-input text-xs"
              />
            </label>
            <label className="flex flex-col gap-1 text-xs font-medium">
              关联伏笔 ID（逗号分隔）
              <input
                data-testid="nf-blueprint-foreshadows"
                aria-label="本章关联伏笔 ID 列表"
                value={(bp.active_foreshadow_ids ?? []).join(', ')}
                onChange={(e) =>
                  updateBp({
                    active_foreshadow_ids: e.target.value
                      .split(/[,，]/)
                      .map((s) => s.trim())
                      .filter(Boolean),
                  })
                }
                placeholder="fs_jade_seal, fs_letter"
                className="nf-input nf-mono text-xs"
              />
            </label>
            <label className="flex flex-col gap-1 text-xs font-medium">
              禁提前透露清单（逗号分隔）
              <input
                data-testid="nf-blueprint-forbidden"
                aria-label="本章禁提前透露内容清单"
                value={(bp.forbidden_disclosures ?? []).join(', ')}
                onChange={(e) =>
                  updateBp({
                    forbidden_disclosures: e.target.value
                      .split(/[,，]/)
                      .map((s) => s.trim())
                      .filter(Boolean),
                  })
                }
                placeholder="秘密身份, 后置机构名"
                className="nf-input text-xs"
              />
            </label>
          </div>
        </section>
      )}

      {/* Tab 3: Branching Forecast (2-3 Side-by-Side Cards) */}
      {activeTab === 'branches' && (
        <section className="flex flex-col gap-4">
          <div className="nf-card p-4 flex flex-wrap items-end gap-3">
            <label className="flex-1 min-w-[240px] flex flex-col gap-1 text-xs font-medium">
              第 {selectedChapter} 章分支推演方向提示（可选）
              <input
                data-testid="nf-branch-hint-input"
                aria-label="分支推演提示词"
                value={branchHint}
                onChange={(e) => setBranchHint(e.target.value)}
                placeholder="例如：主角在朝堂正面硬刚 vs 暗中借刀杀人 vs 暂退留后手"
                className="nf-input text-xs"
              />
            </label>
            <label className="flex flex-col gap-1 text-xs font-medium">
              分支数
              <select
                data-testid="nf-branch-num-select"
                aria-label="选择生成分支数量"
                value={branchNum}
                onChange={(e) => setBranchNum(Number(e.target.value))}
                className="nf-input text-xs"
              >
                <option value={2}>2 条对比</option>
                <option value={3}>3 条对比</option>
              </select>
            </label>
            <button
              type="button"
              data-testid="nf-branch-forecast-btn"
              aria-label="触发关键章多线分支推演"
              disabled={forecasting}
              onClick={() => void handleForecastBranches()}
              className="nf-btn nf-btn-primary text-xs"
            >
              <GitBranch className="h-3.5 w-3.5" />
              {forecasting ? '推演中…' : '生成分支对比卡片'}
            </button>
          </div>

          {latestBranches.length === 0 ? (
            <div className="nf-card p-8 text-center text-xs text-[var(--nf-ink-muted)]">
              尚未生成分支推演。点击上方按钮生成 2–3 条相互隔离的走向对比，选中后转为蓝图，未选分支自动归档且零污染正史。
            </div>
          ) : (
            latestBranches.map((set) => (
              <div
                key={set.id}
                data-testid={`nf-branch-set-${set.id}`}
                data-state={set.stale ? 'stale' : 'fresh'}
                className="nf-card p-4 flex flex-col gap-3"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <span className="text-sm font-semibold">
                      第 {set.chapter_index} 章分支推演 ({set.options.length} 方案)
                    </span>
                    {set.stale && (
                      <span className="inline-flex items-center gap-1 rounded-full bg-[var(--nf-amber-soft)] px-2 py-0.5 text-[11px] font-medium text-[var(--nf-amber)]">
                        <AlertCircle className="h-3 w-3" />
                        正史已推进 · 过期
                      </span>
                    )}
                  </div>
                  <span className="nf-mono text-[11px] text-[var(--nf-ink-muted)]">
                    基准事件数 #{set.base_event_count}
                  </span>
                </div>

                <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
                  {set.options.map((opt, idx) => {
                    const isSelected = set.selected_option_id === opt.id;
                    return (
                      <article
                        key={opt.id}
                        data-testid={`nf-branch-option-${set.id}-${idx}`}
                        data-state={isSelected ? 'selected' : 'candidate'}
                        className={`rounded-lg border p-3.5 flex flex-col justify-between gap-3 ${
                          isSelected
                            ? 'border-[var(--nf-jade)] bg-[var(--nf-jade-soft)]/40'
                            : 'border-[var(--nf-border-strong)] bg-[var(--nf-bg)]'
                        }`}
                      >
                        <div className="flex flex-col gap-2">
                          <div className="flex items-center justify-between gap-2">
                            <h3 className="text-sm font-semibold text-[var(--nf-ink)]">
                              {opt.title}
                            </h3>
                            <span className="nf-mono rounded bg-[var(--nf-accent-soft)] px-1.5 py-0.5 text-[11px] font-semibold text-[var(--nf-accent)]">
                              张力 {opt.tension_score}/10
                            </span>
                          </div>
                          <p className="text-xs text-[var(--nf-ink-secondary)] leading-relaxed">
                            {opt.summary}
                          </p>
                          <div className="text-[11px] border-t border-[var(--nf-border)] pt-2 flex flex-col gap-1">
                            <div>
                              <span className="font-semibold text-[var(--nf-ink)]">人物代价：</span>
                              <span className="text-[var(--nf-ink-secondary)]">
                                {opt.character_cost}
                              </span>
                            </div>
                            <div>
                              <span className="font-semibold text-[var(--nf-ink)]">伏笔影响：</span>
                              <span className="text-[var(--nf-ink-secondary)]">
                                {opt.foreshadow_impact}
                              </span>
                            </div>
                          </div>
                        </div>

                        <button
                          type="button"
                          data-testid={`nf-branch-adopt-${set.id}-${idx}`}
                          aria-label={`采纳分支方案 ${opt.title} 为本章蓝图`}
                          disabled={selectingBranch !== null}
                          onClick={() => void handleSelectBranch(set, opt.id)}
                          className={`nf-btn text-xs w-full ${
                            isSelected ? 'nf-btn-jade' : 'nf-btn-primary'
                          }`}
                        >
                          <Check className="h-3.5 w-3.5" />
                          {isSelected
                            ? '已采纳为当前蓝图'
                            : selectingBranch === opt.id
                              ? '采纳中…'
                              : '采纳并转为蓝图'}
                        </button>
                      </article>
                    );
                  })}
                </div>
              </div>
            ))
          )}
        </section>
      )}

      {/* Tab 4: WorldTick Off-Screen Evolution */}
      {activeTab === 'worldtick' && (
        <section className="flex flex-col gap-4">
          <div className="nf-card p-4 flex flex-col gap-3">
            <div>
              <h2 className="text-sm font-semibold">WorldTick 离屏世界演化步进器</h2>
              <p className="text-xs text-[var(--nf-ink-muted)] mt-0.5">
                主角不在场时，根据各势力目标、资源与交通耗时推演暗线演化，经确认后写入 author_truth 层
              </p>
            </div>
            <div className="grid grid-cols-1 md:grid-cols-4 gap-3">
              <label className="flex flex-col gap-1 text-xs font-medium">
                起始 World Time
                <input
                  type="number"
                  data-testid="nf-worldtick-from"
                  aria-label="离屏推演起始物理时刻"
                  value={tickFrom}
                  onChange={(e) => setTickFrom(Number(e.target.value))}
                  className="nf-input nf-mono text-xs"
                />
              </label>
              <label className="flex flex-col gap-1 text-xs font-medium">
                目标 World Time
                <input
                  type="number"
                  data-testid="nf-worldtick-to"
                  aria-label="离屏推演目标物理时刻"
                  value={tickTo}
                  onChange={(e) => setTickTo(Number(e.target.value))}
                  className="nf-input nf-mono text-xs"
                />
              </label>
              <label className="flex flex-col gap-1 text-xs font-medium">
                重点推演势力（逗号分隔，可选）
                <input
                  data-testid="nf-worldtick-factions"
                  aria-label="重点推演势力列表"
                  value={tickFactions}
                  onChange={(e) => setTickFactions(e.target.value)}
                  placeholder="court, northern_army"
                  className="nf-input text-xs"
                />
              </label>
              <label className="flex flex-col gap-1 text-xs font-medium">
                触发缘由
                <input
                  data-testid="nf-worldtick-reason"
                  aria-label="离屏演化触发原因"
                  value={tickReason}
                  onChange={(e) => setTickReason(e.target.value)}
                  placeholder="跨月行军 / 进入新弧"
                  className="nf-input text-xs"
                />
              </label>
            </div>
            <div>
              <button
                type="button"
                data-testid="nf-worldtick-trigger"
                aria-label="触发 WorldTick 离屏世界演化推演"
                disabled={runningTick}
                onClick={() => void handleTriggerWorldTick()}
                className="nf-btn nf-btn-primary text-xs"
              >
                <Clock className="h-3.5 w-3.5" />
                {runningTick ? '离屏演化推演中…' : '推演离屏世界事件'}
              </button>
            </div>
          </div>

          {worldTicks.length === 0 ? (
            <div className="nf-card p-8 text-center text-xs text-[var(--nf-ink-muted)]">
              暂无离屏世界步进提案。
            </div>
          ) : (
            worldTicks.map((tick) => {
              const chosenMap = selectedTickEvents[tick.id] ?? {};
              return (
                <article
                  key={tick.id}
                  data-testid={`nf-worldtick-card-${tick.id}`}
                  data-state={tick.status}
                  className="nf-card p-4 flex flex-col gap-3"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      <span className="text-sm font-semibold">
                        WorldTick: t={tick.from_world_time} → t={tick.to_world_time}
                      </span>
                      <span
                        className={`rounded-full px-2 py-0.5 text-[11px] font-medium ${
                          tick.status === 'approved'
                            ? 'bg-[var(--nf-jade-soft)] text-[var(--nf-jade)]'
                            : 'bg-[var(--nf-amber-soft)] text-[var(--nf-amber)]'
                        }`}
                      >
                        {tick.status}
                      </span>
                    </div>
                    {tick.status === 'pending' && (
                      <button
                        type="button"
                        data-testid={`nf-worldtick-approve-${tick.id}`}
                        aria-label={`批准并写入 WorldTick ${tick.id} 选中的离屏事件`}
                        onClick={() => void handleApproveWorldTick(tick)}
                        className="nf-btn nf-btn-jade text-xs"
                      >
                        <Check className="h-3.5 w-3.5" />
                        批准选中事件入账
                      </button>
                    )}
                  </div>

                  <div className="flex flex-col gap-2">
                    {tick.proposed_events.map((ev, idx) => {
                      const checked = chosenMap[ev.id] !== false;
                      return (
                        <label
                          key={ev.id}
                          data-testid={`nf-worldtick-event-${tick.id}-${idx}`}
                          className="flex items-start gap-2.5 rounded-lg border border-[var(--nf-border)] p-3 bg-[var(--nf-bg)] cursor-pointer"
                        >
                          <input
                            type="checkbox"
                            disabled={tick.status !== 'pending'}
                            data-testid={`nf-worldtick-event-check-${tick.id}-${idx}`}
                            aria-label={`勾选离屏事件 ${ev.summary || ev.id}`}
                            checked={checked}
                            onChange={(e) =>
                              setSelectedTickEvents((prev) => ({
                                ...prev,
                                [tick.id]: {
                                  ...(prev[tick.id] ?? {}),
                                  [ev.id]: e.target.checked,
                                },
                              }))
                            }
                            className="mt-1"
                          />
                          <div className="flex-1 text-xs">
                            <div className="flex items-center gap-2 flex-wrap">
                              <span className="nf-mono rounded bg-[var(--nf-surface-2)] px-1.5 py-0.5 text-[10px] font-semibold">
                                {ev.event_type}
                              </span>
                              <span className="nf-mono text-[11px] text-[var(--nf-ink-muted)]">
                                t={ev.world_time}
                              </span>
                              <span className="font-medium text-[var(--nf-ink)]">
                                {ev.summary || ev.id}
                              </span>
                            </div>
                            <pre className="nf-mono text-[11px] text-[var(--nf-ink-secondary)] mt-1.5 whitespace-pre-wrap break-all m-0">
                              {JSON.stringify(ev.payload)}
                            </pre>
                          </div>
                        </label>
                      );
                    })}
                  </div>
                </article>
              );
            })
          )}
        </section>
      )}
    </div>
  );
};
