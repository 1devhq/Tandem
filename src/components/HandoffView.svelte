<script lang="ts">
  import { tick } from 'svelte';
  import { formatTimestamp } from '../lib/format';
  import { AGENT_META, type DirectionFilter, type Message } from '../lib/types';
  import type { TandemStore } from '../lib/store.svelte';

  let { store }: { store: TandemStore } = $props();

  let listEl = $state<HTMLDivElement | null>(null);
  let copiedId = $state<number | null>(null);

  const filterOptions: Array<{ id: DirectionFilter; label: string }> = [
    { id: 'all', label: 'All' },
    { id: 'codex-to-gemini', label: 'Codex → Gemini' },
    { id: 'gemini-to-codex', label: 'Gemini → Codex' },
  ];

  async function scrollToBottom(): Promise<void> {
    await tick();
    if (listEl) {
      listEl.scrollTop = listEl.scrollHeight;
    }
  }

  async function handleSubmit(event?: Event): Promise<void> {
    event?.preventDefault();
    const created = await store.recordHandoff();
    if (created) {
      await scrollToBottom();
    }
  }

  function handleComposerKeydown(event: KeyboardEvent): void {
    if ((event.metaKey || event.ctrlKey) && event.key === 'Enter') {
      event.preventDefault();
      void handleSubmit();
    }
  }

  async function copyBody(message: Message): Promise<void> {
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(message.body);
        copiedId = message.id;
        setTimeout(() => {
          if (copiedId === message.id) copiedId = null;
        }, 1500);
      }
    } catch {
      // Ignore clipboard failures in restricted environments.
    }
  }
</script>

