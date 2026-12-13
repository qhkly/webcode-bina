import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtemp, rm, symlink, mkdir, copyFile } from 'node:fs/promises';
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
    assert.equal((await send('tools/list',{})).tools.length,5);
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

    child.stdin.end();
    await new Promise((res,rej)=>{child.once('exit',c=>c===0?res():rej(new Error('MCP exit '+c)));});
    child=null;
  } finally {child?.kill();await rm(root,{recursive:true,force:true});}
});
