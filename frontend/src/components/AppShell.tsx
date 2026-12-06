import React, { useEffect, useState } from 'react';
import { Link, useLocation, useNavigate, useParams } from 'react-router-dom';
import {
  BookOpen,
  Compass,
  PenTool,
  Globe2,
  Zap,
  Library,
  Settings,
  Sun,
  Moon,
  Menu,
  X,
  FileCode2,
  Activity,
} from 'lucide-react';
import { api } from '@/api/client';
import type { BookSummary, HealthResponse } from '@/types/api';
import { useTheme } from '@/hooks/useTheme';

interface AppShellProps {
  children: React.ReactNode;
}

export const AppShell: React.FC<AppShellProps> = ({ children }) => {
  const { theme, toggleTheme } = useTheme();
  const location = useLocation();
  const navigate = useNavigate();
  const params = useParams<{ id?: string; n?: string }>();

  const [books, setBooks] = useState<BookSummary[]>([]);
  const [health, setHealth] = useState<HealthResponse | null>(null);
  const [mobileNavOpen, setMobileNavOpen] = useState(false);

  const activeBookId = params.id || books[0]?.id || '';
  const activeBook = books.find((b) => b.id === activeBookId);

  useEffect(() => {
    let active = true;
    void api
      .getHealth()
      .then((h) => {
        if (active) setHealth(h);
      })
      .catch(() => {
        if (active) setHealth(null);
      });
    void api
      .listBooks()
      .then((res) => {
        if (active) setBooks(res.books ?? []);
      })
      .catch(() => {
        // tolerate offline / empty backend gracefully
      });
    return () => {
      active = false;
    };
  }, [location.pathname]);

  const latestChapter = activeBook ? Math.max(1, activeBook.chapters_total || 1) : 1;

  const navItems = [
    {
      id: 'bookshelf',
      label: '书架总览',
      to: '/',
      icon: BookOpen,
      active: location.pathname === '/',
      disabled: false,
    },
    {
      id: 'planner',
      label: '滚动规划',
      to: activeBookId ? `/books/${encodeURIComponent(activeBookId)}/planner` : '/',
      icon: Compass,
      active: location.pathname.includes('/planner'),
      disabled: !activeBookId,
    },
    {
      id: 'studio',
      label: '主写作室',
      to: activeBookId
        ? `/books/${encodeURIComponent(activeBookId)}/chapters/${params.n || latestChapter}`
        : '/',
      icon: PenTool,
      active: location.pathname.includes('/chapters/'),
      disabled: !activeBookId,
    },
    {
      id: 'world',
      label: '世界模拟',
      to: activeBookId ? `/books/${encodeURIComponent(activeBookId)}/world` : '/',
      icon: Globe2,
      active: location.pathname.includes('/world'),
      disabled: !activeBookId,
    },
    {
      id: 'short',
      label: '短篇工坊',
      to: activeBookId ? `/books/${encodeURIComponent(activeBookId)}/short` : '/',
      icon: Zap,
      active: location.pathname.includes('/short'),
      disabled: !activeBookId,
    },
    {
      id: 'references',
      label: '拆书中心',
      to: '/references',
      icon: Library,
      active: location.pathname === '/references',
      disabled: false,
    },
    {
      id: 'settings',
      label: '工艺配置',
      to: '/settings',
      icon: Settings,
      active: location.pathname === '/settings',
      disabled: false,
    },
  ];

  const handleBookSwitch = (nextBookId: string) => {
    if (!nextBookId) return;
    if (location.pathname.includes('/planner')) {
      navigate(`/books/${encodeURIComponent(nextBookId)}/planner`);
    } else if (location.pathname.includes('/world')) {
      navigate(`/books/${encodeURIComponent(nextBookId)}/world`);
    } else if (location.pathname.includes('/short')) {
      navigate(`/books/${encodeURIComponent(nextBookId)}/short`);
    } else if (location.pathname.includes('/chapters/')) {
      const target = books.find((b) => b.id === nextBookId);
      const ch = Math.max(1, target?.chapters_total || 1);
      navigate(`/books/${encodeURIComponent(nextBookId)}/chapters/${ch}`);
    } else {
      navigate(`/books/${encodeURIComponent(nextBookId)}/planner`);
    }
  };

  return (
    <div className="min-h-screen flex flex-col bg-[var(--nf-bg)] text-[var(--nf-ink)]">
      {/* Top Bar */}
      <header className="sticky top-0 z-30 border-b border-[var(--nf-border)] bg-[var(--nf-surface)]/95 backdrop-blur">
        <div className="flex items-center justify-between gap-2 px-3 md:px-5 h-13">
          <div className="flex items-center gap-2.5 min-w-0">
            <button
              type="button"
              data-testid="nf-shell-mobile-menu"
              data-state={mobileNavOpen ? 'open' : 'closed'}
              aria-label="切换移动端导航菜单"
              onClick={() => setMobileNavOpen((v) => !v)}
              className="lg:hidden nf-btn nf-btn-ghost p-1.5"
            >
              {mobileNavOpen ? <X className="h-4 w-4" /> : <Menu className="h-4 w-4" />}
            </button>

            <Link
              to="/"
              data-testid="nf-shell-brand"
              aria-label="返回 Novel Factory 书架总览"
              className="flex items-center gap-2 no-underline text-[var(--nf-ink)] shrink-0"
            >
              <span className="h-7 w-7 rounded-lg bg-[var(--nf-accent)] text-white flex items-center justify-center font-bold text-xs tracking-tighter">
                NF
              </span>
              <span className="font-semibold text-sm tracking-tight hidden sm:inline">
                Novel Factory
              </span>
            </Link>

            {books.length > 0 && (
              <select
                data-testid="nf-shell-book-select"
                aria-label="切换当前活动作品"
                value={activeBookId}
                onChange={(e) => handleBookSwitch(e.target.value)}
                className="nf-input py-1 px-2 text-xs max-w-[170px] sm:max-w-[220px] truncate"
              >
                {books.map((b) => (
                  <option key={b.id} value={b.id}>
                    {b.title} ({b.chapters_total}章)
                  </option>
                ))}
              </select>
            )}
          </div>

          {/* Desktop Nav */}
          <nav
            aria-label="主导航栏"
            className="hidden lg:flex items-center gap-1 overflow-x-auto"
          >
            {navItems.map((item) => {
              const Icon = item.icon;
              if (item.disabled) {
                return (
                  <span
                    key={item.id}
                    data-testid={`nf-nav-${item.id}`}
                    data-state="disabled"
                    aria-disabled="true"
                    className="inline-flex items-center gap-1.5 rounded-md px-2.5 py-1.5 text-xs font-medium text-[var(--nf-ink-muted)] opacity-50 cursor-not-allowed"
                  >
                    <Icon className="h-3.5 w-3.5" />
                    {item.label}
                  </span>
                );
              }
              return (
                <Link
                  key={item.id}
                  to={item.to}
                  data-testid={`nf-nav-${item.id}`}
                  data-state={item.active ? 'active' : 'inactive'}
                  aria-label={`前往${item.label}`}
                  className={`inline-flex items-center gap-1.5 rounded-md px-2.5 py-1.5 text-xs font-medium no-underline transition-colors ${
                    item.active
                      ? 'bg-[var(--nf-accent-soft)] text-[var(--nf-accent)]'
                      : 'text-[var(--nf-ink-secondary)] hover:bg-[var(--nf-surface-2)] hover:text-[var(--nf-ink)]'
                  }`}
                >
                  <Icon className="h-3.5 w-3.5" />
                  {item.label}
                </Link>
              );
            })}
          </nav>

          {/* Right Controls */}
          <div className="flex items-center gap-2 shrink-0">
            <a
              href="/docs"
              target="_blank"
              rel="noreferrer"
              data-testid="nf-shell-openapi-link"
              aria-label="打开 OpenAPI 接口文档"
              className="hidden sm:inline-flex items-center gap-1 rounded-md border border-[var(--nf-border)] px-2 py-1 text-xs text-[var(--nf-ink-secondary)] hover:bg-[var(--nf-surface-2)] no-underline"
            >
              <FileCode2 className="h-3.5 w-3.5" />
              API
            </a>

            <span
              data-testid="nf-shell-health-badge"
              data-state={health?.status === 'ok' ? 'online' : 'offline'}
              aria-label={health?.status === 'ok' ? '后端引擎在线' : '后端引擎未连接'}
              className={`hidden md:inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium ${
                health?.status === 'ok'
                  ? 'bg-[var(--nf-jade-soft)] text-[var(--nf-jade)]'
                  : 'bg-[var(--nf-surface-2)] text-[var(--nf-ink-muted)]'
              }`}
            >
              <Activity className="h-3 w-3" />
              {health?.status === 'ok' ? `v${health.version}` : 'Offline'}
            </span>

            <button
              type="button"
              data-testid="nf-shell-theme-toggle"
              data-state={theme}
              aria-label={theme === 'dark' ? '切换为浅色编辑主题' : '切换为深色暗墨主题'}
              onClick={toggleTheme}
              className="nf-btn nf-btn-ghost p-1.5"
            >
              {theme === 'dark' ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />}
            </button>
          </div>
        </div>

        {/* Mobile / Tablet Drawer */}
        {mobileNavOpen && (
          <nav
            aria-label="移动端主导航"
            className="lg:hidden border-t border-[var(--nf-border)] bg-[var(--nf-surface)] px-3 py-2 grid grid-cols-2 sm:grid-cols-4 gap-1.5"
          >
            {navItems.map((item) => {
              const Icon = item.icon;
              if (item.disabled) return null;
              return (
                <Link
                  key={item.id}
                  to={item.to}
                  data-testid={`nf-mobile-nav-${item.id}`}
                  data-state={item.active ? 'active' : 'inactive'}
                  aria-label={`前往${item.label}`}
                  onClick={() => setMobileNavOpen(false)}
                  className={`inline-flex items-center gap-1.5 rounded-md px-2.5 py-2 text-xs font-medium no-underline ${
                    item.active
                      ? 'bg-[var(--nf-accent-soft)] text-[var(--nf-accent)]'
                      : 'text-[var(--nf-ink-secondary)] bg-[var(--nf-surface-2)]'
                  }`}
                >
                  <Icon className="h-3.5 w-3.5" />
                  {item.label}
                </Link>
              );
            })}
          </nav>
        )}
      </header>

      {/* Main Content */}
      <main className="flex-1 w-full">{children}</main>
    </div>
  );
};
