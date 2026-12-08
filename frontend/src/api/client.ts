import type {
  AnnotateReviseResponse,
  ArcPlan,
  BookDetail,
  BookSummary,
  BranchSet,
  CanonBundle,
  ChapterDetail,
  ChapterMeta,
  ChapterTaskKind,
  ChapterTaskState,
  ChapterWorkspaceState,
  CommitChapterResponse,
  ConceptRecord,
  ContextPack,
  CreateBookPayload,
  CruiseState,
  CutDiffResponse,
  ExtractEventsResponse,
  ForeshadowRecord,
  GenreFile,
  HealthResponse,
  ImpactReport,
  ImportBookPayload,
  ImportBookResponse,
  InlineAnnotation,
  ModelsConfigResponse,
  PlansBundle,
  PromptFile,
  QuickFinalizePayload,
  QuickFinalizeResponse,
  RebuildIndexResponse,
  ReferenceDetail,
  ReferenceSummary,
  ReviewReport,
  SceneBlueprint,
  SecretRecord,
  ShortStoryPlan,
  SkillFile,
  StartDraftTaskPayload,
  StartForecastTaskPayload,
  StartPolishTaskPayload,
  UsageSummary,
  VolumePlan,
  WorldEvent,
  WorldStateSnapshot,
  WorldTickProposal,
} from '@/types/api';
import { getAuthHeaders } from './sse';

export class ApiError extends Error {
  status: number;
  body?: unknown;

  constructor(status: number, message: string, body?: unknown) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
    this.body = body;
  }
}

async function request<T>(path: string, init: RequestInit = {}): Promise<T> {
  const headers: Record<string, string> = {
    Accept: 'application/json',
    ...getAuthHeaders(),
    ...(init.headers as Record<string, string> | undefined),
  };
  if (init.body && !headers['Content-Type']) {
    headers['Content-Type'] = 'application/json';
  }
  const res = await fetch(path, { ...init, headers });
  const text = await res.text();
  let parsed: unknown = undefined;
  if (text) {
    try {
      parsed = JSON.parse(text);
    } catch {
      parsed = text;
    }
  }
  if (!res.ok) {
    const msg =
      (typeof parsed === 'object' &&
        parsed !== null &&
        (('error' in parsed && String((parsed as { error: unknown }).error)) ||
          ('message' in parsed && String((parsed as { message: unknown }).message)))) ||
      (typeof parsed === 'string' && parsed) ||
      `${res.status} ${res.statusText}`;
    throw new ApiError(res.status, msg, parsed);
  }
  return parsed as T;
}

