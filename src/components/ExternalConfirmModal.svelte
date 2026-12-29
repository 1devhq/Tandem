<script lang="ts">
  import type { TandemStore } from '../lib/store.svelte';

  let { store }: { store: TandemStore } = $props();
  const pending = $derived(store.pendingExternalConfirm);
</script>

{#if pending}
  <div
    class="backdrop"
    role="presentation"
    onclick={(e) => {
      if (e.target === e.currentTarget) store.cancelExternalAction();
    }}
  >
    <div
      class="dialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby="ext-confirm-title"
      data-testid="chat-external-confirm-modal"
    >
      <div class="dialog-header">
        <h2 id="ext-confirm-title">
          {#if pending.kind === 'disable-local-only'}
            Allow External Providers in Local-Only Chat?
          {:else if pending.kind === 'retry'}
            Confirm External Retry
          {:else if pending.kind === 'send' && pending.collaboration?.developer}
            Approve Developer Round
          {:else if pending.kind === 'send' && pending.collaboration?.inspect}
            Approve Project Inspection
          {:else}
            Confirm Sending to External Provider
          {/if}
        </h2>
        <button
          type="button"
          class="btn btn-ghost btn-xs"
          onclick={() => store.cancelExternalAction()}
        >
          Cancel <span class="kbd">Esc</span>
        </button>
      </div>

      <div class="dialog-body">
        {#if pending.kind === 'disable-local-only'}
          <p class="copy">
            This conversation already contains messages recorded in <strong>Local-only</strong>
            mode. Turning Local-only off permits future messages and bounded thread context to be
            sent to non-local CLI providers (such as Codex or Gemini).
          </p>
        {:else}
          <p class="copy">
            This action will send your prompt and bounded project/conversation context to the
            following non-local CLI provider(s) via a one-shot CLI call using your existing local
            login (does not reuse live interactive terminals):
          </p>
          <div class="target-pills">
            {#each pending.externalNames as name (name)}
              <span class="badge badge-warn">{name} · external</span>
            {/each}
          </div>
          {#if pending.kind === 'send'}
            {#each Object.entries(pending.collaboration?.modelChoices ?? {}) as [id, choice]}
              <div class="copy">{store.getParticipantLabel(id)}: <strong>{choice.model ?? 'Provider default'}</strong> · Thinking: <strong>{choice.effort ?? 'Provider default'}</strong></div>
            {/each}
            {#if pending.collaboration?.developer}
              <div class="developer-scope">
                <strong>Project workspace</strong>
                <div class="mono scope-path">{store.workspace}</div>
                <p class="copy">The selected CLI agents may edit project files and run sandbox-permitted builds, tests and Git commands. Accessible project contents may be sent to their providers. One writer at a time; consultations are read-only. Existing provider permissions still apply. Do not run simultaneous edits in external terminals.</p>
              </div>
            {/if}
            {#if pending.collaboration?.inspect}
              <div class="developer-scope">
                <strong>Read-only project workspace</strong>
                <div class="mono scope-path">{store.workspace}</div>
                <p class="copy">Selected agents may list and read scoped text files via Tandem. Contents can be sent to their providers. No project changes or shell commands are granted by inspection.</p>
              </div>
            {/if}
            <p class="copy">Tandem approval policy: <strong>{pending.collaboration?.approval === 'manual' ? 'Ask me' : pending.collaboration?.approval === 'all' ? 'Automatically approve permitted actions' : 'Automatically approve safe actions'}</strong>. Applies to Tandem tools and supported native approval requests. Codex Auto safe uses its native automatic reviewer. A manual Codex command approval may allow that specific command outside its usual sandbox; Auto approve permitted does not remove the sandbox. Claude headless approvals remain provider-limited.</p>
            {#if pending.collaboration?.maxPeerCalls}
              <p class="copy">This round permits up to {pending.collaboration.maxPeerCalls} extra agent-to-agent calls to the listed external providers and available local participants. Agents choose when to invoke, what context to send, and whether to delegate further. Each call may consume quota. Cancel any pending turn to stop the round.</p>
            {/if}
            {#if (pending.collaboration?.tvp ?? store.tvpEnabled) || (pending.collaboration?.browser ?? (!store.activeChat?.localOnly && store.browserEnabled))}
              <div class="target-pills">
                {#if pending.collaboration?.tvp ?? store.tvpEnabled}
                  <span class="badge badge-gemini">TVP Overlay Tools ON</span>
                {/if}
                {#if pending.collaboration?.browser ?? (!store.activeChat?.localOnly && store.browserEnabled)}
                  <span class="badge badge-codex">Isolated Tandem Chrome ON</span>
                {/if}
              </div>
            {/if}
            <pre class="snippet">{pending.body}</pre>
          {/if}
        {/if}
      </div>

      <div class="dialog-footer">
        <button
          type="button"
          class="btn"
          data-testid="chat-external-cancel-btn"
          onclick={() => store.cancelExternalAction()}
        >
          Cancel
        </button>
        <button
          type="button"
          class="btn btn-primary"
          data-testid="chat-external-confirm-btn"
          onclick={() => store.confirmExternalAction()}
        >
          {#if pending.kind === 'disable-local-only'}
            Disable Local-Only Mode
          {:else if pending.kind === 'retry'}
            Confirm External Retry
          {:else if pending.kind === 'send' && pending.collaboration?.developer}
            Approve Project Work & Send
          {:else if pending.kind === 'send' && pending.collaboration?.inspect}
            Approve Inspection & Send
          {:else}
            Confirm & Send
          {/if}
        </button>
      </div>
    </div>
  </div>
{/if}

<style>
  .developer-scope { border: 1px solid #9e7131; border-radius: 5px; background: #282013; padding: 9px; display:flex; flex-direction:column; gap:5px; }
  .scope-path { overflow-wrap: anywhere; font-size: 12px; }
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(6, 8, 11, 0.76);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 65;
    padding: 16px;
  }

  .dialog {
    width: 100%;
    max-width: 500px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    overflow: hidden;
  }

  .dialog-header,
  .dialog-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 10px 14px;
    gap: 10px;
  }

  .dialog-header {
    border-bottom: 1px solid var(--border);
  }

  .dialog-footer {
    border-top: 1px solid var(--border);
    justify-content: flex-end;
  }

  h2 {
    margin: 0;
    font-size: 13.5px;
    font-weight: 600;
  }

  .dialog-body {
    padding: 12px 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .copy {
    margin: 0;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .target-pills {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .snippet {
    margin: 0;
    padding: 8px 10px;
    max-height: 160px;
    overflow-y: auto;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    font-family: var(--font-mono);
    font-size: 12px;
    white-space: pre-wrap;
    word-break: break-word;
  }
</style>
