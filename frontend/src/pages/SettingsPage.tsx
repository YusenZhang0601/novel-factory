import React, { useCallback, useEffect, useState } from 'react';
import {
  Cpu,
  FileText,
  Wand2,
  Database,
  Save,
  RefreshCw,
  ExternalLink,
  KeyRound,
  CheckCircle2,
} from 'lucide-react';
import { api } from '@/api/client';
import type {
  BookSummary,
  GenreFile,
  HealthResponse,
  ModelsConfigResponse,
  PromptFile,
  RebuildIndexResponse,
  SkillFile,
} from '@/types/api';

const DEFAULT_OPENCODE_GO_YAML = `default_user_agent: "novel-factory/0.1"

providers:
  opencode_go:
    protocol: openai_chat
    base_url: "https://opencode.ai/inference/go/openai/v1"
    models_url: "https://opencode.ai/inference/go/v1/models"
    api_key_env: "OPENCODE_GO_API_KEY"
    user_agent: "novel-factory/0.1"
    session_header: "x-opencode-session"
    reasoning_field: "reasoning_content"
    headers: {}
    timeout_secs: 180
    max_retries: 3
    input_cost_per_1m: 0.15
    cached_input_cost_per_1m: 0.003
    output_cost_per_1m: 0.60
    pricing_per_1m:
      deepseek-v4.1-flash:
        input: 0.15
        cached_input: 0.003
        output: 0.60

roles:
  planner:
    provider: opencode_go
    model: deepseek-v4.1-flash
    reasoning_effort: "none"
    temperature: 0.6
    max_tokens: 10240
    max_chapter_tokens_budget: 60000
  writer:
    provider: opencode_go
    model: deepseek-v4.1-flash
    reasoning_effort: "none"
    temperature: 0.85
    max_tokens: 12000
    max_chapter_tokens_budget: 150000
  critic:
    provider: opencode_go
    model: deepseek-v4.1-flash
    reasoning_effort: "none"
    temperature: 0.3
    max_tokens: 10240
    max_chapter_tokens_budget: 80000
  de_ai:
    provider: opencode_go
    model: deepseek-v4.1-flash
    reasoning_effort: "none"
    temperature: 0.4
    max_tokens: 12000
    max_chapter_tokens_budget: 80000
  extractor:
    provider: opencode_go
    model: deepseek-v4.1-flash
    reasoning_effort: "none"
    temperature: 0.1
    max_tokens: 8192
    max_chapter_tokens_budget: 60000
  deconstructor:
    provider: opencode_go
    model: deepseek-v4.1-flash
    reasoning_effort: "none"
    temperature: 0.3
    max_tokens: 10240
    max_chapter_tokens_budget: 120000
  world_tick:
    provider: opencode_go
    model: deepseek-v4.1-flash
    reasoning_effort: "none"
    temperature: 0.5
    max_tokens: 8192
    max_chapter_tokens_budget: 60000
`;

type SettingsTab = 'models' | 'prompts' | 'skills' | 'system';

