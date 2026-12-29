import type { TvpItem } from './types';

export const DEFAULT_GRID_STEP = 0.05;
export const DEFAULT_ALIGN_THRESHOLD = 0.015;
export const MAX_SAVED_LAYOUTS = 15;

export interface AlignmentGuide {
  axis: 'x' | 'y';
  pos: number;
  label?: string;
}

export interface TvpLayoutItemSnapshot {
  id: string;
  plane: 1 | 2;
  kind: TvpItem['kind'];
  author: string;
  title: string;
  color: string;
  windowAnchor: TvpItem['windowAnchor'];
  payload: Record<string, unknown>;
  visible: boolean;
}

export interface TvpLayoutSnapshot {
  id: string;
  name: string;
  savedAt: string;
  plane1: TvpLayoutItemSnapshot[];
  plane2: TvpLayoutItemSnapshot[];
}

const LAYOUTS_KEY_PREFIX = 'tandem.tvp.layouts.';
const MUTED_AGENTS_KEY = 'tandem.voice.mutedAgents';

function hasStorage(): boolean {
  return typeof window !== 'undefined' && typeof window.localStorage !== 'undefined';
}

function clamp01(val: number, fallback = 0.5): number {
  if (!Number.isFinite(val)) return fallback;
  return Math.max(0.01, Math.min(0.99, Number(val.toFixed(4))));
}

export function isItemLocked(item: Pick<TvpItem, 'payload'>): boolean {
  return item.payload.locked === true;
}

export function getItemGroupId(item: Pick<TvpItem, 'payload'>): string | null {
  const raw = item.payload.groupId;
  if (typeof raw !== 'string') return null;
  const trimmed = raw.trim();
  return trimmed.length > 0 ? trimmed : null;
}

export function createGroupId(prefix = 'grp'): string {
  const rand = Math.random().toString(36).slice(2, 7);
  return `${prefix}-${Date.now().toString(36)}-${rand}`;
}

export function clonePayload(payload: Record<string, unknown>): Record<string, unknown> {
  try {
    return JSON.parse(JSON.stringify(payload)) as Record<string, unknown>;
  } catch {
    return { ...payload };
  }
}

export function buildDuplicatePayload(
  item: Pick<TvpItem, 'kind' | 'payload'>,
  offset = 0.03
): Record<string, unknown> {
  const next = clonePayload(item.payload);
  delete next.locked;
  const delta = Number.isFinite(offset) ? offset : 0.03;

  if (typeof next.x === 'number') {
    next.x = clamp01(next.x + delta, next.x);
  }
  if (typeof next.y === 'number') {
    next.y = clamp01(next.y + delta, next.y);
  }
  if (typeof next.x2 === 'number') {
    next.x2 = clamp01(next.x2 + delta, next.x2);
  }
  if (typeof next.y2 === 'number') {
    next.y2 = clamp01(next.y2 + delta, next.y2);
  }

  if (Array.isArray(next.points)) {
    next.points = next.points.map((pt) => {
      if (Array.isArray(pt) && pt.length >= 2) {
        return [clamp01(Number(pt[0]) + delta, 0.5), clamp01(Number(pt[1]) + delta, 0.5)];
      }
      if (pt && typeof pt === 'object') {
        const rec = pt as Record<string, unknown>;
        return {
          ...rec,
          x: clamp01(Number(rec.x) + delta, 0.5),
          y: clamp01(Number(rec.y) + delta, 0.5),
        };
      }
      return pt;
    });
  }

  return next;
}

export function snapCoord(value: number, step = DEFAULT_GRID_STEP): number {
  const safeStep = Number.isFinite(step) && step > 0 ? step : DEFAULT_GRID_STEP;
  if (!Number.isFinite(value)) return 0.5;
  const snapped = Math.round(value / safeStep) * safeStep;
  return clamp01(snapped, 0.5);
}

export function snapPoint(
  x: number,
  y: number,
  enabled: boolean,
  step = DEFAULT_GRID_STEP
): [number, number] {
  if (!enabled) return [clamp01(x, 0.5), clamp01(y, 0.5)];
  return [snapCoord(x, step), snapCoord(y, step)];
}

