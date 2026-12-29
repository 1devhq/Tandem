import { describe, expect, it, vi } from 'vitest';
import { chunkUtf8, MAX_WRITE_CHUNK_BYTES, utf8ByteLength } from './chunking';
import { createTandemStore } from './store.svelte';
import type {
  Message,
  Session,
  TandemBackend,
  TerminalExitEvent,
  TerminalOutputEvent,
} from './types';

interface MockBackendHarness {
  backend: TandemBackend;
  emitOutput: (event: TerminalOutputEvent) => void;
  emitExit: (event: TerminalExitEvent) => void;
  unlistenOutput: ReturnType<typeof vi.fn>;
  unlistenExit: ReturnType<typeof vi.fn>;
}

function makeMockHarness(overrides: Partial<TandemBackend> = {}): MockBackendHarness {
  let outHandler: ((event: TerminalOutputEvent) => void) | null = null;
  let exitHandler: ((event: TerminalExitEvent) => void) | null = null;
  const unlistenOutput = vi.fn(() => {
    outHandler = null;
  });
  const unlistenExit = vi.fn(() => {
    exitHandler = null;
  });

  const backend: TandemBackend = {
    mode: 'live',
    listMessages: vi.fn().mockResolvedValue([]),
    sendMessage: vi.fn(),
    probeAgents: vi.fn().mockResolvedValue([
      { agent: 'codex', available: true },
      { agent: 'gemini', available: false },
    ]),
    selectWorkspace: vi.fn().mockResolvedValue('/tmp/project'),
    getWorkspace: vi.fn().mockResolvedValue(null),
    listSessions: vi.fn().mockResolvedValue([]),
    startSession: vi.fn(),
    writeInput: vi.fn().mockResolvedValue(undefined),
    resizeSession: vi.fn().mockResolvedValue(undefined),
    stopSession: vi.fn().mockResolvedValue(undefined),
    listenTerminalOutput: vi.fn(async (handler) => {
      outHandler = handler;
      return unlistenOutput;
    }),
    listenTerminalExit: vi.fn(async (handler) => {
      exitHandler = handler;
      return unlistenExit;
    }),
    listProviders: vi.fn().mockResolvedValue({ ollamaError: null, participants: [] }),
    listChats: vi.fn().mockResolvedValue([]),
    createChat: vi.fn(),
    moveChat: vi.fn(),
    updateChat: vi.fn(),
    branchChat: vi.fn(),
    previewChat: vi.fn(),
    sendChat: vi.fn(),
    cancelChat: vi.fn(),
    retryChat: vi.fn(),
    listenChatChanged: vi.fn(async () => () => {}),
    ...overrides,
  };

  return {
    backend,
    emitOutput: (event) => outHandler?.(event),
    emitExit: (event) => exitHandler?.(event),
    unlistenOutput,
    unlistenExit,
  };
}

