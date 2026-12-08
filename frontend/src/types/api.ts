// Locked /api/v1/* TypeScript contract — 1:1 aligned with backend/src/models/*.rs

export type BookKind = 'long_form' | 'short_story';
export type ChapterStatus = 'draft' | 'finalized' | 'published_frozen';
export type NarrativeMode = 'chronological' | 'flashback' | 'intercut' | 'parallel';
export type StrandType = 'quest' | 'fire' | 'constellation';
export type SceneOutcome = 'yes_but' | 'no_and' | 'no_but' | 'yes_and';
export type CruiseStatusType = 'idle' | 'running' | 'paused' | 'stopped' | 'completed' | 'error';

export interface HealthResponse {
  status: string;
  version: string;
  data_dir: string;
  auth_enabled: boolean;
  books_count: number;
  uptime_secs: number;
}

export interface UsageMetrics {
  provider: string;
  model: string;
  role: string;
  input_tokens: number;
  cached_tokens: number;
  output_tokens: number;
  latency_ms: number;
  cost_usd: number;
}

export interface UsageBreakdownItem {
  key?: string;
  role?: string;
  book_id?: string;
  provider?: string;
  model?: string;
  input_tokens: number;
  cached_tokens: number;
  output_tokens: number;
  cache_hit_rate?: number;
  cost_usd: number;
  runs_count?: number;
}

export interface RunRecord {
  run_id: string;
  book_id?: string;
  chapter_index?: number;
  step: string;
  created_at: string;
  usage: UsageMetrics;
  status?: string;
}

export interface UsageSummary {
  total_input_tokens: number;
  total_cached_tokens: number;
  total_output_tokens: number;
  cache_hit_rate: number;
  total_cost_usd: number;
  by_role: UsageBreakdownItem[];
  by_book: UsageBreakdownItem[];
  recent_runs: RunRecord[];
}

export interface BookSummary {
  id: string;
  title: string;
  kind: BookKind;
  genre: string;
  author: string;
  chapters_total: number;
  frozen_count: number;
  finalized_count: number;
  draft_count: number;
  current_arc: string;
  total_words: number;
  updated_at: string;
}

export interface ChapterMeta {
  chapter_index: number;
  title: string;
  status: ChapterStatus;
  world_time: number;
  pov: string;
  strand: string;
  word_count: number;
  sha256: string;
  updated_at: string;
  published_platform?: string;
  published_at?: string;
}

export interface BookDetail {
  summary: BookSummary;
  book_toml: Record<string, unknown>;
  compass_md: string;
  chapters: ChapterMeta[];
  bound_references: string[];
}

export interface CreateBookPayload {
  id: string;
  title: string;
  kind: BookKind;
  genre: string;
  description?: string;
  config?: Record<string, unknown>;
}

export interface ImportChapterItem {
  number: number;
  title: string;
  content: string;
  status?: ChapterStatus;
}

export interface ImportBookPayload {
  book_id: string;
  title: string;
  genre?: string;
  source_dir?: string;
  chapters?: ImportChapterItem[];
  frozen_upto?: number;
  finalized_upto?: number;
  strip_graph_links?: boolean;
}

export interface ImportBookResponse {
  book_id: string;
  imported_count: number;
  frozen_count: number;
  finalized_count: number;
  draft_count: number;
  stripped_graph_links_count: number;
}

export interface RebuildIndexResponse {
  book_id: string;
  events_replayed: number;
  chapters_indexed: number;
  fts_docs: number;
  duration_ms: number;
  db_sha256: string;
}

export interface VolumePlan {
  id: string;
  title: string;
  summary: string;
  start_chapter?: number;
  end_chapter?: number;
  milestones?: string[];
  status?: string;
}

export interface ArcPlan {
  id: string;
  volume_id: string;
  title: string;
  summary: string;
  start_chapter?: number;
  end_chapter?: number;
  goals?: string[];
  status?: string;
}

export interface SceneItem {
  title: string;
  summary: string;
  outcome: SceneOutcome;
  in_scene_ratio: number;
}

