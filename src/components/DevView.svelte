<script lang="ts">
  import GitBranchBar from './GitBranchBar.svelte';
  import {
    computeDiffStats,
    formatDurationCompact,
    joinWorkspacePath,
    loadCommandHistory,
    loadFavoriteFiles,
    parseErrorLocations,
    pushCommandHistory,
    stripAnsi,
    toggleFavoriteFile,
  } from '../lib/devTools';
  import { formatTimestamp } from '../lib/format';
  import type { TandemStore } from '../lib/store.svelte';

  let { store }: { store: TandemStore } = $props();

  let customCommand = $state('');
  let stagedOnly = $state(false);
  let selectedPath = $state<string | null>(null);
  let selectedRunId = $state<string | null>(null);
  let attachTaskId = $state('');
  let attachedNotice = $state<string | null>(null);
  let fileQuery = $state('');
  let favoritesOnly = $state(false);
  let fileTab = $state<'changes' | 'timeline'>('changes');
  let favoriteFiles = $state<string[]>([]);
  let commandHistory = $state<string[]>([]);
  let copyNotice = $state<string | null>(null);
  let historyPick = $state('');

  const presets = [
    { label: 'Frontend Check', command: 'npm run check' },
    { label: 'Frontend Tests', command: 'npm test' },
    { label: 'Frontend Build', command: 'npm run build' },
    { label: 'Git Branches', command: 'git branch -a --sort=-committerdate' },
    { label: 'Git Log', command: 'git log --oneline --decorate -n 15' },
    { label: 'Rust Lib Tests', command: 'cd src-tauri && CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 cargo test --locked --lib' },
  ];

  $effect(() => {
    const ws = store.workspace ?? '';
    favoriteFiles = loadFavoriteFiles(ws);
    commandHistory = loadCommandHistory(ws);
  });

  const activeRun = $derived.by(() => {
    if (selectedRunId) {
      const found = store.devRuns.find((r) => r.runId === selectedRunId);
      if (found) return found;
    }
    return store.devRuns[0] ?? null;
  });

  const activeRunLocations = $derived(activeRun ? parseErrorLocations(activeRun.output) : []);
  const diffStats = $derived(store.gitDiff?.diff ? computeDiffStats(store.gitDiff.diff) : null);

  const favoriteSet = $derived(new Set(favoriteFiles));

  const filteredChanges = $derived.by(() => {
    const list = store.gitStatus?.changes ?? [];
    const q = fileQuery.trim().toLowerCase();
    return list.filter((item) => {
      if (favoritesOnly && !favoriteSet.has(item.path)) return false;
      if (q && !item.path.toLowerCase().includes(q)) return false;
      return true;
    });
  });

  const timelineGroups = $derived.by(() => {
    const added: typeof filteredChanges = [];
    const modified: typeof filteredChanges = [];
    const removed: typeof filteredChanges = [];
    for (const item of filteredChanges) {
      const status = `${item.indexStatus}${item.worktreeStatus}`;
      if (item.untracked || status.includes('A')) added.push(item);
      else if (status.includes('D')) removed.push(item);
      else modified.push(item);
    }
    return [
      { key: 'added', label: 'Added / Untracked', items: added },
      { key: 'modified', label: 'Modified / Renamed', items: modified },
      { key: 'removed', label: 'Deleted', items: removed },
    ].filter((g) => g.items.length > 0);
  });

  function showCopyNotice(text: string): void {
    copyNotice = text;
    setTimeout(() => {
      if (copyNotice === text) copyNotice = null;
    }, 1800);
  }

  async function copyText(text: string, label: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(text);
      showCopyNotice(`Copied ${label}`);
    } catch {
      showCopyNotice(`Ready: ${label}`);
    }
  }

  function handleToggleFavorite(path: string, event: MouseEvent): void {
    event.stopPropagation();
    if (!store.workspace) return;
    favoriteFiles = toggleFavoriteFile(store.workspace, path);
  }

  function inspectFile(path: string | null): void {
    selectedPath = path;
    void store.loadGitDiff(path, stagedOnly);
  }

  function toggleStaged(): void {
    stagedOnly = !stagedOnly;
    void store.loadGitDiff(selectedPath, stagedOnly);
  }

  async function runCmd(command: string, label?: string): Promise<void> {
    if (store.workspace) {
      commandHistory = pushCommandHistory(store.workspace, command);
    }
    const started = await store.runDevCommand(command, label);
    if (started) {
      selectedRunId = started.runId;
    }
  }

  async function handleCustomRun(event: Event): Promise<void> {
    event.preventDefault();
    if (!customCommand.trim()) return;
    await runCmd(customCommand.trim());
    customCommand = '';
  }

  function applyHistoryPick(): void {
    if (!historyPick) return;
    customCommand = historyPick;
    historyPick = '';
  }

  async function attachRunToTask(): Promise<void> {
    if (!activeRun || !attachTaskId) return;
    const summary =
      activeRun.status === 'passed'
        ? `Passed in ${activeRun.durationMs}ms (exit 0)`
        : activeRun.error ?? `Exited with code ${activeRun.exitCode ?? 'unknown'}`;
    const updated = await store.addTaskVerification(
      attachTaskId,
      activeRun.command,
      activeRun.passed,
      summary,
      'user'
    );
    if (updated) {
      attachedNotice = `Attached verification to "${updated.title}".`;
      setTimeout(() => (attachedNotice = null), 2500);
    }
  }

  function diffLineClass(line: string): string {
    if (line.startsWith('+++') || line.startsWith('---')) return 'diff-hdr';
    if (line.startsWith('@@')) return 'diff-hunk';
    if (line.startsWith('+')) return 'diff-add';
    if (line.startsWith('-')) return 'diff-del';
    return '';
  }
