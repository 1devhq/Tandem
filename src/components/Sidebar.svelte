<script lang="ts">
  import { AGENTS, AGENT_META, type WorkspaceView } from '../lib/types';
  import type { TandemStore } from '../lib/store.svelte';

  let {
    store,
    collapsed = true,
    onToggleCollapse,
  }: {
    store: TandemStore;
    collapsed?: boolean;
    onToggleCollapse?: () => void;
  } = $props();

  interface NavItem {
    id: WorkspaceView;
    label: string;
    shortcut: string;
  }

  const primaryNav: NavItem[] = [
    { id: 'chats', label: 'Chats', shortcut: '1' },
    { id: 'tasks', label: 'Tasks', shortcut: '7' },
    { id: 'dev', label: 'Dev', shortcut: '8' },
    { id: 'visuals', label: 'Visuals', shortcut: '9' },
    { id: 'terminals', label: 'Terminals', shortcut: '2' },
  ];

  const secondaryNav: NavItem[] = [
    { id: 'handoffs', label: 'Handoffs', shortcut: '3' },
    { id: 'models', label: 'Models', shortcut: '4' },
    { id: 'agents', label: 'Agents', shortcut: '5' },
    { id: 'settings', label: 'Settings', shortcut: '6' },
  ];

  const agentRows = $derived(
    AGENTS.map((agentId) => ({
      id: agentId,
      meta: AGENT_META[agentId],
      status: store.agentStatusMap[agentId],
    }))
  );

  function getBadgeCount(id: WorkspaceView): string | null {
    if (id === 'chats' && store.totalUnreadChats > 0) return String(store.totalUnreadChats);
    if (id === 'tasks' && store.openTasksCount > 0) return String(store.openTasksCount);
    if (id === 'dev' && store.changedFilesCount > 0) return `${store.changedFilesCount}`;
    if (id === 'visuals' && store.visibleTvpCount > 0) return String(store.visibleTvpCount);
    if (id === 'terminals' && store.liveSessionCount > 0) return `${store.liveSessionCount}`;
    if (id === 'handoffs' && store.messages.length > 0) return String(store.messages.length);
    return null;
  }
</script>

<aside
  class={['dock', { expanded: !collapsed }]}
  aria-label="Workspace navigation and CLI status"
