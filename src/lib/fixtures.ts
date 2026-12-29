import type {
  Agent,
  AgentStatus,
  BrowserStatus,
  Chat,
  ChatChangedEvent,
  ChatEdit,
  ChatPreview,
  ChatRequestPayload,
  CreateTaskPayload,
  DesktopWindowsResponse,
  DevCommandExitEvent,
  DevCommandOutputEvent,
  DevRunSummary,
  FileReservation,
  GitDiffReport,
  GitStatusReport,
  Message,
  Participant,
  ProvidersResponse,
  ReserveFilePayload,
  ReserveOutcome,
  ResizeSessionPayload,
  ScreenshotResult,
  SendChatPayload,
  SendMessagePayload,
  Session,
  StartSessionPayload,
  TandemBackend,
  TaskBoard,
  TaskItem,
  TerminalExitEvent,
  TerminalOutputEvent,
  Turn,
  TurnActivity,
  TurnStreamEvent,
  TvpChangedEvent,
  TvpItem,
  TvpPlane,
  UnlistenFn,
  UpsertTvpPayload,
  WriteInputPayload,
} from './types';

export interface BrowserFixtureOptions {
  initialMessages?: Message[];
  initialAgents?: AgentStatus[];
  initialWorkspace?: string | null;
  initialProviders?: Participant[];
  initialChats?: Chat[];
}

const DEFAULT_FIXTURE_MESSAGES: Message[] = [
  {
    id: 1,
    sender: 'codex',
    recipient: 'gemini',
    body: '[Browser fixture] Frozen M1 SQLite schema initialized. Ready for frontend handoff verification inside Tauri.',
    createdAt: '2026-12-23T08:18:00Z',
  },
  {
    id: 2,
    sender: 'gemini',
    recipient: 'codex',
    body: '[Browser fixture] Frontend wired to list_messages, send_message, and probe_agents. Browser mode is isolated and non-persistent.',
    createdAt: '2026-12-23T08:19:00Z',
  },
];

const DEFAULT_FIXTURE_AGENTS: AgentStatus[] = [
  { agent: 'codex', available: true },
  { agent: 'gemini', available: false },
];

const DEFAULT_FIXTURE_PROVIDERS: Participant[] = [
  {
    id: 'codex',
    name: 'Codex',
    runtime: 'codex',
    model: 'codex-cli (fixture)',
    available: true,
    reason: null,
    local: false,
  },
  {
    id: 'gemini',
    name: 'Gemini',
    runtime: 'agy',
    model: 'agy-cli (fixture)',
    available: true,
    reason: null,
    local: false,
  },
  {
    id: 'claude',
    name: 'Claude CLI',
    runtime: 'claude',
    model: 'claude-cli (fixture)',
    available: true,
    reason: null,
    local: false,
  },
  {
    id: 'ollama:qwen2.5-coder:7b',
    name: 'Qwen 2.5 Coder 7B',
    runtime: 'ollama',
    model: 'qwen2.5-coder:7b',
    available: true,
    reason: null,
    local: true,
  },
];

function nowUtc(): string {
  return new Date().toISOString().replace(/\.\d{3}Z$/, 'Z');
}

function cloneChat(chat: Chat): Chat {
  return {
    ...chat,
    participants: [...chat.participants],
    draftTargets: [...chat.draftTargets],
    pins: [...chat.pins],
    bookmarks: [...chat.bookmarks],
    sessions: chat.sessions ? { ...chat.sessions } : {},
    messages: chat.messages.map((m) => ({
      ...m,
      targets: [...m.targets],
      usage: m.usage ? { ...m.usage } : m.usage ?? null,
      activities: m.activities ? m.activities.map((a) => ({ ...a })) : undefined,
    })),
  };
}

interface FixtureSession extends Session {
  seq: number;
}

/**
 * Isolated browser-only fixture transport used ONLY when running outside Tauri
 * (e.g. Vite browser preview). Never mixed into live Tauri mode.
 */
