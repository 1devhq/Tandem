import type { ApprovalMode, TaskItem, Turn } from './types';

export interface AgentRolePreset {
  id: string;
  name: string;
  description: string;
  defaultEffort: string;
  verbosity: 'concise' | 'balanced' | 'detailed';
  consultationBudget: number;
  instructions: string;
}

export interface TeamPreset {
  id: string;
  name: string;
  description: string;
  participants: string[];
  sequential: boolean;
  approval: ApprovalMode;
  maxPeerCalls: number;
  builtin?: boolean;
}

export interface DelegationNode {
  turnId: string;
  parentId: string | null;
  author: string;
  targets: string[];
  status: string;
  createdAt: string;
  depth: number;
  activityCount: number;
  totalTokens: number;
  preview: string;
  isConsultation: boolean;
  isPrivate: boolean;
  children: DelegationNode[];
}

export interface SubtaskItem {
  id: string;
  text: string;
  done: boolean;
}

export interface TaskHistoryEntry {
  id: string;
  at: string;
  actor: string;
  action: string;
}

export interface TaskLocalMeta {
  labels: string[];
  subtasks: SubtaskItem[];
  archived: boolean;
  history: TaskHistoryEntry[];
}

export interface TaskTemplate {
  id: string;
  name: string;
  titlePrefix: string;
  description: string;
  priority: TaskItem['priority'];
  labels: string[];
  subtasks: string[];
  builtin?: boolean;
}

export interface TaskDepEdge {
  fromId: string;
  fromTitle: string;
  toId: string;
  toTitle: string;
  satisfied: boolean;
}

export interface TaskDependencyGraph {
  edges: TaskDepEdge[];
  blockedIds: string[];
  readyIds: string[];
  rootIds: string[];
}

const TEAMS_STORAGE_KEY = 'tandem.collaboration.teams.v1';
const COLLAB_PAUSED_KEY = 'tandem.collaboration.paused.v1';
const TASK_META_STORAGE_KEY = 'tandem.tasks.meta.v1';
const TASK_TEMPLATES_STORAGE_KEY = 'tandem.tasks.templates.v1';
const MAX_HISTORY_PER_TASK = 30;

export const DEFAULT_ROLE_PRESETS: AgentRolePreset[] = [
  {
    id: 'architect',
    name: 'Architect',
    description: 'System design, boundaries, trade-offs, and migration safety.',
    defaultEffort: 'high',
    verbosity: 'balanced',
    consultationBudget: 3,
    instructions:
      'Focus on architecture, invariants, minimal interfaces, and backward compatibility. Flag risks before suggesting edits.',
  },
  {
    id: 'implementer',
    name: 'Implementer',
    description: 'Focused edits, clean conventions, and targeted verification.',
    defaultEffort: 'medium',
    verbosity: 'concise',
    consultationBudget: 2,
    instructions:
      'Make minimal, idiomatic edits that match repository conventions. Verify changes with relevant checks and report exact results.',
  },
  {
    id: 'reviewer',
    name: 'Reviewer',
    description: 'Independent code review, bug detection, and security checks.',
    defaultEffort: 'high',
    verbosity: 'concise',
    consultationBudget: 2,
    instructions:
      'Review read-only for correctness, edge cases, regressions, and security issues. Cite exact file paths and line numbers.',
  },
  {
    id: 'researcher',
    name: 'Researcher',
    description: 'Codebase mapping, upstream docs, and evidence-backed answers.',
    defaultEffort: 'medium',
    verbosity: 'balanced',
    consultationBudget: 2,
    instructions:
      'Gather facts from source files and primary docs. Summarize findings concisely with citations and clear open questions.',
  },
  {
    id: 'qa',
    name: 'QA Verifier',
    description: 'Reproduce failures, run test matrices, and validate UX states.',
    defaultEffort: 'medium',
    verbosity: 'concise',
    consultationBudget: 1,
    instructions:
      'Check edge cases, empty/error states, accessibility labels, and regression coverage. Never claim unrun checks passed.',
  },
];

export const DEFAULT_TEAM_PRESETS: TeamPreset[] = [
  {
    id: 'duo-codex-gemini',
    name: 'Duo: Codex + Gemini',
    description: 'Balanced pair for coding and rapid synthesis.',
    participants: ['codex', 'gemini'],
    sequential: true,
    approval: 'manual',
    maxPeerCalls: 2,
    builtin: true,
  },
  {
    id: 'trio-full',
    name: 'Full Trio',
    description: 'Codex, Gemini, and Claude for cross-checked reviews.',
    participants: ['codex', 'gemini', 'claude'],
    sequential: true,
    approval: 'manual',
    maxPeerCalls: 2,
    builtin: true,
  },
  {
    id: 'solo-gemini',
    name: 'Solo Gemini',
    description: 'Fast single-agent loop with zero peer delegation.',
    participants: ['gemini'],
    sequential: false,
    approval: 'manual',
    maxPeerCalls: 0,
    builtin: true,
  },
];

