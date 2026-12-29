<script lang="ts">
  import type { TandemStore } from '../lib/store.svelte';
  import { SETTING_DEFINITIONS } from '../lib/settings';
  import type { WorkspaceView } from '../lib/types';

  let {
    open,
    store,
    onclose,
    onToggleSidebar,
    onToggleTheme,
    onSelectSetting,
  }: {
    open: boolean;
    store: TandemStore;
    onclose: () => void;
    onToggleSidebar: () => void;
    onToggleTheme: () => void;
    onSelectSetting: (query: string) => void;
  } = $props();

  interface PaletteItem {
    id: string;
    group: string;
    label: string;
    hint?: string;
    action: () => void;
  }

  let query = $state('');
  let activeIndex = $state(0);
  let inputEl = $state<HTMLInputElement | null>(null);

  const views: { id: WorkspaceView; label: string; key: string }[] = [
    { id: 'chats', label: 'Chats', key: '1' },
    { id: 'tasks', label: 'Task Board', key: '7' },
    { id: 'dev', label: 'Dev Tools', key: '8' },
    { id: 'visuals', label: 'Visuals (TVP)', key: '9' },
    { id: 'terminals', label: 'Terminals', key: '2' },
    { id: 'handoffs', label: 'Handoffs', key: '3' },
    { id: 'models', label: 'Local Models', key: '4' },
    { id: 'agents', label: 'Agents', key: '5' },
    { id: 'settings', label: 'Settings', key: '6' },
  ];

  const allItems = $derived.by<PaletteItem[]>(() => {
    const items: PaletteItem[] = [];

    for (const v of views) {
      items.push({
        id: `view:${v.id}`,
        group: 'Navigation',
        label: `Go to ${v.label}`,
        hint: v.key,
        action: () => {
          store.activeView = v.id;
        },
      });
    }

    items.push(
      {
        id: 'action:sidebar',
        group: 'Actions',
        label: 'Toggle Sidebar Visibility',
        hint: 'Cmd/Ctrl+B',
        action: onToggleSidebar,
      },
      {
        id: 'action:theme',
        group: 'Actions',
        label: 'Cycle Theme (Dark / Light / System)',
        hint: 'Appearance',
        action: onToggleTheme,
      },
      {
        id: 'action:density',
        group: 'Actions',
        label: `Switch Density to ${store.density === 'compact' ? 'Comfortable' : 'Compact'}`,
        hint: 'Appearance',
        action: () => {
          store.density = store.density === 'compact' ? 'comfortable' : 'compact';
        },
      },
      {
        id: 'action:refresh',
        group: 'Actions',
        label: 'Refresh History, Providers & CLI Status',
        hint: 'Cmd/Ctrl+R',
        action: () => {
          void store.refreshAll();
        },
      },
      {
        id: 'action:shortcuts',
        group: 'Actions',
        label: 'Show Keyboard Shortcuts',
        hint: '?',
        action: () => {
          store.shortcutsOpen = true;
        },
      }
    );

    const chats = store.chats ?? [];
    for (const chat of chats.slice(0, 12)) {
      items.push({
        id: `chat:${chat.id}`,
        group: 'Recent Chats',
        label: chat.title || 'Untitled chat',
        hint: 'Chat',
        action: () => {
          store.activeView = 'chats';
          if (typeof store.selectChat === 'function') {
            store.selectChat(chat.id);
          }
        },
      });
    }

    const q = query.trim().toLowerCase();
    if (q.length >= 2) {
      for (const s of SETTING_DEFINITIONS) {
        if (
          s.label.toLowerCase().includes(q) ||
          s.description.toLowerCase().includes(q) ||
          s.id.toLowerCase().includes(q)
        ) {
          items.push({
            id: `setting:${s.id}`,
            group: 'Settings',
            label: s.label,
            hint: s.category,
            action: () => {
              onSelectSetting(s.label);
            },
          });
        }
      }
    }

    return items;
  });

  const filteredItems = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return allItems.slice(0, 18);
    return allItems
      .filter(
        (item) =>
          item.label.toLowerCase().includes(q) ||
          item.group.toLowerCase().includes(q) ||
          (item.hint ?? '').toLowerCase().includes(q)
      )
      .slice(0, 24);
  });

  $effect(() => {
    if (open) {
      query = '';
      activeIndex = 0;
      queueMicrotask(() => inputEl?.focus());
    }
  });

  $effect(() => {
    if (activeIndex >= filteredItems.length) {
      activeIndex = Math.max(0, filteredItems.length - 1);
    }
  });

  function runItem(item: PaletteItem | undefined): void {
    if (!item) return;
    onclose();
    item.action();
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      if (filteredItems.length > 0) {
        activeIndex = (activeIndex + 1) % filteredItems.length;
      }
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      if (filteredItems.length > 0) {
        activeIndex = (activeIndex - 1 + filteredItems.length) % filteredItems.length;
      }
    } else if (event.key === 'Enter') {
      event.preventDefault();
      runItem(filteredItems[activeIndex]);
    } else if (event.key === 'Escape') {
      event.preventDefault();
      onclose();
    }
  }