export function computeAlignmentGuides(
  items: Pick<TvpItem, 'id' | 'kind' | 'visible' | 'payload'>[],
  activeX: number,
  activeY: number,
  threshold = DEFAULT_ALIGN_THRESHOLD
): AlignmentGuide[] {
  const guides: AlignmentGuide[] = [];
  const seen = new Set<string>();

  const checkAxis = (axis: 'x' | 'y', target: number, candidate: number, label?: string): void => {
    if (!Number.isFinite(candidate)) return;
    if (Math.abs(target - candidate) <= threshold) {
      const key = `${axis}:${candidate.toFixed(3)}`;
      if (!seen.has(key)) {
        seen.add(key);
        guides.push({ axis, pos: candidate, label });
      }
    }
  };

  checkAxis('x', activeX, 0.5, 'center');
  checkAxis('y', activeY, 0.5, 'center');

  for (const item of items) {
    if (!item.visible) continue;
    const x = Number(item.payload.x);
    const y = Number(item.payload.y);
    if (Number.isFinite(x)) checkAxis('x', activeX, x);
    if (Number.isFinite(y)) checkAxis('y', activeY, y);
  }

  return guides;
}

export function escapeXml(raw: string): string {
  return raw
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&apos;');
}

function normalizedFreehandPoints(payload: Record<string, unknown>, w: number, h: number): string {
  const raw = payload.points;
  if (!Array.isArray(raw)) return '';
  const coords: string[] = [];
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
      coords.push(
        `${(Math.max(0, Math.min(1, x)) * w).toFixed(1)},${(Math.max(0, Math.min(1, y)) * h).toFixed(1)}`
      );
    }
  }
  return coords.join(' ');
}

export function buildPlane1Svg(items: TvpItem[], width = 1000, height = 600): string {
  const parts: string[] = [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${height}" width="${width}" height="${height}">`,
    `<rect width="${width}" height="${height}" fill="#0a0d12" />`,
  ];

  for (const item of items) {
    if (!item.visible) continue;
    const x = clamp01(Number(item.payload.x), 0.3) * width;
    const y = clamp01(Number(item.payload.y), 0.3) * height;
    const color = escapeXml(item.color || '#58a6ff');
    const author = escapeXml(item.author || 'agent');
    const title = escapeXml(item.title || item.kind);

    if (item.kind === 'rect' || item.kind === 'highlight') {
      const w = (Number(item.payload.w) || 0.2) * width;
      const h = (Number(item.payload.h) || 0.14) * height;
      const fillAlpha = item.kind === 'highlight' ? '33' : '18';
      parts.push(
        `<rect x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${w.toFixed(1)}" height="${h.toFixed(1)}" rx="6" fill="${color}${fillAlpha}" stroke="${color}" stroke-width="2.5" />`
      );
      parts.push(
        `<text x="${(x + 8).toFixed(1)}" y="${Math.max(18, y - 6).toFixed(1)}" fill="${color}" font-family="sans-serif" font-size="14" font-weight="600">[${author}] ${title}</text>`
      );
    } else if (item.kind === 'arrow') {
      const x2 = clamp01(Number(item.payload.x2), 0.48) * width;
      const y2 = clamp01(Number(item.payload.y2), 0.28) * height;
      parts.push(
        `<line x1="${x.toFixed(1)}" y1="${y.toFixed(1)}" x2="${x2.toFixed(1)}" y2="${y2.toFixed(1)}" stroke="${color}" stroke-width="3" stroke-linecap="round" />`
      );
      parts.push(`<circle cx="${x2.toFixed(1)}" cy="${y2.toFixed(1)}" r="5" fill="${color}" />`);
      parts.push(
        `<text x="${x.toFixed(1)}" y="${(y + 18).toFixed(1)}" fill="${color}" font-family="sans-serif" font-size="13" font-weight="600">${title}</text>`
      );
    } else if (item.kind === 'freehand') {
      const pts = normalizedFreehandPoints(item.payload, width, height);
      if (!pts) continue;
      const sw = Math.max(2, Math.min(12, Number(item.payload.strokeWidth) || 3.5));
      if (item.payload.closed) {
        parts.push(
          `<polygon points="${pts}" fill="${color}22" stroke="${color}" stroke-width="${sw}" stroke-linecap="round" stroke-linejoin="round" />`
        );
      } else {
        parts.push(
          `<polyline points="${pts}" fill="none" stroke="${color}" stroke-width="${sw}" stroke-linecap="round" stroke-linejoin="round" />`
        );
      }
    } else if (item.kind === 'label') {
      parts.push(`<g transform="translate(${x.toFixed(1)}, ${y.toFixed(1)})">`);
      parts.push(
        `<rect x="0" y="-16" width="210" height="28" rx="6" fill="#0d1117e6" stroke="${color}" stroke-width="1.5" />`
      );
      parts.push(
        `<text x="10" y="3" fill="${color}" font-family="sans-serif" font-size="13" font-weight="600">${author}: ${title.slice(0, 26)}</text>`
      );
      parts.push(`</g>`);
    } else {
      parts.push(`<g transform="translate(${x.toFixed(1)}, ${y.toFixed(1)})">`);
      parts.push(
        `<polygon points="0,0 0,24 7,18 14,26 18,23 11,15 19,14" fill="${color}" stroke="#0b0e12" stroke-width="1.5" />`
      );
      parts.push(`<rect x="20" y="6" width="160" height="22" rx="11" fill="${color}" />`);
      parts.push(
        `<text x="30" y="21" fill="#0b0e12" font-family="sans-serif" font-size="12" font-weight="700">${author} · ${title.slice(0, 18)}</text>`
      );
      parts.push(`</g>`);
    }
  }

  parts.push('</svg>');
  return parts.join('\n');
}