export const DEFAULT_TASK_TEMPLATES: TaskTemplate[] = [
  {
    id: 'tpl-feature',
    name: 'Feature Implementation',
    titlePrefix: 'Feat: ',
    description: 'Define scope, implement cleanly, add tests, and verify build.',
    priority: 'medium',
    labels: ['feature'],
    subtasks: ['Confirm requirements & scope', 'Implement changes', 'Add unit tests', 'Run check/build'],
    builtin: true,
  },
  {
    id: 'tpl-bugfix',
    name: 'Bug Fix & Regression',
    titlePrefix: 'Fix: ',
    description: 'Reproduce the issue, identify root cause, fix minimally, and add regression test.',
    priority: 'high',
    labels: ['bug'],
    subtasks: ['Reproduce issue', 'Find root cause', 'Apply minimal fix', 'Verify with test'],
    builtin: true,
  },
  {
    id: 'tpl-review',
    name: 'Code Review & Audit',
    titlePrefix: 'Review: ',
    description: 'Read-only audit for correctness, edge cases, security, and maintainability.',
    priority: 'medium',
    labels: ['review', 'security'],
    subtasks: ['Inspect changed files', 'Check edge cases & tests', 'Document findings'],
    builtin: true,
  },
  {
    id: 'tpl-docs',
    name: 'Docs / Release Prep',
    titlePrefix: 'Docs: ',
    description: 'Update user docs, changelog, and release checklist.',
    priority: 'low',
    labels: ['docs'],
    subtasks: ['Update docs', 'Verify links & commands', 'Final pass'],
    builtin: true,
  },
];

