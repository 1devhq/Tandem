<script lang="ts">
  import { formatTimestamp } from '../lib/format';
  import { hasEmbeddedNewlines, type TandemStore } from '../lib/store.svelte';
  import { AGENT_META } from '../lib/types';

  let { store }: { store: TandemStore } = $props();

  const preview = $derived(store.handoffPreview);
  const validation = $derived(store.handoffPreviewValidation);
  const containsNewlines = $derived(
    preview ? hasEmbeddedNewlines(preview.message.body) : false
  );
</script>

{#if preview}
  <div
    class="backdrop"
    role="presentation"
    onclick={(e) => {
      if (e.target === e.currentTarget && !store.handoffSending) {
        store.cancelHandoffPreview();
      }
    }}
  >
    <div
      class="dialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby="handoff-preview-title"
      data-testid="handoff-delivery-modal"
    >
      <div class="dialog-header">
        <h2 id="handoff-preview-title">Review Handoff Input</h2>
        <button
          type="button"
          class="btn btn-ghost btn-xs"
          onclick={() => store.cancelHandoffPreview()}
          disabled={store.handoffSending}
        >
          Cancel <span class="kbd">Esc</span>
        </button>
      </div>

      <div class="dialog-body">
        <dl class="target-grid">
          <div class="target-row">
            <dt>{preview.sourceLabel ? 'Source' : 'Saved Handoff'}</dt>
            <dd class="mono">
              {#if preview.sourceLabel}
                {preview.sourceLabel}
              {:else}
                #{preview.message.id} · {AGENT_META[preview.message.sender].label} →
                {AGENT_META[preview.message.recipient].label}
                ({formatTimestamp(preview.message.createdAt, store.timestampFormat)})
              {/if}
            </dd>
          </div>
          <div class="target-row">
            <dt>Target Session</dt>
            <dd class="mono">
              {AGENT_META[preview.targetAgent].label}
              {#if preview.targetSessionId}
                · {preview.targetSessionId}
              {:else}
                · No active session
              {/if}
            </dd>
          </div>
          <div class="target-row">
            <dt>Project</dt>
            <dd class="mono">{preview.targetWorkspace ?? 'Not selected'}</dd>
          </div>
        </dl>

        <div class="exact-label">
          <span>Exact text to write to session stdin</span>
          <span class="mono">{preview.message.body.length} chars · Enter NOT auto-sent</span>
        </div>
        <pre class="preview-body" data-testid="handoff-preview-body">{preview.message.body}</pre>

        <div class="honest-note">
          This writes the exact text above into the target terminal's input stream only. It does
          <strong>not</strong> press Enter, does <strong>not</strong> record a new SQLite handoff,
          and does <strong>not</strong> verify that the agent read or acted on the text.
        </div>

        {#if containsNewlines}
          <div class="honest-note" data-testid="handoff-newline-warning">
            <strong>Embedded newlines detected:</strong> Multi-line text may submit intermediate
            lines in interactive CLIs depending on terminal paste handling. Review carefully before
            writing.
          </div>
        {/if}

        {#if !validation.ok}
          <div class="alert alert-error" role="alert" data-testid="handoff-validation-error">
            <span>{validation.reason}</span>
          </div>
        {/if}

        {#if store.handoffDeliveryError}
          <div class="alert alert-error" role="alert" data-testid="handoff-delivery-error">
            <span>Write failed: {store.handoffDeliveryError}</span>
          </div>
        {/if}
      </div>

      <div class="dialog-footer">
        <button
          type="button"
          class="btn"
          data-testid="handoff-cancel-btn"
          onclick={() => store.cancelHandoffPreview()}
          disabled={store.handoffSending}
        >
          Cancel
        </button>
        <button
          type="button"
          class="btn btn-primary"
          data-testid="handoff-confirm-btn"
          onclick={() => store.confirmHandoffDelivery()}
          disabled={!validation.ok || store.handoffSending}
        >
          {store.handoffSending ? 'Writing…' : 'Write to Session Input'}
        </button>
      </div>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(6, 8, 11, 0.76);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 60;
    padding: 16px;
  }

  .dialog {
    width: 100%;
    max-width: 580px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .dialog-header,
  .dialog-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 10px 14px;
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
    max-height: 72vh;
    overflow-y: auto;
  }

  .target-grid {
    margin: 0;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-canvas);
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .target-row {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 12px;
    font-size: 12px;
  }

  dt {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  dd {
    margin: 0;
    color: var(--text-primary);
    text-align: right;
    word-break: break-all;
  }

  .exact-label {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .preview-body {
    margin: 0;
    padding: 10px 12px;
    max-height: 220px;
    overflow-y: auto;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    font-family: var(--font-mono);
    font-size: 12.5px;
    line-height: 1.5;
    white-space: pre-wrap;
    word-break: break-word;
  }

  .honest-note {
    padding: 8px 10px;
    border: 1px solid var(--warn-border);
    border-radius: var(--radius-sm);
    background: var(--warn-bg);
    color: var(--warn-fg);
    font-size: 11.5px;
    line-height: 1.45;
  }
</style>
