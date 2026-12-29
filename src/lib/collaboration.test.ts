import { describe, expect, it } from 'vitest';
import {
  appendTaskHistory,
  buildDelegationTree,
  buildTaskDependencyGraph,
  emptyTaskMeta,
  flattenDelegationTree,
  sanitizeLabel,
} from './collaboration';
import type { TaskItem, Turn } from './types';

function makeTurn(overrides: Partial<Turn>): Turn {
  return {
    id: overrides.id ?? 't1',
    author: overrides.author ?? 'user',
    body: overrides.body ?? 'Hello',
    parentId: overrides.parentId ?? null,
    targets: overrides.targets ?? ['gemini'],
    createdAt: overrides.createdAt ?? '2026-12-23T10:00:00Z',
    status: overrides.status ?? 'done',
    requestId: null,
    model: null,
    error: null,
    usage: overrides.usage ?? null,
    activities: overrides.activities ?? [],
  };
}

function makeTask(overrides: Partial<TaskItem>): TaskItem {
  return {
    id: overrides.id ?? 'task-1',
    workspace: '/repo',
    title: overrides.title ?? 'Task',
    description: '',
    status: overrides.status ?? 'todo',
    priority: overrides.priority ?? 'medium',
    owner: overrides.owner ?? 'gemini',
    reviewer: null,
    reviewStatus: 'none',
    reviewNotes: '',
    dependencies: overrides.dependencies ?? [],
    files: [],
    verifications: [],
    createdAt: '2026-12-23T10:00:00Z',
    updatedAt: '2026-12-23T10:00:00Z',
  };
}

describe('collaboration helpers', () => {
  it('sanitizes task labels consistently', () => {
    expect(sanitizeLabel('  #Frontend UI  ')).toBe('frontend-ui');
    expect(sanitizeLabel('   ')).toBe('');
  });

  it('builds a nested delegation tree and identifies private consultations', () => {
    const turns: Turn[] = [
      makeTurn({ id: 'u1', author: 'user', body: 'Plan Phase 3', targets: ['gemini'] }),
      makeTurn({
        id: 'g1',
        author: 'gemini',
        parentId: 'u1',
        body: 'Consulting codex',
        targets: ['codex'],
        activities: [
          {
            id: 'a1',
            kind: 'tool',
            title: 'invoke_peer codex',
            status: 'succeeded',
            output: '',
            startedAt: '2026-12-23T10:00:01Z',
          },
        ],
      }),
      makeTurn({
        id: 'c1',
        author: 'codex',
        parentId: 'g1',
        body: 'Looks solid.',
        targets: ['gemini'],
      }),
    ];

    const roots = buildDelegationTree(turns);
    expect(roots).toHaveLength(1);
    expect(roots[0].depth).toBe(0);
    expect(roots[0].children[0].isConsultation).toBe(true);
    expect(roots[0].children[0].isPrivate).toBe(true);
    expect(roots[0].children[0].children[0].depth).toBe(2);

    const flat = flattenDelegationTree(roots);
    expect(flat.map((n) => n.turnId)).toEqual(['u1', 'g1', 'c1']);
  });

  it('computes dependency edges, blocked tasks, and ready tasks', () => {
    const tasks: TaskItem[] = [
      makeTask({ id: 'a', title: 'Core API', status: 'done' }),
      makeTask({ id: 'b', title: 'UI View', status: 'todo', dependencies: ['a'] }),
      makeTask({ id: 'c', title: 'E2E Test', status: 'todo', dependencies: ['b'] }),
    ];

    const graph = buildTaskDependencyGraph(tasks);
    expect(graph.edges).toHaveLength(2);
    expect(graph.edges[0].satisfied).toBe(true);
    expect(graph.edges[1].satisfied).toBe(false);
    expect(graph.blockedIds).toEqual(['c']);
    expect(graph.readyIds).toEqual(['b']);
    expect(graph.rootIds).toEqual(['a']);
  });

  it('bounds task history length', () => {
    let meta = emptyTaskMeta();
    for (let i = 0; i < 40; i += 1) {
      meta = appendTaskHistory(meta, 'gemini', `Action ${i}`);
    }
    expect(meta.history).toHaveLength(30);
    expect(meta.history[0].action).toBe('Action 39');
  });
});
