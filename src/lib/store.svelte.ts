import { chunkUtf8, MAX_WRITE_CHUNK_BYTES, utf8ByteLength } from './chunking';
import { normalizeIpcError } from './ipc';
import {
  AGENTS,
  AGENT_META,
  clampDimension,
  oppositeAgent,
  type Agent,
  type AgentStatus,
  type BrowserStatus,
  type Chat,
  type ChatChangedEvent,
  type ChatEdit,
  type CollaborationOptions,
  type ModelChoice,
  type ChatPreview,
  type ContextMode,
  type CreateTaskPayload,
  type DensityMode,
  type DevCommandExitEvent,
  type DevCommandOutputEvent,
  type DevRunSummary,
  type DirectionFilter,
  type FileReservation,
  type GitDiffReport,
  type GitStatusReport,
  type HandoffPreviewRequest,
  type LiveTurnStream,
  type LockMode,
  type Message,
  type PaneState,
  type Participant,
  type ReserveOutcome,
  type RuntimeMode,
  type Session,
  type TandemBackend,
  type TaskItem,
  type TaskPriority,
  type TaskStatus,
  type TerminalExitEvent,
  type TerminalOutputEvent,
  type TimestampFormat,
  type Turn,
  type TurnActivity,
  type TurnStreamEvent,
  type TvpChangedEvent,
  type TvpItem,
  type TvpPlane,
  type UnlistenFn,
  type UpsertTvpPayload,
  type ScreenshotResult,
  type WindowAnchor,
  type WorkspaceView,
} from './types';

const MAX_PANE_BUFFER_CHARS = 256_000;
const MAX_PENDING_SESSIONS = 16;
const MAX_PENDING_CHUNKS_PER_SESSION = 256;
const MAX_PENDING_CHARS_PER_SESSION = 131_072;
const MAX_RETIRED_SESSION_IDS = 500;
const DRAFT_SAVE_DEBOUNCE_MS = 250;
const CHAT_STREAM_FLUSH_MS = 24;
const MAX_LIVE_THINKING_CHARS = 65_536;
const MAX_LIVE_ACTIVITY_OUTPUT_CHARS = 24_000;

// Reject C0/C1 control sequences (ESC, Ctrl-C/D, NUL, etc.) while allowing \t, \n, \r.
const DISALLOWED_TERMINAL_CONTROL_RE = /[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f]/;

export function hasDisallowedTerminalControls(text: string): boolean {
  return DISALLOWED_TERMINAL_CONTROL_RE.test(text);
}

export function hasEmbeddedNewlines(text: string): boolean {
  return /[\r\n]/.test(text);
}

interface PendingSessionBuffer {
  agent: Agent;
  outputs: TerminalOutputEvent[];
  totalChars: number;
  exit: TerminalExitEvent | null;
}

export type HandoffValidation =
  | { ok: true; session: Session }
  | { ok: false; reason: string };

export interface QueuedFollowUp {
  id: string;
  body: string;
  parentId: string | null;
  targets: string[];
}

export type ExternalConfirmRequest =
  | {
      kind: 'send';
      chatId: string;
      body: string;
      parentId: string | null;
      targets: string[];
      externalNames: string[];
      collaboration?: CollaborationOptions;
    }
  | {
      kind: 'retry';
      chatId: string;
      requestId: string;
      targetId: string;
      externalNames: string[];
    }
  | {
      kind: 'disable-local-only';
      chatId: string;
      externalNames: string[];
    };

function nowUtcRfc3339(): string {
  return new Date().toISOString().replace(/\.\d{3}Z$/, 'Z');
}

function createInitialPane(agent: Agent): PaneState {
  return {
    agent,
    status: 'idle',
    session: null,
    lastSessionId: null,
    lastWorkspace: null,
    lastExitCode: null,
    lastError: null,
    lastNotice: null,
    cols: 80,
    rows: 24,
    lastSeq: 0,
    clearGeneration: 0,
  };
}

export class TandemStore {
  readonly mode: RuntimeMode;
  private readonly backend: TandemBackend;
  private messagesRequestSeq = 0;
  private agentsRequestSeq = 0;
  private sessionsRequestSeq = 0;
  private providersRequestSeq = 0;
  private chatsRequestSeq = 0;
  private followUpCounter = 0;

  // Global event listener infrastructure
  private unlistenOutput: UnlistenFn | null = null;
  private unlistenExit: UnlistenFn | null = null;
  private unlistenChat: UnlistenFn | null = null;
  private unlistenChatStream: UnlistenFn | null = null;
  private unlistenDevOut: UnlistenFn | null = null;
  private unlistenDevExit: UnlistenFn | null = null;
  private unlistenTvp: UnlistenFn | null = null;
  private listenersReadyPromise: Promise<void> | null = null;
  private disposed = false;
  private pendingStreamEvents: TurnStreamEvent[] = [];
  private streamFlushTimer: ReturnType<typeof setTimeout> | null = null;

  // Non-reactive PTY & draft debounce internals
  private outputBuffers: Record<Agent, { chunks: string[]; totalChars: number }> = {
    codex: { chunks: [], totalChars: 0 },
    gemini: { chunks: [], totalChars: 0 },
  };
  private outputSubscribers: Record<Agent, Set<(chunk: string) => void>> = {
    codex: new Set(),
    gemini: new Set(),
  };
  private pendingEarlyEvents = new Map<string, PendingSessionBuffer>();
  private pendingDevEvents = new Map<
    string,
    { chunks: string[]; exit: DevCommandExitEvent | null }
  >();
  private retiredSessionIds = new Set<string>();
  private writeQueues = new Map<string, Promise<void>>();
  private lastSentSize: Record<Agent, { sessionId: string; cols: number; rows: number } | null> = {
    codex: null,
    gemini: null,
  };
  private draftTimers = new Map<string, ReturnType<typeof setTimeout>>();
  private dirtyDraftChatIds = new Set<string>();
  private chatPatchQueues = new Map<string, Promise<void>>();
  private chatPatchSeq = new Map<string, number>();

  // M1 Handoffs state
  messages = $state<Message[]>([]);
  agents = $state<AgentStatus[]>([]);
  loadingMessages = $state(false);
  loadingAgents = $state(false);
  sending = $state(false);

  messagesError = $state<string | null>(null);
  agentsError = $state<string | null>(null);
  sendError = $state<string | null>(null);

  lastMessagesSync = $state<string | null>(null);
  lastAgentsSync = $state<string | null>(null);
  lastRecordedId = $state<number | null>(null);

  // Default view is Chats per USER-003
  activeView = $state<WorkspaceView>('chats');
  directionFilter = $state<DirectionFilter>('all');
  searchQuery = $state('');

  sender = $state<Agent>('codex');
  draft = $state('');

  timestampFormat = $state<TimestampFormat>('utc');
  density = $state<DensityMode>('compact');
  shortcutsOpen = $state(false);

  // M2 Workspace & PTYs state
  workspace = $state<string | null>(null);
  selectingWorkspace = $state(false);
  workspaceError = $state<string | null>(null);
  focusedAgent = $state<Agent>('codex');
  focusPulse = $state(0);
  panes = $state<Record<Agent, PaneState>>({
    codex: createInitialPane('codex'),
    gemini: createInitialPane('gemini'),
  });

  handoffPreview = $state<HandoffPreviewRequest | null>(null);
  handoffSending = $state(false);
  handoffDeliveryError = $state<string | null>(null);

  // M2 Chats & Local Models (USER-003 + USER-004)
  providers = $state<Participant[]>([]);
  ollamaError = $state<string | null>(null);
  loadingProviders = $state(false);
  providersError = $state<string | null>(null);

  chats = $state<Chat[]>([]);
  liveStreams = $state<Record<string, LiveTurnStream>>({});
  activeChatId = $state<string | null>(null);
  loadingChats = $state(false);
  chatsError = $state<string | null>(null);
  chatActionError = $state<string | null>(null);
  sendingChat = $state(false);
  chatSearch = $state('');
  showArchivedChats = $state(false);
  contextPanelOpen = $state(false);

  chatContextPreview = $state<ChatPreview | null>(null);
  loadingContextPreview = $state(false);
  conversationMode = $state<'parallel' | 'sequential' | 'collaborate' | 'developer'>('parallel');
  accessMode = $state<'chat' | 'inspect' | 'developer'>('chat');
  approvalMode = $state<'manual' | 'smart' | 'all'>('smart');
  peerCallLimit = $state(2);
  modelChoices = $state<Record<string, ModelChoice>>({
    codex: { model: null, effort: 'low' },
    gemini: { model: null, effort: 'low' },
    claude: { model: null, effort: null },
  });

  setModelChoice(id: string, choice: ModelChoice): void {
    if (!this.modelChoices[id]) return;
    this.modelChoices[id] = { model: choice.model?.trim() || null, effort: choice.effort || null };
    try { localStorage.setItem('tandem.modelChoices', JSON.stringify(this.modelChoices)); } catch { /* Optional storage. */ }
  }

  pendingExternalConfirm = $state<ExternalConfirmRequest | null>(null);
  queuedFollowUps = $state<Record<string, QueuedFollowUp[]>>({});

  // Shared Task Board & Advisory File Reservations
  tasks = $state<TaskItem[]>([]);
  reservations = $state<FileReservation[]>([]);
  loadingTasks = $state(false);
  tasksError = $state<string | null>(null);
  reservationNotice = $state<string | null>(null);

  // Developer Experience (Git status, diffs, streaming command runner)
  gitStatus = $state<GitStatusReport | null>(null);
  gitDiff = $state<GitDiffReport | null>(null);
  devRuns = $state<DevRunSummary[]>([]);
  loadingGit = $state(false);
  devError = $state<string | null>(null);

  // TVP & Desktop Awareness
  tvpItems = $state<TvpItem[]>([]);
  loadingTvp = $state(false);
  tvpError = $state<string | null>(null);
  screenshot = $state<ScreenshotResult | null>(null);
  capturingScreenshot = $state(false);
  desktopWindows = $state<WindowAnchor[]>([]);
  desktopWindowsNotice = $state<string | null>(null);
  overlayOpen = $state(false);
  tvpEnabled = $state(true);

  // Isolated Chrome Browser Automation (on by default for non-local chats)
  browserEnabled = $state(true);
  browserStatus = $state<BrowserStatus | null>(null);
  browserBusy = $state(false);
  browserError = $state<string | null>(null);

  // Derived M1
  recipient = $derived<Agent>(oppositeAgent(this.sender));
  canSend = $derived(!this.sending && this.draft.trim().length > 0);

  agentStatusMap = $derived.by(() => {
    const map: Partial<Record<Agent, AgentStatus>> = {};
    for (const status of this.agents) {
      map[status.agent] = status;
    }
    return map;
  });

  filteredMessages = $derived.by(() => {
    const query = this.searchQuery.trim().toLowerCase();
    return this.messages.filter((msg) => {
      if (this.directionFilter === 'codex-to-gemini' && msg.sender !== 'codex') {
        return false;
      }
      if (this.directionFilter === 'gemini-to-codex' && msg.sender !== 'gemini') {
        return false;
      }
      if (query.length > 0) {
        const haystack = `#${msg.id} ${msg.sender} ${msg.recipient} ${msg.body} ${msg.createdAt}`.toLowerCase();
        if (!haystack.includes(query)) {
          return false;
        }
      }
      return true;
    });
  });

  hasActiveFilter = $derived(
    this.directionFilter !== 'all' || this.searchQuery.trim().length > 0
  );

  // Derived M2 Terminals
  liveSessionCount = $derived(
    AGENTS.filter(
      (agent) => this.panes[agent].status === 'running' || this.panes[agent].status === 'starting'
    ).length
  );

  hasLiveSessions = $derived(this.liveSessionCount > 0);

