<script lang="ts">
  import { onMount } from 'svelte';
  import {
    loadTerminalLabels,
    parseErrorLocations,
    saveTerminalLabel,
    searchTerminalOutput,
    stripAnsi,
  } from '../lib/devTools';
  import {
    createXtermTerminal,
    type TerminalFactory,
    type TerminalInstance,
  } from '../lib/terminalAdapter';
  import { AGENT_META, type Agent } from '../lib/types';
  import type { TandemStore } from '../lib/store.svelte';

  let {
    store,
    agent,
    terminalFactory = createXtermTerminal,
  }: {
    store: TandemStore;
    agent: Agent;
    terminalFactory?: TerminalFactory;
  } = $props();

  let viewportEl = $state<HTMLDivElement | null>(null);
  let termInstance: TerminalInstance | null = null;
  let lastAppliedClearGen = $state(-1);
  let lastAppliedFocusPulse = $state(-1);

  let customLabel = $state('');
  let editingLabel = $state(false);
  let draftLabel = $state('');
  let showSearch = $state(false);
  let searchQuery = $state('');
  let activeMatchIdx = $state(0);
  let copyNotice = $state<string | null>(null);
  let outputSnapshot = $state('');

  const meta = $derived(AGENT_META[agent]);
  const pane = $derived(store.panes[agent]);
  const cliStatus = $derived(store.agentStatusMap[agent]);
  const isFocused = $derived(store.focusedAgent === agent);
  const canStart = $derived(
    Boolean(store.workspace) && pane.status !== 'starting' && pane.status !== 'running'
  );
  const canStop = $derived(pane.status === 'running' && pane.session !== null);
  const displayLabel = $derived(customLabel || meta.label);
  const searchResult = $derived(
    showSearch ? searchTerminalOutput(outputSnapshot, searchQuery) : { totalMatches: 0, matches: [], truncated: false }
  );
  const errorLocations = $derived(showSearch ? parseErrorLocations(outputSnapshot) : []);

  $effect(() => {
    const labels = loadTerminalLabels();
    customLabel = labels[agent] ?? '';
  });

  function refreshSnapshot(): void {
    outputSnapshot = store.getPaneOutputSnapshot(agent);
  }

  function toggleSearch(): void {
    showSearch = !showSearch;
    if (showSearch) {
      refreshSnapshot();
      activeMatchIdx = 0;
    }
  }

  function stepMatch(delta: number): void {
    const len = searchResult.matches.length;
    if (len === 0) return;
    activeMatchIdx = (activeMatchIdx + delta + len) % len;
  }

  function startRename(): void {
    draftLabel = customLabel || meta.label;
    editingLabel = true;
  }

  function commitRename(): void {
    const next = draftLabel.trim();
    customLabel = next === meta.label ? '' : next;
    saveTerminalLabel(agent, customLabel);
    editingLabel = false;
  }

  async function copyCleanOutput(): Promise<void> {
    const clean = stripAnsi(store.getPaneOutputSnapshot(agent));
    if (!clean) {
      copyNotice = 'No output to copy';
      setTimeout(() => (copyNotice = null), 1500);
      return;
    }
    try {
      await navigator.clipboard.writeText(clean);
      copyNotice = 'Copied ANSI-free output';
    } catch {
      copyNotice = 'Clipboard unavailable';
    }
    setTimeout(() => (copyNotice = null), 1800);
  }

  async function copyLocation(raw: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(raw);
      copyNotice = `Copied ${raw}`;
    } catch {
      copyNotice = `Location: ${raw}`;
    }
    setTimeout(() => (copyNotice = null), 1800);
  }

  const statusLabel = $derived.by(() => {
    switch (pane.status) {
      case 'idle':
        return 'Idle';
      case 'starting':
        return 'Starting…';
      case 'running':
        return 'Running';
      case 'exited':
        return pane.lastExitCode !== null ? `Exited (${pane.lastExitCode})` : 'Exited';
      case 'error':
        return pane.lastExitCode !== null ? `Error (${pane.lastExitCode})` : 'Error';
    }
  });

  function activatePaneFocus(): void {
    store.focusPane(agent);
    termInstance?.focus();
  }

  function handleStart(): void {
    store.focusPane(agent);
    const measured = termInstance?.fit();
    void store.startSession(agent, measured?.cols ?? pane.cols, measured?.rows ?? pane.rows);
    termInstance?.focus();
  }

  function handleStop(): void {
    void store.stopSession(agent);
  }

  function handleClear(): void {
    store.clearPaneOutput(agent);
  }

  $effect(() => {
    const gen = pane.clearGeneration;
    if (lastAppliedClearGen !== -1 && gen !== lastAppliedClearGen) {
      termInstance?.clear();
    }
    lastAppliedClearGen = gen;
  });

  $effect(() => {
    const pulse = store.focusPulse;
    if (lastAppliedFocusPulse !== -1 && pulse !== lastAppliedFocusPulse && isFocused) {
      termInstance?.focus();
    }
    lastAppliedFocusPulse = pulse;
  });

  onMount(() => {
    if (!viewportEl) return;

    const term = terminalFactory();
    termInstance = term;
    term.open(viewportEl);

    const existingOutput = store.getPaneOutputSnapshot(agent);
    if (existingOutput.length > 0) {
      term.write(existingOutput);
    }

    const unsubscribeOutput = store.subscribePaneOutput(agent, (chunk) => {
      term.write(chunk);
    });

    const offData = term.onData((data) => {
      const currentPane = store.panes[agent];
      if (store.focusedAgent !== agent) {
        return;
      }
      if (currentPane.status !== 'running' || !currentPane.session) {
        store.panes[agent].lastError = `${meta.label} session is not running. Start a session before sending input.`;
        return;
      }
      void store.writeToSession(agent, currentPane.session.sessionId, data);
    });

    const offResize = term.onResize(({ cols, rows }) => {
      void store.resizePane(agent, cols, rows);
    });

    const initialSize = term.fit();
    if (initialSize) {
      void store.resizePane(agent, initialSize.cols, initialSize.rows);
    }

    let resizeObserver: ResizeObserver | null = null;
    if (typeof ResizeObserver !== 'undefined') {
      resizeObserver = new ResizeObserver(() => {
        const fitted = term.fit();
        if (fitted) {
          void store.resizePane(agent, fitted.cols, fitted.rows);
        }
      });
      resizeObserver.observe(viewportEl);
    }

    return () => {
      resizeObserver?.disconnect();
      unsubscribeOutput();
      offData();
      offResize();
      term.dispose();
      if (termInstance === term) {
        termInstance = null;
      }
    };
  });
