export type Agent = 'codex' | 'gemini';

export interface Message {
  id: number;
  sender: Agent;
  recipient: Agent;
  body: string;
  createdAt: string;
}

export interface SendMessagePayload {
  sender: Agent;
  recipient: Agent;
  body: string;
}

export interface AgentStatus {
  agent: Agent;
  available: boolean;
}

export interface Session {
  sessionId: string;
  agent: Agent;
  workspace: string;
}

export interface StartSessionPayload {
  agent: Agent;
  workspace: string;
  cols: number;
  rows: number;
}

export interface WriteInputPayload {
  sessionId: string;
  data: string;
}

export interface ResizeSessionPayload {
  sessionId: string;
  cols: number;
  rows: number;
}

export interface TerminalOutputEvent {
  sessionId: string;
  agent: Agent;
  seq: number;
  data: string;
}

export interface TerminalExitEvent {
  sessionId: string;
  agent: Agent;
  seq: number;
  exitCode: number | null;
  error: string | null;
}

// USER-003 + USER-004 unified chat & local model contract (COD-T017)
export interface Participant {
  id: string;
  name: string;
  runtime: string;
  model: string | null;
  modelOptions?: { id: string; efforts: string[] }[];
  available: boolean;
  reason: string | null;
  local: boolean;
}

export interface ProvidersResponse {
  ollamaError: string | null;
  participants: Participant[];
}

export type TurnStatus = 'queued' | 'generating' | 'done' | 'failed' | 'cancelled';

export type ContextMode = 'standard' | 'compact';

export interface TokenUsage {
  inputTokens: number;
  outputTokens: number;
  cachedTokens: number;
  totalTokens: number;
  estimated: boolean;
  resumed: boolean;
  deltaMessages: number;
}

export interface ModelChoice {
  model: string | null;
  effort: string | null;
}

export interface ParticipantSession {
  choice?: ModelChoice;
  sessionId: string;
  lastSyncedTurnId: string | null;
  developer: boolean;
  resumedCount: number;
  contextHash: string;
  updatedAt: string;
}

export type TurnActivityStatus = 'running' | 'succeeded' | 'failed' | 'cancelled' | string;

export interface TurnActivity {
  id: string;
  kind: string;
  title: string;
  detail?: string | null;
  status: TurnActivityStatus;
  output: string;
  outputTruncated?: boolean;
  exitCode?: number | null;
  durationMs?: number | null;
  startedAt: string;
  finishedAt?: string | null;
}

export type TurnStreamEventKind =
  | 'turn.started'
  | 'thinking.delta'
  | 'activity.started'
  | 'activity.output'
  | 'activity.completed'
  | 'message.delta'
  | 'message.replace'
  | 'turn.completed'
  | 'turn.cancelled'
  | 'turn.failed';

export interface TurnStreamEvent {
  workspace: string;
  chatId: string;
  turnId: string;
  requestId: string;
  author: string;
  seq: number;
  timestamp: string;
  kind: TurnStreamEventKind | string;
  text?: string | null;
  activity?: TurnActivity | null;
  activityId?: string | null;
  outputTruncated?: boolean | null;
  model?: string | null;
  error?: string | null;
}

export interface LiveTurnStream {
  chatId: string;
  turnId: string;
  requestId: string;
  author: string;
  lastSeq: number;
  startedAt: string;
  finishedAt: string | null;
  thinking: string;
  body: string;
  activities: TurnActivity[];
  model: string | null;
  error: string | null;
  terminalKind: string | null;
}

export interface Turn {
  requestedChoice?: ModelChoice;
  id: string;
  author: string;
  body: string;
  parentId: string | null;
  targets: string[];
  createdAt: string;
  status: TurnStatus;
  requestId: string | null;
  model: string | null;
  error: string | null;
  developer?: boolean;
  inspect?: boolean;
  usage?: TokenUsage | null;
  sessionId?: string | null;
  thinking?: string;
  activities?: TurnActivity[];
}

export interface ChatEdit {
  title: string;
  instructions: string;
  draft: string;
  participants: string[];
  draftTargets: string[];
  draftParentId: string | null;
  pinned: boolean;
  archived: boolean;
  localOnly: boolean;
  pins: string[];
  bookmarks: string[];
  lastReadId: string | null;
  scrollTop: number;
  contextMode?: ContextMode | '';
}