  handoffPreviewValidation = $derived.by((): HandoffValidation => {
    const preview = this.handoffPreview;
    if (!preview) {
      return { ok: false, reason: 'No handoff selected for delivery.' };
    }
    if (preview.targetAgent !== preview.message.recipient) {
      return {
        ok: false,
        reason: `Target pane (${AGENT_META[preview.targetAgent].label}) does not match handoff recipient (${AGENT_META[preview.message.recipient].label}).`,
      };
    }
    const pane = this.panes[preview.targetAgent];
    if (!preview.targetSessionId) {
      return {
        ok: false,
        reason: `No running ${AGENT_META[preview.targetAgent].label} session was active when this preview opened. Start the session and open the preview again.`,
      };
    }
    if (pane.status !== 'running' || !pane.session) {
      return {
        ok: false,
        reason: `${AGENT_META[preview.targetAgent].label} session ${preview.targetSessionId} is no longer running.`,
      };
    }
    if (pane.session.sessionId !== preview.targetSessionId) {
      return {
        ok: false,
        reason: `Session changed (${preview.targetSessionId} -> ${pane.session.sessionId}). Cancel and re-open preview to confirm the new session.`,
      };
    }
    if (pane.session.agent !== preview.message.recipient) {
      return {
        ok: false,
        reason: `Active session agent does not match handoff recipient.`,
      };
    }
    if (preview.targetWorkspace && pane.session.workspace !== preview.targetWorkspace) {
      return {
        ok: false,
        reason: `Session workspace changed (${preview.targetWorkspace} -> ${pane.session.workspace}). Re-open preview to confirm.`,
      };
    }
    if (preview.sourceChatId) {
      const sourceChat = this.chats.find((c) => c.id === preview.sourceChatId);
      if (!sourceChat || sourceChat.localOnly) {
        return {
          ok: false,
          reason:
            'Blocked: Local-only chat text cannot be sent to external CLI terminals.',
        };
      }
    }
    if (hasDisallowedTerminalControls(preview.message.body)) {
      return {
        ok: false,
        reason:
          'Handoff contains terminal control characters (such as ESC or Ctrl codes) and cannot be written directly to a PTY.',
      };
    }
    return { ok: true, session: pane.session };
  });

  // Derived M2 Chats & Providers
  providerMap = $derived.by(() => {
    const map: Record<string, Participant> = {};
    for (const p of this.providers) {
      map[p.id] = p;
    }
    return map;
  });

  localProviders = $derived(this.providers.filter((p) => p.local));

  activeChat = $derived.by(() => {
    if (!this.activeChatId) return null;
    return this.chats.find((c) => c.id === this.activeChatId) ?? null;
  });

  visibleChats = $derived.by(() => {
    const q = this.chatSearch.trim().toLowerCase();
    return this.chats
      .filter((chat) => (this.showArchivedChats ? chat.archived : !chat.archived))
      .filter((chat) => {
        if (!q) return true;
        if (chat.title.toLowerCase().includes(q)) return true;
        return chat.messages.some((m) => m.body.toLowerCase().includes(q));
      })
      .sort((a, b) => {
        if (a.pinned !== b.pinned) return a.pinned ? -1 : 1;
        return b.updatedAt.localeCompare(a.updatedAt);
      });
  });

  totalUnreadChats = $derived.by(() => {
    let total = 0;
    for (const chat of this.chats) {
      if (!chat.archived) {
        total += this.getUnreadCount(chat);
      }
    }
    return total;
  });

  constructor(backend: TandemBackend) {
    this.backend = backend;
    this.mode = backend.mode;
    try {
      const saved = JSON.parse(localStorage.getItem('tandem.modelChoices') || '{}');
      for (const id of ['codex', 'gemini', 'claude']) {
        const c = saved[id];
        if (c && (c.model === null || typeof c.model === 'string') &&
          (c.effort === null || (['none', 'low', 'medium', 'high', 'xhigh', 'max'].includes(c.effort) || (id === 'codex' && ['minimal', 'ultra', 'persistent'].includes(c.effort))))) {
          this.modelChoices[id] = { model: c.model, effort: id === 'claude' ? null : c.effort };
        }
      }
      const mode = localStorage.getItem('tandem.conversationMode');
      if (mode === 'parallel' || mode === 'sequential' || mode === 'collaborate') this.conversationMode = mode;
      const calls = Number(localStorage.getItem('tandem.peerCallLimit'));
      if (Number.isInteger(calls) && calls >= 1 && calls <= 8) this.peerCallLimit = calls;
      const tvpPref = localStorage.getItem('tandem.tvpEnabled');
      if (tvpPref === 'false') this.tvpEnabled = false;
      const browserPref = localStorage.getItem('tandem.browserEnabled');
      if (browserPref === 'false') this.browserEnabled = false;
    } catch { /* Browser fixture or blocked storage: retain safe defaults. */ }

  }

  saveConversationMode(): void {
    try {
      localStorage.setItem('tandem.conversationMode', this.conversationMode === 'developer' ? 'collaborate' : this.conversationMode);
      localStorage.setItem('tandem.peerCallLimit', String(this.peerCallLimit));
    } catch { /* Settings remain active for this session. */ }
  }

  toggleTvpEnabled(): void {
    this.tvpEnabled = !this.tvpEnabled;
    try {
      localStorage.setItem('tandem.tvpEnabled', String(this.tvpEnabled));
    } catch { /* Ignore storage restrictions. */ }
  }

  toggleBrowserEnabled(): void {
    this.browserEnabled = !this.browserEnabled;
    try {
      localStorage.setItem('tandem.browserEnabled', String(this.browserEnabled));
    } catch { /* Ignore storage restrictions. */ }
  }

  async init(): Promise<void> {
    await Promise.allSettled([
      this.ensureTerminalListeners(),
      this.refreshMessages(),
      this.refreshAgents(),
      this.refreshProviders(),
      this.refreshWorkspaceAndSessions(),
      this.refreshTvpOverlayState(),
      this.refreshBrowserStatus(),
    ]);
  }

  dispose(): void {
    this.disposed = true;
    const outUnlisten = this.unlistenOutput;
    const exitUnlisten = this.unlistenExit;
    const chatUnlisten = this.unlistenChat;
    const chatStreamUnlisten = this.unlistenChatStream;
    const devOutUnlisten = this.unlistenDevOut;
    const devExitUnlisten = this.unlistenDevExit;
    const tvpUnlisten = this.unlistenTvp;
    this.unlistenOutput = null;
    this.unlistenExit = null;
    this.unlistenChat = null;
    this.unlistenChatStream = null;
    this.unlistenDevOut = null;
    this.unlistenDevExit = null;
    this.unlistenTvp = null;
    this.listenersReadyPromise = null;

    if (this.streamFlushTimer) {
      clearTimeout(this.streamFlushTimer);
      this.streamFlushTimer = null;
    }
    this.pendingStreamEvents = [];

    for (const timer of this.draftTimers.values()) {
      clearTimeout(timer);
    }
    this.draftTimers.clear();

    for (const fn of [
      outUnlisten,
      exitUnlisten,
      chatUnlisten,
      chatStreamUnlisten,
      devOutUnlisten,
      devExitUnlisten,
      tvpUnlisten,
    ]) {
      try {
        fn?.();
      } catch {
        // Ignore cleanup errors.
      }
    }
    this.outputSubscribers.codex.clear();
    this.outputSubscribers.gemini.clear();
    this.pendingEarlyEvents.clear();
    this.pendingDevEvents.clear();
    this.writeQueues.clear();
  }

  async ensureTerminalListeners(): Promise<void> {
    if (this.disposed) return;
    if (this.unlistenOutput && this.unlistenExit && this.unlistenChat) return;
    if (this.listenersReadyPromise) {
      return this.listenersReadyPromise;
    }

    const registration = (async () => {
      const [outResult, exitResult, chatResult] = await Promise.allSettled([
        this.backend.listenTerminalOutput((event) => this.handleTerminalOutput(event)),
        this.backend.listenTerminalExit((event) => this.handleTerminalExit(event)),
        this.backend.listenChatChanged((event) => this.handleChatChanged(event)),
      ]);

      const outFn = outResult.status === 'fulfilled' ? outResult.value : null;
      const exitFn = exitResult.status === 'fulfilled' ? exitResult.value : null;
      const chatFn = chatResult.status === 'fulfilled' ? chatResult.value : null;

      if (this.disposed || !outFn || !exitFn || !chatFn) {
        for (const fn of [outFn, exitFn, chatFn]) {
          try {
            fn?.();
          } catch {
            // Ignore cleanup errors.
          }
        }
        if (this.disposed) return;
        const firstFailure =
          outResult.status === 'rejected'
            ? outResult.reason
            : exitResult.status === 'rejected'
              ? exitResult.reason
              : chatResult.status === 'rejected'
                ? chatResult.reason
                : new Error('Failed to register event listeners.');
        throw new Error(normalizeIpcError(firstFailure));
      }

      this.unlistenOutput = outFn;
      this.unlistenExit = exitFn;
      this.unlistenChat = chatFn;

      if (this.backend.listenChatStream && !this.unlistenChatStream) {
        this.unlistenChatStream = await this.backend
          .listenChatStream((ev) => this.handleChatStream(ev))
          .catch(() => null);
      }
      if (this.backend.listenDevCommandOutput && !this.unlistenDevOut) {
        this.unlistenDevOut = await this.backend
          .listenDevCommandOutput((ev) => this.handleDevOutput(ev))
          .catch(() => null);
      }
      if (this.backend.listenDevCommandExit && !this.unlistenDevExit) {
        this.unlistenDevExit = await this.backend
          .listenDevCommandExit((ev) => this.handleDevExit(ev))
          .catch(() => null);
      }
      if (this.backend.listenTvpChanged && !this.unlistenTvp) {
        this.unlistenTvp = await this.backend
          .listenTvpChanged((ev) => this.handleTvpChanged(ev))
          .catch(() => null);
      }
    })();

    this.listenersReadyPromise = registration;
    try {
      await registration;
    } catch (err) {
      this.listenersReadyPromise = null;
      throw err;
    }
  }

  async refreshAll(): Promise<void> {
    await Promise.allSettled([
      this.refreshMessages(),
      this.refreshAgents(),
      this.refreshProviders(),
      this.refreshWorkspaceAndSessions(),
    ]);
  }

  async refreshMessages(): Promise<boolean> {
    const reqId = ++this.messagesRequestSeq;
    this.loadingMessages = true;
    this.messagesError = null;
    try {
      const list = await this.backend.listMessages();
      if (reqId !== this.messagesRequestSeq || this.disposed) {
        return false;
      }
      this.messages = list;
      this.lastMessagesSync = nowUtcRfc3339();
      return true;
    } catch (err) {
      if (reqId !== this.messagesRequestSeq || this.disposed) {
        return false;
      }
      this.messagesError = normalizeIpcError(err);
      return false;
    } finally {
      if (reqId === this.messagesRequestSeq && !this.disposed) {
        this.loadingMessages = false;
      }
    }
  }

  async refreshAgents(): Promise<boolean> {
    const reqId = ++this.agentsRequestSeq;
    this.loadingAgents = true;
    this.agentsError = null;
    try {
      const statuses = await this.backend.probeAgents();
      if (reqId !== this.agentsRequestSeq || this.disposed) {
        return false;
      }
      this.agents = statuses;
      this.lastAgentsSync = nowUtcRfc3339();
      return true;
    } catch (err) {
      if (reqId !== this.agentsRequestSeq || this.disposed) {
        return false;
      }
      this.agentsError = normalizeIpcError(err);
      return false;
    } finally {
      if (reqId === this.agentsRequestSeq && !this.disposed) {
        this.loadingAgents = false;
      }
    }
  }

  async refreshProviders(): Promise<boolean> {
    const reqId = ++this.providersRequestSeq;
    this.loadingProviders = true;
    this.providersError = null;
    try {
      const res = await this.backend.listProviders();
      if (reqId !== this.providersRequestSeq || this.disposed) {
        return false;
      }
      this.providers = res.participants;
      this.ollamaError = res.ollamaError;
      return true;
    } catch (err) {
      if (reqId !== this.providersRequestSeq || this.disposed) {
        return false;
      }
      this.providersError = normalizeIpcError(err);
      return false;
    } finally {
      if (reqId === this.providersRequestSeq && !this.disposed) {
        this.loadingProviders = false;
      }
    }
  }

