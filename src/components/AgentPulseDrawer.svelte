<script lang="ts">
  import type { TandemStore } from '../lib/store.svelte';
  import { buildDelegationTree } from '../lib/collaboration';

  let {
    store,
    open,
    onClose,
  }: {
    store: TandemStore;
    open: boolean;
    onClose: () => void;
  } = $props();

  const chat = $derived(store.activeChat);
  const activeTurns = $derived(
    (chat?.messages ?? []).filter((m) => m.status === 'queued' || m.status === 'generating')
  );
  const recentActivities = $derived.by(() => {
    const msgs = chat?.messages ?? [];
    const list: Array<{ turnId: string; author: string; title: string; kind: string; status: string }> = [];
    for (let i = msgs.length - 1; i >= 0 && list.length < 10; i--) {
      const m = msgs[i];
      const acts = m.activities ?? [];
      for (let j = acts.length - 1; j >= 0 && list.length < 10; j--) {
        const a = acts[j];
        list.push({ turnId: m.id, author: m.author, title: a.title, kind: a.kind, status: a.status });
      }
    }
    return list;
  });

  const delegationCount = $derived.by(() => {
    if (!chat) return 0;
    return buildDelegationTree(chat.messages).length;
  });

  const totalTokens = $derived.by(() => {
    return (chat?.messages ?? []).reduce((acc, m) => acc + (m.usage?.totalTokens ?? 0), 0);
  });

  const rosterRows = $derived(
    store.providers.slice(0, 6).map((p) => ({
      ...p,
      isBusy: activeTurns.some((t) => t.author === p.id),
      color:
        p.id === 'codex'
          ? 'var(--codex-accent)'
          : p.id === 'gemini'
            ? 'var(--gemini-accent)'
            : p.id === 'claude'
              ? 'var(--claude-accent)'
              : 'var(--local-accent)',
    }))
  );

  const pendingTasks = $derived(
    store.tasks.filter((t) => t.status !== 'done').length
  );

  const gitChanges = $derived(store.gitStatus?.changes.length ?? 0);
</script>