export function buildCardSnapshotSvg(opts: {
  kind: string;
  title: string;
  author: string;
  color: string;
  payload: Record<string, unknown>;
}): string {
  const width = 560;
  const height = 280;
  const color = escapeXml(opts.color || '#58a6ff');
  const title = escapeXml(opts.title || 'TVP Visual');
  const kind = escapeXml(opts.kind);
  const author = escapeXml(opts.author);
  const lines: string[] = [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${height}" width="${width}" height="${height}">`,
    `<rect width="${width}" height="${height}" rx="12" fill="#13171d" stroke="#30363d" stroke-width="1.5" />`,
    `<circle cx="24" cy="28" r="5" fill="${color}" />`,
    `<text x="38" y="33" fill="#e6edf3" font-family="sans-serif" font-size="14" font-weight="700">${title}</text>`,
    `<text x="${width - 20}" y="32" text-anchor="end" fill="#8b949e" font-family="monospace" font-size="11">${kind} · ${author}</text>`,
    `<line x1="18" y1="48" x2="${width - 18}" y2="48" stroke="#21262d" stroke-width="1" />`,
  ];

  const rawBars = Array.isArray(opts.payload.bars)
    ? opts.payload.bars
    : Array.isArray(opts.payload.series)
      ? opts.payload.series
      : [];
  const rawMetrics = Array.isArray(opts.payload.metrics)
    ? opts.payload.metrics
    : Array.isArray(opts.payload.cards)
      ? opts.payload.cards
      : [];

  if (opts.kind === 'bar_chart' && rawBars.length > 0) {
    const items = rawBars
      .filter((b): b is Record<string, unknown> => typeof b === 'object' && b !== null)
      .slice(0, 6);
    const maxVal = Math.max(1, ...items.map((b) => Math.abs(Number(b.value ?? 0) || 0)));
    items.forEach((b, idx) => {
      const y = 78 + idx * 32;
      const val = Number(b.value ?? 0) || 0;
      const barW = Math.max(6, (Math.abs(val) / maxVal) * 320);
      const fill = escapeXml(typeof b.color === 'string' ? b.color : opts.color);
      const lbl = escapeXml(String(b.label ?? '').slice(0, 18));
      lines.push(`<text x="20" y="${y + 12}" fill="#c9d1d9" font-family="sans-serif" font-size="12">${lbl}</text>`);
      lines.push(`<rect x="150" y="${y}" width="320" height="16" rx="4" fill="#21262d" />`);
      lines.push(`<rect x="150" y="${y}" width="${barW.toFixed(1)}" height="16" rx="4" fill="${fill}" />`);
      lines.push(`<text x="480" y="${y + 12}" fill="#e6edf3" font-family="monospace" font-size="11">${escapeXml(String(val))}</text>`);
    });
  } else if ((opts.kind === 'metric_grid' || opts.kind === 'dashboard') && rawMetrics.length > 0) {
    const items = rawMetrics
      .filter((m): m is Record<string, unknown> => typeof m === 'object' && m !== null)
      .slice(0, 6);
    const cols = Math.min(3, Math.max(1, items.length));
    const cardW = (width - 40 - (cols - 1) * 12) / cols;
    items.forEach((m, idx) => {
      const col = idx % cols;
      const row = Math.floor(idx / cols);
      const x = 20 + col * (cardW + 12);
      const y = 70 + row * 90;
      lines.push(`<rect x="${x.toFixed(1)}" y="${y}" width="${cardW.toFixed(1)}" height="76" rx="8" fill="#1b222c" stroke="#30363d" />`);
      lines.push(`<text x="${(x + 12).toFixed(1)}" y="${y + 24}" fill="#8b949e" font-family="sans-serif" font-size="11">${escapeXml(String(m.label ?? '').slice(0, 20))}</text>`);
      lines.push(`<text x="${(x + 12).toFixed(1)}" y="${y + 54}" fill="#e6edf3" font-family="monospace" font-size="20" font-weight="700">${escapeXml(String(m.value ?? ''))}</text>`);
    });
  } else {
    const preview = escapeXml(JSON.stringify(opts.payload, null, 2).slice(0, 420)).split('\n').slice(0, 10);
    preview.forEach((ln, idx) => {
      lines.push(
        `<text x="20" y="${76 + idx * 18}" fill="#c9d1d9" font-family="monospace" font-size="11">${ln}</text>`
      );
    });
  }

  lines.push('</svg>');
  return lines.join('\n');
}