  async refreshWorkspaceAndSessions(): Promise<void> {
    const reqId = ++this.sessionsRequestSeq;
    try {
      const [ws, liveSessions] = await Promise.all([
        this.backend.getWorkspace(),
        this.backend.listSessions(),
      ]);
      if (reqId !== this.sessionsRequestSeq || this.disposed) return;

      const workspaceChanged = this.workspace !== ws;
      this.workspace = ws;

      const byAgent = new Map<Agent, Session>();
      for (const session of liveSessions) {
        byAgent.set(session.agent, session);
      }

      for (const agent of AGENTS) {
        const pane = this.panes[agent];
        const live = byAgent.get(agent) ?? null;
        if (live) {
          if (pane.session?.sessionId !== live.sessionId) {
            if (pane.session) {
              this.retireSessionId(pane.session.sessionId);
            }
            pane.session = live;
            pane.lastSessionId = live.sessionId;
            pane.lastWorkspace = live.workspace;
            pane.status = 'running';
            pane.lastSeq = 0;
            pane.lastError = null;
            pane.lastExitCode = null;
          }
        } else if (pane.status === 'running' && pane.session) {
          this.retireSessionId(pane.session.sessionId);
          pane.session = null;
          pane.status = 'exited';
        }
      }

      if (workspaceChanged) {
        this.chats = [];
        this.liveStreams = {};
        this.pendingStreamEvents = [];
        this.activeChatId = null;
        this.chatContextPreview = null;
      }
      if (ws) {
        await Promise.allSettled([
          this.refreshChats(),
          this.refreshTaskBoard(),
          this.refreshDevWorkspace(),
          this.refreshTvp(),
        ]);
      }
    } catch (err) {
      if (reqId !== this.sessionsRequestSeq || this.disposed) return;
      this.workspaceError = normalizeIpcError(err);
    }
  }

  async selectWorkspace(): Promise<string | null> {
    if (this.selectingWorkspace) return this.workspace;
    if (this.hasLiveSessions) {
      this.workspaceError = 'Stop running terminal sessions before changing project directory.';
      return this.workspace;
    }
    this.selectingWorkspace = true;
    this.workspaceError = null;
    try {
      const picked = await this.backend.selectWorkspace();
      if (this.disposed) return null;
      if (picked !== null && picked !== this.workspace) {
        this.workspace = picked;
        this.chats = [];
        this.liveStreams = {};
        this.pendingStreamEvents = [];
        this.activeChatId = null;
        this.chatContextPreview = null;
        this.chatActionError = null;
        await Promise.allSettled([
          this.refreshChats(),
          this.refreshTaskBoard(),
          this.refreshDevWorkspace(),
          this.refreshTvp(),
        ]);
      } else if (picked !== null) {
        this.workspace = picked;
      }
      return this.workspace;
    } catch (err) {
      if (!this.disposed) {
        this.workspaceError = normalizeIpcError(err);
      }
      return this.workspace;
    } finally {
      if (!this.disposed) {
        this.selectingWorkspace = false;
      }
    }
  }

  async moveChat(chatId: string): Promise<void> {
    const ws = this.workspace;
    if (!ws || this.selectingWorkspace || this.hasLiveSessions || this.sendingChat || this.pendingExternalConfirm) return;
    if (this.chats.some(c => c.messages.some(m => m.status === 'queued' || m.status === 'generating'))) {
      this.chatActionError = 'Wait for active turns before moving projects.';
      return;
    }
    this.selectingWorkspace = true;
    this.chatActionError = null;
    try {
      await this.chatPatchQueues.get(chatId);
      const chat = this.chats.find(c => c.id === chatId);
      if (!chat || this.workspace !== ws) return;
      const moved = await this.backend.moveChat(ws, chatId, chat.draft);
      if (!moved || this.disposed) return;
      const timer = this.draftTimers.get(chatId);
      if (timer) clearTimeout(timer);
      this.draftTimers.delete(chatId);
      this.dirtyDraftChatIds.delete(chatId);
      this.workspace = moved.workspace;
      this.chats = [moved];
      this.activeChatId = moved.id;
      this.showArchivedChats = moved.archived;
      this.chatContextPreview = null;
      await Promise.allSettled([
        this.refreshChats(),
        this.refreshTaskBoard(),
        this.refreshDevWorkspace(),
        this.refreshTvp(),
      ]);
    } catch (err) {
      if (!this.disposed) this.chatActionError = normalizeIpcError(err);
    } finally {
      this.selectingWorkspace = false;
    }
  }

  // --- Chats & Local Models (USER-003 + USER-004) ---

  private handleChatChanged(event: ChatChangedEvent): void {
    if (this.disposed) return;
    if (!this.workspace || event.workspace !== this.workspace) return;
    void this.refreshChats();
  }

  private handleChatStream(event: TurnStreamEvent): void {
    if (this.disposed) return;
    if (!this.workspace || event.workspace !== this.workspace) return;
    this.pendingStreamEvents.push(event);
    const immediate =
      event.kind === 'turn.started' ||
      event.kind === 'activity.started' ||
      event.kind === 'activity.completed' ||
      event.kind === 'turn.completed' ||
      event.kind === 'turn.cancelled' ||
      event.kind === 'turn.failed';
    if (immediate) {
      this.flushChatStream();
    } else if (!this.streamFlushTimer) {
      this.streamFlushTimer = setTimeout(() => {
        this.streamFlushTimer = null;
        this.flushChatStream();
      }, CHAT_STREAM_FLUSH_MS);
    }
  }

  private flushChatStream(): void {
    if (this.streamFlushTimer) {
      clearTimeout(this.streamFlushTimer);
      this.streamFlushTimer = null;
    }
    if (this.disposed || this.pendingStreamEvents.length === 0) return;
    const batch = this.pendingStreamEvents;
    this.pendingStreamEvents = [];

    const next: Record<string, LiveTurnStream> = { ...this.liveStreams };
    let changed = false;

    for (const ev of batch) {
      let cur = next[ev.turnId];
      if (!cur || cur.requestId !== ev.requestId) {
        cur = {
          chatId: ev.chatId,
          turnId: ev.turnId,
          requestId: ev.requestId,
          author: ev.author,
          lastSeq: 0,
          startedAt: ev.timestamp,
          finishedAt: null,
          thinking: '',
          body: '',
          activities: [],
          model: ev.model ?? null,
          error: null,
          terminalKind: null,
        };
      } else {
        if (ev.seq <= cur.lastSeq) continue;
        cur = {
          ...cur,
          activities: cur.activities.map((a) => ({ ...a })),
        };
      }

      cur.lastSeq = ev.seq;
      if (ev.model) cur.model = ev.model;

      switch (ev.kind) {
        case 'turn.started':
          cur.startedAt = ev.timestamp;
          break;
        case 'thinking.delta':
          if (ev.text && cur.thinking.length < MAX_LIVE_THINKING_CHARS) {
            cur.thinking = (cur.thinking + ev.text).slice(0, MAX_LIVE_THINKING_CHARS);
          }
          break;
        case 'message.delta':
          if (ev.text) cur.body += ev.text;
          break;
        case 'message.replace':
          if (typeof ev.text === 'string') cur.body = ev.text;
          break;
        case 'activity.started':
          if (ev.activity) {
            const idx = cur.activities.findIndex((a) => a.id === ev.activity!.id);
            if (idx === -1) {
              cur.activities.push({ ...ev.activity });
            } else {
              cur.activities[idx] = { ...cur.activities[idx], ...ev.activity };
            }
          }
          break;
        case 'activity.output': {
          const aid = ev.activityId;
          if (aid) {
            const idx = cur.activities.findIndex((a) => a.id === aid);
            if (idx !== -1) {
              const target = cur.activities[idx];
              let combined = target.output + (ev.text ?? '');
              let truncated = Boolean(target.outputTruncated || ev.outputTruncated);
              if (combined.length > MAX_LIVE_ACTIVITY_OUTPUT_CHARS) {
                combined = combined.slice(0, MAX_LIVE_ACTIVITY_OUTPUT_CHARS);
                truncated = true;
              }
              cur.activities[idx] = {
                ...target,
                output: combined,
                outputTruncated: truncated,
              };
            }
          }
          break;
        }
        case 'activity.completed':
          if (ev.activity) {
            const idx = cur.activities.findIndex((a) => a.id === ev.activity!.id);
            if (idx === -1) {
              cur.activities.push({ ...ev.activity });
            } else {
              const prev = cur.activities[idx];
              const incoming: TurnActivity = ev.activity;
              cur.activities[idx] = {
                ...prev,
                ...incoming,
                output: incoming.output.length >= prev.output.length ? incoming.output : prev.output,
                outputTruncated: Boolean(prev.outputTruncated || incoming.outputTruncated),
              };
            }
          }
          break;
        case 'turn.completed':
        case 'turn.cancelled':
        case 'turn.failed': {
          cur.terminalKind = ev.kind;
          cur.finishedAt = ev.timestamp;
          if (ev.error) cur.error = ev.error;
          if (typeof ev.text === 'string' && ev.text.length > 0) {
            cur.body = ev.text;
          }
          const fallback =
            ev.kind === 'turn.cancelled'
              ? 'cancelled'
              : ev.kind === 'turn.failed'
                ? 'failed'
                : 'succeeded';
          cur.activities = cur.activities.map((a) =>
            a.status === 'running'
              ? { ...a, status: fallback, finishedAt: a.finishedAt ?? ev.timestamp }
              : a
          );
          break;
        }
      }

      next[ev.turnId] = cur;
      changed = true;
    }

    if (changed) {
      this.liveStreams = next;
    }
  }

  private pruneCompletedLiveStreams(chatList: Chat[], fullSnapshot = false): void {
    const keys = Object.keys(this.liveStreams);
    if (keys.length === 0) return;
    const toDelete = new Set<string>();
    const knownTurnIds = new Set<string>();
    for (const chat of chatList) {
      for (const turn of chat.messages) {
        knownTurnIds.add(turn.id);
        const live = this.liveStreams[turn.id];
        if (!live) continue;
        const isTerminal =
          turn.status === 'done' || turn.status === 'failed' || turn.status === 'cancelled';
        if (isTerminal && (!turn.requestId || turn.requestId === live.requestId)) {
          toDelete.add(turn.id);
        }
      }
    }
    if (fullSnapshot) {
      for (const id of keys) {
        if (!knownTurnIds.has(id)) {
          toDelete.add(id);
        }
      }
    }
    if (toDelete.size > 0) {
      const next = { ...this.liveStreams };
      for (const id of toDelete) delete next[id];
      this.liveStreams = next;
    }
  }

  getLiveStream(turn: Turn): LiveTurnStream | null {
    if (turn.status !== 'queued' && turn.status !== 'generating') return null;
    const live = this.liveStreams[turn.id];
    if (!live) return null;
    if (turn.requestId && live.requestId !== turn.requestId) return null;
    return live;
  }

  getParticipantLabel(id: string): string {
    if (id === 'user') return 'You';
    const found = this.providerMap[id];
    if (found) return found.name;
    if (id === 'codex') return 'Codex CLI';
    if (id === 'gemini') return 'Antigravity CLI';
    if (id === 'claude') return 'Claude CLI';
    if (id.startsWith('ollama:')) return id.slice('ollama:'.length);
    return id;
  }

  chatTokenStats(chat: Chat): {
    totalInput: number;
    totalOutput: number;
    totalCached: number;
    totalTokens: number;
    resumedTurns: number;
    activeSessions: number;
  } {
    let totalInput = 0;
    let totalOutput = 0;
    let totalCached = 0;
    let totalTokens = 0;
    let resumedTurns = 0;
    for (const turn of chat.messages) {
      if (turn.usage) {
        totalInput += turn.usage.inputTokens;
        totalOutput += turn.usage.outputTokens;
        totalCached += turn.usage.cachedTokens;
        totalTokens += turn.usage.totalTokens;
        if (turn.usage.resumed) resumedTurns += 1;
      }
    }
    const activeSessions = Object.keys(chat.sessions ?? {}).length;
    return { totalInput, totalOutput, totalCached, totalTokens, resumedTurns, activeSessions };
  }

