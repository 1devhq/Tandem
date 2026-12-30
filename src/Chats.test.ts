import { render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import App from './App.svelte';
import type {
  Chat,
  ChatChangedEvent,
  ChatEdit,
  Participant,
  TandemBackend,
  Turn,
  TurnStreamEvent,
} from './lib/types';

function createChatHarness(opts?: {
  ollamaError?: string | null;
  providers?: Participant[];
  chats?: Chat[];
}) {
  let chatChangedHandler: ((ev: ChatChangedEvent) => void) | null = null;
  let chatStreamHandler: ((ev: TurnStreamEvent) => void) | null = null;
  const unlistenChat = vi.fn(() => {
    chatChangedHandler = null;
  });
  const unlistenChatStream = vi.fn(() => {
    chatStreamHandler = null;
  });

  const providers: Participant[] = opts?.providers ?? [
    {
      id: 'codex',
      name: 'Codex',
      runtime: 'codex',
      model: 'gpt-5-codex',
      available: true,
      reason: null,
      local: false,
    },
    {
      id: 'gemini',
      name: 'Gemini',
      runtime: 'agy',
      model: 'gemini-pro',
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
    {
      id: 'ollama:llama3.2:3b',
      name: 'Llama 3.2 3B',
      runtime: 'ollama',
      model: 'llama3.2:3b',
      available: true,
      reason: null,
      local: true,
    },
  ];

  const chats: Chat[] = (opts?.chats ?? [
    {
      id: 'chat-a',
      workspace: '/repo/app',
      title: 'Auth refactor',
      instructions: 'Be concise.',
      draft: '',
      participants: ['codex', 'gemini', 'ollama:qwen2.5-coder:7b'],
      draftTargets: [],
      draftParentId: null,
      pinned: true,
      archived: false,
      localOnly: false,
      pins: ['No API keys'],
      bookmarks: [],
      lastReadId: 't-1',
      scrollTop: 0,
      createdAt: '2026-12-23T08:40:00Z',
      updatedAt: '2026-12-23T08:41:00Z',
      messages: [
        {
          id: 't-1',
          author: 'codex',
          body: 'Suggest moving token refresh into middleware.\n\n```ts\nexport const refresh = true;\n```',
          parentId: null,
          targets: [],
          createdAt: '2026-12-23T08:41:00Z',
          status: 'done',
          requestId: 'req-1',
          model: 'gpt-5-codex',
          error: null,
        },
      ],
    },
    {
      id: 'chat-b',
      workspace: '/repo/app',
      title: 'UI polish',
      instructions: '',
      draft: 'Draft in chat B',
      participants: ['ollama:qwen2.5-coder:7b'],
      draftTargets: ['ollama:qwen2.5-coder:7b'],
      draftParentId: null,
      pinned: false,
      archived: false,
      localOnly: false,
      pins: [],
      bookmarks: [],
      lastReadId: null,
      scrollTop: 0,
      createdAt: '2026-12-23T08:39:00Z',
      updatedAt: '2026-12-23T08:39:30Z',
      messages: [],
    },
  ]).map((c) => ({
    ...c,
    participants: [...c.participants],
    draftTargets: [...c.draftTargets],
    pins: [...c.pins],
    bookmarks: [...c.bookmarks],
    messages: c.messages.map((m) => ({ ...m, targets: [...m.targets] })),
  }));

  let turnSeq = 20;
  let branchSeq = 1;

  const clone = (c: Chat): Chat => ({
    ...c,
    participants: [...c.participants],
    draftTargets: [...c.draftTargets],
    pins: [...c.pins],
    bookmarks: [...c.bookmarks],
    messages: c.messages.map((m) => ({ ...m, targets: [...m.targets] })),
  });

  const sendChat = vi.fn(async (payload) => {
    const target = chats.find((c) => c.id === payload.chatId)!;
    const userTurn: Turn = {
      id: `t-${++turnSeq}`,
      author: 'user',
      body: payload.body,
      parentId: payload.parentId,
      targets: [...payload.targets],
      createdAt: '2026-12-23T08:45:00Z',
      status: 'done',
      requestId: null,
      model: null,
      error: null,
    };
    target.messages.push(userTurn);
    for (const pid of payload.targets) {
      target.messages.push({
        id: `t-${++turnSeq}`,
        author: pid,
        body: '',
        parentId: userTurn.id,
        targets: [],
        createdAt: '2026-12-23T08:45:01Z',
        status: 'queued',
        requestId: `req-${turnSeq}`,
        model: providers.find((p) => p.id === pid)?.model ?? null,
        error: null,
      });
    }
    return clone(target);
  });

  const cancelChat = vi.fn(async ({ chatId, requestId }) => {
    const target = chats.find((c) => c.id === chatId)!;
    const turn = target.messages.find((m) => m.requestId === requestId);
    if (turn) turn.status = 'cancelled';
    return clone(target);
  });

  const retryChat = vi.fn(async ({ chatId, requestId }) => {
    const target = chats.find((c) => c.id === chatId)!;
    const turn = target.messages.find((m) => m.requestId === requestId);
    if (turn) {
      turn.status = 'done';
      turn.error = null;
      turn.body = 'Retried successfully';
    }
    return clone(target);
  });

  const branchChat = vi.fn(async (_ws: string, chatId: string, messageId: string, title: string) => {
    const src = chats.find((c) => c.id === chatId)!;
    const idx = src.messages.findIndex((m) => m.id === messageId);
    const branched: Chat = {
      ...clone(src),
      id: `branch-${branchSeq++}`,
      title,
      pinned: false,
      messages: src.messages.slice(0, idx + 1).map((m) => ({ ...m, targets: [...m.targets] })),
    };
    chats.unshift(branched);
    return clone(branched);
  });

  const previewChat = vi.fn(async () => ({
    prompt: 'Instructions: Be concise.\nQuoted: Suggest moving token refresh',
    omitted: 2,
  }));

  const updateChat = vi.fn(async (_ws: string, chatId: string, patch: Partial<ChatEdit>) => {
    const target = chats.find((c) => c.id === chatId)!;
    Object.assign(target, patch);
    return clone(target);
  });

  const backend: TandemBackend = {
    mode: 'live',
    listMessages: vi.fn(async () => []),
    sendMessage: vi.fn(),
    probeAgents: vi.fn(async () => [
      { agent: 'codex' as const, available: true },
      { agent: 'gemini' as const, available: true },
    ]),
    selectWorkspace: vi.fn(async () => '/repo/app'),
    getWorkspace: vi.fn(async () => '/repo/app'),
    listSessions: vi.fn(async () => []),
    startSession: vi.fn(),
    writeInput: vi.fn(async () => {}),
    resizeSession: vi.fn(async () => {}),
    stopSession: vi.fn(async () => {}),
    listenTerminalOutput: vi.fn(async () => () => {}),
    listenTerminalExit: vi.fn(async () => () => {}),
    listProviders: vi.fn(async () => ({
      ollamaError: opts?.ollamaError ?? null,
      participants: providers,
    })),
    listChats: vi.fn(async () => chats.map(clone)),
    createChat: vi.fn(async (ws: string, title: string) => {
      const created: Chat = {
        id: `chat-${chats.length + 1}`,
        workspace: ws,
        title,
        instructions: '',
        draft: '',
        participants: ['codex', 'gemini'],
        draftTargets: [],
        draftParentId: null,
        pinned: false,
        archived: false,
        localOnly: false,
        pins: [],
        bookmarks: [],
        lastReadId: null,
        scrollTop: 0,
        createdAt: '2026-12-23T08:46:00Z',
        updatedAt: '2026-12-23T08:46:00Z',
        messages: [],
      };
      chats.unshift(created);
      return clone(created);
    }),
    moveChat: vi.fn(),
    updateChat,
    branchChat,
    previewChat,
    sendChat,
    cancelChat,
    retryChat,
    listenChatChanged: vi.fn(async (handler) => {
      chatChangedHandler = handler;
      return unlistenChat;
    }),
    listenChatStream: vi.fn(async (handler) => {
      chatStreamHandler = handler;
      return unlistenChatStream;
    }),
  };

  return {
    backend,
    chats,
    sendChat,
    cancelChat,
    retryChat,
    branchChat,
    previewChat,
    updateChat,
    unlistenChat,
    unlistenChatStream,
    emitChatChanged: (ev: ChatChangedEvent) => chatChangedHandler?.(ev),
    emitChatStream: (ev: TurnStreamEvent) => chatStreamHandler?.(ev),
  };
}

describe('Conversation-first Tandem & Local Models (USER-003 + USER-004)', () => {
  beforeEach(() => {
    const values = new Map<string, string>();
    vi.stubGlobal('localStorage', {
      getItem: (key: string) => values.get(key) ?? null,
      setItem: (key: string, value: string) => values.set(key, String(value)),
      removeItem: (key: string) => values.delete(key),
      clear: () => values.clear(),
    });
  });
  afterEach(() => vi.unstubAllGlobals());
  it('moves the existing conversation and follows it to the destination', async () => {
    const user = userEvent.setup();
    const harness = createChatHarness();
    const original = await harness.backend.listChats('/repo/app');
    const moved = { ...original[0], workspace: '/repo/new' };
    vi.mocked(harness.backend.moveChat).mockResolvedValue(moved);
    vi.mocked(harness.backend.listChats).mockImplementation(async ws => ws === '/repo/new' ? [moved] : original);
    render(App, { props: { backend: harness.backend } });
    expect(await screen.findByText(/Suggest moving token refresh/i)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Move chat…' }));
    await waitFor(() => expect(harness.backend.moveChat).toHaveBeenCalledWith('/repo/app', moved.id, moved.draft));
    await waitFor(() => expect(harness.backend.listChats).toHaveBeenCalledWith('/repo/new'));
    expect(screen.getByText(/Suggest moving token refresh/i)).toBeInTheDocument();
  });

  it('shows newly configured providers in the composer and hides unavailable unselected ones', async () => {
    const harness = createChatHarness({providers: [
      {id: 'codex', name: 'Codex', runtime: 'codex', model: null, available: false, reason: 'Unavailable', local: false},
      {id: 'gemini', name: 'Gemini', runtime: 'agy', model: null, available: true, reason: null, local: false},
      {id: 'claude', name: 'Claude', runtime: 'claude', model: null, available: true, reason: null, local: false},
    ]});
    render(App, { props: { backend: harness.backend } });
    expect(await screen.findByTestId('chat-target-claude')).toBeInTheDocument();
    expect(screen.getByTestId('chat-target-gemini')).toBeInTheDocument();
    expect(screen.queryByTestId('chat-target-codex')).not.toBeInTheDocument();
  });

  it('selects a cached Codex model and only its supported reasoning levels', async () => {
    const user = userEvent.setup();
    const harness = createChatHarness({providers: [
      {id: 'codex', name: 'Codex', runtime: 'codex', model: null, available: true, reason: null, local: false,
        modelOptions: [{id:'test-large', efforts:['low','high']}, {id:'test-small', efforts:['low','medium']}]},
      {id:'gemini', name:'Gemini', runtime:'agy', model:null, available:true, reason:null, local:false},
    ]});
    render(App, {props:{backend:harness.backend}});
    await user.click(await screen.findByTestId('composer-models-btn'));
    const model = await screen.findByLabelText(/Codex.*model/i);
    const thinking = screen.getByLabelText(/Codex.*thinking/i);
    await user.selectOptions(model, 'test-large');
    await user.selectOptions(thinking, 'high');
    await user.selectOptions(model, 'test-small');
    expect(thinking).toHaveValue('low');
    expect(thinking.querySelector('option[value="high"]')).toBeNull();
    await user.selectOptions(thinking, 'medium');
    await user.click(screen.getByTestId('chat-target-codex'));
    await user.type(screen.getByTestId('chat-composer-input'), 'hello');
    await user.click(screen.getByTestId('chat-send-btn'));
    expect(await screen.findByTestId('chat-external-confirm-modal')).toHaveTextContent('test-small');
    await user.click(screen.getByTestId('chat-external-confirm-btn'));
    await waitFor(() => expect(harness.sendChat).toHaveBeenCalledWith(expect.objectContaining({
      targets:['codex'],
      collaboration:expect.objectContaining({modelChoices:{codex:{model:'test-small',effort:'medium'}}})
    })));
  });

  it('supports Ask Gemini about Codex answer with quote preview, external confirmation, and chat isolation', async () => {
    const user = userEvent.setup();
    const harness = createChatHarness();
    render(App, { props: { backend: harness.backend } });

    // Opens to Chats by default and shows Codex message
    expect(await screen.findByText(/Suggest moving token refresh/i)).toBeInTheDocument();

    // Click "Ask Gemini about this" under Codex's answer
    await user.click(screen.getByTestId('turn-ask-t-1-gemini'));
    expect(await screen.findByTestId('chat-quote-preview')).toHaveTextContent(/Quoting Codex/i);
    expect(screen.getByTestId('chat-target-gemini')).toHaveAttribute('aria-pressed', 'true');

    // Explicit overrides travel through confirmation to the selected CLI.
    await user.click(screen.getByTestId('composer-models-btn'));
    const modelInput = screen.getByLabelText(/Gemini.*model/i);
    await user.type(modelInput, 'gemini-test-model');
    await user.selectOptions(screen.getByLabelText(/Gemini.*thinking/i), 'medium');
    // Type question; switching recipient preserves draft & quote
    const composer = screen.getByTestId('chat-composer-input');
    await user.type(composer, 'what could break?');
    await user.click(screen.getByTestId('chat-send-btn'));

    // External confirmation modal appears for non-local Gemini
    expect(await screen.findByTestId('chat-external-confirm-modal')).toHaveTextContent(/Gemini/i);
    await user.click(screen.getByTestId('chat-external-confirm-btn'));

    await waitFor(() => {
      expect(harness.sendChat).toHaveBeenCalledWith({
        workspace: '/repo/app',
        chatId: 'chat-a',
        body: 'what could break?',
        parentId: 't-1',
        targets: ['gemini'],
        confirmExternal: true,
        collaboration: {
          sequential: false, peers: [], maxPeerCalls: 0,
          approval: 'smart', tvp: true, browser: true,
          modelChoices: { gemini: { model: 'gemini-test-model', effort: 'medium' } },
        },
      });
    });

    // Switch to Chat B in same project -> zero leakage from Chat A
    await user.click(screen.getByText('UI polish'));
    expect(screen.queryByText(/Suggest moving token refresh/i)).not.toBeInTheDocument();
    expect(screen.getByTestId('chat-composer-input')).toHaveValue('Draft in chat B');
  });

  it('confirms every possible external peer and passes the bounded collaboration settings', async () => {
    const user = userEvent.setup();
    const harness = createChatHarness();
    render(App, { props: { backend: harness.backend } });
    await screen.findByText(/Suggest moving token refresh/i);
    await user.click(screen.getByTestId('turn-ask-t-1-gemini'));
    await user.click(screen.getByTestId('composer-controls-btn'));
    await user.selectOptions(screen.getByLabelText('Conversation mode'), 'collaborate');
    await user.selectOptions(screen.getByLabelText('Maximum extra peer calls'), '1');
    await user.type(screen.getByTestId('chat-composer-input'), 'Ask Codex if needed');
    await user.click(screen.getByTestId('chat-send-btn'));
    const modal = await screen.findByTestId('chat-external-confirm-modal');
    expect(modal).toHaveTextContent(/Codex/);
    expect(modal).toHaveTextContent(/Gemini/);
    expect(modal).toHaveTextContent(/up to 1 extra/);
    await user.click(screen.getByTestId('chat-external-confirm-btn'));
    await waitFor(() => {
      expect(harness.sendChat).toHaveBeenCalledWith(expect.objectContaining({
        targets: ['gemini'],
        confirmExternal: true,
        collaboration: expect.objectContaining({
          sequential: true, maxPeerCalls: 1, peers: expect.arrayContaining(['codex', 'gemini']),
        }),
      }));
    });
  });

  it('requires a fresh project-write confirmation for Developer mode', async () => {
    const user = userEvent.setup();
    const harness = createChatHarness();
    render(App, { props: { backend: harness.backend } });
    await screen.findByText(/Suggest moving token refresh/i);
    await user.click(screen.getByTestId('turn-ask-t-1-gemini'));
    await user.click(screen.getByTestId('composer-controls-btn'));
    await user.selectOptions(screen.getByLabelText('Access mode'), 'developer');
    await user.type(screen.getByTestId('chat-composer-input'), 'Implement a test');
    await user.click(screen.getByTestId('chat-send-btn'));
    const modal = await screen.findByTestId('chat-external-confirm-modal');
    expect(modal).toHaveTextContent(/Approve Developer Round/);
    expect(modal).toHaveTextContent('/repo/app');
    expect(modal).toHaveTextContent(/One writer at a time/);
    expect(harness.sendChat).not.toHaveBeenCalled();
    await user.click(screen.getByTestId('chat-external-confirm-btn'));
    await waitFor(() => expect(harness.sendChat).toHaveBeenCalledWith(expect.objectContaining({
      confirmExternal: true,
      collaboration: expect.objectContaining({ developer: true, sequential: true }),
    })));
  });

  it('keeps inspect access and manual approvals separate from turn routing', async () => {
    const user = userEvent.setup();
    const harness = createChatHarness();
    render(App, { props: { backend: harness.backend } });
    await screen.findByText(/Suggest moving token refresh/i);
    await user.click(screen.getByTestId('turn-ask-t-1-gemini'));
    await user.click(screen.getByTestId('composer-controls-btn'));
    await user.selectOptions(screen.getByLabelText('Access mode'), 'inspect');
    await user.selectOptions(screen.getByLabelText('Approval mode'), 'manual');
    await user.type(screen.getByTestId('chat-composer-input'), 'Read the source file');
    await user.click(screen.getByTestId('chat-send-btn'));
    expect(await screen.findByTestId('chat-external-confirm-modal')).toHaveTextContent(/Approve Project Inspection/);
    expect(harness.sendChat).not.toHaveBeenCalled();
    await user.click(screen.getByTestId('chat-external-confirm-btn'));
    await waitFor(() => expect(harness.sendChat).toHaveBeenCalledWith(expect.objectContaining({
      confirmExternal: true,
      collaboration: expect.objectContaining({ inspect: true, approval: 'manual', sequential: false }),
    })));
  });

  it('sends directly to local Ollama Qwen without external modal and enforces Local-only mode', async () => {
    const user = userEvent.setup();
    const harness = createChatHarness();
    render(App, { props: { backend: harness.backend } });

    await screen.findByText(/Suggest moving token refresh/i);

    // Enable Local-only mode -> disables external Codex/Gemini targets
    await user.click(screen.getByTestId('chat-local-only-toggle'));
    expect(screen.getByTestId('chat-local-only-toggle')).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByTestId('chat-target-codex')).toBeDisabled();
    expect(screen.getByTestId('chat-target-gemini')).toBeDisabled();

    // Ask All in Local-only mode selects ONLY local models (Qwen), never external
    await user.click(screen.getByTestId('composer-controls-btn'));
    await user.click(screen.getByTestId('chat-ask-all-btn'));
    expect(screen.getByTestId('chat-target-ollama:qwen2.5-coder:7b')).toHaveAttribute(
      'aria-pressed',
      'true'
    );

    const composer = screen.getByTestId('chat-composer-input');
    await user.type(composer, 'Explain this locally');
    await user.click(screen.getByTestId('chat-send-btn'));

    // No external confirm modal; sends immediately with confirmExternal: false
    expect(screen.queryByTestId('chat-external-confirm-modal')).not.toBeInTheDocument();
    await waitFor(() => {
      expect(harness.sendChat).toHaveBeenCalledWith({
        workspace: '/repo/app',
        chatId: 'chat-a',
        body: 'Explain this locally',
        parentId: null,
        targets: ['ollama:qwen2.5-coder:7b'],
        confirmExternal: false,
      });
    });

    // Attempting to turn Local-only OFF on a chat with existing messages requires confirmation
    await user.click(screen.getByTestId('chat-local-only-toggle'));
    expect(await screen.findByTestId('chat-external-confirm-modal')).toHaveTextContent(
      /Allow External Providers/i
    );
    await user.click(screen.getByTestId('chat-external-cancel-btn'));
    expect(screen.getByTestId('chat-local-only-toggle')).toHaveAttribute('aria-pressed', 'true');
  });

  it('supports context preview, branching, cancellation, failed-only retry, and Local Models management', async () => {
    const user = userEvent.setup();
    const harness = createChatHarness({
      ollamaError: 'Ollama daemon is stopped',
    });
    harness.chats[0].messages.push({
      id: 't-fail',
      author: 'ollama:qwen2.5-coder:7b',
      body: '',
      parentId: 't-1',
      targets: [],
      createdAt: '2026-12-23T08:42:00Z',
      status: 'failed',
      requestId: 'req-fail',
      model: 'qwen2.5-coder:7b',
      error: 'Model ran out of memory',
    });

    render(App, { props: { backend: harness.backend } });
    await screen.findByText(/Model ran out of memory/i);

    // Retry ONLY the failed local turn
    await user.click(screen.getByTestId('turn-retry-t-fail'));
    await waitFor(() => {
      expect(harness.retryChat).toHaveBeenCalledWith({
        workspace: '/repo/app',
        chatId: 'chat-a',
        requestId: 'req-fail',
        confirmExternal: false,
      });
    });

    // Context preview shows prompt and omitted count
    await user.click(screen.getByTestId('chat-context-preview-btn'));
    expect(await screen.findByTestId('chat-context-preview-drawer')).toHaveTextContent(
      /2 omitted messages/i
    );

    // Branch from message
    await user.click(screen.getByTestId('turn-branch-t-1'));
    await waitFor(() => {
      expect(harness.branchChat).toHaveBeenCalledWith(
        '/repo/app',
        'chat-a',
        't-1',
        'Auth refactor (branch)'
      );
    });

    // Local Models view surfaces Ollama error cleanly without blocking adding models or Terminals
    await user.click(screen.getByTestId('nav-models'));
    expect(await screen.findByTestId('models-ollama-error')).toHaveTextContent(
      /Ollama daemon is stopped/i
    );
    await user.click(screen.getByTestId('model-add-ollama:llama3.2:3b'));
    expect(await screen.findByTestId('chat-target-ollama:llama3.2:3b')).toBeInTheDocument();
  });

  it('blocks manual terminal handoff from local-only chats and preserves draft when model is offline', async () => {
    const user = userEvent.setup();
    const harness = createChatHarness({
      providers: [
        {
          id: 'codex',
          name: 'Codex CLI',
          runtime: 'codex',
          model: null,
          available: true,
          reason: null,
          local: false,
        },
        {
          id: 'gemini',
          name: 'Antigravity CLI',
          runtime: 'agy',
          model: null,
          available: true,
          reason: null,
          local: false,
        },
        {
          id: 'ollama:qwen2.5-coder:7b',
          name: 'qwen2.5-coder:7b',
          runtime: 'ollama',
          model: 'qwen2.5-coder:7b',
          available: false,
          reason: 'Ollama stopped',
          local: true,
        },
      ],
    });
    harness.chats[0].draftTargets = ['ollama:qwen2.5-coder:7b'];

    render(App, { props: { backend: harness.backend } });
    await screen.findByText(/Suggest moving token refresh/i);

    // Normal chat exposes explicit Codex & Antigravity terminal handoff buttons
    expect(screen.getByTestId('turn-handoff-t-1')).toBeInTheDocument();
    expect(screen.getByTestId('turn-handoff-gemini-t-1')).toBeInTheDocument();

    // Enabling local-only hides external terminal handoff buttons
    await user.click(screen.getByTestId('chat-local-only-toggle'));
    expect(screen.queryByTestId('turn-handoff-t-1')).not.toBeInTheDocument();
    expect(screen.queryByTestId('turn-handoff-gemini-t-1')).not.toBeInTheDocument();

    // Offline local model chip is disabled and sending preserves draft
    expect(screen.getByTestId('chat-target-ollama:qwen2.5-coder:7b')).toBeDisabled();
    const composer = screen.getByTestId('chat-composer-input');
    await user.type(composer, 'Keep this draft safe');
    await user.click(screen.getByTestId('chat-send-btn'));
    expect(await screen.findByTestId('chat-action-error')).toHaveTextContent(/Draft preserved/i);
    expect(composer).toHaveValue('Keep this draft safe');
    expect(harness.sendChat).not.toHaveBeenCalled();
  });

  it('streams live thinking, executed commands, and immediate reply deltas, then reconciles collapsed saved trace without duplicating text', async () => {
    const user = userEvent.setup();
    const harness = createChatHarness();
    harness.chats[0].messages.push({
      id: 't-live',
      author: 'gemini',
      body: '',
      parentId: 't-1',
      targets: [],
      createdAt: '2026-12-23T08:42:00Z',
      status: 'generating',
      requestId: 'req-live',
      model: null,
      error: null,
    });

    render(App, { props: { backend: harness.backend } });
    expect(await screen.findByText(/Generating reply…/i)).toBeInTheDocument();

    // 1. Turn starts + thinking arrives -> "Generating reply…" disappears and live thinking opens
    harness.emitChatStream({
      workspace: '/repo/app',
      chatId: 'chat-a',
      turnId: 't-live',
      requestId: 'req-live',
      author: 'gemini',
      seq: 1,
      timestamp: '2026-12-23T08:42:00Z',
      kind: 'turn.started',
      model: 'gemini-3-pro',
    });
    harness.emitChatStream({
      workspace: '/repo/app',
      chatId: 'chat-a',
      turnId: 't-live',
      requestId: 'req-live',
      author: 'gemini',
      seq: 2,
      timestamp: '2026-12-23T08:42:01Z',
      kind: 'thinking.delta',
      text: 'Inspecting unit tests first…',
    });

    expect(await screen.findByTestId('turn-thinking-body-t-live')).toHaveTextContent(
      /Inspecting unit tests first…/i
    );
    expect(screen.queryByText(/Generating reply…/i)).not.toBeInTheDocument();

    // 2. Shell command executes with live output + exit code
    harness.emitChatStream({
      workspace: '/repo/app',
      chatId: 'chat-a',
      turnId: 't-live',
      requestId: 'req-live',
      author: 'gemini',
      seq: 3,
      timestamp: '2026-12-23T08:42:02Z',
      kind: 'activity.started',
      activityId: 'cmd-1',
      activity: {
        id: 'cmd-1',
        kind: 'command',
        title: 'run_command',
        detail: '$ cargo test --locked',
        status: 'running',
        output: '',
        outputTruncated: false,
        exitCode: null,
        durationMs: null,
        startedAt: '2026-12-23T08:42:02Z',
        finishedAt: null,
      },
    });
    harness.emitChatStream({
      workspace: '/repo/app',
      chatId: 'chat-a',
      turnId: 't-live',
      requestId: 'req-live',
      author: 'gemini',
      seq: 4,
      timestamp: '2026-12-23T08:42:03Z',
      kind: 'activity.output',
      activityId: 'cmd-1',
      text: '52 passed; 0 failed\n',
      outputTruncated: false,
    });
    harness.emitChatStream({
      workspace: '/repo/app',
      chatId: 'chat-a',
      turnId: 't-live',
      requestId: 'req-live',
      author: 'gemini',
      seq: 5,
      timestamp: '2026-12-23T08:42:04Z',
      kind: 'activity.completed',
      activityId: 'cmd-1',
      activity: {
        id: 'cmd-1',
        kind: 'command',
        title: 'run_command',
        detail: '$ cargo test --locked',
        status: 'succeeded',
        output: '52 passed; 0 failed\n',
        outputTruncated: false,
        exitCode: 0,
        durationMs: 410,
        startedAt: '2026-12-23T08:42:02Z',
        finishedAt: '2026-12-23T08:42:04Z',
      },
    });

    const actRow = await screen.findByTestId('turn-activity-cmd-1');
    expect(actRow).toHaveTextContent(/cargo test --locked/i);
    expect(actRow).toHaveTextContent(/exit 0/i);

    // 3. Immediate reply text deltas render BEFORE turn completes
    harness.emitChatStream({
      workspace: '/repo/app',
      chatId: 'chat-a',
      turnId: 't-live',
      requestId: 'req-live',
      author: 'gemini',
      seq: 6,
      timestamp: '2026-12-23T08:42:05Z',
      kind: 'message.delta',
      text: 'All checks ',
    });
    harness.emitChatStream({
      workspace: '/repo/app',
      chatId: 'chat-a',
      turnId: 't-live',
      requestId: 'req-live',
      author: 'gemini',
      seq: 7,
      timestamp: '2026-12-23T08:42:05Z',
      kind: 'message.delta',
      text: 'passed cleanly!',
    });

    await waitFor(() => {
      expect(screen.getByTestId('turn-body-t-live')).toHaveTextContent('All checks passed cleanly!');
      expect(screen.getByTestId('turn-status-t-live')).toHaveTextContent('streaming');
    });

    // 4. Turn completes and SQLite persisted snapshot arrives via chat-changed
    const persisted = harness.chats[0].messages.find((m) => m.id === 't-live')!;
    persisted.status = 'done';
    persisted.body = 'All checks passed cleanly!';
    persisted.thinking = 'Inspecting unit tests first…';
    persisted.activities = [
      {
        id: 'cmd-1',
        kind: 'command',
        title: 'run_command',
        detail: '$ cargo test --locked',
        status: 'succeeded',
        output: '52 passed; 0 failed\n',
        outputTruncated: false,
        exitCode: 0,
        durationMs: 410,
        startedAt: '2026-12-23T08:42:02Z',
        finishedAt: '2026-12-23T08:42:04Z',
      },
    ];
    harness.emitChatStream({
      workspace: '/repo/app',
      chatId: 'chat-a',
      turnId: 't-live',
      requestId: 'req-live',
      author: 'gemini',
      seq: 8,
      timestamp: '2026-12-23T08:42:06Z',
      kind: 'turn.completed',
      text: 'All checks passed cleanly!',
    });
    harness.emitChatChanged({ workspace: '/repo/app', chatId: 'chat-a' });

    await waitFor(() => {
      expect(screen.getByTestId('turn-status-t-live')).toHaveTextContent('done');
    });
    // Body appears exactly once (zero duplication!)
    expect(screen.getByTestId('turn-body-t-live').textContent?.trim()).toBe(
      'All checks passed cleanly!'
    );
    // Completed thinking & activities default to collapsed and re-open on click
    expect(screen.queryByTestId('turn-thinking-body-t-live')).not.toBeInTheDocument();
    expect(screen.queryByTestId('turn-activities-list-t-live')).not.toBeInTheDocument();

    await user.click(screen.getByTestId('turn-thinking-toggle-t-live'));
    expect(await screen.findByTestId('turn-thinking-body-t-live')).toHaveTextContent(
      /Inspecting unit tests first…/i
    );
    await user.click(screen.getByTestId('turn-activities-toggle-t-live'));
    expect(await screen.findByTestId('turn-activity-cmd-1')).toHaveTextContent(
      /cargo test --locked/i
    );
    await user.click(screen.getByTestId('turn-activity-output-toggle-cmd-1'));
    expect(await screen.findByTestId('turn-activity-output-cmd-1')).toHaveTextContent(
      /52 passed; 0 failed/i
    );
  });
});
