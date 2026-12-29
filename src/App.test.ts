import { render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import App from './App.svelte';
import { createBrowserFixtureBackend } from './lib/fixtures';
import type { Message, TandemBackend } from './lib/types';

function createLiveTestBackend(initial: Message[] = []): {
  backend: TandemBackend;
  listMessages: ReturnType<typeof vi.fn>;
  sendMessage: ReturnType<typeof vi.fn>;
  probeAgents: ReturnType<typeof vi.fn>;
} {
  const stored: Message[] = initial.map((m) => ({ ...m }));
  let nextId = stored.reduce((max, m) => Math.max(max, m.id), 0) + 1;

  const listMessages = vi.fn(async () => stored.map((m) => ({ ...m })));
  const sendMessage = vi.fn(async ({ sender, recipient, body }) => {
    const created: Message = {
      id: nextId++,
      sender,
      recipient,
      body,
      createdAt: '2026-12-23T08:40:00Z',
    };
    stored.push(created);
    return { ...created };
  });
  const probeAgents = vi.fn(async () => [
    { agent: 'codex' as const, available: true },
    { agent: 'gemini' as const, available: false },
  ]);

  return {
    backend: {
      mode: 'live',
      listMessages,
      sendMessage,
      probeAgents,
      selectWorkspace: vi.fn().mockResolvedValue(null),
      getWorkspace: vi.fn().mockResolvedValue(null),
      listSessions: vi.fn().mockResolvedValue([]),
      startSession: vi.fn(),
      writeInput: vi.fn().mockResolvedValue(undefined),
      resizeSession: vi.fn().mockResolvedValue(undefined),
      stopSession: vi.fn().mockResolvedValue(undefined),
      listenTerminalOutput: vi.fn(async () => () => {}),
      listenTerminalExit: vi.fn(async () => () => {}),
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
    },
    listMessages,
    sendMessage,
    probeAgents,
  };
}

describe('Tandem App Milestone 1 regression & shell', () => {
  it('renders empty state, live mode indicator, and missing executable status without crashing', async () => {
    const user = userEvent.setup();
    const { backend } = createLiveTestBackend([]);
    render(App, { props: { backend } });

    await user.click(screen.getByTestId('nav-handoffs'));
    expect(await screen.findByText('No handoffs recorded yet')).toBeInTheDocument();
    expect(screen.getByText('Live · SQLite')).toBeInTheDocument();
    expect(screen.queryByTestId('browser-fixture-banner')).not.toBeInTheDocument();

    expect(screen.getByText('Available')).toBeInTheDocument();
    expect(screen.getByText('Not found')).toBeInTheDocument();
    expect(screen.getByText(/Does not deliver to CLI sessions/i)).toBeInTheDocument();
  });

  it('records a handoff, calls send_message, and refreshes history from backend', async () => {
    const user = userEvent.setup();
    const { backend, listMessages, sendMessage } = createLiveTestBackend([]);
    render(App, { props: { backend } });

    await user.click(screen.getByTestId('nav-handoffs'));
    await screen.findByText('No handoffs recorded yet');

    const textarea = screen.getByLabelText('Handoff message body');
    await user.type(textarea, 'Verify SQLite persistence after app restart');
    await user.click(screen.getByRole('button', { name: 'Record Handoff' }));

    await waitFor(() => {
      expect(sendMessage).toHaveBeenCalledWith({
        sender: 'codex',
        recipient: 'gemini',
        body: 'Verify SQLite persistence after app restart',
      });
    });

    expect(await screen.findByText('Verify SQLite persistence after app restart')).toBeInTheDocument();
    expect(listMessages).toHaveBeenCalledTimes(2);
    expect(textarea).toHaveValue('');
  });

  it('displays backend error state cleanly and keeps composer draft on failure', async () => {
    const user = userEvent.setup();
    const { backend, sendMessage } = createLiveTestBackend([]);
    sendMessage.mockRejectedValueOnce('SQLite constraint failed');

    render(App, { props: { backend } });
    await user.click(screen.getByTestId('nav-handoffs'));
    await screen.findByText('No handoffs recorded yet');

    const textarea = screen.getByLabelText('Handoff message body');
    await user.type(textarea, 'Unsaved draft text');
    await user.click(screen.getByRole('button', { name: 'Record Handoff' }));

    expect(await screen.findByRole('alert')).toHaveTextContent('SQLite constraint failed');
    expect(textarea).toHaveValue('Unsaved draft text');
  });

  it('explicitly labels browser fixture mode and isolates it from live mode', async () => {
    const fixtureBackend = createBrowserFixtureBackend();
    render(App, { props: { backend: fixtureBackend } });

    expect(await screen.findByTestId('browser-fixture-banner')).toHaveTextContent(
      /Browser Fixture Mode/i
    );
    expect(screen.getByText('Browser Fixture')).toBeInTheDocument();
  });

  it('keeps Local Models and Agents views accessible from sidebar navigation', async () => {
    const user = userEvent.setup();
    const { backend } = createLiveTestBackend([]);
    render(App, { props: { backend } });

    await user.click(screen.getByTestId('nav-models'));
    expect(await screen.findByText('Local Models & Providers')).toBeInTheDocument();

    await user.click(screen.getByTestId('nav-agents'));
    const openButtons = await screen.findAllByRole('button', { name: 'Open in Terminals' });
    expect(openButtons).toHaveLength(2);
  });
});