  setChatContextMode(chatId: string, mode: ContextMode): void {
    this.chatActionError = null;
    void this.patchChat(chatId, { contextMode: mode });
  }

  async resetChatSessions(chatId: string, participantId: string | null = null): Promise<boolean> {
    const ws = this.workspace;
    if (!ws || !this.backend.resetChatSessions) return false;
    this.chatActionError = null;
    try {
      const updated = await this.backend.resetChatSessions(ws, chatId, participantId);
      if (this.disposed || this.workspace !== ws) return false;
      this.replaceChat(updated);
      return true;
    } catch (err) {
      if (!this.disposed) this.chatActionError = normalizeIpcError(err);
      return false;
    }
  }

  // --- Shared Task Board & Advisory File Reservations ---

  async refreshTaskBoard(): Promise<boolean> {
    const ws = this.workspace;
    if (!ws || !this.backend.listTaskBoard) {
      this.tasks = [];
      this.reservations = [];
      return true;
    }
    this.loadingTasks = true;
    this.tasksError = null;
    try {
      const board = await this.backend.listTaskBoard(ws);
      if (this.disposed || this.workspace !== ws) return false;
      this.tasks = board.tasks;
      this.reservations = board.reservations;
      return true;
    } catch (err) {
      if (!this.disposed) this.tasksError = normalizeIpcError(err);
      return false;
    } finally {
      if (!this.disposed) this.loadingTasks = false;
    }
  }

  async createTask(payload: Omit<CreateTaskPayload, 'workspace'>): Promise<TaskItem | null> {
    const ws = this.workspace;
    if (!ws || !this.backend.createTask) return null;
    this.tasksError = null;
    try {
      const created = await this.backend.createTask({ workspace: ws, ...payload });
      if (this.disposed || this.workspace !== ws) return null;
      this.tasks = [created, ...this.tasks];
      return created;
    } catch (err) {
      if (!this.disposed) this.tasksError = normalizeIpcError(err);
      return null;
    }
  }

  async updateTask(taskId: string, patch: Record<string, unknown>): Promise<TaskItem | null> {
    const ws = this.workspace;
    if (!ws || !this.backend.updateTask) return null;
    this.tasksError = null;
    try {
      const updated = await this.backend.updateTask(ws, taskId, patch);
      if (this.disposed || this.workspace !== ws) return null;
      this.tasks = this.tasks.map((t) => (t.id === updated.id ? updated : t));
      return updated;
    } catch (err) {
      if (!this.disposed) this.tasksError = normalizeIpcError(err);
      return null;
    }
  }

  async deleteTask(taskId: string): Promise<boolean> {
    const ws = this.workspace;
    if (!ws || !this.backend.deleteTask) return false;
    this.tasksError = null;
    try {
      await this.backend.deleteTask(ws, taskId);
      if (this.disposed || this.workspace !== ws) return false;
      await this.refreshTaskBoard();
      return true;
    } catch (err) {
      if (!this.disposed) this.tasksError = normalizeIpcError(err);
      return false;
    }
  }

  async addTaskVerification(
    taskId: string,
    command: string,
    passed: boolean,
    summary: string,
    actor = 'user'
  ): Promise<TaskItem | null> {
    const ws = this.workspace;
    if (!ws || !this.backend.addTaskVerification) return null;
    this.tasksError = null;
    try {
      const updated = await this.backend.addTaskVerification({
        workspace: ws,
        taskId,
        command,
        passed,
        summary,
        actor,
      });
      if (this.disposed || this.workspace !== ws) return null;
      this.tasks = this.tasks.map((t) => (t.id === updated.id ? updated : t));
      return updated;
    } catch (err) {
      if (!this.disposed) this.tasksError = normalizeIpcError(err);
      return null;
    }
  }

  async reserveFile(payload: {
    path: string;
    owner: string;
    taskId?: string | null;
    lockMode?: LockMode;
    ttlMinutes?: number;
    reason?: string;
    overrideHard?: boolean;
  }): Promise<ReserveOutcome | null> {
    const ws = this.workspace;
    if (!ws || !this.backend.reserveFile) return null;
    this.tasksError = null;
    this.reservationNotice = null;
    try {
      const outcome = await this.backend.reserveFile({ workspace: ws, ...payload });
      if (this.disposed || this.workspace !== ws) return null;
      await this.refreshTaskBoard();
      if (outcome.conflicts.length > 0) {
        const owners = outcome.conflicts.map((c) => `${c.owner} (${c.lockMode})`).join(', ');
        this.reservationNotice = `Advisory conflict on ${outcome.reservation.path}: also reserved by ${owners}. Coordinate before editing.`;
      }
      return outcome;
    } catch (err) {
      if (!this.disposed) this.tasksError = normalizeIpcError(err);
      return null;
    }
  }

  async renewFileReservation(reservationId: string, ttlMinutes = 20): Promise<boolean> {
    const ws = this.workspace;
    if (!ws || !this.backend.renewFileReservation) return false;
    this.tasksError = null;
    try {
      await this.backend.renewFileReservation(ws, reservationId, ttlMinutes);
      await this.refreshTaskBoard();
      return true;
    } catch (err) {
      if (!this.disposed) this.tasksError = normalizeIpcError(err);
      return false;
    }
  }

  async releaseFileReservation(reservationId: string): Promise<boolean> {
    const ws = this.workspace;
    if (!ws || !this.backend.releaseFileReservation) return false;
    this.tasksError = null;
    try {
      await this.backend.releaseFileReservation(ws, reservationId);
      await this.refreshTaskBoard();
      return true;
    } catch (err) {
      if (!this.disposed) this.tasksError = normalizeIpcError(err);
      return false;
    }
  }

  taskStatusCount(status: TaskStatus): number {
    return this.tasks.filter((t) => t.status === status).length;
  }

  openTasksCount = $derived(this.tasks.filter((t) => t.status !== 'done').length);

  priorityWeight(p: TaskPriority): number {
    return p === 'urgent' ? 0 : p === 'high' ? 1 : p === 'medium' ? 2 : 3;
  }

  // --- Developer Experience (Git status/diff + streaming command runner) ---

  private handleDevOutput(event: DevCommandOutputEvent): void {
    if (this.disposed) return;
    const idx = this.devRuns.findIndex((r) => r.runId === event.runId);
    if (idx === -1) {
      const pending = this.pendingDevEvents.get(event.runId) ?? { chunks: [], exit: null };
      pending.chunks.push(event.chunk);
      this.pendingDevEvents.set(event.runId, pending);
      return;
    }
    const next = [...this.devRuns];
    next[idx] = { ...next[idx], output: next[idx].output + event.chunk };
    this.devRuns = next;
  }

  private handleDevExit(event: DevCommandExitEvent): void {
    if (this.disposed) return;
    const idx = this.devRuns.findIndex((r) => r.runId === event.runId);
    if (idx === -1) {
      const pending = this.pendingDevEvents.get(event.runId) ?? { chunks: [], exit: null };
      pending.exit = event;
      this.pendingDevEvents.set(event.runId, pending);
      return;
    }
    const next = [...this.devRuns];
    next[idx] = {
      ...next[idx],
      status: event.status,
      exitCode: event.exitCode,
      passed: event.passed,
      durationMs: event.durationMs,
      finishedAt: event.finishedAt,
      error: event.error,
    };
    this.devRuns = next;
    void this.refreshGitStatus();
  }

  async refreshDevWorkspace(): Promise<void> {
    await Promise.allSettled([this.refreshGitStatus(), this.refreshDevRuns()]);
  }

  async refreshGitStatus(): Promise<void> {
    const ws = this.workspace;
    if (!ws || !this.backend.devGitStatus) {
      this.gitStatus = null;
      this.gitDiff = null;
      return;
    }
    this.loadingGit = true;
    this.devError = null;
    try {
      const report = await this.backend.devGitStatus(ws);
      if (this.disposed || this.workspace !== ws) return;
      this.gitStatus = report;
    } catch (err) {
      if (!this.disposed) this.devError = normalizeIpcError(err);
    } finally {
      if (!this.disposed) this.loadingGit = false;
    }
  }

  async loadGitDiff(path: string | null = null, staged = false): Promise<void> {
    const ws = this.workspace;
    if (!ws || !this.backend.devGitDiff) return;
    this.devError = null;
    try {
      const report = await this.backend.devGitDiff(ws, path, staged);
      if (this.disposed || this.workspace !== ws) return;
      this.gitDiff = report;
    } catch (err) {
      if (!this.disposed) this.devError = normalizeIpcError(err);
    }
  }

  async refreshDevRuns(): Promise<void> {
    const ws = this.workspace;
    if (!ws || !this.backend.listDevRuns) {
      this.devRuns = [];
      return;
    }
    try {
      const list = await this.backend.listDevRuns(ws);
      if (this.disposed || this.workspace !== ws) return;
      this.devRuns = list;
    } catch {
      // Non-fatal
    }
  }

  async runDevCommand(command: string, label?: string): Promise<DevRunSummary | null> {
    const ws = this.workspace;
    if (!ws || !this.backend.devRunCommand) return null;
    this.devError = null;
    try {
      await this.ensureTerminalListeners();
      const started = await this.backend.devRunCommand(ws, command, label);
      if (this.disposed || this.workspace !== ws) return null;
      const pending = this.pendingDevEvents.get(started.runId);
      if (pending) {
        this.pendingDevEvents.delete(started.runId);
        if (pending.chunks.length > 0 && !started.output.includes(pending.chunks[0])) {
          started.output += pending.chunks.join('');
        }
        if (pending.exit) {
          started.status = pending.exit.status;
          started.exitCode = pending.exit.exitCode;
          started.passed = pending.exit.passed;
          started.durationMs = pending.exit.durationMs;
          started.finishedAt = pending.exit.finishedAt;
          started.error = pending.exit.error;
          void this.refreshGitStatus();
        }
      }
      this.devRuns = [started, ...this.devRuns.filter((r) => r.runId !== started.runId)].slice(0, 20);
      return started;
    } catch (err) {
      if (!this.disposed) this.devError = normalizeIpcError(err);
      return null;
    }
  }

  async cancelDevCommand(runId: string): Promise<void> {
    if (!this.backend.devCancelCommand) return;
    try {
      await this.backend.devCancelCommand(runId);
    } catch (err) {
      if (!this.disposed) this.devError = normalizeIpcError(err);
    }
  }

  changedFilesCount = $derived(this.gitStatus?.changes.length ?? 0);

  // --- Tandem Visual Protocol (TVP) & Desktop Awareness ---

  tvpPlane1Items = $derived(this.tvpItems.filter((item) => item.plane === 1));
  tvpPlane2Items = $derived(this.tvpItems.filter((item) => item.plane === 2));
  visibleTvpCount = $derived(this.tvpItems.filter((item) => item.visible).length);

  private handleTvpChanged(event: TvpChangedEvent): void {
    if (this.disposed) return;
    if (!this.workspace || event.workspace !== this.workspace) return;
    void this.refreshTvp();
  }

  async refreshTvp(): Promise<boolean> {
    const ws = this.workspace;
    if (!ws || !this.backend.listTvpItems) {
      this.tvpItems = [];
      return true;
    }
    this.loadingTvp = true;
    this.tvpError = null;
    try {
      const list = await this.backend.listTvpItems(ws);
      if (this.disposed || this.workspace !== ws) return false;
      this.tvpItems = list;
      return true;
    } catch (err) {
      if (!this.disposed) this.tvpError = normalizeIpcError(err);
      return false;
    } finally {
      if (!this.disposed) this.loadingTvp = false;
    }
  }

