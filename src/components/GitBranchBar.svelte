<script lang="ts">
  import { resolveBackend } from '../lib/ipc';
  import type { TandemStore } from '../lib/store.svelte';
  import type { FileSearchHit, GitBranchesReport, GitCommitSummary } from '../lib/types';

  let {
    store,
    selectedPath,
    onNotice,
  }: {
    store: TandemStore;
    selectedPath: string | null;
    onNotice: (msg: string) => void;
  } = $props();

  const api = $derived(resolveBackend());

  let branches = $state<GitBranchesReport | null>(null);
  let targetBranch = $state('');
  let newBranchName = $state('');
  let showCreateBranch = $state(false);
  let commits = $state<GitCommitSummary[]>([]);
  let showLog = $state(false);
  let searchQuery = $state('');
  let searchHits = $state<FileSearchHit[]>([]);
  let searching = $state(false);
  let busy = $state(false);
  let err = $state<string | null>(null);

  async function refreshBranches(): Promise<void> {
    if (!store.workspace || !api.devGitBranches) return;
    try {
      branches = await api.devGitBranches(store.workspace);
      targetBranch = branches.current ?? '';
    } catch (e) {
      err = e instanceof Error ? e.message : String(e);
    }
  }

  async function switchBranch(name: string, create = false): Promise<void> {
    if (!store.workspace || !api.devGitCheckout || !name.trim()) return;
    busy = true;
    err = null;
    try {
      await api.devGitCheckout(store.workspace, name.trim(), create);
      await store.refreshDevWorkspace();
      await refreshBranches();
      showCreateBranch = false;
      newBranchName = '';
      onNotice(create ? `Created and switched to ${name}` : `Switched to ${name}`);
    } catch (e) {
      err = e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
    }
  }

  async function toggleLog(): Promise<void> {
    showLog = !showLog;
    if (showLog && store.workspace && api.devGitLog) {
      try {
        commits = await api.devGitLog(store.workspace, 20);
      } catch (e) {
        err = e instanceof Error ? e.message : String(e);
      }
    }
  }

  async function runSearch(): Promise<void> {
    if (!store.workspace || !api.devSearchFiles || !searchQuery.trim()) {
      searchHits = [];
      return;
    }
    searching = true;
    err = null;
    try {
      searchHits = await api.devSearchFiles(store.workspace, searchQuery.trim(), 50);
    } catch (e) {
      err = e instanceof Error ? e.message : String(e);
    } finally {
      searching = false;
    }
  }

  async function revealInFinder(): Promise<void> {
    if (!store.workspace || !selectedPath || !api.devRevealInFinder) return;
    try {
      await api.devRevealInFinder(store.workspace, selectedPath);
      onNotice(`Revealed ${selectedPath} in file manager`);
    } catch (e) {
      err = e instanceof Error ? e.message : String(e);
    }
  }

  async function openInEditor(editor = 'code'): Promise<void> {
    if (!store.workspace || !selectedPath || !api.devOpenInEditor) return;
    try {
      const bin = await api.devOpenInEditor(store.workspace, selectedPath, editor);
      onNotice(`Opened ${selectedPath} in ${bin}`);
    } catch (e) {
      err = e instanceof Error ? e.message : String(e);
    }
  }

  $effect(() => {
    if (store.workspace) {
      void refreshBranches();
    }
  });
</script>

