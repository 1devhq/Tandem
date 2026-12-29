<script lang="ts">
  import type { TandemStore } from '../lib/store.svelte';

  let { store }: { store: TandemStore } = $props();

  let search = $state('');

  const localModels = $derived.by(() => {
    const q = search.trim().toLowerCase();
    return store.providers
      .filter((p) => p.local)
      .filter((p) => {
        if (!q) return true;
        return (
          p.name.toLowerCase().includes(q) ||
          p.id.toLowerCase().includes(q) ||
          (p.model?.toLowerCase().includes(q) ?? false) ||
          p.runtime.toLowerCase().includes(q)
        );
      });
  });

  const remoteProviders = $derived(store.providers.filter((p) => !p.local));

  function isInActiveChat(participantId: string): boolean {
    return store.activeChat?.participants.includes(participantId) ?? false;
  }

  function addToActiveChat(participantId: string): void {
    const active = store.activeChat;
    if (!active) return;
    store.addParticipantToChat(active.id, participantId);
    store.activeView = 'chats';
  }
</script>

<section class="models-view" aria-label="Local models and providers">
  <div class="panel-header">
    <div>
      <p class="eyebrow">Local Models & Providers</p>
      <p class="subtitle">
        Dynamic discovery of local Ollama models (e.g. Qwen) and installed CLI chat adapters. No
        automatic downloads, daemon startup, or cloud fallback.
      </p>
    </div>
    <button
      type="button"
      class="btn"
      data-testid="models-refresh-btn"
      onclick={() => store.refreshProviders()}
      disabled={store.loadingProviders}
    >
      {store.loadingProviders ? 'Refreshing…' : 'Refresh Models'}
    </button>
  </div>

  {#if store.providersError}
    <div class="alert alert-error" role="alert">
      <span>Failed to load providers: {store.providersError}</span>
      <button type="button" class="btn btn-xs" onclick={() => store.refreshProviders()}>
        Retry
      </button>
    </div>
  {/if}

  {#if store.ollamaError}
    <div class="status-banner banner-warn" role="status" data-testid="models-ollama-error">
      <div>
        <strong>Ollama runtime status:</strong> {store.ollamaError}
      </div>
      <span class="hint">
        Tandem never starts Ollama or pulls models automatically. Start <code class="mono">ollama serve</code>
        locally and click Refresh Models. Terminals remain usable regardless.
      </span>
    </div>
  {:else}
    <div class="status-banner banner-ok" role="status">
      <strong>Ollama runtime:</strong> Connected locally ({store.localProviders.length}
      {store.localProviders.length === 1 ? 'model' : 'models'} detected)
    </div>
  {/if}

  <div class="section-block">
    <div class="block-head">
      <h2>Installed Local Models</h2>
      <input
        type="search"
        class="search-input"
        data-testid="models-search-input"
        placeholder="Filter local model tags…"
        bind:value={search}
      />
    </div>

    {#if store.localProviders.length === 0}
      <div class="empty-box">
        <p class="empty-title">No local models available</p>
        <p class="empty-copy">
          {#if store.ollamaError}
            Start your local Ollama runtime (e.g. <code class="mono">ollama serve</code>) and
            ensure models such as <code class="mono">qwen2.5-coder</code> are pulled locally, then
            refresh.
          {:else}
            Ollama is reachable, but no local models are installed yet. Pull a local model with
            <code class="mono">ollama pull qwen2.5-coder:7b</code> and click Refresh Models.
          {/if}
        </p>
      </div>
    {:else if localModels.length === 0}
      <div class="empty-box">
        <p class="empty-title">No models match "{search}"</p>
        <button type="button" class="btn btn-xs" onclick={() => (search = '')}>Clear search</button>
      </div>
    {:else}
      <table class="data-table">
        <thead>
          <tr>
            <th>Model</th>
            <th>Runtime & Tag</th>
            <th>Status</th>
            <th>Chat Action</th>
          </tr>
        </thead>
        <tbody>
          {#each localModels as model (model.id)}
            <tr>
              <td>
                <div class="model-name">{model.name}</div>
                {#if model.reason}
                  <div class="model-reason">{model.reason}</div>
                {/if}
              </td>
              <td class="mono">
                <span class="badge badge-ok">{model.runtime}</span>
                <span class="tag-text">{model.model ?? model.id}</span>
              </td>
              <td>
                {#if model.available}
                  <span class="badge badge-ok">Local · Ready</span>
                {:else}
                  <span class="badge badge-warn">Unavailable</span>
                {/if}
              </td>
              <td>
                <button
                  type="button"
                  class="btn btn-xs btn-primary"
                  data-testid="model-add-{model.id}"
                  onclick={() => addToActiveChat(model.id)}
                  disabled={!store.activeChat || isInActiveChat(model.id)}
                  title={!store.activeChat
                    ? 'Open or create a chat in a selected project first'
                    : isInActiveChat(model.id)
                      ? 'Already in the active chat'
                      : 'Add this local model variant to the active chat'}
                >
                  {isInActiveChat(model.id) ? 'In Active Chat' : 'Add to Chat'}
                </button>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  </div>

  <div class="section-block">
    <div class="block-head">
      <h2>CLI Providers (Non-Local)</h2>
      <span class="hint">Excluded automatically in Local-only chats</span>
    </div>

    <table class="data-table">
      <thead>
        <tr>
          <th>Provider</th>
          <th>Runtime</th>
          <th>Chat Adapter Status</th>
          <th>Chat Action</th>
        </tr>
      </thead>
      <tbody>
        {#each remoteProviders as provider (provider.id)}
          <tr>
            <td>
              <div class="model-name">{provider.name}</div>
              {#if provider.reason}
                <div class="model-reason">{provider.reason}</div>
              {/if}
            </td>
            <td class="mono">
              <span class="badge">{provider.runtime}</span>
              {#if provider.model}
                <span class="tag-text">{provider.model}</span>
              {/if}
            </td>
            <td>
              {#if provider.available}
                <span class="badge badge-codex">Available · External</span>
              {:else}
                <span class="badge badge-warn">Manual / Unavailable</span>
              {/if}
            </td>
            <td>
              <button
                type="button"
                class="btn btn-xs"
                data-testid="model-add-{provider.id}"
                onclick={() => addToActiveChat(provider.id)}
                disabled={!store.activeChat || isInActiveChat(provider.id)}
              >
                {isInActiveChat(provider.id) ? 'In Active Chat' : 'Add to Chat'}
              </button>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
</section>

<style>
  .models-view {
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

  .eyebrow {
    margin: 0 0 3px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--accent-fg);
  }

  h2 {
    margin: 0;
    font-size: 12.5px;
    font-weight: 600;
  }

  .subtitle {
    margin: 0;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .status-banner {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 9px 12px;
    border-radius: var(--radius-sm);
    font-size: 12px;
  }

  .banner-warn {
    background: var(--warn-bg);
    border: 1px solid var(--warn-border);
    color: var(--warn-fg);
  }

  .banner-ok {
    background: var(--gemini-bg);
    border: 1px solid var(--gemini-border);
    color: var(--gemini-fg);
  }

  .hint {
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .section-block {
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-surface);
    overflow: hidden;
  }

  .block-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 12px;
    background: var(--bg-elevated);
    border-bottom: 1px solid var(--border);
  }

  .search-input {
    height: 26px;
    width: 210px;
    padding: 0 8px;
    background: var(--bg-canvas);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    font-size: 12px;
  }

  .empty-box {
    padding: 18px 14px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    align-items: flex-start;
  }

  .empty-title {
    margin: 0;
    font-weight: 600;
    font-size: 12.5px;
  }

  .empty-copy {
    margin: 0;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .data-table {
    width: 100%;
    border-collapse: collapse;
    font-size: 12.5px;
  }

  .data-table th {
    text-align: left;
    padding: 7px 12px;
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
    border-bottom: 1px solid var(--border);
  }

  .data-table td {
    padding: 9px 12px;
    border-bottom: 1px solid var(--border);
    vertical-align: middle;
  }

  .data-table tr:last-child td {
    border-bottom: none;
  }

  .model-name {
    font-weight: 600;
  }

  .model-reason {
    font-size: 11.5px;
    color: var(--warn-fg);
    margin-top: 2px;
  }

  .tag-text {
    margin-left: 6px;
    font-size: 11.5px;
    color: var(--text-secondary);
  }
</style>
