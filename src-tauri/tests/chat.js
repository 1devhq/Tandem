(async()=>{
  const {invoke}=window.__TAURI_INTERNALS__;
  const el=id=>document.querySelector('[data-testid="'+id+'"]');
  const check=(value,label)=>{if(!value)throw Error(label)};
  const wait=async(fn,label)=>{
    for(let i=0;i<100;i++){
      if(await fn())return;
      await new Promise(resolve=>setTimeout(resolve,45));
    }
    throw Error(label);
  };
  await wait(()=>el('chat-new-btn') && !el('chat-new-btn').disabled,'chat default view');
  const workspace=await invoke('get_workspace');
  const all=()=>invoke('list_chats',{workspace});
  const count=(await all()).length;
  el('chat-new-btn').click();
  await wait(async()=>(await all()).length>count && el('chat-composer-input'),'create via UI');
  const compose=async body=>{
    const input=el('chat-composer-input');
    input.value=body;
    input.dispatchEvent(new Event('input',{bubbles:true}));
    await wait(()=>el('chat-send-btn')?.disabled===false,'send enabled');
    el('chat-send-btn').click();
    await wait(()=>el('chat-external-confirm-btn'),'explicit approval');
    el('chat-external-confirm-btn').click();
  };
  await wait(()=>el('chat-target-codex'),'codex recipient');
  el('chat-target-codex').click();
  await compose('propose');
  await wait(()=>el('chat-timeline')?.textContent.includes('fixture-codex'),'first answer');
  const remote=(await all()).find(c=>c.messages.some(m=>m.body==='fixture-codex'));
  const answer=remote.messages.find(m=>m.body==='fixture-codex');
  el('turn-ask-'+answer.id+'-gemini').click();
  await wait(()=>!!el('chat-quote-preview'),'quote');
  await compose('critique');
  await wait(()=>el('chat-timeline')?.textContent.includes('fixture-gemini'),'targeted reply');
  const local=await invoke('create_chat',{workspace,title:'local fixture'});
  const args={workspace,chatId:local.id};
  const pids=['ollama:qwen3:4b','ollama:second:latest'];
  await invoke('update_chat',{...args,patch:{localOnly:true,participants:[...pids,'codex'],draft:'unsent draft',instructions:'local rules',pins:['pinned']}});
  const send=(targets,body,parentId=null)=>invoke('send_chat',{...args,targets,body,parentId,confirmExternal:true});
  check(await send(['codex'],'must block').then(()=>false,()=>true),'external escaped');
  const view=async()=>(await all()).find(c=>c.id===local.id);
  await send([pids[0]],'local proposal');
  await wait(async()=>(await view()).messages[1]?.status==='done','local answer');
  const parentId=(await view()).messages[1].id;
  const context=await invoke('preview_chat',{...args,body:'local critique',parentId});
  check(context.prompt.includes('local rules') && context.prompt.includes('pinned') && !context.prompt.includes('fixture-codex'),'cross-chat context');
  await send([pids[1]],'local critique',parentId);
  await wait(async()=>(await view()).messages[3]?.status==='done','local critique');
  const round=await invoke('create_chat',{workspace,title:'collaboration fixture'});
  await invoke('send_chat',{workspace,chatId:round.id,targets:['gemini'],body:'request a review',parentId:null,confirmExternal:true,collaboration:{sequential:true,peers:['codex','gemini'],maxPeerCalls:1}});
  await wait(async()=>{
    const c=(await all()).find(c=>c.id===round.id);
    return c?.messages.length===4 && c.messages[3].status==='done' && c.messages[3].body==='fixture-codex' && c.messages[2].author==='gemini' && c.messages[2].targets[0]==='codex';
  },'agent invocation via native IPC');
  document.title='smoke-pass';
})().catch(error=>{document.title='smoke-error '+String(error)});
