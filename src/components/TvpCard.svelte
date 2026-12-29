<script lang="ts">
  import {
    buildCardSnapshotSvg,
    rasterizeSvgToPng,
    slugifyFilename,
    triggerFileDownload,
  } from '../lib/tvpTools';

  interface BarDatum {
    label: string;
    value: number;
    color?: string;
  }
  interface MetricDatum {
    label: string;
    value: string | number;
    delta?: string;
    tone?: 'ok' | 'warn' | 'err' | 'info';
  }
  interface GraphNode {
    id: string;
    label: string;
    x?: number;
    y?: number;
    color?: string;
  }
  interface GraphEdge {
    from: string;
    to: string;
    label?: string;
  }
  interface InfoSection {
    heading: string;
    body: string;
    badge?: string;
  }

  let {
    kind,
    title = 'TVP Visual',
    author = 'agent',
    color = '#38bdf8',
    payload,
    compact = false,
  }: {
    kind: string;
    title?: string;
    author?: string;
    color?: string;
    payload: Record<string, unknown>;
    compact?: boolean;
  } = $props();

  let showRaw = $state(false);
  let exportStatus = $state<string | null>(null);
  let svgEl = $state<SVGSVGElement | null>(null);

  function buildExportSvg(): string {
    if (svgEl) {
      const cloned = svgEl.cloneNode(true) as SVGSVGElement;
      if (!cloned.getAttribute('xmlns')) {
        cloned.setAttribute('xmlns', 'http://www.w3.org/2000/svg');
      }
      if (!cloned.getAttribute('width')) cloned.setAttribute('width', '640');
      if (!cloned.getAttribute('height')) cloned.setAttribute('height', '300');
      return new XMLSerializer().serializeToString(cloned);
    }
    return buildCardSnapshotSvg({ kind, title, author, color, payload });
  }

  function flashExport(msg: string): void {
    exportStatus = msg;
    setTimeout(() => {
      if (exportStatus === msg) exportStatus = null;
    }, 2000);
  }

  function handleExportSvg(): void {
    const svg = buildExportSvg();
    triggerFileDownload(`${slugifyFilename(title)}.svg`, svg, 'image/svg+xml;charset=utf-8');
    flashExport('SVG saved');
  }

  async function handleExportPng(): Promise<void> {
    try {
      const svg = buildExportSvg();
      const pngBlob = await rasterizeSvgToPng(svg, 960, 480);
      triggerFileDownload(`${slugifyFilename(title)}.png`, pngBlob, 'image/png');
      flashExport('PNG saved');
    } catch {
      flashExport('PNG unavailable');
    }
  }

  const bars = $derived.by((): BarDatum[] => {
    const raw = payload.bars ?? payload.series;
    if (!Array.isArray(raw)) return [];
    return raw
      .filter((item): item is Record<string, unknown> => typeof item === 'object' && item !== null)
      .map((item) => ({
        label: String(item.label ?? ''),
        value: Number(item.value ?? 0) || 0,
        color: typeof item.color === 'string' ? item.color : undefined,
      }));
  });

  const maxBar = $derived(Math.max(1, ...bars.map((b) => Math.abs(b.value))));

  const metrics = $derived.by((): MetricDatum[] => {
    const raw = payload.metrics ?? payload.cards;
    if (!Array.isArray(raw)) return [];
    return raw
      .filter((item): item is Record<string, unknown> => typeof item === 'object' && item !== null)
      .map((item) => ({
        label: String(item.label ?? ''),
        value:
          typeof item.value === 'number' || typeof item.value === 'string' ? item.value : String(item.value ?? ''),
        delta: typeof item.delta === 'string' ? item.delta : undefined,
        tone:
          item.tone === 'ok' || item.tone === 'warn' || item.tone === 'err' || item.tone === 'info'
            ? item.tone
            : undefined,
      }));
  });

  const graphData = $derived.by(() => {
    const rawNodes = Array.isArray(payload.nodes) ? payload.nodes : [];
    const rawEdges = Array.isArray(payload.edges) ? payload.edges : [];
    const nodes: GraphNode[] = rawNodes
      .filter((n): n is Record<string, unknown> => typeof n === 'object' && n !== null)
      .map((n, idx) => {
        const total = Math.max(1, rawNodes.length);
        const angle = (idx / total) * Math.PI * 2 - Math.PI / 2;
        return {
          id: String(n.id ?? idx),
          label: String(n.label ?? n.id ?? idx),
          x: typeof n.x === 'number' ? n.x : 220 + Math.cos(angle) * 140,
          y: typeof n.y === 'number' ? n.y : 110 + Math.sin(angle) * 72,
          color: typeof n.color === 'string' ? n.color : color,
        };
      });
    const edges: GraphEdge[] = rawEdges
      .filter((e): e is Record<string, unknown> => typeof e === 'object' && e !== null)
      .map((e) => ({
        from: String(e.from ?? ''),
        to: String(e.to ?? ''),
        label: typeof e.label === 'string' ? e.label : undefined,
      }));
    return { nodes, edges };
  });

  const sections = $derived.by((): InfoSection[] => {
    const raw = payload.sections ?? payload.steps;
    if (!Array.isArray(raw)) return [];
    return raw
      .filter((s): s is Record<string, unknown> => typeof s === 'object' && s !== null)
      .map((s) => ({
        heading: String(s.heading ?? s.title ?? ''),
        body: String(s.body ?? s.detail ?? ''),
        badge: typeof s.badge === 'string' ? s.badge : undefined,
      }));
  });

  const lineCoords = $derived.by(() => {
    const step = bars.length > 1 ? 380 / (bars.length - 1) : 0;
    return bars.map((pt, idx) => ({
      label: pt.label,
      color: pt.color ?? color,
      cx: 20 + idx * step,
      cy: 135 - (Math.max(0, pt.value) / maxBar) * 120,
    }));
  });

  const linePoints = $derived(
    lineCoords.map((p) => `${p.cx.toFixed(1)},${p.cy.toFixed(1)}`).join(' ')
  );

  const resolvedEdges = $derived.by(() =>
    graphData.edges
      .map((edge) => {
        const a = graphData.nodes.find((n) => n.id === edge.from);
        const b = graphData.nodes.find((n) => n.id === edge.to);
        if (!a || !b) return null;
        return {
          x1: a.x ?? 40,
          y1: a.y ?? 40,
          x2: b.x ?? 120,
          y2: b.y ?? 120,
          label: edge.label,
        };
      })
      .filter((e): e is NonNullable<typeof e> => e !== null)
  );
