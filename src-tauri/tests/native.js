(async () => {
  const waitFor = async (check, name) => {
    for (let i = 0; i < 100; i++) {
      if (check()) return;
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    throw new Error('Missing ' + name);
  };
  const all = selector => Array.from(document.querySelectorAll(selector));
  const text = 'Native restart check ✓';
  await waitFor(()=>document.querySelector('[data-testid="nav-handoffs"]'),'handoff navigation');
  document.querySelector('[data-testid="nav-handoffs"]').click();
  if (!SAVE_PHASE) {
    const {invoke}=window.__TAURI_INTERNALS__;
    const workspace=await invoke('get_workspace');
    const chats=await invoke('list_chats',{workspace});
    const local=chats.find(c=>c.title==='local fixture');
    if (!local || local.messages.length!==4 || local.messages[3].body!=='fixture-ollama:second:latest'||local.draft!=='unsent draft') throw Error('chat restart');
  }
  const statuses = await window.__TAURI_INTERNALS__.invoke('probe_agents', {});
  await waitFor(() => {
    const rows = all('.agent-row');
    return rows.length === 2 && statuses.length === 2 && statuses.every((s, i) =>
      rows[i].querySelector(s.available ? '.state-ok' : '.state-missing'));
  }, 'CLI statuses');
  if (SAVE_PHASE) {
    await waitFor(() => document.body.innerText.includes('No handoffs recorded yet'), 'empty history');
    const input = document.querySelector('.composer textarea');
    input.value = text;
    input.dispatchEvent(new Event('input', { bubbles: true }));
    await waitFor(() => document.querySelector('.composer button[type=submit]:enabled'), 'send button');
    document.querySelector('.composer button[type=submit]').click();
  }
  await waitFor(() => {
    const messages = all('.message-body');
    return messages.length === 1 && messages[0].textContent === text;
  }, 'saved handoff');
  document.title = 'smoke-pass';
})().catch(error => { document.title = 'smoke-error ' + String(error); });