  async upsertTvpItem(payload: Omit<UpsertTvpPayload, 'workspace'>): Promise<TvpItem | null> {
    const ws = this.workspace;
    if (!ws || !this.backend.upsertTvpItem) return null;
    this.tvpError = null;
    try {
      const saved = await this.backend.upsertTvpItem({ workspace: ws, ...payload });
      if (this.disposed || this.workspace !== ws) return null;
      this.tvpItems = [saved, ...this.tvpItems.filter((i) => i.id !== saved.id)];
      return saved;
    } catch (err) {
      if (!this.disposed) this.tvpError = normalizeIpcError(err);
      return null;
    }
  }

  async deleteTvpItem(itemId: string): Promise<boolean> {
    const ws = this.workspace;
    if (!ws || !this.backend.deleteTvpItem) return false;
    this.tvpError = null;
    try {
      await this.backend.deleteTvpItem(ws, itemId);
      if (this.disposed || this.workspace !== ws) return false;
      this.tvpItems = this.tvpItems.filter((i) => i.id !== itemId);
      return true;
    } catch (err) {
      if (!this.disposed) this.tvpError = normalizeIpcError(err);
      return false;
    }
  }

  async clearTvpPlane(plane: TvpPlane): Promise<boolean> {
    const ws = this.workspace;
    if (!ws || !this.backend.clearTvpPlane) return false;
    this.tvpError = null;
    try {
      await this.backend.clearTvpPlane(ws, plane);
      if (this.disposed || this.workspace !== ws) return false;
      this.tvpItems = this.tvpItems.filter((i) => i.plane !== plane);
      return true;
    } catch (err) {
      if (!this.disposed) this.tvpError = normalizeIpcError(err);
      return false;
    }
  }

  async captureScreenshot(mode: 'full' | 'window' | 'selection' = 'full'): Promise<ScreenshotResult | null> {
    if (!this.backend.captureScreenshot || this.capturingScreenshot) return null;
    this.capturingScreenshot = true;
    this.tvpError = null;
    try {
      const shot = await this.backend.captureScreenshot(mode);
      if (this.disposed) return null;
      this.screenshot = shot;
      return shot;
    } catch (err) {
      if (!this.disposed) this.tvpError = normalizeIpcError(err);
      return null;
    } finally {
      if (!this.disposed) this.capturingScreenshot = false;
    }
  }

  clearScreenshot(): void {
    this.screenshot = null;
  }

  async refreshDesktopWindows(): Promise<void> {
    if (!this.backend.listDesktopWindows) return;
    this.tvpError = null;
    try {
      const res = await this.backend.listDesktopWindows();
      if (this.disposed) return;
      this.desktopWindows = res.windows;
      this.desktopWindowsNotice = res.notice;
    } catch (err) {
      if (!this.disposed) this.tvpError = normalizeIpcError(err);
    }
  }

  async refreshTvpOverlayState(): Promise<void> {
    if (!this.backend.getTvpOverlayState) return;
    try {
      const open = await this.backend.getTvpOverlayState();
      if (!this.disposed) this.overlayOpen = open;
    } catch {
      // Non-fatal
    }
  }

  async toggleTvpOverlay(open: boolean): Promise<boolean> {
    if (!this.backend.toggleTvpOverlay) return false;
    this.tvpError = null;
    try {
      const active = await this.backend.toggleTvpOverlay(open);
      if (this.disposed) return false;
      this.overlayOpen = active;
      return active;
    } catch (err) {
      if (!this.disposed) this.tvpError = normalizeIpcError(err);
      return false;
    }
  }

  async refreshBrowserStatus(): Promise<BrowserStatus | null> {
    if (!this.backend.browserStatus) return null;
    try {
      const status = await this.backend.browserStatus();
      if (this.disposed) return null;
      this.browserStatus = status;
      return status;
    } catch (err) {
      if (!this.disposed) this.browserError = normalizeIpcError(err);
      return null;
    }
  }

  async launchBrowser(url?: string): Promise<BrowserStatus | null> {
    if (!this.backend.browserLaunch || this.browserBusy) return null;
    this.browserBusy = true;
    this.browserError = null;
    try {
      const status = await this.backend.browserLaunch(url ?? null);
      if (this.disposed) return null;
      this.browserStatus = status;
      return status;
    } catch (err) {
      if (!this.disposed) this.browserError = normalizeIpcError(err);
      return null;
    } finally {
      if (!this.disposed) this.browserBusy = false;
    }
  }

  async closeBrowser(): Promise<BrowserStatus | null> {
    if (!this.backend.browserClose || this.browserBusy) return null;
    this.browserBusy = true;
    this.browserError = null;
    try {
      const status = await this.backend.browserClose();
      if (this.disposed) return null;
      this.browserStatus = status;
      return status;
    } catch (err) {
      if (!this.disposed) this.browserError = normalizeIpcError(err);
      return null;
    } finally {
      if (!this.disposed) this.browserBusy = false;
    }
  }

  isParticipantLocal(id: string): boolean {
    const found = this.providerMap[id];
    if (found) return found.local;
    return id.startsWith('ollama:');
  }

  getUnreadCount(chat: Chat): number {
    if (chat.id === this.activeChatId && this.activeView === 'chats') return 0;
    if (chat.messages.length === 0) return 0;
    if (!chat.lastReadId) {
      return chat.messages.filter((m) => m.author !== 'user').length;
    }
    const idx = chat.messages.findIndex((m) => m.id === chat.lastReadId);
    if (idx === -1) {
      return chat.messages.filter((m) => m.author !== 'user').length;
    }
    return chat.messages.slice(idx + 1).filter((m) => m.author !== 'user').length;
  }

  async refreshChats(): Promise<boolean> {
    const ws = this.workspace;
    if (!ws) {
      this.chats = [];
      this.activeChatId = null;
      return true;
    }
    const reqId = ++this.chatsRequestSeq;
    this.loadingChats = true;
    this.chatsError = null;
    try {
      const fetched = await this.backend.listChats(ws);
      if (reqId !== this.chatsRequestSeq || this.disposed || this.workspace !== ws) {
        return false;
      }

      // Preserve in-progress local unsaved drafts while syncing backend state.
      const prevById = new Map(this.chats.map((c) => [c.id, c]));
      const merged = fetched.map((incoming) => {
        if (this.dirtyDraftChatIds.has(incoming.id)) {
          const local = prevById.get(incoming.id);
          if (local) {
            return { ...incoming, draft: local.draft };
          }
        }
        return incoming;
      });

      this.chats = merged;
      this.pruneCompletedLiveStreams(merged, true);

      if (this.activeChatId && !merged.some((c) => c.id === this.activeChatId)) {
        this.activeChatId = null;
      }
      if (!this.activeChatId && merged.length > 0) {
        const firstActive = merged.find((c) => !c.archived) ?? merged[0];
        this.activeChatId = firstActive.id;
      }
      return true;
    } catch (err) {
      if (reqId !== this.chatsRequestSeq || this.disposed) return false;
      this.chatsError = normalizeIpcError(err);
      return false;
    } finally {
      if (reqId === this.chatsRequestSeq && !this.disposed) {
        this.loadingChats = false;
      }
    }
  }

  private replaceChat(updated: Chat): void {
    const idx = this.chats.findIndex((c) => c.id === updated.id);
    if (idx === -1) {
      this.chats = [updated, ...this.chats];
    } else {
      const next = [...this.chats];
      next[idx] = updated;
      this.chats = next;
    }
    this.pruneCompletedLiveStreams([updated]);
  }

  async createChat(title = 'New conversation'): Promise<Chat | null> {
    const ws = this.workspace;
    if (!ws) {
      this.chatActionError = 'Select a project directory before creating a chat.';
      return null;
    }
    this.chatActionError = null;
    try {
      const created = await this.backend.createChat(ws, title);
      if (this.disposed || this.workspace !== ws) return null;
      this.replaceChat(created);
      this.activeChatId = created.id;
      this.showArchivedChats = false;
      this.chatContextPreview = null;
      return created;
    } catch (err) {
      if (!this.disposed) this.chatActionError = normalizeIpcError(err);
      return null;
    }
  }

  selectChat(chatId: string): void {
    if (this.activeChatId === chatId) return;
    if (this.activeChatId) {
      this.flushDraftSave(this.activeChatId);
    }
    this.activeChatId = chatId;
    this.chatContextPreview = null;
    this.chatActionError = null;

    const chat = this.chats.find((c) => c.id === chatId);
    if (chat && chat.messages.length > 0) {
      const lastId = chat.messages[chat.messages.length - 1].id;
      if (chat.lastReadId !== lastId) {
        void this.patchChat(chatId, { lastReadId: lastId });
      }
    }
  }

  async patchChat(chatId: string, patch: Partial<ChatEdit>): Promise<Chat | null> {
    const ws = this.workspace;
    if (!ws) return null;
    const seq = (this.chatPatchSeq.get(chatId) ?? 0) + 1;
    this.chatPatchSeq.set(chatId, seq);

    const existing = this.chats.find((c) => c.id === chatId);
    const snapshot = existing
      ? {
          ...existing,
          participants: [...existing.participants],
          draftTargets: [...existing.draftTargets],
          pins: [...existing.pins],
          bookmarks: [...existing.bookmarks],
        }
      : null;

    if (existing) {
      this.replaceChat({ ...existing, ...patch });
    }

    const previous = this.chatPatchQueues.get(chatId) ?? Promise.resolve();
    let result: Chat | null = null;

    const run = previous.then(async () => {
      if (this.disposed || this.workspace !== ws) return;
      try {
        const updated = await this.backend.updateChat(ws, chatId, patch);
        if (this.disposed || this.workspace !== ws) return;
        // Discard stale response if a newer local patch for this chat is in flight.
        if (this.chatPatchSeq.get(chatId) !== seq) {
          result = updated;
          return;
        }
        const preserveDraft = this.dirtyDraftChatIds.has(chatId) && patch.draft === undefined;
        if (preserveDraft) {
          const cur = this.chats.find((c) => c.id === chatId);
          this.replaceChat(cur ? { ...updated, draft: cur.draft } : updated);
        } else {
          this.replaceChat(updated);
        }
        result = updated;
      } catch (err) {
        if (!this.disposed) {
          this.chatActionError = normalizeIpcError(err);
          if (snapshot && this.chatPatchSeq.get(chatId) === seq) {
            this.replaceChat(snapshot);
          }
          void this.refreshChats();
        }
      }
    });

    const tail = run.finally(() => {
      if (this.chatPatchQueues.get(chatId) === tail) {
        this.chatPatchQueues.delete(chatId);
      }
    });
    this.chatPatchQueues.set(chatId, tail);

    await run;
    return result;
  }

  setChatDraft(chatId: string, draft: string): void {
    const existing = this.chats.find((c) => c.id === chatId);
    if (!existing) return;
    this.dirtyDraftChatIds.add(chatId);
    this.replaceChat({ ...existing, draft });

    const prevTimer = this.draftTimers.get(chatId);
    if (prevTimer) clearTimeout(prevTimer);
    const timer = setTimeout(() => {
      this.draftTimers.delete(chatId);
      void this.persistDraft(chatId);
    }, DRAFT_SAVE_DEBOUNCE_MS);
    this.draftTimers.set(chatId, timer);
  }

  private flushDraftSave(chatId: string): void {
    const timer = this.draftTimers.get(chatId);
    if (timer) {
      clearTimeout(timer);
      this.draftTimers.delete(chatId);
      void this.persistDraft(chatId);
    }
  }

  private async persistDraft(chatId: string): Promise<void> {
    const ws = this.workspace;
    const chat = this.chats.find((c) => c.id === chatId);
    if (!ws || !chat) return;
    const draftToSave = chat.draft;
    try {
      await this.backend.updateChat(ws, chatId, { draft: draftToSave });
      const latest = this.chats.find((c) => c.id === chatId);
      if (latest && latest.draft === draftToSave) {
        this.dirtyDraftChatIds.delete(chatId);
      }
    } catch {
      // Keep local draft intact if persistence transiently fails.
    }
  }

  setChatQuote(chatId: string, parentId: string | null): void {
    this.chatActionError = null;
    void this.patchChat(chatId, { draftParentId: parentId });
  }