function safeParseJson<T>(raw: string | null, fallback: T): T {
  if (!raw) return fallback;
  try {
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

export function sanitizeLabel(raw: string): string {
  return raw.trim().toLowerCase().replace(/^#+/, '').replace(/\s+/g, '-').slice(0, 32);
}

function getStorage(): Storage | null {
  try {
    if (typeof window === 'undefined' || !window.localStorage) return null;
    if (typeof window.localStorage.getItem !== 'function') return null;
    return window.localStorage;
  } catch {
    return null;
  }
}

export function loadTeamPresets(): TeamPreset[] {
  const storage = getStorage();
  if (!storage) return [...DEFAULT_TEAM_PRESETS];
  const custom = safeParseJson<TeamPreset[]>(storage.getItem(TEAMS_STORAGE_KEY), []);
  const validCustom = Array.isArray(custom)
    ? custom.filter((t) => t && typeof t.id === 'string' && typeof t.name === 'string' && Array.isArray(t.participants))
    : [];
  return [...DEFAULT_TEAM_PRESETS, ...validCustom];
}

export function saveCustomTeamPresets(teams: TeamPreset[]): void {
  const storage = getStorage();
  if (!storage) return;
  const custom = teams.filter((t) => !t.builtin);
  storage.setItem(TEAMS_STORAGE_KEY, JSON.stringify(custom));
}

export function loadCollabPaused(): boolean {
  const storage = getStorage();
  if (!storage) return false;
  return storage.getItem(COLLAB_PAUSED_KEY) === 'true';
}

export function saveCollabPaused(paused: boolean): void {
  const storage = getStorage();
  if (!storage) return;
  storage.setItem(COLLAB_PAUSED_KEY, paused ? 'true' : 'false');
}

export function loadTaskTemplates(): TaskTemplate[] {
  const storage = getStorage();
  if (!storage) return [...DEFAULT_TASK_TEMPLATES];
  const custom = safeParseJson<TaskTemplate[]>(storage.getItem(TASK_TEMPLATES_STORAGE_KEY), []);
  const valid = Array.isArray(custom)
    ? custom.filter((t) => t && typeof t.id === 'string' && typeof t.name === 'string')
    : [];
  return [...DEFAULT_TASK_TEMPLATES, ...valid];
}

export function saveCustomTaskTemplates(templates: TaskTemplate[]): void {
  const storage = getStorage();
  if (!storage) return;
  const custom = templates.filter((t) => !t.builtin);
  storage.setItem(TASK_TEMPLATES_STORAGE_KEY, JSON.stringify(custom));
}

export function emptyTaskMeta(): TaskLocalMeta {
  return { labels: [], subtasks: [], archived: false, history: [] };
}

export function loadAllTaskMeta(): Record<string, TaskLocalMeta> {
  const storage = getStorage();
  if (!storage) return {};
  const raw = safeParseJson<Record<string, Partial<TaskLocalMeta>>>(
    storage.getItem(TASK_META_STORAGE_KEY),
    {}
  );
  if (!raw || typeof raw !== 'object') return {};
  const out: Record<string, TaskLocalMeta> = {};
  for (const [id, entry] of Object.entries(raw)) {
    if (!entry || typeof entry !== 'object') continue;
    out[id] = {
      labels: Array.isArray(entry.labels)
        ? Array.from(new Set(entry.labels.map((l) => sanitizeLabel(String(l))).filter(Boolean)))
        : [],
      subtasks: Array.isArray(entry.subtasks)
        ? entry.subtasks
            .filter((s) => s && typeof s.id === 'string' && typeof s.text === 'string')
            .map((s) => ({ id: s.id, text: s.text, done: Boolean(s.done) }))
        : [],
      archived: Boolean(entry.archived),
      history: Array.isArray(entry.history) ? entry.history.slice(0, MAX_HISTORY_PER_TASK) : [],
    };
  }
  return out;
}

export function saveAllTaskMeta(meta: Record<string, TaskLocalMeta>): void {
  const storage = getStorage();
  if (!storage) return;
  storage.setItem(TASK_META_STORAGE_KEY, JSON.stringify(meta));
}

export function appendTaskHistory(
  meta: TaskLocalMeta,
  actor: string,
  action: string,
  at = new Date().toISOString()
): TaskLocalMeta {
  const entry: TaskHistoryEntry = {
    id: `h-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
    at,
    actor: actor || 'user',
    action,
  };
  return {
    ...meta,
    history: [entry, ...meta.history].slice(0, MAX_HISTORY_PER_TASK),
  };
}

export function buildDelegationTree(turns: Turn[]): DelegationNode[] {
  const nodeMap = new Map<string, DelegationNode>();
  for (const turn of turns) {
    const cleanBody = (turn.body || '').replace(/\s+/g, ' ').trim();
    const isConsultation =
      turn.author !== 'user' &&
      (turn.targets.some((t) => t !== 'user' && t !== turn.author) ||
        (turn.activities ?? []).some((a) => /peer|consult|invoke/i.test(`${a.kind} ${a.title}`)));
    const isPrivate =
      turn.targets.length > 0 &&
      turn.targets.every((t) => t !== 'user') &&
      turn.author !== 'user';

    nodeMap.set(turn.id, {
      turnId: turn.id,
      parentId: turn.parentId,
      author: turn.author,
      targets: [...turn.targets],
      status: turn.status,
      createdAt: turn.createdAt,
      depth: 0,
      activityCount: turn.activities?.length ?? 0,
      totalTokens: turn.usage?.totalTokens ?? 0,
      preview: cleanBody.length > 96 ? `${cleanBody.slice(0, 95)}…` : cleanBody || '(empty)',
      isConsultation,
      isPrivate,
      children: [],
    });
  }

  const roots: DelegationNode[] = [];
  for (const node of nodeMap.values()) {
    const parent = node.parentId ? nodeMap.get(node.parentId) : undefined;
    if (parent && parent !== node) {
      parent.children.push(node);
    } else {
      roots.push(node);
    }
  }

  const assignDepth = (nodes: DelegationNode[], depth: number): void => {
    for (const n of nodes) {
      n.depth = depth;
      assignDepth(n.children, depth + 1);
    }
  };
  assignDepth(roots, 0);
  return roots;
}

export function flattenDelegationTree(roots: DelegationNode[]): DelegationNode[] {
  const out: DelegationNode[] = [];
  const visit = (nodes: DelegationNode[]): void => {
    for (const n of nodes) {
      out.push(n);
      visit(n.children);
    }
  };
  visit(roots);
  return out;
}

export function buildTaskDependencyGraph(tasks: TaskItem[]): TaskDependencyGraph {
  const byId = new Map(tasks.map((t) => [t.id, t]));
  const edges: TaskDepEdge[] = [];
  const blockedSet = new Set<string>();
  const readyIds: string[] = [];
  const rootIds: string[] = [];

  for (const task of tasks) {
    if (task.dependencies.length === 0) {
      rootIds.push(task.id);
    }
    let blocked = false;
    for (const depId of task.dependencies) {
      const dep = byId.get(depId);
      const satisfied = dep ? dep.status === 'done' : false;
      if (!satisfied) blocked = true;
      edges.push({
        fromId: depId,
        fromTitle: dep?.title ?? depId.slice(0, 8),
        toId: task.id,
        toTitle: task.title,
        satisfied,
      });
    }
    if (blocked && task.status !== 'done') {
      blockedSet.add(task.id);
    } else if (task.status === 'todo') {
      readyIds.push(task.id);
    }
  }

  return {
    edges,
    blockedIds: Array.from(blockedSet),
    readyIds,
    rootIds,
  };
}
