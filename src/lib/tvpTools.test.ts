import { describe, expect, it } from 'vitest';
import {
  buildCardSnapshotSvg,
  buildDuplicatePayload,
  buildPlane1Svg,
  computeAlignmentGuides,
  createLayoutSnapshot,
  escapeXml,
  getItemGroupId,
  isItemLocked,
  slugifyFilename,
  snapCoord,
  snapPoint,
} from './tvpTools';
import type { TvpItem } from './types';

function makeItem(overrides: Partial<TvpItem> = {}): TvpItem {
  return {
    id: 'item-1',
    workspace: '/tmp/workspace',
    plane: 1,
    kind: 'rect',
    author: 'gemini',
    title: 'Header <box>',
    color: '#56d364',
    windowAnchor: null,
    payload: { x: 0.2, y: 0.3, w: 0.25, h: 0.15 },
    visible: true,
    createdAt: '2026-12-23T00:00:00Z',
    updatedAt: '2026-12-23T00:00:00Z',
    ...overrides,
  };
}

describe('tvpTools', () => {
  it('detects locked state and group ids safely', () => {
    expect(isItemLocked(makeItem())).toBe(false);
    expect(isItemLocked(makeItem({ payload: { locked: true } }))).toBe(true);
    expect(getItemGroupId(makeItem())).toBeNull();
    expect(getItemGroupId(makeItem({ payload: { groupId: ' grp-1 ' } }))).toBe('grp-1');
  });

  it('duplicates payloads with offset and strips lock', () => {
    const dup = buildDuplicatePayload(
      makeItem({
        payload: { x: 0.2, y: 0.3, x2: 0.5, y2: 0.6, locked: true, points: [[0.1, 0.2], [0.98, 0.99]] },
      }),
      0.05
    );
    expect(dup.locked).toBeUndefined();
    expect(dup.x).toBe(0.25);
    expect(dup.y).toBe(0.35);
    expect(dup.x2).toBe(0.55);
    expect(dup.y2).toBe(0.65);
    expect(dup.points).toEqual([
      [0.15, 0.25],
      [0.99, 0.99],
    ]);
  });

  it('snaps coordinates to normalized grid when enabled', () => {
    expect(snapCoord(0.23, 0.05)).toBe(0.25);
    expect(snapCoord(0.001, 0.05)).toBe(0.01);
    expect(snapPoint(0.23, 0.48, true, 0.05)).toEqual([0.25, 0.5]);
    expect(snapPoint(0.23, 0.48, false, 0.05)).toEqual([0.23, 0.48]);
  });

  it('computes center and item alignment guides', () => {
    const items = [makeItem({ payload: { x: 0.2, y: 0.7 } })];
    const guides = computeAlignmentGuides(items, 0.205, 0.502, 0.015);
    expect(guides).toEqual([
      { axis: 'y', pos: 0.5, label: 'center' },
      { axis: 'x', pos: 0.2, label: undefined },
    ]);
  });

  it('exports XML-escaped Plane 1 and card snapshot SVGs', () => {
    expect(escapeXml('a<b>c&"d"')).toBe('a&lt;b&gt;c&amp;&quot;d&quot;');
    const svg = buildPlane1Svg([makeItem()]);
    expect(svg).toContain('<svg xmlns="http://www.w3.org/2000/svg"');
    expect(svg).toContain('Header &lt;box&gt;');
    expect(svg).not.toContain('<box>');

    const hiddenSvg = buildPlane1Svg([makeItem({ visible: false })]);
    expect(hiddenSvg).not.toContain('Header');

    const cardSvg = buildCardSnapshotSvg({
      kind: 'bar_chart',
      title: 'Tokens & Usage',
      author: 'gemini',
      color: '#56d364',
      payload: { bars: [{ label: 'Compact', value: 42 }] },
    });
    expect(cardSvg).toContain('Tokens &amp; Usage');
    expect(cardSvg).toContain('Compact');
  });

  it('creates cloned layout snapshots and safe filenames', () => {
    const snap = createLayoutSnapshot('Review Layout', [makeItem()], []);
    expect(snap.name).toBe('Review Layout');
    expect(snap.plane1).toHaveLength(1);
    expect(slugifyFilename('My Chart: v2 / Final!')).toBe('my-chart-v2-final');
  });
});