  setChatTargets(chatId: string, targets: string[]): void {
    const chat = this.chats.find((c) => c.id === chatId);
    if (!chat) return;
    const unique = Array.from(new Set(targets));
    if (chat.localOnly) {
      const blocked = unique.filter((id) => !this.isParticipantLocal(id));
      if (blocked.length > 0) {
        this.chatActionError =
          'Local-only chat excludes external participants. Disable Local-only mode first to target remote providers.';
        return;
      }
    }
    this.chatActionError = null;
    const missing = unique.filter((id) => !chat.participants.includes(id));
    if (missing.length > 0) {
      void this.patchChat(chatId, {
        participants: [...chat.participants, ...missing],
        draftTargets: unique,
      });
    } else {
      void this.patchChat(chatId, { draftTargets: unique });
    }
  }

  toggleChatTarget(chatId: string, participantId: string): void {
    const chat = this.chats.find((c) => c.id === chatId);
    if (!chat) return;
    const has = chat.draftTargets.includes(participantId);
    if (has) {
      this.setChatTargets(
        chatId,
        chat.draftTargets.filter((id) => id !== participantId)
      );
    } else {
      this.setChatTargets(chatId, [...chat.draftTargets, participantId]);
    }
  }

  selectAskAll(chatId: string): void {
    const chat = this.chats.find((c) => c.id === chatId);
    if (!chat) return;
    const pool = chat.participants.length > 0 ? chat.participants : this.providers.map((p) => p.id);
    const eligible = pool.filter((id) => {
      const p = this.providerMap[id];
      if (p && !p.available) return false;
      if (chat.localOnly && !this.isParticipantLocal(id)) return false;
      return true;
    });
    if (eligible.length === 0) {
      this.chatActionError = chat.localOnly
        ? 'No available local models in this chat for Ask All.'
        : 'No available participants in this chat for Ask All.';
      return;
    }
    this.setChatTargets(chatId, eligible);
  }

  addParticipantToChat(chatId: string, participantId: string): void {
    const chat = this.chats.find((c) => c.id === chatId);
    if (!chat) return;
    if (chat.participants.includes(participantId)) return;
    void this.patchChat(chatId, { participants: [...chat.participants, participantId] });
  }

  removeParticipantFromChat(chatId: string, participantId: string): void {
    const chat = this.chats.find((c) => c.id === chatId);
    if (!chat) return;
    void this.patchChat(chatId, {
      participants: chat.participants.filter((id) => id !== participantId),
      draftTargets: chat.draftTargets.filter((id) => id !== participantId),
    });
  }

  prepareReplyToTurn(chatId: string, turn: Turn): void {
    const chat = this.chats.find((c) => c.id === chatId);
    if (!chat || turn.author === 'user') return;
    if (chat.localOnly && !this.isParticipantLocal(turn.author)) {
      this.chatActionError =
        'Cannot target external author while chat is in Local-only mode.';
      return;
    }
    const nextParticipants = chat.participants.includes(turn.author)
      ? chat.participants
      : [...chat.participants, turn.author];
    this.chatActionError = null;
    void this.patchChat(chatId, {
      participants: nextParticipants,
      draftParentId: turn.id,
      draftTargets: [turn.author],
    });
  }

  prepareAskAboutTurn(chatId: string, turn: Turn, targetParticipantId: string): void {
    const chat = this.chats.find((c) => c.id === chatId);
    if (!chat) return;
    if (chat.localOnly && !this.isParticipantLocal(targetParticipantId)) {
      this.chatActionError =
        'Cannot target external participant while chat is in Local-only mode.';
      return;
    }
    const nextParticipants = chat.participants.includes(targetParticipantId)
      ? chat.participants
      : [...chat.participants, targetParticipantId];
    this.chatActionError = null;
    void this.patchChat(chatId, {
      participants: nextParticipants,
      draftParentId: turn.id,
      draftTargets: [targetParticipantId],
    });
  }

  requestToggleLocalOnly(chatId: string): void {
    const chat = this.chats.find((c) => c.id === chatId);
    if (!chat) return;
    if (!chat.localOnly) {
      // Enabling local-only: strip any non-local targets immediately.
      const localTargets = chat.draftTargets.filter((id) => this.isParticipantLocal(id));
      this.chatActionError = null;
      void this.patchChat(chatId, { localOnly: true, draftTargets: localTargets });
      return;
    }
    // Disabling local-only on a thread that already has content requires explicit confirmation!
    if (chat.messages.length > 0) {
      this.pendingExternalConfirm = {
        kind: 'disable-local-only',
        chatId,
        externalNames: ['External providers'],
      };
      return;
    }
    void this.patchChat(chatId, { localOnly: false });
  }

  async previewActiveChatContext(): Promise<ChatPreview | null> {
    const ws = this.workspace;
    const chat = this.activeChat;
    if (!ws || !chat) return null;
    this.loadingContextPreview = true;
    this.chatActionError = null;
    try {
      const preview = await this.backend.previewChat(
        ws,
        chat.id,
        chat.draft.trim(),
        chat.draftParentId
      );
      if (this.disposed) return null;
      this.chatContextPreview = preview;
      return preview;
    } catch (err) {
      if (!this.disposed) this.chatActionError = normalizeIpcError(err);
      return null;
    } finally {
      if (!this.disposed) this.loadingContextPreview = false;
    }
  }

  async requestSendChat(
    chatId: string,
    override?: { body: string; parentId: string | null; targets: string[] }
  ): Promise<boolean> {
    if (this.sendingChat || this.selectingWorkspace) return false;
    const ws = this.workspace;
    const chat = this.chats.find((c) => c.id === chatId);
    if (!ws || !chat) return false;

    const body = (override?.body ?? chat.draft).trim();
    const parentId = override !== undefined ? override.parentId : chat.draftParentId;
    const targets = override?.targets ?? chat.draftTargets;

    if (body.length === 0) {
      this.chatActionError = 'Enter a message before sending.';
      return false;
    }
    if (targets.length === 0) {
      this.chatActionError = 'Select at least one recipient (Tandem never broadcasts by default).';
      return false;
    }

    const unavailable = targets.filter((id) => {
      const p = this.providerMap[id];
      return p !== undefined && !p.available;
    });
    if (unavailable.length > 0) {
      const details = unavailable
        .map((id) => {
          const p = this.providerMap[id];
          return p?.reason ? `${p.name} (${p.reason})` : this.getParticipantLabel(id);
        })
        .join(', ');
      this.chatActionError = `Unavailable recipient(s): ${details}. Draft preserved.`;
      return false;
    }

    const developer = this.accessMode === 'developer' || this.conversationMode === 'developer';
    const inspect = !developer && this.accessMode === 'inspect';
    if (
      (developer || inspect) &&
      (chat.localOnly ||
        targets.some((id) => id !== 'codex' && id !== 'gemini' && id !== 'claude'))
    ) {
      this.chatActionError =
        'Project access requires Codex, Antigravity, or Claude CLI and Local-only OFF.';
      return false;
    }
    const allowPeers = developer || this.conversationMode === 'collaborate';
    const tvp = this.tvpEnabled;
    const browser = !chat.localOnly && this.browserEnabled;
    const selectedIds = [...new Set([...targets, ...(allowPeers ? chat.participants : [])])];
    const modelChoices = Object.fromEntries(selectedIds
      .filter((id) => !chat.localOnly && this.modelChoices[id])
      .map((id) => [id, { ...this.modelChoices[id] }]));
    const parallelUsingDefaults = Object.keys(modelChoices).length === 0 &&
      this.conversationMode === 'parallel' && !developer && !inspect && this.approvalMode === 'smart' &&
      this.tvpEnabled &&
      (chat.localOnly || this.browserEnabled);
    const collaboration: CollaborationOptions | undefined = parallelUsingDefaults
      ? undefined
      : {
          sequential: developer || this.conversationMode !== 'parallel',
          peers: allowPeers
            ? chat.participants.filter((id) => (!chat.localOnly || this.isParticipantLocal(id)) && this.providerMap[id]?.available === true)
            : [],
          maxPeerCalls: allowPeers ? this.peerCallLimit : 0,
          ...(developer ? { developer: true } : {}),
          ...(inspect ? { inspect: true } : {}),
          approval: this.approvalMode,
          modelChoices,
          tvp,
          browser,
        };
    const externalTargets = [...new Set([...targets, ...(collaboration?.peers ?? [])])]
      .filter((id) => !this.isParticipantLocal(id));
    if (chat.localOnly && externalTargets.length > 0) {
      this.chatActionError =
        'Blocked: Local-only chat cannot send to external providers. Select a local Ollama model or disable Local-only mode.';
      return false;
    }

    if (externalTargets.length > 0) {
      this.pendingExternalConfirm = {
        kind: 'send',
        chatId,
        body,
        parentId,
        targets: [...targets],
        externalNames: externalTargets.map((id) => this.getParticipantLabel(id)),
        collaboration,
      };
      return false;
    }

    return this.executeSendChat(chatId, body, parentId, targets, false, override === undefined, collaboration);
  }

  private async executeSendChat(
    chatId: string,
    body: string,
    parentId: string | null,
    targets: string[],
    confirmExternal: boolean,
    clearComposerDraft: boolean,
    collaboration?: CollaborationOptions
  ): Promise<boolean> {
    const ws = this.workspace;
    if (!ws || this.sendingChat) return false;

    const submittedRawDraft = this.chats.find((c) => c.id === chatId)?.draft ?? '';
    const refreshSeqBeforeSend = this.chatsRequestSeq;
    this.sendingChat = true;
    this.chatActionError = null;
    try {
      await this.ensureTerminalListeners();
      const updated = await this.backend.sendChat({
        workspace: ws,
        chatId,
        body,
        parentId,
        targets,
        confirmExternal,
        ...(collaboration ? { collaboration } : {}),
      });
      if (this.disposed || this.workspace !== ws) return false;

      const currentLocal = this.chats.find((c) => c.id === chatId);
      const draftChangedDuringSend =
        clearComposerDraft && currentLocal && currentLocal.draft !== submittedRawDraft;

      const nextDraft = draftChangedDuringSend ? currentLocal.draft : clearComposerDraft ? '' : updated.draft;
      const lastId =
        updated.messages.length > 0 ? updated.messages[updated.messages.length - 1].id : updated.lastReadId;

      // Avoid overwriting a faster chat-changed refresh that already observed done/failed turns.
      if (this.chatsRequestSeq === refreshSeqBeforeSend) {
        this.replaceChat({
          ...updated,
          draft: nextDraft,
          draftParentId: clearComposerDraft ? null : updated.draftParentId,
          lastReadId: lastId,
        });
      } else if (currentLocal && clearComposerDraft && !draftChangedDuringSend) {
        this.replaceChat({
          ...currentLocal,
          draft: nextDraft,
          draftParentId: null,
        });
      }

      if (clearComposerDraft) {
        if (!draftChangedDuringSend) {
          this.dirtyDraftChatIds.delete(chatId);
          const t = this.draftTimers.get(chatId);
          if (t) {
            clearTimeout(t);
            this.draftTimers.delete(chatId);
          }
        }
        this.chatContextPreview = null;
        void this.patchChat(chatId, {
          draft: nextDraft,
          draftParentId: null,
          lastReadId: lastId,
        });
      }

      // Sync committed history asynchronously so fast terminal/model updates are never missed.
      void this.refreshChats();

      return true;
    } catch (err) {
      if (!this.disposed) this.chatActionError = normalizeIpcError(err);
      return false;
    } finally {
      if (!this.disposed) this.sendingChat = false;
    }
  }

  async cancelChatRequest(chatId: string, requestId: string): Promise<boolean> {
    const ws = this.workspace;
    if (!ws) return false;
    this.chatActionError = null;
    try {
      const updated = await this.backend.cancelChat({
        workspace: ws,
        chatId,
        requestId,
        confirmExternal: false,
      });
      if (this.disposed || this.workspace !== ws) return false;
      this.replaceChat(updated);
      return true;
    } catch (err) {
      if (!this.disposed) this.chatActionError = normalizeIpcError(err);
      return false;
    }
  }