</script>

<section class="dev-shell" aria-label="Developer tools">
  <header class="dev-header">
    <div>
      <p class="sub">
        Live build/test output, changed-file inspection, Git diffs, and direct verification logging
        to the Shared Task Board.
      </p>
    </div>
    <div class="header-actions">
      {#if store.gitStatus?.branch}
        <span class="badge badge-codex mono">git: {store.gitStatus.branch}</span>
      {/if}
      <button
        type="button"
        class="btn btn-xs"
        onclick={() => store.refreshDevWorkspace()}
        disabled={store.loadingGit || !store.workspace}
      >
        {store.loadingGit ? 'Refreshing…' : 'Refresh Git'}
      </button>
    </div>
  </header>

  {#if !store.workspace}
    <div class="empty-box">
      <p>Select a project directory to inspect changed files, Git diffs, and run build/test commands.</p>
      <button type="button" class="btn btn-primary" onclick={() => store.selectWorkspace()}>
        Select Project Directory…
      </button>
    </div>
  {:else}
    {#if store.devError}
      <div class="alert alert-error" role="alert" data-testid="dev-error">
        <span>{store.devError}</span>
        <button type="button" class="btn btn-ghost btn-xs" onclick={() => (store.devError = null)}>
          Dismiss
        </button>
      </div>
    {/if}

    {#if attachedNotice}
      <div class="alert alert-ok" role="status">{attachedNotice}</div>
    {/if}

    {#if copyNotice}
      <div class="alert alert-ok" role="status">{copyNotice}</div>
    {/if}

    <GitBranchBar {store} {selectedPath} onNotice={showCopyNotice} />

    <!-- Command Runner + Live Output -->
    <div class="card runner-card">
      <div class="runner-top">
        <span class="card-title">Live Command Runner (user-initiated)</span>
        <div class="preset-row">
          {#each presets as preset (preset.label)}
            <button
              type="button"
              class="btn btn-xs"
              data-testid="dev-preset-{preset.label.toLowerCase().replace(/\s+/g, '-')}"
              onclick={() => runCmd(preset.command, preset.label)}
            >
              ▶ {preset.label}
            </button>
          {/each}
        </div>
      </div>

      <form class="cmd-form" onsubmit={handleCustomRun} data-testid="dev-cmd-form">
        <input
          type="text"
          class="input mono"
          data-testid="dev-cmd-input"
          placeholder="Run workspace command (e.g. npm test, git show HEAD --stat)…"
          bind:value={customCommand}
        />
        {#if commandHistory.length > 0}
          <select
            class="select-xs history-select mono"
            aria-label="Command history"
            bind:value={historyPick}
            onchange={applyHistoryPick}
          >
            <option value="">History ({commandHistory.length})</option>
            {#each commandHistory as cmd (cmd)}
              <option value={cmd}>{cmd.slice(0, 48)}{cmd.length > 48 ? '…' : ''}</option>
            {/each}
          </select>
        {/if}
        <button type="submit" class="btn btn-primary btn-xs" data-testid="dev-cmd-run-btn">
          Run
        </button>
      </form>

      {#if store.devRuns.length > 0}
        <div class="runs-tabs">
          {#each store.devRuns.slice(0, 8) as run (run.runId)}
            <button
              type="button"
              class={['run-tab', { active: activeRun?.runId === run.runId }]}
              onclick={() => (selectedRunId = run.runId)}
            >
              <span
                class={[
                  'dot',
                  {
                    'dot-warn': run.status === 'running',
                    'dot-ok': run.status === 'passed',
                    'dot-err': run.status === 'failed',
                    'dot-muted': run.status === 'cancelled',
                  },
                ]}
              ></span>
              <span class="mono">{run.label}</span>
              {#if run.finishedAt}
                <span class="mono run-dur">{formatDurationCompact(run.durationMs)}</span>
              {/if}
            </button>
          {/each}
        </div>
      {/if}

      {#if activeRun}
        <div class="run-panel" data-testid="dev-run-panel">
          <div class="run-meta">
            <span
              class={[
                'badge',
                {
                  'badge-warn': activeRun.status === 'running',
                  'badge-ok': activeRun.status === 'passed',
                  'badge-err': activeRun.status === 'failed',
                },
              ]}
              data-testid="dev-run-status"
            >
              {activeRun.status}
            </span>
            <code class="mono run-cmd">$ {activeRun.command}</code>
            {#if activeRun.finishedAt}
              <span class="mono run-time">
                {formatDurationCompact(activeRun.durationMs)} · exit {activeRun.exitCode ?? '—'} ·
                {formatTimestamp(activeRun.finishedAt, store.timestampFormat)}
              </span>
            {:else}
              <span class="mono run-time">Running…</span>
            {/if}
            <button
              type="button"
              class="btn btn-xs btn-ghost"
              onclick={() => copyText(stripAnsi(activeRun.output), 'clean output')}
              disabled={!activeRun.output}
              title="Copy output with ANSI escape codes removed"
            >
              Copy Clean
            </button>
            {#if activeRun.status === 'running'}
              <button
                type="button"
                class="btn btn-xs"
                onclick={() => store.cancelDevCommand(activeRun.runId)}
              >
                Stop
              </button>
            {:else}
              {#if activeRun.status === 'failed' || activeRun.status === 'cancelled'}
                <button
                  type="button"
                  class="btn btn-xs"
                  onclick={() => runCmd(activeRun.command, activeRun.label)}
                  title="Re-run this command (explicit user authorization)"
                >
                  ↺ Re-run
                </button>
              {/if}
              {#if store.tasks.length > 0}
                <div class="attach-row">
                  <select class="select-xs" aria-label="Attach to task" bind:value={attachTaskId}>
                    <option value="">Attach result to task…</option>
                    {#each store.tasks as t (t.id)}
                      <option value={t.id}>{t.title.slice(0, 34)}</option>
                    {/each}
                  </select>
                  <button
                    type="button"
                    class="btn btn-xs"
                    disabled={!attachTaskId}
                    onclick={attachRunToTask}
                  >
                    Log to Task
                  </button>
                </div>
              {/if}
            {/if}
          </div>
          {#if activeRunLocations.length > 0}
            <div class="error-locs" aria-label="Detected file locations">
              <span class="locs-label">Locations:</span>
              {#each activeRunLocations as loc (loc.raw)}
                <button
                  type="button"
                  class="loc-chip mono"
                  onclick={() => copyText(loc.raw, loc.raw)}
                  title="Copy {loc.raw}"
                >
                  {loc.raw}
                </button>
              {/each}
            </div>
          {/if}
          <pre class="run-output mono" data-testid="dev-run-output">{activeRun.output || (activeRun.status === 'running' ? 'Waiting for output…' : '(no output)')}</pre>
        </div>
      {/if}
    </div>

    <!-- Changed Files + Git Diff Inspector -->
    <div class="git-grid">
      <div class="card files-card">
        <div class="files-head">
          <span class="card-title">
            Files ({filteredChanges.length}/{store.gitStatus?.changes.length ?? 0})
          </span>
          <div class="files-actions">
            <button
              type="button"
              class={['btn', 'btn-xs', { 'btn-primary': fileTab === 'changes' }]}
              onclick={() => (fileTab = 'changes')}
            >
              Changes
            </button>
            <button
              type="button"
              class={['btn', 'btn-xs', { 'btn-primary': fileTab === 'timeline' }]}
              onclick={() => (fileTab = 'timeline')}
            >
              Timeline
            </button>
            <button
              type="button"
              class={['btn', 'btn-xs', { 'btn-primary': stagedOnly }]}
              onclick={toggleStaged}
            >
              {stagedOnly ? 'Staged' : 'Worktree'}
            </button>
            <button type="button" class="btn btn-xs" onclick={() => inspectFile(null)}>
              All Diffs
            </button>
          </div>
        </div>

        <div class="file-filter-row">
          <input
            type="search"
            class="input mono filter-input"
            placeholder="Filter changed files…"
            aria-label="Filter changed files"
            bind:value={fileQuery}
          />
          <button
            type="button"
            class={['btn', 'btn-xs', { 'btn-primary': favoritesOnly }]}
            onclick={() => (favoritesOnly = !favoritesOnly)}
            title="Show only starred favorite files"
          >
            ★ {favoriteFiles.length}
          </button>
        </div>

        {#if store.gitStatus && !store.gitStatus.isGitRepo}
          <div class="empty-inline">
            {store.gitStatus.error ?? 'Selected workspace is not a Git repository.'}
          </div>
        {:else if !store.gitStatus || filteredChanges.length === 0}
          <div class="empty-inline">
            {store.gitStatus?.changes.length ? 'No files match the current filter.' : 'Working tree is clean.'}
          </div>
        {:else if fileTab === 'changes'}
          <ul class="file-list" data-testid="dev-changed-files">
            {#each filteredChanges as item (item.path)}
              <li class={['file-item', { selected: selectedPath === item.path }]}>
                <button
                  type="button"
                  class="star-btn"
                  aria-label={favoriteSet.has(item.path) ? `Unstar ${item.path}` : `Star ${item.path}`}
                  onclick={(e) => handleToggleFavorite(item.path, e)}
                  title={favoriteSet.has(item.path) ? 'Remove favorite' : 'Favorite file'}
                >
                  {favoriteSet.has(item.path) ? '★' : '☆'}
                </button>
                <button
                  type="button"
                  class="file-row"
                  onclick={() => inspectFile(item.path)}
                >
                  <span class="mono status-tag">
                    {item.untracked ? '??' : `${item.indexStatus || ' '}${item.worktreeStatus || ' '}`}
                  </span>
                  <span class="mono file-path" title={joinWorkspacePath(store.workspace ?? '', item.path)}>{item.path}</span>
                </button>
                <div class="file-quick">
                  <button
                    type="button"
                    class="quick-btn"
                    onclick={() => copyText(item.path, 'relative path')}
                    title="Copy relative path"
                  >
                    rel
                  </button>
                  <button
                    type="button"
                    class="quick-btn"
                    onclick={() => copyText(joinWorkspacePath(store.workspace ?? '', item.path), 'absolute path')}
                    title="Copy absolute path"
                  >
                    abs
                  </button>
                  <button
                    type="button"
                    class="quick-btn"
                    onclick={() => copyText(`code "${joinWorkspacePath(store.workspace ?? '', item.path)}"`, 'editor command')}
                    title="Copy open-in-editor command"
                  >
                    ed
                  </button>
                  <button
                    type="button"
                    class="quick-btn"
                    onclick={() => copyText(joinWorkspacePath(store.workspace ?? '', item.path), 'file path')}
                    title="Copy file path"
                  >
                    ↗
                  </button>
                </div>
              </li>
            {/each}
          </ul>
        {:else}
          <div class="timeline-list">
            {#each timelineGroups as group (group.key)}
              <div class="timeline-group">
                <div class="timeline-title">{group.label} ({group.items.length})</div>
                {#each group.items as item (item.path)}
                  <button
                    type="button"
                    class={['file-row', { selected: selectedPath === item.path }]}
                    onclick={() => inspectFile(item.path)}
                  >
                    <span class="mono status-tag">
                      {item.untracked ? '??' : `${item.indexStatus || ' '}${item.worktreeStatus || ' '}`}
                    </span>
                    <span class="mono file-path">{item.path}</span>
                  </button>
                {/each}
              </div>
            {/each}
          </div>
        {/if}
      </div>

      <div class="card diff-card">
        <div class="files-head">
          <span class="card-title mono">
            Diff: {store.gitDiff?.path ?? 'Entire workspace'} {store.gitDiff?.staged ? '(staged)' : ''}
          </span>
          <div class="files-actions">
            {#if diffStats}
              <span class="badge mono diff-stat">
                {diffStats.files}f · {diffStats.hunks}h · +{diffStats.additions} -{diffStats.deletions}
              </span>
            {/if}
            {#if store.gitDiff?.truncated}
              <span class="badge badge-warn">Truncated at 256 KiB</span>
            {/if}
            {#if store.gitDiff?.diff}
              <button
                type="button"
                class="btn btn-xs btn-ghost"
                onclick={() => copyText(store.gitDiff?.diff ?? '', 'diff')}
              >
                Copy Diff
              </button>
            {/if}
          </div>
        </div>
        {#if !store.gitDiff || !store.gitDiff.diff}
          <div class="empty-inline">Select a changed file or click "All Diffs" to inspect changes.</div>
        {:else}
          <div class="diff-viewer mono" data-testid="dev-git-diff">
            {#each store.gitDiff.diff.split('\n') as line, idx (idx)}
              <div class={['diff-line', diffLineClass(line)]}>{line}</div>
            {/each}
          </div>
        {/if}
      </div>
    </div>
  {/if}
</section>

<style>
  .dev-shell {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 14px;
    overflow-y: auto;
  }

  .dev-header,
  .runner-top,
  .files-head,
  .run-meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .sub {
    margin: 2px 0 0;
    color: var(--text-secondary);
    font-size: 12px;
  }

  .header-actions,
  .preset-row,
  .files-actions,
  .attach-row {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .alert-ok {
    background: var(--gemini-bg);
    border: 1px solid var(--gemini-border);
    color: var(--gemini-fg);
  }

  .card {
    background: var(--bg-surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    padding: 10px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .card-title {
    font-size: 11px;
    font-weight: 650;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
  }

  .cmd-form {
    display: flex;
    gap: 6px;
  }

  .input,
  .select-xs {
    background: var(--bg-canvas);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    color: var(--text-primary);
    color-scheme: dark;
  }

  .input {
    flex: 1;
    height: 26px;
    padding: 0 8px;
    font-size: 12px;
  }

  .select-xs {
    height: 22px;
    padding: 0 5px;
    font-size: 11px;
  }

  .runs-tabs {
    display: flex;
    gap: 4px;
    flex-wrap: wrap;
  }

  .run-tab {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 3px 8px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--bg-elevated);
    font-size: 11px;
    color: var(--text-secondary);
  }

  .run-tab.active {
    border-color: var(--accent-border);
    background: var(--accent-bg);
    color: var(--text-primary);
  }

  .run-panel {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px;
    background: var(--bg-canvas);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
  }

  .run-cmd {
    font-size: 11.5px;
    color: var(--text-primary);
  }

  .run-time {
    font-size: 11px;
    color: var(--text-muted);
    margin-left: auto;
  }

  .run-output {
    margin: 0;
    max-height: 220px;
    overflow: auto;
    font-size: 11.5px;
    line-height: 1.45;
    white-space: pre-wrap;
    word-break: break-word;
    color: var(--text-primary);
  }

  .git-grid {
    display: grid;
    grid-template-columns: minmax(240px, 0.75fr) minmax(0, 1.6fr);
    gap: 10px;
    min-height: 260px;
  }

  .history-select {
    max-width: 210px;
    height: 26px;
  }

  .run-dur {
    color: var(--text-muted);
    font-size: 10px;
  }

  .error-locs {
    display: flex;
    align-items: center;
    gap: 5px;
    flex-wrap: wrap;
    padding-bottom: 4px;
    border-bottom: 1px solid var(--border);
  }

  .locs-label {
    font-size: 10px;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .loc-chip {
    font-size: 10.5px;
    padding: 1px 6px;
    border-radius: 3px;
    border: 1px solid var(--warn-border);
    background: var(--warn-bg);
    color: var(--warn-fg);
    cursor: pointer;
  }

  .file-filter-row {
    display: flex;
    gap: 6px;
    align-items: center;
  }

  .filter-input {
    height: 24px;
    font-size: 11.5px;
  }

  .file-item {
    display: flex;
    align-items: center;
    gap: 2px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    padding-right: 4px;
  }

  .file-item:hover {
    background: var(--bg-hover);
  }

  .file-item.selected {
    background: var(--bg-active);
    border-color: var(--border-strong);
  }

  .star-btn {
    border: none;
    background: transparent;
    color: var(--warn-fg);
    cursor: pointer;
    padding: 2px 4px;
    font-size: 12px;
    flex-shrink: 0;
  }

  .file-quick {
    display: flex;
    gap: 2px;
    flex-shrink: 0;
  }

  .quick-btn {
    border: 1px solid var(--border);
    background: var(--bg-elevated);
    color: var(--text-secondary);
    border-radius: 3px;
    font-size: 9.5px;
    padding: 1px 4px;
    cursor: pointer;
    line-height: 1.2;
  }

  .quick-btn:hover {
    color: var(--text-primary);
    border-color: var(--border-strong);
  }

  .timeline-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-height: 360px;
    overflow-y: auto;
  }

  .timeline-title {
    font-size: 10.5px;
    font-weight: 600;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    margin-bottom: 3px;
  }

  .diff-stat {
    color: var(--text-secondary);
    border-color: var(--border-strong);
  }

  .file-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-height: 360px;
    overflow-y: auto;
  }

  .file-row {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 4px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    text-align: left;
    font-size: 11.5px;
    cursor: pointer;
  }

  .file-row.selected {
    background: var(--bg-active);
    border-color: var(--border-strong);
  }

  .status-tag {
    width: 22px;
    flex-shrink: 0;
    color: var(--warn-fg);
    font-weight: 600;
  }

  .file-path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .diff-viewer {
    background: var(--bg-canvas);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    padding: 8px;
    max-height: 360px;
    overflow: auto;
    font-size: 11.5px;
    line-height: 1.4;
  }

  .diff-line {
    white-space: pre;
  }

  .diff-hdr {
    color: var(--text-muted);
    font-weight: 600;
  }

  .diff-hunk {
    color: #79c0ff;
  }

  .diff-add {
    color: #56d364;
    background: rgba(63, 185, 80, 0.1);
  }

  .diff-del {
    color: #ff7b72;
    background: rgba(255, 123, 114, 0.1);
  }

  .empty-box,
  .empty-inline {
    color: var(--text-muted);
    font-size: 12px;
    padding: 12px;
    text-align: center;
  }

  @media (max-width: 900px) {
    .git-grid {
      grid-template-columns: 1fr;
    }
  }
</style>
