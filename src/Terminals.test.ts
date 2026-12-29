import { render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import App from './App.svelte';
import type { TerminalFactory, TerminalInstance, TerminalSize } from './lib/terminalAdapter';
import type {
  Agent,
  Message,
  Session,
  TandemBackend,
  TerminalExitEvent,
  TerminalOutputEvent,
} from './lib/types';

interface FakeTerminalControl {
  writes: string[];
  disposed: boolean;
  clearedCount: number;
  focusCount: number;
  triggerInput: (data: string) => void;
  triggerResize: (size: TerminalSize) => void;
}

function createFakeTerminalFactory(): {
  factory: TerminalFactory;
  instances: FakeTerminalControl[];
} {
  const instances: FakeTerminalControl[] = [];

  const factory: TerminalFactory = (): TerminalInstance => {
    let dataHandler: ((data: string) => void) | null = null;
    let resizeHandler: ((size: TerminalSize) => void) | null = null;
    const control: FakeTerminalControl = {
      writes: [],
      disposed: false,
      clearedCount: 0,
      focusCount: 0,
      triggerInput(data: string) {
        dataHandler?.(data);
      },
      triggerResize(size: TerminalSize) {
        resizeHandler?.(size);
      },
    };
    instances.push(control);

    return {
      open: vi.fn(),
      write: (data: string) => {
        control.writes.push(data);
      },
      clear: () => {
        control.clearedCount += 1;
      },
      focus: () => {
        control.focusCount += 1;
      },
      fit: () => ({ cols: 100, rows: 30 }),
      onData: (handler) => {
        dataHandler = handler;
        return () => {
          dataHandler = null;
        };
      },
      onResize: (handler) => {
        resizeHandler = handler;
        return () => {
          resizeHandler = null;
        };
      },
      dispose: () => {
        control.disposed = true;
        dataHandler = null;
        resizeHandler = null;
      },
    };
  };

  return { factory, instances };
}

function createTerminalBackendHarness(messages: Message[] = []) {
  let outHandler: ((event: TerminalOutputEvent) => void) | null = null;
  let exitHandler: ((event: TerminalExitEvent) => void) | null = null;
  const unlistenOutput = vi.fn(() => {
    outHandler = null;
  });
  const unlistenExit = vi.fn(() => {
    exitHandler = null;
  });

  let workspace: string | null = null;
  let sessionCounter = 0;

  const selectWorkspace = vi.fn(async () => {
    workspace = '/Users/yicket/demo-repo';
    return workspace;
  });
  const getWorkspace = vi.fn(async () => workspace);
  const startSession = vi.fn(async ({ agent, workspace: ws }: { agent: Agent; workspace: string }) => {
    sessionCounter += 1;
    const session: Session = {
      sessionId: `${agent}-sess-${sessionCounter}`,
      agent,
      workspace: ws,
    };
    return session;
  });
  const writeInput = vi.fn(async () => {});
  const resizeSession = vi.fn(async () => {});
  const stopSession = vi.fn(async () => {});
  const sendMessage = vi.fn();

  const backend: TandemBackend = {
    mode: 'live',
    listMessages: vi.fn(async () => messages),
    sendMessage,
    probeAgents: vi.fn(async () => [
      { agent: 'codex' as const, available: true },
      { agent: 'gemini' as const, available: true },
    ]),
    selectWorkspace,
    getWorkspace,
    listSessions: vi.fn(async () => []),
    startSession,
    writeInput,
    resizeSession,
    stopSession,
    listenTerminalOutput: vi.fn(async (handler) => {
      outHandler = handler;
      return unlistenOutput;
    }),
    listenTerminalExit: vi.fn(async (handler) => {
      exitHandler = handler;
      return unlistenExit;
    }),
    listProviders: vi.fn(async () => ({ ollamaError: null, participants: [] })),
    listChats: vi.fn(async () => []),
    createChat: vi.fn(),
    moveChat: vi.fn(),
    updateChat: vi.fn(),
    branchChat: vi.fn(),
    previewChat: vi.fn(),
    sendChat: vi.fn(),
    cancelChat: vi.fn(),
    retryChat: vi.fn(),
    listenChatChanged: vi.fn(async () => () => {}),
  };

  return {
    backend,
    selectWorkspace,
    startSession,
    writeInput,
    resizeSession,
    stopSession,
    sendMessage,
    unlistenOutput,
    unlistenExit,
    emitOutput: (event: TerminalOutputEvent) => outHandler?.(event),
    emitExit: (event: TerminalExitEvent) => exitHandler?.(event),
  };
}

describe('Terminals view (Milestone 2)', () => {
  it('routes mixed output strictly to matching panes and isolates keyboard input by focus', async () => {
    const user = userEvent.setup();
    const harness = createTerminalBackendHarness();
    const { factory, instances } = createFakeTerminalFactory();

    render(App, { props: { backend: harness.backend, terminalFactory: factory } });
    await user.click(screen.getByTestId('nav-terminals'));

    await user.click(screen.getByTestId('select-workspace-btn'));
    expect(await screen.findByTestId('workspace-path')).toHaveTextContent('/Users/yicket/demo-repo');

    await user.click(screen.getByTestId('pane-start-codex'));
    await user.click(screen.getByTestId('pane-start-gemini'));

    await waitFor(() => {
      expect(screen.getByTestId('pane-status-codex')).toHaveTextContent('Running');
      expect(screen.getByTestId('pane-status-gemini')).toHaveTextContent('Running');
    });

    const [codexTerm, geminiTerm] = instances;

    // Emit interleaved output for both sessions plus an unknown session ID
    harness.emitOutput({ sessionId: 'codex-sess-1', agent: 'codex', seq: 1, data: 'CODEX_A\n' });
    harness.emitOutput({ sessionId: 'gemini-sess-2', agent: 'gemini', seq: 1, data: 'GEMINI_1\n' });
    harness.emitOutput({ sessionId: 'unknown-999', agent: 'codex', seq: 1, data: 'NOISE\n' });
    harness.emitOutput({ sessionId: 'codex-sess-1', agent: 'codex', seq: 2, data: 'CODEX_B\n' });

    expect(codexTerm.writes).toEqual(['CODEX_A\n', 'CODEX_B\n']);
    expect(geminiTerm.writes).toEqual(['GEMINI_1\n']);

    // Gemini is currently focused after starting second; typing in codexTerm should NOT send while unfocused
    expect(screen.getByTestId('terminal-pane-gemini')).toHaveAttribute('data-focused', 'true');
    codexTerm.triggerInput('should-ignore');
    expect(harness.writeInput).not.toHaveBeenCalled();

    geminiTerm.triggerInput('ls\r');
    await waitFor(() => {
      expect(harness.writeInput).toHaveBeenCalledWith({
        sessionId: 'gemini-sess-2',
        data: 'ls\r',
      });
    });

    // Switch focus to Codex pane and verify input routes to codex-sess-1 only
    await user.click(screen.getByTestId('terminal-viewport-codex'));
    expect(screen.getByTestId('terminal-pane-codex')).toHaveAttribute('data-focused', 'true');
    codexTerm.triggerInput('pwd\r');
    await waitFor(() => {
      expect(harness.writeInput).toHaveBeenCalledWith({
        sessionId: 'codex-sess-1',
        data: 'pwd\r',
      });
    });
  });

  it('handles disconnected/exited sessions cleanly without auto-restart or silent writes', async () => {
    const user = userEvent.setup();
    const harness = createTerminalBackendHarness();
    const { factory, instances } = createFakeTerminalFactory();

    render(App, { props: { backend: harness.backend, terminalFactory: factory } });
    await user.click(screen.getByTestId('nav-terminals'));
    await user.click(screen.getByTestId('select-workspace-btn'));
    await user.click(screen.getByTestId('pane-start-codex'));

    await waitFor(() => {
      expect(screen.getByTestId('pane-status-codex')).toHaveTextContent('Running');
    });

    harness.emitExit({
      sessionId: 'codex-sess-1',
      agent: 'codex',
      seq: 1,
      exitCode: 130,
      error: null,
    });

    expect(await screen.findByTestId('pane-exit-bar-codex')).toHaveTextContent(/code 130/i);
    expect(harness.startSession).toHaveBeenCalledTimes(1);

    // Typing into an exited pane shows readable error and does NOT call writeInput
    instances[0].triggerInput('echo nope\r');
    expect(await screen.findByTestId('pane-error-codex')).toHaveTextContent(/not running/i);
    expect(harness.writeInput).not.toHaveBeenCalled();
  });

  it('previews exact handoff text, supports canceling with zero writes, and confirms without auto-Enter or SQLite writes', async () => {
    const user = userEvent.setup();
    const savedHandoff: Message = {
      id: 9,
      sender: 'codex',
      recipient: 'gemini',
      body: 'Check listener cleanup in TerminalPane.svelte',
      createdAt: '2026-12-23T08:45:00Z',
    };
    const harness = createTerminalBackendHarness([savedHandoff]);
    const { factory } = createFakeTerminalFactory();

    render(App, { props: { backend: harness.backend, terminalFactory: factory } });
    await user.click(screen.getByTestId('nav-terminals'));
    await user.click(screen.getByTestId('select-workspace-btn'));
    await user.click(screen.getByTestId('pane-start-gemini'));

    await waitFor(() => {
      expect(screen.getByTestId('pane-status-gemini')).toHaveTextContent('Running');
    });

    // Open preview and CANCEL -> zero writes
    await user.click(screen.getByTestId('review-send-handoff-btn'));
    expect(await screen.findByTestId('handoff-preview-body')).toHaveTextContent(
      'Check listener cleanup in TerminalPane.svelte'
    );
    await user.click(screen.getByTestId('handoff-cancel-btn'));
    expect(screen.queryByTestId('handoff-delivery-modal')).not.toBeInTheDocument();
    expect(harness.writeInput).not.toHaveBeenCalled();

    // Open preview and CONFIRM -> exact text written (no trailing \r or \n), no sendMessage
    await user.click(screen.getByTestId('review-send-handoff-btn'));
    await user.click(screen.getByTestId('handoff-confirm-btn'));

    await waitFor(() => {
      expect(harness.writeInput).toHaveBeenCalledWith({
        sessionId: 'gemini-sess-1',
        data: 'Check listener cleanup in TerminalPane.svelte',
      });
    });
    expect(harness.sendMessage).not.toHaveBeenCalled();
    expect(await screen.findByTestId('pane-notice-gemini')).toHaveTextContent(
      /Enter not auto-sent; agent reading\/action not verified/i
    );
  });

  it('disables confirm and shows stale-session error when target session exits while preview is open', async () => {
    const user = userEvent.setup();
    const savedHandoff: Message = {
      id: 10,
      sender: 'codex',
      recipient: 'gemini',
      body: 'Do not write to stale session',
      createdAt: '2026-12-23T08:46:00Z',
    };
    const harness = createTerminalBackendHarness([savedHandoff]);
    const { factory } = createFakeTerminalFactory();

    render(App, { props: { backend: harness.backend, terminalFactory: factory } });
    await user.click(screen.getByTestId('nav-terminals'));
    await user.click(screen.getByTestId('select-workspace-btn'));
    await user.click(screen.getByTestId('pane-start-gemini'));

    await waitFor(() => {
      expect(screen.getByTestId('pane-status-gemini')).toHaveTextContent('Running');
    });

    await user.click(screen.getByTestId('review-send-handoff-btn'));
    expect(await screen.findByTestId('handoff-confirm-btn')).toBeEnabled();

    harness.emitExit({
      sessionId: 'gemini-sess-1',
      agent: 'gemini',
      seq: 1,
      exitCode: 0,
      error: null,
    });

    expect(await screen.findByTestId('handoff-validation-error')).toHaveTextContent(
      /no longer running/i
    );
    expect(screen.getByTestId('handoff-confirm-btn')).toBeDisabled();
    expect(harness.writeInput).not.toHaveBeenCalled();
  });

  it('warns on embedded newlines and protects terminal keys while Alt+1/Alt+2 focuses xterm', async () => {
    const user = userEvent.setup();
    const multilineHandoff: Message = {
      id: 11,
      sender: 'codex',
      recipient: 'gemini',
      body: 'line one\nline two',
      createdAt: '2026-12-23T08:47:00Z',
    };
    const harness = createTerminalBackendHarness([multilineHandoff]);
    const { factory, instances } = createFakeTerminalFactory();

    render(App, { props: { backend: harness.backend, terminalFactory: factory } });
    await user.click(screen.getByTestId('nav-terminals'));
    await user.click(screen.getByTestId('select-workspace-btn'));
    await user.click(screen.getByTestId('pane-start-gemini'));

    await waitFor(() => {
      expect(screen.getByTestId('pane-status-gemini')).toHaveTextContent('Running');
    });

    // Embedded newline warning appears in preview
    await user.click(screen.getByTestId('review-send-handoff-btn'));
    expect(await screen.findByTestId('handoff-newline-warning')).toBeInTheDocument();
    await user.click(screen.getByTestId('handoff-cancel-btn'));

    // Ctrl+R inside terminal viewport must NOT trigger list_messages refresh
    const listCallsBefore = (harness.backend.listMessages as ReturnType<typeof vi.fn>).mock.calls
      .length;
    const codexViewport = screen.getByTestId('terminal-viewport-codex');
    codexViewport.focus();
    await user.keyboard('{Control>}r{/Control}');
    expect((harness.backend.listMessages as ReturnType<typeof vi.fn>).mock.calls.length).toBe(
      listCallsBefore
    );

    // Alt+2 switches focus to Gemini AND invokes term.focus() on the Gemini terminal instance
    const geminiFocusBefore = instances[1].focusCount;
    await user.keyboard('{Alt>}2{/Alt}');
    expect(screen.getByTestId('terminal-pane-gemini')).toHaveAttribute('data-focused', 'true');
    expect(instances[1].focusCount).toBeGreaterThan(geminiFocusBefore);
  });

  it('disposes terminal instances on view switch, preserves scrollback, and cleans up Tauri listeners on unmount', async () => {
    const user = userEvent.setup();
    const harness = createTerminalBackendHarness();
    const { factory, instances } = createFakeTerminalFactory();

    const { unmount } = render(App, {
      props: { backend: harness.backend, terminalFactory: factory },
    });
    await user.click(screen.getByTestId('nav-terminals'));
    await user.click(screen.getByTestId('select-workspace-btn'));
    await user.click(screen.getByTestId('pane-start-codex'));

    await waitFor(() => {
      expect(screen.getByTestId('pane-status-codex')).toHaveTextContent('Running');
    });

    harness.emitOutput({ sessionId: 'codex-sess-1', agent: 'codex', seq: 1, data: 'BEFORE_NAV\n' });
    expect(instances[0].writes).toEqual(['BEFORE_NAV\n']);

    // Navigate away to Handoffs: xterm instances dispose, Tauri listeners STAY mounted
    await user.click(screen.getByTestId('nav-handoffs'));
    expect(instances[0].disposed).toBe(true);
    expect(instances[1].disposed).toBe(true);
    expect(harness.unlistenOutput).not.toHaveBeenCalled();
    expect(harness.unlistenExit).not.toHaveBeenCalled();

    // Output received while on Handoffs is buffered and restored upon returning to Terminals
    harness.emitOutput({ sessionId: 'codex-sess-1', agent: 'codex', seq: 2, data: 'WHILE_AWAY\n' });
    await user.click(screen.getByTestId('nav-terminals'));
    expect(instances[2].writes).toEqual(['BEFORE_NAV\nWHILE_AWAY\n']);

    // Unmounting App disposes both Tauri global listeners and active terminal adapters
    unmount();
    expect(instances[2].disposed).toBe(true);
    expect(instances[3].disposed).toBe(true);
    expect(harness.unlistenOutput).toHaveBeenCalledTimes(1);
    expect(harness.unlistenExit).toHaveBeenCalledTimes(1);
  });
});