</script>

<div class={['tvp-card', { compact }]} data-testid="tvp-card-{kind}">
  <div class="tvp-head">
    <div class="tvp-head-left">
      <span class="tvp-dot" style="background: {color}"></span>
      <strong class="tvp-title">{title}</strong>
      <span class="badge mono">{kind}</span>
      <span class="mono tvp-author">{author}</span>
    </div>
    <div class="tvp-head-actions">
      {#if exportStatus}
        <span class="tvp-export-status mono" aria-live="polite">{exportStatus}</span>
      {/if}
      <button
        type="button"
        class="btn btn-ghost btn-xs"
        aria-label="Export {title} as SVG"
        onclick={handleExportSvg}
      >
        SVG
      </button>
      <button
        type="button"
        class="btn btn-ghost btn-xs"
        aria-label="Export {title} as PNG"
        onclick={handleExportPng}
      >
        PNG
      </button>
      <button
        type="button"
        class="btn btn-ghost btn-xs"
        aria-label={showRaw ? 'Show visual view' : 'Show raw JSON'}
        onclick={() => (showRaw = !showRaw)}
      >
        {showRaw ? 'Visual' : 'JSON'}
      </button>
    </div>
  </div>

  {#if showRaw}
    <pre class="tvp-raw mono">{JSON.stringify({ kind, title, ...payload }, null, 2)}</pre>
  {:else if kind === 'bar_chart'}
    <div class="bar-chart">
      {#each bars as bar, idx (idx)}
        <div class="bar-row">
          <span class="bar-label">{bar.label}</span>
          <div class="bar-track">
            <div
              class="bar-fill"
              style="width: {Math.max(3, (Math.abs(bar.value) / maxBar) * 100)}%; background: {bar.color ?? color}"
            ></div>
          </div>
          <span class="bar-val mono">
            {bar.value}{#if typeof payload.unit === 'string'} {payload.unit}{/if}
          </span>
        </div>
      {/each}
    </div>
  {:else if kind === 'line_chart'}
    <svg bind:this={svgEl} class="tvp-svg" viewBox="0 0 420 165" role="img" aria-label={title}>
      <line x1="20" y1="135" x2="400" y2="135" stroke="#364152" stroke-width="1" />
      {#if linePoints}
        <polyline fill="none" stroke={color} stroke-width="2.5" points={linePoints} />
      {/if}
      {#each lineCoords as pt, idx (idx)}
        <circle cx={pt.cx} cy={pt.cy} r="4" fill={pt.color} />
        <text x={pt.cx} y="152" text-anchor="middle" fill="#9aa7b5" font-size="10">{pt.label}</text>
      {/each}
    </svg>
  {:else if kind === 'metric_grid' || kind === 'dashboard'}
    <div class="metric-grid">
      {#each metrics as m, idx (idx)}
        <div class={['metric-tile', m.tone ? `tone-${m.tone}` : '']}>
          <div class="metric-label">{m.label}</div>
          <div class="metric-value mono">{m.value}</div>
          {#if m.delta}
            <div class="metric-delta mono">{m.delta}</div>
          {/if}
        </div>
      {/each}
    </div>
    {#if bars.length > 0}
      <div class="bar-chart" style="margin-top:6px;">
        {#each bars as bar, idx (idx)}
          <div class="bar-row">
            <span class="bar-label">{bar.label}</span>
            <div class="bar-track">
              <div
                class="bar-fill"
                style="width: {Math.max(3, (Math.abs(bar.value) / maxBar) * 100)}%; background: {bar.color ?? color}"
              ></div>
            </div>
            <span class="bar-val mono">{bar.value}</span>
          </div>
        {/each}
      </div>
    {/if}
  {:else if kind === 'graph'}
    <svg bind:this={svgEl} class="tvp-svg" viewBox="0 0 440 220" role="img" aria-label={title}>
      {#each resolvedEdges as edge, idx (idx)}
        <line
          x1={edge.x1}
          y1={edge.y1}
          x2={edge.x2}
          y2={edge.y2}
          stroke="#4b5a70"
          stroke-width="1.5"
        />
        {#if edge.label}
          <text
            x={(edge.x1 + edge.x2) / 2}
            y={(edge.y1 + edge.y2) / 2 - 4}
            text-anchor="middle"
            fill="#9aa7b5"
            font-size="9.5"
          >
            {edge.label}
          </text>
        {/if}
      {/each}
      {#each graphData.nodes as node (node.id)}
        <g transform="translate({node.x ?? 100}, {node.y ?? 100})">
          <rect
            x="-54"
            y="-15"
            width="108"
            height="30"
            rx="6"
            fill="#13171d"
            stroke={node.color ?? color}
            stroke-width="1.5"
          />
          <text x="0" y="4" text-anchor="middle" fill="#e6edf3" font-size="11">
            {node.label.slice(0, 16)}
          </text>
        </g>
      {/each}
    </svg>
  {:else if kind === 'infographic'}
    <div class="info-list">
      {#each sections as sec, idx (idx)}
        <div class="info-step">
          <div class="info-num mono" style="border-color: {color}; color: {color}">{idx + 1}</div>
          <div class="info-content">
            <div class="info-heading">
              <strong>{sec.heading}</strong>
              {#if sec.badge}<span class="badge mono">{sec.badge}</span>{/if}
            </div>
            <div class="info-body">{sec.body}</div>
          </div>
        </div>
      {/each}
    </div>
  {:else}
    <pre class="tvp-raw mono">{JSON.stringify(payload, null, 2)}</pre>
  {/if}
</div>

<style>
  .tvp-card {
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    padding: 10px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .tvp-card.compact {
    padding: 8px;
    background: #0e131a;
  }

  .tvp-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .tvp-head-left {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .tvp-head-actions {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
  }

  .tvp-export-status {
    font-size: 10px;
    color: var(--ok-fg);
    margin-right: 2px;
  }

  .tvp-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .tvp-title {
    font-size: 12.5px;
  }

  .tvp-author {
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .tvp-raw {
    margin: 0;
    padding: 8px;
    background: var(--bg-canvas);
    border-radius: var(--radius-sm);
    font-size: 11px;
    overflow-x: auto;
    max-height: 220px;
  }

  .bar-chart {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .bar-row {
    display: grid;
    grid-template-columns: minmax(80px, 130px) 1fr auto;
    align-items: center;
    gap: 8px;
    font-size: 11.5px;
  }

  .bar-label {
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bar-track {
    height: 12px;
    background: var(--bg-canvas);
    border: 1px solid var(--border);
    border-radius: 3px;
    overflow: hidden;
  }

  .bar-fill {
    height: 100%;
    border-radius: 2px;
  }

  .bar-val {
    font-size: 11px;
    color: var(--text-primary);
  }

  .tvp-svg {
    width: 100%;
    height: auto;
    max-height: 220px;
    background: var(--bg-canvas);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
  }

  .metric-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(115px, 1fr));
    gap: 8px;
  }

  .metric-tile {
    padding: 8px;
    background: var(--bg-canvas);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
  }

  .metric-tile.tone-ok {
    border-color: var(--gemini-border);
  }
  .metric-tile.tone-warn {
    border-color: var(--warn-border);
  }
  .metric-tile.tone-err {
    border-color: var(--err-border);
  }

  .metric-label {
    font-size: 10.5px;
    color: var(--text-muted);
    text-transform: uppercase;
  }

  .metric-value {
    font-size: 16px;
    font-weight: 700;
    margin-top: 2px;
  }

  .metric-delta {
    font-size: 10.5px;
    color: var(--gemini-fg);
    margin-top: 2px;
  }

  .info-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .info-step {
    display: flex;
    gap: 8px;
    align-items: flex-start;
  }

  .info-num {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    border: 1.5px solid;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 11px;
    font-weight: 700;
    flex-shrink: 0;
  }

  .info-content {
    flex: 1;
    min-width: 0;
  }

  .info-heading {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
  }

  .info-body {
    font-size: 11.5px;
    color: var(--text-secondary);
    margin-top: 2px;
  }
</style>
