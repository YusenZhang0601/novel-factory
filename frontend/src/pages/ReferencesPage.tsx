import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Library,
  Upload,
  Sparkles,
  Link2,
  Search,
  Square,
  X,
  RefreshCw,
} from 'lucide-react';
import { api } from '@/api/client';
import { streamSsePost } from '@/api/sse';
import type { BookSummary, ReferenceDetail, ReferenceSummary } from '@/types/api';

export const ReferencesPage: React.FC = () => {
  const [references, setReferences] = useState<ReferenceSummary[]>([]);
  const [books, setBooks] = useState<BookSummary[]>([]);
  const [selectedRefId, setSelectedRefId] = useState<string>('');
  const [detail, setDetail] = useState<ReferenceDetail | null>(null);
  const [chunkSearch, setChunkSearch] = useState('');
  const [activeSubTab, setActiveSubTab] = useState<'report' | 'chunks'>('report');

  // Import Reference Modal
  const [importOpen, setImportOpen] = useState(false);
  const [refId, setRefId] = useState('');
  const [refTitle, setRefTitle] = useState('');
  const [refAuthor, setRefAuthor] = useState('');
  const [refFormat, setRefFormat] = useState<'txt' | 'md' | 'epub'>('txt');
  const [refContentText, setRefContentText] = useState('');
  const [refContentBase64, setRefContentBase64] = useState('');
  const [importing, setImporting] = useState(false);

  // SSE Analysis state
  const [analyzing, setAnalyzing] = useState(false);
  const [analyzeStage, setAnalyzeStage] = useState('');
  const [analyzeStreamText, setAnalyzeStreamText] = useState('');
  const analyzeAbortRef = useRef<AbortController | null>(null);

  // Bind to book
  const [bindBookId, setBindBookId] = useState('');
  const [binding, setBinding] = useState(false);

  const [error, setError] = useState<string | null>(null);
  const [toast, setToast] = useState<string | null>(null);

  const loadList = useCallback(async () => {
    try {
      const [refsRes, booksRes] = await Promise.all([
        api.listReferences(),
        api.listBooks().catch(() => ({ books: [] })),
      ]);
      const list = refsRes.references ?? [];
      setReferences(list);
      setBooks(booksRes.books ?? []);
      if (booksRes.books?.length && !bindBookId) {
        setBindBookId(booksRes.books[0].id);
      }
      if (list.length > 0 && !selectedRefId) {
        setSelectedRefId(list[0].id);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }, [bindBookId, selectedRefId]);

  useEffect(() => {
    void loadList();
  }, [loadList]);

  const loadDetail = useCallback(async (id: string) => {
    if (!id) {
      setDetail(null);
      return;
    }
    try {
      const d = await api.getReference(id);
      setDetail(d);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }, []);

  useEffect(() => {
    if (selectedRefId) {
      void loadDetail(selectedRefId);
    }
  }, [selectedRefId, loadDetail]);

  const handleFileChange = async (file: File | null) => {
    if (!file) return;
    const lower = file.name.toLowerCase();
    const detectedFormat: 'txt' | 'md' | 'epub' = lower.endsWith('.epub')
      ? 'epub'
      : lower.endsWith('.md')
        ? 'md'
        : 'txt';
    setRefFormat(detectedFormat);
    if (!refTitle) setRefTitle(file.name.replace(/\.(txt|md|epub)$/i, ''));
    if (!refId) {
      setRefId(
        file.name
          .replace(/\.(txt|md|epub)$/i, '')
          .toLowerCase()
          .replace(/[^a-z0-9_-]+/g, '_')
          .slice(0, 32) || `ref_${Date.now()}`,
      );
    }

    if (detectedFormat === 'epub') {
      const buf = await file.arrayBuffer();
      let binary = '';
      const bytes = new Uint8Array(buf);
      for (let i = 0; i < bytes.byteLength; i++) {
        binary += String.fromCharCode(bytes[i]);
      }
      setRefContentBase64(btoa(binary));
      setRefContentText('');
    } else {
      const txt = await file.text();
      setRefContentText(txt);
      setRefContentBase64('');
    }
  };

  const handleImportSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!refId.trim() || !refTitle.trim()) return;
    setImporting(true);
    setError(null);
    try {
      const created = await api.createReference({
        id: refId.trim(),
        title: refTitle.trim(),
        author: refAuthor.trim() || undefined,
        format: refFormat,
        content_text: refFormat === 'epub' ? undefined : refContentText,
        content_base64: refFormat === 'epub' ? refContentBase64 : undefined,
      });
      setImportOpen(false);
      setRefId('');
      setRefTitle('');
      setRefAuthor('');
      setRefContentText('');
      setRefContentBase64('');
      await loadList();
      setSelectedRefId(created.id);
      setToast(`参考书《${created.title}》导入成功，可立即启动四维拆解。`);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setImporting(false);
    }
  };

  const handleTriggerAnalyze = async () => {
    if (!selectedRefId || analyzing) return;
    setAnalyzing(true);
    setError(null);
    setToast(null);
    setAnalyzeStage('启动四维拆书流水线…');
    setAnalyzeStreamText('');

    const controller = new AbortController();
    analyzeAbortRef.current = controller;

    try {
      await streamSsePost(
        `/api/v1/references/${encodeURIComponent(selectedRefId)}/analyze`,
        {},
        {
          onEvent: (ev) => {
            try {
              const payload = JSON.parse(ev.data) as Record<string, unknown>;
              if (ev.event === 'stage' && typeof payload.stage === 'string') {
                setAnalyzeStage(payload.stage);
              } else if (ev.event === 'token' && typeof payload.text === 'string') {
                setAnalyzeStreamText((prev) => prev + payload.text);
              } else if (ev.event === 'done') {
                setAnalyzeStage('拆解完成');
                setToast(
                  `拆书完成：已提取 ${String(payload.chunks_count ?? 0)} 条可召回技法切片`,
                );
              } else if (ev.event === 'error' && typeof payload.message === 'string') {
                setError(payload.message);
              }
            } catch {
              if (ev.event === 'token') {
                setAnalyzeStreamText((prev) => prev + ev.data);
              }
            }
          },
        },
        controller.signal,
      );
      await loadDetail(selectedRefId);
      await loadList();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setAnalyzing(false);
      analyzeAbortRef.current = null;
    }
  };

  const handleBindToBook = async () => {
    if (!bindBookId || !selectedRefId) return;
    setBinding(true);
    setError(null);
    try {
      const bookDetail = await api.getBook(bindBookId);
      const existing = bookDetail.bound_references ?? [];
      const next = existing.includes(selectedRefId)
        ? existing
        : [...existing, selectedRefId];
      await api.bindReferences(bindBookId, next);
      setToast(`已将参考书 ${selectedRefId} 绑定到作品 ${bindBookId}（仅作结构技法召回，绝不污染正史）。`);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBinding(false);
    }
  };

  const filteredChunks = useMemo(() => {
    const chunks = detail?.chunks ?? [];
    if (!chunkSearch.trim()) return chunks;
    const q = chunkSearch.trim().toLowerCase();
    return chunks.filter(
      (c) =>
        (c.title || '').toLowerCase().includes(q) ||
        (c.category || '').toLowerCase().includes(q) ||
        c.content.toLowerCase().includes(q),
    );
  }, [chunkSearch, detail?.chunks]);

  return (
    <div className="max-w-7xl mx-auto px-4 md:px-6 py-5 flex flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-xl font-bold text-[var(--nf-ink)]">拆书学习中心 (Reference Library)</h1>
          <p className="text-xs text-[var(--nf-ink-muted)] mt-0.5">
            纯本地导入 TXT/MD/EPUB · 四维结构化拆解（黄金三章 / 情绪曲线 / 伏笔链 / 文风指纹）· 按需绑定 FTS5 召回
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            data-testid="nf-ref-refresh"
            aria-label="刷新参考书库列表"
            onClick={() => void loadList()}
            className="nf-btn text-xs"
          >
            <RefreshCw className="h-3.5 w-3.5" />
            刷新
          </button>
          <button
            type="button"
            data-testid="nf-ref-import-open"
            aria-label="导入新的参考作品"
            onClick={() => setImportOpen(true)}
            className="nf-btn nf-btn-primary text-xs"
          >
            <Upload className="h-3.5 w-3.5" />
            导入参考书
          </button>
        </div>
      </div>

      {error && (
        <div
          role="alert"
          data-testid="nf-ref-error"
          className="rounded-lg border border-[var(--nf-crimson)] bg-[var(--nf-crimson-soft)] px-4 py-2 text-xs text-[var(--nf-crimson)]"
        >
          {error}
        </div>
      )}
      {toast && (
        <div
          role="status"
          data-testid="nf-ref-toast"
          className="rounded-lg border border-[var(--nf-jade)] bg-[var(--nf-jade-soft)] px-4 py-2 text-xs text-[var(--nf-jade)]"
        >
          {toast}
        </div>
      )}

      <div className="grid grid-cols-1 lg:grid-cols-12 gap-5">
        {/* Left Reference List */}
        <aside className="lg:col-span-4 nf-card p-3.5 flex flex-col gap-2">
          <div className="flex items-center gap-1.5 text-xs font-semibold text-[var(--nf-ink-secondary)]">
            <Library className="h-3.5 w-3.5" />
            已入库参考作品 ({references.length})
          </div>
          {references.length === 0 ? (
            <p className="text-xs text-[var(--nf-ink-muted)] py-6 text-center">
              暂无参考书。点击右上角“导入参考书”上传 TXT/MD/EPUB。
            </p>
          ) : (
            <div className="flex flex-col gap-1.5">
              {references.map((r) => {
                const active = selectedRefId === r.id;
                return (
                  <button
                    key={r.id}
                    type="button"
                    data-testid={`nf-ref-item-${r.id}`}
                    data-state={active ? 'active' : 'inactive'}
                    aria-label={`查看参考书 ${r.title}`}
                    onClick={() => setSelectedRefId(r.id)}
                    className={`text-left rounded-lg border p-3 cursor-pointer transition-colors ${
                      active
                        ? 'border-[var(--nf-accent)] bg-[var(--nf-accent-soft)]/40'
                        : 'border-[var(--nf-border)] bg-[var(--nf-bg)] hover:bg-[var(--nf-surface-2)]'
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-xs font-semibold text-[var(--nf-ink)] truncate">
                        {r.title}
                      </span>
                      <span className="nf-mono text-[10px] uppercase rounded bg-[var(--nf-surface-2)] px-1.5 py-0.5 text-[var(--nf-ink-secondary)]">
                        {r.format}
                      </span>
                    </div>
                    <div className="text-[11px] text-[var(--nf-ink-muted)] mt-1 flex justify-between">
                      <span>{r.author || r.id}</span>
                      <span>{r.chunks_count ?? 0} 切片</span>
                    </div>
                  </button>
                );
              })}
            </div>
          )}
        </aside>

        {/* Right Detail & Analysis Panel */}
        <section className="lg:col-span-8 nf-card p-4 flex flex-col gap-4">
          {!selectedRefId ? (
            <div className="py-12 text-center text-xs text-[var(--nf-ink-muted)]">
              请从左侧选择一部参考作品，查看拆解报告、技法切片或绑定到当前创作书目。
            </div>
          ) : (
            <>
              <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--nf-border)] pb-3">
                <div>
                  <h2 className="text-base font-semibold">
                    {detail?.meta.title || selectedRefId}
                  </h2>
                  <p className="nf-mono text-[11px] text-[var(--nf-ink-muted)]">
                    {selectedRefId} · 共 {detail?.chunks?.length ?? 0} 条 FTS5 技法切片
                  </p>
                </div>

                <div className="flex flex-wrap items-center gap-2">
                  {!analyzing ? (
                    <button
                      type="button"
                      data-testid="nf-ref-analyze-btn"
                      aria-label="启动 SSE 四维结构化拆书分析"
                      onClick={() => void handleTriggerAnalyze()}
                      className="nf-btn nf-btn-primary text-xs"
                    >
                      <Sparkles className="h-3.5 w-3.5" />
                      触发 SSE 四维拆解
                    </button>
                  ) : (
                    <button
                      type="button"
                      data-testid="nf-ref-analyze-stop"
                      aria-label="停止拆书分析流"
                      onClick={() => {
                        analyzeAbortRef.current?.abort();
                        setAnalyzing(false);
                      }}
                      className="nf-btn nf-btn-danger text-xs"
                    >
                      <Square className="h-3.5 w-3.5" />
                      停止拆解
                    </button>
                  )}

                  {books.length > 0 && (
                    <div className="flex items-center gap-1.5">
                      <select
                        data-testid="nf-ref-bind-select"
                        aria-label="选择要绑定的目标作品"
                        value={bindBookId}
                        onChange={(e) => setBindBookId(e.target.value)}
                        className="nf-input py-1 text-xs"
                      >
                        {books.map((b) => (
                          <option key={b.id} value={b.id}>
                            {b.title}
                          </option>
                        ))}
                      </select>
                      <button
                        type="button"
                        data-testid="nf-ref-bind-btn"
                        aria-label="将当前参考书绑定到选中作品"
                        disabled={binding}
                        onClick={() => void handleBindToBook()}
                        className="nf-btn nf-btn-jade text-xs"
                      >
                        <Link2 className="h-3.5 w-3.5" />
                        绑定书目
                      </button>
                    </div>
                  )}
                </div>
              </div>

              {/* Live SSE Progress Banner */}
              {(analyzing || analyzeStreamText) && (
                <div
                  data-testid="nf-ref-analyze-stream"
                  className="rounded-lg border border-[var(--nf-accent)]/40 bg-[var(--nf-accent-soft)]/20 p-3 text-xs flex flex-col gap-1.5"
                >
                  <div className="font-semibold text-[var(--nf-accent)]">
                    拆书进度：{analyzeStage || '执行中'}
                  </div>
                  {analyzeStreamText && (
                    <pre className="whitespace-pre-wrap break-words text-[11px] max-h-40 overflow-y-auto m-0 text-[var(--nf-ink-secondary)]">
                      {analyzeStreamText}
                    </pre>
                  )}
                </div>
              )}

              {/* Tabs: Full Report vs Extracted Chunks */}
              <div role="tablist" aria-label="拆书结果子视图" className="flex gap-2">
                <button
                  type="button"
                  role="tab"
                  aria-selected={activeSubTab === 'report'}
                  data-testid="nf-ref-tab-report"
                  data-state={activeSubTab === 'report' ? 'active' : 'inactive'}
                  aria-label="查看拆书四维综合报告"
                  onClick={() => setActiveSubTab('report')}
                  className={`nf-btn text-xs ${activeSubTab === 'report' ? 'nf-btn-primary' : ''}`}
                >
                  四维拆解报告 (Hooks / 伏笔链 / 文风指纹)
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={activeSubTab === 'chunks'}
                  data-testid="nf-ref-tab-chunks"
                  data-state={activeSubTab === 'chunks' ? 'active' : 'inactive'}
                  aria-label="查看可召回技法切片"
                  onClick={() => setActiveSubTab('chunks')}
                  className={`nf-btn text-xs ${activeSubTab === 'chunks' ? 'nf-btn-primary' : ''}`}
                >
                  可召回技法切片 ({detail?.chunks?.length ?? 0})
                </button>
              </div>

              {activeSubTab === 'report' ? (
                <div
                  data-testid="nf-ref-report-content"
                  className="rounded-lg border border-[var(--nf-border)] bg-[var(--nf-bg)] p-4 nf-serif text-sm leading-relaxed whitespace-pre-wrap max-h-[540px] overflow-y-auto"
                >
                  {detail?.report_md?.trim()
                    ? detail.report_md
                    : '尚未生成拆解报告。点击“触发 SSE 四维拆解”提取开篇黄金三章、情绪曲线、跨章伏笔链与文风指纹。'}
                </div>
              ) : (
                <div className="flex flex-col gap-3">
                  <div className="relative">
                    <Search className="h-3.5 w-3.5 absolute left-2.5 top-2.5 text-[var(--nf-ink-muted)]" />
                    <input
                      data-testid="nf-ref-chunk-search"
                      aria-label="按关键词检索技法切片"
                      value={chunkSearch}
                      onChange={(e) => setChunkSearch(e.target.value)}
                      placeholder="搜索钩子、伏笔链、对话技法或语感切片..."
                      className="nf-input pl-8 text-xs w-full"
                    />
                  </div>
                  <div className="flex flex-col gap-2 max-h-[480px] overflow-y-auto">
                    {filteredChunks.map((c, idx) => (
                      <article
                        key={c.id || idx}
                        data-testid={`nf-ref-chunk-${idx}`}
                        className="rounded-lg border border-[var(--nf-border)] bg-[var(--nf-bg)] p-3 text-xs"
                      >
                        <div className="flex items-center justify-between gap-2 mb-1">
                          <span className="font-semibold">{c.title || c.id}</span>
                          {c.category && (
                            <span className="nf-mono rounded bg-[var(--nf-surface-2)] px-1.5 py-0.5 text-[10px]">
                              {c.category}
                            </span>
                          )}
                        </div>
                        <p className="text-[var(--nf-ink-secondary)] whitespace-pre-wrap m-0">
                          {c.content}
                        </p>
                      </article>
                    ))}
                  </div>
                </div>
              )}
            </>
          )}
        </section>
      </div>

      {/* Import Modal */}
      {importOpen && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label="导入参考作品"
          data-testid="nf-ref-import-modal"
          data-state="open"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
        >
          <div className="nf-card w-full max-w-lg p-5 shadow-xl">
            <div className="flex items-center justify-between mb-3">
              <h2 className="text-base font-semibold">导入参考作品 (TXT / MD / EPUB)</h2>
              <button
                type="button"
                data-testid="nf-ref-import-close"
                aria-label="关闭导入参考书对话框"
                onClick={() => setImportOpen(false)}
                className="nf-btn nf-btn-ghost p-1"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <form onSubmit={handleImportSubmit} className="flex flex-col gap-3">
              <label className="flex flex-col gap-1 text-xs font-medium">
                选择本地文件（纯本地解析，不联网爬虫）
                <input
                  type="file"
                  accept=".txt,.md,.epub"
                  data-testid="nf-ref-file-input"
                  aria-label="上传 TXT、MD 或 EPUB 参考书文件"
                  onChange={(e) => void handleFileChange(e.target.files?.[0] ?? null)}
                  className="nf-input text-xs"
                />
              </label>
              <div className="grid grid-cols-2 gap-3">
                <label className="flex flex-col gap-1 text-xs font-medium">
                  参考书 ID
                  <input
                    required
                    data-testid="nf-ref-id-input"
                    aria-label="参考书唯一标识 ID"
                    value={refId}
                    onChange={(e) => setRefId(e.target.value)}
                    placeholder="ref_masterpiece"
                    className="nf-input nf-mono text-xs"
                  />
                </label>
                <label className="flex flex-col gap-1 text-xs font-medium">
                  格式
                  <select
                    data-testid="nf-ref-format-select"
                    aria-label="选择参考书格式"
                    value={refFormat}
                    onChange={(e) => setRefFormat(e.target.value as 'txt' | 'md' | 'epub')}
                    className="nf-input text-xs"
                  >
                    <option value="txt">TXT</option>
                    <option value="md">Markdown</option>
                    <option value="epub">EPUB</option>
                  </select>
                </label>
              </div>
              <div className="grid grid-cols-2 gap-3">
                <label className="flex flex-col gap-1 text-xs font-medium">
                  书名
                  <input
                    required
                    data-testid="nf-ref-title-input"
                    aria-label="参考书书名"
                    value={refTitle}
                    onChange={(e) => setRefTitle(e.target.value)}
                    className="nf-input text-xs"
                  />
                </label>
                <label className="flex flex-col gap-1 text-xs font-medium">
                  作者（可选）
                  <input
                    data-testid="nf-ref-author-input"
                    aria-label="参考书作者"
                    value={refAuthor}
                    onChange={(e) => setRefAuthor(e.target.value)}
                    className="nf-input text-xs"
                  />
                </label>
              </div>
              {refFormat !== 'epub' && (
                <label className="flex flex-col gap-1 text-xs font-medium">
                  或直接粘贴样章文本
                  <textarea
                    rows={5}
                    data-testid="nf-ref-text-input"
                    aria-label="直接粘贴参考文本内容"
                    value={refContentText}
                    onChange={(e) => setRefContentText(e.target.value)}
                    placeholder="粘贴待拆解作品章节正文..."
                    className="nf-input nf-serif text-xs"
                  />
                </label>
              )}
              <div className="flex justify-end gap-2 mt-2">
                <button
                  type="button"
                  data-testid="nf-ref-import-cancel"
                  aria-label="取消导入参考书"
                  onClick={() => setImportOpen(false)}
                  className="nf-btn text-xs"
                >
                  取消
                </button>
                <button
                  type="submit"
                  data-testid="nf-ref-import-submit"
                  aria-label="确认导入参考书"
                  disabled={importing}
                  className="nf-btn nf-btn-primary text-xs"
                >
                  {importing ? '导入中…' : '导入至参考书库'}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}
    </div>
  );
};
