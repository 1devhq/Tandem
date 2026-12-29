import { describe, expect, it, vi } from 'vitest';
import { createBrowserFixtureBackend } from './fixtures';
import { createTauriBackend, isTauriRuntime, normalizeIpcError, resolveBackend } from './ipc';
import type { AgentStatus, Message } from './types';

describe('Tauri IPC contract (Milestone 1 frozen interface)', () => {
  it('invokes list_messages with empty object and returns ascending id order', async () => {
    const unsorted: Message[] = [
      {
        id: 2,
        sender: 'gemini',
        recipient: 'codex',
        body: 'Second',
        createdAt: '2026-12-23T08:20:00Z',
      },
      {
        id: 1,
        sender: 'codex',
        recipient: 'gemini',
        body: 'First',
        createdAt: '2026-12-23T08:19:00Z',
      },
    ];
    const invoker = vi.fn().mockResolvedValue(unsorted);
    const backend = createTauriBackend(invoker as never);

    expect(backend.mode).toBe('live');
    const result = await backend.listMessages();

    expect(invoker).toHaveBeenCalledWith('list_messages', {});
    expect(result.map((m) => m.id)).toEqual([1, 2]);
  });

  it('invokes send_message with camelCase keys and returns persisted Message', async () => {
    const persisted: Message = {
      id: 7,
      sender: 'codex',
      recipient: 'gemini',
      body: 'Ready for integration',
      createdAt: '2026-12-23T08:25:00Z',
    };
    const invoker = vi.fn().mockResolvedValue(persisted);
    const backend = createTauriBackend(invoker as never);

    const result = await backend.sendMessage({
      sender: 'codex',
      recipient: 'gemini',
      body: 'Ready for integration',
    });

    expect(invoker).toHaveBeenCalledWith('send_message', {
      sender: 'codex',
      recipient: 'gemini',
      body: 'Ready for integration',
    });
    expect(result).toEqual(persisted);
  });

  it('rejects identical sender and recipient without calling backend', async () => {
    const invoker = vi.fn();
    const backend = createTauriBackend(invoker as never);

    await expect(
      backend.sendMessage({ sender: 'codex', recipient: 'codex', body: 'loop' })
    ).rejects.toThrow('Sender and recipient must be distinct agents.');
    expect(invoker).not.toHaveBeenCalled();
  });

  it('invokes probe_agents with empty object and handles missing executables cleanly', async () => {
    const statuses: AgentStatus[] = [
      { agent: 'codex', available: true },
      { agent: 'gemini', available: false },
    ];
    const invoker = vi.fn().mockResolvedValue(statuses);
    const backend = createTauriBackend(invoker as never);

    const result = await backend.probeAgents();
    expect(invoker).toHaveBeenCalledWith('probe_agents', {});
    expect(result).toEqual(statuses);
  });

  it('surfaces readable string rejections from Tauri commands', async () => {
    const invoker = vi.fn().mockRejectedValue('SQLite database is locked');
    const backend = createTauriBackend(invoker as never);

    await expect(backend.listMessages()).rejects.toThrow('SQLite database is locked');
    expect(normalizeIpcError('Permission denied')).toBe('Permission denied');
    expect(normalizeIpcError(new Error('Disk full'))).toBe('Disk full');
  });

  it('rejects malformed payloads cleanly instead of crashing later', async () => {
    const invoker = vi.fn().mockResolvedValue([{ bad: true }]);
    const backend = createTauriBackend(invoker as never);

    await expect(backend.listMessages()).rejects.toThrow(/malformed/i);
  });

  it('isolates live runtime detection from browser fixture mode', () => {
    expect(isTauriRuntime({})).toBe(false);
    expect(isTauriRuntime({ __TAURI_INTERNALS__: {} })).toBe(true);
    expect(resolveBackend().mode).toBe('browser-fixture');
  });

  it('browser fixture backend persists in-memory only and enforces distinct agents', async () => {
    const fixture = createBrowserFixtureBackend({ initialMessages: [] });
    expect(fixture.mode).toBe('browser-fixture');
    expect(await fixture.listMessages()).toEqual([]);

    const saved = await fixture.sendMessage({
      sender: 'gemini',
      recipient: 'codex',
      body: 'Browser test handoff',
    });
    expect(saved.id).toBe(1);
    expect(saved.createdAt).toMatch(/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$/);
    expect(await fixture.listMessages()).toHaveLength(1);

    await expect(
      fixture.sendMessage({ sender: 'gemini', recipient: 'gemini', body: 'invalid' })
    ).rejects.toThrow(/distinct/i);
  });
});

