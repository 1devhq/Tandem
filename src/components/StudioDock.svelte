<script lang="ts">
  import type { TandemStore } from '../lib/store.svelte';
  import type { WorkspaceView } from '../lib/types';

  let {
    store,
    theme,
    pulseOpen,
    onTogglePulse,
    onOpenPalette,
    onCycleTheme,
    onToggleThreads,
    threadsCollapsed,
  }: {
    store: TandemStore;
    theme: string;
    pulseOpen: boolean;
    onTogglePulse: () => void;
    onOpenPalette: () => void;
    onCycleTheme: () => void;
    onToggleThreads: () => void;
    threadsCollapsed: boolean;
  } = $props();

  const workspaceName = $derived.by(() => {
    const ws = store.workspace;
    if (!ws) return 'No workspace';
    const parts = ws.split('/').filter(Boolean);
    return parts[parts.length - 1] ?? ws;
  });

  const activeTurnCount = $derived.by(() => {
    const chat = store.activeChat;
    if (!chat) return 0;
    return chat.messages.filter((m) => m.status === 'queued' || m.status === 'generating').length;
  });

  const agentPills = $derived.by(() => {
    const participants = store.providers;
    const activeAuthors = new Set(
      (store.activeChat?.messages ?? [])
        .filter((m) => m.status === 'queued' || m.status === 'generating')
        .map((m) => m.author)
    );
    const items: Array<{ id: string; label: string; color: string; available: boolean; busy: boolean }> = [
      {
        id: 'codex',
        label: 'Codex',
        color: 'var(--codex-accent)',
        available:
          store.agentStatusMap.codex?.available ??
          participants.some((p) => p.id === 'codex' && p.available),
        busy: activeAuthors.has('codex'),
      },
      {
        id: 'gemini',
        label: 'Gemini',
        color: 'var(--gemini-accent)',
        available:
          store.agentStatusMap.gemini?.available ??
          participants.some((p) => p.id === 'gemini' && p.available),
        busy: activeAuthors.has('gemini'),
      },
    ];
    if (participants.some((p) => p.id === 'claude')) {
      items.push({
        id: 'claude',
        label: 'Claude',
        color: 'var(--claude-accent)',
        available: participants.some((p) => p.id === 'claude' && p.available),
        busy: activeAuthors.has('claude'),
      });
    }
    const localCount = participants.filter((p) => p.local && p.available).length;
    if (localCount > 0) {
      items.push({
        id: 'ollama',
        label: `Local (${localCount})`,
        color: 'var(--local-accent)',
        available: true,
        busy: [...activeAuthors].some((a) => a.startsWith('ollama:')),
      });
    }
    return items;
  });

  interface DockTab {
    id: WorkspaceView;
    label: string;
    shortcut: string;
  }

  const primaryTabs: DockTab[] = [
    { id: 'chats', label: 'Studio', shortcut: '1' },
    { id: 'tasks', label: 'Board', shortcut: '7' },
    { id: 'dev', label: 'Code', shortcut: '8' },
    { id: 'terminals', label: 'Shell', shortcut: '2' },
    { id: 'visuals', label: 'Canvas', shortcut: '9' },
    { id: 'handoffs', label: 'Handoffs', shortcut: '3' },
    { id: 'models', label: 'Models', shortcut: '4' },
    { id: 'agents', label: 'Roster', shortcut: '5' },
    { id: 'settings', label: 'System', shortcut: '6' },
  ];

  const modeBadgeLabel = $derived(store.mode === 'live' ? 'Live · SQLite' : 'Browser Fixture');
  const themeGlyph = $derived(theme === 'light' ? '☀' : theme === 'system' ? '◐' : '☾');
</script>

