<script lang="ts">
  import { onMount } from 'svelte';
  import TvpCard from './TvpCard.svelte';
  import { resolveBackend } from '../lib/ipc';
  import type { TvpItem, UnlistenFn } from '../lib/types';

  interface Point {
    x: number;
    y: number;
  }

  interface CursorRenderState {
    x: number;
    y: number;
    gliding: boolean;
    trail: Point[];
  }

  interface CursorAnimState {
    curX: number;
    curY: number;
    segStartX: number;
    segStartY: number;
    segEndX: number;
    segEndY: number;
    segStartTime: number;
    segDuration: number;
    queue: Point[];
    lastSignature: string;
    trail: Point[];
  }

  const backend = resolveBackend();
  let plane1Items = $state<TvpItem[]>([]);
  let plane2Items = $state<TvpItem[]>([]);
  let workspace = $state<string | null>(null);
  let vw = $state(typeof window !== 'undefined' ? window.innerWidth || 1440 : 1440);
  let vh = $state(typeof window !== 'undefined' ? window.innerHeight || 900 : 900);
  let renderedCursors = $state<Record<string, CursorRenderState>>({});
  let strokeDelays = $state<Record<string, number>>({});

  const cursorAnims = new Map<string, CursorAnimState>();
  const seenFreehandUpdates = new Map<string, string>();
  let rafId: number | null = null;
  let hasInitialSync = false;

  function clamp01(val: number, fallback: number): number {
    if (!Number.isFinite(val)) return fallback;
    return Math.max(0.01, Math.min(0.99, val));
  }

  function coord(payload: Record<string, unknown>, key: string, fallback: number): number {
    return clamp01(Number(payload[key]), fallback);
  }

  function parsePointList(raw: unknown): Point[] {
    if (!Array.isArray(raw)) return [];
    const pts: Point[] = [];
    for (const pt of raw) {
      let x = NaN;
      let y = NaN;
      if (Array.isArray(pt) && pt.length >= 2) {
        x = Number(pt[0]);
        y = Number(pt[1]);
      } else if (pt && typeof pt === 'object') {
        const obj = pt as Record<string, unknown>;
        x = Number(obj.x);
        y = Number(obj.y);
      }
      if (Number.isFinite(x) && Number.isFinite(y)) {
        pts.push({ x: Math.max(0, Math.min(1, x)), y: Math.max(0, Math.min(1, y)) });
      }
    }
    return pts;
  }

  function samplePoints(pts: Point[], maxPoints: number): Point[] {
    if (pts.length <= maxPoints) return pts;
    const out: Point[] = [];
    for (let i = 0; i < maxPoints; i++) {
      const idx = Math.round((i * (pts.length - 1)) / (maxPoints - 1));
      out.push(pts[idx]);
    }
    return out;
  }

  function freehandPoints(payload: Record<string, unknown>, w: number, h: number): string {
    return parsePointList(payload.points)
      .map((p) => `${(p.x * w).toFixed(1)},${(p.y * h).toFixed(1)}`)
      .join(' ');
  }

  function firstPoint(payload: Record<string, unknown>, w: number, h: number): Point | null {
    const pts = parsePointList(payload.points);
    if (pts.length === 0) return null;
    return { x: pts[0].x * w, y: pts[0].y * h };
  }

  function arrowHeadPoints(x1: number, y1: number, x2: number, y2: number): string {
    const angle = Math.atan2(y2 - y1, x2 - x1);
    const len = 16;
    const spread = Math.PI / 7;
    const ax = x2 - len * Math.cos(angle - spread);
    const ay = y2 - len * Math.sin(angle - spread);
    const bx = x2 - len * Math.cos(angle + spread);
    const by = y2 - len * Math.sin(angle + spread);
    return `${x2.toFixed(1)},${y2.toFixed(1)} ${ax.toFixed(1)},${ay.toFixed(1)} ${bx.toFixed(1)},${by.toFixed(1)}`;
  }

  function hasExplicitPos(item: TvpItem): boolean {
    return (
      Number.isFinite(Number(item.payload.x)) &&
      Number.isFinite(Number(item.payload.y))
    );
  }

  function cardStyle(item: TvpItem): string {
    const x = coord(item.payload, 'x', 0.66);
    const y = coord(item.payload, 'y', 0.08);
    const wRaw = Number(item.payload.w);
    const wPct = Number.isFinite(wRaw) ? Math.max(18, Math.min(48, wRaw * 100)) : 28;
    return `left:${(x * 100).toFixed(2)}%; top:${(y * 100).toFixed(2)}%; width:${wPct.toFixed(1)}vw;`;
  }

  function easeInOutCubic(t: number): number {
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  }

  function segmentDurationMs(a: Point, b: Point, w: number, h: number, fast: boolean): number {
    const distPx = Math.hypot((b.x - a.x) * w, (b.y - a.y) * h);
    if (distPx < 2) return 40;
    if (fast) {
      return Math.max(95, Math.min(340, distPx * 0.45));
    }
    return Math.max(260, Math.min(880, distPx * 0.72));
  }

  function startNextSegment(anim: CursorAnimState, nowMs: number, fast: boolean): boolean {
    while (anim.queue.length > 0) {
      const next = anim.queue.shift()!;
      const dist = Math.hypot((next.x - anim.curX) * vw, (next.y - anim.curY) * vh);
      if (dist < 1.5 && anim.queue.length > 0) continue;
      anim.segStartX = anim.curX;
      anim.segStartY = anim.curY;
      anim.segEndX = next.x;
      anim.segEndY = next.y;
      anim.segStartTime = nowMs;
      anim.segDuration = segmentDurationMs(
        { x: anim.curX, y: anim.curY },
        next,
        vw,
        vh,
        fast || anim.queue.length > 2
      );
      return true;
    }
    return false;
  }

  function flushCursorRender(): void {
    const snapshot: Record<string, CursorRenderState> = {};
    for (const [id, anim] of cursorAnims.entries()) {
      const gliding =
        anim.queue.length > 0 ||
        Math.hypot((anim.segEndX - anim.curX) * vw, (anim.segEndY - anim.curY) * vh) > 1.5;
      snapshot[id] = {
        x: anim.curX,
        y: anim.curY,
        gliding,
        trail: anim.trail.slice(),
      };
    }
    renderedCursors = snapshot;
  }

  function ensureRafRunning(): void {
    if (rafId !== null || typeof requestAnimationFrame !== 'function') return;
    rafId = requestAnimationFrame(stepCursors);
  }

  function stepCursors(nowMs: number): void {
    rafId = null;
    let anyActive = false;

    for (const anim of cursorAnims.values()) {
      const elapsed = Math.max(0, nowMs - anim.segStartTime);
      const rawT = anim.segDuration > 0 ? Math.min(1, elapsed / anim.segDuration) : 1;
      const eased = easeInOutCubic(rawT);
      const prevX = anim.curX;
      const prevY = anim.curY;
      anim.curX = anim.segStartX + (anim.segEndX - anim.segStartX) * eased;
      anim.curY = anim.segStartY + (anim.segEndY - anim.segStartY) * eased;

      const movedPx = Math.hypot((anim.curX - prevX) * vw, (anim.curY - prevY) * vh);
      if (movedPx >= 3) {
        anim.trail.push({ x: anim.curX, y: anim.curY });
        if (anim.trail.length > 10) anim.trail.shift();
      } else if (rawT >= 1 && anim.trail.length > 0) {
        anim.trail.shift();
      }

      if (rawT < 1) {
        anyActive = true;
      } else if (anim.queue.length > 0) {
        if (startNextSegment(anim, nowMs, anim.queue.length > 2)) {
          anyActive = true;
        }
      } else if (anim.trail.length > 0) {
        anyActive = true;
      }
    }

    flushCursorRender();
    if (anyActive) {
      rafId = requestAnimationFrame(stepCursors);
    }
  }

  function updateCursorAnimations(allPlane1: TvpItem[]): void {
    const nowMs = typeof performance !== 'undefined' ? performance.now() : Date.now();
    const cursorItems = allPlane1
      .filter((i) => i.kind === 'cursor')
      .sort((a, b) => a.id.localeCompare(b.id));
    const activeIds = new Set(cursorItems.map((i) => i.id));

    for (const existingId of Array.from(cursorAnims.keys())) {
      if (!activeIds.has(existingId)) {
        cursorAnims.delete(existingId);
      }
    }

    // Collect newly arrived/updated freehand strokes per author so their cursor can trace them live!
    const newFreehandByAuthor = new Map<string, Point[]>();
    const nextDelays: Record<string, number> = { ...strokeDelays };
    let staggerIdx = 0;
    const freehands = allPlane1
      .filter((i) => i.kind === 'freehand')
      .sort((a, b) => a.createdAt.localeCompare(b.createdAt) || a.id.localeCompare(b.id));
    for (const fh of freehands) {
      const prevStamp = seenFreehandUpdates.get(fh.id);
      if (prevStamp !== fh.updatedAt) {
        seenFreehandUpdates.set(fh.id, fh.updatedAt);
        if (hasInitialSync) {
          nextDelays[fh.id] = Math.min(1200, staggerIdx * 180);
          staggerIdx += 1;
          const pts = samplePoints(parsePointList(fh.payload.points), 5);
          if (pts.length >= 2) {
            const existing = newFreehandByAuthor.get(fh.author) ?? [];
            existing.push(...pts);
            newFreehandByAuthor.set(fh.author, existing);
          }
        }
      }
    }
    if (staggerIdx > 0) {
      strokeDelays = nextDelays;
    }

    let needsTick = false;
    for (const item of cursorItems) {
      const pathPts = parsePointList(item.payload.path);
      const target: Point = {
        x: coord(item.payload, 'x', pathPts.length > 0 ? pathPts[pathPts.length - 1].x : 0.5),
        y: coord(item.payload, 'y', pathPts.length > 0 ? pathPts[pathPts.length - 1].y : 0.5),
      };
      const signature = `${item.updatedAt}|${target.x.toFixed(4)},${target.y.toFixed(4)}|${pathPts.length}`;
      const strokeTrace = newFreehandByAuthor.get(item.author) ?? [];
      const existing = cursorAnims.get(item.id);

      if (!existing) {
        const entryStart: Point =
          pathPts.length >= 2
            ? pathPts[0]
            : hasInitialSync
              ? {
                  x: clamp01(target.x - 0.12, 0.38),
                  y: clamp01(target.y + 0.08, 0.58),
                }
              : target;
        const queue: Point[] = [];
        if (pathPts.length >= 2) {
          queue.push(...pathPts.slice(1));
        }
        if (strokeTrace.length > 0) {
          queue.push(...strokeTrace);
        }
        queue.push(target);

        const anim: CursorAnimState = {
          curX: entryStart.x,
          curY: entryStart.y,
          segStartX: entryStart.x,
          segStartY: entryStart.y,
          segEndX: entryStart.x,
          segEndY: entryStart.y,
          segStartTime: nowMs,
          segDuration: 0,
          queue,
          lastSignature: signature,
          trail: [],
        };
        if (startNextSegment(anim, nowMs, queue.length > 2)) {
          needsTick = true;
        }
        cursorAnims.set(item.id, anim);
      } else if (existing.lastSignature !== signature || strokeTrace.length > 0) {
        existing.lastSignature = signature;
        const newQueue: Point[] = [];
        if (strokeTrace.length > 0) {
          newQueue.push(...strokeTrace);
        }
        if (pathPts.length >= 2) {
          newQueue.push(...pathPts);
        }
        newQueue.push(target);
        existing.queue = newQueue;
        if (startNextSegment(existing, nowMs, newQueue.length > 2)) {
          needsTick = true;
        }
      }
    }

    flushCursorRender();
    if (needsTick) {
      ensureRafRunning();
    }
  }

  // Keep cursor DOM order strictly stable by ID so nodes never reorder.
  const cursorViews = $derived(
    plane1Items
      .filter((i) => i.kind === 'cursor')
      .slice()
      .sort((a, b) => a.id.localeCompare(b.id))
      .map((item) => {
        const live = renderedCursors[item.id];
        const pos: CursorRenderState = live ?? {
          x: coord(item.payload, 'x', 0.5),
          y: coord(item.payload, 'y', 0.5),
          gliding: false,
          trail: [],
        };
        return { item, pos };
      })
  );

  const shapes = $derived(
    plane1Items
      .filter((i) => i.kind !== 'cursor')
      .slice()
      .sort((a, b) => a.createdAt.localeCompare(b.createdAt) || a.id.localeCompare(b.id))
      .map((item) => {
        const x = coord(item.payload, 'x', item.kind === 'label' ? 0.5 : 0.3) * vw;
        const y = coord(item.payload, 'y', item.kind === 'arrow' ? 0.4 : item.kind === 'label' ? 0.5 : 0.3) * vh;
        const w = Math.max(24, (Number(item.payload.w) || 0.2) * vw);
        const h = Math.max(24, (Number(item.payload.h) || 0.14) * vh);
        const x2 = coord(item.payload, 'x2', 0.48) * vw;
        const y2 = coord(item.payload, 'y2', 0.28) * vh;
        const pts = item.kind === 'freehand' ? freehandPoints(item.payload, vw, vh) : '';
        const sw = Math.max(2, Math.min(18, Number(item.payload.strokeWidth) || 4));
        const closed = Boolean(item.payload.closed);
        const start = item.kind === 'freehand' ? firstPoint(item.payload, vw, vh) : null;
        const delayMs = strokeDelays[item.id] ?? 0;
        return {
          item,
          x,
          y,
          w,
          h,
          x2,
          y2,
          arrowHead: item.kind === 'arrow' ? arrowHeadPoints(x, y, x2, y2) : '',
          pts,
          sw,
          closed,
          start,
          delayMs,
        };
      })
  );
  const positionedCards = $derived(plane2Items.filter(hasExplicitPos));
  const dockedCards = $derived(plane2Items.filter((i) => !hasExplicitPos(i)));
  const totalCount = $derived(plane1Items.length + plane2Items.length);

  async function sync(eventWorkspace?: string): Promise<void> {
    try {
      const ws = eventWorkspace || workspace || (await backend.getWorkspace());
      workspace = ws;
      if (ws && backend.listTvpItems) {
        const all = await backend.listTvpItems(ws);
        const nextP1 = all.filter((i) => i.plane === 1 && i.visible);
        const nextP2 = all.filter((i) => i.plane === 2 && i.visible);
        plane1Items = nextP1;
        plane2Items = nextP2;
        updateCursorAnimations(nextP1);
        hasInitialSync = true;
      } else {
        plane1Items = [];
        plane2Items = [];
        updateCursorAnimations([]);
        hasInitialSync = true;
      }
    } catch {
      // Non-fatal overlay refresh failure.
    }
  }

  onMount(() => {
    let unlisten: UnlistenFn | null = null;
    const onResize = () => {
      vw = window.innerWidth || 1440;
      vh = window.innerHeight || 900;
    };
    window.addEventListener('resize', onResize);
    void sync();
    if (backend.listenTvpChanged) {
      void backend
        .listenTvpChanged((ev) => {
          void sync(ev.workspace);
        })
        .then((fn) => {
          unlisten = fn;
        })
        .catch(() => {});
    }
    return () => {
      window.removeEventListener('resize', onResize);
      if (rafId !== null && typeof cancelAnimationFrame === 'function') {
        cancelAnimationFrame(rafId);
        rafId = null;
      }
      try {
        unlisten?.();
      } catch {
        // ignore
      }
    };
  });
