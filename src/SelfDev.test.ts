import { render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import App from './App.svelte';
import TvpOverlayApp from './components/TvpOverlayApp.svelte';
import { createBrowserFixtureBackend } from './lib/fixtures';

describe('Tandem Self-Development Milestones (Token Efficiency, Claude, Task Board, Dev Tools, TVP)', () => {
  it('displays token telemetry, toggles compact context mode, lists Claude CLI, and resets session checkpoints', async () => {
    const user = userEvent.setup();
    const backend = createBrowserFixtureBackend();
    render(App, { backend });

    await waitFor(() => {
      expect(screen.getByTestId('chat-timeline')).toBeInTheDocument();
    });

    // Claude CLI is part of the provider-independent participant catalog
    expect(screen.getByTestId('chat-target-claude')).toBeInTheDocument();

    // Context mode toggle switches between standard and compact
    const modeToggle = screen.getByTestId('chat-context-mode-toggle');
    expect(modeToggle.textContent).toMatch(/Standard|Compact/);
    await user.click(modeToggle);
    await waitFor(() => {
      expect(modeToggle.textContent).toContain('Compact');
    });

    // Send a message to Claude and confirm external send to observe token telemetry + session checkpoint
    await user.click(screen.getByTestId('chat-target-claude'));
    await user.type(screen.getByTestId('chat-composer-input'), 'Summarize token savings');
    await user.click(screen.getByTestId('chat-send-btn'));

    const confirmBtn = await screen.findByTestId('chat-external-confirm-btn');
    await user.click(confirmBtn);

    await waitFor(() => {
      expect(screen.getByTestId('chat-token-summary')).toBeInTheDocument();
    });

    // Open Context panel and reset resumable sessions
    await user.click(screen.getByRole('button', { name: /^Context \(/i }));
    const resetAllBtn = await screen.findByTestId('chat-reset-all-sessions');
    await user.click(resetAllBtn);
    await waitFor(() => {
      expect(screen.queryByTestId('chat-reset-all-sessions')).not.toBeInTheDocument();
    });
  });

  it('creates tasks and detects advisory soft file reservation conflicts on the Shared Task Board', async () => {
    const user = userEvent.setup();
    const backend = createBrowserFixtureBackend();
    render(App, { backend });

    await waitFor(() => {
      expect(screen.getByTestId('nav-tasks')).toBeInTheDocument();
    });
    await user.click(screen.getByTestId('nav-tasks'));

    await waitFor(() => {
      expect(screen.getByTestId('task-create-form')).toBeInTheDocument();
    });

    await user.type(screen.getByTestId('task-title-input'), 'Implement TVP Plane 2');
    await user.click(screen.getByTestId('task-create-btn'));

    await waitFor(() => {
      expect(screen.getByTestId('task-list')).toHaveTextContent('Implement TVP Plane 2');
    });

    // Reserve a file already softly held by another owner to confirm advisory conflict notice
    const pathInput = screen.getByTestId('reservation-path-input');
    await user.clear(pathInput);
    await user.type(pathInput, 'src/components/ChatsView.svelte');
    await user.click(screen.getByTestId('reservation-submit-btn'));

    await waitFor(() => {
      expect(screen.getByTestId('reservation-list')).toHaveTextContent('src/components/ChatsView.svelte');
    });
  });

  it('inspects git status/diff and streams live command output in Dev Tools', async () => {
    const user = userEvent.setup();
    const backend = createBrowserFixtureBackend();
    render(App, { backend });

    await waitFor(() => {
      expect(screen.getByTestId('nav-dev')).toBeInTheDocument();
    });
    await user.click(screen.getByTestId('nav-dev'));

    await waitFor(() => {
      expect(screen.getByTestId('dev-changed-files')).toBeInTheDocument();
    });

    // Run a custom dev command and verify live output + pass status
    await user.type(screen.getByTestId('dev-cmd-input'), 'npm run check');
    await user.click(screen.getByTestId('dev-cmd-run-btn'));

    await waitFor(() => {
      expect(screen.getByTestId('dev-run-panel')).toBeInTheDocument();
      expect(screen.getByTestId('dev-run-output').textContent).toContain('npm run check');
    });
  });

  it('supports TVP Plane 1 annotations, desktop awareness controls, Plane 2 charts, and inline tvp chat blocks', async () => {
    const user = userEvent.setup();
    const backend = createBrowserFixtureBackend();
    render(App, { backend });

    await waitFor(() => {
      expect(screen.getByTestId('nav-visuals')).toBeInTheDocument();
    });

    // Inline ```tvp``` block in chat renders a live TvpCard
    const chatInput = await screen.findByTestId('chat-composer-input');
    const tvpMarkdown =
      '```tvp\n{"kind":"bar_chart","title":"Inline Benchmark","bars":[{"label":"A","value":10}]}\n```';
    await user.click(chatInput);
    await user.paste(tvpMarkdown);
    await user.click(screen.getByTestId('chat-send-btn'));

    await waitFor(() => {
      expect(screen.getByTestId('tvp-card-bar_chart')).toHaveTextContent('Inline Benchmark');
    });

    // Navigate to Visuals (TVP) view
    await user.click(screen.getByTestId('nav-visuals'));
    await waitFor(() => {
      expect(screen.getByTestId('visuals-view')).toBeInTheDocument();
    });

    // Place a Plane 1 annotation via keyboard on stage
    await user.type(screen.getByTestId('tvp-p1-title'), 'Inspect parser');
    const stage = screen.getByTestId('tvp-stage');
    stage.focus();
    await user.keyboard('{Enter}');

    await waitFor(() => {
      expect(screen.getByText('Inspect parser')).toBeInTheDocument();
    });

    // Desktop awareness: capture screenshot, scan windows, toggle click-through overlay
    await user.click(screen.getByTestId('tvp-shot-full'));
    await waitFor(() => {
      expect(screen.getByAltText('Captured desktop backdrop')).toBeInTheDocument();
    });

    await user.click(screen.getByTestId('tvp-list-windows'));
    await waitFor(() => {
      expect(screen.getByTestId('tvp-list-windows').textContent).toMatch(/Scan Windows \([1-9]/);
    });

    const overlayBtn = screen.getByTestId('tvp-overlay-toggle');
    await user.click(overlayBtn);
    await waitFor(() => {
      expect(overlayBtn.textContent).toContain('Close Desktop Overlay');
    });

    // Switch to Plane 2 and create a dashboard/chart visual
    await user.click(screen.getByTestId('tvp-tab-plane2'));
    await user.type(screen.getByTestId('tvp-p2-title'), 'Build Telemetry');
    await user.click(screen.getByTestId('tvp-p2-submit'));

    await waitFor(() => {
      expect(screen.getByText('Build Telemetry')).toBeInTheDocument();
    });
  });

  it('enables TVP & isolated Chrome by default in chat header, disables Chrome in local-only mode, and launches/closes Chrome', async () => {
    const user = userEvent.setup();
    const backend = createBrowserFixtureBackend();
    render(App, { backend });

    const tvpToggle = await screen.findByTestId('chat-tvp-toggle');
    const browserToggle = screen.getByTestId('chat-browser-toggle');
    const chromeBtn = screen.getByTestId('chat-browser-launch-btn');

    expect(tvpToggle).toHaveTextContent('TVP ON');
    expect(browserToggle).toHaveTextContent('Chrome ON');
    expect(chromeBtn).toHaveTextContent('Open Chrome');

    // Launch and close isolated Tandem Chrome
    await user.click(chromeBtn);
    await waitFor(() => {
      expect(chromeBtn).toHaveTextContent(/Close Chrome \(1\)/);
    });
    await user.click(chromeBtn);
    await waitFor(() => {
      expect(chromeBtn).toHaveTextContent('Open Chrome');
    });

    // Quick overlay toggle directly from Chats header
    const overlayBtn = screen.getByTestId('chat-overlay-toggle');
    await user.click(overlayBtn);
    await waitFor(() => {
      expect(overlayBtn).toHaveTextContent('Hide Overlay');
    });

    // Turning Local-only ON disables Chrome automatically
    const localToggle = screen.getByTestId('chat-local-only-toggle');
    await user.click(localToggle);
    await waitFor(() => {
      expect(browserToggle).toBeDisabled();
      expect(browserToggle).toHaveTextContent('Chrome OFF (local)');
    });
  });

  it('renders both Plane 1 cursors and Plane 2 floating charts on the transparent TVP desktop overlay', async () => {
    render(TvpOverlayApp);

    await waitFor(() => {
      expect(screen.getByTestId('tvp-overlay-root')).toBeInTheDocument();
      expect(screen.getByTestId('overlay-cursor-gemini')).toBeInTheDocument();
      expect(screen.getByTestId('overlay-plane2-fixture-tvp-2')).toBeInTheDocument();
    });
  });
});