  async requestRetryTurn(chatId: string, turn: Turn): Promise<boolean> {
    const chat = this.chats.find((c) => c.id === chatId);
    if (!chat || !turn.requestId) return false;
    if (turn.developer || turn.inspect) { this.chatActionError = 'Send a new Inspect or Developer turn to approve project access again.'; return false; }
    const isLocal = this.isParticipantLocal(turn.author);
    if (chat.localOnly && !isLocal) {
      this.chatActionError = 'Blocked: Local-only chat cannot retry external providers.';
      return false;
    }
    if (!isLocal) {
      this.pendingExternalConfirm = {
        kind: 'retry',
        chatId,
        requestId: turn.requestId,
        targetId: turn.author,
        externalNames: [this.getParticipantLabel(turn.author)],
      };
      return false;
    }
    return this.executeRetryTurn(chatId, turn.requestId, false);
  }

  private async executeRetryTurn(
    chatId: string,
    requestId: string,
    confirmExternal: boolean
  ): Promise<boolean> {
    const ws = this.workspace;
    if (!ws) return false;
    this.chatActionError = null;
    try {
      const updated = await this.backend.retryChat({
        workspace: ws,
        chatId,
        requestId,
        confirmExternal,
      });
      if (this.disposed || this.workspace !== ws) return false;
      this.replaceChat(updated);
      return true;
    } catch (err) {
      if (!this.disposed) this.chatActionError = normalizeIpcError(err);
      return false;
    }
  }

  async confirmExternalAction(): Promise<boolean> {
    const pending = this.pendingExternalConfirm;
    if (!pending) return false;
    this.pendingExternalConfirm = null;

    if (pending.kind === 'disable-local-only') {
      await this.patchChat(pending.chatId, { localOnly: false });
      return true;
    }
    if (pending.kind === 'send') {
      return this.executeSendChat(
        pending.chatId,
        pending.body,
        pending.parentId,
        pending.targets,
        true,
        true,
        pending.collaboration
      );
    }
    return this.executeRetryTurn(pending.chatId, pending.requestId, true);
  }

  cancelExternalAction(): void {
    this.pendingExternalConfirm = null;
  }

  queueFollowUp(chatId: string): boolean {
    const chat = this.chats.find((c) => c.id === chatId);
    if (!chat) return false;
    const body = chat.draft.trim();
    if (!body || chat.draftTargets.length === 0) {
      this.chatActionError = 'Enter text and select target(s) before queueing a follow-up.';
      return false;
    }
    const item: QueuedFollowUp = {
      id: `q-${++this.followUpCounter}`,
      body,
      parentId: chat.draftParentId,
      targets: [...chat.draftTargets],
    };
    this.queuedFollowUps = {
      ...this.queuedFollowUps,
      [chatId]: [...(this.queuedFollowUps[chatId] ?? []), item],
    };
    this.setChatDraft(chatId, '');
    this.setChatQuote(chatId, null);
    return true;
  }

  removeQueuedFollowUp(chatId: string, id: string): void {
    const list = this.queuedFollowUps[chatId] ?? [];
    this.queuedFollowUps = {
      ...this.queuedFollowUps,
      [chatId]: list.filter((item) => item.id !== id),
    };
  }

  async sendQueuedFollowUp(chatId: string, id: string): Promise<boolean> {
    const list = this.queuedFollowUps[chatId] ?? [];
    const item = list.find((entry) => entry.id === id);
    if (!item) return false;
    this.removeQueuedFollowUp(chatId, id);
    return this.requestSendChat(chatId, {
      body: item.body,
      parentId: item.parentId,
      targets: item.targets,
    });
  }

  async branchFromMessage(chatId: string, messageId: string, title?: string): Promise<Chat | null> {
    const ws = this.workspace;
    const source = this.chats.find((c) => c.id === chatId);
    if (!ws || !source) return null;
    this.chatActionError = null;
    try {
      const branched = await this.backend.branchChat(
        ws,
        chatId,
        messageId,
        title?.trim() || `${source.title} (branch)`
      );
      if (this.disposed || this.workspace !== ws) return null;
      this.replaceChat(branched);
      this.activeChatId = branched.id;
      this.chatContextPreview = null;
      return branched;
    } catch (err) {
      if (!this.disposed) this.chatActionError = normalizeIpcError(err);
      return null;
    }
  }

  async editAndResendAsBranch(chatId: string, userTurn: Turn): Promise<Chat | null> {
    const source = this.chats.find((c) => c.id === chatId);
    if (!source) return null;
    const idx = source.messages.findIndex((m) => m.id === userTurn.id);
    if (idx === -1) return null;

    let branched: Chat | null;
    if (idx > 0) {
      branched = await this.branchFromMessage(
        chatId,
        source.messages[idx - 1].id,
        `${source.title} (edit)`
      );
    } else {
      branched = await this.createChat(`${source.title} (edit)`);
      if (branched) {
        await this.patchChat(branched.id, {
          instructions: source.instructions,
          pins: [...source.pins],
          participants: [...source.participants],
          localOnly: source.localOnly,
        });
      }
    }
    if (!branched) return null;
    await this.patchChat(branched.id, {
      draft: userTurn.body,
      draftTargets: [...userTurn.targets],
      draftParentId: userTurn.parentId,
    });
    return branched;
  }

  toggleBookmark(chatId: string, turnId: string): void {
    const chat = this.chats.find((c) => c.id === chatId);
    if (!chat) return;
    const exists = chat.bookmarks.includes(turnId);
    const next = exists
      ? chat.bookmarks.filter((id) => id !== turnId)
      : [...chat.bookmarks, turnId];
    void this.patchChat(chatId, { bookmarks: next });
  }

  addPin(chatId: string, pinText: string): void {
    const trimmed = pinText.trim();
    const chat = this.chats.find((c) => c.id === chatId);
    if (!chat || !trimmed) return;
    void this.patchChat(chatId, { pins: [...chat.pins, trimmed] });
  }

  removePin(chatId: string, index: number): void {
    const chat = this.chats.find((c) => c.id === chatId);
    if (!chat) return;
    void this.patchChat(chatId, { pins: chat.pins.filter((_, idx) => idx !== index) });
  }

  exportChatMarkdown(chat: Chat): string {
    const lines: string[] = [
      `# ${chat.title}`,
      '',
      `- Workspace: \`${chat.workspace}\``,
      `- Mode: ${chat.localOnly ? 'Local-only' : 'Standard'}`,
      `- Exported: ${nowUtcRfc3339()}`,
    ];
    if (chat.instructions.trim()) {
      lines.push('', '## Instructions', '', chat.instructions.trim());
    }
    if (chat.pins.length > 0) {
      lines.push('', '## Pinned Context', '');
      for (const pin of chat.pins) {
        lines.push(`- ${pin}`);
      }
    }
    lines.push('', '## Messages', '');
    for (const turn of chat.messages) {
      const label = this.getParticipantLabel(turn.author);
      const modelInfo = turn.model ? ` (${turn.model})` : '';
      lines.push(`### ${label}${modelInfo} · ${turn.createdAt} [${turn.status}]${turn.developer ? ' [Developer]' : ''}`, '', turn.body || '(empty)', '');
    }
    return lines.join('\n');
  }

  // --- Terminals (M2 USER-002 preserved intact) ---

  focusPane(agent: Agent, requestTerminalFocus = false): void {
    this.focusedAgent = agent;
    if (requestTerminalFocus) {
      this.focusPulse += 1;
    }
  }

  getPaneOutputSnapshot(agent: Agent): string {
    return this.outputBuffers[agent].chunks.join('');
  }

  subscribePaneOutput(agent: Agent, handler: (chunk: string) => void): UnlistenFn {
    this.outputSubscribers[agent].add(handler);
    return () => {
      this.outputSubscribers[agent].delete(handler);
    };
  }

  clearPaneOutput(agent: Agent): void {
    this.outputBuffers[agent] = { chunks: [], totalChars: 0 };
    this.panes[agent].clearGeneration += 1;
  }

  async startSession(agent: Agent, cols?: number, rows?: number): Promise<Session | null> {
    const pane = this.panes[agent];
    if (pane.status === 'starting' || pane.status === 'running') {
      return pane.session;
    }

    const ws = this.workspace;
    if (!ws) {
      pane.status = 'error';
      pane.lastError = 'Select a project directory before starting a session.';
      return null;
    }

    const targetCols = clampDimension(cols ?? pane.cols, 80);
    const targetRows = clampDimension(rows ?? pane.rows, 24);
    pane.cols = targetCols;
    pane.rows = targetRows;

    if (pane.session) {
      this.retireSessionId(pane.session.sessionId);
    }
    this.clearPaneOutput(agent);
    pane.status = 'starting';
    pane.session = null;
    pane.lastError = null;
    pane.lastExitCode = null;
    pane.lastNotice = null;
    pane.lastSeq = 0;

    try {
      await this.ensureTerminalListeners();
    } catch (err) {
      if (!this.disposed) {
        pane.status = 'error';
        pane.lastError = `Failed to register terminal event listeners: ${normalizeIpcError(err)}`;
        this.clearPendingEventsForAgent(agent);
      }
      return null;
    }

    try {
      const session = await this.backend.startSession({
        agent,
        workspace: ws,
        cols: targetCols,
        rows: targetRows,
      });

      if (this.disposed) {
        void this.backend.stopSession(session.sessionId).catch(() => {});
        return null;
      }

      if (session.agent !== agent) {
        this.retireSessionId(session.sessionId);
        pane.status = 'error';
        pane.lastError = `Backend returned mismatched agent (${session.agent}) for ${agent} pane.`;
        return null;
      }

      pane.session = session;
      pane.lastSessionId = session.sessionId;
      pane.lastWorkspace = session.workspace;
      pane.status = 'running';
      this.lastSentSize[agent] = {
        sessionId: session.sessionId,
        cols: targetCols,
        rows: targetRows,
      };

      this.drainPendingEventsForSession(session);
      this.prunePendingEventsIfIdle();

      return session;
    } catch (err) {
      if (!this.disposed) {
        pane.status = 'error';
        pane.session = null;
        pane.lastError = normalizeIpcError(err);
        this.clearPendingEventsForAgent(agent);
      }
      return null;
    }
  }

  async stopSession(agent: Agent): Promise<boolean> {
    const pane = this.panes[agent];
    const active = pane.session;
    if (pane.status !== 'running' || !active) {
      return false;
    }

    try {
      await this.backend.stopSession(active.sessionId);
      return true;
    } catch (err) {
      if (!this.disposed) {
        pane.lastError = normalizeIpcError(err);
      }
      return false;
    }
  }

  private async enqueueSessionWrite(
    agent: Agent,
    sessionId: string,
    data: string
  ): Promise<
    | { ok: true; bytesWritten: number; totalBytes: number }
    | { ok: false; bytesWritten: number; totalBytes: number; error: string }
  > {
    const totalBytes = utf8ByteLength(data);
    const chunks = chunkUtf8(data, MAX_WRITE_CHUNK_BYTES);
    const previous = this.writeQueues.get(sessionId) ?? Promise.resolve();

    let result:
      | { ok: true; bytesWritten: number; totalBytes: number }
      | { ok: false; bytesWritten: number; totalBytes: number; error: string } = {
      ok: true,
      bytesWritten: 0,
      totalBytes,
    };

    const run = previous.then(async () => {
      let bytesWritten = 0;
      for (const chunk of chunks) {
        const pane = this.panes[agent];
        if (
          this.disposed ||
          pane.status !== 'running' ||
          !pane.session ||
          pane.session.sessionId !== sessionId
        ) {
          result = {
            ok: false,
            bytesWritten,
            totalBytes,
            error: `${AGENT_META[agent].label} session ${sessionId} is disconnected or changed.`,
          };
          return;
        }
        try {
          await this.backend.writeInput({ sessionId, data: chunk });
          bytesWritten += utf8ByteLength(chunk);
        } catch (err) {
          result = {
            ok: false,
            bytesWritten,
            totalBytes,
            error: normalizeIpcError(err),
          };
          return;
        }
      }
      result = { ok: true, bytesWritten, totalBytes };
    });

    const tail = run.finally(() => {
      if (this.writeQueues.get(sessionId) === tail) {
        this.writeQueues.delete(sessionId);
      }
    });
    this.writeQueues.set(sessionId, tail);

    await run;
    return result;
  }