</script>

{#if open}
  <div
    class="palette-backdrop"
    role="presentation"
    onclick={(e) => {
      if (e.target === e.currentTarget) onclose();
    }}
  >
    <div
      class="palette-dialog"
      role="dialog"
      aria-modal="true"
      aria-label="Command palette"
      data-testid="command-palette"
    >
      <div class="palette-input-row">
        <span class="palette-icon" aria-hidden="true">⌘</span>
        <input
          bind:this={inputEl}
          bind:value={query}
          type="text"
          class="palette-input"
          placeholder="Search views, recent chats, actions, or 112 settings…"
          aria-label="Search commands"
          onkeydown={handleKeydown}
        />
        <button type="button" class="btn btn-ghost btn-xs" onclick={onclose}>Esc</button>
      </div>

      <div class="palette-list" role="listbox" aria-label="Command results">
        {#if filteredItems.length === 0}
          <div class="palette-empty">No matching commands for “{query}”.</div>
        {:else}
          {#each filteredItems as item, idx (item.id)}
            <button
              type="button"
              role="option"
              aria-selected={idx === activeIndex}
              class={['palette-item', { active: idx === activeIndex }]}
              onmouseenter={() => (activeIndex = idx)}
              onclick={() => runItem(item)}
            >
              <span class="palette-item-left">
                <span class="palette-group">{item.group}</span>
                <span class="palette-label">{item.label}</span>
              </span>
              {#if item.hint}
                <span class="kbd">{item.hint}</span>
              {/if}
            </button>
          {/each}
        {/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .palette-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(8, 8, 12, 0.56);
    backdrop-filter: blur(8px);
    -webkit-backdrop-filter: blur(8px);
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding-top: 12vh;
    z-index: 80;
    animation: fadeIn 140ms var(--ease-out);
  }

  .palette-dialog {
    width: min(560px, calc(100vw - 32px));
    background: var(--bg-popover);
    backdrop-filter: blur(18px);
    -webkit-backdrop-filter: blur(18px);
    border: 1px solid var(--border-strong);
    border-radius: 16px;
    box-shadow: var(--shadow-lg);
    overflow: hidden;
    display: flex;
    flex-direction: column;
    animation: riseIn 180ms var(--ease-ui);
  }

  .palette-input-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 14px;
    border-bottom: 1px solid var(--border);
  }

  .palette-icon {
    color: var(--accent);
    font-size: 14px;
    font-weight: 600;
  }

  .palette-input {
    flex: 1;
    border: none;
    background: transparent;
    font-size: 13.5px;
    color: var(--text-primary);
    outline: none;
  }

  .palette-input::placeholder {
    color: var(--text-muted);
  }

  .palette-list {
    max-height: 360px;
    overflow-y: auto;
    padding: 6px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .palette-item {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 10px;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-primary);
    text-align: left;
  }

  .palette-item.active {
    background: var(--accent-bg);
    color: var(--accent-fg);
  }

  .palette-item-left {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .palette-group {
    font-size: 10.5px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
    min-width: 78px;
    flex-shrink: 0;
  }

  .palette-label {
    font-size: 12.5px;
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .palette-empty {
    padding: 20px;
    text-align: center;
    font-size: 12px;
    color: var(--text-muted);
  }
</style>
