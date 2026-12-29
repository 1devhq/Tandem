<script lang="ts">
  let {
    title,
    summary,
    plannedItems,
    onReturnToHandoffs,
  }: {
    title: string;
    summary: string;
    plannedItems: string[];
    onReturnToHandoffs: () => void;
  } = $props();
</script>

<section class="planned-view" aria-label="{title} (unavailable in Milestone 1)">
  <div class="planned-box">
    <div class="planned-head">
      <h1>{title}</h1>
      <span class="badge badge-warn mono">Planned · Unavailable</span>
    </div>
    <p class="planned-summary">{summary}</p>
    <ul class="planned-list">
      {#each plannedItems as item (item)}
        <li>{item}</li>
      {/each}
    </ul>
    <div class="planned-actions">
      <button type="button" class="btn" onclick={onReturnToHandoffs}>
        Return to Handoffs
      </button>
    </div>
  </div>
</section>

<style>
  .planned-view {
    flex: 1;
    padding: 20px 16px;
    overflow-y: auto;
  }

  .planned-box {
    max-width: 560px;
    padding: 16px 18px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-surface);
  }

  .planned-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    margin-bottom: 10px;
  }

  h1 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
  }

  .planned-summary {
    margin: 0 0 12px;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .planned-list {
    margin: 0 0 16px;
    padding-left: 18px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .planned-actions {
    display: flex;
    gap: 8px;
  }
</style>