  private formatWriteFailure(
    failure: { bytesWritten: number; totalBytes: number; error: string }
  ): string {
    if (failure.bytesWritten > 0) {
      return `Partial delivery: wrote ${failure.bytesWritten} of ${failure.totalBytes} bytes before failure (${failure.error}). Check the terminal before retrying.`;
    }
    return failure.error;
  }

  async writeToSession(agent: Agent, sessionId: string, data: string): Promise<boolean> {
    if (data.length === 0) return false;
    const pane = this.panes[agent];
    if (pane.status !== 'running' || !pane.session || pane.session.sessionId !== sessionId) {
      pane.lastError = `Cannot write input: ${AGENT_META[agent].label} session is disconnected or changed.`;
      return false;
    }

    const outcome = await this.enqueueSessionWrite(agent, sessionId, data);
    if (!outcome.ok) {
      if (!this.disposed) {
        pane.lastError = this.formatWriteFailure(outcome);
      }
      return false;
    }
    return true;
  }

  async resizePane(agent: Agent, cols: number, rows: number): Promise<void> {
    const pane = this.panes[agent];
    const clampedCols = clampDimension(cols, pane.cols);
    const clampedRows = clampDimension(rows, pane.rows);
    pane.cols = clampedCols;
    pane.rows = clampedRows;

    const active = pane.session;
    if (pane.status !== 'running' || !active) {
      return;
    }

    const prev = this.lastSentSize[agent];
    if (
      prev &&
      prev.sessionId === active.sessionId &&
      prev.cols === clampedCols &&
      prev.rows === clampedRows
    ) {
      return;
    }

    this.lastSentSize[agent] = {
      sessionId: active.sessionId,
      cols: clampedCols,
      rows: clampedRows,
    };

    try {
      await this.backend.resizeSession({
        sessionId: active.sessionId,
        cols: clampedCols,
        rows: clampedRows,
      });
    } catch (err) {
      if (!this.disposed) {
        pane.lastError = normalizeIpcError(err);
      }
    }
  }

  openHandoffPreview(message: Message): void {
    const targetAgent = message.recipient;
    const targetPane = this.panes[targetAgent];
    this.handoffDeliveryError = null;
    this.handoffPreview = {
      message,
      targetAgent,
      targetSessionId:
        targetPane.status === 'running' && targetPane.session
          ? targetPane.session.sessionId
          : null,
      targetWorkspace: targetPane.session?.workspace ?? this.workspace,
    };
  }

  openTurnHandoffToTerminal(chatId: string, turn: Turn, targetAgent: Agent): boolean {
    const sourceChat = this.chats.find((c) => c.id === chatId);
    if (!sourceChat) {
      this.chatActionError = 'Cannot send to terminal: source conversation not found.';
      return false;
    }
    if (sourceChat.localOnly) {
      this.chatActionError =
        'Blocked: Local-only chat text cannot be sent to external CLI terminals.';
      return false;
    }

    const targetPane = this.panes[targetAgent];
    this.handoffDeliveryError = null;
    this.handoffPreview = {
      message: {
        id: 0,
        sender: oppositeAgent(targetAgent),
        recipient: targetAgent,
        body: turn.body,
        createdAt: turn.createdAt,
      },
      targetAgent,
      targetSessionId:
        targetPane.status === 'running' && targetPane.session
          ? targetPane.session.sessionId
          : null,
      targetWorkspace: targetPane.session?.workspace ?? this.workspace,
      sourceLabel: `Chat turn (${this.getParticipantLabel(turn.author)})`,
      sourceChatId: chatId,
    };
    return true;
  }

  cancelHandoffPreview(): void {
    this.handoffPreview = null;
    this.handoffDeliveryError = null;
  }

  async confirmHandoffDelivery(): Promise<boolean> {
    if (this.handoffSending) return false;
    const preview = this.handoffPreview;
    if (!preview) return false;

    const validation = this.handoffPreviewValidation;
    if (!validation.ok) {
      this.handoffDeliveryError = validation.reason;
      return false;
    }

    this.handoffSending = true;
    this.handoffDeliveryError = null;

    try {
      const outcome = await this.enqueueSessionWrite(
        validation.session.agent,
        validation.session.sessionId,
        preview.message.body
      );

      if (this.disposed) return false;

      if (!outcome.ok) {
        this.handoffDeliveryError = this.formatWriteFailure(outcome);
        return false;
      }

      const pane = this.panes[validation.session.agent];
      const sourceText = preview.sourceLabel ?? `handoff #${preview.message.id}`;
      pane.lastNotice = `Wrote ${sourceText} (${outcome.bytesWritten} bytes) to ${AGENT_META[validation.session.agent].label} session ${validation.session.sessionId} input (Enter not auto-sent; agent reading/action not verified).`;
      this.focusPane(validation.session.agent, true);
      this.handoffPreview = null;
      return true;
    } finally {
      if (!this.disposed) {
        this.handoffSending = false;
      }
    }
  }

  private handleTerminalOutput(event: TerminalOutputEvent): void {
    if (this.disposed) return;
    if (this.retiredSessionIds.has(event.sessionId)) return;

    const pane = this.panes[event.agent];
    if (pane.session && pane.session.sessionId === event.sessionId) {
      this.applyOutputToPane(pane, event);
      return;
    }

    if (pane.status === 'starting') {
      this.bufferEarlyOutput(event);
    }
  }

  private handleTerminalExit(event: TerminalExitEvent): void {
    if (this.disposed) return;
    if (this.retiredSessionIds.has(event.sessionId)) return;

    const pane = this.panes[event.agent];
    if (pane.session && pane.session.sessionId === event.sessionId) {
      this.applyExitToPane(pane, event);
      return;
    }

    if (pane.status === 'starting') {
      this.bufferEarlyExit(event);
    }
  }

  private applyOutputToPane(pane: PaneState, event: TerminalOutputEvent): void {
    if (event.seq <= pane.lastSeq) return;
    pane.lastSeq = event.seq;

    const buffer = this.outputBuffers[pane.agent];
    buffer.chunks.push(event.data);
    buffer.totalChars += event.data.length;
    while (buffer.totalChars > MAX_PANE_BUFFER_CHARS && buffer.chunks.length > 1) {
      const removed = buffer.chunks.shift();
      if (removed) buffer.totalChars -= removed.length;
    }

    for (const subscriber of this.outputSubscribers[pane.agent]) {
      subscriber(event.data);
    }
  }

  private applyExitToPane(pane: PaneState, event: TerminalExitEvent): void {
    if (event.seq <= pane.lastSeq) return;
    pane.lastSeq = event.seq;
    this.retireSessionId(event.sessionId);
    pane.session = null;
    pane.lastExitCode = event.exitCode;
    pane.lastError = event.error;
    pane.status =
      event.error !== null || (event.exitCode !== null && event.exitCode !== 0)
        ? 'error'
        : 'exited';
  }

  private getOrCreatePendingBuffer(sessionId: string, agent: Agent): PendingSessionBuffer | null {
    const existing = this.pendingEarlyEvents.get(sessionId);
    if (existing) {
      return existing.agent === agent ? existing : null;
    }
    if (this.pendingEarlyEvents.size >= MAX_PENDING_SESSIONS) {
      return null;
    }
    const created: PendingSessionBuffer = {
      agent,
      outputs: [],
      totalChars: 0,
      exit: null,
    };
    this.pendingEarlyEvents.set(sessionId, created);
    return created;
  }

  private bufferEarlyOutput(event: TerminalOutputEvent): void {
    const pending = this.getOrCreatePendingBuffer(event.sessionId, event.agent);
    if (!pending) return;
    pending.outputs.push(event);
    pending.totalChars += event.data.length;
    while (
      (pending.outputs.length > MAX_PENDING_CHUNKS_PER_SESSION ||
        pending.totalChars > MAX_PENDING_CHARS_PER_SESSION) &&
      pending.outputs.length > 1
    ) {
      const removed = pending.outputs.shift();
      if (removed) pending.totalChars -= removed.data.length;
    }
  }

  private bufferEarlyExit(event: TerminalExitEvent): void {
    const pending = this.getOrCreatePendingBuffer(event.sessionId, event.agent);
    if (!pending) return;
    if (!pending.exit || event.seq > pending.exit.seq) {
      pending.exit = event;
    }
  }

  private drainPendingEventsForSession(session: Session): void {
    const pending = this.pendingEarlyEvents.get(session.sessionId);
    if (!pending) return;
    this.pendingEarlyEvents.delete(session.sessionId);

    if (pending.agent !== session.agent) return;
    const pane = this.panes[session.agent];

    pending.outputs.sort((a, b) => a.seq - b.seq);
    for (const chunk of pending.outputs) {
      this.applyOutputToPane(pane, chunk);
    }
    if (pending.exit) {
      this.applyExitToPane(pane, pending.exit);
    }
  }

  private clearPendingEventsForAgent(agent: Agent): void {
    for (const [id, entry] of this.pendingEarlyEvents.entries()) {
      if (entry.agent === agent) {
        this.pendingEarlyEvents.delete(id);
      }
    }
  }

  private prunePendingEventsIfIdle(): void {
    const anyStarting = AGENTS.some((agent) => this.panes[agent].status === 'starting');
    if (!anyStarting) {
      this.pendingEarlyEvents.clear();
    }
  }

  private retireSessionId(sessionId: string): void {
    if (!sessionId) return;
    if (this.retiredSessionIds.size >= MAX_RETIRED_SESSION_IDS) {
      const oldest = this.retiredSessionIds.values().next().value;
      if (oldest) this.retiredSessionIds.delete(oldest);
    }
    this.retiredSessionIds.add(sessionId);
    this.pendingEarlyEvents.delete(sessionId);
  }

  // M1 helpers
  setSender(agent: Agent): void {
    this.sender = agent;
    this.sendError = null;
  }

  swapDirection(): void {
    this.sender = oppositeAgent(this.sender);
    this.sendError = null;
  }

  clearFilters(): void {
    this.directionFilter = 'all';
    this.searchQuery = '';
  }

  dismissError(
    kind: 'messages' | 'agents' | 'send' | 'workspace' | 'chats' | 'chatAction' | 'providers'
  ): void {
    if (kind === 'messages') this.messagesError = null;
    if (kind === 'agents') this.agentsError = null;
    if (kind === 'send') this.sendError = null;
    if (kind === 'workspace') this.workspaceError = null;
    if (kind === 'chats') this.chatsError = null;
    if (kind === 'chatAction') this.chatActionError = null;
    if (kind === 'providers') this.providersError = null;
  }

  dismissPaneError(agent: Agent): void {
    this.panes[agent].lastError = null;
  }

  dismissPaneNotice(agent: Agent): void {
    this.panes[agent].lastNotice = null;
  }

  async recordHandoff(): Promise<Message | null> {
    if (this.sending) {
      return null;
    }

    const submittedDraft = this.draft;
    const trimmed = submittedDraft.trim();
    if (trimmed.length === 0) {
      this.sendError = 'Enter a handoff message before recording.';
      return null;
    }

    this.sending = true;
    this.sendError = null;

    try {
      const created = await this.backend.sendMessage({
        sender: this.sender,
        recipient: this.recipient,
        body: trimmed,
      });

      if (this.draft === submittedDraft) {
        this.draft = '';
      }
      this.lastRecordedId = created.id;

      const refreshed = await this.refreshMessages();
      if (!refreshed && !this.messages.some((m) => m.id === created.id)) {
        this.messages = [...this.messages, created].sort((a, b) => a.id - b.id);
      }

      return created;
    } catch (err) {
      this.sendError = normalizeIpcError(err);
      return null;
    } finally {
      this.sending = false;
    }
  }
}

export function createTandemStore(backend: TandemBackend): TandemStore {
  return new TandemStore(backend);
}