<div class="git-bar">
  <div class="git-bar-row">
    {#if branches?.isGitRepo && branches.branches.length > 0}
      <label class="git-select-wrap">
        <span class="git-lbl">Branch</span>
        <select
          class="studio-input git-select"
          value={targetBranch}
          disabled={busy}
          onchange={(e) => {
            const val = (e.currentTarget as HTMLSelectElement).value;
            if (val && val !== branches?.current) void switchBranch(val, false);
          }}
        >
          {#each branches.branches as b (b.name)}
            <option value={b.name}>{b.name}{b.current ? ' (current)' : ''}</option>
          {/each}
        </select>
      </label>
    {/if}

    <button type="button" class="btn btn-sm" onclick={() => (showCreateBranch = !showCreateBranch)}>
      + Branch
    </button>

    <button type="button" class={['btn btn-sm', showLog && 'active-btn']} onclick={() => void toggleLog()}>
      Commits
    </button>

    {#if selectedPath}
      <button type="button" class="btn btn-sm" onclick={() => void revealInFinder()}>
        Show file
      </button>
      <button type="button" class="btn btn-sm" onclick={() => void openInEditor('code')}>
        Open in VS Code
      </button>
      <button type="button" class="btn btn-sm" onclick={() => void openInEditor('cursor')}>
        Cursor
      </button>
    {/if}

    <form
      class="git-search-form"
      onsubmit={(e) => {
        e.preventDefault();
        void runSearch();
      }}
    >
      <input
        type="search"
        class="studio-input git-search-input"
        placeholder="Search repo (git grep)…"
        bind:value={searchQuery}
      />
      <button type="submit" class="btn btn-sm" disabled={searching}>
        {searching ? '…' : 'Find'}
      </button>
    </form>
  </div>

  {#if showCreateBranch}
    <form
      class="git-sub-panel"
      onsubmit={(e) => {
        e.preventDefault();
        void switchBranch(newBranchName, true);
      }}
    >
      <input
        type="text"
        class="studio-input"
        placeholder="feat/new-branch-name"
        bind:value={newBranchName}
      />
      <button type="submit" class="btn btn-sm btn-primary" disabled={busy || !newBranchName.trim()}>
        Create &amp; Checkout
      </button>
      <button type="button" class="btn btn-sm" onclick={() => (showCreateBranch = false)}>Cancel</button>
    </form>
  {/if}

  {#if err}
    <div class="git-err" role="alert">{err}</div>
  {/if}

  {#if showLog && commits.length > 0}
    <div class="git-sub-list">
      {#each commits as c (c.hash)}
        <div class="git-commit-row">
          <code class="git-hash">{c.hash}</code>
          <span class="git-subj">{c.subject}</span>
          <span class="git-meta">{c.author} · {c.date}</span>
        </div>
      {/each}
    </div>
  {/if}

  {#if searchHits.length > 0}
    <div class="git-sub-list">
      <div class="git-hits-head">
        <span>{searchHits.length} match(es) for “{searchQuery}”</span>
        <button type="button" class="git-clear" onclick={() => (searchHits = [])}>Clear</button>
      </div>
      {#each searchHits as hit, i (`${hit.path}:${hit.line}:${i}`)}
        <div class="git-commit-row">
          <code class="git-hash">{hit.path}:{hit.line}</code>
          <span class="git-subj mono">{hit.text}</span>
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .git-bar {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 8px 16px;
    border-bottom: 1px solid var(--border);
    background: color-mix(in srgb, var(--bg-rail) 55%, transparent);
    flex-shrink: 0;
  }

  .git-bar-row {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .git-select-wrap {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .git-lbl {
    font-size: 11px;
    color: var(--text-muted);
    font-weight: 500;
  }

  .git-select {
    height: 26px;
    padding: 0 8px;
    font-size: 11.5px;
    font-family: var(--font-mono);
  }

  .git-search-form {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .git-search-input {
    height: 26px;
    width: 190px;
    padding: 0 9px;
    font-size: 11.5px;
  }

  .active-btn {
    background: var(--accent-bg);
    border-color: var(--accent-border);
    color: var(--accent-fg);
  }

  .git-sub-panel {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .git-sub-list {
    max-height: 170px;
    overflow-y: auto;
    border-radius: var(--radius-md);
    border: 1px solid var(--border);
    background: var(--bg-surface);
    padding: 6px 8px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .git-hits-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 11px;
    color: var(--text-muted);
    padding-bottom: 4px;
    border-bottom: 1px solid var(--border);
  }

  .git-clear {
    border: none;
    background: transparent;
    color: var(--accent-fg);
    font-size: 11px;
    cursor: pointer;
  }

  .git-commit-row {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 11.5px;
    padding: 2px 0;
  }

  .git-hash {
    color: var(--accent-fg);
    font-family: var(--font-mono);
    font-size: 11px;
    flex-shrink: 0;
  }

  .git-subj {
    flex: 1;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .git-meta {
    color: var(--text-muted);
    font-size: 10.5px;
    white-space: nowrap;
  }

  .git-err {
    font-size: 11.5px;
    color: var(--err-fg);
  }
</style>
