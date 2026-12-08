import React, { useCallback, useEffect, useState } from 'react';
import { Link, useNavigate } from 'react-router-dom';
import {
  Plus,
  Upload,
  PenTool,
  Compass,
  Globe2,
  Zap,
  Lock,
  CheckCircle2,
  FileEdit,
  Trash2,
  RefreshCw,
  X,
} from 'lucide-react';
import { api } from '@/api/client';
import type { BookKind, BookSummary, ImportChapterItem, UsageSummary } from '@/types/api';
import { TokenCostChart } from '@/components/TokenCostChart';
import { formatDateTime, formatPct, formatTokens } from '@/utils/format';

export const BookshelfPage: React.FC = () => {
  const navigate = useNavigate();
  const [books, setBooks] = useState<BookSummary[]>([]);
  const [usage, setUsage] = useState<UsageSummary | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  // Create Book Modal
  const [createOpen, setCreateOpen] = useState(false);
  const [newId, setNewId] = useState('');
  const [newTitle, setNewTitle] = useState('');
  const [newKind, setNewKind] = useState<BookKind>('long_form');
  const [newGenre, setNewGenre] = useState('historical_intrigue');
  const [newDesc, setNewDesc] = useState('');
  const [creating, setCreating] = useState(false);

  // Import Modal
  const [importOpen, setImportOpen] = useState(false);
  const [importMode, setImportMode] = useState<'local_path' | 'paste_upload'>('local_path');
  const [impBookId, setImpBookId] = useState('');
  const [impTitle, setImpTitle] = useState('');
  const [impGenre, setImpGenre] = useState('historical_intrigue');
  const [impSourceDir, setImpSourceDir] = useState('');
  const [impFrozenUpto, setImpFrozenUpto] = useState('0');
  const [impFinalizedUpto, setImpFinalizedUpto] = useState('0');
  const [impStripLinks, setImpStripLinks] = useState(true);
  const [impPastedChapters, setImpPastedChapters] = useState<ImportChapterItem[]>([]);
  const [impSingleTitle, setImpSingleTitle] = useState('第1章');
  const [impSingleContent, setImpSingleContent] = useState('');
  const [importing, setImporting] = useState(false);
  const [importReceipt, setImportReceipt] = useState<string | null>(null);

  // Guarded Delete Modal
  const [deleteTarget, setDeleteTarget] = useState<BookSummary | null>(null);
  const [deleteConfirmSlug, setDeleteConfirmSlug] = useState('');
  const [deleting, setDeleting] = useState(false);

  const loadAll = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const [booksRes, usageRes] = await Promise.all([
        api.listBooks(),
        api.getUsage().catch(() => null),
      ]);
      setBooks(booksRes.books ?? []);
      setUsage(usageRes);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!newId.trim() || !newTitle.trim()) return;
    setCreating(true);
    setError(null);
    try {
      const detail = await api.createBook({
        id: newId.trim(),
        title: newTitle.trim(),
        kind: newKind,
        genre: newGenre,
        description: newDesc.trim() || undefined,
      });
      setCreateOpen(false);
      setNewId('');
      setNewTitle('');
      setNewDesc('');
      await loadAll();
      const targetRoute =
        detail.summary.kind === 'short_story'
          ? `/console/books/${encodeURIComponent(detail.summary.id)}/short`
          : `/console/books/${encodeURIComponent(detail.summary.id)}/planner`;
      navigate(targetRoute);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setCreating(false);
    }
  };

  const handleFilesSelected = async (files: FileList | null) => {
    if (!files || files.length === 0) return;
    const loaded: ImportChapterItem[] = [];
    const sorted = Array.from(files).sort((a, b) => a.name.localeCompare(b.name, 'zh-CN'));
    for (let idx = 0; idx < sorted.length; idx++) {
      const file = sorted[idx];
      const text = await file.text();
      const match = file.name.match(/(\d+)/);
      const num = match ? Number(match[1]) : idx + 1;
      loaded.push({
        number: num,
        title: file.name.replace(/\.(md|txt)$/i, ''),
        content: text,
      });
    }
    setImpPastedChapters(loaded);
  };

  const handleImport = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!impBookId.trim() || !impTitle.trim()) return;
    setImporting(true);
    setError(null);
    setImportReceipt(null);
    try {
      const chapters =
        importMode === 'paste_upload'
          ? impPastedChapters.length > 0
            ? impPastedChapters
            : impSingleContent.trim()
              ? [{ number: 1, title: impSingleTitle.trim() || '第1章', content: impSingleContent }]
              : []
          : undefined;

      const res = await api.importBook({
        book_id: impBookId.trim(),
        title: impTitle.trim(),
        genre: impGenre,
        source_dir: importMode === 'local_path' ? impSourceDir.trim() : undefined,
        chapters,
        frozen_upto: Number(impFrozenUpto) || 0,
        finalized_upto: Number(impFinalizedUpto) || 0,
        strip_graph_links: impStripLinks,
      });
      setImportReceipt(
        `导入完成：共 ${res.imported_count} 章（冻结 ${res.frozen_count} / 定稿 ${res.finalized_count} / 草稿 ${res.draft_count}，已清理旧图谱污染注释 ${res.stripped_graph_links_count} 处）`,
      );
      await loadAll();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setImporting(false);
    }
  };

  const handleConfirmDelete = async () => {
    if (!deleteTarget || deleteConfirmSlug.trim() !== deleteTarget.id) return;
    setDeleting(true);
    setError(null);
    try {
      await api.deleteBook(deleteTarget.id);
      setDeleteTarget(null);
      setDeleteConfirmSlug('');
      await loadAll();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setDeleting(false);
    }
  };

  const bookUsageMap = new Map(
    (usage?.by_book ?? []).map((u) => [u.book_id || u.key || '', u]),
  );

  return (
    <div className="max-w-7xl mx-auto px-4 md:px-6 py-6 flex flex-col gap-6">
      {/* Header Row */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-xl md:text-2xl font-bold tracking-tight text-[var(--nf-ink)]">
            书架与创作运维总览
          </h1>
          <p className="text-xs md:text-sm text-[var(--nf-ink-secondary)] mt-1">
            世界演化模拟（Fabula）× 叙事镜头渲染（Sjuzhet）· 零丢失三层持久化工作台
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            data-testid="nf-books-refresh"
            aria-label="刷新书架和用量数据"
            onClick={() => void loadAll()}
            className="nf-btn"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? 'animate-spin' : ''}`} />
            刷新
          </button>
          <button
            type="button"
            data-testid="nf-books-import-open"
            aria-label="打开旧书无损导入向导"
            onClick={() => {
              setImportReceipt(null);
              setImportOpen(true);
            }}
            className="nf-btn"
          >
            <Upload className="h-3.5 w-3.5" />
            无损导入旧书
          </button>
          <button
            type="button"
            data-testid="nf-books-create-open"
            aria-label="创建新作品"
            onClick={() => setCreateOpen(true)}
            className="nf-btn nf-btn-primary"
          >
            <Plus className="h-3.5 w-3.5" />
            新建作品
          </button>
        </div>
      </div>

      {error && (
        <div
          role="alert"
          data-testid="nf-books-error"
          className="rounded-lg border border-[var(--nf-crimson)] bg-[var(--nf-crimson-soft)] px-4 py-3 text-sm text-[var(--nf-crimson)]"
        >
          {error}
        </div>
      )}

      {/* Multi-Book Grid */}
      <section aria-label="作品书架列表">
        {loading && books.length === 0 ? (
          <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-4">
            {[1, 2, 3].map((n) => (
              <div key={n} className="nf-card p-5 animate-pulse h-52" />
            ))}
          </div>
        ) : books.length === 0 ? (
          <div
            data-testid="nf-books-empty"
            className="nf-card p-10 text-center flex flex-col items-center gap-3"
          >
            <p className="text-base font-medium text-[var(--nf-ink)]">书架还没有作品</p>
            <p className="text-xs text-[var(--nf-ink-muted)] max-w-md">
              可以新建一部长篇世界模拟作品或高密度短篇，也可以通过无损导入器一键导入已有的 Markdown/TXT 分章目录。
            </p>
            <div className="flex items-center gap-2 mt-2">
              <button
                type="button"
                data-testid="nf-books-empty-create"
                aria-label="新建第一部作品"
                onClick={() => setCreateOpen(true)}
                className="nf-btn nf-btn-primary"
              >
                <Plus className="h-3.5 w-3.5" />
                新建作品
              </button>
              <button
                type="button"
                data-testid="nf-books-empty-import"
                aria-label="无损导入已有作品"
                onClick={() => setImportOpen(true)}
                className="nf-btn"
              >
                <Upload className="h-3.5 w-3.5" />
                无损导入
              </button>
            </div>
          </div>
        ) : (
          <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-4">
            {books.map((book) => {
              const bUsage = bookUsageMap.get(book.id);
              const nextCh = Math.max(1, book.chapters_total || 1);
              return (
                <article
                  key={book.id}
                  data-testid={`nf-book-card-${book.id}`}
                  data-state={book.kind}
                  className="nf-card p-5 flex flex-col justify-between gap-4"
                >
                  <div className="flex flex-col gap-2.5">
                    <div className="flex items-start justify-between gap-2">
                      <div className="min-w-0">
                        <div className="flex items-center gap-2 flex-wrap">
                          <h2 className="text-base font-semibold text-[var(--nf-ink)] truncate">
                            {book.title}
                          </h2>
                          <span className="rounded-full bg-[var(--nf-surface-2)] px-2 py-0.5 text-[11px] font-medium text-[var(--nf-ink-secondary)]">
                            {book.kind === 'short_story' ? '短篇' : '长篇'}
                          </span>
                        </div>
                        <p className="nf-mono text-[11px] text-[var(--nf-ink-muted)] mt-0.5">
                          {book.id} · {book.genre}
                        </p>
                      </div>
                      <button
                        type="button"
                        data-testid={`nf-book-delete-${book.id}`}
                        aria-label={`删除作品 ${book.title}`}
                        onClick={() => {
                          setDeleteTarget(book);
                          setDeleteConfirmSlug('');
                        }}
                        className="nf-btn nf-btn-ghost p-1.5 text-[var(--nf-ink-muted)] hover:text-[var(--nf-crimson)]"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    </div>

                    {/* Three-State Constitutional Counts */}
                    <div className="grid grid-cols-3 gap-2 text-center">
                      <div className="rounded-lg bg-[var(--nf-frozen-soft)] px-2 py-1.5">
                        <div className="flex items-center justify-center gap-1 text-[11px] text-[var(--nf-frozen)]">
                          <Lock className="h-3 w-3" />
                          冻结
                        </div>
                        <div className="nf-mono text-sm font-semibold text-[var(--nf-frozen)]">
                          {book.frozen_count}
                        </div>
                      </div>
                      <div className="rounded-lg bg-[var(--nf-jade-soft)] px-2 py-1.5">
                        <div className="flex items-center justify-center gap-1 text-[11px] text-[var(--nf-jade)]">
                          <CheckCircle2 className="h-3 w-3" />
                          定稿
                        </div>
                        <div className="nf-mono text-sm font-semibold text-[var(--nf-jade)]">
                          {book.finalized_count}
                        </div>
                      </div>
                      <div className="rounded-lg bg-[var(--nf-amber-soft)] px-2 py-1.5">
                        <div className="flex items-center justify-center gap-1 text-[11px] text-[var(--nf-amber)]">
                          <FileEdit className="h-3 w-3" />
                          草稿
                        </div>
                        <div className="nf-mono text-sm font-semibold text-[var(--nf-amber)]">
                          {book.draft_count}
                        </div>
                      </div>
                    </div>

                    {/* Arc & Token/Cache Meta */}
                    <div className="text-xs text-[var(--nf-ink-secondary)] flex flex-col gap-1 border-t border-[var(--nf-border)] pt-2.5">
                      <div className="flex justify-between">
                        <span className="text-[var(--nf-ink-muted)]">当前弧</span>
                        <span className="font-medium truncate max-w-[180px]">
                          {book.current_arc || '未设定'}
                        </span>
                      </div>
                      <div className="flex justify-between">
                        <span className="text-[var(--nf-ink-muted)]">总字数 / 章数</span>
                        <span className="nf-mono">
                          {(book.total_words || 0).toLocaleString()} 字 · {book.chapters_total} 章
                        </span>
                      </div>
                      <div className="flex justify-between">
                        <span className="text-[var(--nf-ink-muted)]">Token / Cache 命中</span>
                        <span className="nf-mono text-[var(--nf-jade)]">
                          {bUsage
                            ? `${formatTokens(bUsage.input_tokens + bUsage.output_tokens)} · ${formatPct(
                                bUsage.input_tokens > 0
                                  ? bUsage.cached_tokens / bUsage.input_tokens
                                  : 0,
                              )}`
                            : '0 · 0%'}
                        </span>
                      </div>
                      <div className="flex justify-between">
                        <span className="text-[var(--nf-ink-muted)]">最近更新</span>
                        <span>{formatDateTime(book.updated_at)}</span>
                      </div>
                    </div>
                  </div>

                  {/* Always-Visible Navigation Actions (Zero Hover-Only!) */}
                  <div className="grid grid-cols-2 gap-1.5 pt-2 border-t border-[var(--nf-border)]">
                    <Link
                      to={`/console/books/${encodeURIComponent(book.id)}/chapters/${nextCh}`}
                      data-testid={`nf-book-open-studio-${book.id}`}
                      aria-label={`进入 ${book.title} 主写作室`}
                      className="nf-btn nf-btn-primary text-xs no-underline"
                    >
                      <PenTool className="h-3.5 w-3.5" />
                      写作室 #{nextCh}
                    </Link>
                    <Link
                      to={`/console/books/${encodeURIComponent(book.id)}/planner`}
                      data-testid={`nf-book-open-planner-${book.id}`}
                      aria-label={`进入 ${book.title} 滚动规划台`}
                      className="nf-btn text-xs no-underline"
                    >
                      <Compass className="h-3.5 w-3.5" />
                      滚动规划
                    </Link>
                    <Link
                      to={`/console/books/${encodeURIComponent(book.id)}/world`}
                      data-testid={`nf-book-open-world-${book.id}`}
                      aria-label={`进入 ${book.title} 世界模拟视图`}
                      className="nf-btn text-xs no-underline"
                    >
                      <Globe2 className="h-3.5 w-3.5" />
                      世界时间轴
                    </Link>
                    <Link
                      to={`/console/books/${encodeURIComponent(book.id)}/short`}
                      data-testid={`nf-book-open-short-${book.id}`}
                      aria-label={`进入 ${book.title} 短篇工坊`}
                      className="nf-btn text-xs no-underline"
                    >
                      <Zap className="h-3.5 w-3.5" />
                      短篇工坊
                    </Link>
                  </div>
                </article>
              );
            })}
          </div>
        )}
      </section>

      {/* Global Token & Cache Cost Chart */}
      <TokenCostChart usage={usage} />

      {/* Create New Book Modal */}
      {createOpen && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label="新建作品对话框"
          data-testid="nf-books-create-modal"
          data-state="open"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
        >
          <div className="nf-card w-full max-w-lg p-5 shadow-xl">
            <div className="flex items-center justify-between mb-4">
              <h2 className="text-base font-semibold">新建作品</h2>
              <button
                type="button"
                data-testid="nf-books-create-close"
                aria-label="关闭新建作品对话框"
                onClick={() => setCreateOpen(false)}
                className="nf-btn nf-btn-ghost p-1"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <form onSubmit={handleCreate} className="flex flex-col gap-3">
              <label className="flex flex-col gap-1 text-xs font-medium">
                作品唯一 ID (英文 slug，用作目录名)
                <input
                  required
                  data-testid="nf-books-create-id"
                  aria-label="作品唯一标识 ID"
                  value={newId}
                  onChange={(e) => setNewId(e.target.value)}
                  placeholder="例如：my_chronicle_01"
                  className="nf-input nf-mono"
                />
              </label>
              <label className="flex flex-col gap-1 text-xs font-medium">
                作品书名
                <input
                  required
                  data-testid="nf-books-create-title"
                  aria-label="作品书名"
                  value={newTitle}
                  onChange={(e) => setNewTitle(e.target.value)}
                  placeholder="例如：大明风起"
                  className="nf-input"
                />
              </label>
              <div className="grid grid-cols-2 gap-3">
                <label className="flex flex-col gap-1 text-xs font-medium">
                  形态
                  <select
                    data-testid="nf-books-create-kind"
                    aria-label="选择作品形态"
                    value={newKind}
                    onChange={(e) => setNewKind(e.target.value as BookKind)}
                    className="nf-input"
                  >
                    <option value="long_form">长篇世界模拟 (long_form)</option>
                    <option value="short_story">独立短篇工坊 (short_story)</option>
                  </select>
                </label>
                <label className="flex flex-col gap-1 text-xs font-medium">
                  题材工艺包 (Genre)
                  <select
                    data-testid="nf-books-create-genre"
                    aria-label="选择题材工艺包"
                    value={newGenre}
                    onChange={(e) => setNewGenre(e.target.value)}
                    className="nf-input"
                  >
                    <option value="historical_intrigue">历史权谋 (historical_intrigue)</option>
                    <option value="xuanhuan">玄幻修仙 (xuanhuan)</option>
                    <option value="urban">都市现实 (urban)</option>
                    <option value="short_twist">高密度反转短篇 (short_twist)</option>
                  </select>
                </label>
              </div>
              <label className="flex flex-col gap-1 text-xs font-medium">
                一句话核心命题（可选，写入初始指南针）
                <textarea
                  rows={3}
                  data-testid="nf-books-create-desc"
                  aria-label="核心命题描述"
                  value={newDesc}
                  onChange={(e) => setNewDesc(e.target.value)}
                  placeholder="世界底色、主角处境与核心矛盾..."
                  className="nf-input"
                />
              </label>
              <div className="flex justify-end gap-2 mt-2">
                <button
                  type="button"
                  data-testid="nf-books-create-cancel"
                  aria-label="取消新建作品"
                  onClick={() => setCreateOpen(false)}
                  className="nf-btn"
                >
                  取消
                </button>
                <button
                  type="submit"
                  data-testid="nf-books-create-submit"
                  aria-label="确认创建作品"
                  disabled={creating}
                  className="nf-btn nf-btn-primary"
                >
                  {creating ? '创建中…' : '创建并进入'}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}

      {/* Lossless Import Wizard Modal */}
      {importOpen && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label="旧书无损导入向导"
          data-testid="nf-books-import-modal"
          data-state="open"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
        >
          <div className="nf-card w-full max-w-2xl p-5 shadow-xl max-h-[90vh] overflow-y-auto">
            <div className="flex items-center justify-between mb-4">
              <div>
                <h2 className="text-base font-semibold">旧书无损导入向导</h2>
                <p className="text-xs text-[var(--nf-ink-muted)]">
                  支持一键划分已发布冻结宪法章、已定稿章与草稿章，自动剥离旧反链注释
                </p>
              </div>
              <button
                type="button"
                data-testid="nf-books-import-close"
                aria-label="关闭导入向导"
                onClick={() => setImportOpen(false)}
                className="nf-btn nf-btn-ghost p-1"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="flex gap-2 mb-4">
              <button
                type="button"
                data-testid="nf-import-tab-path"
                data-state={importMode === 'local_path' ? 'active' : 'inactive'}
                aria-label="选择服务端本地路径导入模式"
                onClick={() => setImportMode('local_path')}
                className={`nf-btn text-xs ${importMode === 'local_path' ? 'nf-btn-primary' : ''}`}
              >
                服务端目录导入
              </button>
              <button
                type="button"
                data-testid="nf-import-tab-upload"
                data-state={importMode === 'paste_upload' ? 'active' : 'inactive'}
                aria-label="选择上传文件或粘贴章节导入模式"
                onClick={() => setImportMode('paste_upload')}
                className={`nf-btn text-xs ${importMode === 'paste_upload' ? 'nf-btn-primary' : ''}`}
              >
                上传文件 / 粘贴章节
              </button>
            </div>

            <form onSubmit={handleImport} className="flex flex-col gap-3">
              <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
                <label className="flex flex-col gap-1 text-xs font-medium">
                  目标书目 ID
                  <input
                    required
                    data-testid="nf-import-book-id"
                    aria-label="导入目标书目 ID"
                    value={impBookId}
                    onChange={(e) => setImpBookId(e.target.value)}
                    placeholder="book_slug"
                    className="nf-input nf-mono"
                  />
                </label>
                <label className="flex flex-col gap-1 text-xs font-medium">
                  书名
                  <input
                    required
                    data-testid="nf-import-title"
                    aria-label="导入作品书名"
                    value={impTitle}
                    onChange={(e) => setImpTitle(e.target.value)}
                    placeholder="作品标题"
                    className="nf-input"
                  />
                </label>
                <label className="flex flex-col gap-1 text-xs font-medium">
                  题材
                  <select
                    data-testid="nf-import-genre"
                    aria-label="导入作品题材"
                    value={impGenre}
                    onChange={(e) => setImpGenre(e.target.value)}
                    className="nf-input"
                  >
                    <option value="historical_intrigue">historical_intrigue</option>
                    <option value="xuanhuan">xuanhuan</option>
                    <option value="urban">urban</option>
                    <option value="short_twist">short_twist</option>
                  </select>
                </label>
              </div>

              {importMode === 'local_path' ? (
                <label className="flex flex-col gap-1 text-xs font-medium">
                  服务器只读源目录路径（不会修改源目录任何文件）
                  <input
                    required
                    data-testid="nf-import-source-dir"
                    aria-label="服务器源目录路径"
                    value={impSourceDir}
                    onChange={(e) => setImpSourceDir(e.target.value)}
                    placeholder="/data/import-staging/my-novel"
                    className="nf-input nf-mono"
                  />
                </label>
              ) : (
                <div className="flex flex-col gap-3 rounded-lg border border-[var(--nf-border)] p-3 bg-[var(--nf-surface-2)]">
                  <label className="flex flex-col gap-1 text-xs font-medium">
                    批量选择 .md / .txt 分章文件
                    <input
                      type="file"
                      multiple
                      accept=".md,.txt"
                      data-testid="nf-import-file-input"
                      aria-label="上传分章 Markdown 或文本文件"
                      onChange={(e) => void handleFilesSelected(e.target.files)}
                      className="nf-input text-xs"
                    />
                  </label>
                  {impPastedChapters.length > 0 ? (
                    <div className="text-xs text-[var(--nf-jade)] font-medium">
                      已读取 {impPastedChapters.length} 个分章文件（第{' '}
                      {impPastedChapters[0].number} 章 ~ 第{' '}
                      {impPastedChapters[impPastedChapters.length - 1].number} 章）
                    </div>
                  ) : (
                    <>
                      <div className="text-[11px] text-[var(--nf-ink-muted)]">
                        或直接粘贴单章文本：
                      </div>
                      <input
                        data-testid="nf-import-paste-title"
                        aria-label="粘贴章节标题"
                        value={impSingleTitle}
                        onChange={(e) => setImpSingleTitle(e.target.value)}
                        className="nf-input text-xs"
                        placeholder="第1章 标题"
                      />
                      <textarea
                        rows={5}
                        data-testid="nf-import-paste-content"
                        aria-label="粘贴章节正文内容"
                        value={impSingleContent}
                        onChange={(e) => setImpSingleContent(e.target.value)}
                        className="nf-input nf-serif text-xs"
                        placeholder="在此粘贴正文..."
                      />
                    </>
                  )}
                </div>
              )}

              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                <label className="flex flex-col gap-1 text-xs font-medium">
                  已发布冻结上限（1 ~ N 标为 published_frozen）
                  <input
                    type="number"
                    min={0}
                    data-testid="nf-import-frozen-upto"
                    aria-label="已发布冻结上限章号"
                    value={impFrozenUpto}
                    onChange={(e) => setImpFrozenUpto(e.target.value)}
                    className="nf-input nf-mono"
                  />
                </label>
                <label className="flex flex-col gap-1 text-xs font-medium">
                  已定稿上限（至 M 标为 finalized）
                  <input
                    type="number"
                    min={0}
                    data-testid="nf-import-finalized-upto"
                    aria-label="已定稿上限章号"
                    value={impFinalizedUpto}
                    onChange={(e) => setImpFinalizedUpto(e.target.value)}
                    className="nf-input nf-mono"
                  />
                </label>
              </div>

              <label className="inline-flex items-center gap-2 text-xs text-[var(--nf-ink-secondary)] cursor-pointer">
                <input
                  type="checkbox"
                  data-testid="nf-import-strip-links"
                  aria-label="自动剥离旧 GRAPH-LINKS 注释块"
                  checked={impStripLinks}
                  onChange={(e) => setImpStripLinks(e.target.checked)}
                />
                自动剥离历史 `&lt;!-- GRAPH-LINKS --&gt;` 污染注释，保证正文 100% 纯净
              </label>

              {importReceipt && (
                <div
                  data-testid="nf-import-receipt"
                  className="rounded-lg bg-[var(--nf-jade-soft)] border border-[var(--nf-jade)]/40 px-3 py-2 text-xs text-[var(--nf-jade)]"
                >
                  {importReceipt}
                </div>
              )}

              <div className="flex justify-end gap-2 mt-2">
                <button
                  type="button"
                  data-testid="nf-import-cancel"
                  aria-label="关闭导入向导"
                  onClick={() => setImportOpen(false)}
                  className="nf-btn"
                >
                  关闭
                </button>
                <button
                  type="submit"
                  data-testid="nf-import-submit"
                  aria-label="开始执行无损导入"
                  disabled={importing}
                  className="nf-btn nf-btn-primary"
                >
                  {importing ? '导入并建索引中…' : '执行无损导入'}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}

      {/* Guarded Delete Confirmation Modal */}
      {deleteTarget && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label="确认删除作品"
          data-testid="nf-books-delete-modal"
          data-state="open"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
        >
          <div className="nf-card w-full max-w-md p-5 shadow-xl flex flex-col gap-3">
            <h2 className="text-base font-semibold text-[var(--nf-crimson)]">
              确认删除作品《{deleteTarget.title}》
            </h2>
            <p className="text-xs text-[var(--nf-ink-secondary)]">
              此操作将永久移除该作品目录及其正文与事件日志。为防止误删，请输入作品 ID{' '}
              <code className="nf-mono font-bold text-[var(--nf-ink)]">{deleteTarget.id}</code>{' '}
              以确认：
            </p>
            <input
              data-testid="nf-books-delete-confirm-input"
              aria-label="输入作品 ID 以确认删除"
              value={deleteConfirmSlug}
              onChange={(e) => setDeleteConfirmSlug(e.target.value)}
              placeholder={deleteTarget.id}
              className="nf-input nf-mono"
            />
            <div className="flex justify-end gap-2 mt-2">
              <button
                type="button"
                data-testid="nf-books-delete-cancel"
                aria-label="取消删除作品"
                onClick={() => setDeleteTarget(null)}
                className="nf-btn"
              >
                取消
              </button>
              <button
                type="button"
                data-testid="nf-books-delete-confirm"
                aria-label="永久删除该作品"
                disabled={deleting || deleteConfirmSlug.trim() !== deleteTarget.id}
                onClick={() => void handleConfirmDelete()}
                className="nf-btn nf-btn-danger"
              >
                {deleting ? '删除中…' : '确认永久删除'}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
