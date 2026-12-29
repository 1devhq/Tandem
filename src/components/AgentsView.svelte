<script lang="ts">
  import { formatTimestamp } from '../lib/format';
  import { AGENTS, AGENT_META } from '../lib/types';
  import type { TandemStore } from '../lib/store.svelte';
  import CollaborationPanel from './CollaborationPanel.svelte';

  let { store }: { store: TandemStore } = $props();
  const agentRows = $derived(
    AGENTS.map((agentId) => ({
      id: agentId,
      meta: AGENT_META[agentId],
      status: store.agentStatusMap[agentId],
    }))
  );
</script>

<section class="panel-view" aria-label="Local CLI agents">
  <div class="panel-header">
    <div>
      <p class="subtitle">
        Executable discovery via <code class="mono">probe_agents</code> without launching sessions
        or reading credentials.
      </p>
    </div>
    <button
      type="button"
      class="btn"
      onclick={() => store.refreshAgents()}
      disabled={store.loadingAgents}
    >
      {store.loadingAgents ? 'Probing…' : 'Re-probe CLIs'}
    </button>
  </div>

  {#if store.agentsError}
    <div class="alert alert-error" role="alert">
      <span>CLI probe failed: {store.agentsError}</span>
      <div class="alert-actions">
        <button type="button" class="btn btn-xs" onclick={() => store.refreshAgents()}>
          Retry
        </button>
        <button
          type="button"
          class="btn btn-ghost btn-xs"
          onclick={() => store.dismissError('agents')}
        >
          Dismiss
        </button>
      </div>
    </div>
  {/if}

  <div class="table-wrap">
    <table class="data-table">
      <thead>
        <tr>
          <th>Agent</th>
          <th>Executable</th>
          <th>Discovery Status</th>
          <th>Interactive Session</th>
        </tr>
      </thead>
      <tbody>
        {#each agentRows as row (row.id)}
          <tr>
            <td>
              <div class="agent-cell">
                <span
                  class={[
                    'badge',
                    { 'badge-codex': row.id === 'codex', 'badge-gemini': row.id === 'gemini' },
                  ]}
                >
                  {row.meta.label}
                </span>
                <span class="cell-sub">{row.meta.cliSummary}</span>
              </div>
            </td>
            <td class="mono">{row.meta.executable}</td>
            <td>
              {#if store.loadingAgents && !row.status}
                <span class="badge">Probing…</span>
              {:else if row.status?.available === true}
                <span class="badge badge-ok">
                  <span class="dot dot-ok" aria-hidden="true"></span>
                  Available
                </span>
              {:else if row.status?.available === false}
                <span class="badge badge-warn">
                  <span class="dot dot-warn" aria-hidden="true"></span>
                  Not found
                </span>
              {:else}
                <span class="badge">Unknown</span>
              {/if}
            </td>
            <td>
              <button
                type="button"
                class="btn btn-xs"
                onclick={() => {
                  store.focusPane(row.id);
                  store.activeView = 'terminals';
                }}
              >
                Open in Terminals
              </button>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>

  <div class="info-block">
    <h2>CLI Execution & Security Posture</h2>
    <ul>
      <li>
        Discovery checks whether <code class="mono">codex</code> and <code class="mono">agy</code>
        are resolvable locally. Missing executables are reported safely without crashing the app.
      </li>
      <li>
        Interactive PTY sessions are started manually from the <strong>Terminals</strong> view in a
        selected project directory and never auto-restart.
      </li>
      <li>
        Tandem uses your existing CLI logins only—no provider API keys, token extraction, or cloud
        relays.
      </li>
    </ul>
    {#if store.lastAgentsSync}
      <p class="meta-line mono">
        Last probed: {formatTimestamp(store.lastAgentsSync, store.timestampFormat)}
      </p>
    {/if}
  </div>

  <CollaborationPanel {store} />
</section>

<style>
  .panel-view {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 18px 24px 32px;
    display: flex;
    flex-direction: column;
    gap: 18px;
    max-width: 1080px;
    width: 100%;
    margin: 0 auto;
  }

  .panel-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding-bottom: 12px;
    border-bottom: 1px solid var(--border);
  }

  h2 {
    margin: 0 0 8px;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .subtitle {
    margin: 0;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .table-wrap {
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg-surface);
    overflow-x: auto;
  }

  .data-table {
    width: 100%;
    border-collapse: collapse;
    font-size: 12.5px;
  }

  .data-table th {
    text-align: left;
    padding: 8px 12px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
    border-bottom: 1px solid var(--border);
    background: var(--bg-elevated);
  }

  .data-table td {
    padding: 10px 12px;
    border-bottom: 1px solid var(--border);
    vertical-align: middle;
  }

  .data-table tr:last-child td {
    border-bottom: none;
  }

  .agent-cell {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
  }

  .cell-sub {
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .info-block {
    padding: 12px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-surface);
    font-size: 12px;
    color: var(--text-secondary);
  }

  .info-block ul {
    margin: 0;
    padding-left: 18px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .meta-line {
    margin: 10px 0 0;
    font-size: 11px;
    color: var(--text-muted);
  }
</style>