export const SettingsPage: React.FC = () => {
  const [activeTab, setActiveTab] = useState<SettingsTab>('models');
  const [modelsData, setModelsData] = useState<ModelsConfigResponse | null>(null);
  const [modelsYaml, setModelsYaml] = useState('');

  const [prompts, setPrompts] = useState<PromptFile[]>([]);
  const [selectedPrompt, setSelectedPrompt] = useState('');
  const [promptContent, setPromptContent] = useState('');

  const [skills, setSkills] = useState<SkillFile[]>([]);
  const [selectedSkill, setSelectedSkill] = useState('');
  const [skillContent, setSkillContent] = useState('');

  const [genres, setGenres] = useState<GenreFile[]>([]);
  const [books, setBooks] = useState<BookSummary[]>([]);
  const [health, setHealth] = useState<HealthResponse | null>(null);
  const [rebuildBookId, setRebuildBookId] = useState('');
  const [rebuildReceipt, setRebuildReceipt] = useState<RebuildIndexResponse | null>(null);
  const [rebuilding, setRebuilding] = useState(false);

  // Optional Bearer API key stored locally in browser (never sent to repo)
  const [clientApiKey, setClientApiKey] = useState(
    () => window.localStorage.getItem('nf-api-key') || '',
  );

  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [toast, setToast] = useState<string | null>(null);

  const loadAll = useCallback(async () => {
    setError(null);
    try {
      const [mRes, pRes, sRes, gRes, bRes, hRes] = await Promise.all([
        api.getModelsConfig().catch(() => null),
        api.listPrompts().catch(() => ({ prompts: [] })),
        api.listSkills().catch(() => ({ skills: [] })),
        api.listGenres().catch(() => ({ genres: [] })),
        api.listBooks().catch(() => ({ books: [] })),
        api.getHealth().catch(() => null),
      ]);
      if (mRes) {
        setModelsData(mRes);
        setModelsYaml(mRes.raw_yaml ?? '');
      }
      setPrompts(pRes.prompts ?? []);
      if (pRes.prompts?.length && !selectedPrompt) {
        setSelectedPrompt(pRes.prompts[0].name);
        setPromptContent(pRes.prompts[0].content);
      }
      setSkills(sRes.skills ?? []);
      if (sRes.skills?.length && !selectedSkill) {
        setSelectedSkill(sRes.skills[0].name);
        setSkillContent(sRes.skills[0].content);
      }
      setGenres(gRes.genres ?? []);
      setBooks(bRes.books ?? []);
      if (bRes.books?.length && !rebuildBookId) {
        setRebuildBookId(bRes.books[0].id);
      }
      setHealth(hRes);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }, [rebuildBookId, selectedPrompt, selectedSkill]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const handleSaveModels = async () => {
    setSaving(true);
    setError(null);
    setToast(null);
    try {
      const res = await api.saveModelsConfig(modelsYaml);
      setModelsData(res);
      setModelsYaml(res.raw_yaml);
      setToast('models.yaml 已热重载生效（零重启）。');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const handleSavePrompt = async () => {
    if (!selectedPrompt) return;
    setSaving(true);
    setError(null);
    setToast(null);
    try {
      await api.savePrompt(selectedPrompt, promptContent);
      setToast(`Prompt 模板 ${selectedPrompt} 已热保存。`);
      await loadAll();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const handleSaveSkill = async () => {
    if (!selectedSkill) return;
    setSaving(true);
    setError(null);
    setToast(null);
    try {
      await api.saveSkill(selectedSkill, skillContent);
      setToast(`Agent Skill ${selectedSkill}/SKILL.md 已热保存。`);
      await loadAll();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const handleRebuildIndex = async () => {
    if (!rebuildBookId) return;
    setRebuilding(true);
    setError(null);
    setRebuildReceipt(null);
    try {
      const res = await api.rebuildIndex(rebuildBookId);
      setRebuildReceipt(res);
      setToast(`索引重建完成：回放 ${res.events_replayed} 条事件，耗时 ${res.duration_ms}ms`);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setRebuilding(false);
    }
  };

  const handleSaveClientApiKey = () => {
    if (clientApiKey.trim()) {
      window.localStorage.setItem('nf-api-key', clientApiKey.trim());
    } else {
      window.localStorage.removeItem('nf-api-key');
    }
    setToast('本地浏览器 Bearer Token 已更新。');
  };

  const providers = modelsData?.parsed?.providers ?? {};
  const roles = modelsData?.parsed?.roles ?? {};
  const openCodeProvider =
    providers.opencode_go ||
    Object.entries(providers).find(([k]) => k.toLowerCase().includes('opencode'))?.[1];

  return (
    <div className="max-w-7xl mx-auto px-4 md:px-6 py-5 flex flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-xl font-bold text-[var(--nf-ink)]">
            热加载工艺与模型路由配置中心
          </h1>
          <p className="text-xs text-[var(--nf-ink-muted)] mt-0.5">
            修改 models.yaml、prompts/*.md 与 skills/*/SKILL.md 实时热加载生效，零重编译
          </p>
        </div>
        <div className="flex items-center gap-2">
          <a
            href="/docs"
            target="_blank"
            rel="noreferrer"
            data-testid="nf-settings-openapi-docs"
            aria-label="打开 OpenAPI 交互文档 /docs"
            className="nf-btn text-xs no-underline"
          >
            <ExternalLink className="h-3.5 w-3.5" />
            OpenAPI /docs
          </a>
          <a
            href="/openapi.json"
            target="_blank"
            rel="noreferrer"
            data-testid="nf-settings-openapi-json"
            aria-label="打开原始 OpenAPI JSON 描述文件"
            className="nf-btn text-xs no-underline"
          >
            /openapi.json
          </a>
        </div>
      </div>

      {error && (
        <div
          role="alert"
          data-testid="nf-settings-error"
          className="rounded-lg border border-[var(--nf-crimson)] bg-[var(--nf-crimson-soft)] px-4 py-2 text-xs text-[var(--nf-crimson)]"
        >
          {error}
        </div>
      )}
      {toast && (
        <div
          role="status"
          data-testid="nf-settings-toast"
          className="rounded-lg border border-[var(--nf-jade)] bg-[var(--nf-jade-soft)] px-4 py-2 text-xs text-[var(--nf-jade)]"
        >
          {toast}
        </div>
      )}

      {/* Tabs */}
      <div role="tablist" aria-label="配置中心子模块" className="flex flex-wrap gap-2">
        {(
          [
            ['models', '模型路由 (models.yaml)', Cpu],
            ['prompts', `提示词模板 (${prompts.length})`, FileText],
            ['skills', `Agent Skills (${skills.length})`, Wand2],
            ['system', '投影重建 & 系统体检', Database],
          ] as const
        ).map(([tabId, label, Icon]) => {
          const active = activeTab === tabId;
          return (
            <button
              key={tabId}
              type="button"
              role="tab"
              aria-selected={active}
              data-testid={`nf-settings-tab-${tabId}`}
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

      {/* Tab 1: models.yaml + OpenCode Go Helper */}
      {activeTab === 'models' && (
        <div className="grid grid-cols-1 lg:grid-cols-12 gap-5">
          <div className="lg:col-span-5 flex flex-col gap-4">
            {/* OpenCode Go Protocol Helper Card */}
            <section
              data-testid="nf-settings-opencode-helper"
              aria-label="OpenCode Go 协议与隔离头部助手卡片"
              className="nf-card p-4 flex flex-col gap-2.5"
            >
              <div className="flex items-center justify-between">
                <h2 className="text-sm font-semibold">OpenCode Go 接入配置助手</h2>
                <span className="rounded-full bg-[var(--nf-jade-soft)] text-[var(--nf-jade)] px-2 py-0.5 text-[10px] font-semibold">
                  Provider 作用域隔离
                </span>
              </div>
              <p className="text-xs text-[var(--nf-ink-secondary)] m-0">
                `session_header: x-opencode-session` 与自定义 `headers` / `user_agent` 严格限定在
                OpenCode Go Provider 作用域内，绝不泄露给 DeepSeek、Anthropic、Gemini 等其他提供商。密钥仅通过环境变量引用（如{' '}
                <code className="nf-mono">OPENCODE_GO_API_KEY</code>），严禁写入明文。
              </p>

              <div className="rounded-lg bg-[var(--nf-surface-2)] p-3 text-xs nf-mono flex flex-col gap-1">
                <div>provider: opencode_go</div>
                <div>
                  default_model:{' '}
                  <strong className="text-[var(--nf-jade)]">deepseek-v4.1-flash</strong>
                </div>
                <div>protocol: {openCodeProvider?.protocol || 'openai_chat'}</div>
                <div>
                  base_url:{' '}
                  {openCodeProvider?.base_url || 'https://opencode.ai/inference/go/openai/v1'}
                </div>
                <div>
                  models_url:{' '}
                  {openCodeProvider?.models_url || 'https://opencode.ai/inference/go/v1/models'}
                </div>
                <div>api_key_env: {openCodeProvider?.api_key_env || 'OPENCODE_GO_API_KEY'}</div>
                <div>
                  session_header:{' '}
                  <strong className="text-[var(--nf-accent)]">
                    {openCodeProvider?.session_header || 'x-opencode-session'}
                  </strong>
                </div>
                <div>user_agent: {openCodeProvider?.user_agent || 'novel-factory/0.1'}</div>
                {openCodeProvider?.headers && (
                  <div>headers: {JSON.stringify(openCodeProvider.headers)}</div>
                )}
              </div>

              <button
                type="button"
                data-testid="nf-settings-apply-default-opencode"
                aria-label="套用默认 OpenCode Go 与 deepseek-v4.1-flash 全岗位路由预设"
                onClick={() => {
                  setModelsYaml(DEFAULT_OPENCODE_GO_YAML);
                  setToast('已载入默认 OpenCode Go（deepseek-v4.1-flash）全岗位配置，点击“保存并热重载”生效。');
                }}
                className="nf-btn text-xs self-start"
              >
                载入默认预设 (opencode_go / deepseek-v4.1-flash)
              </button>
            </section>

            {/* Per-Role Routing Summary */}
            <section className="nf-card p-4 flex flex-col gap-2">
              <h2 className="text-sm font-semibold">各岗位模型路由表 (Role Routing)</h2>
              {Object.keys(roles).length === 0 ? (
                <p className="text-xs text-[var(--nf-ink-muted)]">
                  默认全部 7 个岗位（planner / writer / critic / de_ai / extractor / deconstructor / world_tick）统一路由至{' '}
                  <code className="nf-mono">opencode_go / deepseek-v4.1-flash</code>。
                </p>
              ) : (
                <table className="w-full text-xs border-collapse">
                  <thead>
                    <tr className="border-b border-[var(--nf-border)] text-left text-[var(--nf-ink-muted)]">
                      <th className="py-1.5">岗位</th>
                      <th className="py-1.5">Provider</th>
                      <th className="py-1.5">Model</th>
                    </tr>
                  </thead>
                  <tbody>
                    {Object.entries(roles).map(([roleName, cfg]) => (
                      <tr key={roleName} className="border-b border-[var(--nf-border)]/60">
                        <td className="py-1.5 font-semibold nf-mono">{roleName}</td>
                        <td className="py-1.5 nf-mono">{cfg.provider || '—'}</td>
                        <td className="py-1.5 nf-mono text-[var(--nf-accent)]">
                          {cfg.model || '—'}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
            </section>
          </div>

          <section className="lg:col-span-7 nf-card p-4 flex flex-col gap-3">
            <div className="flex items-center justify-between">
              <h2 className="text-sm font-semibold">编辑 /data/config/models.yaml</h2>
              <button
                type="button"
                data-testid="nf-settings-models-save"
                aria-label="保存并热重载 models.yaml"
                disabled={saving}
                onClick={() => void handleSaveModels()}
                className="nf-btn nf-btn-primary text-xs"
              >
                <Save className="h-3.5 w-3.5" />
                {saving ? '保存中…' : '保存并热重载'}
              </button>
            </div>
            <textarea
              rows={22}
              data-testid="nf-settings-models-editor"
              aria-label="models.yaml 实时编辑器"
              value={modelsYaml}
              onChange={(e) => setModelsYaml(e.target.value)}
              className="nf-input nf-mono text-xs leading-relaxed w-full"
            />
          </section>
        </div>
      )}

      {/* Tab 2: Prompts Editor */}
      {activeTab === 'prompts' && (
        <div className="grid grid-cols-1 lg:grid-cols-12 gap-5">
          <aside className="lg:col-span-4 nf-card p-3 flex flex-col gap-1.5">
            <div className="text-xs font-semibold text-[var(--nf-ink-secondary)] mb-1">
              prompts/*.md 模板列表
            </div>
            {prompts.map((p) => (
              <button
                key={p.name}
                type="button"
                data-testid={`nf-settings-prompt-${p.name}`}
                data-state={selectedPrompt === p.name ? 'active' : 'inactive'}
                aria-label={`编辑提示词模板 ${p.name}`}
                onClick={() => {
                  setSelectedPrompt(p.name);
                  setPromptContent(p.content);
                }}
                className={`text-left rounded-lg border px-3 py-2 text-xs cursor-pointer flex items-center justify-between ${
                  selectedPrompt === p.name
                    ? 'border-[var(--nf-accent)] bg-[var(--nf-accent-soft)]/40 font-semibold'
                    : 'border-[var(--nf-border)] bg-[var(--nf-bg)]'
                }`}
              >
                <span className="nf-mono">{p.name}</span>
                <span className="nf-mono text-[10px] text-[var(--nf-ink-muted)]">
                  {p.lines} 行
                </span>
              </button>
            ))}
          </aside>

          <section className="lg:col-span-8 nf-card p-4 flex flex-col gap-3">
            <div className="flex items-center justify-between">
              <h2 className="text-sm font-semibold nf-mono">{selectedPrompt || '选择模板'}</h2>
              <button
                type="button"
                data-testid="nf-settings-prompt-save"
                aria-label="保存当前提示词模板"
                disabled={saving || !selectedPrompt}
                onClick={() => void handleSavePrompt()}
                className="nf-btn nf-btn-primary text-xs"
              >
                <Save className="h-3.5 w-3.5" />
                热保存 Prompt
              </button>
            </div>
            <textarea
              rows={20}
              data-testid="nf-settings-prompt-editor"
              aria-label="Prompt Markdown 编辑器"
              value={promptContent}
              onChange={(e) => setPromptContent(e.target.value)}
              className="nf-input nf-mono text-xs leading-relaxed w-full"
            />
          </section>
        </div>
      )}

      {/* Tab 3: Skills Editor */}
      {activeTab === 'skills' && (
        <div className="grid grid-cols-1 lg:grid-cols-12 gap-5">
          <aside className="lg:col-span-4 nf-card p-3 flex flex-col gap-1.5">
            <div className="text-xs font-semibold text-[var(--nf-ink-secondary)] mb-1">
              skills/*/SKILL.md 工艺技能包
            </div>
            {skills.map((s) => (
              <button
                key={s.name}
                type="button"
                data-testid={`nf-settings-skill-${s.name}`}
                data-state={selectedSkill === s.name ? 'active' : 'inactive'}
                aria-label={`编辑 Agent Skill ${s.name}`}
                onClick={() => {
                  setSelectedSkill(s.name);
                  setSkillContent(s.content);
                }}
                className={`text-left rounded-lg border px-3 py-2 text-xs cursor-pointer ${
                  selectedSkill === s.name
                    ? 'border-[var(--nf-accent)] bg-[var(--nf-accent-soft)]/40 font-semibold'
                    : 'border-[var(--nf-border)] bg-[var(--nf-bg)]'
                }`}
              >
                <span className="nf-mono">{s.name}/SKILL.md</span>
              </button>
            ))}
            {genres.length > 0 && (
              <div className="mt-3 pt-2 border-t border-[var(--nf-border)] text-[11px] text-[var(--nf-ink-muted)]">
                已装载题材包 ({genres.length})：{genres.map((g) => g.name).join(', ')}
              </div>
            )}
          </aside>

          <section className="lg:col-span-8 nf-card p-4 flex flex-col gap-3">
            <div className="flex items-center justify-between">
              <h2 className="text-sm font-semibold nf-mono">
                {selectedSkill ? `${selectedSkill}/SKILL.md` : '选择 Skill'}
              </h2>
              <button
                type="button"
                data-testid="nf-settings-skill-save"
                aria-label="保存当前 Skill 文件"
                disabled={saving || !selectedSkill}
                onClick={() => void handleSaveSkill()}
                className="nf-btn nf-btn-primary text-xs"
              >
                <Save className="h-3.5 w-3.5" />
                热保存 Skill
              </button>
            </div>
            <textarea
              rows={20}
              data-testid="nf-settings-skill-editor"
              aria-label="Skill Markdown 编辑器"
              value={skillContent}
              onChange={(e) => setSkillContent(e.target.value)}
              className="nf-input nf-mono text-xs leading-relaxed w-full"
            />
          </section>
        </div>
      )}

      {/* Tab 4: System Diagnostics & Rebuild Index */}
      {activeTab === 'system' && (
        <div className="grid grid-cols-1 lg:grid-cols-2 gap-5">
          <section className="nf-card p-4 flex flex-col gap-3">
            <h2 className="text-sm font-semibold">SQLite WAL + FTS5 幂等投影一键重建</h2>
            <p className="text-xs text-[var(--nf-ink-muted)] m-0">
              从不可变原材料（`canon/` + `events.jsonl` + `manuscripts/`）100% 确定性重建 `.derived/state.db`，并校验 SHA-256 哈希。
            </p>
            <div className="flex flex-wrap items-center gap-2">
              <select
                data-testid="nf-settings-rebuild-book-select"
                aria-label="选择要重建索引的作品"
                value={rebuildBookId}
                onChange={(e) => setRebuildBookId(e.target.value)}
                className="nf-input text-xs flex-1"
              >
                {books.map((b) => (
                  <option key={b.id} value={b.id}>
                    {b.title} ({b.id})
                  </option>
                ))}
              </select>
              <button
                type="button"
                data-testid="nf-settings-rebuild-index-btn"
                aria-label="触发选中作品的 SQLite 投影索引重建"
                disabled={rebuilding || !rebuildBookId}
                onClick={() => void handleRebuildIndex()}
                className="nf-btn nf-btn-primary text-xs"
              >
                <RefreshCw className={`h-3.5 w-3.5 ${rebuilding ? 'animate-spin' : ''}`} />
                {rebuilding ? '重建中…' : 'Rebuild Index'}
              </button>
            </div>

            {rebuildReceipt && (
              <div
                data-testid="nf-settings-rebuild-receipt"
                className="rounded-lg border border-[var(--nf-jade)] bg-[var(--nf-jade-soft)] p-3 text-xs nf-mono text-[var(--nf-jade)] flex flex-col gap-1"
              >
                <div className="flex items-center gap-1.5 font-semibold">
                  <CheckCircle2 className="h-4 w-4" />
                  投影重建验真回执 ({rebuildReceipt.book_id})
                </div>
                <div>events_replayed: {rebuildReceipt.events_replayed}</div>
                <div>chapters_indexed: {rebuildReceipt.chapters_indexed}</div>
                <div>fts_docs: {rebuildReceipt.fts_docs}</div>
                <div>duration_ms: {rebuildReceipt.duration_ms}ms</div>
                <div className="break-all">db_sha256: {rebuildReceipt.db_sha256}</div>
              </div>
            )}
          </section>

          <section className="nf-card p-4 flex flex-col gap-3">
            <h2 className="text-sm font-semibold">运行环境体检 &amp; 可选 API Token</h2>
            <div className="rounded-lg bg-[var(--nf-surface-2)] p-3 text-xs nf-mono flex flex-col gap-1">
              <div>status: {health?.status ?? 'offline'}</div>
              <div>version: {health?.version ?? '—'}</div>
              <div>data_dir: {health?.data_dir ?? '—'}</div>
              <div>auth_enabled: {String(health?.auth_enabled ?? false)}</div>
              <div>books_count: {health?.books_count ?? books.length}</div>
              <div>uptime_secs: {health?.uptime_secs ?? 0}s</div>
            </div>

            <div className="border-t border-[var(--nf-border)] pt-3 flex flex-col gap-2">
              <label className="flex flex-col gap-1 text-xs font-medium">
                <span className="inline-flex items-center gap-1">
                  <KeyRound className="h-3.5 w-3.5" />
                  可选 Bearer API Key（仅当服务端启用 NOVEL_FACTORY_API_KEY 时填写）
                </span>
                <input
                  type="password"
                  data-testid="nf-settings-client-api-key"
                  aria-label="浏览器本地保存的可选 API Key"
                  value={clientApiKey}
                  onChange={(e) => setClientApiKey(e.target.value)}
                  placeholder="私网免登录模式请留空"
                  className="nf-input nf-mono text-xs"
                />
              </label>
              <button
                type="button"
                data-testid="nf-settings-client-api-key-save"
                aria-label="保存浏览器本地 API Key"
                onClick={handleSaveClientApiKey}
                className="nf-btn text-xs self-start"
              >
                保存本地 Token
              </button>
            </div>
          </section>
        </div>
      )}
    </div>
  );
};
