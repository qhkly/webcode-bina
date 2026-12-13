import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtemp, rm, symlink, mkdir, copyFile, stat, readFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { spawn, execFile } from 'node:child_process';
import { createInterface } from 'node:readline';
import { promisify } from 'node:util';
const exec = promisify(execFile);
const bina=resolve(process.env.BINA_BIN||('target/debug/bina'+(process.platform==='win32'?'.exe':'')));
test('MCP edits persisted order graph, preserves original and isolates networks',async()=>{
  const root=await mkdtemp(join(tmpdir(),'bina-mcp-'));
  let child;
  try{
    // Load the committed program graph as source, without importing any text.
    await mkdir(join(root,'order','wal'),{recursive:true});
    await copyFile('examples/mall/program/kernel.bin',join(root,'order','kernel.bin'));
    await copyFile('examples/mall/program/wal/current.log',join(root,'order','wal','current.log'));
    await exec(bina,['store','examples/binary-programming/recursion.bina',join(root,'other')]);
    child=spawn(process.execPath,['tools/bina-mcp.mjs',bina,root],{stdio:['pipe','pipe','inherit']});
    const lines=createInterface({input:child.stdout})[Symbol.asyncIterator]();
    let seq=0;
    const send=async(method,params)=>{
      const id=++seq;
      child.stdin.write(JSON.stringify({jsonrpc:'2.0',id,method,params})+'\n');
      const line=await lines.next();
      assert.equal(line.done,false);
      const reply=JSON.parse(line.value);
      assert.equal(reply.id,id);
      assert.ok(!reply.error,JSON.stringify(reply));
      return reply.result;
    };
    const tool=async(name,args,expectError=false)=>{
      const r=await send('tools/call',{name,arguments:args});
      assert.equal(Boolean(r.isError),expectError,JSON.stringify(r));
      return expectError?r.content[0].text:JSON.parse(r.content[0].text);
    };
    const init=await send('initialize',{protocolVersion:'2025-03-26',capabilities:{},clientInfo:{name:'test',version:'1'}});
    assert.equal(init.protocolVersion,'2025-03-26');
    child.stdin.write(JSON.stringify({jsonrpc:'2.0',method:'notifications/initialized'})+'\n');
    assert.equal((await send('tools/list',{})).tools.length,8);
    assert.deepEqual((await tool('network_list',{})).networks,['order','other']);
    const r=await tool('network_inspect',{network:'order',query:'["5997"]'});
    assert.equal(r.total,1);
    const [,statement,expected]=r.facts[0].match(/^fact (\d+) .* (\d+):\["5997"\]$/);
    assert.equal((await tool('network_run',{network:'order'})).result,'5997');
    await tool('network_propose_integer',{network:'order',statement,expected_object:'0',value:'5996',candidate:'bad'},true);
    await tool('network_propose_integer',{network:'order',statement,expected_object:expected,value:'5996',candidate:'order-v2'});
    assert.equal((await tool('network_check',{network:'order-v2'})).result,'OK: Int');
    assert.equal((await tool('network_run',{network:'order-v2'})).result,'-1');
    assert.equal((await tool('network_run',{network:'order'})).result,'5997');
    assert.equal((await tool('network_run',{network:'other'})).result,'120');
    await tool('network_run',{network:'../order'},true);
    await tool('network_propose_integer',{network:'order',statement,expected_object:expected,value:'5996',candidate:'other'},true);
    await tool('network_propose_integer',{network:'order-v2',statement,expected_object:expected,value:'5995',candidate:'stale'},true);
    if(process.platform!=='win32'){
      await symlink(join(root,'order'),join(root,'alias'),'dir');
      await tool('network_run',{network:'alias'},true);
    }
    assert.deepEqual((await tool('network_list',{})).networks,['order','order-v2','other']);
    await exec(bina,['store-file',join(root,'order'),join(root,'order.bnet')]);
    assert.equal((await tool('network_run',{network:'order.bnet'})).result,'5997');
    const fileFacts=await tool('network_inspect',{network:'order.bnet',query:'["5997"]'});
    assert.equal(fileFacts.total,1);
    await tool('network_propose_integer',{network:'order.bnet',statement,expected_object:expected,value:'5996',candidate:'candidate.bnet'});
    assert.equal((await tool('network_run',{network:'candidate.bnet'})).result,'-1');
    assert.equal((await tool('network_run',{network:'order.bnet'})).result,'5997');
    await tool('network_propose_integer',{network:'order.bnet',statement,expected_object:expected,value:'5996',candidate:'candidate.bnet'},true);
    assert.deepEqual((await tool('network_list',{})).networks,['candidate.bnet','order','order-v2','order.bnet','other']);
    const originalRevision=fileFacts.revision;
    assert.match(originalRevision,/^[0-9a-f]{64}$/);
    const edit={network:'order.bnet',revision:originalRevision,statement,expected_object:expected,value:'5996'};
    await tool('network_commit_integer',edit);
    assert.equal((await tool('network_run',{network:'order.bnet'})).result,'-1');
    await tool('network_commit_integer',edit,true);
    const size=(await stat(join(root,'order.bnet'))).size;
    for(let i=0;i<6;i++){
      const from=i%2===0?'5996':'5997';
      const to=i%2===0?'5997':'5996';
      const current=await tool('network_inspect',{network:'order.bnet',query:'["'+from+'"]'});
      const [,sid,object]=current.facts[0].match(/^fact (\d+) .* (\d+):\["\d+"\]$/);
      assert.equal(sid,statement);
      await tool('network_commit_integer',{network:'order.bnet',revision:current.revision,statement:sid,expected_object:object,value:to});
      assert.equal((await stat(join(root,'order.bnet'))).size,size);
    }
    assert.equal((await tool('network_run',{network:'order.bnet'})).result,'-1');
    assert.equal((await tool('network_run',{network:'order'})).result,'5997');
    await tool('network_commit_integer',edit,true);


    const current=await tool('network_inspect',{network:'order.bnet',query:'["5996"]'});
    const [,sid,object]=current.facts[0].match(/^fact (\d+) .* (\d+):\["5996"\]$/);
    const path=join(root,'order.bnet');
    const base=await readFile(path);
    const write=value=>new Promise((resolve,reject)=>{
      const c=spawn(bina,['commit-int',path,sid,object,value],{stdio:['pipe','ignore','ignore']});
      c.on('error',reject); c.stdin.on('error',()=>{});
      c.on('close',resolve); c.stdin.end(base);
    });
    const codes=await Promise.all([write('5997'),write('5995')]);
    assert.deepEqual(codes.sort(),[0,1]);
    const result=await tool('network_run',{network:'order.bnet'});
    assert.ok(['5997','-1'].includes(result.result));
    assert.equal((await tool('network_run',{network:'other'})).result,'120');
    const session=(await tool('network_edit_open',{network:'order.bnet'})).session;
    const editSession=(action,extra={},err=false)=>tool('network_edit',{session,action,...extra},err);
    assert.equal((await editSession('status')).result,'dirty=false undo=0');
    const snapshot=await readFile(path);
    const objectId=(await editSession('object',{statement:sid})).result;
    await editSession('set',{statement:sid,expected_object:objectId,value:'5994'});
    assert.deepEqual(await readFile(path),snapshot);
    await editSession('close',{},true);
    await editSession('undo');
    assert.deepEqual(await readFile(path),snapshot);
    await editSession('set',{statement:sid,expected_object:objectId,value:'5994'});
    await editSession('save');
    assert.notDeepEqual(await readFile(path),snapshot);
    assert.equal((await editSession('close')).result,'closed');
    await editSession('run',{},true);
    child.stdin.end();
    await new Promise((res,rej)=>{child.once('exit',c=>c===0?res():rej(new Error('MCP exit '+c)));});
    child=null;
  } finally {child?.kill();await rm(root,{recursive:true,force:true});}
});