<header class="t2-dock" aria-label="Tandem 2.0 workspace dock">
  <div class="t2-dock-left">
    <button
      type="button"
      class="t2-brand"
      title={threadsCollapsed ? 'Show threads panel (⌘B)' : 'Hide threads panel (⌘B)'}
      aria-label="Toggle workspace panel"
      aria-pressed={!threadsCollapsed}
      onclick={onToggleThreads}
    >
      <span class="t2-logo" aria-hidden="true">
        <span class="t2-logo-dot codex"></span>
        <span class="t2-logo-dot gemini"></span>
      </span>
      <span class="t2-wordmark">Tandem</span>
      <span class="t2-version">2.0</span>
    </button>

    <button
      type="button"
      class="t2-ws-chip"
      title={store.workspace ?? 'Select project workspace'}
      onclick={() => void store.selectWorkspace()}
    >
      <span class="t2-ws-name">{workspaceName}</span>
    </button>

    <span
      class={['t2-mode-badge', store.mode !== 'live' && 'fixture']}
      title={store.mode === 'live' ? 'Connected to native SQLite backend' : 'Simulated in-memory preview'}
    >
      {modeBadgeLabel}
    </span>
  </div>

  <nav class="t2-nav-pill" aria-label="Primary workspaces">
    {#each primaryTabs as tab (tab.id)}
      <button
        type="button"
        class={['t2-nav-btn', store.activeView === tab.id && 'active']}
        data-testid={`nav-${tab.id}`}
        aria-current={store.activeView === tab.id ? 'page' : undefined}
        title={`${tab.label} (${tab.shortcut})`}
        onclick={() => (store.activeView = tab.id)}
      >
        <span>{tab.label}</span>
      </button>
    {/each}
  </nav>

  <div class="t2-dock-right">
    <div class="t2-presence" role="status" aria-label="Agent presence">
      {#each agentPills as agent (agent.id)}
        <button
          type="button"
          class={['t2-agent-chip', agent.busy && 'busy', !agent.available && 'offline']}
          title={`${agent.label}: ${agent.busy ? 'Active' : agent.available ? 'Ready' : 'Offline'} — Click to open Agent Pulse`}
          onclick={onTogglePulse}
        >
          <span
            class={['t2-pulse-dot', agent.busy && 'active']}
            style="background: {agent.available ? agent.color : 'var(--text-muted)'}; color: {agent.color};"
          ></span>
          <span class="t2-agent-label">{agent.label}</span>
          <span class="sr-only">{agent.available ? 'Available' : 'Not found'}</span>
        </button>
      {/each}
    </div>

    <button
      type="button"
      class={['t2-icon-btn', pulseOpen && 'active']}
      title="Agent Pulse & Live Collaboration"
      aria-label="Toggle Agent Pulse drawer"
      aria-pressed={pulseOpen}
      onclick={onTogglePulse}
    >
      <span class="t2-pulse-label">Pulse</span>
      {#if activeTurnCount > 0}
        <span class="t2-count-pill">{activeTurnCount}</span>
      {/if}
    </button>

    <button
      type="button"
      class="t2-cmd-btn"
      title="Command Palette (⌘K)"
      aria-label="Open Command Palette"
      onclick={onOpenPalette}
    >
      <span>⌘K</span>
    </button>

    <button
      type="button"
      class="t2-icon-btn"
      title={`Theme: ${theme} (click to cycle)`}
      aria-label={`Switch theme (current: ${theme})`}
      onclick={onCycleTheme}
    >
      <span aria-hidden="true">{themeGlyph}</span>
    </button>

    <button
      type="button"
      class="t2-icon-btn"
      title="Keyboard shortcuts (?)"
      aria-label="Open keyboard shortcuts"
      onclick={() => (store.shortcutsOpen = !store.shortcutsOpen)}
    >
      <span aria-hidden="true">?</span>
    </button>
  </div>
</header>

{#if activeTurnCount > 0}
  <div class="t2-stream-bar" aria-hidden="true"></div>
{/if}

<style>
  .t2-dock {
    height: var(--t2-dock-height);
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 0 12px;
    background: var(--t2-glass);
    backdrop-filter: blur(18px) saturate(1.2);
    -webkit-backdrop-filter: blur(18px) saturate(1.2);
    border-bottom: 1px solid var(--t2-glass-border);
    z-index: 40;
    min-width: 0;
  }

  .t2-dock-left,
  .t2-dock-right {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex-shrink: 0;
  }

  .t2-brand {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 5px 9px;
    border-radius: 10px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-primary);
    cursor: pointer;
    font-size: 13px;
    font-weight: 650;
    letter-spacing: -0.02em;
    white-space: nowrap;
  }

  .t2-brand:hover {
    background: var(--bg-hover);
    border-color: var(--border);
  }

  .t2-logo {
    position: relative;
    width: 18px;
    height: 14px;
    display: inline-flex;
    align-items: center;
  }

  .t2-logo-dot {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    position: absolute;
    transition: transform var(--t2-dur-med) var(--t2-ease-spring);
  }

  .t2-logo-dot.codex {
    left: 0;
    background: var(--codex-accent);
  }

  .t2-logo-dot.gemini {
    right: 0;
    background: var(--gemini-accent);
    mix-blend-mode: screen;
    opacity: 0.92;
  }

  .t2-brand:hover .t2-logo-dot.codex {
    transform: translateX(-1px);
  }

  .t2-brand:hover .t2-logo-dot.gemini {
    transform: translateX(1px);
  }

  .t2-version {
    font-size: 10px;
    font-weight: 600;
    padding: 1px 5px;
    border-radius: 999px;
    background: var(--accent-bg);
    color: var(--accent-fg);
    border: 1px solid var(--accent-border);
    letter-spacing: 0.02em;
  }

  .t2-ws-chip {
    display: inline-flex;
    align-items: center;
    max-width: 140px;
    padding: 4px 10px;
    border-radius: 999px;
    border: 1px solid var(--border);
    background: var(--bg-subtle);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .t2-ws-chip:hover {
    color: var(--text-primary);
    border-color: var(--border-strong);
    background: var(--bg-hover);
  }

  .t2-ws-name {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .t2-mode-badge {
    font-size: 10px;
    font-weight: 600;
    padding: 2px 7px;
    border-radius: 999px;
    background: var(--gemini-bg);
    color: var(--gemini-fg);
    border: 1px solid var(--gemini-border);
    white-space: nowrap;
  }

  .t2-mode-badge.fixture {
    background: var(--warn-bg);
    color: var(--warn-fg);
    border-color: var(--warn-border);
  }

  .t2-nav-pill {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 3px;
    border-radius: 999px;
    background: var(--bg-subtle);
    border: 1px solid var(--border);
    overflow-x: auto;
    scrollbar-width: none;
    min-width: 0;
  }

  .t2-nav-pill::-webkit-scrollbar {
    display: none;
  }

  .t2-nav-btn {
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    padding: 5px 10px;
    border-radius: 999px;
    cursor: pointer;
    white-space: nowrap;
    transition: background-color var(--t2-dur-fast) var(--t2-ease-spring),
                color var(--t2-dur-fast) var(--t2-ease-spring),
                box-shadow var(--t2-dur-fast) var(--t2-ease-spring);
  }

  .t2-nav-btn:hover {
    color: var(--text-primary);
    background: var(--bg-hover);
  }

  .t2-nav-btn.active {
    background: var(--bg-surface);
    color: var(--text-primary);
    box-shadow: var(--shadow-xs), inset 0 0 0 1px var(--border-strong);
  }

  .t2-presence {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 2px 4px;
    border-radius: 999px;
    background: var(--bg-subtle);
    border: 1px solid var(--border);
  }

  .t2-agent-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 3px 7px;
    border-radius: 999px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
  }

  .t2-agent-chip:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .t2-agent-chip.busy {
    color: var(--text-primary);
    background: var(--bg-active);
  }

  .t2-agent-chip.offline {
    opacity: 0.55;
  }

  .t2-icon-btn,
  .t2-cmd-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    height: 28px;
    padding: 0 8px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: var(--bg-subtle);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
    transition: background-color var(--t2-dur-fast) var(--t2-ease-spring),
                border-color var(--t2-dur-fast) var(--t2-ease-spring),
                color var(--t2-dur-fast) var(--t2-ease-spring);
  }

  .t2-icon-btn:hover,
  .t2-cmd-btn:hover {
    color: var(--text-primary);
    border-color: var(--border-strong);
    background: var(--bg-hover);
  }

  .t2-icon-btn.active {
    background: var(--accent-bg);
    border-color: var(--accent-border);
    color: var(--accent-fg);
  }

  .t2-cmd-btn {
    font-family: var(--font-mono);
    font-size: 10.5px;
  }

  .t2-count-pill {
    font-size: 10px;
    font-weight: 700;
    padding: 0 5px;
    border-radius: 999px;
    background: var(--accent-solid);
    color: #ffffff;
  }

  @media (max-width: 1180px) {
    .t2-agent-label,
    .t2-mode-badge {
      display: none;
    }
    .t2-ws-chip {
      max-width: 104px;
    }
  }

  @media (max-width: 860px) {
    .t2-version,
    .t2-presence,
    .t2-pulse-label {
      display: none;
    }
  }
</style>
