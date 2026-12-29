<script lang="ts">
  import {
    DEFAULT_ROLE_PRESETS,
    buildDelegationTree,
    flattenDelegationTree,
    loadCollabPaused,
    loadTeamPresets,
    saveCollabPaused,
    saveCustomTeamPresets,
    type TeamPreset,
  } from '../lib/collaboration';
  import { formatTimestamp } from '../lib/format';
  import type { TandemStore } from '../lib/store.svelte';
  import type { ApprovalMode } from '../lib/types';

  let { store }: { store: TandemStore } = $props();

  let teams = $state<TeamPreset[]>(loadTeamPresets());
  let paused = $state<boolean>(loadCollabPaused());
  let showOnlyConsultations = $state(false);
  let visibilityFilter = $state<'all' | 'public' | 'private'>('all');
  let statusMessage = $state<string | null>(null);

  let newTeamName = $state('');
  let newTeamParticipants = $state('codex, gemini');
  let newTeamApproval = $state<ApprovalMode>('manual');
  let newTeamBudget = $state(2);
  let newTeamSequential = $state(true);

  const delegationRows = $derived.by(() => {
    const turns = store.activeChat?.messages ?? [];
    const flat = flattenDelegationTree(buildDelegationTree(turns));
    return flat.filter((node) => {
      if (showOnlyConsultations && !node.isConsultation) return false;
      if (visibilityFilter === 'private' && !node.isPrivate) return false;
      if (visibilityFilter === 'public' && node.isPrivate) return false;
      return true;
    });
  });

  const consultationCount = $derived.by(() => {
    const turns = store.activeChat?.messages ?? [];
    return flattenDelegationTree(buildDelegationTree(turns)).filter((n) => n.isConsultation).length;
  });

  function togglePause(): void {
    paused = !paused;
    saveCollabPaused(paused);
    statusMessage = paused
      ? 'Automatic collaboration paused (UI preference saved).'
      : 'Automatic collaboration resumed.';
  }

  function applyTeam(team: TeamPreset): void {
    const chat = store.activeChat;
    if (!chat) {
      statusMessage = `Team "${team.name}" ready. Open a chat to apply it.`;
      return;
    }
    void store.patchChat(chat.id, { participants: [...team.participants] });
    statusMessage = `Applied "${team.name}" (${team.participants.join(', ')}) to "${chat.title}".`;
  }

  function createTeam(event: Event): void {
    event.preventDefault();
    const name = newTeamName.trim();
    const participants = Array.from(
      new Set(
        newTeamParticipants
          .split(',')
          .map((p) => p.trim().toLowerCase())
          .filter(Boolean)
      )
    );
    if (!name || participants.length === 0) return;

    const created: TeamPreset = {
      id: `team-${Date.now()}`,
      name,
      description: `${participants.length} participant(s) · budget ${newTeamBudget}`,
      participants,
      sequential: newTeamSequential,
      approval: newTeamApproval,
      maxPeerCalls: Math.max(0, Math.min(8, Number(newTeamBudget) || 0)),
    };
    teams = [...teams, created];
    saveCustomTeamPresets(teams);
    newTeamName = '';
    statusMessage = `Saved team preset "${created.name}".`;
  }

  function deleteTeam(id: string): void {
    teams = teams.filter((t) => t.id !== id);
    saveCustomTeamPresets(teams);
  }

  async function copyRoleInstructions(name: string, text: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(text);
      statusMessage = `Copied "${name}" role instructions.`;
    } catch {
      statusMessage = `Unable to copy "${name}" instructions in this environment.`;
    }
  }
</script>

