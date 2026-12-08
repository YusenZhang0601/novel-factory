import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { Link, useParams } from 'react-router-dom';
import {
  Globe2,
  Scale,
  MapPin,
  Shield,
  Users,
  Eye,
  Bookmark,
  Sparkles,
  AlertTriangle,
  ChevronLeft,
  ChevronRight,
  Save,
  RefreshCw,
} from 'lucide-react';
import { api } from '@/api/client';
import type {
  CanonBundle,
  ConceptRecord,
  ForeshadowRecord,
  ImpactReport,
  SecretRecord,
  WorldLawRule,
  WorldStateSnapshot,
} from '@/types/api';
import { LocationGraphSvg } from '@/components/LocationGraphSvg';

type WorldTab =
  | 'overview'
  | 'laws'
  | 'locations'
  | 'factions'
  | 'characters'
  | 'secrets'
  | 'foreshadows'
  | 'concepts';

export const WorldInspectorPage: React.FC = () => {
  const { id: bookId = '' } = useParams<{ id: string }>();

  const [axis, setAxis] = useState<'chapter' | 'world_time'>('chapter');
  const [chapterValue, setChapterValue] = useState<number>(1);
  const [maxChapter, setMaxChapter] = useState<number>(20);
  const [worldTimeValue, setWorldTimeValue] = useState<number>(1);
  const [maxWorldTime, setMaxWorldTime] = useState<number>(100);
  const [activeTab, setActiveTab] = useState<WorldTab>('overview');

  const [canon, setCanon] = useState<CanonBundle | null>(null);
  const [snapshot, setSnapshot] = useState<WorldStateSnapshot | null>(null);
  const [secrets, setSecrets] = useState<SecretRecord[]>([]);
  const [foreshadows, setForeshadows] = useState<ForeshadowRecord[]>([]);
  const [concepts, setConcepts] = useState<ConceptRecord[]>([]);
  const [impactChapter, setImpactChapter] = useState<number>(1);
  const [impact, setImpact] = useState<ImpactReport | null>(null);

  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [statusNotice, setStatusNotice] = useState<string | null>(null);

  // Editable raw JSON/TOML editors for Canon
  const [lawsEditText, setLawsEditText] = useState('');
  const [locationsEditText, setLocationsEditText] = useState('');
  const [selectedLocId, setSelectedLocId] = useState<string | undefined>(undefined);
  const [foreshadowFilter, setForeshadowFilter] = useState<string>('all');

  const loadStatic = useCallback(async () => {
    if (!bookId) return;
    try {
      const [bookDetail, canonData, fsData] = await Promise.all([
        api.getBook(bookId).catch(() => null),
        api.getCanon(bookId).catch(() => null),
        api.getForeshadows(bookId).catch(() => ({ foreshadows: [] })),
      ]);
      if (bookDetail) {
        const total = Math.max(1, bookDetail.summary.chapters_total || 1);
        setMaxChapter(total);
        setChapterValue(total);
        setImpactChapter(total);
        const maxT = Math.max(
          10,
          ...bookDetail.chapters.map((c) => Math.ceil(c.world_time || 0)),
        );
        setMaxWorldTime(maxT);
        setWorldTimeValue(maxT);
      }
      if (canonData) {
        setCanon(canonData);
        setLawsEditText(JSON.stringify(canonData.world_laws, null, 2));
        setLocationsEditText(JSON.stringify(canonData.locations, null, 2));
      }
      setForeshadows(fsData.foreshadows ?? []);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }, [bookId]);

  const loadSlice = useCallback(async () => {
    if (!bookId) return;
    setLoading(true);
    setError(null);
    const query = axis === 'chapter' ? { chapter: chapterValue } : { world_time: worldTimeValue };
    try {
      const [stateRes, secretsRes, conceptsRes] = await Promise.all([
        api.getWorldState(bookId, query),
        api.getSecrets(bookId, query),
        api.getConcepts(bookId, query),
      ]);
      setSnapshot(stateRes);
      setSecrets(secretsRes.secrets ?? []);
      setConcepts(conceptsRes.concepts ?? []);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }, [axis, bookId, chapterValue, worldTimeValue]);

  useEffect(() => {
    void loadStatic();
  }, [loadStatic]);

  useEffect(() => {
    void loadSlice();
  }, [loadSlice]);

  const runImpactAnalysis = async (ch: number) => {
    if (!bookId) return;
    setError(null);
    try {
      const res = await api.getImpact(bookId, ch);
      setImpact(res);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleSaveLaws = async () => {
    setError(null);
    setStatusNotice(null);
    try {
      const parsed = JSON.parse(lawsEditText);
      await api.saveWorldLaws(bookId, parsed);
      setStatusNotice('世界硬法则已保存并生效。');
      await loadStatic();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleSaveLocations = async () => {
    setError(null);
    setStatusNotice(null);
    try {
      const parsed = JSON.parse(locationsEditText);
      await api.saveLocations(bookId, parsed);
      setStatusNotice('地点空间拓扑与通行耗时已保存。');
      await loadStatic();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const worldLawsList: WorldLawRule[] = useMemo(() => {
    return canon?.world_laws?.rules ?? [];
  }, [canon?.world_laws]);

  const presentByLocation = useMemo(() => {
    const map: Record<string, string[]> = {};
    for (const ch of snapshot?.characters ?? []) {
      if (ch.location_id) {
        map[ch.location_id] = [...(map[ch.location_id] ?? []), ch.name];
      }
    }
    return map;
  }, [snapshot?.characters]);

  const secretCharIds = useMemo(() => {
    const ids = new Set<string>();
    for (const c of snapshot?.characters ?? []) ids.add(c.id);
    for (const s of secrets) {
      for (const cid of Object.keys(s.char_known ?? {})) ids.add(cid);
    }
    return Array.from(ids);
  }, [secrets, snapshot?.characters]);

  const filteredForeshadows = useMemo(() => {
    if (foreshadowFilter === 'all') return foreshadows;
    return foreshadows.filter((f) => f.status === foreshadowFilter);
  }, [foreshadowFilter, foreshadows]);

  return (
    <div className="max-w-7xl mx-auto px-4 md:px-6 py-5 flex flex-col gap-5">
      {/* Header + Dual-Axis Time Slider */}
      <section
        data-testid="nf-world-time-slider-panel"
        data-state={axis}
        aria-label="双时间轴世界切片回放控制器"
        className="nf-card p-4 flex flex-col gap-3"
      >
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h1 className="text-lg font-bold text-[var(--nf-ink)]">
              世界模拟与双时间轴回放（{bookId}）
            </h1>
            <p className="text-xs text-[var(--nf-ink-muted)] mt-0.5">
              切换叙事章序（读者视角）或物理时刻 World Time（历史全知视角），零未来函数穿帮回放世界状态
            </p>
          </div>

          <div className="flex items-center gap-2">
            <div className="inline-flex rounded-lg border border-[var(--nf-border-strong)] p-0.5 bg-[var(--nf-surface-2)]">
              <button
                type="button"
                data-testid="nf-world-axis-chapter"
                data-state={axis === 'chapter' ? 'active' : 'inactive'}
                aria-label="按叙事章节序滑动回放"
                onClick={() => setAxis('chapter')}
                className={`rounded-md px-2.5 py-1 text-xs font-medium cursor-pointer ${
                  axis === 'chapter'
                    ? 'bg-[var(--nf-accent)] text-white'
                    : 'text-[var(--nf-ink-secondary)]'
                }`}
              >
                Chapter Index
              </button>
              <button
                type="button"
                data-testid="nf-world-axis-time"
                data-state={axis === 'world_time' ? 'active' : 'inactive'}
                aria-label="按物理时刻 World Time 滑动回放"
                onClick={() => setAxis('world_time')}
                className={`rounded-md px-2.5 py-1 text-xs font-medium cursor-pointer ${
                  axis === 'world_time'
                    ? 'bg-[var(--nf-accent)] text-white'
                    : 'text-[var(--nf-ink-secondary)]'
                }`}
              >
                World Time
              </button>
            </div>
            <button
              type="button"
              data-testid="nf-world-refresh"
              aria-label="刷新当前时间切片状态"
              onClick={() => void loadSlice()}
              className="nf-btn text-xs"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${loading ? 'animate-spin' : ''}`} />
              刷新
            </button>
          </div>
        </div>

        {/* Slider Controls */}
        <div className="flex flex-wrap items-center gap-3">
          <button
            type="button"
            data-testid="nf-world-slider-prev"
            aria-label="回退一个时间刻度"
            onClick={() =>
              axis === 'chapter'
                ? setChapterValue((v) => Math.max(1, v - 1))
                : setWorldTimeValue((v) => Math.max(0, v - 1))
            }
            className="nf-btn p-1.5"
          >
            <ChevronLeft className="h-4 w-4" />
          </button>

          <input
            type="range"
            min={axis === 'chapter' ? 1 : 0}
            max={axis === 'chapter' ? Math.max(1, maxChapter) : Math.max(1, maxWorldTime)}
            step={1}
            data-testid="nf-world-time-slider"
            aria-label={axis === 'chapter' ? '章节序号滑块' : '世界物理时刻滑块'}
            value={axis === 'chapter' ? chapterValue : worldTimeValue}
            onChange={(e) => {
              const v = Number(e.target.value);
              if (axis === 'chapter') setChapterValue(v);
              else setWorldTimeValue(v);
            }}
            className="flex-1 min-w-[180px] accent-[var(--nf-accent)] cursor-pointer"
          />

          <button
            type="button"
            data-testid="nf-world-slider-next"
            aria-label="前进一个时间刻度"
            onClick={() =>
              axis === 'chapter'
                ? setChapterValue((v) => Math.min(maxChapter, v + 1))
                : setWorldTimeValue((v) => Math.min(maxWorldTime, v + 1))
            }
            className="nf-btn p-1.5"
          >
            <ChevronRight className="h-4 w-4" />
          </button>

          <input
            type="number"
            data-testid="nf-world-slider-input"
            aria-label="直接输入时间切片数值"
            value={axis === 'chapter' ? chapterValue : worldTimeValue}
            onChange={(e) => {
              const v = Number(e.target.value) || 0;
              if (axis === 'chapter') setChapterValue(Math.max(1, v));
              else setWorldTimeValue(Math.max(0, v));
            }}
            className="nf-input nf-mono w-20 py-1 text-xs"
          />

          <div className="nf-mono text-xs text-[var(--nf-ink-secondary)]">
            切片状态：Ch #{snapshot?.chapter_index ?? chapterValue} · t=
            {snapshot?.world_time ?? worldTimeValue}
          </div>
        </div>
      </section>

      {error && (
        <div
          role="alert"
          data-testid="nf-world-error"
          className="rounded-lg border border-[var(--nf-crimson)] bg-[var(--nf-crimson-soft)] px-4 py-2.5 text-xs text-[var(--nf-crimson)]"
        >
          {error}
        </div>
      )}
      {statusNotice && (
        <div
          data-testid="nf-world-notice"
          className="rounded-lg border border-[var(--nf-jade)] bg-[var(--nf-jade-soft)] px-4 py-2 text-xs text-[var(--nf-jade)]"
        >
          {statusNotice}
        </div>
      )}

      {/* Sub-Tabs */}
      <div role="tablist" aria-label="世界状态视图切换" className="flex flex-wrap gap-1.5">
        {(
          [
            ['overview', '总览与影响分析', Globe2],
            ['laws', '世界法则', Scale],
            ['locations', '空间拓扑与耗时', MapPin],
            ['factions', '势力格局', Shield],
            ['characters', '人物与精算年龄', Users],
            ['secrets', '三层秘密矩阵', Eye],
            ['foreshadows', '伏笔账本', Bookmark],
            ['concepts', '概念生效表', Sparkles],
          ] as const
        ).map(([tabId, label, Icon]) => {
          const active = activeTab === tabId;
          return (
            <button
              key={tabId}
              type="button"
              role="tab"
              aria-selected={active}
              data-testid={`nf-world-tab-${tabId}`}
              data-state={active ? 'active' : 'inactive'}
              aria-label={`切换到${label}`}
              onClick={() => setActiveTab(tabId)}
              className={`nf-btn text-xs ${active ? 'nf-btn-primary' : ''}`}
            >
              <Icon className="h-3.5 w-3.5" />
              {label}
            </button>
          );
        })}
      </div>

      {/* Tab: Overview & Impact Analysis */}
      {activeTab === 'overview' && (
        <div className="grid grid-cols-1 lg:grid-cols-12 gap-5">
          <section className="lg:col-span-7 nf-card p-4 flex flex-col gap-3">
            <h2 className="text-sm font-semibold">当前切片动态事件流</h2>
            {(snapshot?.recent_events ?? []).length === 0 ? (
              <p className="text-xs text-[var(--nf-ink-muted)]">
                当前时间切片之前尚未入账事件。在主写作室定稿并提交 Event Delta 后，这里会完整记录不可变因果链。
              </p>
            ) : (
              <div className="flex flex-col gap-2 max-h-[420px] overflow-y-auto">
                {(snapshot?.recent_events ?? []).map((ev) => (
                  <div
                    key={ev.id}
                    data-testid={`nf-world-event-${ev.id}`}
                    className="rounded-lg border border-[var(--nf-border)] p-2.5 text-xs bg-[var(--nf-bg)] flex items-start justify-between gap-2"
                  >
                    <div>
                      <div className="flex items-center gap-2 flex-wrap">
                        <span className="nf-mono rounded bg-[var(--nf-surface-2)] px-1.5 py-0.5 text-[10px] font-semibold">
                          {ev.event_type}
                        </span>
                        <span className="font-medium">{ev.summary || ev.id}</span>
                      </div>
                      <div className="nf-mono text-[11px] text-[var(--nf-ink-muted)] mt-1">
                        Ch #{ev.chapter_index} · t={ev.world_time}
                      </div>
                    </div>
                    <Link
                      to={`/console/books/${encodeURIComponent(bookId)}/chapters/${ev.chapter_index}`}
                      data-testid={`nf-world-event-jump-${ev.id}`}
                      aria-label={`跳转到第 ${ev.chapter_index} 章出处原文`}
                      className="nf-btn text-[11px] py-1 px-2 no-underline shrink-0"
                    >
                      出处 #{ev.chapter_index}
                    </Link>
                  </div>
                ))}
              </div>
            )}
          </section>

          <section
            data-testid="nf-world-impact-panel"
            aria-label="下游因果影响分析面板"
            className="lg:col-span-5 nf-card p-4 flex flex-col gap-3"
          >
            <div className="flex items-center gap-2">
              <AlertTriangle className="h-4 w-4 text-[var(--nf-amber)]" />
              <h2 className="text-sm font-semibold">重开旧章·下游影响分析 (Impact Analysis)</h2>
            </div>
            <p className="text-xs text-[var(--nf-ink-muted)]">
              修改已定稿章节前，系统根据因果事件依赖图自动扫描所有受波及的后续章节。
            </p>
            <div className="flex items-center gap-2">
              <input
                type="number"
                min={1}
                data-testid="nf-world-impact-chapter"
                aria-label="输入待评估影响分析的章节号"
                value={impactChapter}
                onChange={(e) => setImpactChapter(Math.max(1, Number(e.target.value) || 1))}
                className="nf-input nf-mono w-24 text-xs"
              />
              <button
                type="button"
                data-testid="nf-world-impact-run"
                aria-label="执行下游影响分析"
                onClick={() => void runImpactAnalysis(impactChapter)}
                className="nf-btn nf-btn-primary text-xs"
              >
                扫描下游波及
              </button>
            </div>
            {impact && (
              <div
                data-testid="nf-world-impact-result"
                className="rounded-lg border border-[var(--nf-border)] bg-[var(--nf-surface-2)] p-3 text-xs flex flex-col gap-2"
              >
                <div className="font-semibold">
                  第 {impact.chapter_index} 章依赖事件数：{impact.dependent_events_count} · 受影响后续章节：
                  {impact.affected_chapters.length}
                </div>
                {impact.affected_chapters.length === 0 ? (
                  <p className="text-[var(--nf-jade)]">
                    未检测到强依赖后续章节，重开修改风险较低。
                  </p>
                ) : (
                  <ul className="m-0 pl-4 flex flex-col gap-1.5">
                    {impact.affected_chapters.map((ac) => (
                      <li key={ac.chapter_index}>
                        <Link
                          to={`/console/books/${encodeURIComponent(bookId)}/chapters/${ac.chapter_index}`}
                          data-testid={`nf-world-impact-ch-${ac.chapter_index}`}
                          aria-label={`查看受影响的第 ${ac.chapter_index} 章`}
                          className="font-semibold text-[var(--nf-accent)] underline"
                        >
                          第 {ac.chapter_index} 章
                        </Link>
                        ：{ac.reasons.join('；')}
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            )}
          </section>
        </div>
      )}

      {/* Tab: World Laws */}
      {activeTab === 'laws' && (
        <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
          <div className="nf-card p-4 flex flex-col gap-2.5">
            <h2 className="text-sm font-semibold">世界物理与制度硬法则 ({worldLawsList.length})</h2>
            {worldLawsList.length === 0 ? (
              <p className="text-xs text-[var(--nf-ink-muted)]">尚未定义世界硬法则。</p>
            ) : (
              worldLawsList.map((law) => (
                <div
                  key={law.id}
                  data-testid={`nf-world-law-${law.id}`}
                  className="rounded-lg border border-[var(--nf-border)] p-3 bg-[var(--nf-bg)] text-xs"
                >
                  <div className="flex items-center justify-between">
                    <span className="font-semibold text-[var(--nf-ink)]">{law.name}</span>
                    {law.category && (
                      <span className="nf-mono text-[10px] rounded bg-[var(--nf-surface-2)] px-1.5 py-0.5">
                        {law.category}
                      </span>
                    )}
                  </div>
                  <p className="text-[var(--nf-ink-secondary)] mt-1 mb-0">{law.description}</p>
                  {law.hard_constraint && (
                    <p className="text-[11px] text-[var(--nf-crimson)] mt-1 mb-0">
                      硬物理约束（Hard Constraint）
                    </p>
                  )}
                </div>
              ))
            )}
          </div>
          <div className="nf-card p-4 flex flex-col gap-2.5">
            <div className="flex items-center justify-between">
              <h2 className="text-sm font-semibold">编辑 world_laws JSON</h2>
              <button
                type="button"
                data-testid="nf-world-laws-save"
                aria-label="保存世界硬法则"
                onClick={() => void handleSaveLaws()}
                className="nf-btn nf-btn-primary text-xs"
              >
                <Save className="h-3.5 w-3.5" />
                保存法则
              </button>
            </div>
            <textarea
              rows={16}
              data-testid="nf-world-laws-editor"
              aria-label="世界硬法则编辑器"
              value={lawsEditText}
              onChange={(e) => setLawsEditText(e.target.value)}
              className="nf-input nf-mono text-xs w-full"
            />
          </div>
        </div>
      )}

      {/* Tab: Locations Topology & Travel Time */}
      {activeTab === 'locations' && (
        <div className="flex flex-col gap-4">
          <LocationGraphSvg
            nodes={canon?.locations?.nodes ?? []}
            edges={canon?.locations?.edges ?? []}
            presentByLocation={presentByLocation}
            selectedLocationId={selectedLocId}
            onSelectLocation={setSelectedLocId}
          />
          <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
            <div className="nf-card p-4 overflow-x-auto">
              <h2 className="text-sm font-semibold mb-3">最小通行耗时矩阵 (CFL 校验底座)</h2>
              <table className="w-full text-xs border-collapse">
                <thead>
                  <tr className="border-b border-[var(--nf-border)] text-left text-[var(--nf-ink-muted)]">
                    <th className="py-2 pr-2">起点</th>
                    <th className="py-2 pr-2">终点</th>
                    <th className="py-2 pr-2">交通方式</th>
                    <th className="py-2">最小耗时 (小时 / 天)</th>
                  </tr>
                </thead>
                <tbody>
                  {(canon?.locations?.edges ?? []).map((edge, idx) => (
                    <tr
                      key={`${edge.from}-${edge.to}-${idx}`}
                      className="border-b border-[var(--nf-border)]/60"
                    >
                      <td className="py-2 pr-2 font-medium">{edge.from}</td>
                      <td className="py-2 pr-2 font-medium">{edge.to}</td>
                      <td className="py-2 pr-2">{edge.mode}</td>
                      <td className="py-2 nf-mono font-semibold text-[var(--nf-accent)]">
                        {edge.min_hours}h ({(edge.min_hours / 24).toFixed(1)}d)
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            <div className="nf-card p-4 flex flex-col gap-2">
              <div className="flex items-center justify-between">
                <h2 className="text-sm font-semibold">编辑 locations 拓扑</h2>
                <button
                  type="button"
                  data-testid="nf-world-locations-save"
                  aria-label="保存地点与通行耗时拓扑"
                  onClick={() => void handleSaveLocations()}
                  className="nf-btn nf-btn-primary text-xs"
                >
                  <Save className="h-3.5 w-3.5" />
                  保存拓扑
                </button>
              </div>
              <textarea
                rows={12}
                data-testid="nf-world-locations-editor"
                aria-label="地点与通行耗时拓扑编辑器"
                value={locationsEditText}
                onChange={(e) => setLocationsEditText(e.target.value)}
                className="nf-input nf-mono text-xs w-full"
              />
            </div>
          </div>
        </div>
      )}

      {/* Tab: Factions */}
      {activeTab === 'factions' && (
        <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-4">
          {(canon?.factions ?? []).length === 0 ? (
            <div className="nf-card p-6 text-xs text-[var(--nf-ink-muted)] col-span-full">
              尚未建立势力档案。
            </div>
          ) : (
            (canon?.factions ?? []).map((fac) => {
              const live = snapshot?.factions?.find((f) => f.id === fac.id);
              return (
                <article
                  key={fac.id}
                  data-testid={`nf-world-faction-${fac.id}`}
                  className="nf-card p-4 flex flex-col gap-2 text-xs"
                >
                  <div className="flex items-center justify-between">
                    <h3 className="text-sm font-semibold">{fac.name}</h3>
                    <span className="nf-mono text-[10px] rounded bg-[var(--nf-surface-2)] px-1.5 py-0.5">
                      实力 {live?.power_level ?? fac.power_level ?? 0}
                    </span>
                  </div>
                  {fac.summary && (
                    <p className="text-[var(--nf-ink-secondary)] m-0">{fac.summary}</p>
                  )}
                  {(live?.headquarters || fac.headquarters) && (
                    <div>
                      <span className="font-semibold">核心据点：</span>
                      {live?.headquarters || fac.headquarters}
                    </div>
                  )}
                  {fac.resources && Object.keys(fac.resources).length > 0 && (
                    <div>
                      <span className="font-semibold">资源池：</span>
                      {Object.entries(fac.resources)
                        .map(([k, v]) => `${k}: ${v}`)
                        .join(' · ')}
                    </div>
                  )}
                  {(fac.goals ?? []).length > 0 && (
                    <div>
                      <span className="font-semibold">核心诉求：</span>
                      {fac.goals?.join(' · ')}
                    </div>
                  )}
                  <div className="flex flex-wrap gap-1 pt-1">
                    {(live?.allies ?? fac.allies ?? []).map((a) => (
                      <span
                        key={`ally-${a}`}
                        className="rounded bg-[var(--nf-jade-soft)] text-[var(--nf-jade)] px-1.5 py-0.5 text-[10px]"
                      >
                        盟: {a}
                      </span>
                    ))}
                    {(live?.enemies ?? fac.enemies ?? []).map((en) => (
                      <span
                        key={`enemy-${en}`}
                        className="rounded bg-[var(--nf-crimson-soft)] text-[var(--nf-crimson)] px-1.5 py-0.5 text-[10px]"
                      >
                        敌: {en}
                      </span>
                    ))}
                  </div>
                </article>
              );
            })
          )}
        </div>
      )}

      {/* Tab: Characters with Auto-Calculated Age & Voice Fingerprint */}
      {activeTab === 'characters' && (
        <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-4">
          {(snapshot?.characters ?? []).length === 0 && (canon?.characters ?? []).length === 0 ? (
            <div className="nf-card p-6 text-xs text-[var(--nf-ink-muted)] col-span-full">
              当前作品尚未建档人物。
            </div>
          ) : (
            (canon?.characters ?? []).map((c) => {
              const live = snapshot?.characters?.find((s) => s.id === c.id);
              const alive = live ? live.alive : true;
              return (
                <article
                  key={c.id}
                  data-testid={`nf-world-char-${c.id}`}
                  data-state={alive ? 'alive' : 'dead'}
                  className="nf-card p-4 flex flex-col gap-2.5 text-xs"
                >
                  <div className="flex items-start justify-between gap-2">
                    <div>
                      <h3 className="text-sm font-semibold">{c.name}</h3>
                      <div className="nf-mono text-[11px] text-[var(--nf-ink-muted)]">
                        {c.id} {c.role ? `· ${c.role}` : ''}
                      </div>
                    </div>
                    <div className="flex items-center gap-1.5">
                      {live?.computed_age !== undefined && (
                        <span
                          data-testid={`nf-world-char-age-${c.id}`}
                          className="nf-mono rounded-full bg-[var(--nf-accent-soft)] text-[var(--nf-accent)] px-2 py-0.5 text-[11px] font-semibold"
                        >
                          {live.computed_age} 岁
                        </span>
                      )}
                      <span
                        className={`rounded-full px-2 py-0.5 text-[11px] font-medium ${
                          alive
                            ? 'bg-[var(--nf-jade-soft)] text-[var(--nf-jade)]'
                            : 'bg-[var(--nf-crimson-soft)] text-[var(--nf-crimson)]'
                        }`}
                      >
                        {alive ? live?.status || '存活' : '已故'}
                      </span>
                    </div>
                  </div>

                  <div className="grid grid-cols-2 gap-1.5 rounded-lg bg-[var(--nf-surface-2)] p-2 text-[11px]">
                    <div>
                      <span className="text-[var(--nf-ink-muted)]">位置：</span>
                      <span className="font-medium">
                        {live?.location_id || c.initial_location || '未知'}
                      </span>
                    </div>
                    <div>
                      <span className="text-[var(--nf-ink-muted)]">知悉秘密：</span>
                      <span className="nf-mono font-semibold">
                        {live?.known_secrets_count ?? 0}
                      </span>
                    </div>
                  </div>

                  {c.voice_fingerprint && (
                    <div className="rounded border border-[var(--nf-border)] p-2 bg-[var(--nf-bg)]">
                      <div className="text-[10px] font-semibold uppercase text-[var(--nf-ink-muted)]">
                        声口指纹 (Voice Fingerprint)
                      </div>
                      <p className="mt-0.5 mb-0 text-[var(--nf-ink-secondary)]">
                        {c.voice_fingerprint}
                      </p>
                      {(c.sample_lines ?? []).length > 0 && (
                        <div className="mt-1 text-[11px] italic text-[var(--nf-ink-muted)]">
                          “{c.sample_lines?.[0]}”
                        </div>
                      )}
                    </div>
                  )}

                  {c.sliders && (
                    <div className="grid grid-cols-3 gap-1.5 text-[10px] nf-mono text-[var(--nf-ink-secondary)]">
                      <span className="rounded bg-[var(--nf-surface-2)] px-1.5 py-0.5 text-center">
                        务实 {c.sliders.pragmatism}
                      </span>
                      <span className="rounded bg-[var(--nf-surface-2)] px-1.5 py-0.5 text-center">
                        果敢 {c.sliders.boldness}
                      </span>
                      <span className="rounded bg-[var(--nf-surface-2)] px-1.5 py-0.5 text-center">
                        共情 {c.sliders.empathy}
                      </span>
                    </div>
                  )}

                  {(c.wound || c.want || c.lie) && (
                    <div className="text-[11px] text-[var(--nf-ink-secondary)] flex flex-col gap-0.5">
                      {c.wound && (
                        <div>
                          <strong>伤口：</strong>
                          {c.wound}
                        </div>
                      )}
                      {c.lie && (
                        <div>
                          <strong>谎言：</strong>
                          {c.lie}
                        </div>
                      )}
                      {c.want && (
                        <div>
                          <strong>欲望：</strong>
                          {c.want}
                        </div>
                      )}
                    </div>
                  )}
                </article>
              );
            })
          )}
        </div>
      )}

      {/* Tab: 3-Layer Secret Matrix */}
      {activeTab === 'secrets' && (
        <section
          data-testid="nf-world-secret-matrix"
          aria-label="三层认知秘密矩阵"
          className="nf-card p-4 overflow-x-auto"
        >
          <h2 className="text-sm font-semibold mb-1">三层秘密矩阵（信息光锥守恒）</h2>
          <p className="text-xs text-[var(--nf-ink-muted)] mb-3">
            区分 Author Truth（世界客观真相）、Reader Known（读者已知）与各角色 Char Known（角色已知）
          </p>
          {secrets.length === 0 ? (
            <p className="text-xs text-[var(--nf-ink-muted)]">当前时间切片暂无秘密记录。</p>
          ) : (
            <table className="w-full text-xs border-collapse min-w-[600px]">
              <thead>
                <tr className="border-b border-[var(--nf-border-strong)] text-left text-[var(--nf-ink-muted)]">
                  <th className="py-2 pr-3">秘密条目</th>
                  <th className="py-2 px-2 text-center">Author Truth</th>
                  <th className="py-2 px-2 text-center">Reader Known</th>
                  {secretCharIds.map((cid) => (
                    <th key={cid} className="py-2 px-2 text-center nf-mono">
                      {cid}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {secrets.map((sec) => (
                  <tr
                    key={sec.id}
                    data-testid={`nf-secret-row-${sec.id}`}
                    className="border-b border-[var(--nf-border)]"
                  >
                    <td className="py-2.5 pr-3">
                      <div className="font-semibold text-[var(--nf-ink)]">{sec.title}</div>
                      <div className="text-[11px] text-[var(--nf-ink-muted)]">
                        {sec.summary} · t={sec.occurred_at_time} ({sec.origin_location})
                      </div>
                    </td>
                    <td className="py-2 px-2 text-center">
                      <span
                        className={`rounded px-1.5 py-0.5 text-[11px] font-semibold ${
                          sec.author_truth
                            ? 'bg-[var(--nf-jade-soft)] text-[var(--nf-jade)]'
                            : 'bg-[var(--nf-surface-2)] text-[var(--nf-ink-muted)]'
                        }`}
                      >
                        {sec.author_truth ? '真相' : '未发生'}
                      </span>
                    </td>
                    <td className="py-2 px-2 text-center">
                      <span
                        className={`rounded px-1.5 py-0.5 text-[11px] font-semibold ${
                          sec.reader_known
                            ? 'bg-[var(--nf-accent-soft)] text-[var(--nf-accent)]'
                            : 'bg-[var(--nf-surface-2)] text-[var(--nf-ink-muted)]'
                        }`}
                      >
                        {sec.reader_known ? '读者已知' : '暗线隐藏'}
                      </span>
                    </td>
                    {secretCharIds.map((cid) => {
                      const k = sec.char_known?.[cid];
                      return (
                        <td key={cid} className="py-2 px-2 text-center">
                          {k ? (
                            <Link
                              to={`/console/books/${encodeURIComponent(bookId)}/chapters/${k.learned_at_chapter}`}
                              data-testid={`nf-secret-cell-${sec.id}-${cid}`}
                              aria-label={`${cid} 于第 ${k.learned_at_chapter} 章知晓 ${sec.title}`}
                              className="inline-block rounded bg-[var(--nf-jade-soft)] text-[var(--nf-jade)] px-1.5 py-0.5 text-[10px] nf-mono no-underline"
                            >
                              已知 (Ch{k.learned_at_chapter})
                            </Link>
                          ) : (
                            <span className="text-[var(--nf-ink-muted)]">—</span>
                          )}
                        </td>
                      );
                    })}
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </section>
      )}

      {/* Tab: Foreshadow Due Ledger */}
      {activeTab === 'foreshadows' && (
        <section
          data-testid="nf-world-foreshadow-ledger"
          aria-label="伏笔到期账本"
          className="nf-card p-4 flex flex-col gap-3"
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h2 className="text-sm font-semibold">跨章伏笔到期账本 ({foreshadows.length})</h2>
            <select
              data-testid="nf-foreshadow-filter"
              aria-label="按伏笔状态筛选"
              value={foreshadowFilter}
              onChange={(e) => setForeshadowFilter(e.target.value)}
              className="nf-input text-xs py-1"
            >
              <option value="all">全部状态</option>
              <option value="overdue">逾期未收 (overdue)</option>
              <option value="planted">已埋设 (planted)</option>
              <option value="advanced">推进中 (advanced)</option>
              <option value="paid_off">已回收 (paid_off)</option>
              <option value="deferred">已延后 (deferred)</option>
            </select>
          </div>
          {filteredForeshadows.length === 0 ? (
            <p className="text-xs text-[var(--nf-ink-muted)]">当前筛选条件下暂无伏笔条目。</p>
          ) : (
            <div className="flex flex-col gap-2">
              {filteredForeshadows.map((fs) => (
                <div
                  key={fs.id}
                  data-testid={`nf-foreshadow-row-${fs.id}`}
                  data-state={fs.status}
                  className="rounded-lg border border-[var(--nf-border)] p-3 text-xs bg-[var(--nf-bg)] flex flex-wrap items-center justify-between gap-2"
                >
                  <div>
                    <div className="flex items-center gap-2">
                      <span
                        className={`rounded-full px-2 py-0.5 text-[10px] font-semibold ${
                          fs.status === 'overdue'
                            ? 'bg-[var(--nf-crimson-soft)] text-[var(--nf-crimson)]'
                            : fs.status === 'paid_off'
                              ? 'bg-[var(--nf-jade-soft)] text-[var(--nf-jade)]'
                              : 'bg-[var(--nf-amber-soft)] text-[var(--nf-amber)]'
                        }`}
                      >
                        {fs.status}
                      </span>
                      <span className="font-semibold">{fs.title}</span>
                    </div>
                    <p className="text-[var(--nf-ink-secondary)] mt-1 mb-0">{fs.description}</p>
                  </div>
                  <div className="nf-mono text-[11px] text-[var(--nf-ink-muted)] flex items-center gap-2">
                    <span>埋设: Ch{fs.planted_chapter}</span>
                    {fs.due_chapter && <span>到期: Ch{fs.due_chapter}</span>}
                    {fs.payoff_chapter && <span>回收: Ch{fs.payoff_chapter}</span>}
                  </div>
                </div>
              ))}
            </div>
          )}
        </section>
      )}

      {/* Tab: Concept Lifecycle */}
      {activeTab === 'concepts' && (
        <section
          data-testid="nf-world-concepts-table"
          aria-label="概念与机构生命周期生效表"
          className="nf-card p-4 overflow-x-auto"
        >
          <h2 className="text-sm font-semibold mb-1">概念与机构生效表（严禁未来函数）</h2>
          <p className="text-xs text-[var(--nf-ink-muted)] mb-3">
            早于生效时刻提及后置机构、制度或术语将被 Layer 1 守恒校验器直接 Blocking 拦截
          </p>
          {concepts.length === 0 ? (
            <p className="text-xs text-[var(--nf-ink-muted)]">暂无登记概念生命周期记录。</p>
          ) : (
            <table className="w-full text-xs border-collapse">
              <thead>
                <tr className="border-b border-[var(--nf-border-strong)] text-left text-[var(--nf-ink-muted)]">
                  <th className="py-2 pr-3">概念名称 / 别名</th>
                  <th className="py-2 px-2">阶段</th>
                  <th className="py-2 px-2">生效章号</th>
                  <th className="py-2 px-2">生效 World Time</th>
                  <th className="py-2 pl-2">当前切片可用性</th>
                </tr>
              </thead>
              <tbody>
                {concepts.map((c) => (
                  <tr
                    key={c.id}
                    data-testid={`nf-concept-row-${c.id}`}
                    data-state={c.available_at_slice ? 'available' : 'future_locked'}
                    className="border-b border-[var(--nf-border)]"
                  >
                    <td className="py-2 pr-3">
                      <span className="font-semibold">{c.name}</span>
                      {c.aliases?.length > 0 && (
                        <span className="text-[11px] text-[var(--nf-ink-muted)] ml-1.5">
                          ({c.aliases.join(' / ')})
                        </span>
                      )}
                    </td>
                    <td className="py-2 px-2 nf-mono">{c.stage}</td>
                    <td className="py-2 px-2 nf-mono">Ch #{c.effective_chapter}</td>
                    <td className="py-2 px-2 nf-mono">t={c.effective_time}</td>
                    <td className="py-2 pl-2">
                      <span
                        className={`rounded-full px-2 py-0.5 text-[10px] font-semibold ${
                          c.available_at_slice
                            ? 'bg-[var(--nf-jade-soft)] text-[var(--nf-jade)]'
                            : 'bg-[var(--nf-crimson-soft)] text-[var(--nf-crimson)]'
                        }`}
                      >
                        {c.available_at_slice ? '已生效 · 可提及' : '未来函数 · 禁提前提及'}
                      </span>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </section>
      )}
    </div>
  );
};
