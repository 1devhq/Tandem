<script lang="ts">
  import type { TurnActivity } from '../lib/types';

  let {
    turnId,
    thinking = '',
    activities = [],
    active = false,
    startedAt = null,
    finishedAt = null,
  }: {
    turnId: string;
    thinking?: string;
    activities?: TurnActivity[];
    active?: boolean;
    startedAt?: string | null;
    finishedAt?: string | null;
  } = $props();

  // Explicit user toggle overrides; null means follow default (open while active, collapsed when done).
  let thinkingOverride = $state<boolean | null>(null);
  let activitiesOverride = $state<boolean | null>(null);
  let expandedOutputs = $state<Record<string, boolean>>({});
  let thinkingBodyEl = $state<HTMLPreElement | null>(null);
  let nowMs = $state(Date.now());

  $effect(() => {
    if (!active) return;
    nowMs = Date.now();
    const timer = setInterval(() => {
      nowMs = Date.now();
    }, 250);
    return () => clearInterval(timer);
  });

  $effect(() => {
    const _len = thinking.length;
    if (active && thinkingOpen && thinkingBodyEl && _len > 0) {
      thinkingBodyEl.scrollTop = thinkingBodyEl.scrollHeight;
    }
  });

  const hasThinking = $derived(thinking.trim().length > 0);
  const hasActivities = $derived(activities.length > 0);
  const thinkingOpen = $derived(thinkingOverride !== null ? thinkingOverride : active);
  const activitiesOpen = $derived(activitiesOverride !== null ? activitiesOverride : active);

  const runningCount = $derived(activities.filter((a) => a.status === 'running').length);
  const failedCount = $derived(activities.filter((a) => a.status === 'failed').length);

  const elapsedLabel = $derived.by(() => {
    if (!startedAt) return null;
    const start = Date.parse(startedAt);
    if (!Number.isFinite(start)) return null;
    const end = !active && finishedAt ? Date.parse(finishedAt) : nowMs;
    const diffMs = Math.max(0, (Number.isFinite(end) ? end : nowMs) - start);
    if (diffMs < 1000) return `${diffMs}ms`;
    const secs = diffMs / 1000;
    if (secs < 60) return `${secs.toFixed(1)}s`;
    const mins = Math.floor(secs / 60);
    const rem = Math.floor(secs % 60);
    return `${mins}m ${rem}s`;
  });

  function kindLabel(kind: string): string {
    switch (kind) {
      case 'command':
        return 'CMD';
      case 'mcp':
        return 'MCP';
      case 'file':
        return 'FILE';
      case 'search':
        return 'SEARCH';
      case 'subagent':
        return 'AGENT';
      default:
        return 'TOOL';
    }
  }

  function formatDuration(ms: number | null | undefined): string | null {
    if (ms === null || ms === undefined || !Number.isFinite(ms)) return null;
    if (ms < 1000) return `${Math.round(ms)}ms`;
    return `${(ms / 1000).toFixed(2)}s`;
  }

  function isOutputExpanded(act: TurnActivity): boolean {
    if (expandedOutputs[act.id] !== undefined) return expandedOutputs[act.id];
    return active && act.status === 'running' && act.output.length > 0;
  }

  const activityRows = $derived(
    activities.map((act) => ({
      act,
      hasOut: act.output.length > 0 || Boolean(act.outputTruncated),
      outOpen: isOutputExpanded(act),
    }))
  );

  function toggleOutput(id: string, current: boolean): void {
    expandedOutputs = { ...expandedOutputs, [id]: !current };
  }
</script>