<section class="collab-panel" aria-label="Multi-agent collaboration">
  <div class="collab-header">
    <div>
      <h2>Multi-Agent Collaboration</h2>
      <p class="sub">
        Reusable teams, role presets, consultation budgets, and active chat delegation tree.
      </p>
    </div>
    <button
      type="button"
      class={['btn', 'btn-xs', paused ? 'btn-primary' : '']}
      onclick={togglePause}
      data-testid="collab-pause-toggle"
    >
      {paused ? 'Resume Auto-Collab' : 'Pause Auto-Collab'}
    </button>
  </div>

  {#if statusMessage}
    <div class="collab-notice" role="status">
      <span>{statusMessage}</span>
      <button type="button" class="btn btn-ghost btn-xs" onclick={() => (statusMessage = null)}>
        Dismiss
      </button>
    </div>
  {/if}

  <div class="collab-grid">
    <!-- Saved Teams -->
    <div class="card">
      <div class="card-title">Saved Teams ({teams.length})</div>
      <div class="team-list">
        {#each teams as team (team.id)}
          <div class="team-item">
            <div class="team-top">
              <strong>{team.name}</strong>
              <span class="chip mono">{team.approval} · max {team.maxPeerCalls}</span>
            </div>
            <p class="item-desc">{team.description}</p>
            <div class="chip-row">
              {#each team.participants as p (p)}
                <span class="chip mono">{store.getParticipantLabel(p)}</span>
              {/each}
              {#if team.sequential}
                <span class="chip">sequential</span>
              {/if}
            </div>
            <div class="item-actions">
              <button type="button" class="btn btn-xs" onclick={() => applyTeam(team)}>
                Apply to Active Chat
              </button>
              {#if !team.builtin}
                <button
                  type="button"
                  class="btn btn-ghost btn-xs"
                  onclick={() => deleteTeam(team.id)}
                >
                  Delete
                </button>
              {/if}
            </div>
          </div>
        {/each}
      </div>

      <form class="team-form" onsubmit={createTeam}>
        <div class="form-row">
          <input
            type="text"
            class="input"
            placeholder="New team name"
            bind:value={newTeamName}
            required
          />
          <input
            type="text"
            class="input mono"
            placeholder="Participants (e.g. codex, gemini)"
            bind:value={newTeamParticipants}
            required
          />
        </div>
        <div class="form-row">
          <select class="select" aria-label="Approval policy" bind:value={newTeamApproval}>
            <option value="manual">Manual approval</option>
            <option value="smart">Smart approval</option>
            <option value="all">Auto approval</option>
          </select>
          <input
            type="number"
            class="input budget-input mono"
            min="0"
            max="8"
            aria-label="Consultation budget"
            bind:value={newTeamBudget}
          />
          <label class="inline-check">
            <input type="checkbox" bind:checked={newTeamSequential} />
            Sequential
          </label>
          <button type="submit" class="btn btn-primary btn-xs">Save Team</button>
        </div>
      </form>
    </div>

    <!-- Role Presets -->
    <div class="card">
      <div class="card-title">Agent Role Presets ({DEFAULT_ROLE_PRESETS.length})</div>
      <div class="role-list">
        {#each DEFAULT_ROLE_PRESETS as role (role.id)}
          <div class="role-item">
            <div class="team-top">
              <strong>{role.name}</strong>
              <span class="chip mono">
                {role.defaultEffort} · {role.verbosity} · budget {role.consultationBudget}
              </span>
            </div>
            <p class="item-desc">{role.description}</p>
            <div class="item-actions">
              <button
                type="button"
                class="btn btn-xs"
                onclick={() => copyRoleInstructions(role.name, role.instructions)}
              >
                Copy Instructions
              </button>
            </div>
          </div>
        {/each}
      </div>
    </div>
  </div>

  <!-- Delegation Tree / Consultation History -->
  <div class="card">
    <div class="tree-header">
      <div class="card-title">
        Delegation Tree & Consultation History
        {#if store.activeChat}
          — {store.activeChat.title} ({consultationCount} consultations)
        {/if}
      </div>
      <div class="tree-filters">
        <label class="inline-check">
          <input type="checkbox" bind:checked={showOnlyConsultations} />
          Consultations only
        </label>
        <select class="select" aria-label="Visibility filter" bind:value={visibilityFilter}>
          <option value="all">All visibility</option>
          <option value="public">Public (includes user)</option>
          <option value="private">Private (agent-to-agent)</option>
        </select>
      </div>
    </div>

    {#if !store.activeChat}
      <div class="empty-inline">Open a conversation in Chats to inspect its delegation tree.</div>
    {:else if delegationRows.length === 0}
      <div class="empty-inline">No turns match the current consultation filter.</div>
    {:else}
      <ul class="tree-list" data-testid="delegation-tree">
        {#each delegationRows as node (node.turnId)}
          <li class="tree-row" style={`padding-left: ${10 + Math.min(node.depth, 5) * 18}px;`}>
            <div class="tree-line">
              <span class="tree-branch" aria-hidden="true">{node.depth > 0 ? '↳' : '•'}</span>
              <span class={['badge', { 'badge-codex': node.author === 'codex', 'badge-gemini': node.author === 'gemini' }]}>
                {store.getParticipantLabel(node.author)}
              </span>
              {#if node.targets.length > 0}
                <span class="tree-arrow">→ {node.targets.map((t) => store.getParticipantLabel(t)).join(', ')}</span>
              {/if}
              {#if node.isConsultation}
                <span class="badge badge-warn">consult</span>
              {/if}
              {#if node.isPrivate}
                <span class="badge">private</span>
              {/if}
              <span class="badge">{node.status}</span>
              {#if node.activityCount > 0}
                <span class="chip mono">{node.activityCount} tools</span>
              {/if}
              {#if node.totalTokens > 0}
                <span class="chip mono">{node.totalTokens} tok</span>
              {/if}
              <span class="tree-time mono">{formatTimestamp(node.createdAt, store.timestampFormat)}</span>
            </div>
            <div class="tree-preview">{node.preview}</div>
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</section>

<style>
  .collab-panel {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding-top: 8px;
    border-top: 1px solid var(--border);
  }

  .collab-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
  }

  .collab-header h2 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
  }

  .sub {
    margin: 2px 0 0;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .collab-notice {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 10px;
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    font-size: 12px;
  }

  .collab-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 12px;
  }

  .card {
    background: var(--bg-surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    padding: 10px 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
  }

  .card-title {
    font-size: 11px;
    font-weight: 650;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
  }

  .team-list,
  .role-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .team-item,
  .role-item {
    padding: 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .team-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    flex-wrap: wrap;
    font-size: 12.5px;
  }

  .item-desc {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .chip-row,
  .item-actions,
  .form-row,
  .tree-filters {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .chip {
    font-size: 10.5px;
    padding: 1px 6px;
    border-radius: 3px;
    border: 1px solid var(--border);
    background: var(--bg-canvas);
    color: var(--text-secondary);
  }

  .team-form {
    padding-top: 6px;
    border-top: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .input,
  .select {
    background: var(--bg-canvas);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    color: var(--text-primary);
    height: 26px;
    font-size: 12px;
    padding: 0 7px;
  }

  .input {
    flex: 1;
    min-width: 120px;
  }

  .budget-input {
    flex: 0 0 58px;
    min-width: 52px;
  }

  .inline-check {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .tree-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .tree-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .tree-row {
    padding: 6px 8px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--bg-elevated);
  }

  .tree-line {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    font-size: 11.5px;
  }

  .tree-branch {
    color: var(--text-muted);
    font-weight: 600;
  }

  .tree-arrow {
    color: var(--text-secondary);
  }

  .tree-time {
    margin-left: auto;
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .tree-preview {
    margin-top: 3px;
    font-size: 12px;
    color: var(--text-secondary);
    overflow-wrap: anywhere;
  }

  .empty-inline {
    font-size: 12px;
    color: var(--text-muted);
    padding: 10px 4px;
  }

  @media (max-width: 900px) {
    .collab-grid {
      grid-template-columns: 1fr;
    }
  }
</style>