export const api = {
  // System & Health
  getHealth: () => request<HealthResponse>('/api/v1/health'),
  getUsage: () => request<UsageSummary>('/api/v1/usage'),

  // Books & Importer
  listBooks: () => request<{ books: BookSummary[] }>('/api/v1/books'),
  createBook: (payload: CreateBookPayload) =>
    request<BookDetail>('/api/v1/books', { method: 'POST', body: JSON.stringify(payload) }),
  getBook: (id: string) => request<BookDetail>(`/api/v1/books/${encodeURIComponent(id)}`),
  deleteBook: (id: string) =>
    request<{ deleted: boolean }>(`/api/v1/books/${encodeURIComponent(id)}`, { method: 'DELETE' }),
  importBook: (payload: ImportBookPayload) =>
    request<ImportBookResponse>('/api/v1/books/import', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  rebuildIndex: (id: string) =>
    request<RebuildIndexResponse>(`/api/v1/books/${encodeURIComponent(id)}/rebuild-index`, {
      method: 'POST',
    }),

  // Planner, Compass, Branches & WorldTick
  getPlans: (bookId: string) =>
    request<PlansBundle>(`/api/v1/books/${encodeURIComponent(bookId)}/plans`),
  saveCompass: (bookId: string, compass_md: string) =>
    request<{ saved: boolean }>(`/api/v1/books/${encodeURIComponent(bookId)}/plans/compass`, {
      method: 'PUT',
      body: JSON.stringify({ compass_md }),
    }),
  saveVolume: (bookId: string, vol: VolumePlan) =>
    request<VolumePlan>(
      `/api/v1/books/${encodeURIComponent(bookId)}/plans/volume/${encodeURIComponent(vol.id)}`,
      { method: 'PUT', body: JSON.stringify(vol) },
    ),
  saveArc: (bookId: string, arc: ArcPlan) =>
    request<ArcPlan>(
      `/api/v1/books/${encodeURIComponent(bookId)}/plans/arc/${encodeURIComponent(arc.id)}`,
      { method: 'PUT', body: JSON.stringify(arc) },
    ),
  generateArc: (
    bookId: string,
    payload: { volume_id?: string; focus?: string; num_chapters?: number },
  ) =>
    request<ArcPlan>(`/api/v1/books/${encodeURIComponent(bookId)}/plans/arc/generate`, {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  getBlueprint: (bookId: string, n: number) =>
    request<SceneBlueprint>(
      `/api/v1/books/${encodeURIComponent(bookId)}/chapters/${n}/blueprint`,
    ),
  saveBlueprint: (bookId: string, n: number, blueprint: SceneBlueprint) =>
    request<SceneBlueprint>(
      `/api/v1/books/${encodeURIComponent(bookId)}/chapters/${n}/blueprint`,
      { method: 'PUT', body: JSON.stringify(blueprint) },
    ),
  forecastBranches: (
    bookId: string,
    payload: { chapter_index: number; num_options?: number; prompt_hint?: string },
  ) =>
    request<BranchSet>(`/api/v1/books/${encodeURIComponent(bookId)}/branches/forecast`, {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  selectBranch: (bookId: string, branchSetId: string, option_id: string) =>
    request<{ selected_option_id: string; blueprint: SceneBlueprint }>(
      `/api/v1/books/${encodeURIComponent(bookId)}/branches/${encodeURIComponent(branchSetId)}/select`,
      { method: 'POST', body: JSON.stringify({ option_id }) },
    ),
  triggerWorldTick: (
    bookId: string,
    payload: {
      from_world_time: number;
      to_world_time: number;
      focus_factions?: string[];
      trigger_reason?: string;
    },
  ) =>
    request<WorldTickProposal>(`/api/v1/books/${encodeURIComponent(bookId)}/world-tick`, {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  approveWorldTick: (bookId: string, tickId: string, event_ids?: string[]) =>
    request<{ committed_count: number; events: WorldEvent[] }>(
      `/api/v1/books/${encodeURIComponent(bookId)}/world-tick/${encodeURIComponent(tickId)}/approve`,
      { method: 'POST', body: JSON.stringify({ event_ids }) },
    ),

  // Chapter Studio & Auto Cruise
  listChapters: (bookId: string) =>
    request<{ chapters: ChapterMeta[] }>(`/api/v1/books/${encodeURIComponent(bookId)}/chapters`),
  getChapter: (bookId: string, n: number) =>
    request<ChapterDetail>(`/api/v1/books/${encodeURIComponent(bookId)}/chapters/${n}`),
  saveChapter: (
    bookId: string,
    n: number,
    payload: { title?: string; content: string; world_time?: number; pov?: string; strand?: string },
  ) =>
    request<ChapterMeta>(`/api/v1/books/${encodeURIComponent(bookId)}/chapters/${n}`, {
      method: 'PUT',
      body: JSON.stringify(payload),
    }),
  reopenChapter: (bookId: string, n: number, acknowledge_impact = true) =>
    request<{ reopened: boolean; impact: ImpactReport }>(
      `/api/v1/books/${encodeURIComponent(bookId)}/chapters/${n}/reopen`,
      { method: 'POST', body: JSON.stringify({ acknowledge_impact }) },
    ),
  getContextPack: (
    bookId: string,
    n: number,
    opts?: { excludeRecalls?: string[]; excludeRefs?: string[] },
  ) => {
    const params = new URLSearchParams();
    if (opts?.excludeRecalls?.length) {
      params.set('exclude_recalls', opts.excludeRecalls.join(','));
    }
    if (opts?.excludeRefs?.length) {
      params.set('exclude_refs', opts.excludeRefs.join(','));
    }
    const qs = params.toString() ? `?${params.toString()}` : '';
    return request<ContextPack>(
      `/api/v1/books/${encodeURIComponent(bookId)}/chapters/${n}/context-pack${qs}`,
    );
  },
  reviewChapter: (
    bookId: string,
    n: number,
    payload: {
      run_llm_critic?: boolean;
      run_reader_sim?: boolean;
      ack_advisory_codes?: string[];
      proposed_events?: WorldEvent[];
    },
  ) =>
    request<ReviewReport>(`/api/v1/books/${encodeURIComponent(bookId)}/chapters/${n}/review`, {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  cutDiffChapter: (bookId: string, n: number, target_cut_words = 400) =>
    request<CutDiffResponse>(
      `/api/v1/books/${encodeURIComponent(bookId)}/chapters/${n}/cut-diff`,
      { method: 'POST', body: JSON.stringify({ target_cut_words }) },
    ),
  annotateReviseChapter: (bookId: string, n: number, annotations: InlineAnnotation[]) =>
    request<AnnotateReviseResponse>(
      `/api/v1/books/${encodeURIComponent(bookId)}/chapters/${n}/annotate-revise`,
      { method: 'POST', body: JSON.stringify({ annotations }) },
    ),
  extractEvents: (bookId: string, n: number) =>
    request<ExtractEventsResponse>(
      `/api/v1/books/${encodeURIComponent(bookId)}/chapters/${n}/extract-events`,
      { method: 'POST', body: JSON.stringify({}) },
    ),
  commitChapter: (
    bookId: string,
    n: number,
    payload: {
      events: WorldEvent[];
      finalize?: boolean;
      ack_advisory_codes?: string[];
      summary?: string;
    },
  ) =>
    request<CommitChapterResponse>(
      `/api/v1/books/${encodeURIComponent(bookId)}/chapters/${n}/commit`,
      { method: 'POST', body: JSON.stringify(payload) },
    ),
  quickFinalizeChapter: (bookId: string, n: number, payload: QuickFinalizePayload = {}) =>
    request<QuickFinalizeResponse>(
      `/api/v1/books/${encodeURIComponent(bookId)}/chapters/${n}/quick-finalize`,
      { method: 'POST', body: JSON.stringify(payload) },
    ),

  // Server-Side Persistent Chapter Tasks (v0.2.1 Cross-Route Zero-Loss Async)
  getChapterWorkspaceState: (bookId: string, n: number) =>
    request<ChapterWorkspaceState>(
      `/api/v1/books/${encodeURIComponent(bookId)}/chapters/${n}/workspace-state`,
    ),
  startForecastTask: (bookId: string, n: number, payload: StartForecastTaskPayload = {}) =>
    request<ChapterTaskState>(
      `/api/v1/books/${encodeURIComponent(bookId)}/chapters/${n}/tasks/forecast`,
      { method: 'POST', body: JSON.stringify(payload) },
    ),
  startDraftTask: (bookId: string, n: number, payload: StartDraftTaskPayload = {}) =>
    request<ChapterTaskState>(
      `/api/v1/books/${encodeURIComponent(bookId)}/chapters/${n}/tasks/draft`,
      { method: 'POST', body: JSON.stringify(payload) },
    ),
  startPolishTask: (bookId: string, n: number, payload: StartPolishTaskPayload) =>
    request<ChapterTaskState>(
      `/api/v1/books/${encodeURIComponent(bookId)}/chapters/${n}/tasks/polish`,
      { method: 'POST', body: JSON.stringify(payload) },
    ),
  startFinalizeTask: (bookId: string, n: number, payload: QuickFinalizePayload = {}) =>
    request<ChapterTaskState>(
      `/api/v1/books/${encodeURIComponent(bookId)}/chapters/${n}/tasks/finalize`,
      { method: 'POST', body: JSON.stringify(payload) },
    ),
  cancelChapterTask: (bookId: string, n: number, kind: ChapterTaskKind) =>
    request<ChapterTaskState>(
      `/api/v1/books/${encodeURIComponent(bookId)}/chapters/${n}/tasks/${encodeURIComponent(kind)}/cancel`,
      { method: 'POST', body: JSON.stringify({}) },
    ),
  dismissChapterTask: (bookId: string, n: number, kind: ChapterTaskKind) =>
    request<{ dismissed: boolean }>(
      `/api/v1/books/${encodeURIComponent(bookId)}/chapters/${n}/tasks/${encodeURIComponent(kind)}/dismiss`,
      { method: 'POST', body: JSON.stringify({}) },
    ),

  // Auto Cruise
  startCruise: (
    bookId: string,
    payload: {
      start_chapter: number;
      end_chapter: number;
      max_tokens_per_chapter?: number;
      auto_finalize?: boolean;
      max_retries?: number;
    },
  ) =>
    request<CruiseState>(`/api/v1/books/${encodeURIComponent(bookId)}/cruise/start`, {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  getCruiseStatus: (bookId: string) =>
    request<CruiseState>(`/api/v1/books/${encodeURIComponent(bookId)}/cruise/status`),
  pauseCruise: (bookId: string) =>
    request<CruiseState>(`/api/v1/books/${encodeURIComponent(bookId)}/cruise/pause`, {
      method: 'POST',
    }),
  resumeCruise: (bookId: string) =>
    request<CruiseState>(`/api/v1/books/${encodeURIComponent(bookId)}/cruise/resume`, {
      method: 'POST',
    }),
  stopCruise: (bookId: string) =>
    request<CruiseState>(`/api/v1/books/${encodeURIComponent(bookId)}/cruise/stop`, {
      method: 'POST',
    }),
  steerCruise: (bookId: string, instruction: string) =>
    request<{ accepted: boolean; impact_note: string; state: CruiseState }>(
      `/api/v1/books/${encodeURIComponent(bookId)}/cruise/steer`,
      { method: 'POST', body: JSON.stringify({ instruction }) },
    ),

  // World Engine & Canon CRUD
  getCanon: (bookId: string) =>
    request<CanonBundle>(`/api/v1/books/${encodeURIComponent(bookId)}/canon`),
  saveWorldLaws: (bookId: string, payload: unknown) =>
    request<unknown>(`/api/v1/books/${encodeURIComponent(bookId)}/canon/world-laws`, {
      method: 'PUT',
      body: JSON.stringify(payload),
    }),
  saveLocations: (bookId: string, payload: unknown) =>
    request<unknown>(`/api/v1/books/${encodeURIComponent(bookId)}/canon/locations`, {
      method: 'PUT',
      body: JSON.stringify(payload),
    }),
  saveStyleBible: (bookId: string, style_bible_md: string) =>
    request<unknown>(`/api/v1/books/${encodeURIComponent(bookId)}/canon/style-bible`, {
      method: 'PUT',
      body: JSON.stringify({ style_bible_md }),
    }),
  saveFaction: (bookId: string, fid: string, payload: unknown) =>
    request<unknown>(
      `/api/v1/books/${encodeURIComponent(bookId)}/canon/factions/${encodeURIComponent(fid)}`,
      { method: 'PUT', body: JSON.stringify(payload) },
    ),
  saveCharacter: (bookId: string, cid: string, payload: unknown) =>
    request<unknown>(
      `/api/v1/books/${encodeURIComponent(bookId)}/canon/characters/${encodeURIComponent(cid)}`,
      { method: 'PUT', body: JSON.stringify(payload) },
    ),
  getWorldState: (bookId: string, query: { chapter?: number; world_time?: number }) => {
    const params = new URLSearchParams();
    if (query.chapter !== undefined) params.set('chapter', String(query.chapter));
    if (query.world_time !== undefined) params.set('world_time', String(query.world_time));
    return request<WorldStateSnapshot>(
      `/api/v1/books/${encodeURIComponent(bookId)}/state?${params.toString()}`,
    );
  },
  getSecrets: (bookId: string, query: { chapter?: number; world_time?: number }) => {
    const params = new URLSearchParams();
    if (query.chapter !== undefined) params.set('chapter', String(query.chapter));
    if (query.world_time !== undefined) params.set('world_time', String(query.world_time));
    return request<{ secrets: SecretRecord[] }>(
      `/api/v1/books/${encodeURIComponent(bookId)}/secrets?${params.toString()}`,
    );
  },
  getForeshadows: (bookId: string) =>
    request<{ foreshadows: ForeshadowRecord[] }>(
      `/api/v1/books/${encodeURIComponent(bookId)}/foreshadows`,
    ),
  getConcepts: (bookId: string, query: { chapter?: number; world_time?: number }) => {
    const params = new URLSearchParams();
    if (query.chapter !== undefined) params.set('chapter', String(query.chapter));
    if (query.world_time !== undefined) params.set('world_time', String(query.world_time));
    return request<{ concepts: ConceptRecord[] }>(
      `/api/v1/books/${encodeURIComponent(bookId)}/concepts?${params.toString()}`,
    );
  },
  getImpact: (bookId: string, chapter: number) =>
    request<ImpactReport>(
      `/api/v1/books/${encodeURIComponent(bookId)}/impact?chapter=${chapter}`,
    ),
  getEvents: (bookId: string, opts?: { chapter?: number; limit?: number }) => {
    const params = new URLSearchParams();
    if (opts?.chapter !== undefined) params.set('chapter', String(opts.chapter));
    if (opts?.limit !== undefined) params.set('limit', String(opts.limit));
    const qs = params.toString() ? `?${params.toString()}` : '';
    return request<{ events: WorldEvent[] }>(
      `/api/v1/books/${encodeURIComponent(bookId)}/events${qs}`,
    );
  },

  // Short-Story Workshop
  getShortPlan: (bookId: string) =>
    request<ShortStoryPlan>(`/api/v1/books/${encodeURIComponent(bookId)}/short`),
  saveShortPlan: (bookId: string, plan: ShortStoryPlan) =>
    request<ShortStoryPlan>(`/api/v1/books/${encodeURIComponent(bookId)}/short`, {
      method: 'PUT',
      body: JSON.stringify(plan),
    }),
  polishShort: (bookId: string) =>
    request<{ revised: string; hunks: CutDiffResponse['hunks']; blurb_pack: string; usage?: unknown }>(
      `/api/v1/books/${encodeURIComponent(bookId)}/short/polish`,
      { method: 'POST', body: JSON.stringify({}) },
    ),
  promoteShort: (bookId: string, payload: { new_book_id: string; title: string }) =>
    request<BookDetail>(`/api/v1/books/${encodeURIComponent(bookId)}/short/promote`, {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  // Book Deconstructor & Reference Library
  listReferences: () => request<{ references: ReferenceSummary[] }>('/api/v1/references'),
  createReference: (payload: {
    id: string;
    title: string;
    author?: string;
    format: 'txt' | 'md' | 'epub';
    content_text?: string;
    content_base64?: string;
  }) =>
    request<ReferenceSummary>('/api/v1/references', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  getReference: (refId: string) =>
    request<ReferenceDetail>(`/api/v1/references/${encodeURIComponent(refId)}`),
  bindReferences: (bookId: string, ref_ids: string[]) =>
    request<{ bound_references: string[] }>(
      `/api/v1/books/${encodeURIComponent(bookId)}/references/bind`,
      { method: 'POST', body: JSON.stringify({ ref_ids }) },
    ),

  // Hot-Reload Config
  getModelsConfig: () => request<ModelsConfigResponse>('/api/v1/config/models'),
  saveModelsConfig: (raw_yaml: string) =>
    request<ModelsConfigResponse>('/api/v1/config/models', {
      method: 'PUT',
      body: JSON.stringify({ raw_yaml }),
    }),
  listPrompts: () => request<{ prompts: PromptFile[] }>('/api/v1/config/prompts'),
  savePrompt: (name: string, content: string) =>
    request<{ content: string }>(`/api/v1/config/prompts/${encodeURIComponent(name)}`, {
      method: 'PUT',
      body: JSON.stringify({ content }),
    }),
  listSkills: () => request<{ skills: SkillFile[] }>('/api/v1/config/skills'),
  saveSkill: (name: string, content: string) =>
    request<{ content: string }>(`/api/v1/config/skills/${encodeURIComponent(name)}`, {
      method: 'PUT',
      body: JSON.stringify({ content }),
    }),
  listGenres: () => request<{ genres: GenreFile[] }>('/api/v1/config/genres'),
  saveGenre: (name: string, content: string) =>
    request<{ content: string }>(`/api/v1/config/genres/${encodeURIComponent(name)}`, {
      method: 'PUT',
      body: JSON.stringify({ content }),
    }),

  // Export URL helper
  getExportUrl: (bookId: string, format: 'md' | 'txt' | 'epub', from = 1, to = 9999) =>
    `/api/v1/books/${encodeURIComponent(bookId)}/export?format=${format}&from=${from}&to=${to}`,
};
