<script lang="ts">
  import {
    SETTING_CATEGORIES,
    SETTING_DEFINITIONS,
    exportSettingsJson,
    getDefaultSettings,
    importSettingsJson,
    searchSettings,
    type SettingCategoryId,
    type SettingDefinition,
    type SettingsValues,
  } from '../lib/settings';
  import type { TandemStore } from '../lib/store.svelte';
  import SystemHealthPanel from './SystemHealthPanel.svelte';

  let {
    store,
    settings,
    initialQuery = '',
    onUpdateSetting,
    onReplaceSettings,
  }: {
    store: TandemStore;
    settings: SettingsValues;
    initialQuery?: string;
    onUpdateSetting: (id: string, value: boolean | string | number) => void;
    onReplaceSettings: (values: SettingsValues) => void;
  } = $props();

  let searchQuery = $state('');
  let activeCategory = $state<SettingCategoryId | 'all'>('all');
  let statusMessage = $state<string | null>(null);
  let errorMessage = $state<string | null>(null);
  let importInputEl = $state<HTMLInputElement | null>(null);

  const categoryCounts = $derived(
    SETTING_CATEGORIES.map((cat) => ({
      ...cat,
      count: SETTING_DEFINITIONS.filter((s) => s.category === cat.id).length,
    }))
  );

  $effect(() => {
    if (initialQuery) {
      searchQuery = initialQuery;
      activeCategory = 'all';
    }
  });

  const defaults = getDefaultSettings();

  const filteredSettings = $derived(searchSettings(searchQuery, activeCategory));

  const modifiedCount = $derived(
    SETTING_DEFINITIONS.reduce(
      (count, def) => (settings[def.id] !== defaults[def.id] ? count + 1 : count),
      0
    )
  );

  const groupedSettings = $derived.by(() => {
    const groups: { id: SettingCategoryId; label: string; description: string; items: SettingDefinition[] }[] = [];
    for (const cat of SETTING_CATEGORIES) {
      const items = filteredSettings.filter((s) => s.category === cat.id);
      if (items.length > 0) {
        groups.push({ ...cat, items });
      }
    }
    return groups;
  });

  function isModified(def: SettingDefinition): boolean {
    return settings[def.id] !== def.defaultValue;
  }

  function resetSingle(def: SettingDefinition): void {
    onUpdateSetting(def.id, def.defaultValue);
    flashStatus(`Reset “${def.label}” to default.`);
  }

  function resetCategory(catId: SettingCategoryId): void {
    const next = { ...settings };
    for (const def of SETTING_DEFINITIONS) {
      if (def.category === catId) {
        next[def.id] = def.defaultValue;
      }
    }
    onReplaceSettings(next);
    flashStatus(`Reset ${catId} settings to defaults.`);
  }

  function resetAll(): void {
    onReplaceSettings(getDefaultSettings());
    flashStatus('All settings reset to defaults.');
  }

  function flashStatus(msg: string): void {
    errorMessage = null;
    statusMessage = msg;
  }

  function handleExport(): void {
    try {
      const json = exportSettingsJson(settings);
      const blob = new Blob([json], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `tandem-settings-${new Date().toISOString().slice(0, 10)}.json`;
      a.click();
      URL.revokeObjectURL(url);
      flashStatus(`Exported ${SETTING_DEFINITIONS.length} settings to JSON.`);
    } catch {
      errorMessage = 'Failed to export settings.';
    }
  }

  async function handleImportFile(event: Event): Promise<void> {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    try {
      const text = await file.text();
      const result = importSettingsJson(text, settings);
      if (!result.ok) {
        statusMessage = null;
        errorMessage = result.error;
        return;
      }
      onReplaceSettings(result.values);
      flashStatus(
        `Imported settings (${result.updatedCount} updated, ${result.skippedCount} skipped).`
      );
    } catch {
      statusMessage = null;
      errorMessage = 'Could not read settings file.';
    }
  }

  function handleNumberChange(def: SettingDefinition, rawValue: string): void {
    const parsed = Number(rawValue);
    if (!Number.isFinite(parsed)) return;
    let clamped = parsed;
    if (typeof def.min === 'number') clamped = Math.max(def.min, clamped);
    if (typeof def.max === 'number') clamped = Math.min(def.max, clamped);
    onUpdateSetting(def.id, clamped);
  }
</script>

<section class="settings-shell" aria-label="Application settings" data-testid="settings-view">
  <aside class="settings-nav" aria-label="Settings categories">
    <div class="settings-nav-header">
      <span class="settings-nav-title">Categories</span>
      <span class="badge mono">{SETTING_DEFINITIONS.length}</span>
    </div>

    <div class="search-wrap">
      <input
        type="search"
        class="search-input"
        placeholder="Search settings…"
        aria-label="Search settings"
        data-testid="settings-search"
        bind:value={searchQuery}
      />
    </div>

    <ul class="cat-list">
      <li>
        <button
          type="button"
          class={['cat-btn', { active: activeCategory === 'all' }]}
          onclick={() => (activeCategory = 'all')}
        >
          <span>All Categories</span>
          <span class="mono cat-count">{SETTING_DEFINITIONS.length}</span>
        </button>
      </li>
      {#each categoryCounts as cat (cat.id)}
        <li>
          <button
            type="button"
            class={['cat-btn', { active: activeCategory === cat.id }]}
            data-testid="settings-cat-{cat.id}"
            onclick={() => (activeCategory = cat.id)}
          >
            <span>{cat.label}</span>
            <span class="mono cat-count">{cat.count}</span>
          </button>
        </li>
      {/each}
    </ul>

    <div class="settings-nav-footer">
      <div class="modified-meta">
        {#if modifiedCount > 0}
          <span class="badge badge-accent">{modifiedCount} modified</span>
        {:else}
          <span class="muted-note">All defaults active</span>
        {/if}
      </div>
      <div class="footer-actions">
        <button type="button" class="btn btn-xs" onclick={handleExport}>Export</button>
        <button type="button" class="btn btn-xs" onclick={() => importInputEl?.click()}>
          Import
        </button>
        <button
          type="button"
          class="btn btn-ghost btn-xs"
          onclick={resetAll}
          disabled={modifiedCount === 0}
        >
          Reset all
        </button>
      </div>
      <input
        bind:this={importInputEl}
        type="file"
        accept="application/json,.json"
        class="sr-only"
        onchange={handleImportFile}
      />
    </div>
  </aside>

  <div class="settings-content">
    <div class="content-header">
      <div>
        <h2>
          {#if activeCategory === 'all'}
            All Settings
          {:else}
            {SETTING_CATEGORIES.find((c) => c.id === activeCategory)?.label}
          {/if}
        </h2>
        <p class="subtitle">
          Showing {filteredSettings.length} of {SETTING_DEFINITIONS.length} validated settings.
          <span class="effect-legend">Live</span> applies immediately;
          <span class="effect-legend persisted">Persisted</span> stores preferences for subsystem integration.
        </p>
      </div>
      {#if searchQuery.trim()}
        <button type="button" class="btn btn-xs" onclick={() => (searchQuery = '')}>
          Clear search
        </button>
      {/if}
    </div>

    {#if errorMessage}
      <div class="alert alert-error" role="alert">
        <span>{errorMessage}</span>
        <button type="button" class="btn btn-xs" onclick={() => (errorMessage = null)}>Dismiss</button>
      </div>
    {:else if statusMessage}
      <div class="alert status-banner" role="status">
        <span>{statusMessage}</span>
        <button type="button" class="btn btn-ghost btn-xs" onclick={() => (statusMessage = null)}>
          Dismiss
        </button>
      </div>
    {/if}

    {#if groupedSettings.length === 0}
      <div class="empty-state">
        <p>No settings match “{searchQuery}”.</p>
        <button type="button" class="btn btn-xs" onclick={() => (searchQuery = '')}>
          Reset filter
        </button>
      </div>
    {:else}
      {#each groupedSettings as group (group.id)}
        <section class="settings-group" aria-label={group.label}>
          <div class="group-header">
            <div>
              <h3>{group.label}</h3>
              <p class="group-desc">{group.description}</p>
            </div>
            <button
              type="button"
              class="btn btn-ghost btn-xs"
              onclick={() => resetCategory(group.id)}
            >
              Reset section
            </button>
          </div>

          <div class="group-rows">
            {#each group.items as def (def.id)}
              <div class="setting-row" data-setting-id={def.id}>
                <div class="setting-info">
                  <div class="setting-title-row">
                    <span class="setting-label">{def.label}</span>
                    <span
                      class={['effect-pill', def.effect === 'live' ? 'is-live' : 'is-persisted']}
                      title={def.effect === 'live'
                        ? 'Takes effect immediately'
                        : 'Validated and saved for backend/subsystem integration'}
                    >
                      {def.effect === 'live' ? 'Live' : 'Persisted'}
                    </span>
                    {#if def.workspaceOverridable}
                      <span class="scope-pill">Workspace</span>
                    {/if}
                    {#if isModified(def)}
                      <button
                        type="button"
                        class="reset-link"
                        onclick={() => resetSingle(def)}
                        title="Reset to default"
                      >
                        Reset
                      </button>
                    {/if}
                  </div>
                  <div class="setting-desc">{def.description}</div>
                </div>

                <div class="setting-control">
                  {#if def.type === 'boolean'}
                    <button
                      type="button"
                      class={['toggle-btn', { on: settings[def.id] === true }]}
                      role="switch"
                      aria-checked={settings[def.id] === true}
                      aria-label={def.label}
                      onclick={() => onUpdateSetting(def.id, !(settings[def.id] === true))}
                    >
                      <span class="toggle-thumb"></span>
                    </button>
                  {:else if def.type === 'select' && def.options}
                    <select
                      class="ctrl-select"
                      aria-label={def.label}
                      value={String(settings[def.id])}
                      onchange={(e) =>
                        onUpdateSetting(def.id, (e.currentTarget as HTMLSelectElement).value)}
                    >
                      {#each def.options as opt (opt.value)}
                        <option value={opt.value}>{opt.label}</option>
                      {/each}
                    </select>
                  {:else if def.type === 'number'}
                    <div class="num-wrap">
                      <input
                        type="number"
                        class="ctrl-number mono"
                        aria-label={def.label}
                        min={def.min}
                        max={def.max}
                        step={def.step ?? 1}
                        value={Number(settings[def.id])}
                        onchange={(e) =>
                          handleNumberChange(def, (e.currentTarget as HTMLInputElement).value)}
                      />
                      {#if def.unit}
                        <span class="num-unit mono">{def.unit}</span>
                      {/if}
                    </div>
                  {:else}
                    <input
                      type="text"
                      class="ctrl-text"
                      aria-label={def.label}
                      value={String(settings[def.id] ?? '')}
                      onchange={(e) =>
                        onUpdateSetting(def.id, (e.currentTarget as HTMLInputElement).value)}
                    />
                  {/if}
                </div>
              </div>
            {/each}
          </div>
        </section>
      {/each}
    {/if}

    <SystemHealthPanel {store} {settings} />
  </div>
</section>

<style>
  .settings-shell {
    flex: 1;
    min-height: 0;
    display: flex;
    overflow: hidden;
  }

  .settings-nav {
    width: 228px;
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px;
    background: var(--bg-surface);
    border-right: 1px solid var(--border);
    overflow-y: auto;
  }

  .settings-nav-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .settings-nav-title {
    margin: 0;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-muted);
  }

  .search-wrap {
    display: flex;
  }

  .search-input {
    width: 100%;
    height: 30px;
    padding: 0 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    background: var(--bg-input);
    color: var(--text-primary);
    font-size: 12px;
    transition: border-color var(--dur-fast) var(--ease-ui);
  }

  .search-input:focus {
    outline: none;
    border-color: var(--border-focus);
  }

  .cat-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .cat-btn {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 10px;
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    text-align: left;
    transition: background-color var(--dur-fast) var(--ease-ui), color var(--dur-fast) var(--ease-ui);
  }

  .cat-btn:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .cat-btn.active {
    background: var(--accent-bg);
    color: var(--accent-fg);
  }

  .cat-count {
    font-size: 10.5px;
    opacity: 0.75;
  }

  .settings-nav-footer {
    margin-top: auto;
    padding-top: 10px;
    border-top: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .muted-note {
    font-size: 11px;
    color: var(--text-muted);
  }

  .footer-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .settings-content {
    flex: 1;
    min-width: 0;
    overflow-y: auto;
    padding: 16px 20px 32px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .content-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    padding-bottom: 10px;
    border-bottom: 1px solid var(--border);
  }

  h2 {
    margin: 0 0 3px;
    font-size: 15px;
    font-weight: 650;
  }

  .subtitle {
    margin: 0;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .effect-legend {
    display: inline-block;
    padding: 0 5px;
    border-radius: 3px;
    font-size: 10.5px;
    font-weight: 600;
    background: var(--gemini-bg);
    color: var(--gemini-fg);
    border: 1px solid var(--gemini-border);
  }

  .effect-legend.persisted {
    background: var(--bg-elevated);
    color: var(--text-secondary);
    border-color: var(--border-strong);
  }

  .status-banner {
    background: var(--accent-bg);
    border: 1px solid var(--accent-border);
    color: var(--accent-fg);
  }

  .settings-group {
    max-width: 820px;
    padding: 14px 16px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-surface);
    box-shadow: var(--shadow-sm);
  }

  .group-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    padding-bottom: 10px;
    margin-bottom: 4px;
    border-bottom: 1px solid var(--border);
  }

  h3 {
    margin: 0 0 2px;
    font-size: 13px;
    font-weight: 650;
  }

  .group-desc {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .setting-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 9px 0;
    border-top: 1px solid var(--border);
  }

  .setting-row:first-child {
    border-top: none;
  }

  .setting-info {
    min-width: 0;
    flex: 1;
  }

  .setting-title-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .setting-label {
    font-size: 12.5px;
    font-weight: 550;
    color: var(--text-primary);
  }

  .setting-desc {
    font-size: 11.5px;
    color: var(--text-secondary);
    margin-top: 1px;
  }

  .effect-pill,
  .scope-pill {
    font-size: 9.5px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    padding: 1px 5px;
    border-radius: 3px;
    border: 1px solid var(--border);
  }

  .effect-pill.is-live {
    background: var(--gemini-bg);
    color: var(--gemini-fg);
    border-color: var(--gemini-border);
  }

  .effect-pill.is-persisted {
    background: var(--bg-elevated);
    color: var(--text-muted);
  }

  .scope-pill {
    background: var(--accent-bg);
    color: var(--accent-fg);
    border-color: var(--accent-border);
  }

  .reset-link {
    border: none;
    background: transparent;
    color: var(--accent);
    font-size: 11px;
    padding: 0 3px;
    text-decoration: underline;
  }

  .setting-control {
    flex-shrink: 0;
    display: flex;
    align-items: center;
  }

  .ctrl-select,
  .ctrl-text,
  .ctrl-number {
    height: 28px;
    padding: 0 8px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    background: var(--bg-canvas);
    color: var(--text-primary);
    font-size: 12px;
  }

  .ctrl-select {
    min-width: 170px;
  }

  .ctrl-text {
    width: 190px;
  }

  .num-wrap {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .ctrl-number {
    width: 82px;
    text-align: right;
  }

  .num-unit {
    font-size: 11px;
    color: var(--text-muted);
    min-width: 28px;
  }

  .toggle-btn {
    position: relative;
    width: 36px;
    height: 20px;
    padding: 2px;
    border-radius: 999px;
    border: 1px solid var(--border-strong);
    background: var(--bg-elevated);
    transition: background-color var(--dur-fast) var(--ease-ui),
      border-color var(--dur-fast) var(--ease-ui);
  }

  .toggle-btn.on {
    background: var(--accent);
    border-color: var(--accent);
  }

  .toggle-thumb {
    display: block;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: #ffffff;
    transition: transform var(--dur-fast) var(--ease-ui);
  }

  .toggle-btn.on .toggle-thumb {
    transform: translateX(16px);
  }

  .empty-state {
    max-width: 480px;
    padding: 24px;
    border: 1px dashed var(--border-strong);
    border-radius: var(--radius-md);
    text-align: center;
    color: var(--text-secondary);
  }

  @media (max-width: 760px) {
    .settings-shell {
      flex-direction: column;
    }
    .settings-nav {
      width: 100%;
      border-right: none;
      border-bottom: 1px solid var(--border);
    }
    .setting-row {
      flex-direction: column;
      align-items: flex-start;
    }
  }
</style>
