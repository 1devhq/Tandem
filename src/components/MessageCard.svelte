<script lang="ts">
  import MarkdownBody from './MarkdownBody.svelte';
  import TurnTracePanel from './TurnTracePanel.svelte';
  import { formatTimestamp } from '../lib/format';
  import type { TandemStore } from '../lib/store.svelte';
  import type { Agent, Chat, LiveTurnStream, Turn, TurnActivity } from '../lib/types';

  let {
    store,
    chat,
    turn,
    live,
    isPending,
    displayModel,
    displayThinking,
    displayActivities,
    displayBody,
    hasLiveProgress,
    otherTargets,
    bookmarked,
    highlighted,
    selected,
    selectMode,
    copiedTurnId,
    onToggleSelect,
    onJumpToTurn,
    onCopyBody,
    onCopyPlain,
    onFocusComposer,
    onHandoff,
  }: {
    store: TandemStore;
    chat: Chat;
    turn: Turn;
    live: LiveTurnStream | null | undefined;
    isPending: boolean;
    displayModel: string | null;
    displayThinking: string;
    displayActivities: TurnActivity[];
    displayBody: string;
    hasLiveProgress: boolean;
    otherTargets: string[];
    bookmarked: boolean;
    highlighted: boolean;
    selected: boolean;
    selectMode: boolean;
    copiedTurnId: string | null;
    onToggleSelect: (turnId: string) => void;
    onJumpToTurn: (turnId: string) => void;
    onCopyBody: (turn: Turn) => void;
    onCopyPlain: (turn: Turn) => void;
    onFocusComposer: () => void;
    onHandoff: (chatId: string, turn: Turn, target: Agent) => void;
  } = $props();

  const parentTurn = $derived(
    turn.parentId ? chat.messages.find((m) => m.id === turn.parentId) ?? null : null
  );

  const isUser = $derived(turn.author === 'user');
  const isLocal = $derived(!isUser && store.isParticipantLocal(turn.author));

  function authorTone(author: string): string {
    if (author === 'codex') return 'codex';
    if (author === 'gemini') return 'gemini';
    if (author === 'claude') return 'claude';
    if (author === 'user') return 'user';
    if (store.isParticipantLocal(author)) return 'local';
    return 'other';
  }

  function avatarInitials(author: string): string {
    if (author === 'codex') return 'Cx';
    if (author === 'gemini') return 'Gm';
    if (author === 'claude') return 'Cl';
    if (author === 'user') return 'You';
    const label = store.getParticipantLabel(author);
    return label.slice(0, 2);
  }

  function formatUsageTag(t: Turn): string | null {
    const u = t.usage;
    if (!u || u.totalTokens === 0) return null;
    const est = u.estimated ? '~' : '';
    const parts = [`${est}${u.totalTokens.toLocaleString()} tok`];
    if (u.cachedTokens > 0) parts.push(`${u.cachedTokens.toLocaleString()} cached`);
    if (u.resumed) parts.push(u.deltaMessages > 0 ? `+${u.deltaMessages}Δ` : 'resumed');
    return parts.join(' · ');
  }

  const tone = $derived(authorTone(turn.author));
  const usageTag = $derived(formatUsageTag(turn));
</script>

<li
  class={[
    'turn',
    `tone-${tone}`,
    {
      'turn-user': isUser,
      'turn-highlighted': highlighted,
      'turn-selected': selected,
      'turn-streaming': isPending,
    },
  ]}
  data-testid="turn-{turn.id}"
