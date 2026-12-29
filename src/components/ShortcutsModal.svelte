<script lang="ts">
  let { open, onclose }: { open: boolean; onclose: () => void } = $props();

  const shortcuts = [
    { keys: 'Cmd/Ctrl + K', description: 'Open global command palette (views, chats, settings)' },
    { keys: 'Cmd/Ctrl + B', description: 'Toggle navigation sidebar visibility' },
    { keys: 'Enter / Shift + Enter', description: 'Send chat message / insert newline' },
    { keys: '@', description: 'Mention and add a participant in chat composer' },
    { keys: 'Cmd/Ctrl + Enter', description: 'Record M1 handoff from Handoffs composer' },
    { keys: 'Cmd/Ctrl + Shift + S', description: 'Swap handoff direction' },
    { keys: 'Cmd/Ctrl + R', description: 'Refresh history, providers, and CLI status' },
    { keys: '1 – 9', description: 'Switch workspace view (Chats, Tasks, Dev, Visuals, Terminals…)' },
    { keys: 'Alt + 1 / Alt + 2', description: 'Focus Codex or Gemini pane in Terminals view' },
    { keys: '/', description: 'Focus handoff filter input' },
    { keys: '?', description: 'Toggle keyboard shortcuts dialog' },
    { keys: 'Esc', description: 'Close modal or blur non-terminal input' },
  ];
</script>

{#if open}
  <div
    class="backdrop"
    role="presentation"
    onclick={(e) => {
      if (e.target === e.currentTarget) onclose();
    }}
  >
    <div
      class="dialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby="shortcuts-title"
    >
      <div class="dialog-header">
        <h2 id="shortcuts-title">Keyboard Shortcuts</h2>
        <button type="button" class="btn btn-ghost btn-xs" onclick={onclose}>
          Close <span class="kbd">Esc</span>
        </button>
      </div>
      <table class="shortcuts-table">
        <tbody>
          {#each shortcuts as item (item.keys)}
            <tr>
              <td class="keys-cell mono">{item.keys}</td>
              <td>{item.description}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(6, 8, 11, 0.72);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 50;
    padding: 16px;
  }

  .dialog {
    width: 100%;
    max-width: 440px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    overflow: hidden;
  }

  .dialog-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 10px 14px;
    border-bottom: 1px solid var(--border);
  }

  .dialog-header h2 {
    margin: 0;
    font-size: 13px;
    font-weight: 600;
  }

  .shortcuts-table {
    width: 100%;
    border-collapse: collapse;
  }

  .shortcuts-table td {
    padding: 8px 14px;
    border-bottom: 1px solid var(--border);
    font-size: 12px;
  }

  .shortcuts-table tr:last-child td {
    border-bottom: none;
  }

  .keys-cell {
    color: var(--accent);
    white-space: nowrap;
    width: 1%;
  }
</style>