</script>

<div class="overlay-root" data-testid="tvp-overlay-root">
  <div class="overlay-badge mono">
    <span class="pulse-dot"></span>
    TVP Live · {totalCount} active{#if workspace} · {workspace.split('/').pop()}{/if}
  </div>

  <!-- Plane 1 vector shapes & live cursor glide trails -->
  <svg class="overlay-svg" viewBox="0 0 {vw} {vh}">
    <defs>
      <filter id="tvp-shadow" x="-20%" y="-20%" width="140%" height="140%">
        <feDropShadow dx="0" dy="2" stdDeviation="3" flood-color="#000000" flood-opacity="0.7" />
      </filter>
    </defs>

    <!-- Soft fading glide trail behind moving agent cursors -->
    {#each cursorViews as cv (cv.item.id)}
      {#if cv.pos.trail.length > 1}
        <polyline
          points={cv.pos.trail.map((p) => `${(p.x * vw).toFixed(1)},${(p.y * vh).toFixed(1)}`).join(' ')}
          fill="none"
          stroke={cv.item.color}
          stroke-width="3.5"
          stroke-linecap="round"
          stroke-linejoin="round"
          stroke-opacity="0.42"
        />
      {/if}
    {/each}

    {#each shapes as s (s.item.id)}
      {#if s.item.kind === 'rect' || s.item.kind === 'highlight'}
        <g filter="url(#tvp-shadow)" class="tvp-fade-in">
          <rect
            x={s.x}
            y={s.y}
            width={s.w}
            height={s.h}
            rx="10"
            fill={s.item.kind === 'highlight' ? `${s.item.color}36` : `${s.item.color}1c`}
            stroke={s.item.color}
            stroke-width="3"
          />
          <rect
            x={s.x}
            y={Math.max(6, s.y - 26)}
            width={Math.min(300, Math.max(100, (s.item.author.length + s.item.title.length + 5) * 7.8))}
            height="22"
            rx="6"
            fill="rgba(11, 14, 18, 0.88)"
            stroke={s.item.color}
            stroke-width="1.2"
          />
          <text
            x={s.x + 8}
            y={Math.max(21, s.y - 11)}
            fill={s.item.color}
            font-size="12.5"
            font-weight="700"
          >
            [{s.item.author}] {s.item.title.slice(0, 32)}
          </text>
        </g>
      {:else if s.item.kind === 'arrow'}
        <g filter="url(#tvp-shadow)" class="tvp-fade-in">
          <line
            x1={s.x}
            y1={s.y}
            x2={s.x2}
            y2={s.y2}
            stroke={s.item.color}
            stroke-width="4"
            stroke-linecap="round"
          />
          <polygon points={s.arrowHead} fill={s.item.color} />
          {#if s.item.title}
            <text
              x={s.x}
              y={s.y + 20}
              fill={s.item.color}
              font-size="13"
              font-weight="700"
            >
              [{s.item.author}] {s.item.title.slice(0, 32)}
            </text>
          {/if}
        </g>
      {:else if s.item.kind === 'freehand'}
        {#if s.pts}
          <g filter="url(#tvp-shadow)">
            {#if s.closed}
              <polygon
                class="tvp-stroke-anim"
                style="animation-delay: {s.delayMs}ms;"
                pathLength="100"
                points={s.pts}
                fill={`${s.item.color}24`}
                stroke={s.item.color}
                stroke-width={s.sw}
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            {:else}
              <polyline
                class="tvp-stroke-anim"
                style="animation-delay: {s.delayMs}ms;"
                pathLength="100"
                points={s.pts}
                fill="none"
                stroke={s.item.color}
                stroke-width={s.sw}
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            {/if}
            {#if s.start && s.item.title && !s.item.title.startsWith(`${s.item.author} `)}
              <text
                x={s.start.x}
                y={Math.max(18, s.start.y - 10)}
                fill={s.item.color}
                font-size="12.5"
                font-weight="700"
              >
                [{s.item.author}] {s.item.title.slice(0, 28)}
              </text>
            {/if}
          </g>
        {/if}
      {:else if s.item.kind === 'label'}
        <g transform="translate({s.x}, {s.y})" filter="url(#tvp-shadow)" class="tvp-fade-in">
          <rect
            x="0"
            y="-16"
            width={Math.min(340, Math.max(120, (s.item.author.length + s.item.title.length + 4) * 8))}
            height="30"
            rx="8"
            fill="rgba(11, 14, 18, 0.9)"
            stroke={s.item.color}
            stroke-width="1.8"
          />
          <text x="12" y="4" fill={s.item.color} font-size="13.5" font-weight="700">
            {s.item.author}: {s.item.title.slice(0, 36)}
          </text>
        </g>
      {/if}
    {/each}
  </svg>

  <!-- 60fps rAF gliding Plane 1 colored AI cursors -->
  {#each cursorViews as cv (cv.item.id)}
    <div
      class={['agent-cursor', { gliding: cv.pos.gliding }]}
      data-testid="overlay-cursor-{cv.item.author}"
      style="transform: translate3d({(cv.pos.x * vw).toFixed(1)}px, {(cv.pos.y * vh).toFixed(1)}px, 0);"
    >
      <svg class="cursor-svg" width="26" height="30" viewBox="0 0 26 30">
        <polygon
          points="2,2 2,24 8,18 14,27 18,24 12,15 21,14"
          fill={cv.item.color}
          stroke="#0b0e12"
          stroke-width="2"
          stroke-linejoin="round"
        />
      </svg>
      <div class="cursor-pill mono" style="background: {cv.item.color};">
        <strong>{cv.item.author}</strong>
        {#if cv.item.title && cv.item.title !== `${cv.item.author} cursor`}
          <span>· {cv.item.title.slice(0, 26)}</span>
        {/if}
      </div>
    </div>
  {/each}

  <!-- Explicitly positioned Plane 2 floating charts / graphs / dashboards -->
  {#each positionedCards as item (item.id)}
    <div class="floating-card tvp-fade-in" style={cardStyle(item)} data-testid="overlay-plane2-{item.id}">
      <TvpCard
        kind={item.kind}
        title={item.title}
        author={item.author}
        color={item.color}
        payload={item.payload}
        compact={true}
      />
    </div>
  {/each}

  <!-- Auto-docked Plane 2 cards when no explicit x/y is given -->
  {#if dockedCards.length > 0}
    <div class="docked-cards" data-testid="overlay-docked-cards">
      {#each dockedCards.slice(0, 4) as item (item.id)}
        <div class="docked-card-wrap tvp-fade-in" data-testid="overlay-plane2-{item.id}">
          <TvpCard
            kind={item.kind}
            title={item.title}
            author={item.author}
            color={item.color}
            payload={item.payload}
            compact={true}
          />
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .overlay-root {
    position: fixed;
    inset: 0;
    background: transparent;
    pointer-events: none;
    overflow: hidden;
  }

  .overlay-badge {
    position: absolute;
    top: 10px;
    right: 14px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px;
    border-radius: 999px;
    background: rgba(11, 14, 18, 0.78);
    border: 1px solid rgba(86, 211, 100, 0.45);
    color: #e6edf3;
    font-size: 11px;
    backdrop-filter: blur(8px);
  }

  .pulse-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: #56d364;
    box-shadow: 0 0 8px #56d364;
  }

  .overlay-svg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }

  .tvp-stroke-anim {
    stroke-dasharray: 100;
    stroke-dashoffset: 100;
    animation: tvp-draw-stroke 460ms cubic-bezier(0.22, 1, 0.36, 1) forwards;
  }

  @keyframes tvp-draw-stroke {
    to {
      stroke-dashoffset: 0;
    }
  }

  .tvp-fade-in {
    animation: tvp-pop 240ms cubic-bezier(0.22, 1, 0.36, 1) both;
  }

  @keyframes tvp-pop {
    from {
      opacity: 0;
      transform: scale(0.96);
    }
    to {
      opacity: 1;
      transform: scale(1);
    }
  }

  .agent-cursor {
    position: absolute;
    top: 0;
    left: 0;
    display: flex;
    align-items: flex-start;
    gap: 4px;
    will-change: transform;
    filter: drop-shadow(0 3px 6px rgba(0, 0, 0, 0.72));
  }

  .agent-cursor.gliding .cursor-svg {
    transform: scale(1.08);
    transition: transform 140ms ease-out;
  }

  .cursor-svg {
    flex-shrink: 0;
    transition: transform 180ms ease-out;
  }

  .cursor-pill {
    margin-top: 12px;
    padding: 3px 10px;
    border-radius: 999px;
    color: #0b0e12;
    font-size: 12px;
    font-weight: 700;
    white-space: nowrap;
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.55);
  }

  .floating-card {
    position: absolute;
    max-width: 480px;
    min-width: 260px;
    border-radius: 10px;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.65);
    backdrop-filter: blur(10px);
    opacity: 0.94;
  }

  .docked-cards {
    position: absolute;
    top: 44px;
    right: 16px;
    width: min(380px, 32vw);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .docked-card-wrap {
    border-radius: 10px;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.65);
    backdrop-filter: blur(10px);
    opacity: 0.94;
  }
</style>