export function createBrowserFixtureBackend(
  options: BrowserFixtureOptions = {}
): TandemBackend {
  let nextId =
    (options.initialMessages ?? DEFAULT_FIXTURE_MESSAGES).reduce(
      (max, item) => Math.max(max, item.id),
      0
    ) + 1;

  const messages: Message[] = (options.initialMessages ?? DEFAULT_FIXTURE_MESSAGES).map((m) => ({
    ...m,
  }));

  const agents: AgentStatus[] = (options.initialAgents ?? DEFAULT_FIXTURE_AGENTS).map((a) => ({
    ...a,
  }));

  const providers: Participant[] = (options.initialProviders ?? DEFAULT_FIXTURE_PROVIDERS).map(
    (p) => ({ ...p })
  );

  let workspace: string | null =
    options.initialWorkspace !== undefined ? options.initialWorkspace : '/fixture/tandem-demo';
  let nextSessionNum = 1;
  let nextChatNum = 2;
  let nextTurnNum = 10;
  let nextTaskNum = 2;
  let nextResNum = 2;

  const tasks: TaskItem[] = [
    {
      id: 'fixture-task-1',
      workspace: workspace ?? '/fixture/tandem-demo',
      title: 'Implement token telemetry & resumable CLI sessions',
      description: 'Fixture task demonstrating shared ownership, reviews, and verifications.',
      status: 'in_progress',
      priority: 'high',
      owner: 'gemini',
      dependencies: [],
      files: ['src-tauri/src/chat/history.rs', 'src/components/ChatsView.svelte'],
      reviewStatus: 'requested',
      reviewer: 'codex',
      reviewNotes: 'Check delta sync fallback.',
      verifications: [],
      createdAt: '2026-12-23T08:40:00Z',
      updatedAt: '2026-12-23T08:41:00Z',
    },
  ];
  const reservations: FileReservation[] = [
    {
      id: 'fixture-res-1',
      workspace: workspace ?? '/fixture/tandem-demo',
      path: 'src/components/ChatsView.svelte',
      owner: 'gemini',
      taskId: 'fixture-task-1',
      lockMode: 'soft',
      reason: 'Adding token telemetry badges',
      createdAt: nowUtc(),
      expiresAt: new Date(Date.now() + 20 * 60_000).toISOString().replace(/\.\d{3}Z$/, 'Z'),
    },
  ];

  const chats: Chat[] = (
    options.initialChats ?? [
      {
        id: 'fixture-chat-1',
        workspace: workspace ?? '/fixture/tandem-demo',
        title: 'Fixture architecture thread',
        instructions: 'Simulated browser-only fixture thread.',
        draft: '',
        participants: ['codex', 'gemini', 'claude', 'ollama:qwen2.5-coder:7b'],
        draftTargets: ['ollama:qwen2.5-coder:7b'],
        draftParentId: null,
        pinned: true,
        archived: false,
        localOnly: false,
        pins: ['Keep PTY approvals user-controlled.'],
        bookmarks: [],
        lastReadId: 'turn-1',
        scrollTop: 0,
        contextMode: 'standard',
        sessions: {},
        createdAt: '2026-12-23T08:40:00Z',
        updatedAt: '2026-12-23T08:41:00Z',
        messages: [
          {
            id: 'turn-1',
            author: 'codex',
            body: '[Browser fixture] Proposed a bounded SQLite context builder.\n\n```ts\nexport const MAX_BUDGET = 16000;\n```',
            parentId: null,
            targets: [],
            createdAt: '2026-12-23T08:41:00Z',
            status: 'done',
            requestId: 'req-0',
            model: 'codex-cli (fixture)',
            error: null,
            usage: {
              inputTokens: 140,
              outputTokens: 32,
              cachedTokens: 0,
              totalTokens: 172,
              estimated: true,
              resumed: false,
              deltaMessages: 0,
            },
          },
        ],
      },
    ]
  ).map(cloneChat);

  const sessions = new Map<string, FixtureSession>();
  const outputListeners = new Set<(event: TerminalOutputEvent) => void>();
  const exitListeners = new Set<(event: TerminalExitEvent) => void>();
  const chatChangedListeners = new Set<(event: ChatChangedEvent) => void>();
  const chatStreamListeners = new Set<(event: TurnStreamEvent) => void>();
  const devOutputListeners = new Set<(event: DevCommandOutputEvent) => void>();
  const devExitListeners = new Set<(event: DevCommandExitEvent) => void>();
  const tvpChangedListeners = new Set<(event: TvpChangedEvent) => void>();
  const devRuns: DevRunSummary[] = [];
  let nextRunNum = 1;
  let nextTvpNum = 3;
  let overlayOpen = false;
  let browserRunning = false;
  let browserUrl: string | null = null;
  const tvpItems: TvpItem[] = [
    {
      id: 'fixture-tvp-1',
      workspace: workspace ?? '/fixture/tandem-demo',
      plane: 1,
      kind: 'cursor',
      author: 'gemini',
      title: 'Gemini inspecting ChatsView.svelte',
      color: '#56d364',
      windowAnchor: { owner: 'Tandem', title: 'Tandem', x: 100, y: 80, width: 1120, height: 760 },
      payload: { x: 0.35, y: 0.42, sourceRef: 'src/components/ChatsView.svelte:1' },
      visible: true,
      createdAt: '2026-12-23T08:42:00Z',
      updatedAt: '2026-12-23T08:42:00Z',
    },
    {
      id: 'fixture-tvp-2',
      workspace: workspace ?? '/fixture/tandem-demo',
      plane: 2,
      kind: 'bar_chart',
      author: 'codex',
      title: 'Token Footprint: Full vs Resumed Delta',
      color: '#58a6ff',
      windowAnchor: null,
      payload: {
        unit: 'tokens',
        bars: [
          { label: 'Full Context', value: 420, color: '#58a6ff' },
          { label: 'Compact Mode', value: 185, color: '#f0a875' },
          { label: 'Delta Resume', value: 62, color: '#56d364' },
        ],
      },
      visible: true,
      createdAt: '2026-12-23T08:42:00Z',
      updatedAt: '2026-12-23T08:42:00Z',
    },
  ];

  function emitOutput(session: FixtureSession, data: string): void {
    session.seq += 1;
    const payload: TerminalOutputEvent = {
      sessionId: session.sessionId,
      agent: session.agent,
      seq: session.seq,
      data,
    };
    for (const listener of outputListeners) {
      listener(payload);
    }
  }

  function emitExit(session: FixtureSession, exitCode: number | null, error: string | null): void {
    session.seq += 1;
    const payload: TerminalExitEvent = {
      sessionId: session.sessionId,
      agent: session.agent,
      seq: session.seq,
      exitCode,
      error,
    };
    for (const listener of exitListeners) {
      listener(payload);
    }
  }

  function emitChatChanged(ws: string, chatId: string): void {
    for (const listener of chatChangedListeners) {
      listener({ workspace: ws, chatId });
    }
  }

  function emitChatStream(event: TurnStreamEvent): void {
    for (const listener of chatStreamListeners) {
      listener(event);
    }
  }

  function findChat(ws: string, chatId: string): Chat {
    const found = chats.find((c) => c.workspace === ws && c.id === chatId);
    if (!found) throw new Error(`Chat ${chatId} not found in workspace.`);
    return found;
  }

  return {
    mode: 'browser-fixture',

    async listMessages(): Promise<Message[]> {
      return [...messages]
        .sort((a, b) => a.id - b.id)
        .map((m) => ({ ...m }));
    },

    async sendMessage(payload: SendMessagePayload): Promise<Message> {
      const trimmed = payload.body.trim();
      if (payload.sender === payload.recipient) {
        throw new Error('Sender and recipient must be distinct agents.');
      }
      if (trimmed.length === 0) {
        throw new Error('Handoff body must not be empty.');
      }

      const created: Message = {
        id: nextId++,
        sender: payload.sender,
        recipient: payload.recipient,
        body: trimmed,
        createdAt: nowUtc(),
      };
      messages.push(created);
      return { ...created };
    },

    async probeAgents(): Promise<AgentStatus[]> {
      return agents.map((a) => ({ ...a }));
    },

    async selectWorkspace(): Promise<string | null> {
      if (sessions.size > 0) {
        throw new Error('Stop running terminal sessions before changing project directory.');
      }
      workspace = '/fixture/tandem-demo';
      return workspace;
    },

    async getWorkspace(): Promise<string | null> {
      return workspace;
    },

    async listSessions(): Promise<Session[]> {
      return Array.from(sessions.values()).map(({ sessionId, agent, workspace: ws }) => ({
        sessionId,
        agent,
        workspace: ws,
      }));
    },

    async startSession(payload: StartSessionPayload): Promise<Session> {
      if (!workspace || payload.workspace !== workspace) {
        throw new Error('Selected project directory does not match active workspace.');
      }
      for (const existing of sessions.values()) {
        if (existing.agent === payload.agent) {
          throw new Error(`A ${payload.agent} session is already running.`);
        }
      }
      const session: FixtureSession = {
        sessionId: `fixture-${payload.agent}-${nextSessionNum++}`,
        agent: payload.agent as Agent,
        workspace: payload.workspace,
        seq: 0,
      };
      sessions.set(session.sessionId, session);
      queueMicrotask(() => {
        if (sessions.has(session.sessionId)) {
          emitOutput(
            session,
            `[Browser fixture PTY · simulated ${session.agent} in ${session.workspace}]\r\n$ `
          );
        }
      });
      return {
        sessionId: session.sessionId,
        agent: session.agent,
        workspace: session.workspace,
      };
    },

    async writeInput(payload: WriteInputPayload): Promise<void> {
      const session = sessions.get(payload.sessionId);
      if (!session) {
        throw new Error(`Session ${payload.sessionId} is not running.`);
      }
      emitOutput(session, payload.data.replace(/\r?\n/g, '\r\n'));
    },

    async resizeSession(payload: ResizeSessionPayload): Promise<void> {
      if (!sessions.has(payload.sessionId)) {
        throw new Error(`Session ${payload.sessionId} is not running.`);
      }
    },

    async stopSession(sessionId: string): Promise<void> {
      const session = sessions.get(sessionId);
      if (!session) {
        throw new Error(`Session ${sessionId} is not running.`);
      }
      sessions.delete(sessionId);
      emitExit(session, 0, null);
    },

    async listenTerminalOutput(
      handler: (event: TerminalOutputEvent) => void
    ): Promise<UnlistenFn> {
      outputListeners.add(handler);
      return () => {
        outputListeners.delete(handler);
      };
    },

    async listenTerminalExit(handler: (event: TerminalExitEvent) => void): Promise<UnlistenFn> {
      exitListeners.add(handler);
      return () => {
        exitListeners.delete(handler);
      };
    },

    async listProviders(): Promise<ProvidersResponse> {
      return {
        ollamaError: null,
        participants: providers.map((p) => ({ ...p })),
      };
    },

    async listChats(ws: string): Promise<Chat[]> {
      return chats.filter((c) => c.workspace === ws).map(cloneChat);
    },

    async createChat(ws: string, title: string): Promise<Chat> {
      const created: Chat = {
        id: `fixture-chat-${nextChatNum++}`,
        workspace: ws,
        title: title.trim() || 'Untitled chat',
        instructions: '',
        draft: '',
        participants: providers.filter((p) => p.available).map((p) => p.id),
        draftTargets: [],
        draftParentId: null,
        pinned: false,
        archived: false,
        localOnly: false,
        pins: [],
        bookmarks: [],
        lastReadId: null,
        scrollTop: 0,
        contextMode: 'standard',
        sessions: {},
        createdAt: nowUtc(),
        updatedAt: nowUtc(),
        messages: [],
      };
      chats.unshift(created);
      return cloneChat(created);
    },

    async moveChat(ws: string, chatId: string, draft: string): Promise<Chat | null> {
      const chat = findChat(ws, chatId);
      if (sessions.size || chat.messages.some(m => m.status === 'queued' || m.status === 'generating')) throw new Error('Wait for active sessions.');
      workspace = ws === '/fixture/tandem-demo' ? '/fixture/other-project' : '/fixture/tandem-demo';
      chat.workspace = workspace;
      chat.draft = draft;
      return cloneChat(chat);
    },

    async updateChat(ws: string, chatId: string, patch: Partial<ChatEdit>): Promise<Chat> {
      const chat = findChat(ws, chatId);
      Object.assign(chat, patch);
      chat.updatedAt = nowUtc();
      return cloneChat(chat);
    },

    async branchChat(ws: string, chatId: string, messageId: string, title: string): Promise<Chat> {
      const source = findChat(ws, chatId);
      const idx = source.messages.findIndex((m) => m.id === messageId);
      if (idx === -1) throw new Error(`Message ${messageId} not found in chat.`);
      const branched: Chat = {
        ...cloneChat(source),
        id: `fixture-chat-${nextChatNum++}`,
        title: title.trim() || `${source.title} (branch)`,
        pinned: false,
        archived: false,
        draft: '',
        draftParentId: null,
        messages: source.messages.slice(0, idx + 1).map((m) => ({ ...m, targets: [...m.targets] })),
        createdAt: nowUtc(),
        updatedAt: nowUtc(),
      };
      chats.unshift(branched);
      return cloneChat(branched);
    },

    async previewChat(
      ws: string,
      chatId: string,
      body: string,
      parentId: string | null
    ): Promise<ChatPreview> {
      const chat = findChat(ws, chatId);
      const quoted = parentId ? chat.messages.find((m) => m.id === parentId) : null;
      const parts = [
        chat.instructions ? `Instructions:\n${chat.instructions}` : '',
        chat.pins.length > 0 ? `Pinned context:\n- ${chat.pins.join('\n- ')}` : '',
        quoted ? `Referenced message (${quoted.author}):\n${quoted.body}` : '',
        `User prompt:\n${body}`,
      ].filter(Boolean);
      const prompt = parts.join('\n\n');
      return {
        prompt,
        omitted: 0,
        estimatedTokens: Math.ceil(prompt.length / 4),
        contextMode: chat.contextMode === 'compact' ? 'compact' : 'standard',
        deltaReady: Object.keys(chat.sessions ?? {}).length > 0,
      };
    },

    async sendChat(payload: SendChatPayload): Promise<Chat> {
      const chat = findChat(payload.workspace, payload.chatId);
      if (payload.targets.length === 0) {
        throw new Error('Select at least one recipient before sending.');
      }
      for (const tid of payload.targets) {
        const p = providers.find((item) => item.id === tid);
        if (!p) throw new Error(`Unknown participant ${tid}.`);
        if (!p.local && chat.localOnly) {
          throw new Error(`Local-only chat cannot send to external participant ${p.name}.`);
        }
        if (!p.local && !payload.confirmExternal) {
          throw new Error(`External send to ${p.name} requires confirmation.`);
        }
      }

      const userTurnId = `turn-${nextTurnNum++}`;
      const userTurn: Turn = {
        id: userTurnId,
        author: 'user',
        body: payload.body,
        parentId: payload.parentId,
        targets: [...payload.targets],
        createdAt: nowUtc(),
        status: 'done',
        requestId: null,
        model: null,
        error: null,
      };
      chat.messages.push(userTurn);

      const pendingTurns: Turn[] = payload.targets.map((tid) => {
        const p = providers.find((item) => item.id === tid);
        const turn: Turn = {
          id: `turn-${nextTurnNum++}`,
          author: tid,
          body: '',
          parentId: userTurnId,
          targets: [],
          createdAt: nowUtc(),
          status: 'queued',
          requestId: `req-${nextTurnNum++}`,
          model: p?.model ?? null,
          error: null,
        };
        chat.messages.push(turn);
        return turn;
      });
      chat.updatedAt = nowUtc();

      queueMicrotask(() => {
        for (const t of pendingTurns) {
          if (t.status === 'queued') {
            const reqId = t.requestId ?? `req-${t.id}`;
            const thought = `Planning fixture reply for "${payload.body.slice(0, 48)}"…`;
            const act: TurnActivity = {
              id: `act-${t.id}-1`,
              kind: 'command',
              title: 'Inspect workspace',
              detail: '$ git status --short',
              status: 'running',
              output: '',
              outputTruncated: false,
              exitCode: null,
              durationMs: null,
              startedAt: nowUtc(),
              finishedAt: null,
            };
            const fullBody = `[Browser fixture reply from ${t.author}] Received: "${payload.body.slice(0, 80)}"`;
            let seq = 0;
            const sendEv = (partial: Omit<TurnStreamEvent, 'workspace' | 'chatId' | 'turnId' | 'requestId' | 'author' | 'seq' | 'timestamp'>) => {
              seq += 1;
              emitChatStream({
                workspace: chat.workspace,
                chatId: chat.id,
                turnId: t.id,
                requestId: reqId,
                author: t.author,
                seq,
                timestamp: nowUtc(),
                ...partial,
              });
            };
            sendEv({ kind: 'turn.started', model: t.model });
            sendEv({ kind: 'thinking.delta', text: thought });
            sendEv({ kind: 'activity.started', activityId: act.id, activity: { ...act } });
            sendEv({ kind: 'activity.output', activityId: act.id, text: 'M src/components/ChatsView.svelte\n', outputTruncated: false });
            const finishedAct: TurnActivity = {
              ...act,
              status: 'succeeded',
              output: 'M src/components/ChatsView.svelte\n',
              exitCode: 0,
              durationMs: 42,
              finishedAt: nowUtc(),
            };
            sendEv({ kind: 'activity.completed', activityId: act.id, activity: finishedAct });
            sendEv({ kind: 'message.delta', text: fullBody.slice(0, 24) });
            sendEv({ kind: 'message.delta', text: fullBody.slice(24) });
            sendEv({ kind: 'turn.completed', text: fullBody });

            t.status = 'done';
            t.body = fullBody;
            t.thinking = thought;
            t.activities = [finishedAct];
            const existingSession = chat.sessions?.[t.author];
            const resumed = Boolean(existingSession);
            const inputTokens = resumed ? 48 : 160;
            const outputTokens = 28;
            t.usage = {
              inputTokens,
              outputTokens,
              cachedTokens: resumed ? 120 : 0,
              totalTokens: inputTokens + outputTokens,
              estimated: true,
              resumed,
              deltaMessages: resumed ? 1 : 0,
            };
            if (t.author === 'codex' || t.author === 'claude') {
              chat.sessions = {
                ...(chat.sessions ?? {}),
                [t.author]: {
                  sessionId: existingSession?.sessionId ?? `fixture-sess-${t.author}`,
                  lastSyncedTurnId: t.id,
                  developer: Boolean(payload.collaboration?.developer),
                  resumedCount: (existingSession?.resumedCount ?? 0) + (resumed ? 1 : 0),
                  contextHash: 'fixture',
                  updatedAt: nowUtc(),
                },
              };
            }
          }
        }
        chat.updatedAt = nowUtc();
        emitChatChanged(chat.workspace, chat.id);
      });

      return cloneChat(chat);
    },

    async cancelChat(payload: ChatRequestPayload): Promise<Chat> {
      const chat = findChat(payload.workspace, payload.chatId);
      const turn = chat.messages.find((m) => m.requestId === payload.requestId);
      if (turn && (turn.status === 'queued' || turn.status === 'generating')) {
        turn.status = 'cancelled';
      }
      chat.updatedAt = nowUtc();
      return cloneChat(chat);
    },

    async retryChat(payload: ChatRequestPayload): Promise<Chat> {
      const chat = findChat(payload.workspace, payload.chatId);
      const turn = chat.messages.find((m) => m.requestId === payload.requestId);
      if (!turn) throw new Error('Request not found.');
      const p = providers.find((item) => item.id === turn.author);
      if (p && !p.local && chat.localOnly) {
        throw new Error(`Local-only chat cannot retry external participant ${p.name}.`);
      }
      if (p && !p.local && !payload.confirmExternal) {
        throw new Error(`External retry to ${p.name} requires confirmation.`);
      }
      turn.status = 'done';
      turn.error = null;
      turn.body = `[Browser fixture retried reply from ${turn.author}]`;
      chat.updatedAt = nowUtc();
      return cloneChat(chat);
    },

    async resetChatSessions(
      ws: string,
      chatId: string,
      participantId: string | null = null
    ): Promise<Chat> {
      const chat = findChat(ws, chatId);
      if (participantId) {
        if (chat.sessions) {
          delete chat.sessions[participantId];
        }
      } else {
        chat.sessions = {};
      }
      chat.updatedAt = nowUtc();
      return cloneChat(chat);
    },

    async listenChatChanged(handler: (event: ChatChangedEvent) => void): Promise<UnlistenFn> {
      chatChangedListeners.add(handler);
      return () => {
        chatChangedListeners.delete(handler);
      };
    },

    async listenChatStream(handler: (event: TurnStreamEvent) => void): Promise<UnlistenFn> {
      chatStreamListeners.add(handler);
      return () => {
        chatStreamListeners.delete(handler);
      };
    },

    async listTaskBoard(ws: string): Promise<TaskBoard> {
      return {
        tasks: tasks.filter((t) => t.workspace === ws).map((t) => ({ ...t })),
        reservations: reservations.filter((r) => r.workspace === ws).map((r) => ({ ...r })),
      };
    },

    async createTask(payload: CreateTaskPayload): Promise<TaskItem> {
      const ts = nowUtc();
      const created: TaskItem = {
        id: `fixture-task-${nextTaskNum++}`,
        workspace: payload.workspace,
        title: payload.title.trim(),
        description: payload.description ?? '',
        status: 'todo',
        priority: payload.priority ?? 'medium',
        owner: payload.owner ?? null,
        dependencies: [...(payload.dependencies ?? [])],
        files: [...(payload.files ?? [])],
        reviewStatus: 'none',
        reviewer: null,
        reviewNotes: '',
        verifications: [],
        createdAt: ts,
        updatedAt: ts,
      };
      tasks.unshift(created);
      return { ...created };
    },

    async updateTask(
      ws: string,
      taskId: string,
      patch: Record<string, unknown>
    ): Promise<TaskItem> {
      const found = tasks.find((t) => t.workspace === ws && t.id === taskId);
      if (!found) throw new Error('Task not found.');
      Object.assign(found, patch);
      found.updatedAt = nowUtc();
      return { ...found };
    },

    async deleteTask(ws: string, taskId: string): Promise<void> {
      const idx = tasks.findIndex((t) => t.workspace === ws && t.id === taskId);
      if (idx !== -1) tasks.splice(idx, 1);
    },

    async addTaskVerification(payload: {
      workspace: string;
      taskId: string;
      command: string;
      passed: boolean;
      summary: string;
      actor: string;
    }): Promise<TaskItem> {
      const found = tasks.find((t) => t.workspace === payload.workspace && t.id === payload.taskId);
      if (!found) throw new Error('Task not found.');
      found.verifications.unshift({
        id: `ver-${Date.now()}`,
        command: payload.command,
        passed: payload.passed,
        summary: payload.summary,
        actor: payload.actor,
        createdAt: nowUtc(),
      });
      found.updatedAt = nowUtc();
      return { ...found };
    },

    async reserveFile(payload: ReserveFilePayload): Promise<ReserveOutcome> {
      const conflicts = reservations.filter(
        (r) => r.workspace === payload.workspace && r.path === payload.path && r.owner !== payload.owner
      );
      if (conflicts.some((c) => c.lockMode === 'hard') && !payload.overrideHard) {
        throw new Error(`File '${payload.path}' is hard-locked by ${conflicts[0].owner}.`);
      }
      const created: FileReservation = {
        id: `fixture-res-${nextResNum++}`,
        workspace: payload.workspace,
        path: payload.path,
        owner: payload.owner,
        taskId: payload.taskId ?? null,
        lockMode: payload.lockMode ?? 'soft',
        reason: payload.reason ?? '',
        createdAt: nowUtc(),
        expiresAt: new Date(Date.now() + (payload.ttlMinutes ?? 20) * 60_000)
          .toISOString()
          .replace(/\.\d{3}Z$/, 'Z'),
      };
      reservations.push(created);
      return { reservation: { ...created }, conflicts: conflicts.map((c) => ({ ...c })) };
    },

    async renewFileReservation(
      ws: string,
      reservationId: string,
      ttlMinutes = 20
    ): Promise<FileReservation> {
      const found = reservations.find((r) => r.workspace === ws && r.id === reservationId);
      if (!found) throw new Error('Reservation not found.');
      found.expiresAt = new Date(Date.now() + ttlMinutes * 60_000)
        .toISOString()
        .replace(/\.\d{3}Z$/, 'Z');
      return { ...found };
    },

    async releaseFileReservation(ws: string, reservationId: string): Promise<void> {
      const idx = reservations.findIndex((r) => r.workspace === ws && r.id === reservationId);
      if (idx !== -1) reservations.splice(idx, 1);
    },

    async devGitStatus(): Promise<GitStatusReport> {
      return {
        isGitRepo: true,
        branch: 'main',
        changes: [
          { path: 'src/components/ChatsView.svelte', indexStatus: '', worktreeStatus: 'M', untracked: false },
          { path: 'src-tauri/src/tasks.rs', indexStatus: '?', worktreeStatus: '?', untracked: true },
        ],
        error: null,
      };
    },

    async devGitDiff(_ws: string, path: string | null = null, staged = false): Promise<GitDiffReport> {
      return {
        path,
        staged,
        diff: `--- a/${path ?? 'src/components/ChatsView.svelte'}\n+++ b/${path ?? 'src/components/ChatsView.svelte'}\n@@ -1,2 +1,3 @@\n // Browser fixture diff preview\n+export const TOKEN_TELEMETRY = true;\n`,
        truncated: false,
      };
    },

    async listDevRuns(ws: string): Promise<DevRunSummary[]> {
      return devRuns.filter((r) => r.workspace === ws).map((r) => ({ ...r }));
    },

    async devRunCommand(ws: string, command: string, label?: string): Promise<DevRunSummary> {
      const runId = `fixture-run-${nextRunNum++}`;
      const run: DevRunSummary = {
        runId,
        workspace: ws,
        command,
        label: label || command,
        status: 'running',
        exitCode: null,
        passed: false,
        durationMs: 0,
        startedAt: nowUtc(),
        finishedAt: null,
        output: '',
        error: null,
      };
      devRuns.unshift(run);
      queueMicrotask(() => {
        const chunk = `[Browser fixture] $ ${command}\nAll fixture checks passed (0 errors).\n`;
        run.output += chunk;
        for (const fn of devOutputListeners) {
          fn({ runId, stream: 'stdout', seq: 1, chunk });
        }
        run.status = 'passed';
        run.exitCode = 0;
        run.passed = true;
        run.durationMs = 42;
        run.finishedAt = nowUtc();
        for (const fn of devExitListeners) {
          fn({
            runId,
            seq: 2,
            status: 'passed',
            exitCode: 0,
            passed: true,
            durationMs: 42,
            finishedAt: run.finishedAt,
            error: null,
          });
        }
      });
      return { ...run };
    },

    async devCancelCommand(runId: string): Promise<void> {
      const found = devRuns.find((r) => r.runId === runId);
      if (found && found.status === 'running') {
        found.status = 'cancelled';
      }
    },

    async listenDevCommandOutput(
      handler: (event: DevCommandOutputEvent) => void
    ): Promise<UnlistenFn> {
      devOutputListeners.add(handler);
      return () => devOutputListeners.delete(handler);
    },

    async listenDevCommandExit(
      handler: (event: DevCommandExitEvent) => void
    ): Promise<UnlistenFn> {
      devExitListeners.add(handler);
      return () => devExitListeners.delete(handler);
    },

    async listTvpItems(ws: string): Promise<TvpItem[]> {
      return tvpItems.filter((item) => item.workspace === ws).map((i) => ({ ...i }));
    },

    async upsertTvpItem(payload: UpsertTvpPayload): Promise<TvpItem> {
      const ts = nowUtc();
      const id = payload.id || `fixture-tvp-${nextTvpNum++}`;
      const item: TvpItem = {
        id,
        workspace: payload.workspace,
        plane: payload.plane,
        kind: payload.kind,
        author: payload.author,
        title: payload.title,
        color:
          payload.color ||
          (payload.author === 'codex'
            ? '#58a6ff'
            : payload.author === 'gemini'
              ? '#56d364'
              : payload.author === 'claude'
                ? '#f0a875'
                : '#c084fc'),
        windowAnchor: payload.windowAnchor ?? null,
        payload: payload.payload,
        visible: payload.visible ?? true,
        createdAt: ts,
        updatedAt: ts,
      };
      const idx = tvpItems.findIndex((i) => i.id === id);
      if (idx === -1) tvpItems.unshift(item);
      else tvpItems[idx] = item;
      for (const fn of tvpChangedListeners) fn({ workspace: payload.workspace });
      return { ...item };
    },

    async deleteTvpItem(ws: string, itemId: string): Promise<void> {
      const idx = tvpItems.findIndex((i) => i.workspace === ws && i.id === itemId);
      if (idx !== -1) tvpItems.splice(idx, 1);
      for (const fn of tvpChangedListeners) fn({ workspace: ws });
    },

    async clearTvpPlane(ws: string, plane: TvpPlane): Promise<void> {
      for (let i = tvpItems.length - 1; i >= 0; i--) {
        if (tvpItems[i].workspace === ws && tvpItems[i].plane === plane) {
          tvpItems.splice(i, 1);
        }
      }
      for (const fn of tvpChangedListeners) fn({ workspace: ws });
    },

    async captureScreenshot(
      mode: 'full' | 'window' | 'selection' = 'full'
    ): Promise<ScreenshotResult> {
      // Tiny 1x1 dark PNG data URL for browser fixture testing
      const svg = encodeURIComponent(
        `<svg xmlns="http://www.w3.org/2000/svg" width="800" height="450"><rect width="800" height="450" fill="#0d1117"/><rect x="36" y="36" width="728" height="378" rx="8" fill="#161b22" stroke="#30363d"/><text x="60" y="90" fill="#8b949e" font-family="monospace" font-size="18">Fixture Desktop Capture (${mode})</text></svg>`
      );
      return {
        dataUrl: `data:image/svg+xml;charset=utf-8,${svg}`,
        bytes: 512,
        mode,
        capturedAt: nowUtc(),
      };
    },

    async listDesktopWindows(): Promise<DesktopWindowsResponse> {
      return {
        windows: [
          { owner: 'Tandem', title: 'Tandem', x: 80, y: 60, width: 1120, height: 760 },
          { owner: 'Terminal', title: 'zsh — Tandem', x: 140, y: 120, width: 900, height: 560 },
        ],
        notice: null,
      };
    },

    async getTvpOverlayState(): Promise<boolean> {
      return overlayOpen;
    },

    async toggleTvpOverlay(open: boolean): Promise<boolean> {
      overlayOpen = open;
      return overlayOpen;
    },

    async listenTvpChanged(handler: (event: TvpChangedEvent) => void): Promise<UnlistenFn> {
      tvpChangedListeners.add(handler);
      return () => tvpChangedListeners.delete(handler);
    },

    async browserStatus(): Promise<BrowserStatus> {
      return {
        available: true,
        chromePath: '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
        running: browserRunning,
        port: browserRunning ? 9222 : null,
        profileDir: '/fixture/tandem-chrome-profile',
        tabsCount: browserRunning ? 1 : 0,
        activeTabId: browserRunning ? 'fixture-tab-1' : null,
        activeUrl: browserRunning ? (browserUrl ?? 'about:blank') : null,
        activeTitle: browserRunning ? 'Tandem Chrome (Fixture)' : null,
      };
    },

    async browserLaunch(url: string | null = null): Promise<BrowserStatus> {
      browserRunning = true;
      if (url) browserUrl = url;
      return {
        available: true,
        chromePath: '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
        running: true,
        port: 9222,
        profileDir: '/fixture/tandem-chrome-profile',
        tabsCount: 1,
        activeTabId: 'fixture-tab-1',
        activeUrl: browserUrl ?? 'about:blank',
        activeTitle: 'Tandem Chrome (Fixture)',
      };
    },

    async browserClose(): Promise<BrowserStatus> {
      browserRunning = false;
      browserUrl = null;
      return {
        available: true,
        chromePath: '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
        running: false,
        port: null,
        profileDir: '/fixture/tandem-chrome-profile',
        tabsCount: 0,
        activeTabId: null,
        activeUrl: null,
        activeTitle: null,
      };
    },

    async loadAppSettings(): Promise<string | null> {
      return null;
    },

    async saveAppSettings(): Promise<void> {},

    async dbIntegrityCheck() {
      return {
        ok: true,
        integrityMessages: ['ok'],
        foreignKeyIssues: 0,
        fileSizeBytes: 128 * 1024,
        dbPath: '/fixture/handoffs.sqlite3',
        journalMode: 'wal',
        tables: [
          { name: 'chats', rows: 4 },
          { name: 'messages', rows: 6 },
          { name: 'preferences', rows: 2 },
          { name: 'tasks', rows: 3 },
        ],
        checkedAt: nowUtc(),
      };
    },

    async dbBackupCreate() {
      return {
        filename: `handoffs-fixture-${Date.now()}.sqlite3`,
        sizeBytes: 128 * 1024,
        createdAt: nowUtc(),
      };
    },

    async dbBackupList() {
      return [
        {
          filename: 'handoffs-20261223-220000.sqlite3',
          sizeBytes: 124 * 1024,
          createdAt: nowUtc(),
        },
      ];
    },

    async dbBackupRestore() {
      return {
        ok: true,
        integrityMessages: ['ok'],
        foreignKeyIssues: 0,
        fileSizeBytes: 124 * 1024,
        dbPath: '/fixture/handoffs.sqlite3',
        journalMode: 'wal',
        tables: [
          { name: 'chats', rows: 4 },
          { name: 'messages', rows: 6 },
        ],
        checkedAt: nowUtc(),
      };
    },

    async systemDiagnostics() {
      return {
        pid: 4242,
        os: 'macos',
        arch: 'aarch64',
        version: '2.0.0',
        dbSizeBytes: 128 * 1024,
        backupCount: 1,
        uptimeNote: 'Browser fixture mode — simulated diagnostics.',
      };
    },

    async devGitBranches() {
      return {
        isGitRepo: true,
        current: 'main',
        branches: [
          { name: 'main', current: true, upstream: 'origin/main' },
          { name: 'feat/tandem-2', current: false, upstream: null },
        ],
      };
    },

    async devGitCheckout(_ws: string, branch: string) {
      return {
        isGitRepo: true,
        branch,
        changes: [
          { path: 'src/components/ChatsView.svelte', indexStatus: '', worktreeStatus: 'M', untracked: false },
        ],
        error: null,
      };
    },

    async devGitLog() {
      return [
        { hash: 'a1b2c3d', author: 'Tandem', date: '2 hours ago', subject: 'feat: Tandem 2.0 shell reconstruction' },
        { hash: 'e4f5g6h', author: 'Tandem', date: '1 day ago', subject: 'feat: persistent settings and backup IPC' },
      ];
    },

    async devSearchFiles(_ws: string, query: string) {
      return [
        { path: 'src/App.svelte', line: 12, text: `// fixture match for "${query}"` },
      ];
    },

    async devRevealInFinder(): Promise<void> {},

    async devOpenInEditor(_ws: string, _path: string, editor?: string): Promise<string> {
      return editor ?? 'code';
    },
  };
}
