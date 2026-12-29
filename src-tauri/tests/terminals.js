// Runs in a native webview with only temporary test executables on its search path.
(async () => {
  const { invoke, transformCallback } = window.__TAURI_INTERNALS__;
  const check = (ok, label) => { if (!ok) throw new Error(label); };
  const until = async (fn, label) => {
    for (let i = 0; i < 120; i++) {
      if (await fn()) return;
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    throw new Error(label);
  };
  const events = new Map();
  const subscriptions = [];
  for (const event of ['terminal-output', 'terminal-exit']) {
    const handler = transformCallback(({payload}) => {
      const list = events.get(payload.sessionId) || [];
      list.push(payload);
      events.set(payload.sessionId, list);
    });
    const eventId = await invoke('plugin:event|listen', { event, target: {kind:'Any'}, handler });
    subscriptions.push({event,eventId});
  }
  const workspace = await invoke('get_workspace');
  check(!!workspace, 'missing project');
  const start = agent => invoke('start_session',{agent, workspace, cols:80, rows:24});
  const [a,b] = await Promise.all([start('codex'),start('gemini')]);
  const history = s => events.get(s.sessionId) || [];
  const output = s => history(s).map(e => e.data || '').join('');
  const write = (s,data) => invoke('write_input',{sessionId:s.sessionId,data});
  const stop = s => invoke('stop_session',{sessionId:s.sessionId});
  check(a.sessionId !== b.sessionId && (await invoke('list_sessions')).length===2, 'session isolation');
  await until(()=>output(a).includes('ready-codex') && output(b).includes('ready-agy'),'ready events');
  await invoke('resize_session',{sessionId:a.sessionId,cols:91,rows:35});
  await Promise.all([write(a,'size\ralpha\r'),write(b,'size\rbeta\r')]);
  await until(()=>output(a).includes('received-codex-alpha') && output(b).includes('received-agy-beta'),'independent input');
  check(output(a).includes('35 91') && output(b).includes('24 80'), 'independent sizes');
  check(!output(a).includes('beta') && !output(b).includes('alpha'),'mixed data');
  await write(a,'build-sample\r');
  await until(()=>output(a).includes('Approve sample edit?'),'interactive approval');
  check(!output(a).includes('sample-tests-passed'),'unapproved edit');
  await write(a,'yes\r');
  await until(()=>output(a).includes('sample-tests-passed'),'project edit/test');
  await write(a,'quit\r');
  await until(()=>history(a).some(e=>e.exitCode===7),'natural exit');
  check(await write(a,'stale').then(()=>false,()=>true),'stale input accepted');
  await stop(b);
  await until(()=>history(b).some(e=>'exitCode' in e),'manual stop');
  for (const s of [a,b]) {
    const list=history(s);
    check(list.every((e,i)=>e.seq===i+1 && e.agent===s.agent && ('exitCode' in e)===(i===list.length-1)), 'event ordering');
  }
  check((await invoke('list_sessions')).length===0,'cleanup');
  const byId = id => document.querySelector('[data-testid="'+id+'"]');
  const nav = byId('nav-terminals');
  check(nav,'terminal navigation');
  nav.click();
  await until(()=>byId('pane-start-codex')?.disabled===false,'pane start');
  byId('pane-start-codex').click();
  byId('pane-start-gemini').click();
  await until(()=>['codex','gemini'].every(agent=>byId('pane-status-'+agent)?.textContent.includes('Running')), 'running panes');
  const sessions=await invoke('list_sessions');
  const target=sessions.find(s=>s.agent==='gemini');
  const other=sessions.find(s=>s.agent==='codex');
  await until(()=>output(target).includes('ready-agy')&&output(other).includes('ready-codex'),'pane events');
  const review=()=>byId('review-send-handoff-btn').click();
  const modal=()=>byId('handoff-delivery-modal');
  review();
  await until(()=>!!modal(),'handoff preview');
  check(byId('handoff-preview-body').textContent==='Native restart check ✓','exact preview');
  byId('handoff-cancel-btn').click();
  await until(()=>!modal(),'preview cancellation');
  await write(target,'cancel-check\r');
  await until(()=>output(target).includes('received-agy-cancel-check'),'cancel wrote unexpected input');
  review();
  await until(()=>!!modal(),'reopen preview');
  byId('handoff-confirm-btn').click();
  await until(()=>!modal(),'confirmed handoff');
  await write(target,'-end\r');
  await until(()=>output(target).includes('received-agy-Native restart check ✓-end'),'target text or automatic Enter');
  check(!output(other).includes('Native restart') && (await invoke('list_messages')).length===1,'handoff isolation');
  for(const agent of ['codex','gemini']) byId('pane-stop-'+agent).click();
  await until(()=>['codex','gemini'].every(agent=>byId('pane-status-'+agent)?.textContent.includes('Exited')), 'UI exit events');
  for (const subscription of subscriptions) await invoke('plugin:event|unlisten',subscription);
  document.title='smoke-pass';
})().catch(error=>{document.title='smoke-error '+String(error);});