</script>

<section
  class={[
    'terminal-pane',
    {
      focused: isFocused,
      'pane-codex': agent === 'codex',
      'pane-gemini': agent === 'gemini',
    },
  ]}
  data-testid="terminal-pane-{agent}"
  data-focused={isFocused ? 'true' : 'false'}
  aria-label="{meta.label} terminal pane"
  onfocusin={() => store.focusPane(agent)}
>
  <header class="pane-header">
    <div class="pane-title-group">
      {#if editingLabel}
        <input
          type="text"
          class="label-edit mono"
          aria-label="Rename terminal session"
          bind:value={draftLabel}
          onblur={commitRename}
          onkeydown={(e) => {
            if (e.key === 'Enter') commitRename();
            if (e.key === 'Escape') editingLabel = false;
          }}
        />
      {:else}
        <button
          type="button"
          class={[
            'badge',
            'pane-focus-btn',
            { 'badge-codex': agent === 'codex', 'badge-gemini': agent === 'gemini' },
          ]}
          onclick={activatePaneFocus}
          ondblclick={startRename}
          title="Focus {meta.label} terminal pane (double-click to rename)"
        >
          {displayLabel}
        </button>
      {/if}
      <button
        type="button"
        class="btn btn-xs btn-ghost rename-btn"
        onclick={startRename}
        title="Rename terminal pane"
        aria-label="Rename {displayLabel} terminal"
      >
        ✎
      </button>
      <span class="mono exec-tag">{meta.executable}</span>
      <span
        class={[
          'badge',
          {
            'badge-ok': pane.status === 'running',
            'badge-warn': pane.status === 'starting' || pane.status === 'exited',
            'badge-err': pane.status === 'error',
          },
        ]}
        data-testid="pane-status-{agent}"
      >
        <span
          class={[
            'dot',
            {
              'dot-ok': pane.status === 'running',
              'dot-warn': pane.status === 'starting' || pane.status === 'exited',
              'dot-err': pane.status === 'error',
              'dot-muted': pane.status === 'idle',
            },
          ]}
          aria-hidden="true"
        ></span>
        {statusLabel}
      </span>
      {#if isFocused}
        <span class="focus-pill mono">Focused</span>
      {/if}
    </div>

    <div class="pane-actions">
      {#if pane.session}
        <span class="session-meta mono" title="Active session ID: {pane.session.sessionId}">
          {pane.session.sessionId} · {pane.cols}×{pane.rows}
        </span>
      {:else}
        <span class="session-meta mono">{pane.cols}×{pane.rows}</span>
      {/if}

      <button
        type="button"
        class="btn btn-xs btn-primary"
        data-testid="pane-start-{agent}"
        onclick={handleStart}
        disabled={!canStart}
        title={store.workspace
          ? `Start ${meta.label} (${meta.executable}) in ${store.workspace}`
          : 'Select a project directory first'}
      >
        {pane.status === 'starting' ? 'Starting…' : 'Start'}
      </button>

      <button
        type="button"
        class="btn btn-xs"
        data-testid="pane-stop-{agent}"
        onclick={handleStop}
        disabled={!canStop}
        title="Stop running {meta.label} session"
      >
        Stop
      </button>

      <button
        type="button"
        class={['btn', 'btn-xs', 'btn-ghost', { 'btn-primary': showSearch }]}
        onclick={toggleSearch}
        title="Search terminal output and inspect error locations"
      >
        Search
      </button>

      <button
        type="button"
        class="btn btn-xs btn-ghost"
        onclick={copyCleanOutput}
        title="Copy terminal scrollback without ANSI escape codes"
      >
        Copy Clean
      </button>

      <button
        type="button"
        class="btn btn-xs btn-ghost"
        onclick={handleClear}
        title="Clear local terminal scrollback display"
      >
        Clear
      </button>
    </div>
  </header>

  {#if copyNotice}
    <div class="pane-strip strip-info" role="status">
      <span>{copyNotice}</span>
    </div>
  {/if}

  {#if showSearch}
    <div class="search-strip" aria-label="Terminal output search">
      <div class="search-row">
        <input
          type="search"
          class="search-input mono"
          placeholder="Search scrollback (ANSI-free)…"
          aria-label="Search terminal output"
          bind:value={searchQuery}
          oninput={() => {
            refreshSnapshot();
            activeMatchIdx = 0;
          }}
        />
        <span class="mono search-count">
          {searchResult.totalMatches > 0
            ? `${activeMatchIdx + 1}/${searchResult.matches.length}${searchResult.truncated ? '+' : ''}`
            : '0 matches'}
        </span>
        <button type="button" class="btn btn-xs btn-ghost" onclick={() => stepMatch(-1)} disabled={searchResult.matches.length === 0}>↑</button>
        <button type="button" class="btn btn-xs btn-ghost" onclick={() => stepMatch(1)} disabled={searchResult.matches.length === 0}>↓</button>
        <button type="button" class="btn btn-xs btn-ghost" onclick={refreshSnapshot} title="Refresh snapshot">↻</button>
      </div>
      {#if searchResult.matches.length > 0 && searchResult.matches[activeMatchIdx]}
        <div class="search-preview mono">
          <span class="line-no">L{searchResult.matches[activeMatchIdx].lineNumber}</span>
          <span class="line-text">{searchResult.matches[activeMatchIdx].text}</span>
        </div>
      {/if}
      {#if errorLocations.length > 0}
        <div class="pane-locs">
          <span class="locs-title">Errors:</span>
          {#each errorLocations.slice(0, 6) as loc (loc.raw)}
            <button type="button" class="loc-chip mono" onclick={() => copyLocation(loc.raw)} title="Copy {loc.raw}">
              {loc.raw}
            </button>
          {/each}
        </div>
      {/if}
    </div>
  {/if}

  {#if cliStatus?.available === false && pane.status === 'idle'}
    <div class="pane-strip strip-warn">
      Executable <code class="mono">{meta.executable}</code> was not detected during last probe.
      Starting may fail unless it is installed on PATH.
    </div>
  {/if}

  {#if pane.lastError}
    <div class="pane-strip strip-error" role="alert" data-testid="pane-error-{agent}">
      <span>{pane.lastError}</span>
      <button
        type="button"
        class="btn btn-ghost btn-xs"
        onclick={() => store.dismissPaneError(agent)}
      >
        Dismiss
      </button>
    </div>
  {/if}

  {#if pane.lastNotice}
    <div class="pane-strip strip-info" role="status" data-testid="pane-notice-{agent}">
      <span>{pane.lastNotice}</span>
      <button
        type="button"
        class="btn btn-ghost btn-xs"
        onclick={() => store.dismissPaneNotice(agent)}
      >
        Dismiss
      </button>
    </div>
  {/if}

  <div
    class="terminal-viewport"
    role="textbox"
    aria-multiline="true"
    aria-label="{meta.label} interactive terminal"
    data-testid="terminal-viewport-{agent}"
    onclick={activatePaneFocus}
    onkeydown={(e) => {
      if (e.key === 'Enter' && e.target === e.currentTarget) {
        activatePaneFocus();
      }
    }}
    tabindex="0"
  >
    <div class="xterm-host" bind:this={viewportEl}></div>
    {#if pane.status === 'idle' && !pane.lastSessionId}
      <div class="idle-overlay">
        <p class="idle-title">{meta.label} session not started</p>
        <p class="idle-copy">
          {#if store.workspace}
            Click <strong>Start</strong> to launch <code class="mono">{meta.executable}</code> in
            <code class="mono">{store.workspace}</code>.
          {:else}
            Select a shared project directory above, then start <code class="mono">{meta.executable}</code>.
          {/if}
        </p>
      </div>
    {/if}
  </div>

  {#if pane.status === 'exited' || pane.status === 'error'}
    <footer class="pane-footer" data-testid="pane-exit-bar-{agent}">
      <span>
        {#if pane.status === 'exited'}
          Session {pane.lastSessionId ?? ''} exited{pane.lastExitCode !== null
            ? ` (code ${pane.lastExitCode})`
            : ''}. Sessions never auto-restart.
        {:else}
          Session stopped with error{pane.lastExitCode !== null
            ? ` (code ${pane.lastExitCode})`
            : ''}.
        {/if}
      </span>
      <button type="button" class="btn btn-xs" onclick={handleStart} disabled={!canStart}>
        Start New Session
      </button>
    </footer>
  {/if}
</section>

<style>
  .terminal-pane {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-canvas);
    overflow: hidden;
  }

  .terminal-pane.focused.pane-codex {
    border-color: var(--codex-fg);
  }

  .terminal-pane.focused.pane-gemini {
    border-color: var(--gemini-fg);
  }

  .pane-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    padding: 6px 10px;
    background: var(--bg-surface);
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
  }

  .pane-title-group,
  .pane-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .label-edit {
    width: 110px;
    height: 20px;
    padding: 0 5px;
    font-size: 11px;
    background: var(--bg-canvas);
    border: 1px solid var(--accent-border);
    border-radius: var(--radius-sm);
    color: var(--text-primary);
  }

  .rename-btn {
    padding: 0 4px;
    min-height: 18px;
    font-size: 11px;
  }

  .search-strip {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 6px 10px;
    background: var(--bg-elevated);
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
  }

  .search-row {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .search-input {
    flex: 1;
    height: 22px;
    padding: 0 6px;
    font-size: 11px;
    background: var(--bg-canvas);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    color: var(--text-primary);
  }

  .search-count {
    font-size: 10.5px;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .search-preview {
    display: flex;
    gap: 8px;
    padding: 3px 6px;
    border-radius: 3px;
    background: var(--bg-canvas);
    font-size: 11px;
    overflow: hidden;
  }

  .line-no {
    color: var(--accent-fg, #79c0ff);
    flex-shrink: 0;
  }

  .line-text {
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .pane-locs {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-wrap: wrap;
  }

  .locs-title {
    font-size: 10px;
    color: var(--text-muted);
    text-transform: uppercase;
  }

  .loc-chip {
    font-size: 10px;
    padding: 1px 5px;
    border-radius: 3px;
    border: 1px solid var(--warn-border);
    background: var(--warn-bg);
    color: var(--warn-fg);
    cursor: pointer;
  }

  .exec-tag {
    font-size: 11px;
    color: var(--text-muted);
  }

  .focus-pill {
    font-size: 10px;
    padding: 1px 5px;
    border-radius: 3px;
    border: 1px solid var(--accent-border);
    background: var(--accent-bg);
    color: var(--accent-fg);
  }

  .session-meta {
    font-size: 11px;
    color: var(--text-muted);
    max-width: 180px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .pane-strip {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 5px 10px;
    font-size: 11.5px;
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
  }

  .strip-warn {
    background: var(--warn-bg);
    color: var(--warn-fg);
    border-bottom-color: var(--warn-border);
  }

  .strip-error {
    background: var(--err-bg);
    color: var(--err-fg);
    border-bottom-color: var(--err-border);
  }

  .strip-info {
    background: var(--accent-bg);
    color: var(--accent-fg);
    border-bottom-color: var(--accent-border);
  }

  .terminal-viewport {
    position: relative;
    flex: 1;
    min-height: 220px;
    padding: 6px;
    background: var(--bg-canvas);
    overflow: hidden;
  }

  .xterm-host {
    width: 100%;
    height: 100%;
  }

  .idle-overlay {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    padding: 18px;
    text-align: center;
    pointer-events: none;
    background: rgba(11, 14, 18, 0.86);
  }

  .idle-title {
    margin: 0 0 4px;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .idle-copy {
    margin: 0;
    max-width: 340px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .pane-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 10px;
    background: var(--bg-surface);
    border-top: 1px solid var(--border);
    font-size: 11.5px;
    color: var(--text-secondary);
    flex-shrink: 0;
  }
</style>
