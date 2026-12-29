<script lang="ts">
  import {
    appendTaskHistory,
    buildTaskDependencyGraph,
    emptyTaskMeta,
    loadAllTaskMeta,
    loadTaskTemplates,
    sanitizeLabel,
    saveAllTaskMeta,
    type TaskLocalMeta,
    type TaskTemplate,
  } from '../lib/collaboration';
  import { formatTimestamp } from '../lib/format';
  import type { TandemStore } from '../lib/store.svelte';
  import type { LockMode, ReviewStatus, TaskItem, TaskPriority, TaskStatus } from '../lib/types';

  let { store }: { store: TandemStore } = $props();

  type ViewMode = 'list' | 'kanban' | 'deps';
  const KANBAN_COLS: { status: TaskStatus; label: string }[] = [
    { status: 'todo', label: 'Todo' },
    { status: 'in_progress', label: 'In Progress' },
    { status: 'in_review', label: 'In Review' },
    { status: 'blocked', label: 'Blocked' },
    { status: 'done', label: 'Done' },
  ];

  let viewMode = $state<ViewMode>('list');
  let taskMetaMap = $state<Record<string, TaskLocalMeta>>(loadAllTaskMeta());
  const templates = $state<TaskTemplate[]>(loadTaskTemplates());
  let selectedTemplateId = $state('');
  let pendingTemplateSubtasks = $state<string[]>([]);
  let pendingTemplateLabels = $state<string[]>([]);

  let newTitle = $state('');
  let newDesc = $state('');
  let newPriority = $state<TaskPriority>('medium');
  let newOwner = $state('gemini');
  let newFiles = $state('');
  let newLabels = $state('');
  let newDepId = $state('');

  let resPath = $state('');
  let resOwner = $state('gemini');
  let resLockMode = $state<LockMode>('soft');
  let resTtl = $state(20);
  let resReason = $state('');
  let resTaskId = $state('');

  let statusFilter = $state<'all' | TaskStatus>('all');
  let ownerFilter = $state<string>('all');
  let labelFilter = $state<string>('all');
  let showArchived = $state(false);
  let completionNotice = $state<string | null>(null);

  let verTaskId = $state<string | null>(null);
  let verCommand = $state('');
  let verSummary = $state('');
  let verPassed = $state(true);

  let expandedHistory = $state<Record<string, boolean>>({});
  let subtaskDrafts = $state<Record<string, string>>({});
  let labelDrafts = $state<Record<string, string>>({});

  const actorOptions = $derived.by(() => {
    const set = new Set<string>(['user', 'gemini', 'codex', 'claude']);
    for (const p of store.providers) set.add(p.id);
    return Array.from(set);
  });

  function getMeta(taskId: string): TaskLocalMeta {
    return taskMetaMap[taskId] ?? emptyTaskMeta();
  }

  function updateMeta(taskId: string, updater: (prev: TaskLocalMeta) => TaskLocalMeta): void {
    const next = { ...taskMetaMap, [taskId]: updater(getMeta(taskId)) };
    taskMetaMap = next;
    saveAllTaskMeta(next);
  }

  function getDoneSubtaskCount(taskId: string): number {
    return getMeta(taskId).subtasks.filter((s) => s.done).length;
  }

  function tasksInStatus(status: TaskStatus): TaskItem[] {
    return filteredTasks.filter((t) => t.status === status);
  }

  const allLabels = $derived.by(() => {
    const set = new Set<string>();
    for (const task of store.tasks) {
      for (const lbl of getMeta(task.id).labels) set.add(lbl);
    }
    return Array.from(set).sort();
  });

  const filteredTasks = $derived.by(() =>
    store.tasks
      .filter((t) => {
        const meta = getMeta(t.id);
        if (!showArchived && meta.archived) return false;
        if (statusFilter !== 'all' && t.status !== statusFilter) return false;
        if (ownerFilter !== 'all') {
          if (ownerFilter === 'unassigned' && t.owner) return false;
          if (ownerFilter !== 'unassigned' && t.owner !== ownerFilter) return false;
        }
        if (labelFilter !== 'all' && !meta.labels.includes(labelFilter)) return false;
        return true;
      })
      .sort((a, b) => {
        const pw = store.priorityWeight(a.priority) - store.priorityWeight(b.priority);
        if (pw !== 0) return pw;
        return b.updatedAt.localeCompare(a.updatedAt);
      })
  );

  const depGraph = $derived.by(() => buildTaskDependencyGraph(store.tasks));

  function taskTitle(id: string): string {
    return store.tasks.find((t) => t.id === id)?.title ?? id.slice(0, 8);
  }

  function isBlockedByDep(task: TaskItem): boolean {
    return task.dependencies.some((depId) => {
      const dep = store.tasks.find((t) => t.id === depId);
      return dep && dep.status !== 'done';
    });
  }

  function applyTemplate(tplId: string): void {
    selectedTemplateId = tplId;
    const tpl = templates.find((t) => t.id === tplId);
    if (!tpl) {
      pendingTemplateSubtasks = [];
      pendingTemplateLabels = [];
      return;
    }
    newTitle = tpl.titlePrefix;
    newDesc = tpl.description;
    newPriority = tpl.priority;
    newLabels = tpl.labels.join(', ');
    pendingTemplateLabels = [...tpl.labels];
    pendingTemplateSubtasks = [...tpl.subtasks];
  }

  async function handleCreateTask(event: Event): Promise<void> {
    event.preventDefault();
    if (!newTitle.trim()) return;
    const files = newFiles
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean);
    const parsedLabels = Array.from(
      new Set(
        [...pendingTemplateLabels, ...newLabels.split(',')]
          .map((s) => sanitizeLabel(s))
          .filter(Boolean)
      )
    );
    const created = await store.createTask({
      title: newTitle.trim(),
      description: newDesc.trim(),
      priority: newPriority,
      owner: newOwner || null,
      dependencies: newDepId ? [newDepId] : [],
      files,
    });
    if (created) {
      if (parsedLabels.length > 0 || pendingTemplateSubtasks.length > 0) {
        updateMeta(created.id, (prev) => {
          const next = {
            ...prev,
            labels: parsedLabels,
            subtasks: pendingTemplateSubtasks.map((text, idx) => ({
              id: `st-${Date.now()}-${idx}`,
              text,
              done: false,
            })),
          };
          return appendTaskHistory(next, newOwner || 'user', 'Created task');
        });
      } else {
        updateMeta(created.id, (prev) => appendTaskHistory(prev, newOwner || 'user', 'Created task'));
      }
      newTitle = '';
      newDesc = '';
      newFiles = '';
      newLabels = '';
      newDepId = '';
      selectedTemplateId = '';
      pendingTemplateLabels = [];
      pendingTemplateSubtasks = [];
    }
  }

  async function changeTaskStatus(task: TaskItem, nextStatus: string): Promise<void> {
    await store.updateTask(task.id, { status: nextStatus });
    updateMeta(task.id, (prev) =>
      appendTaskHistory(prev, task.owner || 'user', `Status → ${nextStatus.replace('_', ' ')}`)
    );
    if (nextStatus === 'done' && task.status !== 'done') {
      completionNotice = `Task completed: "${task.title}"`;
    }
  }

  async function changeTaskOwner(task: TaskItem, nextOwner: string): Promise<void> {
    await store.updateTask(task.id, { owner: nextOwner || null });
    updateMeta(task.id, (prev) =>
      appendTaskHistory(prev, 'user', `Owner → ${nextOwner || 'unassigned'}`)
    );
  }

  function addLabelToTask(taskId: string): void {
    const clean = sanitizeLabel(labelDrafts[taskId] ?? '');
    if (!clean) return;
    updateMeta(taskId, (prev) => {
      if (prev.labels.includes(clean)) return prev;
      return appendTaskHistory({ ...prev, labels: [...prev.labels, clean] }, 'user', `Added #${clean}`);
    });
    labelDrafts = { ...labelDrafts, [taskId]: '' };
  }

  function removeLabelFromTask(taskId: string, label: string): void {
    updateMeta(taskId, (prev) =>
      appendTaskHistory(
        { ...prev, labels: prev.labels.filter((l) => l !== label) },
        'user',
        `Removed #${label}`
      )
    );
  }

  function addSubtask(taskId: string): void {
    const text = (subtaskDrafts[taskId] ?? '').trim();
    if (!text) return;
    updateMeta(taskId, (prev) =>
      appendTaskHistory(
        {
          ...prev,
          subtasks: [...prev.subtasks, { id: `st-${Date.now()}-${Math.random().toString(36).slice(2, 5)}`, text, done: false }],
        },
        'user',
        `Added subtask: ${text}`
      )
    );
    subtaskDrafts = { ...subtaskDrafts, [taskId]: '' };
  }

  function toggleSubtask(taskId: string, subtaskId: string): void {
    updateMeta(taskId, (prev) => ({
      ...prev,
      subtasks: prev.subtasks.map((s) => (s.id === subtaskId ? { ...s, done: !s.done } : s)),
    }));
  }

  function deleteSubtask(taskId: string, subtaskId: string): void {
    updateMeta(taskId, (prev) => ({
      ...prev,
      subtasks: prev.subtasks.filter((s) => s.id !== subtaskId),
    }));
  }

  function toggleArchiveTask(task: TaskItem): void {
    const nextArchived = !getMeta(task.id).archived;
    updateMeta(task.id, (prev) =>
      appendTaskHistory(
        { ...prev, archived: nextArchived },
        'user',
        nextArchived ? 'Archived task' : 'Restored task'
      )
    );
  }

  async function handleReserve(event: Event, overrideHard = false): Promise<void> {
    event.preventDefault();
    if (!resPath.trim()) return;
    const out = await store.reserveFile({
      path: resPath.trim(),
      owner: resOwner,
      taskId: resTaskId || null,
      lockMode: resLockMode,
      ttlMinutes: resTtl,
      reason: resReason.trim(),
      overrideHard,
    });
    if (out) {
      resPath = '';
      resReason = '';
    }
  }

  async function handleAddVerification(event: Event): Promise<void> {
    event.preventDefault();
    if (!verTaskId || !verCommand.trim()) return;
    const targetId = verTaskId;
    const cmd = verCommand.trim();
    const updated = await store.addTaskVerification(
      targetId,
      cmd,
      verPassed,
      verSummary.trim() || (verPassed ? 'Passed' : 'Failed'),
      resOwner
    );
    if (updated) {
      updateMeta(targetId, (prev) =>
        appendTaskHistory(prev, resOwner, `Verification ${verPassed ? 'PASS' : 'FAIL'}: ${cmd}`)
      );
      verTaskId = null;
      verCommand = '';
      verSummary = '';
      verPassed = true;
    }
  }