export interface SceneBlueprint {
  chapter_index: number;
  title: string;
  world_time: number;
  world_time_label: string;
  narrative_mode: NarrativeMode;
  pov: string;
  strand: StrandType;
  target_words: number;
  location_id: string;
  cast: string[];
  scenes: SceneItem[];
  opening_hook: string;
  closing_hook: string;
  hook_type: string;
  active_foreshadow_ids: string[];
  forbidden_disclosures: string[];
  notes: string;
}

export interface BranchOption {
  id: string;
  title: string;
  summary: string;
  character_cost: string;
  tension_score: number;
  foreshadow_impact: string;
  opening_hook?: string;
  closing_hook?: string;
  blueprint_draft?: SceneBlueprint;
}

export interface BranchSet {
  id: string;
  chapter_index: number;
  base_event_count: number;
  stale: boolean;
  selected_option_id?: string;
  created_at?: string;
  options: BranchOption[];
}

export interface WorldEvent {
  id: string;
  event_type: string;
  chapter_index: number;
  world_time: number;
  created_at?: string;
  summary?: string;
  payload: Record<string, unknown>;
  source_quote?: string | null;
}

export interface WorldTickProposal {
  id: string;
  from_world_time: number;
  to_world_time: number;
  status: 'pending' | 'approved' | 'rejected';
  created_at?: string;
  reasoning?: string;
  proposed_events: WorldEvent[];
}

export interface PlansBundle {
  compass_md: string;
  volumes: VolumePlan[];
  arcs: ArcPlan[];
  blueprints: SceneBlueprint[];
  branches: BranchSet[];
  world_ticks: WorldTickProposal[];
}

export interface ContextSection {
  id: string;
  group: 'immutable_prefix' | 'dynamic_suffix';
  title: string;
  source_type: string;
  content: string;
  tokens: number;
  toggleable: boolean;
  excluded: boolean;
}

export interface ContextPack {
  prefix_hash: string;
  estimated_input_tokens: number;
  estimated_prefix_tokens: number;
  estimated_cache_hit_pct: number;
  sections: ContextSection[];
}

export interface DiagnosticIssue {
  code: string;
  solver: string;
  severity: 'blocking' | 'advisory';
  message: string;
  line?: number;
  excerpt?: string;
  suggestion?: string;
  acknowledged?: boolean;
}

export interface SepiaPassFinding {
  line?: number;
  quote?: string;
  issue: string;
  suggestion?: string;
}

export interface SepiaPassResult {
  pass_name: string;
  summary: string;
  findings: SepiaPassFinding[];
}

export interface ReaderReaction {
  persona: string;
  score: number;
  comment: string;
  drop_risk?: string;
}

export interface SolverSummary {
  word_count: number;
  sentence_length_stddev: number;
  ai_cliche_hits: number;
  blocking_count: number;
  advisory_count: number;
  elapsed_ms: number;
}

export interface ReviewReport {
  passed_blocking: boolean;
  blocking: DiagnosticIssue[];
  advisory: DiagnosticIssue[];
  solver_summary: SolverSummary;
  sepia_passes?: SepiaPassResult[];
  reader_reactions?: ReaderReaction[];
  usage?: UsageMetrics;
}

export interface DiffHunk {
  id: string;
  start_line: number;
  end_line: number;
  original_text: string;
  revised_text: string;
  reason: string;
}

export interface CutDiffResponse {
  run_id: string;
  original: string;
  revised: string;
  hunks: DiffHunk[];
  total_words_cut: number;
  usage?: UsageMetrics;
}

export interface InlineAnnotation {
  id: string;
  start_offset: number;
  end_offset: number;
  selected_text: string;
  comment: string;
}

export interface AnnotateReviseResponse {
  run_id: string;
  original: string;
  revised: string;
  hunks: DiffHunk[];
  usage?: UsageMetrics;
}

export interface ExtractEventsResponse {
  run_id: string;
  proposed_events: WorldEvent[];
  solver_check: ReviewReport;
  usage?: UsageMetrics;
}

export interface CommitChapterResponse {
  committed: boolean;
  chapter_status: ChapterStatus;
  committed_events_count: number;
  sha256: string;
}

export interface QuickFinalizePayload {
  content?: string;
  title?: string;
  ack_advisory?: boolean;
}