<section class="handoff-view" data-density={store.density} aria-label="Agent handoff log">
  <div class="view-toolbar">
    <div class="toolbar-left">
      <span class="count-meta mono">
        {#if store.hasActiveFilter}
          {store.filteredMessages.length} / {store.messages.length}
        {:else}
          {store.messages.length} {store.messages.length === 1 ? 'record' : 'records'}
        {/if}
      </span>
    </div>

    <div class="toolbar-controls">
      <div class="segmented" role="group" aria-label="Filter by direction">
        {#each filterOptions as option (option.id)}
          <button
            type="button"
            class={['seg-btn', { active: store.directionFilter === option.id }]}
            aria-pressed={store.directionFilter === option.id}
            onclick={() => (store.directionFilter = option.id)}
          >
            {option.label}
          </button>
        {/each}
      </div>

      <label class="search-wrap">
        <span class="sr-only">Filter handoffs</span>
        <input
          id="handoff-filter-input"
          type="search"
          class="search-input"
          placeholder="Filter messages… (/)"
          bind:value={store.searchQuery}
        />
      </label>

      <button
        type="button"
        class="btn"
        onclick={() => store.refreshMessages()}
        disabled={store.loadingMessages}
      >
        {store.loadingMessages ? 'Loading…' : 'Refresh'}
      </button>
    </div>
  </div>

  {#if store.messagesError}
    <div class="banner-slot">
      <div class="alert alert-error" role="alert">
        <span>Failed to load handoffs: {store.messagesError}</span>
        <div class="alert-actions">
          <button type="button" class="btn btn-xs" onclick={() => store.refreshMessages()}>
            Retry
          </button>
          <button
            type="button"
            class="btn btn-ghost btn-xs"
            onclick={() => store.dismissError('messages')}
          >
            Dismiss
          </button>
        </div>
      </div>
    </div>
  {/if}

  <div class="message-stream" bind:this={listEl} aria-live="polite">
    {#if store.loadingMessages && store.messages.length === 0}
      <div class="empty-state">
        <p class="empty-title">Loading handoff history…</p>
        <p class="empty-copy">Querying persisted handoff records.</p>
      </div>
    {:else if store.messages.length === 0 && !store.messagesError}
      <div class="empty-state">
        <p class="empty-title">No handoffs recorded yet</p>
        <p class="empty-copy">
          Compose a handoff below to persist it to SQLite. Records remain visible across app
          restarts. Live CLI session delivery is not active in Milestone 1.
        </p>
      </div>
    {:else if store.filteredMessages.length === 0}
      <div class="empty-state">
        <p class="empty-title">No matching handoffs</p>
        <p class="empty-copy">Adjust the direction filter or search query to see recorded entries.</p>
        <button type="button" class="btn" onclick={() => store.clearFilters()}>
          Clear filters
        </button>
      </div>
    {:else}
      <ol class="message-list">
        {#each store.filteredMessages as msg (msg.id)}
          <li class={['message-row', { highlighted: store.lastRecordedId === msg.id }]}>
            <div class="message-meta">
              <div class="meta-left">
                <span class="msg-id mono">#{msg.id}</span>
                <span
                  class={[
                    'badge',
                    { 'badge-codex': msg.sender === 'codex', 'badge-gemini': msg.sender === 'gemini' },
                  ]}
                >
                  {AGENT_META[msg.sender].label}
                </span>
                <span class="arrow" aria-hidden="true">→</span>
                <span
                  class={[
                    'badge',
                    {
                      'badge-codex': msg.recipient === 'codex',
                      'badge-gemini': msg.recipient === 'gemini',
                    },
                  ]}
                >
                  {AGENT_META[msg.recipient].label}
                </span>
                <span class="record-tag mono" title="Persisted handoff record only; not delivered to a CLI session">
                  recorded
                </span>
              </div>

              <div class="meta-right">
                <time class="timestamp mono" datetime={msg.createdAt} title={msg.createdAt}>
                  {formatTimestamp(msg.createdAt, store.timestampFormat)}
                </time>
                <button
                  type="button"
                  class="btn btn-xs"
                  onclick={() => store.openHandoffPreview(msg)}
                  title="Review exact text and target session before writing to PTY input"
                >
                  Send to Session…
                </button>
                <button
                  type="button"
                  class="btn btn-ghost btn-xs copy-btn"
                  onclick={() => copyBody(msg)}
                >
                  {copiedId === msg.id ? 'Copied' : 'Copy'}
                </button>
              </div>
            </div>
            <pre class="message-body">{msg.body}</pre>
          </li>
        {/each}
      </ol>
    {/if}
  </div>

  <form class="composer" onsubmit={handleSubmit} aria-label="Record agent handoff">
    {#if store.sendError}
      <div class="alert alert-error composer-alert" role="alert">
        <span>Failed to record handoff: {store.sendError}</span>
        <button
          type="button"
          class="btn btn-ghost btn-xs"
          onclick={() => store.dismissError('send')}
        >
          Dismiss
        </button>
      </div>
    {/if}

    <div class="composer-bar">
      <div class="direction-controls">
        <span class="composer-label">Direction</span>
        <div class="segmented" role="group" aria-label="Handoff sender and recipient">
          <button
            type="button"
            class={['seg-btn', { active: store.sender === 'codex' }]}
            aria-pressed={store.sender === 'codex'}
            onclick={() => store.setSender('codex')}
            disabled={store.sending}
          >
            Codex → Gemini
          </button>
          <button
            type="button"
            class={['seg-btn', { active: store.sender === 'gemini' }]}
            aria-pressed={store.sender === 'gemini'}
            onclick={() => store.setSender('gemini')}
            disabled={store.sending}
          >
            Gemini → Codex
          </button>
        </div>
        <button
          type="button"
          class="btn btn-ghost btn-xs"
          onclick={() => store.swapDirection()}
          disabled={store.sending}
          title="Swap sender and recipient (Cmd/Ctrl+Shift+S)"
        >
          Swap
        </button>
      </div>

      <span class="handoff-disclaimer">
        Records handoff only · Does not deliver to CLI sessions
      </span>
    </div>

    <div class="composer-input-wrap">
      <label for="handoff-body" class="sr-only">Handoff message body</label>
      <textarea
        id="handoff-body"
        class="composer-textarea"
        rows="3"
        placeholder="Record handoff from {AGENT_META[store.sender].label} to {AGENT_META[store.recipient].label}…"
        bind:value={store.draft}
        onkeydown={handleComposerKeydown}
        disabled={store.sending}
      ></textarea>
    </div>

    <div class="composer-footer">
      <span class="composer-hint">
        <span class="kbd">⌘↵</span> or <span class="kbd">Ctrl+↵</span> to record
        {#if store.draft.length > 0}
          · <span class="mono">{store.draft.length} chars</span>
        {/if}
      </span>

      <button type="submit" class="btn btn-primary" disabled={!store.canSend}>
        {store.sending ? 'Recording…' : 'Record Handoff'}
      </button>
    </div>
  </form>
</section>

<style>
  .handoff-view {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
  }

  .view-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 10px;
    padding: 8px 14px;
    background: var(--bg-surface);
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
  }

  .toolbar-left,
  .toolbar-controls {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .count-meta {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .segmented {
    display: inline-flex;
    background: var(--bg-subtle);
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    padding: 2px;
    gap: 2px;
  }

  .seg-btn {
    border: none;
    background: transparent;
    color: var(--text-muted);
    font-size: 11.5px;
    font-weight: 500;
    padding: 3px 10px;
    border-radius: var(--radius-pill);
    transition: background-color var(--dur-fast) var(--ease-ui), color var(--dur-fast) var(--ease-ui);
  }

  .seg-btn:hover:not(:disabled) {
    color: var(--text-primary);
  }

  .seg-btn.active {
    background: var(--bg-active);
    color: var(--text-primary);
  }

  .search-input {
    height: 28px;
    width: 190px;
    padding: 0 10px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    font-size: 12px;
    color: var(--text-primary);
    transition: border-color var(--dur-fast) var(--ease-ui);
  }

  .search-input:focus {
    outline: none;
    border-color: var(--border-focus);
  }

  .search-input::placeholder {
    color: var(--text-muted);
  }

  .banner-slot {
    padding: 8px 14px 0;
    flex-shrink: 0;
  }

  .message-stream {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 10px 14px;
  }

  .empty-state {
    max-width: 460px;
    margin: 48px auto;
    padding: 18px 20px;
    border: 1px dashed var(--border-strong);
    border-radius: var(--radius-md);
    background: var(--bg-surface);
  }

  .empty-title {
    margin: 0 0 6px;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .empty-copy {
    margin: 0 0 12px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .empty-state p:last-child {
    margin-bottom: 0;
  }

  .message-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .handoff-view[data-density='comfortable'] .message-list {
    gap: 10px;
  }

  .message-row {
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-surface);
    padding: 8px 10px;
  }

  .handoff-view[data-density='comfortable'] .message-row {
    padding: 11px 14px;
  }

  .message-row.highlighted {
    border-color: var(--accent-border);
  }

  .message-meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
    margin-bottom: 6px;
  }

  .meta-left,
  .meta-right {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .msg-id {
    font-size: 11.5px;
    color: var(--text-muted);
    min-width: 28px;
  }

  .arrow {
    color: var(--text-muted);
    font-size: 11px;
  }

  .record-tag {
    font-size: 10.5px;
    color: var(--text-muted);
    padding: 0 5px;
    border: 1px solid var(--border);
    border-radius: 3px;
  }

  .timestamp {
    font-size: 11px;
    color: var(--text-muted);
  }

  .message-body {
    margin: 0;
    font-family: var(--font-mono);
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--text-primary);
    white-space: pre-wrap;
    word-break: break-word;
  }

  .composer {
    flex-shrink: 0;
    padding: 10px 14px 12px;
    background: var(--bg-surface);
    border-top: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .composer-alert {
    margin-bottom: 2px;
  }

  .composer-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .direction-controls {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .composer-label {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .handoff-disclaimer {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .composer-textarea {
    width: 100%;
    min-height: 68px;
    max-height: 220px;
    resize: vertical;
    padding: 8px 10px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    background: var(--bg-canvas);
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-size: 12.5px;
    line-height: 1.45;
  }

  .composer-textarea::placeholder {
    color: var(--text-muted);
  }

  .composer-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .composer-hint {
    font-size: 11.5px;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
</style>
