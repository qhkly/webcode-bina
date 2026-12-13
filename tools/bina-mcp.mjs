// Open, project-scoped MCP stdio preview. Node is a transport adapter, not a graph runtime.
import { createInterface } from 'node:readline';
import { realpath, lstat, readdir, readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { createHash } from 'node:crypto';
import { createEditorSessions } from './editor-sessions.mjs';

const exec = promisify(execFile);
const [binaryArg, rootArg] = process.argv.slice(2);
if (!binaryArg || !rootArg) throw new Error('usage: node bina-mcp.mjs <bina executable> <authorized network directory>');
const binary = await realpath(binaryArg);
const root = await realpath(rootArg);
const editors = createEditorSessions(binary);
const name = value => {
  if (typeof value !== 'string' || !/^[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}(?:\.bnet)?$/.test(value)) throw new Error('invalid network name');
  return value;
};
const existing = async value => {
  const path = join(root, name(value));
  const stat = await lstat(path);
  if (!(path.endsWith('.bnet') ? stat.isFile() : stat.isDirectory()) || stat.isSymbolicLink() || await realpath(path) !== path) throw new Error('network must be a local directory or .bnet file');
  return path;
};
const fresh = async value => {
  const path = join(root, name(value));
  try { await lstat(path); } catch (e) { if (e.code === 'ENOENT') return path; throw e; }
  throw new Error('destination already exists');
};
const call = async args => (await exec(binary, args, {timeout: 10000, maxBuffer: 2*1024*1024, windowsHide: true})).stdout.trim();
const digest = bytes => createHash('sha256').update(bytes).digest('hex');
const snapshot = async path => {
  if (!path.endsWith('.bnet')) throw new Error('formal commit requires .bnet');
  if ((await lstat(path)).size > 64*1024*1024) throw new Error('snapshot too large');
  const bytes=await readFile(path);
  if(bytes.length>64*1024*1024) throw new Error('snapshot too large');
  return bytes;
};
const callSnapshot = (args, bytes) => new Promise((resolve,reject) => {
  const child=execFile(binary,args,{timeout:10000,maxBuffer:2*1024*1024,windowsHide:true},(error,stdout,stderr)=>{
    if(error){error.stderr=stderr;reject(error);} else resolve(stdout.trim());
  });
  child.stdin.on('error',()=>{});
  child.stdin.end(bytes);
});
const id = value => {
  if (typeof value !== 'string' || !/^[0-9]{1,20}$/.test(value)) throw new Error('node IDs must be decimal strings');
  return value;
};
const integer = value => {
  if (typeof value !== 'string' || !/^-?[0-9]{1,19}$/.test(value)) throw new Error('integer must be a decimal string');
  return value;
};
const text = {type:'string'};
const schema = (properties, required) => ({type:'object',properties,required,additionalProperties:false});
const tools = [
  {name:'network_list',description:'List isolated networks in the authorized directory.',inputSchema:schema({},[])},
  {name:'network_inspect',description:'Read checked graph facts with stable statement and node IDs. Filter by text and page results.',inputSchema:schema({network:text,query:text,offset:{type:'integer',minimum:0},limit:{type:'integer',minimum:1,maximum:100}},['network'])},
  {name:'network_check',description:'Check a persisted Bina program without running it.',inputSchema:schema({network:text},['network'])},
  {name:'network_propose_integer',description:'Replace one integer literal fact by expected node ID in a NEW candidate network. The original graph is not overwritten.',inputSchema:schema({network:text,statement:text,expected_object:text,value:text,candidate:text},['network','statement','expected_object','value','candidate'])},
  {name:'network_commit_integer',description:'Commit an integer replacement in a .bnet file using the exact revision returned by inspect. Validated, atomic, rejects stale versions.',inputSchema:schema({network:text,revision:text,statement:text,expected_object:text,value:text},['network','revision','statement','expected_object','value'])},
  {name:'network_edit_open',description:'Open a resident, isolated .bnet editing session; no disk writes until explicit save.',inputSchema:schema({network:text},['network'])},
  {name:'network_edit',description:'Operate on a resident editor. set requires statement, expected_object and value; object requires statement. Undo covers unsaved edits; close refuses unsaved edits; discard closes without saving.',inputSchema:schema({session:text,action:{type:'string',enum:['status','run','object','set','undo','save','close','discard']},statement:text,expected_object:text,value:text},['session','action'])},
  {name:'network_run',description:'Interpret a checked graph using the current pure, bounded Bina runtime.',inputSchema:schema({network:text},['network'])}
];
const handlers = {
  network_list: async () => ({networks:(await readdir(root,{withFileTypes:true})).filter(x=>(x.name.endsWith('.bnet') ? x.isFile() : x.isDirectory()) && /^[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}(?:\.bnet)?$/.test(x.name)).map(x=>x.name).sort()}),
  network_inspect: async a => {
    const path=await existing(a.network);
    const bytes=path.endsWith('.bnet')?await snapshot(path):null;
    const lines=(bytes?await callSnapshot(['inspect-snapshot',path],bytes):await call(['inspect',path])).split('\n');
    const stats=lines.shift();
    const q=a.query??'';
    if(typeof q!=='string'||q.length>200) throw new Error('invalid query');
    const offset=a.offset??0, limit=a.limit??30;
    if(!Number.isSafeInteger(offset)||offset<0||!Number.isSafeInteger(limit)||limit<1||limit>100) throw new Error('invalid page');
    const rows=lines.filter(line=>line.includes(q));
    return {network:a.network,...(bytes?{revision:digest(bytes)}:{}),stats,total:rows.length,offset,facts:rows.slice(offset,offset+limit)};
  },
  network_check: async a=>({result:await call(['check',await existing(a.network)])}),
  network_propose_integer: async a=>({candidate:a.candidate,result:await call(['propose-int',await existing(a.network),id(a.statement),id(a.expected_object),integer(a.value),await fresh(a.candidate)])}),
  network_commit_integer: async a=>{
    const path=await existing(a.network);
    const bytes=await snapshot(path);
    if(typeof a.revision!=='string'||a.revision!==digest(bytes)) throw new Error('checkpoint version conflict');
    return {result:await callSnapshot(['commit-int',path,id(a.statement),id(a.expected_object),integer(a.value)],bytes)};
  },
  network_edit_open: async a=>editors.open(await existing(a.network)),
  network_edit: async a=>{
    if(typeof a.session!=='string') throw new Error('invalid editor session');
    let command;
    if(a.action==='set'){
      command=['set',id(a.statement),id(a.expected_object),integer(a.value)].join(' ');
    } else if(a.action==='object'){
      if(a.expected_object!==undefined||a.value!==undefined) throw new Error('unexpected editor arguments');
      command='object '+id(a.statement);
    } else if(['status','run','undo','save','close','discard'].includes(a.action)){
      if(['statement','expected_object','value'].some(k=>a[k]!==undefined)) throw new Error('unexpected editor arguments');
      command=a.action;
    } else throw new Error('invalid editor action');
    return editors.send(a.session,command);
  },
  network_run: async a=>({result:await call(['run',await existing(a.network)])})
};
let initialized=false;
const reply = (id, result) => process.stdout.write(JSON.stringify({jsonrpc:'2.0',id,result})+'\n');
const error = (id, code, message) => process.stdout.write(JSON.stringify({jsonrpc:'2.0',id,error:{code,message}})+'\n');
for await (const line of createInterface({input:process.stdin,crlfDelay:Infinity})) {
  let msg;
  try { msg=JSON.parse(line); } catch { error(null,-32700,'parse error'); continue; }
  if(!msg || msg.jsonrpc!=='2.0'||typeof msg.method!=='string'){error(msg?.id??null,-32600,'invalid request');continue;}
  if(!Object.hasOwn(msg,'id')) {if(msg.method==='notifications/initialized')initialized=true;continue;}
  try {
    if(msg.method==='initialize'){
      const requested=msg.params?.protocolVersion;
      reply(msg.id,{protocolVersion:['2024-11-05','2025-03-26','2025-06-18','2025-11-25'].includes(requested)?requested:'2025-03-26',capabilities:{tools:{}},serverInfo:{name:'webcode-bina',version:'0.1.0-alpha.1'}});
    } else if(msg.method==='ping') reply(msg.id,{});
    else if(!initialized) error(msg.id,-32002,'server not initialized');
    else if(msg.method==='tools/list') reply(msg.id,{tools});
    else if(msg.method==='tools/call'){
      const n=msg.params?.name,a=msg.params?.arguments??{};
      const spec=tools.find(t=>t.name===n);
      if(!spec||!a||typeof a!=='object'||Array.isArray(a)||Object.keys(a).some(k=>!Object.hasOwn(spec.inputSchema.properties,k))||spec.inputSchema.required.some(k=>!Object.hasOwn(a,k))) {error(msg.id,-32602,'invalid tool arguments');continue;}
      try {reply(msg.id,{content:[{type:'text',text:JSON.stringify(await handlers[n](a))}]});}
      catch(e){reply(msg.id,{isError:true,content:[{type:'text',text:String(e.stderr||e.message).slice(0,1000)}]});}
    } else error(msg.id,-32601,'method not found');
  } catch {error(msg.id,-32603,'internal error');}
}
editors.closeAll();
