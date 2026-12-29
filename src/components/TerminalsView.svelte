<script lang="ts">
  import TerminalPane from './TerminalPane.svelte';
  import type { TerminalFactory } from '../lib/terminalAdapter';
  import { AGENT_META } from '../lib/types';
  import type { TandemStore } from '../lib/store.svelte';

  let {
    store,
    terminalFactory,
  }: {
    store: TandemStore;
    terminalFactory?: TerminalFactory;
  } = $props();

  let selectedHandoffId = $state<string>('');
  let copiedCwd = $state(false);

  async function copyWorkspacePath(): Promise<void> {
    if (!store.workspace) return;
    try {
      await navigator.clipboard.writeText(store.workspace);
      copiedCwd = true;
      setTimeout(() => (copiedCwd = false), 1600);
    } catch {
      copiedCwd = false;
    }
  }

  const selectedHandoff = $derived.by(() => {
    if (store.messages.length === 0) return null;
    const numericId = Number(selectedHandoffId);
    if (selectedHandoffId && Number.isFinite(numericId)) {
      const found = store.messages.find((m) => m.id === numericId);
      if (found) return found;
    }
    return store.messages[store.messages.length - 1];
  });

  function openSelectedHandoff(): void {
    if (!selectedHandoff) return;
    store.openHandoffPreview(selectedHandoff);
  }
</script>

<section class="terminals-view" aria-label="Interactive CLI terminals">
  <div class="terminals-toolbar">
    <div class="workspace-group">
      <span class="toolbar-label">Project</span>
      <span
        class={['workspace-path', 'mono', { empty: !store.workspace }]}
        title={store.workspace ?? 'No project directory selected'}
        data-testid="workspace-path"
      >
        {store.workspace ?? 'No project selected'}
      </span>
      <button
        type="button"
        class="btn btn-xs"
        data-testid="select-workspace-btn"
        onclick={() => store.selectWorkspace()}
        disabled={store.selectingWorkspace || store.hasLiveSessions}
        title={store.hasLiveSessions
          ? 'Stop running terminal sessions before changing project directory'
          : 'Choose shared local project directory'}
      >
        {store.selectingWorkspace ? 'Choosing…' : store.workspace ? 'Change Project…' : 'Select Project…'}
      </button>
      {#if store.workspace}
        <button
          type="button"
          class="btn btn-xs btn-ghost"
          onclick={copyWorkspacePath}
          title="Copy terminal working directory"
        >
          {copiedCwd ? 'Copied' : 'Copy Path'}
        </button>
      {/if}
      <button
        type="button"
        class="btn btn-xs btn-ghost"
        onclick={() => (store.activeView = 'dev')}
        title="Open Git & Dev Command Runner"
      >
        Dev Tools →
      </button>
    </div>

    <div class="handoff-send-group">
      <label for="terminal-handoff-select" class="toolbar-label">Saved Handoff</label>
      <select
        id="terminal-handoff-select"
        class="handoff-select mono"
        value={selectedHandoff ? String(selectedHandoff.id) : ''}
        onchange={(e) => (selectedHandoffId = e.currentTarget.value)}
        disabled={store.messages.length === 0}
        aria-label="Select saved handoff to preview"
      >
        {#if store.messages.length === 0}
          <option value="">No saved handoffs</option>
        {:else}
          {#each store.messages as msg (msg.id)}
            <option value={String(msg.id)}>
              #{msg.id} {AGENT_META[msg.sender].label}→{AGENT_META[msg.recipient].label}:
              {msg.body.slice(0, 36)}{msg.body.length > 36 ? '…' : ''}
            </option>
          {/each}
        {/if}
      </select>
      <button
        type="button"
        class="btn btn-xs btn-primary"
        data-testid="review-send-handoff-btn"
        onclick={openSelectedHandoff}
        disabled={!selectedHandoff}
        title="Review exact handoff text and target session before writing input"
      >
        Review & Send…
      </button>
    </div>
  </div>

  {#if store.workspaceError}
    <div class="banner-slot">
      <div class="alert alert-error" role="alert" data-testid="workspace-error">
        <span>{store.workspaceError}</span>
        <button
          type="button"
          class="btn btn-ghost btn-xs"
          onclick={() => store.dismissError('workspace')}
        >
          Dismiss
        </button>
      </div>
    </div>
  {/if}

  <div class="panes-grid">
    <TerminalPane {store} agent="codex" {terminalFactory} />
    <TerminalPane {store} agent="gemini" {terminalFactory} />
  </div>

  <footer class="terminals-statusbar">
    <span>
      Focus: <strong class="mono">{AGENT_META[store.focusedAgent].label}</strong>
      (<span class="kbd">Alt+1</span> Codex · <span class="kbd">Alt+2</span> Gemini)
    </span>
    <span>
      Interactive CLI approvals stay local · No automatic forwarding · SQLite handoffs stay distinct
      from stdin writes
    </span>
  </footer>
</section>

<style>
  .terminals-view {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg-canvas);
  }

  .terminals-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 10px;
    padding: 8px 12px;
    background: var(--bg-surface);
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
  }

  .workspace-group,
  .handoff-send-group {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    flex-wrap: wrap;
  }

  .toolbar-label {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
  }

  .workspace-path {
    max-width: 300px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    padding: 3px 9px;
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    background: var(--bg-subtle);
    font-size: 11px;
    color: var(--text-secondary);
  }

  .workspace-path.empty {
    color: var(--text-muted);
  }

  .handoff-select {
    height: 26px;
    max-width: 240px;
    padding: 0 8px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    font-size: 11.5px;
    color: var(--text-primary);
  }

  .banner-slot {
    padding: 8px 12px 0;
    flex-shrink: 0;
  }

  .panes-grid {
    flex: 1;
    min-height: 0;
    padding: 10px 12px;
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px;
  }

  .terminals-statusbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    padding: 5px 12px;
    background: var(--bg-surface);
    border-top: 1px solid var(--border);
    font-size: 11px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  @media (max-width: 960px) {
    .panes-grid {
      grid-template-columns: 1fr;
    }
  }
</style>