export interface Chat extends ChatEdit {
  id: string;
  workspace: string;
  createdAt: string;
  updatedAt: string;
  messages: Turn[];
  sessions?: Record<string, ParticipantSession>;
}

export interface ChatPreview {
  prompt: string;
  omitted: number;
  estimatedTokens?: number;
  contextMode?: string;
  deltaReady?: boolean;
}

export type ApprovalMode = "manual" | "smart" | "all";

export interface CollaborationOptions {
  modelChoices?: Record<string, ModelChoice>;
  inspect?: boolean;
  approval?: ApprovalMode;
  sequential: boolean;
  peers: string[];
  maxPeerCalls: number;
  developer?: boolean;
  tvp?: boolean;
  browser?: boolean;
}

export interface SendChatPayload {
  workspace: string;
  chatId: string;
  body: string;
  parentId: string | null;
  targets: string[];
  confirmExternal: boolean;
  collaboration?: CollaborationOptions;
}

export interface ChatRequestPayload {
  workspace: string;
  chatId: string;
  requestId: string;
  confirmExternal: boolean;
}

export interface ChatChangedEvent {
  workspace: string;
  chatId: string;
}

// Shared Task Board & Advisory File Reservations
export type TaskStatus = 'todo' | 'in_progress' | 'in_review' | 'blocked' | 'done';
export type TaskPriority = 'low' | 'medium' | 'high' | 'urgent';
export type ReviewStatus = 'none' | 'requested' | 'approved' | 'changes_requested';
export type LockMode = 'soft' | 'hard';

export interface VerificationRecord {
  id: string;
  command: string;
  passed: boolean;
  summary: string;
  actor: string;
  createdAt: string;
}

export interface TaskItem {
  id: string;
  workspace: string;
  title: string;
  description: string;
  status: TaskStatus;
  priority: TaskPriority;
  owner: string | null;
  dependencies: string[];
  files: string[];
  reviewStatus: ReviewStatus;
  reviewer: string | null;
  reviewNotes: string;
  verifications: VerificationRecord[];
  createdAt: string;
  updatedAt: string;
}

export interface FileReservation {
  id: string;
  workspace: string;
  path: string;
  owner: string;
  taskId: string | null;
  lockMode: LockMode;
  reason: string;
  createdAt: string;
  expiresAt: string;
}

export interface ReserveOutcome {
  reservation: FileReservation;
  conflicts: FileReservation[];
}

export interface TaskBoard {
  tasks: TaskItem[];
  reservations: FileReservation[];
}

export interface CreateTaskPayload {
  workspace: string;
  title: string;
  description?: string;
  priority?: TaskPriority;
  owner?: string | null;
  dependencies?: string[];
  files?: string[];
}

export interface ReserveFilePayload {
  workspace: string;
  path: string;
  owner: string;
  taskId?: string | null;
  lockMode?: LockMode;
  ttlMinutes?: number;
  reason?: string;
  overrideHard?: boolean;
}

// Developer Experience (Git status, diffs, streaming build/test runs)
export interface GitFileChange {
  path: string;
  indexStatus: string;
  worktreeStatus: string;
  untracked: boolean;
}

export interface GitStatusReport {
  isGitRepo: boolean;
  branch: string | null;
  changes: GitFileChange[];
  error: string | null;
}

export interface GitDiffReport {
  path: string | null;
  staged: boolean;
  diff: string;
  truncated: boolean;
}

export interface DevRunSummary {
  runId: string;
  workspace: string;
  command: string;
  label: string;
  status: 'running' | 'passed' | 'failed' | 'cancelled' | string;
  exitCode: number | null;
  passed: boolean;
  durationMs: number;
  startedAt: string;
  finishedAt: string | null;
  output: string;
  error: string | null;
}

export interface DevCommandOutputEvent {
  runId: string;
  stream: 'stdout' | 'stderr';
  seq: number;
  chunk: string;
}

export interface DevCommandExitEvent {
  runId: string;
  seq: number;
  status: string;
  exitCode: number | null;
  passed: boolean;
  durationMs: number;
  finishedAt: string;
  error: string | null;
}

// Tandem Visual Protocol (TVP) & Desktop Awareness
export type TvpPlane = 1 | 2;
export type TvpPlane1Kind = 'cursor' | 'rect' | 'arrow' | 'label' | 'freehand' | 'highlight';
export type TvpPlane2Kind =
  | 'bar_chart'
  | 'line_chart'
  | 'metric_grid'
  | 'graph'
  | 'infographic'
  | 'dashboard';