test('resident editor isolates unsaved changes, supports undo and rejects stale saves',async()=>{
  const root=await mkdtemp(join(tmpdir(),'bina-editor-'));
  const children=[];
  try {
    const path=join(root,'order.bnet');
    await exec(bina,['store-file','examples/mall/program',path]);
    const base=await readFile(path);
    const inspected=(await exec(bina,['inspect',path])).stdout.split('\n').find(x=>x.endsWith(':["5997"]'));
    const [,sid,object]=inspected.match(/^fact (\d+) .* (\d+):\["5997"\]$/);
    const open=async()=>{
      const child=spawn(bina,['edit-session',path],{stdio:['pipe','pipe','inherit']});
      children.push(child);
      const exit=new Promise((resolve,reject)=>{child.once('error',reject);child.once('close',resolve);});
      const lines=createInterface({input:child.stdout})[Symbol.asyncIterator]();
      const next=async()=>{const r=await lines.next();assert.equal(r.done,false);return r.value;};
      assert.equal(await next(),'OK opened');
      return {exit,send:async cmd=>{child.stdin.write(cmd+'\n');return next();}};
    };
    const a=await open(), b=await open();
    assert.equal(await a.send('run'),'OK 5997');
    assert.equal(await a.send('status'),'OK dirty=false undo=0');
    assert.equal(await a.send('set '+sid+' '+object+' 5996'),'OK edited');
    assert.equal(await a.send('run'),'OK -1');
    assert.equal(await b.send('run'),'OK 5997');
    assert.deepEqual(await readFile(path),base);
    assert.match(await a.send('close'),/^ERR unsaved edits/);
    assert.match(await a.send('set '+sid+' '+object+' 5995'),/^ERR stale/);
    assert.equal(await a.send('status'),'OK dirty=true undo=1');
    assert.equal(await a.send('undo'),'OK undone');
    assert.equal(await a.send('run'),'OK 5997');
    assert.equal(await a.send('status'),'OK dirty=false undo=0');
    assert.equal(await a.send('set '+sid+' '+object+' 5996'),'OK edited');
    assert.equal(await b.send('set '+sid+' '+object+' 5995'),'OK edited');
    assert.equal(await a.send('save'),'OK saved');
    assert.equal(await a.send('status'),'OK dirty=false undo=0');
    assert.match(await a.send('undo'),/^ERR no unsaved/);
    const saved=await readFile(path);
    assert.notDeepEqual(saved,base);
    assert.match(await b.send('save'),/^ERR .*version conflict/);
    assert.deepEqual(await readFile(path),saved);
    assert.equal(await b.send('status'),'OK dirty=true undo=1');
    assert.equal(await b.send('discard'),'OK closed');
    assert.equal(await b.exit,0);
    assert.equal(await a.send('close'),'OK closed');
    assert.equal(await a.exit,0);
    const c=await open();
    assert.equal(await c.send('run'),'OK -1');
    const id=(await c.send('object '+sid)).slice(3);
    assert.equal(await c.send('set '+sid+' '+id+' 5997'),'OK edited');
    assert.equal(await c.send('discard'),'OK closed');
    assert.equal(await c.exit,0);
    assert.deepEqual(await readFile(path),saved);
  } finally {for(const child of children) child.kill();await rm(root,{recursive:true,force:true});}
});
