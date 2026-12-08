import React, { useEffect, useState } from 'react';
import { Link, useLocation, useParams } from 'react-router-dom';
import { BookOpen, PenLine, NotebookPen, Sun, Moon, Settings2 } from 'lucide-react';
import { api } from '@/api/client';
import type { BookSummary } from '@/types/api';
import { useTheme } from '@/hooks/useTheme';

interface AuthorShellProps {
  children: React.ReactNode;
}

/**
 * Surface 1 — 『作家极简模式』壳层
 * 极简顶栏：品牌 + 仅 3 个中文导航（书架 / 写作 / 备忘）+ 日夜切换 + 右上角「引擎后台」入口。
 */
export const AuthorShell: React.FC<AuthorShellProps> = ({ children }) => {
  const { theme, toggleTheme } = useTheme();
  const location = useLocation();
  const params = useParams<{ id?: string; n?: string }>();
  const [books, setBooks] = useState<BookSummary[]>([]);

  useEffect(() => {
    let active = true;
    void api
      .listBooks()
      .then((res) => {
        if (active) setBooks(res.books ?? []);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [location.pathname]);

  const activeBookId = params.id || books[0]?.id || '';
  const activeBook = books.find((b) => b.id === activeBookId);

  const isBookshelf = location.pathname === '/';
  const isWrite = location.pathname.includes('/write');
  const isNotes = location.pathname.includes('/notes');

  const writePath = activeBookId
    ? `/books/${encodeURIComponent(activeBookId)}/write`
    : '/';
  const notesPath = activeBookId
    ? `/books/${encodeURIComponent(activeBookId)}/notes`
    : '/';

  return (
    <div className="min-h-screen flex flex-col bg-[var(--nf-bg)] text-[var(--nf-ink)]">
      <header className="sticky top-0 z-30 border-b border-[var(--nf-border)]/80 bg-[var(--nf-surface)]/92 backdrop-blur">
        <div className="max-w-6xl mx-auto px-4 md:px-6 h-14 flex items-center justify-between gap-3">
          {/* Brand + Active Book Name */}
          <div className="flex items-center gap-3 min-w-0">
            <Link
              to="/"
              data-testid="nf-author-brand"
              aria-label="返回作家书架"
              className="flex items-center gap-2 no-underline text-[var(--nf-ink)] shrink-0"
            >
              <span className="h-7 w-7 rounded-lg bg-[var(--nf-accent)] text-white flex items-center justify-center font-bold text-xs tracking-tight">
                墨
              </span>
              <span className="font-semibold text-sm tracking-tight hidden sm:inline">
                Novel Factory
              </span>
            </Link>
            {activeBook && !isBookshelf && (
              <span className="text-xs text-[var(--nf-ink-muted)] truncate hidden md:inline">
                · 《{activeBook.title}》
              </span>
            )}
          </div>

          {/* ONLY 3 Plain-Chinese Navigation Tabs */}
          <nav aria-label="作家极简模式主导航" className="flex items-center gap-1 sm:gap-2">
            <Link
              to="/"
              data-testid="nf-author-nav-bookshelf"
              data-state={isBookshelf ? 'active' : 'inactive'}
              aria-label="前往书架"
              className={`inline-flex items-center gap-1.5 rounded-full px-3 py-1.5 text-sm font-medium no-underline transition-colors ${
                isBookshelf
                  ? 'bg-[var(--nf-accent-soft)] text-[var(--nf-accent)]'
                  : 'text-[var(--nf-ink-secondary)] hover:bg-[var(--nf-surface-2)] hover:text-[var(--nf-ink)]'
              }`}
            >
              <BookOpen className="h-4 w-4" />
              <span>书架</span>
            </Link>

            {activeBookId ? (
              <Link
                to={writePath}
                data-testid="nf-author-nav-write"
                data-state={isWrite ? 'active' : 'inactive'}
                aria-label="前往写作"
                className={`inline-flex items-center gap-1.5 rounded-full px-3 py-1.5 text-sm font-medium no-underline transition-colors ${
                  isWrite
                    ? 'bg-[var(--nf-accent-soft)] text-[var(--nf-accent)]'
                    : 'text-[var(--nf-ink-secondary)] hover:bg-[var(--nf-surface-2)] hover:text-[var(--nf-ink)]'
                }`}
              >
                <PenLine className="h-4 w-4" />
                <span>写作</span>
              </Link>
            ) : (
              <span
                data-testid="nf-author-nav-write"
                data-state="disabled"
                aria-disabled="true"
                className="inline-flex items-center gap-1.5 rounded-full px-3 py-1.5 text-sm font-medium text-[var(--nf-ink-muted)] opacity-50 cursor-not-allowed"
              >
                <PenLine className="h-4 w-4" />
                <span>写作</span>
              </span>
            )}

            {activeBookId ? (
              <Link
                to={notesPath}
                data-testid="nf-author-nav-notes"
                data-state={isNotes ? 'active' : 'inactive'}
                aria-label="前往故事备忘"
                className={`inline-flex items-center gap-1.5 rounded-full px-3 py-1.5 text-sm font-medium no-underline transition-colors ${
                  isNotes
                    ? 'bg-[var(--nf-accent-soft)] text-[var(--nf-accent)]'
                    : 'text-[var(--nf-ink-secondary)] hover:bg-[var(--nf-surface-2)] hover:text-[var(--nf-ink)]'
                }`}
              >
                <NotebookPen className="h-4 w-4" />
                <span>备忘</span>
              </Link>
            ) : (
              <span
                data-testid="nf-author-nav-notes"
                data-state="disabled"
                aria-disabled="true"
                className="inline-flex items-center gap-1.5 rounded-full px-3 py-1.5 text-sm font-medium text-[var(--nf-ink-muted)] opacity-50 cursor-not-allowed"
              >
                <NotebookPen className="h-4 w-4" />
                <span>备忘</span>
              </span>
            )}
          </nav>

          {/* Right: Light/Dark toggle + 1 Subtle Console Entry */}
          <div className="flex items-center gap-1.5 shrink-0">
            <button
              type="button"
              data-testid="nf-author-theme-toggle"
              data-state={theme}
              aria-label={theme === 'dark' ? '切换浅色纸感模式' : '切换夜间护眼模式'}
              onClick={toggleTheme}
              className="nf-btn nf-btn-ghost p-2 rounded-full"
            >
              {theme === 'dark' ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />}
            </button>

            <Link
              to="/console"
              data-testid="nf-author-goto-console"
              aria-label="进入引擎后台与高级控制台"
              className="inline-flex items-center gap-1 rounded-full border border-[var(--nf-border)] px-2.5 py-1 text-xs text-[var(--nf-ink-muted)] hover:text-[var(--nf-ink)] hover:bg-[var(--nf-surface-2)] no-underline transition-colors"
            >
              <Settings2 className="h-3.5 w-3.5" />
              <span className="hidden sm:inline">引擎后台</span>
            </Link>
          </div>
        </div>
      </header>

      <main className="flex-1 w-full">{children}</main>
    </div>
  );
};
