<script lang="ts">
  import { formatShortUtcTime } from '../lib/format';
  import type { TandemStore } from '../lib/store.svelte';

  let {
    store,
    theme = 'dark',
    onOpenPalette,
    onCycleTheme,
  }: {
    store: TandemStore;
    sidebarCollapsed?: boolean;
    theme?: string;
    onToggleSidebar?: () => void;
    onOpenPalette?: () => void;
    onCycleTheme?: () => void;
  } = $props();

  const busy = $derived(store.loadingMessages || store.loadingAgents);
  const lastSync = $derived(store.lastMessagesSync ?? store.lastAgentsSync);
  const viewTitles: Record<string, string> = {
    chats: 'Conversations',
    tasks: 'Task Board',
    dev: 'Developer Tools',
    visuals: 'Visual Protocol',
    terminals: 'Terminals',
    handoffs: 'Handoffs',
    models: 'Local Models',
    agents: 'Agents',
    settings: 'Settings',
  };
  const activeTitle = $derived(viewTitles[store.activeView] ?? 'Tandem');
</script>

<header class="topbar">
  <div class="topbar-left">
    <h1 class="view-title">{activeTitle}</h1>
    {#if store.workspace && store.activeView !== 'chats'}
      <span class="workspace-crumb mono" title={store.workspace}>
        {store.workspace.split('/').filter(Boolean).pop() ?? store.workspace}
      </span>
    {/if}
  </div>

  {#if onOpenPalette}
    <button
      type="button"
      class="palette-trigger"
      onclick={onOpenPalette}
      aria-label="Open command palette"
      data-testid="command-palette-trigger"
    >
      <svg width="13" height="13" viewBox="0 0 16 16" fill="none" aria-hidden="true">
        <circle cx="7" cy="7" r="4.8" stroke="currentColor" stroke-width="1.5" />
        <path d="M10.7 10.7L14 14" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" />
      </svg>
      <span class="palette-trigger-text">Search or jump…</span>
      <span class="kbd">⌘K</span>
    </button>
  {/if}

  <div class="topbar-right">
    {#if store.mode === 'live'}
      <span class="status-pill status-ok" title="Connected to Tauri native SQLite backend">
        <span class="dot dot-ok" aria-hidden="true"></span>
        <span>Live · SQLite</span>
      </span>
    {:else}
      <span class="status-pill status-warn" title="Running outside Tauri with isolated in-memory fixtures">
        <span class="dot dot-warn" aria-hidden="true"></span>
        <span>Browser Fixture</span>
      </span>
    {/if}

    {#if lastSync}
      <span class="sync-meta mono" title="Last backend sync (UTC)">
        {formatShortUtcTime(lastSync)}
      </span>
    {/if}

    {#if onCycleTheme}
      <button
        type="button"
        class="icon-action"
        onclick={onCycleTheme}
        title="Theme: {theme} (click to cycle Dark / Light / System)"
        aria-label="Cycle theme"
        data-testid="theme-toggle"
      >
        {#if theme === 'light'}
          <svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true">
            <circle cx="8" cy="8" r="3" stroke="currentColor" stroke-width="1.4" />
            <path d="M8 1.5v1.6M8 12.9v1.6M1.5 8h1.6M12.9 8h1.6M3.4 3.4l1.1 1.1M11.5 11.5l1.1 1.1M12.6 3.4l-1.1 1.1M4.5 11.5l-1.1 1.1" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" />
          </svg>
        {:else if theme === 'system'}
          <svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true">
            <circle cx="8" cy="8" r="5.5" stroke="currentColor" stroke-width="1.4" />
            <path d="M8 2.5a5.5 5.5 0 0 1 0 11V2.5z" fill="currentColor" />
          </svg>
        {:else}
          <svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true">
            <path d="M13.2 9.6A5.6 5.6 0 0 1 6.4 2.8a5.6 5.6 0 1 0 6.8 6.8z" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round" />
          </svg>
        {/if}
      </button>
    {/if}

    <button
      type="button"
      class={['icon-action', { spinning: busy }]}
      onclick={() => store.refreshAll()}
      disabled={busy}
      aria-label="Refresh"
      title="Refresh handoff history and CLI status (Cmd/Ctrl+R)"
    >
      <svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true">
        <path d="M13.2 8a5.2 5.2 0 1 1-1.3-3.45M13.2 2.8v2.8h-2.8" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" />
      </svg>
    </button>

    <button
      type="button"
      class="icon-action"
      onclick={() => (store.shortcutsOpen = !store.shortcutsOpen)}
      aria-expanded={store.shortcutsOpen}
      aria-label="Keyboard shortcuts"
      title="Keyboard shortcuts (?)"
    >
      <svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true">
        <circle cx="8" cy="8" r="5.6" stroke="currentColor" stroke-width="1.35" />
        <path d="M6.4 6.3a1.65 1.65 0 1 1 2.25 1.54c-.45.18-.65.48-.65.96v.35M8 11.4h.01" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" />
      </svg>
    </button>
  </div>
</header>

<style>
  .topbar {
    height: var(--topbar-height);
    padding: 0 14px;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
    align-items: center;
    gap: 12px;
    background: var(--bg-canvas);
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
    z-index: 10;
  }

  .topbar-left {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .view-title {
    margin: 0;
    font-family: var(--font-display);
    font-size: 13.5px;
    font-weight: 600;
    letter-spacing: -0.02em;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .workspace-crumb {
    font-size: 11px;
    color: var(--text-muted);
    padding: 2px 7px;
    border-radius: var(--radius-pill);
    background: var(--bg-subtle);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 180px;
  }

  .palette-trigger {
    width: min(320px, 34vw);
    height: 28px;
    padding: 0 8px 0 10px;
    display: flex;
    align-items: center;
    gap: 7px;
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    background: var(--bg-subtle);
    color: var(--text-muted);
    font-size: 12px;
    transition:
      border-color var(--dur-fast) var(--ease-ui),
      background-color var(--dur-fast) var(--ease-ui),
      color var(--dur-fast) var(--ease-ui);
  }

  .palette-trigger:hover {
    border-color: var(--border-strong);
    background: var(--bg-hover);
    color: var(--text-secondary);
  }

  .palette-trigger-text {
    flex: 1;
    text-align: left;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .topbar-right {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 6px;
    min-width: 0;
  }

  .status-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 22px;
    padding: 0 8px;
    border-radius: var(--radius-pill);
    font-size: 11px;
    font-weight: 500;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .status-ok {
    color: var(--gemini-fg);
    background: var(--gemini-bg);
  }

  .status-warn {
    color: var(--warn-fg);
    background: var(--warn-bg);
  }

  .sync-meta {
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
    padding: 0 4px;
  }

  .icon-action {
    width: 28px;
    height: 28px;
    padding: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-secondary);
    flex-shrink: 0;
    transition:
      background-color var(--dur-fast) var(--ease-ui),
      color var(--dur-fast) var(--ease-ui);
  }

  .icon-action:hover:not(:disabled) {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .icon-action.spinning svg {
    animation: pulseSoft 900ms ease-in-out infinite;
  }

  @media (max-width: 960px) {
    .sync-meta,
    .workspace-crumb {
      display: none;
    }
    .palette-trigger {
      width: auto;
      padding: 0 8px;
    }
    .palette-trigger-text {
      display: none;
    }
  }

  @media (max-width: 680px) {
    .topbar {
      grid-template-columns: minmax(0, 1fr) auto;
    }
    .palette-trigger {
      display: none;
    }
    .status-pill span:last-child {
      display: none;
    }
  }
</style>