{#if open}
  <aside class="pulse-drawer t2-drawer-enter" aria-label="Agent Pulse live activity drawer">
    <div class="pulse-head">
      <div>
        <span class="pulse-eyebrow">LIVE STAGE</span>
        <h3>Agent Pulse</h3>
      </div>
      <button type="button" class="pulse-close" aria-label="Close Agent Pulse" onclick={onClose}>×</button>
    </div>

    <div class="pulse-metrics">
      <div class="pulse-stat">
        <span class="pulse-stat-val">{activeTurns.length}</span>
        <span class="pulse-stat-lbl">Active</span>
      </div>
      <div class="pulse-stat">
        <span class="pulse-stat-val">{delegationCount}</span>
        <span class="pulse-stat-lbl">Flows</span>
      </div>
      <div class="pulse-stat">
        <span class="pulse-stat-val">{totalTokens >= 1000 ? `${(totalTokens / 1000).toFixed(1)}k` : totalTokens}</span>
        <span class="pulse-stat-lbl">Tokens</span>
      </div>
    </div>

    <section class="pulse-section">
      <h4>Roster Status</h4>
      <div class="pulse-roster">
        {#each rosterRows as p (p.id)}
          <div class="pulse-agent-row">
            <span
              class={['t2-pulse-dot', p.isBusy && 'active']}
              style="background: {p.color};"
            ></span>
            <span class="pulse-agent-name">{p.name}</span>
            <span class={['pulse-agent-state', p.isBusy && 'busy']}>
              {p.isBusy ? 'Working…' : p.available ? 'Ready' : 'Offline'}
            </span>
          </div>
        {:else}
          <p class="pulse-empty">Probing local agents…</p>
        {/each}
      </div>
    </section>

    <section class="pulse-section">
      <h4>Recent Tool & Agent Activity</h4>
      {#if recentActivities.length === 0}
        <p class="pulse-empty">No tool calls recorded in the active studio thread yet.</p>
      {:else}
        <ul class="pulse-feed">
          {#each recentActivities as act, idx (`${act.turnId}-${idx}`)}
            <li class="pulse-feed-item">
              <span class="pulse-feed-author">{act.author}</span>
              <span class="pulse-feed-title">{act.title}</span>
              <span class="pulse-feed-status">{act.status}</span>
            </li>
          {/each}
        </ul>
      {/if}
    </section>

    <section class="pulse-section">
      <h4>Quick Jump</h4>
      <div class="pulse-jumps">
        <button type="button" class="pulse-jump-btn" onclick={() => { store.activeView = 'tasks'; onClose(); }}>
          <span>Task Board</span>
          <span class="pulse-jump-badge">{pendingTasks}</span>
        </button>
        <button type="button" class="pulse-jump-btn" onclick={() => { store.activeView = 'dev'; onClose(); }}>
          <span>Git &amp; Code</span>
          <span class="pulse-jump-badge">{gitChanges}</span>
        </button>
        <button type="button" class="pulse-jump-btn" onclick={() => { store.activeView = 'visuals'; onClose(); }}>
          <span>TVP Canvas</span>
          <span class="pulse-jump-badge">{store.tvpItems.length}</span>
        </button>
        <button type="button" class="pulse-jump-btn" onclick={() => { store.activeView = 'settings'; onClose(); }}>
          <span>System Health</span>
          <span class="pulse-jump-badge">DB</span>
        </button>
      </div>
    </section>
  </aside>
{/if}

<style>
  .pulse-drawer {
    width: 288px;
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 14px;
    background: var(--t2-glass);
    backdrop-filter: blur(20px);
    -webkit-backdrop-filter: blur(20px);
    border-left: 1px solid var(--t2-glass-border);
    overflow-y: auto;
    z-index: 30;
  }

  .pulse-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
  }

  .pulse-eyebrow {
    font-size: 9.5px;
    font-weight: 700;
    letter-spacing: 0.1em;
    color: var(--accent-fg);
  }

  .pulse-head h3 {
    margin: 2px 0 0;
    font-size: 14.5px;
    font-weight: 650;
    color: var(--text-primary);
  }

  .pulse-close {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--bg-subtle);
    color: var(--text-secondary);
    cursor: pointer;
    font-size: 15px;
    line-height: 1;
  }

  .pulse-close:hover {
    color: var(--text-primary);
    background: var(--bg-hover);
  }

  .pulse-metrics {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 6px;
  }

  .pulse-stat {
    display: flex;
    flex-direction: column;
    align-items: center;
    padding: 9px 6px;
    border-radius: 10px;
    background: var(--bg-subtle);
    border: 1px solid var(--border);
  }

  .pulse-stat-val {
    font-size: 15px;
    font-weight: 700;
    font-family: var(--font-mono);
    color: var(--text-primary);
  }

  .pulse-stat-lbl {
    font-size: 10px;
    color: var(--text-muted);
    margin-top: 2px;
  }

  .pulse-section h4 {
    margin: 0 0 8px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-muted);
  }

  .pulse-roster {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .pulse-agent-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 9px;
    border-radius: 8px;
    background: var(--bg-subtle);
    border: 1px solid var(--border);
    font-size: 12px;
  }

  .pulse-agent-name {
    flex: 1;
    color: var(--text-primary);
    font-weight: 500;
  }

  .pulse-agent-state {
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .pulse-agent-state.busy {
    color: var(--accent-fg);
    font-weight: 600;
  }

  .pulse-feed {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .pulse-feed-item {
    display: grid;
    grid-template-columns: auto 1fr auto;
    align-items: center;
    gap: 6px;
    padding: 6px 8px;
    border-radius: 8px;
    background: var(--bg-subtle);
    border: 1px solid var(--border);
    font-size: 11px;
  }

  .pulse-feed-author {
    font-weight: 600;
    color: var(--accent-fg);
    text-transform: capitalize;
  }

  .pulse-feed-title {
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .pulse-feed-status {
    font-size: 9.5px;
    color: var(--text-muted);
    font-family: var(--font-mono);
  }

  .pulse-empty {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-muted);
    line-height: 1.45;
  }

  .pulse-jumps {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 6px;
  }

  .pulse-jump-btn {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    padding: 7px 9px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: var(--bg-subtle);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .pulse-jump-btn:hover {
    background: var(--bg-hover);
    border-color: var(--border-strong);
  }

  .pulse-jump-badge {
    font-size: 10px;
    font-family: var(--font-mono);
    color: var(--text-muted);
  }
</style>
