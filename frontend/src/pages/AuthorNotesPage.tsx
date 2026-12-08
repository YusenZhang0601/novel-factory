import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { Link, useParams } from 'react-router-dom';
import { Users, Bookmark, Compass, Save, MapPin, HeartPulse } from 'lucide-react';
import { api } from '@/api/client';
import type {
  BookDetail,
  CanonBundle,
  ForeshadowRecord,
  WorldStateSnapshot,
} from '@/types/api';
import { useZeroLossDraft } from '@/hooks/useZeroLossDraft';
import { SaveStateBadge } from '@/components/StatusBadge';
import {
  humanizeCharacterStatus,
  humanizeForeshadowStatus,
  resolveChineseLocation,
} from '@/utils/authorCopy';

type NotesTab = 'characters' | 'foreshadows' | 'compass';

/**
 * Surface 1 — 『作家极简模式』故事备忘 (`/books/:id/notes`)
 * 仅 3 个纯中文标签：人物近况 / 未填伏笔 / 故事大方向。
 * 零内部 ID、零时间轴浮点数、零工程字段。
 */
export const AuthorNotesPage: React.FC = () => {
  const { id: bookId = '' } = useParams<{ id: string }>();

  const [activeTab, setActiveTab] = useState<NotesTab>('characters');
  const [book, setBook] = useState<BookDetail | null>(null);
  const [canon, setCanon] = useState<CanonBundle | null>(null);
  const [snapshot, setSnapshot] = useState<WorldStateSnapshot | null>(null);
  const [foreshadows, setForeshadows] = useState<ForeshadowRecord[]>([]);
  const [remoteCompass, setRemoteCompass] = useState('');
  const [compassReady, setCompassReady] = useState(false);

  const [foreshadowFilter, setForeshadowFilter] = useState<'open' | 'all' | 'done'>('open');
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const loadAll = useCallback(async () => {
    if (!bookId) return;
    setLoading(true);
    setError(null);
    setCompassReady(false);
    try {
      const [bookDetail, canonData, fsData, plansData] = await Promise.all([
        api.getBook(bookId),
        api.getCanon(bookId).catch(() => null),
        api.getForeshadows(bookId).catch(() => ({ foreshadows: [] })),
        api.getPlans(bookId).catch(() => null),
      ]);
      setBook(bookDetail);
      setCanon(canonData);
      setForeshadows(fsData.foreshadows ?? []);
      setRemoteCompass(plansData?.compass_md ?? bookDetail.compass_md ?? '');
      setCompassReady(true);

      const latestCh = Math.max(1, bookDetail.summary.chapters_total || 1);
      const stateData = await api.getWorldState(bookId, { chapter: latestCh }).catch(() => null);
      setSnapshot(stateData);
    } catch {
      setError('加载故事备忘失败，请稍后刷新重试。');
    } finally {
      setLoading(false);
    }
  }, [bookId]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const handleSaveCompass = useCallback(
    async (md: string) => {
      await api.saveCompass(bookId, md);
    },
    [bookId],
  );

  const compassDraft = useZeroLossDraft<string>({
    storageKey: `author-compass:${bookId}`,
    remoteValue: remoteCompass,
    remoteReady: compassReady,
    onSave: handleSaveCompass,
  });

  // Merge canon + live snapshot characters cleanly with Chinese locations & plain status
  const characterCards = useMemo(() => {
    const locationNodes = canon?.locations?.nodes ?? [];
    const snapMap = new Map((snapshot?.characters ?? []).map((s) => [s.id, s]));
    const canonList = canon?.characters ?? [];

    if (canonList.length > 0) {
      return canonList.map((c) => {
        const live = snapMap.get(c.id);
        const age = live?.computed_age !== undefined && live.computed_age > 0 ? live.computed_age : undefined;
        const identity = live?.title || c.initial_title || c.role || '';
        const locationName = resolveChineseLocation(
          live?.location_id || c.initial_location,
          locationNodes,
        );
        const statusText = humanizeCharacterStatus(
          live?.alive ?? true,
          live?.status,
          live?.injuries,
        );
        return {
          key: c.id,
          name: c.name,
          age,
          identity,
          locationName,
          statusText,
          alive: live?.alive ?? true,
          note: c.want || c.wound || '',
        };
      });
    }

    // Fallback if only live snapshot characters exist
    return (snapshot?.characters ?? []).map((live) => ({
      key: live.id,
      name: live.name,
      age: live.computed_age > 0 ? live.computed_age : undefined,
      identity: live.title || '',
      locationName: resolveChineseLocation(live.location_id, locationNodes),
      statusText: humanizeCharacterStatus(live.alive, live.status, live.injuries),
      alive: live.alive,
      note: live.mood || '',
    }));
  }, [canon?.characters, canon?.locations?.nodes, snapshot?.characters]);

  const visibleForeshadows = useMemo(() => {
    if (foreshadowFilter === 'open') {
      return foreshadows.filter((f) => f.status !== 'paid_off');
    }
    if (foreshadowFilter === 'done') {
      return foreshadows.filter((f) => f.status === 'paid_off');
    }
    return foreshadows;
  }, [foreshadowFilter, foreshadows]);

  const openForeshadowCount = useMemo(
    () => foreshadows.filter((f) => f.status !== 'paid_off').length,
    [foreshadows],
  );

  return (
    <div className="max-w-5xl mx-auto px-4 md:px-6 py-8 md:py-10 flex flex-col gap-7">
      {/* Header */}
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <h1 className="nf-serif text-2xl font-bold text-[var(--nf-ink)] m-0">
            {book ? `《${book.summary.title}》故事备忘` : '故事备忘'}
          </h1>
          <p className="text-sm text-[var(--nf-ink-secondary)] mt-1.5 mb-0">
            随时翻看人物近况、尚未回收的伏笔与全书大方向。
          </p>
        </div>

        {book && (
          <Link
            to={`/books/${encodeURIComponent(bookId)}/write`}
            data-testid="nf-notes-back-write"
            aria-label="回到写作页"
            className="nf-btn nf-btn-primary rounded-full px-4 py-2 text-xs no-underline"
          >
            回到写作
          </Link>
        )}
      </div>

      {error && (
        <div
          role="alert"
          data-testid="nf-notes-error"
          className="rounded-xl border border-[var(--nf-crimson)]/40 bg-[var(--nf-crimson-soft)] px-4 py-3 text-sm text-[var(--nf-crimson)]"
        >
          {error}
        </div>
      )}

      {/* ONLY 3 Plain-Chinese Tabs */}
      <div role="tablist" aria-label="故事备忘分类" className="flex flex-wrap gap-2">
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === 'characters'}
          data-testid="nf-notes-tab-characters"
          data-state={activeTab === 'characters' ? 'active' : 'inactive'}
          aria-label="查看人物近况"
          onClick={() => setActiveTab('characters')}
          className={`nf-btn rounded-full px-4 py-2 text-sm ${
            activeTab === 'characters' ? 'nf-btn-primary' : ''
          }`}
        >
          <Users className="h-4 w-4" />
          人物近况 ({characterCards.length})
        </button>

        <button
          type="button"
          role="tab"
          aria-selected={activeTab === 'foreshadows'}
          data-testid="nf-notes-tab-foreshadows"
          data-state={activeTab === 'foreshadows' ? 'active' : 'inactive'}
          aria-label="查看未填伏笔"
          onClick={() => setActiveTab('foreshadows')}
          className={`nf-btn rounded-full px-4 py-2 text-sm ${
            activeTab === 'foreshadows' ? 'nf-btn-primary' : ''
          }`}
        >
          <Bookmark className="h-4 w-4" />
          未填伏笔 ({openForeshadowCount})
        </button>

        <button
          type="button"
          role="tab"
          aria-selected={activeTab === 'compass'}
          data-testid="nf-notes-tab-compass"
          data-state={activeTab === 'compass' ? 'active' : 'inactive'}
          aria-label="编辑故事大方向"
          onClick={() => setActiveTab('compass')}
          className={`nf-btn rounded-full px-4 py-2 text-sm ${
            activeTab === 'compass' ? 'nf-btn-primary' : ''
          }`}
        >
          <Compass className="h-4 w-4" />
          故事大方向
        </button>
      </div>

      {loading ? (
        <div className="nf-card p-10 text-center text-sm text-[var(--nf-ink-muted)]">
          翻阅书稿备忘中…
        </div>
      ) : null}

      {/* Tab 1: 人物近况 */}
      {!loading && activeTab === 'characters' && (
        <section aria-label="人物近况列表" className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-4">
          {characterCards.length === 0 ? (
            <div className="nf-card p-10 text-center text-sm text-[var(--nf-ink-muted)] col-span-full">
              还没有记录人物近况。随着章节定稿，主要人物的行踪与状态会自动汇总在这里。
            </div>
          ) : (
            characterCards.map((ch) => (
              <article
                key={ch.key}
                data-testid={`nf-notes-char-${ch.key}`}
                data-state={ch.alive ? 'alive' : 'dead'}
                className="nf-card p-5 flex flex-col gap-3"
              >
                <div className="flex items-start justify-between gap-2">
                  <div>
                    <h2 className="nf-serif text-lg font-bold text-[var(--nf-ink)] m-0">
                      {ch.name}
                    </h2>
                    {ch.identity && (
                      <p className="text-xs text-[var(--nf-ink-muted)] mt-0.5 mb-0">
                        {ch.identity}
                      </p>
                    )}
                  </div>
                  {ch.age !== undefined && (
                    <span className="rounded-full bg-[var(--nf-surface-2)] px-2.5 py-0.5 text-xs font-medium text-[var(--nf-ink-secondary)] shrink-0">
                      {ch.age}岁
                    </span>
                  )}
                </div>

                <div className="flex flex-col gap-1.5 text-sm text-[var(--nf-ink-secondary)] pt-2 border-t border-[var(--nf-border)]/70">
                  <div className="flex items-center gap-2">
                    <MapPin className="h-3.5 w-3.5 text-[var(--nf-ink-muted)] shrink-0" />
                    <span>当前所在：{ch.locationName}</span>
                  </div>
                  <div className="flex items-center gap-2">
                    <HeartPulse className="h-3.5 w-3.5 text-[var(--nf-ink-muted)] shrink-0" />
                    <span
                      className={
                        ch.alive
                          ? 'text-[var(--nf-ink-secondary)]'
                          : 'text-[var(--nf-crimson)] font-medium'
                      }
                    >
                      近况：{ch.statusText}
                    </span>
                  </div>
                </div>

                {ch.note && (
                  <p className="text-xs text-[var(--nf-ink-muted)] m-0 leading-relaxed">
                    {ch.note}
                  </p>
                )}
              </article>
            ))
          )}
        </section>
      )}

      {/* Tab 2: 未填伏笔 */}
      {!loading && activeTab === 'foreshadows' && (
        <section aria-label="未填伏笔清单" className="flex flex-col gap-4">
          <div className="flex items-center gap-2">
            {(
              [
                ['open', '待回收'],
                ['all', '全部'],
                ['done', '已回收'],
              ] as const
            ).map(([val, label]) => (
              <button
                key={val}
                type="button"
                data-testid={`nf-notes-fs-filter-${val}`}
                data-state={foreshadowFilter === val ? 'active' : 'inactive'}
                aria-label={`筛选${label}伏笔`}
                onClick={() => setForeshadowFilter(val)}
                className={`nf-btn rounded-full px-3.5 py-1 text-xs ${
                  foreshadowFilter === val ? 'nf-btn-primary' : ''
                }`}
              >
                {label}
              </button>
            ))}
          </div>

          {visibleForeshadows.length === 0 ? (
            <div className="nf-card p-10 text-center text-sm text-[var(--nf-ink-muted)]">
              当前分类下没有伏笔记录。
            </div>
          ) : (
            <div className="flex flex-col gap-3">
              {visibleForeshadows.map((fs, idx) => {
                const badge = humanizeForeshadowStatus(fs.status);
                const pillCls =
                  badge.tone === 'crimson'
                    ? 'bg-[var(--nf-crimson-soft)] text-[var(--nf-crimson)]'
                    : badge.tone === 'jade'
                      ? 'bg-[var(--nf-jade-soft)] text-[var(--nf-jade)]'
                      : badge.tone === 'accent'
                        ? 'bg-[var(--nf-accent-soft)] text-[var(--nf-accent)]'
                        : badge.tone === 'amber'
                          ? 'bg-[var(--nf-amber-soft)] text-[var(--nf-amber)]'
                          : 'bg-[var(--nf-surface-2)] text-[var(--nf-ink-muted)]';
                return (
                  <article
                    key={fs.id || idx}
                    data-testid={`nf-notes-fs-${idx}`}
                    data-state={fs.status}
                    className="nf-card p-5 flex flex-col sm:flex-row sm:items-center justify-between gap-3"
                  >
                    <div className="flex flex-col gap-1">
                      <div className="flex items-center gap-2.5 flex-wrap">
                        <span className={`rounded-full px-2.5 py-0.5 text-xs font-medium ${pillCls}`}>
                          {badge.label}
                        </span>
                        <h2 className="nf-serif text-base font-semibold text-[var(--nf-ink)] m-0">
                          {fs.title}
                        </h2>
                      </div>
                      {fs.description && (
                        <p className="text-sm text-[var(--nf-ink-secondary)] mt-1 mb-0 leading-relaxed">
                          {fs.description}
                        </p>
                      )}
                    </div>

                    <div className="flex items-center gap-3 text-xs text-[var(--nf-ink-muted)] shrink-0">
                      <Link
                        to={`/books/${encodeURIComponent(bookId)}/write/${fs.planted_chapter}`}
                        data-testid={`nf-notes-fs-jump-${idx}`}
                        aria-label={`跳回第 ${fs.planted_chapter} 章查看埋设原文`}
                        className="text-[var(--nf-accent)] hover:underline no-underline font-medium"
                      >
                        第 {fs.planted_chapter} 章埋下
                      </Link>
                      {fs.payoff_chapter ? (
                        <span>第 {fs.payoff_chapter} 章回收</span>
                      ) : fs.due_chapter ? (
                        <span>预计第 {fs.due_chapter} 章前后收回</span>
                      ) : null}
                    </div>
                  </article>
                );
              })}
            </div>
          )}
        </section>
      )}

      {/* Tab 3: 故事大方向 */}
      {!loading && activeTab === 'compass' && (
        <section
          aria-label="故事大方向编辑器"
          className="nf-card p-5 md:p-6 flex flex-col gap-4"
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <h2 className="nf-serif text-base font-semibold text-[var(--nf-ink)] m-0">
                故事大方向
              </h2>
              <p className="text-xs text-[var(--nf-ink-muted)] mt-1 mb-0">
                记录本书的核心主题、主线走向与后续想写的桥段，随时修改都会自动保存。
              </p>
            </div>
            <div className="flex items-center gap-2">
              <SaveStateBadge
                state={compassDraft.saveState}
                error={compassDraft.saveError}
                onRetry={() => void compassDraft.flushSave()}
                onDiscardRecovered={compassDraft.discardRecovered}
                testId="nf-notes-compass-save-state"
              />
              <button
                type="button"
                data-testid="nf-notes-compass-save"
                aria-label="保存故事大方向"
                onClick={() => void compassDraft.flushSave()}
                className="nf-btn nf-btn-primary rounded-full px-4 py-1.5 text-xs"
              >
                <Save className="h-3.5 w-3.5" />
                保存
              </button>
            </div>
          </div>

          <textarea
            rows={18}
            data-testid="nf-notes-compass-editor"
            aria-label="故事大方向正文编辑器"
            value={compassDraft.value}
            onChange={(e) => compassDraft.setValue(e.target.value)}
            placeholder="写下故事的核心主线、下一阶段的走向与想留给读者的悬念……"
            className="nf-input nf-serif text-[16px] leading-[1.85] w-full p-4"
          />
        </section>
      )}
    </div>
  );
};