>
  <!-- Brand Mark -->
  <div class="dock-brand">
    <button
      type="button"
      class="brand-btn"
      onclick={() => (store.activeView = 'chats')}
      title="Tandem — Conversations"
      aria-label="Tandem home"
    >
      <span class="brand-glyph" aria-hidden="true">
        <svg width="20" height="20" viewBox="0 0 24 24" fill="none">
          <circle cx="9.2" cy="12" r="5.6" stroke="var(--codex-accent)" stroke-width="2" />
          <circle cx="14.8" cy="12" r="5.6" stroke="var(--gemini-accent)" stroke-width="2" />
        </svg>
      </span>
      {#if !collapsed}
        <span class="brand-text">Tandem</span>
      {/if}
    </button>
  </div>

  <!-- Primary Navigation -->
  <nav class="dock-nav" aria-label="Primary views">
    {#each primaryNav as item (item.id)}
      <button
        type="button"
        class={['dock-item', { active: store.activeView === item.id }]}
        data-testid="nav-{item.id}"
        aria-current={store.activeView === item.id ? 'page' : undefined}
        title="{item.label} ({item.shortcut})"
        onclick={() => (store.activeView = item.id)}
      >
        <span class="dock-icon" aria-hidden="true">
          {#if item.id === 'chats'}
            <svg width="17" height="17" viewBox="0 0 18 18" fill="none">
              <path d="M3.2 4.4A2.2 2.2 0 0 1 5.4 2.2h7.2a2.2 2.2 0 0 1 2.2 2.2v5.4a2.2 2.2 0 0 1-2.2 2.2H8.2l-3.4 2.6v-2.6h-.2a1.4 1.4 0 0 1-1.4-1.4V4.4z" stroke="currentColor" stroke-width="1.45" stroke-linejoin="round" />
            </svg>
          {:else if item.id === 'tasks'}
            <svg width="17" height="17" viewBox="0 0 18 18" fill="none">
              <rect x="2.6" y="2.8" width="12.8" height="12.4" rx="2.2" stroke="currentColor" stroke-width="1.45" />
              <path d="M6 6.8h6M6 9.6h6M6 12.4h3.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" />
            </svg>
          {:else if item.id === 'dev'}
            <svg width="17" height="17" viewBox="0 0 18 18" fill="none">
              <path d="M6.4 5.5L2.8 9l3.6 3.5M11.6 5.5L15.2 9l-3.6 3.5M10.1 3.6l-2.2 10.8" stroke="currentColor" stroke-width="1.45" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
          {:else if item.id === 'visuals'}
            <svg width="17" height="17" viewBox="0 0 18 18" fill="none">
              <rect x="2.5" y="3" width="6.5" height="6.5" rx="1.5" stroke="currentColor" stroke-width="1.4" />
              <circle cx="12.4" cy="12" r="3.2" stroke="currentColor" stroke-width="1.4" />
              <path d="M10.8 4.2l4.4 2.8" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" />
            </svg>
          {:else}
            <svg width="17" height="17" viewBox="0 0 18 18" fill="none">
              <rect x="2.4" y="3.2" width="13.2" height="11.6" rx="2" stroke="currentColor" stroke-width="1.45" />
              <path d="M5.4 7.2l2.3 2-2.3 2M9.2 11.2h3.2" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
          {/if}
        </span>

        {#if !collapsed}
          <span class="dock-label">{item.label}</span>
          {#if getBadgeCount(item.id)}
            <span class="dock-badge mono">{getBadgeCount(item.id)}</span>
          {/if}
        {:else}
          <span class="sr-only">{item.label}</span>
          {#if getBadgeCount(item.id)}
            <span class="dock-pip" aria-hidden="true"></span>
          {/if}
        {/if}
      </button>
    {/each}
  </nav>

  <div class="dock-divider" aria-hidden="true"></div>

  <!-- Secondary Navigation -->
  <nav class="dock-nav" aria-label="Secondary views">
    {#each secondaryNav as item (item.id)}
      <button
        type="button"
        class={['dock-item', { active: store.activeView === item.id }]}
        data-testid="nav-{item.id}"
        aria-current={store.activeView === item.id ? 'page' : undefined}
        title="{item.label} ({item.shortcut})"
        onclick={() => (store.activeView = item.id)}
      >
        <span class="dock-icon" aria-hidden="true">
          {#if item.id === 'handoffs'}
            <svg width="17" height="17" viewBox="0 0 18 18" fill="none">
              <path d="M3.2 6.4h11.2l-2.6-2.6M14.8 11.6H3.6l2.6 2.6" stroke="currentColor" stroke-width="1.45" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
          {:else if item.id === 'models'}
            <svg width="17" height="17" viewBox="0 0 18 18" fill="none">
              <path d="M9 2.4l6 3.3v6.6L9 15.6l-6-3.3V5.7L9 2.4z" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round" />
              <path d="M3 5.7L9 9l6-3.3M9 9v6.6" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round" />
            </svg>
          {:else if item.id === 'agents'}
            <svg width="17" height="17" viewBox="0 0 18 18" fill="none">
              <circle cx="6.8" cy="6.6" r="2.6" stroke="currentColor" stroke-width="1.4" />
              <path d="M2.6 14.4a4.2 4.2 0 0 1 8.4 0" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" />
              <circle cx="12.6" cy="7.4" r="2" stroke="currentColor" stroke-width="1.3" />
              <path d="M11.6 11.2a3.3 3.3 0 0 1 3.8 3.2" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" />
            </svg>
          {:else}
            <svg width="17" height="17" viewBox="0 0 18 18" fill="none">
              <circle cx="9" cy="9" r="2.4" stroke="currentColor" stroke-width="1.45" />
              <path d="M9 2.5v1.8M9 13.7v1.8M2.5 9h1.8M13.7 9h1.8M4.4 4.4l1.3 1.3M12.3 12.3l1.3 1.3M13.6 4.4l-1.3 1.3M5.7 12.3l-1.3 1.3" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" />
            </svg>
          {/if}
        </span>

        {#if !collapsed}
          <span class="dock-label">{item.label}</span>
          {#if getBadgeCount(item.id)}
            <span class="dock-badge mono">{getBadgeCount(item.id)}</span>
          {/if}
        {:else}
          <span class="sr-only">{item.label}</span>
        {/if}
      </button>
    {/each}
  </nav>

  <!-- CLI Status + Expand Toggle at Bottom -->
  <div class="dock-footer">
    {#if store.agentsError && !collapsed}
      <div role="alert" class="probe-err-wrap">
        <button
          type="button"
          class="probe-err-pill"
          onclick={() => (store.activeView = 'agents')}
        >
          CLI probe failed
        </button>
      </div>
    {/if}

    <div class="cli-dots" aria-label="Local CLI discovery">
      {#each agentRows as row (row.id)}
        <button
          type="button"
          class="cli-chip"
          onclick={() => (store.activeView = 'agents')}
          title="{row.meta.label} ({row.meta.executable}): {row.status?.available === true ? 'Available' : row.status?.available === false ? 'Not found' : 'Unknown'}"
        >
          <span
            class={[
              'dot',
              {
                'dot-ok': row.status?.available === true,
                'dot-warn': row.status?.available === false,
                'dot-muted': row.status === undefined,
              },
            ]}
            aria-hidden="true"
          ></span>
          {#if !collapsed}
            <span class="cli-name">{row.meta.label}</span>
            <span class={['cli-state', { ok: row.status?.available === true, warn: row.status?.available === false }]}>
              {row.status?.available === true ? 'Available' : row.status?.available === false ? 'Not found' : 'Unknown'}
            </span>
          {:else}
            <span class="sr-only">{row.meta.label}</span>
            <span class="sr-only">{row.status?.available === true ? 'Available' : row.status?.available === false ? 'Not found' : 'Unknown'}</span>
          {/if}
        </button>
      {/each}
    </div>

    {#if onToggleCollapse}
      <button
        type="button"
        class="dock-toggle"
        onclick={onToggleCollapse}
        aria-label={collapsed ? 'Expand sidebar' : 'Collapse sidebar'}
        title={collapsed ? 'Expand sidebar (⌘B)' : 'Collapse sidebar (⌘B)'}
      >
        <svg
          width="14"
          height="14"
          viewBox="0 0 16 16"
          fill="none"
          aria-hidden="true"
          style={collapsed ? '' : 'transform: rotate(180deg)'}
        >
          <path d="M6 3.5l4.5 4.5L6 12.5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
        {#if !collapsed}
          <span class="dock-toggle-label">Collapse</span>
        {/if}
      </button>
    {/if}
  </div>
</aside>

<style>
  .dock {
    width: var(--dock-width);
    flex-shrink: 0;
    height: 100vh;
    display: flex;
    flex-direction: column;
    align-items: center;
    padding: 8px 8px 10px;
    gap: 6px;
    background: var(--bg-rail);
    border-right: 1px solid var(--border);
    transition: width var(--dur-normal) var(--ease-ui);
    z-index: 20;
    overflow: hidden;
  }

  .dock.expanded {
    width: var(--sidebar-width);
    align-items: stretch;
    padding: 8px 10px 10px;
  }

  .dock-brand {
    display: flex;
    align-items: center;
    height: 30px;
    margin-bottom: 6px;
  }

  .brand-btn {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 4px 6px;
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-primary);
    width: 100%;
    justify-content: center;
  }

  .dock.expanded .brand-btn {
    justify-content: flex-start;
  }

  .brand-btn:hover {
    background: var(--bg-hover);
  }

  .brand-glyph {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .brand-text {
    font-family: var(--font-display);
    font-size: 14px;
    font-weight: 700;
    letter-spacing: -0.025em;
  }

  .dock-nav {
    display: flex;
    flex-direction: column;
    gap: 3px;
    width: 100%;
  }

  .dock-item {
    position: relative;
    width: 100%;
    height: 34px;
    padding: 0 9px;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-muted);
    font-size: 12.5px;
    font-weight: 500;
    transition:
      background-color var(--dur-fast) var(--ease-ui),
      color var(--dur-fast) var(--ease-ui);
  }

  .dock.expanded .dock-item {
    justify-content: flex-start;
    height: 32px;
  }

  .dock-item:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .dock-item.active {
    background: var(--accent-bg);
    color: var(--accent-fg);
  }

  .dock-item.active::before {
    content: '';
    position: absolute;
    left: -8px;
    top: 7px;
    bottom: 7px;
    width: 2.5px;
    border-radius: 0 3px 3px 0;
    background: var(--accent);
  }

  .dock.expanded .dock-item.active::before {
    left: -10px;
  }

  .dock-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .dock-label {
    flex: 1;
    text-align: left;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .dock-badge {
    font-size: 10.5px;
    padding: 1px 6px;
    border-radius: var(--radius-pill);
    background: var(--bg-active);
    color: var(--text-secondary);
  }

  .dock-item.active .dock-badge {
    background: rgba(255, 255, 255, 0.14);
    color: var(--accent-fg);
  }

  .dock-pip {
    position: absolute;
    top: 6px;
    right: 6px;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent);
    box-shadow: 0 0 0 2px var(--bg-rail);
  }

  .dock-divider {
    width: 24px;
    height: 1px;
    background: var(--border);
    margin: 4px 0;
    align-self: center;
  }

  .dock.expanded .dock-divider {
    width: 100%;
  }

  .dock-footer {
    margin-top: auto;
    width: 100%;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-top: 8px;
    border-top: 1px solid var(--border);
  }

  .probe-err-pill {
    border: 1px solid var(--err-border);
    background: var(--err-bg);
    color: var(--err-fg);
    border-radius: var(--radius-sm);
    font-size: 11px;
    padding: 4px 8px;
    text-align: left;
  }

  .cli-dots {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
  }

  .dock.expanded .cli-dots {
    align-items: stretch;
  }

  .cli-chip {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 7px;
    padding: 4px 6px;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    transition: background-color var(--dur-fast) var(--ease-ui);
  }

  .dock.expanded .cli-chip {
    justify-content: flex-start;
  }

  .cli-chip:hover {
    background: var(--bg-hover);
  }

  .cli-name {
    font-weight: 500;
    color: var(--text-primary);
  }

  .cli-state {
    margin-left: auto;
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .cli-state.ok {
    color: var(--gemini-fg);
  }

  .cli-state.warn {
    color: var(--warn-fg);
  }

  .dock-toggle {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: 28px;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font-size: 11.5px;
    transition:
      background-color var(--dur-fast) var(--ease-ui),
      color var(--dur-fast) var(--ease-ui);
  }

  .dock-toggle:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  @media (max-width: 720px) {
    .dock,
    .dock.expanded {
      width: 100%;
      height: auto;
      flex-direction: row;
      padding: 6px 8px;
      border-right: none;
      border-bottom: 1px solid var(--border);
      overflow-x: auto;
    }
    .dock-nav {
      flex-direction: row;
      width: auto;
    }
    .dock-item {
      width: 34px;
      flex-shrink: 0;
    }
    .dock-item.active::before {
      display: none;
    }
    .dock-divider,
    .dock-footer,
    .brand-text,
    .dock-label,
    .dock-badge {
      display: none;
    }
    .dock-brand {
      margin-bottom: 0;
    }
  }
</style>