</script>

<section class="board-shell" aria-label="Shared task board">
  <header class="board-header">
    <div>
      <h2>Shared Task Board</h2>
      <p class="sub">
        Persistent SQLite tasks, Kanban/list/dependency views, labels, checklists, file reservations,
        and verification records.
      </p>
    </div>
    <div class="header-actions">
      <div class="view-switch" role="tablist" aria-label="Task view mode">
        <button
          type="button"
          class={['btn', 'btn-xs', { 'btn-primary': viewMode === 'list' }]}
          onclick={() => (viewMode = 'list')}
        >
          List
        </button>
        <button
          type="button"
          class={['btn', 'btn-xs', { 'btn-primary': viewMode === 'kanban' }]}
          onclick={() => (viewMode = 'kanban')}
        >
          Kanban
        </button>
        <button
          type="button"
          class={['btn', 'btn-xs', { 'btn-primary': viewMode === 'deps' }]}
          onclick={() => (viewMode = 'deps')}
        >
          Dependencies
        </button>
      </div>
      <button
        type="button"
        class="btn btn-xs"
        onclick={() => store.refreshTaskBoard()}
        disabled={store.loadingTasks || !store.workspace}
      >
        {store.loadingTasks ? 'Refreshing…' : 'Refresh'}
      </button>
    </div>
  </header>

  {#if !store.workspace}
    <div class="empty-box">
      <p>Select a local project directory to view or create tasks and file reservations.</p>
      <button type="button" class="btn btn-primary" onclick={() => store.selectWorkspace()}>
        Select Project Directory…
      </button>
    </div>
  {:else}
    {#if completionNotice}
      <div class="alert alert-ok" role="status">
        <span>{completionNotice}</span>
        <button type="button" class="btn btn-ghost btn-xs" onclick={() => (completionNotice = null)}>
          Dismiss
        </button>
      </div>
    {/if}

    {#if store.tasksError}
      <div class="alert alert-error" role="alert" data-testid="tasks-error">
        <span>{store.tasksError}</span>
        <button type="button" class="btn btn-ghost btn-xs" onclick={() => (store.tasksError = null)}>
          Dismiss
        </button>
      </div>
    {/if}

    {#if store.reservationNotice}
      <div class="alert alert-warn" role="status" data-testid="reservation-conflict-notice">
        <span>{store.reservationNotice}</span>
        <button
          type="button"
          class="btn btn-ghost btn-xs"
          onclick={() => (store.reservationNotice = null)}
        >
          Dismiss
        </button>
      </div>
    {/if}

    <div class="board-grid">
      <!-- Left column: Tasks -->
      <div class="tasks-col">
        <form class="card create-form" onsubmit={handleCreateTask} data-testid="task-create-form">
          <div class="form-head">
            <div class="card-title">New Task</div>
            <select
              class="select-xs"
              aria-label="Apply task template"
              value={selectedTemplateId}
              onchange={(e) => applyTemplate(e.currentTarget.value)}
            >
              <option value="">Template…</option>
              {#each templates as tpl (tpl.id)}
                <option value={tpl.id}>{tpl.name}</option>
              {/each}
            </select>
          </div>
          <div class="form-row">
            <input
              type="text"
              class="input"
              data-testid="task-title-input"
              placeholder="Task title (e.g., Wire Claude CLI session resume)"
              bind:value={newTitle}
              required
            />
            <select class="select" aria-label="Priority" bind:value={newPriority}>
              <option value="low">Low</option>
              <option value="medium">Medium</option>
              <option value="high">High</option>
              <option value="urgent">Urgent</option>
            </select>
            <select class="select" aria-label="Owner" bind:value={newOwner}>
              <option value="">Unassigned</option>
              {#each actorOptions as actor (actor)}
                <option value={actor}>{store.getParticipantLabel(actor)}</option>
              {/each}
            </select>
          </div>
          <div class="form-row">
            <input
              type="text"
              class="input"
              placeholder="Description / acceptance criteria (optional)"
              bind:value={newDesc}
            />
            <input
              type="text"
              class="input labels-input"
              placeholder="Labels (comma-separated)"
              bind:value={newLabels}
            />
          </div>
          <div class="form-row">
            <input
              type="text"
              class="input mono"
              placeholder="Relative files (comma-separated, e.g. src/App.svelte)"
              bind:value={newFiles}
            />
            <select class="select" aria-label="Depends on" bind:value={newDepId}>
              <option value="">No dependency</option>
              {#each store.tasks as t (t.id)}
                <option value={t.id}>Depends on: {t.title.slice(0, 32)}</option>
              {/each}
            </select>
            <button type="submit" class="btn btn-primary btn-xs" data-testid="task-create-btn">
              + Add Task
            </button>
          </div>
        </form>

        <div class="filter-bar">
          {#each ['all', 'todo', 'in_progress', 'in_review', 'blocked', 'done'] as st (st)}
            <button
              type="button"
              class={['btn', 'btn-xs', { 'btn-primary': statusFilter === st }]}
              onclick={() => (statusFilter = st as 'all' | TaskStatus)}
            >
              {st === 'all' ? `All (${store.tasks.length})` : `${st.replace('_', ' ')} (${store.taskStatusCount(st as TaskStatus)})`}
            </button>
          {/each}

          <select class="select-xs" aria-label="Filter by agent" bind:value={ownerFilter}>
            <option value="all">All owners</option>
            <option value="unassigned">Unassigned</option>
            {#each actorOptions as actor (actor)}
              <option value={actor}>{store.getParticipantLabel(actor)}</option>
            {/each}
          </select>

          {#if allLabels.length > 0}
            <select class="select-xs" aria-label="Filter by label" bind:value={labelFilter}>
              <option value="all">All labels</option>
              {#each allLabels as lbl (lbl)}
                <option value={lbl}>#{lbl}</option>
              {/each}
            </select>
          {/if}

          <label class="inline-check">
            <input type="checkbox" bind:checked={showArchived} />
            Archived
          </label>
        </div>

        {#if viewMode === 'kanban'}
          <div class="kanban-grid" data-testid="task-kanban">
            {#each KANBAN_COLS as col (col.status)}
              <div class="kanban-col">
                <div class="kanban-head">
                  <span>{col.label}</span>
                  <span class="chip mono">{tasksInStatus(col.status).length}</span>
                </div>
                {#if tasksInStatus(col.status).length === 0}
                  <div class="kanban-empty">Empty</div>
                {:else}
                  {#each tasksInStatus(col.status) as task (task.id)}
                    <div class="kanban-card">
                      <div class="kanban-title">{task.title}</div>
                      <div class="meta-chips">
                        <span class={['badge', { 'badge-err': task.priority === 'urgent', 'badge-warn': task.priority === 'high' }]}>
                          {task.priority}
                        </span>
                        {#if task.owner}
                          <span class="chip">{store.getParticipantLabel(task.owner)}</span>
                        {/if}
                        {#if getMeta(task.id).subtasks.length > 0}
                          <span class="chip mono">
                            {getDoneSubtaskCount(task.id)}/{getMeta(task.id).subtasks.length}
                          </span>
                        {/if}
                      </div>
                      <select
                        class="select-xs"
                        aria-label="Move status"
                        value={task.status}
                        onchange={(e) => changeTaskStatus(task, e.currentTarget.value)}
                      >
                        {#each KANBAN_COLS as opt (opt.status)}
                          <option value={opt.status}>{opt.label}</option>
                        {/each}
                      </select>
                    </div>
                  {/each}
                {/if}
              </div>
            {/each}
          </div>
        {:else if viewMode === 'deps'}
          <div class="card" data-testid="task-deps-view">
            <div class="card-title">Dependency Graph</div>
            <div class="deps-summary">
              <span class="chip">Ready: {depGraph.readyIds.length}</span>
              <span class="chip chip-dep">Blocked: {depGraph.blockedIds.length}</span>
              <span class="chip">Edges: {depGraph.edges.length}</span>
            </div>
            {#if depGraph.edges.length === 0}
              <div class="empty-inline">No task dependencies defined yet.</div>
            {:else}
              <ul class="deps-list">
                {#each depGraph.edges as edge (`${edge.fromId}-${edge.toId}`)}
                  <li class="deps-edge">
                    <span class={['badge', edge.satisfied ? 'badge-ok' : 'badge-warn']}>
                      {edge.satisfied ? 'READY' : 'WAITING'}
                    </span>
                    <strong>{edge.fromTitle}</strong>
                    <span class="deps-arrow">→</span>
                    <span>{edge.toTitle}</span>
                  </li>
                {/each}
              </ul>
            {/if}
          </div>
        {:else if filteredTasks.length === 0}
          <div class="empty-inline">No tasks match the current filter.</div>
        {:else}
          <div class="task-list" data-testid="task-list">
            {#each filteredTasks as task (task.id)}
              <article class={['card', 'task-card', { 'task-archived': getMeta(task.id).archived }]} data-testid="task-card-{task.id}">
                <div class="task-top">
                  <div class="task-title-wrap">
                    <span class={['badge', { 'badge-err': task.priority === 'urgent', 'badge-warn': task.priority === 'high' }]}>
                      {task.priority}
                    </span>
                    <strong class="task-title">{task.title}</strong>
                    {#if isBlockedByDep(task)}
                      <span class="badge badge-warn">Blocked by dep</span>
                    {/if}
                    {#if getMeta(task.id).archived}
                      <span class="badge">Archived</span>
                    {/if}
                  </div>
                  <div class="task-controls">
                    <select
                      class="select-xs"
                      aria-label="Task status"
                      value={task.status}
                      onchange={(e) => changeTaskStatus(task, e.currentTarget.value)}
                    >
                      <option value="todo">Todo</option>
                      <option value="in_progress">In Progress</option>
                      <option value="in_review">In Review</option>
                      <option value="blocked">Blocked</option>
                      <option value="done">Done</option>
                    </select>
                    <select
                      class="select-xs"
                      aria-label="Task owner"
                      value={task.owner ?? ''}
                      onchange={(e) => changeTaskOwner(task, e.currentTarget.value)}
                    >
                      <option value="">Unassigned</option>
                      {#each actorOptions as actor (actor)}
                        <option value={actor}>{store.getParticipantLabel(actor)}</option>
                      {/each}
                    </select>
                    <button
                      type="button"
                      class="btn btn-ghost btn-xs"
                      onclick={() => toggleArchiveTask(task)}
                      title={getMeta(task.id).archived ? 'Restore task' : 'Archive task'}
                    >
                      {getMeta(task.id).archived ? 'Restore' : 'Archive'}
                    </button>
                    <button
                      type="button"
                      class="btn btn-ghost btn-xs"
                      onclick={() => store.deleteTask(task.id)}
                      title="Delete task"
                    >
                      ×
                    </button>
                  </div>
                </div>

                {#if task.description}
                  <p class="task-desc">{task.description}</p>
                {/if}

                <div class="meta-chips">
                  {#each getMeta(task.id).labels as lbl (lbl)}
                    <span class="chip chip-label">
                      #{lbl}
                      <button
                        type="button"
                        class="chip-x"
                        onclick={() => removeLabelFromTask(task.id, lbl)}
                        aria-label={`Remove label ${lbl}`}
                      >
                        ×
                      </button>
                    </span>
                  {/each}
                  {#each task.files as file (file)}
                    <span class="chip mono">{file}</span>
                  {/each}
                  {#each task.dependencies as dep (dep)}
                    <span class="chip chip-dep">↳ depends: {taskTitle(dep)}</span>
                  {/each}
                </div>

                <!-- Subtasks & Labels row -->
                <div class="inline-editors">
                  <div class="subtasks-box">
                    <div class="meta-label">
                      Checklist ({getDoneSubtaskCount(task.id)}/{getMeta(task.id).subtasks.length})
                    </div>
                    {#if getMeta(task.id).subtasks.length > 0}
                      <ul class="subtask-list">
                        {#each getMeta(task.id).subtasks as sub (sub.id)}
                          <li class="subtask-row">
                            <label class={['subtask-label', { 'subtask-done': sub.done }]}>
                              <input
                                type="checkbox"
                                checked={sub.done}
                                onchange={() => toggleSubtask(task.id, sub.id)}
                              />
                              <span>{sub.text}</span>
                            </label>
                            <button
                              type="button"
                              class="chip-x"
                              onclick={() => deleteSubtask(task.id, sub.id)}
                              aria-label="Delete subtask"
                            >
                              ×
                            </button>
                          </li>
                        {/each}
                      </ul>
                    {/if}
                    <div class="mini-add">
                      <input
                        type="text"
                        class="input-xs"
                        placeholder="+ Add subtask…"
                        value={subtaskDrafts[task.id] ?? ''}
                        oninput={(e) => (subtaskDrafts = { ...subtaskDrafts, [task.id]: e.currentTarget.value })}
                        onkeydown={(e) => {
                          if (e.key === 'Enter') {
                            e.preventDefault();
                            addSubtask(task.id);
                          }
                        }}
                      />
                      <button type="button" class="btn btn-xs" onclick={() => addSubtask(task.id)}>Add</button>
                      <input
                        type="text"
                        class="input-xs label-add"
                        placeholder="#label"
                        value={labelDrafts[task.id] ?? ''}
                        oninput={(e) => (labelDrafts = { ...labelDrafts, [task.id]: e.currentTarget.value })}
                        onkeydown={(e) => {
                          if (e.key === 'Enter') {
                            e.preventDefault();
                            addLabelToTask(task.id);
                          }
                        }}
                      />
                      <button type="button" class="btn btn-xs" onclick={() => addLabelToTask(task.id)}>Tag</button>
                    </div>
                  </div>
                </div>

                <div class="review-row">
                  <span class="meta-label">Review:</span>
                  <select
                    class="select-xs"
                    aria-label="Review status"
                    value={task.reviewStatus}
                    onchange={(e) =>
                      store.updateTask(task.id, {
                        reviewStatus: e.currentTarget.value as ReviewStatus,
                      })}
                  >
                    <option value="none">None</option>
                    <option value="requested">Requested</option>
                    <option value="approved">Approved</option>
                    <option value="changes_requested">Changes requested</option>
                  </select>
                  <select
                    class="select-xs"
                    aria-label="Reviewer"
                    value={task.reviewer ?? ''}
                    onchange={(e) =>
                      store.updateTask(task.id, { reviewer: e.currentTarget.value || null })}
                  >
                    <option value="">No reviewer</option>
                    {#each actorOptions as actor (actor)}
                      <option value={actor}>{store.getParticipantLabel(actor)}</option>
                    {/each}
                  </select>
                  <button
                    type="button"
                    class="btn btn-xs"
                    onclick={() => (verTaskId = verTaskId === task.id ? null : task.id)}
                  >
                    + Log Verification
                  </button>
                  {#if getMeta(task.id).history.length > 0}
                    <button
                      type="button"
                      class="btn btn-ghost btn-xs"
                      onclick={() =>
                        (expandedHistory = {
                          ...expandedHistory,
                          [task.id]: !expandedHistory[task.id],
                        })}
                    >
                      History ({getMeta(task.id).history.length})
                    </button>
                  {/if}
                </div>

                {#if expandedHistory[task.id] && getMeta(task.id).history.length > 0}
                  <ul class="history-list">
                    {#each getMeta(task.id).history.slice(0, 8) as entry (entry.id)}
                      <li>
                        <span class="mono">{entry.actor}</span>
                        <span>{entry.action}</span>
                        <span class="ver-time mono">{formatTimestamp(entry.at, store.timestampFormat)}</span>
                      </li>
                    {/each}
                  </ul>
                {/if}

                {#if verTaskId === task.id}
                  <form class="ver-form" onsubmit={handleAddVerification}>
                    <input
                      type="text"
                      class="input mono"
                      placeholder="Command (e.g. cargo test --lib)"
                      bind:value={verCommand}
                      required
                    />
                    <input
                      type="text"
                      class="input"
                      placeholder="Result summary (e.g. 35 passed)"
                      bind:value={verSummary}
                    />
                    <label class="pass-check">
                      <input type="checkbox" bind:checked={verPassed} />
                      Passed
                    </label>
                    <button type="submit" class="btn btn-primary btn-xs">Save</button>
                  </form>
                {/if}

                {#if task.verifications.length > 0}
                  <ul class="ver-list">
                    {#each task.verifications.slice(0, 3) as ver (ver.id)}
                      <li>
                        <span class={['badge', ver.passed ? 'badge-ok' : 'badge-err']}>
                          {ver.passed ? 'PASS' : 'FAIL'}
                        </span>
                        <span class="mono">{ver.command}</span>
                        <span class="ver-sum">— {ver.summary}</span>
                        <span class="mono ver-time">
                          {ver.actor} · {formatTimestamp(ver.createdAt, store.timestampFormat)}
                        </span>
                      </li>
                    {/each}
                  </ul>
                {/if}
              </article>
            {/each}
          </div>
        {/if}
      </div>

      <!-- Right column: Advisory & Hard File Reservations -->
      <aside class="locks-col" aria-label="File reservations">
        <form class="card create-form" onsubmit={(e) => handleReserve(e, false)} data-testid="reservation-form">
          <div class="card-title">File Reservations (Soft default / Hard optional)</div>
          <input
            type="text"
            class="input mono"
            data-testid="reservation-path-input"
            placeholder="Relative path (e.g. src-tauri/src/store.rs)"
            bind:value={resPath}
            required
          />
          <div class="form-row">
            <select class="select" aria-label="Reservation owner" bind:value={resOwner}>
              {#each actorOptions as actor (actor)}
                <option value={actor}>{store.getParticipantLabel(actor)}</option>
              {/each}
            </select>
            <select class="select" aria-label="Lock mode" bind:value={resLockMode}>
              <option value="soft">Soft (advisory)</option>
              <option value="hard">Hard (exclusive)</option>
            </select>
            <input
              type="number"
              class="input ttl-input mono"
              min="1"
              max="240"
              aria-label="TTL minutes"
              bind:value={resTtl}
            />
            <span class="mono unit">min</span>
          </div>
          <select class="select" aria-label="Linked task" bind:value={resTaskId}>
            <option value="">Optional linked task…</option>
            {#each store.tasks as t (t.id)}
              <option value={t.id}>{t.title.slice(0, 38)}</option>
            {/each}
          </select>
          <input
            type="text"
            class="input"
            placeholder="Reason (optional)"
            bind:value={resReason}
          />
          <div class="form-row">
            <button type="submit" class="btn btn-primary btn-xs" data-testid="reservation-submit-btn">
              Reserve File
            </button>
            <button
              type="button"
              class="btn btn-xs"
              onclick={(e) => handleReserve(e, true)}
              title="Explicitly override another owner's hard lock"
            >
              Override Hard Lock
            </button>
          </div>
        </form>

        <div class="card locks-list-card">
          <div class="card-title">Active Reservations ({store.reservations.length})</div>
          {#if store.reservations.length === 0}
            <div class="empty-inline">No active file reservations in this workspace.</div>
          {:else}
            <ul class="res-list" data-testid="reservation-list">
              {#each store.reservations as res (res.id)}
                <li class="res-item">
                  <div class="res-top">
                    <span class="mono res-path">{res.path}</span>
                    <span class={['badge', res.lockMode === 'hard' ? 'badge-err' : 'badge-codex']}>
                      {res.lockMode}
                    </span>
                  </div>
                  <div class="res-meta">
                    <span>Owner: <strong>{store.getParticipantLabel(res.owner)}</strong></span>
                    <span class="mono">
                      Expires {formatTimestamp(res.expiresAt, store.timestampFormat)}
                    </span>
                  </div>
                  {#if res.reason}
                    <div class="res-reason">{res.reason}</div>
                  {/if}
                  <div class="res-actions">
                    <button
                      type="button"
                      class="btn btn-xs"
                      onclick={() => store.renewFileReservation(res.id, 20)}
                    >
                      Renew +20m
                    </button>
                    <button
                      type="button"
                      class="btn btn-ghost btn-xs"
                      onclick={() => store.releaseFileReservation(res.id)}
                    >
                      Release
                    </button>
                  </div>
                </li>
              {/each}
            </ul>
          {/if}
        </div>
      </aside>
    </div>
  {/if}
</section>

<style>
  .board-shell {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 14px;
    overflow-y: auto;
  }

  .board-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }

  .board-header h2 {
    margin: 0;
    font-size: 16px;
  }

  .sub {
    margin: 2px 0 0;
    color: var(--text-secondary);
    font-size: 12px;
  }

  .header-actions,
  .view-switch {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .alert-warn {
    background: var(--warn-bg);
    border: 1px solid var(--warn-border);
    color: var(--warn-fg);
  }

  .alert-ok {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 10px;
    border-radius: var(--radius-sm);
    background: var(--ok-bg, var(--bg-elevated));
    border: 1px solid var(--accent);
    color: var(--text-primary);
    font-size: 12px;
  }

  .board-grid {
    display: grid;
    grid-template-columns: minmax(0, 1.55fr) minmax(280px, 0.85fr);
    gap: 12px;
    align-items: start;
  }

  .tasks-col,
  .locks-col {
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
  }

  .card {
    background: var(--bg-surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    padding: 10px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .task-archived {
    opacity: 0.7;
  }

  .form-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .card-title {
    font-size: 11px;
    font-weight: 650;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
  }

  .form-row {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    align-items: center;
  }

  .input,
  .input-xs,
  .select,
  .select-xs {
    background: var(--bg-canvas);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    color: var(--text-primary);
  }

  .input {
    flex: 1;
    min-width: 120px;
    height: 26px;
    padding: 0 8px;
    font-size: 12px;
  }

  .labels-input {
    flex: 0.65;
  }

  .input-xs {
    height: 22px;
    padding: 0 6px;
    font-size: 11px;
    flex: 1;
    min-width: 100px;
  }

  .label-add {
    flex: 0 0 84px;
    min-width: 72px;
  }

  .select {
    height: 26px;
    padding: 0 6px;
    font-size: 12px;
  }

  .select-xs {
    height: 22px;
    padding: 0 5px;
    font-size: 11px;
  }

  .ttl-input {
    flex: 0 0 60px;
    min-width: 56px;
  }

  .unit {
    font-size: 11px;
    color: var(--text-muted);
  }

  .filter-bar {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    align-items: center;
  }

  .inline-check {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .kanban-grid {
    display: grid;
    grid-template-columns: repeat(5, minmax(150px, 1fr));
    gap: 8px;
    overflow-x: auto;
    padding-bottom: 4px;
  }

  .kanban-col {
    background: var(--bg-surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    padding: 8px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-height: 160px;
  }

  .kanban-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .kanban-empty {
    font-size: 11px;
    color: var(--text-muted);
    padding: 8px 0;
  }

  .kanban-card {
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    padding: 7px;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .kanban-title {
    font-size: 12px;
    font-weight: 600;
    line-height: 1.3;
  }

  .deps-summary {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }

  .deps-list,
  .history-list,
  .subtask-list,
  .task-list,
  .res-list,
  .ver-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .deps-edge {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    padding: 6px 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    font-size: 12px;
  }

  .deps-arrow {
    color: var(--text-muted);
  }

  .task-top {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    align-items: center;
    flex-wrap: wrap;
  }

  .task-title-wrap {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .task-title {
    font-size: 13px;
  }

  .task-controls {
    display: flex;
    gap: 4px;
    align-items: center;
    flex-wrap: wrap;
  }

  .task-desc {
    margin: 0;
    color: var(--text-secondary);
    font-size: 12px;
  }

  .meta-chips {
    display: flex;
    gap: 5px;
    flex-wrap: wrap;
  }

  .chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11px;
    padding: 1px 6px;
    border-radius: 3px;
    background: var(--bg-canvas);
    border: 1px solid var(--border);
    color: var(--text-secondary);
  }

  .chip-label {
    border-color: var(--accent);
    color: var(--text-primary);
  }

  .chip-x {
    background: none;
    border: none;
    color: var(--text-muted);
    cursor: pointer;
    padding: 0 1px;
    font-size: 11px;
    line-height: 1;
  }

  .chip-dep {
    color: var(--warn-fg);
    border-color: var(--warn-border);
  }

  .subtasks-box {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 6px;
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    border: 1px solid var(--border);
  }

  .subtask-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    font-size: 11.5px;
  }

  .subtask-label {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .subtask-done {
    text-decoration: line-through;
    color: var(--text-muted);
  }

  .mini-add {
    display: flex;
    gap: 5px;
    flex-wrap: wrap;
    align-items: center;
  }

  .review-row {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    padding-top: 4px;
    border-top: 1px solid var(--border);
  }

  .meta-label {
    font-size: 11px;
    color: var(--text-muted);
  }

  .history-list li {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
    color: var(--text-secondary);
    padding: 2px 4px;
    background: var(--bg-elevated);
    border-radius: 3px;
  }

  .ver-form {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    align-items: center;
    padding: 6px;
    background: var(--bg-elevated);
    border-radius: var(--radius-sm);
  }

  .pass-check {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11.5px;
  }

  .ver-list li {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    font-size: 11.5px;
  }

  .ver-sum {
    color: var(--text-secondary);
  }

  .ver-time {
    color: var(--text-muted);
    font-size: 10.5px;
    margin-left: auto;
  }

  .res-item {
    padding: 8px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .res-top,
  .res-meta,
  .res-actions {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    flex-wrap: wrap;
  }

  .res-path {
    font-size: 11.5px;
    font-weight: 600;
    word-break: break-all;
  }

  .res-meta {
    font-size: 11px;
    color: var(--text-secondary);
  }

  .res-reason {
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .empty-box,
  .empty-inline {
    color: var(--text-muted);
    font-size: 12px;
    padding: 12px;
    text-align: center;
  }

  @media (max-width: 900px) {
    .board-grid {
      grid-template-columns: 1fr;
    }
  }
</style>