describe('TandemStore Milestone 1 state management', () => {
  it('loads messages and agent statuses independently on init', async () => {
    const { backend } = makeMockHarness({
      listMessages: vi.fn().mockRejectedValue('Database unavailable'),
      probeAgents: vi.fn().mockResolvedValue([
        { agent: 'codex', available: true },
        { agent: 'gemini', available: false },
      ]),
    });

    const store = createTandemStore(backend);
    await store.init();

    expect(store.messagesError).toBe('Database unavailable');
    expect(store.agentsError).toBeNull();
    expect(store.agentStatusMap.codex?.available).toBe(true);
    expect(store.agentStatusMap.gemini?.available).toBe(false);
    store.dispose();
  });

  it('refreshes message history after send_message succeeds and clears draft', async () => {
    const persisted: Message = {
      id: 1,
      sender: 'codex',
      recipient: 'gemini',
      body: 'Handoff note',
      createdAt: '2026-12-23T08:30:00Z',
    };
    const listMessages = vi.fn().mockResolvedValueOnce([]).mockResolvedValueOnce([persisted]);
    const sendMessage = vi.fn().mockResolvedValue(persisted);
    const { backend } = makeMockHarness({ listMessages, sendMessage });

    const store = createTandemStore(backend);
    await store.init();

    store.draft = '  Handoff note  ';
    const created = await store.recordHandoff();

    expect(created).toEqual(persisted);
    expect(sendMessage).toHaveBeenCalledWith({
      sender: 'codex',
      recipient: 'gemini',
      body: 'Handoff note',
    });
    expect(listMessages).toHaveBeenCalledTimes(2);
    expect(store.messages).toEqual([persisted]);
    expect(store.draft).toBe('');
    expect(store.sendError).toBeNull();
    store.dispose();
  });

  it('preserves draft and shows readable error if send_message fails', async () => {
    const { backend } = makeMockHarness({
      sendMessage: vi.fn().mockRejectedValue('Write failed: read-only SQLite file'),
    });

    const store = createTandemStore(backend);
    store.draft = 'Important handoff text';

    const result = await store.recordHandoff();

    expect(result).toBeNull();
    expect(store.draft).toBe('Important handoff text');
    expect(store.sendError).toBe('Write failed: read-only SQLite file');
    store.dispose();
  });

  it('keeps sender and recipient strictly distinct when swapping direction', () => {
    const { backend } = makeMockHarness();
    const store = createTandemStore(backend);
    expect(store.sender).toBe('codex');
    expect(store.recipient).toBe('gemini');

    store.swapDirection();
    expect(store.sender).toBe('gemini');
    expect(store.recipient).toBe('codex');

    store.setSender('codex');
    expect(store.sender).toBe('codex');
    expect(store.recipient).toBe('gemini');
    store.dispose();
  });

  it('filters messages by direction and search query without mutating order', async () => {
    const messages: Message[] = [
      {
        id: 1,
        sender: 'codex',
        recipient: 'gemini',
        body: 'Backend schema ready',
        createdAt: '2026-12-23T08:20:00Z',
      },
      {
        id: 2,
        sender: 'gemini',
        recipient: 'codex',
        body: 'Frontend build green',
        createdAt: '2026-12-23T08:21:00Z',
      },
    ];
    const { backend } = makeMockHarness({ listMessages: vi.fn().mockResolvedValue(messages) });
    const store = createTandemStore(backend);
    await store.init();

    store.directionFilter = 'gemini-to-codex';
    expect(store.filteredMessages.map((m) => m.id)).toEqual([2]);

    store.directionFilter = 'all';
    store.searchQuery = 'schema';
    expect(store.filteredMessages.map((m) => m.id)).toEqual([1]);

    store.clearFilters();
    expect(store.filteredMessages.map((m) => m.id)).toEqual([1, 2]);
    store.dispose();
  });

  it('ignores stale overlapping refreshMessages responses', async () => {
    let resolveFirst!: (value: Message[]) => void;
    let resolveSecond!: (value: Message[]) => void;

    const listMessages = vi
      .fn()
      .mockImplementationOnce(() => new Promise<Message[]>((r) => (resolveFirst = r)))
      .mockImplementationOnce(() => new Promise<Message[]>((r) => (resolveSecond = r)));

    const { backend } = makeMockHarness({ listMessages });
    const store = createTandemStore(backend);

    const p1 = store.refreshMessages();
    const p2 = store.refreshMessages();

    const newer: Message[] = [
      {
        id: 2,
        sender: 'gemini',
        recipient: 'codex',
        body: 'Newer',
        createdAt: '2026-12-23T08:31:00Z',
      },
    ];
    const stale: Message[] = [
      {
        id: 1,
        sender: 'codex',
        recipient: 'gemini',
        body: 'Stale',
        createdAt: '2026-12-23T08:30:00Z',
      },
    ];

    resolveSecond(newer);
    await p2;
    resolveFirst(stale);
    await p1;

    expect(store.messages).toEqual(newer);
    expect(store.loadingMessages).toBe(false);
    store.dispose();
  });

  it('prevents duplicate in-flight recordHandoff sends and preserves draft edits made during send', async () => {
    let resolveSend!: (value: Message) => void;
    const sendMessage = vi
      .fn()
      .mockImplementation(() => new Promise<Message>((r) => (resolveSend = r)));
    const persisted: Message = {
      id: 3,
      sender: 'codex',
      recipient: 'gemini',
      body: 'Original',
      createdAt: '2026-12-23T08:35:00Z',
    };
    const { backend } = makeMockHarness({
      sendMessage,
      listMessages: vi.fn().mockResolvedValue([persisted]),
    });
    const store = createTandemStore(backend);

    store.draft = 'Original';
    const firstCall = store.recordHandoff();
    const duplicateCall = store.recordHandoff();
    expect(await duplicateCall).toBeNull();
    expect(sendMessage).toHaveBeenCalledTimes(1);

    store.draft = 'Edited while sending';
    resolveSend(persisted);
    expect(await firstCall).toEqual(persisted);
    expect(store.draft).toBe('Edited while sending');
    store.dispose();
  });
});