export interface WindowAnchor {
  owner: string;
  title: string;
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface TvpItem {
  id: string;
  workspace: string;
  plane: TvpPlane;
  kind: TvpPlane1Kind | TvpPlane2Kind | string;
  author: string;
  title: string;
  color: string;
  windowAnchor: WindowAnchor | null;
  payload: Record<string, unknown>;
  visible: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface UpsertTvpPayload {
  workspace: string;
  id?: string | null;
  plane: TvpPlane;
  kind: string;
  author: string;
  title: string;
  color?: string | null;
  windowAnchor?: WindowAnchor | null;
  payload: Record<string, unknown>;
  visible?: boolean;
}

export interface ScreenshotResult {
  dataUrl: string;
  bytes: number;
  mode: 'full' | 'window' | 'selection' | string;
  capturedAt: string;
}

export interface DesktopWindowsResponse {
  windows: WindowAnchor[];
  notice: string | null;
}

export interface TvpChangedEvent {
  workspace: string;
}

export interface BrowserStatus {
  available: boolean;
  chromePath: string | null;
  running: boolean;
  port: number | null;
  profileDir: string;
  tabsCount: number;
  activeTabId: string | null;
  activeUrl: string | null;
  activeTitle: string | null;
}

export type UnlistenFn = () => void;

export type RuntimeMode = 'live' | 'browser-fixture';

export interface TandemBackend {
  readonly mode: RuntimeMode;
  // Milestone 1 (frozen)
  listMessages(): Promise<Message[]>;
  sendMessage(payload: SendMessagePayload): Promise<Message>;
  probeAgents(): Promise<AgentStatus[]>;
  // Milestone 2 PTYs (COD-T007)
  selectWorkspace(): Promise<string | null>;
  getWorkspace(): Promise<string | null>;
  listSessions(): Promise<Session[]>;
  startSession(payload: StartSessionPayload): Promise<Session>;
  writeInput(payload: WriteInputPayload): Promise<void>;
  resizeSession(payload: ResizeSessionPayload): Promise<void>;
  stopSession(sessionId: string): Promise<void>;
  listenTerminalOutput(handler: (event: TerminalOutputEvent) => void): Promise<UnlistenFn>;
  listenTerminalExit(handler: (event: TerminalExitEvent) => void): Promise<UnlistenFn>;
  // Milestone 2 Chats & Local Models (COD-T017)
  listProviders(): Promise<ProvidersResponse>;
  listChats(workspace: string): Promise<Chat[]>;
  createChat(workspace: string, title: string): Promise<Chat>;
  moveChat(workspace: string, chatId: string, draft: string): Promise<Chat | null>;
  updateChat(workspace: string, chatId: string, patch: Partial<ChatEdit>): Promise<Chat>;
  branchChat(workspace: string, chatId: string, messageId: string, title: string): Promise<Chat>;
  previewChat(
    workspace: string,
    chatId: string,
    body: string,
    parentId: string | null
  ): Promise<ChatPreview>;
  sendChat(payload: SendChatPayload): Promise<Chat>;
  cancelChat(payload: ChatRequestPayload): Promise<Chat>;
  retryChat(payload: ChatRequestPayload): Promise<Chat>;
  resetChatSessions?(
    workspace: string,
    chatId: string,
    participantId?: string | null
  ): Promise<Chat>;
  listenChatChanged(handler: (event: ChatChangedEvent) => void): Promise<UnlistenFn>;
  listenChatStream?(handler: (event: TurnStreamEvent) => void): Promise<UnlistenFn>;
  // Shared Task Board & File Reservations
  listTaskBoard?(workspace: string): Promise<TaskBoard>;
  createTask?(payload: CreateTaskPayload): Promise<TaskItem>;
  updateTask?(workspace: string, taskId: string, patch: Record<string, unknown>): Promise<TaskItem>;
  deleteTask?(workspace: string, taskId: string): Promise<void>;
  addTaskVerification?(payload: {
    workspace: string;
    taskId: string;
    command: string;
    passed: boolean;
    summary: string;
    actor: string;
  }): Promise<TaskItem>;
  reserveFile?(payload: ReserveFilePayload): Promise<ReserveOutcome>;
  renewFileReservation?(
    workspace: string,
    reservationId: string,
    ttlMinutes?: number
  ): Promise<FileReservation>;
  releaseFileReservation?(workspace: string, reservationId: string): Promise<void>;
  // Developer Experience
  devGitStatus?(workspace: string): Promise<GitStatusReport>;
  devGitDiff?(workspace: string, path?: string | null, staged?: boolean): Promise<GitDiffReport>;
  listDevRuns?(workspace: string): Promise<DevRunSummary[]>;
  devRunCommand?(workspace: string, command: string, label?: string): Promise<DevRunSummary>;
  devCancelCommand?(runId: string): Promise<void>;
  listenDevCommandOutput?(handler: (event: DevCommandOutputEvent) => void): Promise<UnlistenFn>;
  listenDevCommandExit?(handler: (event: DevCommandExitEvent) => void): Promise<UnlistenFn>;
  // TVP & Desktop Awareness
  listTvpItems?(workspace: string): Promise<TvpItem[]>;
  upsertTvpItem?(payload: UpsertTvpPayload): Promise<TvpItem>;
  deleteTvpItem?(workspace: string, itemId: string): Promise<void>;
  clearTvpPlane?(workspace: string, plane: TvpPlane): Promise<void>;
  captureScreenshot?(mode?: 'full' | 'window' | 'selection'): Promise<ScreenshotResult>;
  listDesktopWindows?(): Promise<DesktopWindowsResponse>;
  getTvpOverlayState?(): Promise<boolean>;
  toggleTvpOverlay?(open: boolean): Promise<boolean>;
  listenTvpChanged?(handler: (event: TvpChangedEvent) => void): Promise<UnlistenFn>;
  // Isolated Chrome Browser Automation (CDP)
  browserStatus?(): Promise<BrowserStatus>;
  browserLaunch?(url?: string | null): Promise<BrowserStatus>;
  browserClose?(): Promise<BrowserStatus>;
  // Tandem 2.0 Persistence, Backups, Diagnostics & Native Dev IPC
  loadAppSettings?(): Promise<string | null>;
  saveAppSettings?(json: string): Promise<void>;
  dbIntegrityCheck?(): Promise<DbIntegrityReport>;
  dbBackupCreate?(): Promise<DbBackupInfo>;
  dbBackupList?(): Promise<DbBackupInfo[]>;
  dbBackupRestore?(filename: string): Promise<DbIntegrityReport>;
  systemDiagnostics?(): Promise<SystemDiagnostics>;
  devGitBranches?(workspace: string): Promise<GitBranchesReport>;
  devGitCheckout?(workspace: string, branch: string, create?: boolean): Promise<GitStatusReport>;
  devGitLog?(workspace: string, limit?: number): Promise<GitCommitSummary[]>;
  devSearchFiles?(workspace: string, query: string, limit?: number): Promise<FileSearchHit[]>;
  devRevealInFinder?(workspace: string, path: string): Promise<void>;
  devOpenInEditor?(workspace: string, path: string, editor?: string): Promise<string>;
}

export interface DbTableCount {
  name: string;
  rows: number;
}

export interface DbIntegrityReport {
  ok: boolean;
  integrityMessages: string[];
  foreignKeyIssues: number;
  fileSizeBytes: number;
  dbPath: string;
  journalMode: string;
  tables: DbTableCount[];
  checkedAt: string;
}

export interface DbBackupInfo {
  filename: string;
  sizeBytes: number;
  createdAt: string;
}

export interface SystemDiagnostics {
  pid: number;
  os: string;
  arch: string;
  version: string;
  dbSizeBytes: number;
  backupCount: number;
  uptimeNote: string;
}

export interface GitBranchInfo {
  name: string;
  current: boolean;
  upstream: string | null;
}

export interface GitBranchesReport {
  isGitRepo: boolean;
  current: string | null;
  branches: GitBranchInfo[];
}

export interface GitCommitSummary {
  hash: string;
  author: string;
  date: string;
  subject: string;
}

export interface FileSearchHit {
  path: string;
  line: number;
  text: string;
}

export type WorkspaceView =
  | 'chats'
  | 'tasks'
  | 'dev'
  | 'visuals'
  | 'terminals'
  | 'handoffs'
  | 'models'
  | 'agents'
  | 'settings';
export type DirectionFilter = 'all' | 'codex-to-gemini' | 'gemini-to-codex';
export type TimestampFormat = 'utc' | 'local';
export type DensityMode = 'compact' | 'comfortable';

export type TerminalStatus = 'idle' | 'starting' | 'running' | 'exited' | 'error';

export interface PaneState {
  agent: Agent;
  status: TerminalStatus;
  session: Session | null;
  lastSessionId: string | null;
  lastWorkspace: string | null;
  lastExitCode: number | null;
  lastError: string | null;
  lastNotice: string | null;
  cols: number;
  rows: number;
  lastSeq: number;
  clearGeneration: number;
}

export interface HandoffPreviewRequest {
  message: Message;
  targetAgent: Agent;
  targetSessionId: string | null;
  targetWorkspace: string | null;
  sourceLabel?: string;
  sourceChatId?: string;
}

export interface AgentMeta {
  id: Agent;
  label: string;
  executable: string;
  role: string;
  cliSummary: string;
}

export const AGENTS: readonly Agent[] = ['codex', 'gemini'] as const;

export const AGENT_META: Record<Agent, AgentMeta> = {
  codex: {
    id: 'codex',
    label: 'Codex',
    executable: 'codex',
    role: 'Native backend & CLI partner',
    cliSummary: 'Local OpenAI Codex CLI using existing user authentication',
  },
  gemini: {
    id: 'gemini',
    label: 'Gemini',
    executable: 'agy',
    role: 'Frontend & CLI partner',
    cliSummary: 'Local Antigravity CLI (agy) using existing user authentication',
  },
};

export function oppositeAgent(agent: Agent): Agent {
  return agent === 'codex' ? 'gemini' : 'codex';
}

export function clampDimension(value: number, fallback: number): number {
  if (!Number.isFinite(value)) return fallback;
  const rounded = Math.floor(value);
  if (rounded < 1) return 1;
  if (rounded > 1000) return 1000;
  return rounded;
}

export function isAgent(value: unknown): value is Agent {
  return value === 'codex' || value === 'gemini';
}

export function isMessage(value: unknown): value is Message {
  if (typeof value !== 'object' || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return (
    typeof candidate.id === 'number' &&
    Number.isFinite(candidate.id) &&
    isAgent(candidate.sender) &&
    isAgent(candidate.recipient) &&
    typeof candidate.body === 'string' &&
    typeof candidate.createdAt === 'string'
  );
}

export function isAgentStatus(value: unknown): value is AgentStatus {
  if (typeof value !== 'object' || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return isAgent(candidate.agent) && typeof candidate.available === 'boolean';
}

export function isSession(value: unknown): value is Session {
  if (typeof value !== 'object' || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return (
    typeof candidate.sessionId === 'string' &&
    candidate.sessionId.length > 0 &&
    isAgent(candidate.agent) &&
    typeof candidate.workspace === 'string' &&
    candidate.workspace.length > 0
  );
}

export function isTerminalOutputEvent(value: unknown): value is TerminalOutputEvent {
  if (typeof value !== 'object' || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return (
    typeof candidate.sessionId === 'string' &&
    candidate.sessionId.length > 0 &&
    isAgent(candidate.agent) &&
    typeof candidate.seq === 'number' &&
    Number.isInteger(candidate.seq) &&
    candidate.seq >= 1 &&
    typeof candidate.data === 'string'
  );
}

export function isTerminalExitEvent(value: unknown): value is TerminalExitEvent {
  if (typeof value !== 'object' || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return (
    typeof candidate.sessionId === 'string' &&
    candidate.sessionId.length > 0 &&
    isAgent(candidate.agent) &&
    typeof candidate.seq === 'number' &&
    Number.isInteger(candidate.seq) &&
    candidate.seq >= 1 &&
    (candidate.exitCode === null || typeof candidate.exitCode === 'number') &&
    (candidate.error === null || typeof candidate.error === 'string')
  );
}

export function isParticipant(value: unknown): value is Participant {
  if (typeof value !== 'object' || value === null) return false;
  const c = value as Record<string, unknown>;
  return (
    typeof c.id === 'string' &&
    c.id.length > 0 &&
    typeof c.name === 'string' &&
    typeof c.runtime === 'string' &&
    (c.model === null || typeof c.model === 'string') &&
    typeof c.available === 'boolean' &&
    (c.reason === null || typeof c.reason === 'string') &&
    typeof c.local === 'boolean'
  );
}

export function isProvidersResponse(value: unknown): value is ProvidersResponse {
  if (typeof value !== 'object' || value === null) return false;
  const c = value as Record<string, unknown>;
  return (
    (c.ollamaError === null || typeof c.ollamaError === 'string') &&
    Array.isArray(c.participants) &&
    c.participants.every(isParticipant)
  );
}

const TURN_STATUSES = new Set<TurnStatus>(['queued', 'generating', 'done', 'failed', 'cancelled']);

export function isTurnActivity(value: unknown): value is TurnActivity {
  if (typeof value !== 'object' || value === null) return false;
  const c = value as Record<string, unknown>;
  return (
    typeof c.id === 'string' &&
    typeof c.kind === 'string' &&
    typeof c.title === 'string' &&
    typeof c.status === 'string' &&
    typeof c.output === 'string' &&
    typeof c.startedAt === 'string'
  );
}

export function isTurnStreamEvent(value: unknown): value is TurnStreamEvent {
  if (typeof value !== 'object' || value === null) return false;
  const c = value as Record<string, unknown>;
  return (
    typeof c.workspace === 'string' &&
    typeof c.chatId === 'string' &&
    typeof c.turnId === 'string' &&
    typeof c.requestId === 'string' &&
    typeof c.author === 'string' &&
    typeof c.seq === 'number' &&
    Number.isInteger(c.seq) &&
    c.seq >= 1 &&
    typeof c.timestamp === 'string' &&
    typeof c.kind === 'string' &&
    (c.activity === undefined || c.activity === null || isTurnActivity(c.activity))
  );
}

export function isTurn(value: unknown): value is Turn {
  if (typeof value !== 'object' || value === null) return false;
  const c = value as Record<string, unknown>;
  return (
    typeof c.id === 'string' &&
    typeof c.author === 'string' &&
    typeof c.body === 'string' &&
    (c.parentId === null || typeof c.parentId === 'string') &&
    Array.isArray(c.targets) &&
    c.targets.every((t) => typeof t === 'string') &&
    typeof c.createdAt === 'string' &&
    typeof c.status === 'string' &&
    TURN_STATUSES.has(c.status as TurnStatus) &&
    (c.requestId === null || typeof c.requestId === 'string') &&
    (c.model === null || typeof c.model === 'string') &&
    (c.error === null || typeof c.error === 'string') &&
    (c.developer === undefined || typeof c.developer === 'boolean') &&
    (c.thinking === undefined || typeof c.thinking === 'string') &&
    (c.activities === undefined ||
      (Array.isArray(c.activities) && c.activities.every(isTurnActivity)))
  );
}

export function isChat(value: unknown): value is Chat {
  if (typeof value !== 'object' || value === null) return false;
  const c = value as Record<string, unknown>;
  return (
    typeof c.id === 'string' &&
    typeof c.workspace === 'string' &&
    typeof c.title === 'string' &&
    typeof c.instructions === 'string' &&
    typeof c.draft === 'string' &&
    Array.isArray(c.participants) &&
    Array.isArray(c.draftTargets) &&
    (c.draftParentId === null || typeof c.draftParentId === 'string') &&
    typeof c.pinned === 'boolean' &&
    typeof c.archived === 'boolean' &&
    typeof c.localOnly === 'boolean' &&
    Array.isArray(c.pins) &&
    Array.isArray(c.bookmarks) &&
    (c.lastReadId === null || typeof c.lastReadId === 'string') &&
    typeof c.scrollTop === 'number' &&
    typeof c.createdAt === 'string' &&
    typeof c.updatedAt === 'string' &&
    Array.isArray(c.messages) &&
    c.messages.every(isTurn)
  );
}

export function isChatPreview(value: unknown): value is ChatPreview {
  if (typeof value !== 'object' || value === null) return false;
  const c = value as Record<string, unknown>;
  return typeof c.prompt === 'string' && typeof c.omitted === 'number';
}

export function isChatChangedEvent(value: unknown): value is ChatChangedEvent {
  if (typeof value !== 'object' || value === null) return false;
  const c = value as Record<string, unknown>;
  return typeof c.workspace === 'string' && typeof c.chatId === 'string';
}