>
  {#if !isUser}
    <div class={['avatar', `avatar-${tone}`]} aria-hidden="true">
      <span>{avatarInitials(turn.author)}</span>
      {#if isPending}
        <span class="avatar-ring"></span>
      {/if}
    </div>
  {/if}

  <div class="turn-content">
    <div class="turn-head">
      <div class="turn-head-left">
        {#if selectMode || selected}
          <input
            type="checkbox"
            class="turn-select-box"
            aria-label="Select message"
            checked={selected}
            onchange={() => onToggleSelect(turn.id)}
          />
        {/if}

        <span class={['author-name', `author-${tone}`]}>
          {store.getParticipantLabel(turn.author)}
        </span>

        {#if displayModel}
          <span class="meta-chip mono">{displayModel}</span>
        {/if}

        {#if turn.requestedChoice?.effort}
          <span class="meta-chip mono" title="Requested reasoning effort">
            {turn.requestedChoice.effort}
          </span>
        {/if}

        {#if isLocal}
          <span class="meta-chip meta-local mono">local</span>
        {/if}

        {#if turn.developer}
          <span class="meta-chip meta-warn">Developer</span>
        {:else if turn.inspect}
          <span class="meta-chip">Inspect</span>
        {/if}

        <span
          class={[
            'status-dot-label mono',
            {
              'is-live': isPending,
              'is-err': turn.status === 'failed',
            },
          ]}
          data-testid="turn-status-{turn.id}"
        >
          {isPending && displayBody.length > 0 ? 'streaming' : turn.status}
        </span>

        {#if turn.targets.length > 0}
          <span class="meta-muted mono">
            → {turn.targets.map((t) => store.getParticipantLabel(t)).join(', ')}
          </span>
        {/if}
      </div>

      <div class="turn-head-right">
        {#if usageTag}
          <span
            class="meta-muted mono usage-stat"
            data-testid="turn-usage-{turn.id}"
            title={turn.usage ? `Input: ${turn.usage.inputTokens}, Output: ${turn.usage.outputTokens}, Cached: ${turn.usage.cachedTokens}` : undefined}
          >
            {usageTag}
          </span>
        {/if}
        <time class="meta-muted mono time-tag" datetime={turn.createdAt} title={turn.createdAt}>
          {formatTimestamp(turn.createdAt, store.timestampFormat)}
        </time>
        <button
          type="button"
          class={['save-btn', { bookmarked }]}
          data-testid="turn-bookmark-{turn.id}"
          onclick={() => store.toggleBookmark(chat.id, turn.id)}
          title={bookmarked ? 'Remove bookmark' : 'Bookmark message'}
        >
          {bookmarked ? '★ Saved' : '☆ Save'}
        </button>
      </div>
    </div>

    {#if parentTurn && turn.parentId}
      <button
        type="button"
        class="quote-ref"
        onclick={() => turn.parentId && onJumpToTurn(turn.parentId)}
      >
        <span class="quote-author">
          Replying to {store.getParticipantLabel(parentTurn.author)}
        </span>
        <span class="quote-snippet">{parentTurn.body.slice(0, 100)}</span>
      </button>
    {/if}

    {#if turn.error || live?.error}
      <div class="alert alert-error turn-err" role="alert">
        <span>{turn.error ?? live?.error}</span>
      </div>
    {/if}

    {#if displayThinking.trim().length > 0 || displayActivities.length > 0}
      <div class="trace-wrap">
        <TurnTracePanel
          turnId={turn.id}
          thinking={displayThinking}
          activities={displayActivities}
          active={isPending}
          startedAt={live?.startedAt ?? turn.createdAt}
          finishedAt={live?.finishedAt ?? null}
        />
      </div>
    {/if}

    {#if displayBody}
      <div class={['turn-body', { 'user-bubble': isUser }]} data-testid="turn-body-{turn.id}">
        <MarkdownBody text={displayBody} />
        {#if isPending}
          <span class="stream-cursor" aria-label="Streaming response"></span>
        {/if}
      </div>
    {:else if isPending && !hasLiveProgress}
      <div class="turn-pending">
        <span class="typing-dots" aria-hidden="true"><span></span><span></span><span></span></span>
        <span class="mono">{turn.status === 'queued' ? 'Queued for execution…' : 'Generating reply…'}</span>
      </div>
    {/if}

    <!-- Hover-revealed compact contextual action pill -->
    <div class="turn-actions" role="toolbar" aria-label="Message actions">
      {#if turn.status === 'done' && !isUser}
        <button
          type="button"
          class="action-pill"
          data-testid="turn-reply-{turn.id}"
          onclick={() => {
            store.prepareReplyToTurn(chat.id, turn);
            onFocusComposer();
          }}
        >
          Reply to {store.getParticipantLabel(turn.author)}
        </button>
      {/if}

      {#if turn.status === 'done'}
        {#each otherTargets.slice(0, 3) as otherId (otherId)}
          <button
            type="button"
            class="action-pill"
            data-testid="turn-ask-{turn.id}-{otherId}"
            onclick={() => {
              store.prepareAskAboutTurn(chat.id, turn, otherId);
              onFocusComposer();
            }}
          >
            Ask {store.getParticipantLabel(otherId)} about this
          </button>
        {/each}
      {/if}

      {#if turn.requestId && (turn.status === 'queued' || turn.status === 'generating')}
        <button
          type="button"
          class="action-pill action-danger"
          data-testid="turn-cancel-{turn.id}"
          onclick={() => turn.requestId && store.cancelChatRequest(chat.id, turn.requestId)}
        >
          Cancel
        </button>
      {/if}

      {#if (turn.developer || turn.inspect) && (turn.status === 'failed' || turn.status === 'cancelled')}
        <span class="meta-muted mono retry-hint">Review edits; send a new turn to retry.</span>
      {:else if turn.requestId && (turn.status === 'failed' || turn.status === 'cancelled')}
        <button
          type="button"
          class="action-pill action-accent"
          data-testid="turn-retry-{turn.id}"
          onclick={() => store.requestRetryTurn(chat.id, turn)}
        >
          Retry {store.getParticipantLabel(turn.author)}
        </button>
      {/if}

      <button
        type="button"
        class="action-pill"
        data-testid="turn-branch-{turn.id}"
        onclick={() => store.branchFromMessage(chat.id, turn.id)}
      >
        Branch
      </button>

      {#if isUser}
        <button
          type="button"
          class="action-pill"
          onclick={() => store.editAndResendAsBranch(chat.id, turn)}
        >
          Edit
        </button>
      {/if}

      {#if turn.body}
        {#if !chat.localOnly}
          <button
            type="button"
            class="action-pill"
            data-testid="turn-handoff-{turn.id}"
            onclick={() => onHandoff(chat.id, turn, 'codex')}
            title="Review and write this turn text to Codex CLI terminal"
          >
            → Codex PTY
          </button>
          <button
            type="button"
            class="action-pill"
            data-testid="turn-handoff-gemini-{turn.id}"
            onclick={() => onHandoff(chat.id, turn, 'gemini')}
            title="Review and write this turn text to Antigravity CLI terminal"
          >
            → Antigravity PTY
          </button>
        {/if}
        <button
          type="button"
          class="action-pill"
          onclick={() => onCopyBody(turn)}
        >
          {copiedTurnId === turn.id ? 'Copied' : 'Copy'}
        </button>
        <button
          type="button"
          class="action-pill"
          onclick={() => onCopyPlain(turn)}
          title="Copy plain text without Markdown"
        >
          Plain
        </button>
      {/if}
    </div>
  </div>
</li>

<style>
  .turn {
    position: relative;
    display: flex;
    gap: 12px;
    padding: 12px 14px;
    border-radius: var(--radius-lg);
    transition: background-color var(--dur-fast) var(--ease-ui);
    animation: fadeIn 160ms var(--ease-out);
  }

  .turn:hover {
    background: var(--bg-subtle);
  }

  .turn-user {
    justify-content: flex-end;
    padding-left: 48px;
  }

  .turn-user .turn-content {
    align-items: flex-end;
    max-width: min(680px, 88%);
  }

  .turn-user .turn-head {
    justify-content: flex-end;
  }

  .turn-highlighted {
    background: var(--accent-bg) !important;
    box-shadow: inset 0 0 0 1px var(--accent-border);
  }

  .turn-selected {
    background: color-mix(in srgb, var(--accent-bg) 55%, transparent);
    box-shadow: inset 2px 0 0 var(--accent);
  }

  .turn-select-box {
    accent-color: var(--accent);
    cursor: pointer;
  }

  /* Agent Avatar */
  .avatar {
    position: relative;
    width: 30px;
    height: 30px;
    border-radius: 10px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: 11px;
    font-weight: 700;
    letter-spacing: -0.02em;
    flex-shrink: 0;
    margin-top: 2px;
  }

  .avatar-codex {
    background: var(--codex-bg);
    color: var(--codex-fg);
    box-shadow: inset 0 0 0 1px var(--codex-border);
  }
  .avatar-gemini {
    background: var(--gemini-bg);
    color: var(--gemini-fg);
    box-shadow: inset 0 0 0 1px var(--gemini-border);
  }
  .avatar-claude {
    background: var(--claude-bg);
    color: var(--claude-fg);
    box-shadow: inset 0 0 0 1px var(--claude-border);
  }
  .avatar-local {
    background: var(--local-bg);
    color: var(--local-fg);
    box-shadow: inset 0 0 0 1px var(--local-border);
  }
  .avatar-other {
    background: var(--bg-elevated);
    color: var(--text-secondary);
    box-shadow: inset 0 0 0 1px var(--border-strong);
  }

  .avatar-ring {
    position: absolute;
    inset: -3px;
    border-radius: 12px;
    border: 1.5px solid currentColor;
    opacity: 0.5;
    animation: pulseSoft 1.2s ease-in-out infinite;
  }

  .turn-content {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .turn-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .turn-head-left,
  .turn-head-right {
    display: flex;
    align-items: center;
    gap: 7px;
    flex-wrap: wrap;
  }

  .author-name {
    font-size: 13px;
    font-weight: 650;
    letter-spacing: -0.015em;
    color: var(--text-primary);
  }

  .author-codex { color: var(--codex-fg); }
  .author-gemini { color: var(--gemini-fg); }
  .author-claude { color: var(--claude-fg); }
  .author-local { color: var(--local-fg); }

  .meta-chip {
    font-size: 10.5px;
    padding: 1px 6px;
    border-radius: var(--radius-pill);
    background: var(--bg-subtle);
    color: var(--text-secondary);
  }

  .meta-local {
    background: var(--local-bg);
    color: var(--local-fg);
  }

  .meta-warn {
    background: var(--warn-bg);
    color: var(--warn-fg);
  }

  .status-dot-label {
    font-size: 10.5px;
    color: var(--text-muted);
    text-transform: lowercase;
  }

  .status-dot-label.is-live {
    color: var(--accent-fg);
  }

  .status-dot-label.is-err {
    color: var(--err-fg);
  }

  .meta-muted,
  .time-tag {
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .save-btn {
    border: none;
    background: transparent;
    color: var(--text-muted);
    font-size: 11px;
    padding: 2px 6px;
    border-radius: var(--radius-sm);
    opacity: 0.7;
    transition: opacity var(--dur-fast) var(--ease-ui), color var(--dur-fast) var(--ease-ui);
  }

  .turn:hover .save-btn,
  .save-btn.bookmarked {
    opacity: 1;
  }

  .save-btn.bookmarked {
    color: var(--warn-fg);
  }

  .quote-ref {
    display: flex;
    align-items: center;
    gap: 8px;
    max-width: 100%;
    text-align: left;
    padding: 5px 10px;
    border: none;
    border-left: 2px solid var(--accent-border);
    border-radius: 0 var(--radius-sm) var(--radius-sm) 0;
    background: var(--bg-subtle);
    color: var(--text-secondary);
    font-size: 11.5px;
    cursor: pointer;
  }

  .quote-author {
    font-weight: 600;
    white-space: nowrap;
    color: var(--text-primary);
  }

  .quote-snippet {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-muted);
  }

  .turn-err {
    margin: 2px 0;
  }

  .trace-wrap {
    margin: 2px 0;
  }

  .turn-body {
    font-size: 13.75px;
    line-height: 1.6;
    color: var(--text-primary);
    overflow-wrap: break-word;
  }

  .turn-body.user-bubble {
    padding: 10px 15px;
    border-radius: 16px 16px 4px 16px;
    background: var(--bg-elevated);
    box-shadow: var(--shadow-xs), inset 0 0 0 1px var(--border);
  }

  .stream-cursor {
    display: inline-block;
    width: 6px;
    height: 15px;
    margin-left: 3px;
    vertical-align: text-bottom;
    border-radius: 2px;
    background: var(--accent);
    animation: pulseSoft 0.75s ease-in-out infinite;
  }

  .turn-pending {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    color: var(--text-muted);
    padding: 4px 0;
  }

  .typing-dots {
    display: inline-flex;
    gap: 3px;
  }
  .typing-dots span {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--accent);
    animation: pulseSoft 1.2s ease-in-out infinite;
  }
  .typing-dots span:nth-child(2) { animation-delay: 0.2s; }
  .typing-dots span:nth-child(3) { animation-delay: 0.4s; }

  /* Subtle floating action strip — revealed on hover/focus or while pending/failed */
  .turn-actions {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-wrap: wrap;
    margin-top: 2px;
    opacity: 0.08;
    transition: opacity var(--dur-fast) var(--ease-ui);
  }

  .turn:hover .turn-actions,
  .turn:focus-within .turn-actions,
  .turn-streaming .turn-actions,
  .turn-selected .turn-actions {
    opacity: 1;
  }

  .action-pill {
    height: 22px;
    padding: 0 8px;
    border: 1px solid transparent;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--text-muted);
    font-size: 11px;
    font-weight: 500;
    transition:
      background-color var(--dur-fast) var(--ease-ui),
      color var(--dur-fast) var(--ease-ui),
      border-color var(--dur-fast) var(--ease-ui);
  }

  .action-pill:hover {
    background: var(--bg-active);
    color: var(--text-primary);
    border-color: var(--border);
  }

  .action-accent {
    background: var(--accent-bg);
    color: var(--accent-fg);
    border-color: var(--accent-border);
  }

  .action-danger {
    background: var(--err-bg);
    color: var(--err-fg);
  }

  .retry-hint {
    font-size: 11px;
    padding: 0 4px;
  }

  @media (max-width: 720px) {
    .turn-user {
      padding-left: 14px;
    }
    .turn-actions {
      opacity: 1;
    }
  }
</style>