{#if hasThinking || hasActivities}
  <div class="trace-stack" data-testid="turn-trace-{turnId}">
    {#if hasThinking}
      <section class={['trace-box', 'trace-thinking', { 'trace-live': active }]}>
        <button
          type="button"
          class="trace-toggle"
          data-testid="turn-thinking-toggle-{turnId}"
          aria-expanded={thinkingOpen}
          onclick={() => (thinkingOverride = !thinkingOpen)}
        >
          <span class="trace-caret mono">{thinkingOpen ? '▾' : '▸'}</span>
          {#if active}
            <span class="live-dot" aria-hidden="true"></span>
          {/if}
          <span class="trace-title">{active ? 'Thinking…' : 'Thinking process'}</span>
          <span class="trace-meta mono">
            {thinking.length} chars{#if elapsedLabel} · {elapsedLabel}{/if}
          </span>
        </button>

        {#if thinkingOpen}
          <pre
            class="trace-thinking-body mono"
            bind:this={thinkingBodyEl}
            data-testid="turn-thinking-body-{turnId}"
          >{thinking}</pre>
        {/if}
      </section>
    {/if}

    {#if hasActivities}
      <section class={['trace-box', 'trace-activities', { 'trace-live': active && runningCount > 0 }]}>
        <button
          type="button"
          class="trace-toggle"
          data-testid="turn-activities-toggle-{turnId}"
          aria-expanded={activitiesOpen}
          onclick={() => (activitiesOverride = !activitiesOpen)}
        >
          <span class="trace-caret mono">{activitiesOpen ? '▾' : '▸'}</span>
          {#if runningCount > 0}
            <span class="live-dot" aria-hidden="true"></span>
          {/if}
          <span class="trace-title">
            Commands &amp; Tools ({activities.length})
          </span>
          <span class="trace-meta mono">
            {#if runningCount > 0}
              {runningCount} running
            {:else if failedCount > 0}
              {failedCount} failed · {activities.length - failedCount} ok
            {:else}
              all completed
            {/if}
          </span>
        </button>

        {#if activitiesOpen}
          <ol class="activity-list" data-testid="turn-activities-list-{turnId}">
            {#each activityRows as { act, hasOut, outOpen } (act.id)}
              <li
                class={['activity-row', `status-${act.status}`]}
                data-testid="turn-activity-{act.id}"
              >
                <div class="activity-head">
                  <span class={['act-kind', `kind-${act.kind}`, 'mono']}>{kindLabel(act.kind)}</span>
                  <span class="act-title">{act.title}</span>
                  {#if act.detail}
                    <code class="act-detail mono" title={act.detail}>{act.detail}</code>
                  {/if}
                  <div class="act-right mono">
                    {#if act.exitCode !== null && act.exitCode !== undefined}
                      <span class={['act-exit', { 'exit-bad': act.exitCode !== 0 }]}>
                        exit {act.exitCode}
                      </span>
                    {/if}
                    {#if formatDuration(act.durationMs)}
                      <span class="act-dur">{formatDuration(act.durationMs)}</span>
                    {/if}
                    <span class={['act-status', `st-${act.status}`]}>
                      {#if act.status === 'running'}
                        ● running
                      {:else if act.status === 'succeeded'}
                        ✓ ok
                      {:else if act.status === 'failed'}
                        ✕ failed
                      {:else if act.status === 'cancelled'}
                        ⊘ cancelled
                      {:else}
                        {act.status}
                      {/if}
                    </span>
                    {#if hasOut}
                      <button
                        type="button"
                        class="btn-link mono"
                        data-testid="turn-activity-output-toggle-{act.id}"
                        onclick={() => toggleOutput(act.id, outOpen)}
                      >
                        {outOpen ? 'Hide output' : 'Output'}
                      </button>
                    {/if}
                  </div>
                </div>

                {#if hasOut && outOpen}
                  <div class="act-output-wrap" data-testid="turn-activity-output-{act.id}">
                    <pre class="act-output mono">{act.output}</pre>
                    {#if act.outputTruncated}
                      <div class="act-truncated mono">
                        Output truncated to keep Tandem responsive.
                      </div>
                    {/if}
                  </div>
                {/if}
              </li>
            {/each}
          </ol>
        {/if}
      </section>
    {/if}
  </div>
{/if}

<style>
  .trace-stack {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .trace-box {
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    overflow: hidden;
  }

  .trace-box.trace-live {
    border-color: var(--accent-border);
  }

  .trace-toggle {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 8px;
    border: none;
    background: var(--bg-elevated);
    color: var(--text-secondary);
    font-size: 11.5px;
    text-align: left;
    cursor: pointer;
  }

  .trace-toggle:hover {
    background: var(--bg-active);
    color: var(--text-primary);
  }

  .trace-caret {
    font-size: 11px;
    width: 10px;
    flex-shrink: 0;
  }

  .trace-title {
    font-weight: 600;
    color: var(--text-primary);
  }

  .trace-meta {
    margin-left: auto;
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .live-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--accent);
    box-shadow: 0 0 6px var(--accent);
    animation: trace-pulse 1.1s ease-in-out infinite;
    flex-shrink: 0;
  }

  @keyframes trace-pulse {
    0%,
    100% {
      opacity: 1;
      transform: scale(1);
    }
    50% {
      opacity: 0.45;
      transform: scale(0.82);
    }
  }

  .trace-thinking-body {
    margin: 0;
    padding: 7px 9px;
    max-height: 220px;
    overflow-y: auto;
    white-space: pre-wrap;
    word-break: break-word;
    font-size: 11.5px;
    line-height: 1.45;
    color: var(--text-secondary);
    border-top: 1px solid var(--border);
  }

  .activity-list {
    list-style: none;
    margin: 0;
    padding: 4px 6px 6px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    border-top: 1px solid var(--border);
  }

  .activity-row {
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-canvas);
    overflow: hidden;
  }

  .activity-row.status-running {
    border-color: var(--accent-border);
  }

  .activity-row.status-failed {
    border-color: rgba(248, 81, 73, 0.45);
  }

  .activity-head {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    padding: 4px 7px;
    font-size: 11.5px;
  }

  .act-kind {
    font-size: 9.5px;
    font-weight: 700;
    padding: 1px 4px;
    border-radius: 3px;
    background: var(--bg-elevated);
    color: var(--text-secondary);
    border: 1px solid var(--border-strong);
    flex-shrink: 0;
  }

  .act-kind.kind-command {
    color: #f0a875;
    border-color: rgba(240, 168, 117, 0.4);
  }

  .act-kind.kind-mcp {
    color: var(--accent-fg);
    border-color: rgba(88, 166, 255, 0.4);
  }

  .act-kind.kind-file {
    color: #56d364;
    border-color: rgba(86, 211, 100, 0.4);
  }

  .act-title {
    font-weight: 600;
    color: var(--text-primary);
  }

  .act-detail {
    font-size: 11px;
    color: var(--text-secondary);
    background: var(--bg-elevated);
    padding: 1px 5px;
    border-radius: 3px;
    max-width: 440px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .act-right {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-size: 10.5px;
  }

  .act-dur,
  .act-exit {
    color: var(--text-muted);
  }

  .act-exit.exit-bad {
    color: #f85149;
  }

  .act-status.st-running {
    color: var(--accent);
  }

  .act-status.st-succeeded {
    color: #56d364;
  }

  .act-status.st-failed {
    color: #f85149;
  }

  .act-status.st-cancelled {
    color: var(--warn-fg);
  }

  .btn-link {
    border: none;
    background: transparent;
    color: var(--accent);
    font-size: 10.5px;
    padding: 0 2px;
    cursor: pointer;
    text-decoration: underline;
  }

  .act-output-wrap {
    border-top: 1px solid var(--border);
    background: #080b10;
  }

  .act-output {
    margin: 0;
    padding: 6px 8px;
    max-height: 180px;
    overflow: auto;
    white-space: pre-wrap;
    word-break: break-word;
    font-size: 11px;
    line-height: 1.4;
    color: var(--text-secondary);
  }

  .act-truncated {
    padding: 3px 8px;
    font-size: 10px;
    color: var(--warn-fg);
    border-top: 1px dashed var(--border);
  }
</style>