describe('Tauri IPC contract (Milestone 2 terminals & workspace)', () => {
  it('invokes M2 workspace and PTY commands with exact camelCase keys and clamped dims', async () => {
    const invoker = vi.fn(async (cmd: string) => {
      if (cmd === 'select_workspace') return '/tmp/project';
      if (cmd === 'get_workspace') return '/tmp/project';
      if (cmd === 'list_sessions') {
        return [{ sessionId: 's-1', agent: 'codex', workspace: '/tmp/project' }];
      }
      if (cmd === 'start_session') {
        return { sessionId: 's-1', agent: 'codex', workspace: '/tmp/project' };
      }
      return undefined;
    });
    const backend = createTauriBackend(invoker as never);

    expect(await backend.selectWorkspace()).toBe('/tmp/project');
    expect(invoker).toHaveBeenCalledWith('select_workspace', {});

    expect(await backend.getWorkspace()).toBe('/tmp/project');
    expect(invoker).toHaveBeenCalledWith('get_workspace', {});

    expect(await backend.listSessions()).toHaveLength(1);
    expect(invoker).toHaveBeenCalledWith('list_sessions', {});

    const session = await backend.startSession({
      agent: 'codex',
      workspace: '/tmp/project',
      cols: 1500,
      rows: 0,
    });
    expect(session.sessionId).toBe('s-1');
    expect(invoker).toHaveBeenCalledWith('start_session', {
      agent: 'codex',
      workspace: '/tmp/project',
      cols: 1000,
      rows: 1,
    });

    await backend.writeInput({ sessionId: 's-1', data: 'echo hi' });
    expect(invoker).toHaveBeenCalledWith('write_input', { sessionId: 's-1', data: 'echo hi' });

    await backend.resizeSession({ sessionId: 's-1', cols: 120, rows: 40 });
    expect(invoker).toHaveBeenCalledWith('resize_session', {
      sessionId: 's-1',
      cols: 120,
      rows: 40,
    });

    await backend.stopSession('s-1');
    expect(invoker).toHaveBeenCalledWith('stop_session', { sessionId: 's-1' });
  });

  it('registers terminal-output and terminal-exit listeners, filters malformed payloads, and disposes cleanly', async () => {
    const callbacks = new Map<string, (ev: { payload: unknown }) => void>();
    const unlistenOut = vi.fn();
    const unlistenExit = vi.fn();

    const listener = vi.fn(async (eventName: string, cb: (ev: { payload: unknown }) => void) => {
      callbacks.set(eventName, cb);
      return eventName === 'terminal-output' ? unlistenOut : unlistenExit;
    });

    const backend = createTauriBackend(vi.fn(), listener as never);
    const receivedOut: unknown[] = [];
    const receivedExit: unknown[] = [];

    const offOut = await backend.listenTerminalOutput((e) => receivedOut.push(e));
    const offExit = await backend.listenTerminalExit((e) => receivedExit.push(e));

    callbacks.get('terminal-output')?.({ payload: { bad: true } });
    callbacks.get('terminal-output')?.({
      payload: { sessionId: 's-1', agent: 'codex', seq: 1, data: 'hello' },
    });

    callbacks.get('terminal-exit')?.({ payload: { sessionId: '', agent: 'codex', seq: 0 } });
    callbacks.get('terminal-exit')?.({
      payload: { sessionId: 's-1', agent: 'codex', seq: 2, exitCode: 0, error: null },
    });

    expect(receivedOut).toEqual([{ sessionId: 's-1', agent: 'codex', seq: 1, data: 'hello' }]);
    expect(receivedExit).toEqual([
      { sessionId: 's-1', agent: 'codex', seq: 2, exitCode: 0, error: null },
    ]);

    offOut();
    offExit();
    expect(unlistenOut).toHaveBeenCalledTimes(1);
    expect(unlistenExit).toHaveBeenCalledTimes(1);
  });

  it('invokes M2 chat & provider commands and listens to chat-changed', async () => {
    const sampleChat = {
      id: 'c-1',
      workspace: '/tmp/project',
      title: 'Test',
      instructions: '',
      draft: '',
      participants: ['codex'],
      draftTargets: ['codex'],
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
      messages: [],
    };
    const invoker = vi.fn(async (cmd: string) => {
      if (cmd === 'list_providers') return { ollamaError: null, participants: [] };
      if (cmd === 'list_chats') return [sampleChat];
      if (cmd === 'preview_chat') return { prompt: 'hello', omitted: 1 };
      return sampleChat;
    });
    const unlistenChat = vi.fn();
    const chatHandlers: Array<(ev: { payload: unknown }) => void> = [];
    const listener = vi.fn(async (_name: string, cb: (ev: { payload: unknown }) => void) => {
      chatHandlers.push(cb);
      return unlistenChat;
    });

    const backend = createTauriBackend(invoker as never, listener as never);
    expect(await backend.listProviders()).toEqual({ ollamaError: null, participants: [] });
    expect(await backend.listChats('/tmp/project')).toHaveLength(1);
    expect(await backend.createChat('/tmp/project', 'Test')).toEqual(sampleChat);
    expect(await backend.previewChat('/tmp/project', 'c-1', 'hi', null)).toEqual({
      prompt: 'hello',
      omitted: 1,
    });
    await backend.sendChat({
      workspace: '/tmp/project',
      chatId: 'c-1',
      body: 'hi',
      parentId: null,
      targets: ['codex'],
      confirmExternal: true,
    });
    expect(invoker).toHaveBeenCalledWith('send_chat', {
      workspace: '/tmp/project',
      chatId: 'c-1',
      body: 'hi',
      parentId: null,
      targets: ['codex'],
      confirmExternal: true,
    });

    const events: unknown[] = [];
    const off = await backend.listenChatChanged((ev) => events.push(ev));
    chatHandlers[0]?.({ payload: { workspace: '/tmp/project', chatId: 'c-1' } });
    expect(events).toEqual([{ workspace: '/tmp/project', chatId: 'c-1' }]);
    off();
    expect(unlistenChat).toHaveBeenCalledTimes(1);
  });
});