export interface QuickFinalizeResponse {
  finalized: boolean;
  chapter_index: number;
  status: ChapterStatus;
  sha256: string;
  events_committed: number;
  blocking_issues: DiagnosticIssue[];
  advisory_issues: DiagnosticIssue[];
  summary: string;
  usage?: UsageMetrics | null;
}

export type ChapterTaskKind = 'forecast' | 'draft' | 'polish' | 'finalize';
export type ChapterTaskStatus = 'running' | 'completed' | 'failed' | 'cancelled';

export interface ChapterTaskState {
  task_id: string;
  book_id: string;
  chapter_index: number;
  kind: ChapterTaskKind;
  status: ChapterTaskStatus;
  stage: string;
  started_at: string;
  updated_at: string;
  elapsed_ms: number;
  word_count: number;
  partial_content?: string | null;
  error?: string | null;
  branch_set?: BranchSet | null;
  diff_title?: string | null;
  diff_hunks?: DiffHunk[] | null;
  total_words_cut?: number | null;
  finalize_result?: QuickFinalizeResponse | null;
}

export interface ChapterWorkspaceState {
  book_id: string;
  chapter_index: number;
  tasks: ChapterTaskState[];
  latest_branches?: BranchSet | null;
}

export interface StartForecastTaskPayload {
  num_options?: number;
  prompt_hint?: string;
}

export interface StartDraftTaskPayload {
  steering_note?: string;
  title?: string;
}

export interface StartPolishTaskPayload {
  mode: 'cut' | 'annotate';
  target_cut_words?: number;
  annotations?: InlineAnnotation[];
}

export interface ChapterDetail {
  meta: ChapterMeta;
  content: string;
  blueprint?: SceneBlueprint;
  last_review?: ReviewReport;
  pending_deltas?: WorldEvent[];
  runs: RunRecord[];
}

export interface AffectedChapter {
  chapter_index: number;
  reasons: string[];
}

export interface ImpactReport {
  chapter_index: number;
  affected_chapters: AffectedChapter[];
  dependent_events_count: number;
}

export interface CruiseLogEntry {
  timestamp: string;
  level?: string;
  chapter_index?: number;
  message: string;
}

export interface CruiseState {
  book_id: string;
  status: CruiseStatusType;
  current_chapter: number;
  start_chapter: number;
  end_chapter: number;
  pause_reason?: string;
  steering_queue: string[];
  logs: CruiseLogEntry[];
  tokens_used: number;
}

export interface WorldLawRule {
  id: string;
  name: string;
  category: string;
  description: string;
  hard_constraint?: boolean;
}

export interface WorldLaws {
  world_name: string;
  setting_type: string;
  calendar?: {
    era_name: string;
    epoch_year: number;
    days_per_year: number;
    age_mode: string;
  };
  allow_instant_travel?: boolean;
  allow_instant_comms?: boolean;
  default_comms_mode?: string;
  default_travel_mode?: string;
  forbidden_terms?: string[];
  rules: WorldLawRule[];
  metadata?: Record<string, string>;
}

export interface LocationNode {
  id: string;
  name: string;
  aliases?: string[];
  region?: string;
  controlling_faction?: string;
  features?: string;
  status?: string;
  x?: number;
  y?: number;
}

export interface TravelEdge {
  from: string;
  to: string;
  mode: string;
  min_hours: number;
  bidirectional?: boolean;
}

export interface LocationsCanon {
  time_unit?: string;
  nodes: LocationNode[];
  edges: TravelEdge[];
}

export interface FactionCanon {
  id: string;
  name: string;
  aliases?: string[];
  summary?: string;
  goals?: string[];
  resources?: Record<string, string>;
  allies?: string[];
  enemies?: string[];
  headquarters?: string;
  power_level?: number;
}

export interface CharacterCanon {
  id: string;
  name: string;
  aliases?: string[];
  birth_year?: number;
  role?: string;
  faction_id?: string;
  initial_location?: string;
  initial_title?: string;
  sliders?: {
    pragmatism: number;
    boldness: number;
    empathy: number;
  };
  ghost?: string;
  wound?: string;
  lie?: string;
  want?: string;
  need?: string;
  voice_fingerprint?: string;
  sample_lines?: string[];
  hard_constraints?: string[];
  timeline?: Array<{ year: number; summary: string }>;
}