export function triggerFileDownload(filename: string, content: string | Blob, mimeType: string): void {
  if (typeof document === 'undefined' || typeof URL === 'undefined') return;
  const blob = content instanceof Blob ? content : new Blob([content], { type: mimeType });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  URL.revokeObjectURL(url);
}

export async function rasterizeSvgToPng(
  svgString: string,
  width = 1000,
  height = 600
): Promise<Blob> {
  const svgBlob = new Blob([svgString], { type: 'image/svg+xml;charset=utf-8' });
  const url = URL.createObjectURL(svgBlob);
  try {
    const img = await new Promise<HTMLImageElement>((resolve, reject) => {
      const el = new Image();
      el.onload = () => resolve(el);
      el.onerror = () => reject(new Error('Failed to load SVG into image renderer.'));
      el.src = url;
    });
    const canvas = document.createElement('canvas');
    canvas.width = width;
    canvas.height = height;
    const ctx = canvas.getContext('2d');
    if (!ctx) throw new Error('Canvas 2D context unavailable.');
    ctx.fillStyle = '#0d1117';
    ctx.fillRect(0, 0, width, height);
    ctx.drawImage(img, 0, 0, width, height);
    return await new Promise<Blob>((resolve, reject) => {
      canvas.toBlob(
        (blob) => (blob ? resolve(blob) : reject(new Error('PNG encoding failed.'))),
        'image/png'
      );
    });
  } finally {
    URL.revokeObjectURL(url);
  }
}

export function slugifyFilename(title: string, fallback = 'tvp-visual'): string {
  const cleaned = title
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 48);
  return cleaned || fallback;
}

export function loadSavedLayouts(workspace: string): TvpLayoutSnapshot[] {
  if (!hasStorage() || !workspace) return [];
  try {
    const raw = window.localStorage.getItem(`${LAYOUTS_KEY_PREFIX}${workspace}`);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.slice(0, MAX_SAVED_LAYOUTS) as TvpLayoutSnapshot[];
  } catch {
    return [];
  }
}

export function saveLayouts(workspace: string, layouts: TvpLayoutSnapshot[]): void {
  if (!hasStorage() || !workspace) return;
  try {
    window.localStorage.setItem(
      `${LAYOUTS_KEY_PREFIX}${workspace}`,
      JSON.stringify(layouts.slice(0, MAX_SAVED_LAYOUTS))
    );
  } catch {
    // ignore quota errors
  }
}

export function createLayoutSnapshot(
  name: string,
  plane1: TvpItem[],
  plane2: TvpItem[]
): TvpLayoutSnapshot {
  const toSnap = (item: TvpItem): TvpLayoutItemSnapshot => ({
    id: item.id,
    plane: item.plane,
    kind: item.kind,
    author: item.author,
    title: item.title,
    color: item.color,
    windowAnchor: item.windowAnchor,
    payload: clonePayload(item.payload),
    visible: item.visible,
  });

  return {
    id: createGroupId('layout'),
    name: name.trim().slice(0, 60) || 'Untitled layout',
    savedAt: new Date().toISOString(),
    plane1: plane1.map(toSnap),
    plane2: plane2.map(toSnap),
  };
}

export function loadMutedAgents(): Record<string, boolean> {
  if (!hasStorage()) return {};
  try {
    const raw = window.localStorage.getItem(MUTED_AGENTS_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return {};
    return parsed as Record<string, boolean>;
  } catch {
    return {};
  }
}

export function saveMutedAgents(muted: Record<string, boolean>): void {
  if (!hasStorage()) return;
  try {
    window.localStorage.setItem(MUTED_AGENTS_KEY, JSON.stringify(muted));
  } catch {
    // ignore quota errors
  }
}

export function isAgentMuted(muted: Record<string, boolean>, author: string): boolean {
  return muted[author.toLowerCase()] === true;
}
