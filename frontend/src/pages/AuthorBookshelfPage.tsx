import React, { useCallback, useEffect, useState } from 'react';
import { Link, useNavigate } from 'react-router-dom';
import { Plus, PenLine, BookOpen, X } from 'lucide-react';
import { api } from '@/api/client';
import type { BookKind, BookSummary } from '@/types/api';
import { formatChineseWordCount, slugifyBookTitle } from '@/utils/authorCopy';

/**
 * Surface 1 — 『作家极简模式』书架首页 (`/`)
 * 极简纸感书架：仅展示书名、作者、已发布进度与总字数，以及 1 个主按钮「继续写第 N 章」。
 * 零技术黑话、零 Token 图表、零 JSON 导入控件。
 */
export const AuthorBookshelfPage: React.FC = () => {
  const navigate = useNavigate();
  const [books, setBooks] = useState<BookSummary[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  // Calm Create New Book Modal
  const [createOpen, setCreateOpen] = useState(false);
  const [newKind, setNewKind] = useState<BookKind>('long_form');
  const [newTitle, setNewTitle] = useState('');
  const [newPremise, setNewPremise] = useState('');
  const [creating, setCreating] = useState(false);

  const loadBooks = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const res = await api.listBooks();
      setBooks(res.books ?? []);
    } catch {
      setError('暂时无法连接到写作服务，请稍后刷新页面重试。');
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadBooks();
  }, [loadBooks]);

  const handleCreateBook = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!newTitle.trim()) return;
    setCreating(true);
    setError(null);
    try {
      const id = slugifyBookTitle(newTitle.trim());
      const detail = await api.createBook({
        id,
        title: newTitle.trim(),
        kind: newKind,
        genre: newKind === 'short_story' ? 'short_twist' : 'historical_intrigue',
        description: newPremise.trim() || undefined,
      });
      setCreateOpen(false);
      setNewTitle('');
      setNewPremise('');
      if (detail.summary.kind === 'short_story') {
        navigate(`/console/books/${encodeURIComponent(detail.summary.id)}/short`);
      } else {
        navigate(`/books/${encodeURIComponent(detail.summary.id)}/write/1`);
      }
    } catch {
      setError('创建新书失败，请检查书名后重试。');
    } finally {
      setCreating(false);
    }
  };

  const computeNextChapter = (book: BookSummary): number => {
    if (book.draft_count > 0 && book.chapters_total > 0) {
      return book.chapters_total;
    }
    return Math.max(1, (book.chapters_total || 0) + 1);
  };

  return (
    <div className="max-w-5xl mx-auto px-4 md:px-6 py-10 md:py-14 flex flex-col gap-10">
      {/* Calm Header */}
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div>
          <h1 className="nf-serif text-2xl md:text-3xl font-bold tracking-tight text-[var(--nf-ink)] m-0">
            我的书架
          </h1>
          <p className="text-sm text-[var(--nf-ink-secondary)] mt-2 mb-0">
            安安静静写故事，其余交由幕后打理。
          </p>
        </div>

        <button
          type="button"
          data-testid="nf-author-new-book-open"
          aria-label="开新书"
          onClick={() => setCreateOpen(true)}
          className="nf-btn nf-btn-primary rounded-full px-5 py-2.5 text-sm"
        >
          <Plus className="h-4 w-4" />
          开新书
        </button>
      </div>

      {error && (
        <div
          role="alert"
          data-testid="nf-author-bookshelf-error"
          className="rounded-xl border border-[var(--nf-crimson)]/40 bg-[var(--nf-crimson-soft)] px-4 py-3 text-sm text-[var(--nf-crimson)]"
        >
          {error}
        </div>
      )}

      {/* Spacious Editorial Book Cards */}
      {loading && books.length === 0 ? (
        <div className="grid grid-cols-1 md:grid-cols-2 gap-6">
          {[1, 2].map((i) => (
            <div key={i} className="nf-card p-7 h-48 animate-pulse" />
          ))}
        </div>
      ) : books.length === 0 ? (
        <section
          data-testid="nf-author-bookshelf-empty"
          className="nf-card p-12 md:p-16 text-center flex flex-col items-center gap-4"
        >
          <BookOpen className="h-10 w-10 text-[var(--nf-ink-muted)] opacity-60" />
          <h2 className="nf-serif text-xl font-semibold text-[var(--nf-ink)] m-0">
            书架还空着
          </h2>
          <p className="text-sm text-[var(--nf-ink-secondary)] max-w-sm m-0 leading-relaxed">
            写下一部新故事的书名和一句话念头，就能马上开始动笔。
          </p>
          <button
            type="button"
            data-testid="nf-author-empty-create"
            aria-label="开始写第一本书"
            onClick={() => setCreateOpen(true)}
            className="nf-btn nf-btn-primary rounded-full px-6 py-2.5 text-sm mt-2"
          >
            <Plus className="h-4 w-4" />
            开新书
          </button>
        </section>
      ) : (
        <section aria-label="我的作品列表" className="grid grid-cols-1 md:grid-cols-2 gap-6">
          {books.map((book) => {
            const nextCh = computeNextChapter(book);
            const isShort = book.kind === 'short_story';
            const progressText =
              book.frozen_count > 0
                ? `已发布至第 ${book.frozen_count} 章 · 共 ${formatChineseWordCount(book.total_words)}`
                : `共 ${book.chapters_total} 章 · 共 ${formatChineseWordCount(book.total_words)}`;

            const ctaPath = isShort
              ? `/console/books/${encodeURIComponent(book.id)}/short`
              : `/books/${encodeURIComponent(book.id)}/write/${nextCh}`;

            return (
              <article
                key={book.id}
                data-testid={`nf-author-book-card-${book.id}`}
                data-state={book.kind}
                className="nf-card p-7 flex flex-col justify-between gap-7 hover:border-[var(--nf-border-strong)] transition-colors"
              >
                <div className="flex flex-col gap-2.5">
                  <div className="flex items-start justify-between gap-3">
                    <h2 className="nf-serif text-xl md:text-2xl font-bold text-[var(--nf-ink)] m-0 leading-snug">
                      {book.title}
                    </h2>
                    <span className="rounded-full bg-[var(--nf-surface-2)] px-3 py-1 text-xs text-[var(--nf-ink-secondary)] shrink-0">
                      {isShort ? '短篇' : '长篇'}
                    </span>
                  </div>

                  <p className="text-sm text-[var(--nf-ink-muted)] m-0">
                    {book.author?.trim() ? `作者：${book.author}` : '个人创作'}
                  </p>

                  <p
                    data-testid={`nf-author-book-progress-${book.id}`}
                    className="text-sm text-[var(--nf-ink-secondary)] mt-2 mb-0"
                  >
                    {progressText}
                  </p>
                </div>

                <div className="flex items-center justify-between gap-3 pt-4 border-t border-[var(--nf-border)]/70">
                  <Link
                    to={ctaPath}
                    data-testid={`nf-author-continue-${book.id}`}
                    aria-label={
                      isShort
                        ? `继续写短篇 ${book.title}`
                        : `继续写 ${book.title} 第 ${nextCh} 章`
                    }
                    className="nf-btn nf-btn-primary rounded-full px-5 py-2.5 text-sm no-underline"
                  >
                    <PenLine className="h-4 w-4" />
                    {isShort ? '继续写短篇' : `继续写第 ${nextCh} 章`}
                  </Link>

                  <Link
                    to={`/books/${encodeURIComponent(book.id)}/notes`}
                    data-testid={`nf-author-book-notes-${book.id}`}
                    aria-label={`查看 ${book.title} 的人物与故事备忘`}
                    className="nf-btn nf-btn-ghost text-sm text-[var(--nf-ink-secondary)] no-underline"
                  >
                    故事备忘
                  </Link>
                </div>
              </article>
            );
          })}
        </section>
      )}

      {/* Calm Create Book Modal */}
      {createOpen && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label="开新书"
          data-testid="nf-author-new-book-modal"
          data-state="open"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4"
        >
          <div className="nf-card w-full max-w-md p-6 shadow-xl flex flex-col gap-5">
            <div className="flex items-center justify-between">
              <h2 className="nf-serif text-lg font-bold text-[var(--nf-ink)] m-0">开一本新书</h2>
              <button
                type="button"
                data-testid="nf-author-new-book-close"
                aria-label="关闭开新书弹窗"
                onClick={() => setCreateOpen(false)}
                className="nf-btn nf-btn-ghost p-1.5 rounded-full"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <form onSubmit={handleCreateBook} className="flex flex-col gap-4">
              <div className="flex flex-col gap-1.5">
                <span className="text-xs font-medium text-[var(--nf-ink-secondary)]">
                  作品篇幅
                </span>
                <div className="grid grid-cols-2 gap-2">
                  <button
                    type="button"
                    data-testid="nf-author-new-kind-long"
                    data-state={newKind === 'long_form' ? 'active' : 'inactive'}
                    aria-label="选择长篇连载"
                    onClick={() => setNewKind('long_form')}
                    className={`nf-btn py-2.5 text-sm ${
                      newKind === 'long_form' ? 'nf-btn-primary' : ''
                    }`}
                  >
                    长篇连载
                  </button>
                  <button
                    type="button"
                    data-testid="nf-author-new-kind-short"
                    data-state={newKind === 'short_story' ? 'active' : 'inactive'}
                    aria-label="选择独立短篇"
                    onClick={() => setNewKind('short_story')}
                    className={`nf-btn py-2.5 text-sm ${
                      newKind === 'short_story' ? 'nf-btn-primary' : ''
                    }`}
                  >
                    独立短篇
                  </button>
                </div>
              </div>

              <label className="flex flex-col gap-1.5 text-xs font-medium text-[var(--nf-ink-secondary)]">
                书名
                <input
                  required
                  data-testid="nf-author-new-title"
                  aria-label="新书书名"
                  value={newTitle}
                  onChange={(e) => setNewTitle(e.target.value)}
                  placeholder="给故事起一个名字"
                  className="nf-input text-sm py-2.5"
                />
              </label>

              <label className="flex flex-col gap-1.5 text-xs font-medium text-[var(--nf-ink-secondary)]">
                一句话故事想法（选填）
                <textarea
                  rows={3}
                  data-testid="nf-author-new-premise"
                  aria-label="一句话故事想法"
                  value={newPremise}
                  onChange={(e) => setNewPremise(e.target.value)}
                  placeholder="主角是谁，开场遇到什么麻烦，你想讲一个怎样的故事……"
                  className="nf-input text-sm leading-relaxed"
                />
              </label>

              <div className="flex justify-end gap-2 pt-2">
                <button
                  type="button"
                  data-testid="nf-author-new-cancel"
                  aria-label="取消开新书"
                  onClick={() => setCreateOpen(false)}
                  className="nf-btn rounded-full px-4 py-2 text-sm"
                >
                  取消
                </button>
                <button
                  type="submit"
                  data-testid="nf-author-new-submit"
                  aria-label="创建新书并开始写作"
                  disabled={creating || !newTitle.trim()}
                  className="nf-btn nf-btn-primary rounded-full px-5 py-2 text-sm"
                >
                  {creating ? '准备书稿中…' : '创建并开写'}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}
    </div>
  );
};