export interface CanonBundle {
  world_laws: WorldLaws;
  locations: LocationsCanon;
  factions: FactionCanon[];
  characters: CharacterCanon[];
  style_bible_md: string;
}

export interface CharacterSnapshot {
  id: string;
  name: string;
  aliases?: string[];
  computed_age: number;
  alive: boolean;
  status: string;
  location_id: string;
  title?: string;
  faction_id?: string;
  mood?: string;
  injuries?: string[];
  known_secrets_count: number;
  last_event_time?: number;
}

export interface FactionSnapshot {
  id: string;
  name: string;
  power_level?: number;
  headquarters?: string;
  allies?: string[];
  enemies?: string[];
  summary?: string;
}

export interface LocationSnapshot {
  id: string;
  name: string;
  region?: string;
  controlling_faction?: string;
  status?: string;
}

export interface ItemSnapshot {
  id: string;
  name: string;
  holder?: string;
  status?: string;
  location_id?: string;
  last_transfer_time?: number;
}

export interface WorldStateSnapshot {
  axis: 'chapter' | 'world_time' | string;
  chapter_index: number;
  world_time: number;
  characters: CharacterSnapshot[];
  factions: FactionSnapshot[];
  locations: LocationSnapshot[];
  items: ItemSnapshot[];
  recent_events: WorldEvent[];
}

export interface SecretCharKnowledge {
  learned_at_time: number;
  learned_at_chapter: number;
  source: string;
}

export interface SecretRecord {
  id: string;
  title: string;
  summary: string;
  origin_location: string;
  occurred_at_time: number;
  author_truth: boolean;
  reader_known: boolean;
  leak_markers?: string[];
  char_known: Record<string, SecretCharKnowledge>;
}

export interface ForeshadowRecord {
  id: string;
  title: string;
  status: 'planted' | 'advanced' | 'paid_off' | 'deferred' | 'overdue';
  planted_chapter: number;
  due_chapter?: number;
  payoff_chapter?: number;
  description: string;
  history: Array<{ chapter_index: number; world_time?: number; action: string; note?: string }>;
}

export interface ConceptRecord {
  id: string;
  name: string;
  aliases: string[];
  stage: 'emerged' | 'named' | 'public' | 'authorized';
  effective_chapter: number;
  effective_time: number;
  available_at_slice: boolean;
}

export interface ShortBeat {
  index: number;
  title: string;
  summary: string;
  emotion_score: number;
  twist?: string;
}

export interface ShortStoryPlan {
  story_core: string;
  opening_hook: string;
  protagonist_contrast: string;
  beats: ShortBeat[];
  blurb_pack?: string;
  draft_content?: string;
}

export interface ReferenceSummary {
  id: string;
  title: string;
  author?: string;
  format: string;
  char_count?: number;
  analyzed?: boolean;
  chunks_count?: number;
  created_at?: string;
}

export interface ReferenceChunk {
  id: string;
  ref_id?: string;
  category?: string;
  title?: string;
  content: string;
  tags?: string[];
}

export interface ReferenceDetail {
  meta: ReferenceSummary & Record<string, unknown>;
  report_md: string;
  chunks: ReferenceChunk[];
}

export interface ModelsProviderConfig {
  protocol?: string;
  base_url?: string;
  models_url?: string;
  api_key_env?: string;
  headers?: Record<string, string>;
  session_header?: string;
  user_agent?: string;
  timeout_secs?: number;
  max_retries?: number;
}

export interface ModelsConfig {
  providers?: Record<string, ModelsProviderConfig>;
  roles?: Record<
    string,
    {
      provider?: string;
      model?: string;
      temperature?: number;
      max_tokens?: number;
      max_chapter_tokens_budget?: number;
    }
  >;
  [key: string]: unknown;
}

export interface ModelsConfigResponse {
  raw_yaml: string;
  parsed: ModelsConfig;
}

export interface PromptFile {
  name: string;
  content: string;
  lines: number;
}

export interface SkillFile {
  name: string;
  content: string;
}

export interface GenreFile {
  name: string;
  content: string;
}