describe('TandemStore Milestone 2 terminals, chunking, and handoff delivery', () => {
  it('preserves existing workspace when select_workspace returns null (cancel)', async () => {
    const selectWorkspace = vi
      .fn()
      .mockResolvedValueOnce('/tmp/first')
      .mockResolvedValueOnce(null);
    const { backend } = makeMockHarness({ selectWorkspace });
    const store = createTandemStore(backend);

    expect(await store.selectWorkspace()).toBe('/tmp/first');
    expect(await store.selectWorkspace()).toBe('/tmp/first');
    expect(store.workspace).toBe('/tmp/first');
    store.dispose();
  });

  it('buffers early output and exit events before start_session resolves and drops stale session IDs', async () => {
    let resolveStart!: (s: Session) => void;
    const startSession = vi.fn(
      () => new Promise<Session>((resolve) => (resolveStart = resolve))
    );
    const { backend, emitOutput, emitExit } = makeMockHarness({
      getWorkspace: vi.fn().mockResolvedValue('/tmp/repo'),
      startSession,
    });
    const store = createTandemStore(backend);
    await store.init();

    const startPromise = store.startSession('codex', 100, 30);
    await vi.waitFor(() => {
      expect(startSession).toHaveBeenCalledTimes(1);
    });

    // Events arrive BEFORE start_session resolves, including out-of-order seq and an unrelated stale ID
    emitOutput({ sessionId: 'stale-old', agent: 'codex', seq: 1, data: 'IGNORE_ME' });
    emitOutput({ sessionId: 'codex-1', agent: 'codex', seq: 2, data: ' world' });
    emitOutput({ sessionId: 'codex-1', agent: 'codex', seq: 1, data: 'hello' });
    emitExit({ sessionId: 'codex-1', agent: 'codex', seq: 3, exitCode: 0, error: null });

    resolveStart({ sessionId: 'codex-1', agent: 'codex', workspace: '/tmp/repo' });
    await startPromise;

    expect(store.getPaneOutputSnapshot('codex')).toBe('hello world');
    expect(store.panes.codex.status).toBe('exited');
    expect(store.panes.codex.lastExitCode).toBe(0);
    expect(store.panes.codex.session).toBeNull();

    // Late output for retired session is discarded
    emitOutput({ sessionId: 'codex-1', agent: 'codex', seq: 4, data: 'LATE' });
    expect(store.getPaneOutputSnapshot('codex')).toBe('hello world');
    store.dispose();
  });

  it('chunks UTF-8 writes above 64 KiB in order and reports partial delivery on failure', async () => {
    const written: string[] = [];
    const writeInput = vi.fn(async ({ data }: { sessionId: string; data: string }) => {
      if (written.length === 1) {
        throw new Error('Terminal closed during input.');
      }
      written.push(data);
    });

    const { backend } = makeMockHarness({
      getWorkspace: vi.fn().mockResolvedValue('/tmp/repo'),
      startSession: vi.fn().mockResolvedValue({
        sessionId: 'gem-1',
        agent: 'gemini',
        workspace: '/tmp/repo',
      }),
      writeInput,
    });

    const store = createTandemStore(backend);
    await store.init();
    await store.startSession('gemini', 80, 24);

    // Build a >70 KiB UTF-8 string with multi-byte characters
    const bigText = '✓α'.repeat(18_000); // 18000 * 5 bytes = 90,000 bytes
    const chunks = chunkUtf8(bigText, MAX_WRITE_CHUNK_BYTES);
    expect(chunks.length).toBeGreaterThanOrEqual(3);
    expect(chunks.join('')).toBe(bigText);
    for (const c of chunks) {
      expect(utf8ByteLength(c)).toBeLessThanOrEqual(MAX_WRITE_CHUNK_BYTES);
    }

    const ok = await store.writeToSession('gemini', 'gem-1', bigText);
    expect(ok).toBe(false);
    expect(writeInput).toHaveBeenCalledTimes(2);
    expect(store.panes.gemini.lastError).toMatch(/Partial delivery: wrote \d+ of 90000 bytes/);
    store.dispose();
  });

  it('rejects stale or exited session on handoff confirmation and keeps SQLite recording distinct', async () => {
    const sendMessage = vi.fn();
    const writeInput = vi.fn().mockResolvedValue(undefined);
    const { backend, emitExit } = makeMockHarness({
      getWorkspace: vi.fn().mockResolvedValue('/tmp/repo'),
      startSession: vi.fn().mockResolvedValue({
        sessionId: 'gem-1',
        agent: 'gemini',
        workspace: '/tmp/repo',
      }),
      sendMessage,
      writeInput,
    });

    const store = createTandemStore(backend);
    await store.init();
    await store.startSession('gemini', 80, 24);

    const handoff: Message = {
      id: 4,
      sender: 'codex',
      recipient: 'gemini',
      body: 'Please verify TerminalPane resize cleanup',
      createdAt: '2026-12-23T08:40:00Z',
    };

    store.openHandoffPreview(handoff);
    expect(store.handoffPreviewValidation.ok).toBe(true);

    // Session exits BEFORE user confirms
    emitExit({ sessionId: 'gem-1', agent: 'gemini', seq: 1, exitCode: 0, error: null });
    expect(store.handoffPreviewValidation.ok).toBe(false);

    const delivered = await store.confirmHandoffDelivery();
    expect(delivered).toBe(false);
    expect(writeInput).not.toHaveBeenCalled();
    expect(sendMessage).not.toHaveBeenCalled();
    store.dispose();
  });

  it('disposes Tauri listeners even when dispose() is called before listen resolves', async () => {
    let resolveOut!: (fn: () => void) => void;
    const lateUnlisten = vi.fn();
    const { backend } = makeMockHarness({
      listenTerminalOutput: vi.fn(
        () => new Promise<() => void>((resolve) => (resolveOut = resolve))
      ),
    });

    const store = createTandemStore(backend);
    const ready = store.ensureTerminalListeners();
    store.dispose();
    resolveOut(lateUnlisten);
    await ready;

    expect(lateUnlisten).toHaveBeenCalledTimes(1);
  });

  it('cleans up partial listener registration on failure and succeeds on retry', async () => {
    const firstOutUnlisten = vi.fn();
    const retryOutUnlisten = vi.fn();
    const retryExitUnlisten = vi.fn();

    const listenTerminalOutput = vi
      .fn()
      .mockResolvedValueOnce(firstOutUnlisten)
      .mockResolvedValueOnce(retryOutUnlisten);
    const listenTerminalExit = vi
      .fn()
      .mockRejectedValueOnce(new Error('ACL denied'))
      .mockResolvedValueOnce(retryExitUnlisten);

    const { backend } = makeMockHarness({ listenTerminalOutput, listenTerminalExit });
    const store = createTandemStore(backend);

    await expect(store.ensureTerminalListeners()).rejects.toThrow('ACL denied');
    expect(firstOutUnlisten).toHaveBeenCalledTimes(1);

    await expect(store.ensureTerminalListeners()).resolves.toBeUndefined();
    store.dispose();
    expect(retryOutUnlisten).toHaveBeenCalledTimes(1);
    expect(retryExitUnlisten).toHaveBeenCalledTimes(1);
  });

  it('blocks rapid double-start across await ensureTerminalListeners', async () => {
    let resolveListen!: (fn: () => void) => void;
    const startSession = vi.fn().mockResolvedValue({
      sessionId: 'codex-1',
      agent: 'codex',
      workspace: '/tmp/repo',
    });

    const { backend } = makeMockHarness({
      getWorkspace: vi.fn().mockResolvedValue('/tmp/repo'),
      listenTerminalOutput: vi.fn(
        () => new Promise<() => void>((resolve) => (resolveListen = resolve))
      ),
      startSession,
    });

    const store = createTandemStore(backend);
    store.workspace = '/tmp/repo';

    const first = store.startSession('codex', 80, 24);
    const second = store.startSession('codex', 80, 24);
    expect(store.panes.codex.status).toBe('starting');

    resolveListen(() => {});
    await Promise.all([first, second]);

    expect(startSession).toHaveBeenCalledTimes(1);
    store.dispose();
  });

  it('rejects invisible terminal control sequences in handoff preview', async () => {
    const writeInput = vi.fn();
    const { backend } = makeMockHarness({
      getWorkspace: vi.fn().mockResolvedValue('/tmp/repo'),
      startSession: vi.fn().mockResolvedValue({
        sessionId: 'gem-1',
        agent: 'gemini',
        workspace: '/tmp/repo',
      }),
      writeInput,
    });

    const store = createTandemStore(backend);
    await store.init();
    await store.startSession('gemini', 80, 24);

    store.openHandoffPreview({
      id: 12,
      sender: 'codex',
      recipient: 'gemini',
      body: 'normal\x1b]0;spoof\x07',
      createdAt: '2026-12-23T08:48:00Z',
    });

    expect(store.handoffPreviewValidation.ok).toBe(false);
    expect(await store.confirmHandoffDelivery()).toBe(false);
    expect(writeInput).not.toHaveBeenCalled();
    store.dispose();
  });

  it('blocks terminal handoff from local-only chats including revalidation if localOnly toggles after preview opens', async () => {
    const writeInput = vi.fn();
    const chat = {
      id: 'c-1',
      workspace: '/tmp/repo',
      title: 'Private',
      instructions: '',
      draft: '',
      participants: ['codex'],
      draftTargets: [],
      draftParentId: null,
      pinned: false,
      archived: false,
      localOnly: false,
      pins: [],
      bookmarks: [],
      lastReadId: null,
      scrollTop: 0,
      createdAt: '2026-12-23T08:40:00Z',
      updatedAt: '2026-12-23T08:40:00Z',
      messages: [
        {
          id: 'm-1',
          author: 'user',
          body: 'Sensitive local note',
          parentId: null,
          targets: [],
          createdAt: '2026-12-23T08:40:00Z',
          status: 'done' as const,
          requestId: null,
          model: null,
          error: null,
        },
      ],
    };
    const { backend } = makeMockHarness({
      getWorkspace: vi.fn().mockResolvedValue('/tmp/repo'),
      listChats: vi.fn().mockResolvedValue([chat]),
      updateChat: vi.fn(async (_ws, _cid, patch) => ({ ...chat, ...patch })),
      startSession: vi.fn().mockResolvedValue({
        sessionId: 'codex-1',
        agent: 'codex',
        workspace: '/tmp/repo',
      }),
      writeInput,
    });

    const store = createTandemStore(backend);
    await store.init();
    await store.startSession('codex', 80, 24);

    // Open terminal handoff while chat is normal
    expect(store.openTurnHandoffToTerminal('c-1', chat.messages[0], 'codex')).toBe(true);
    expect(store.handoffPreviewValidation.ok).toBe(true);

    // Toggle chat to localOnly BEFORE confirming -> revalidation blocks delivery!
    await store.patchChat('c-1', { localOnly: true });
    expect(store.handoffPreviewValidation.ok).toBe(false);
    expect(await store.confirmHandoffDelivery()).toBe(false);
    expect(writeInput).not.toHaveBeenCalled();

    // Direct open on localOnly chat is immediately rejected
    store.cancelHandoffPreview();
    expect(store.openTurnHandoffToTerminal('c-1', chat.messages[0], 'codex')).toBe(false);
    store.dispose();
  });
});
