import {test} from 'node:test';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {mkdtempSync, readFileSync, writeFileSync, readdirSync, rmSync, cpSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawn, spawnSync} from 'node:child_process';

const root=fileURLToPath(new URL('../..',import.meta.url));
const cli=resolve(process.env.BINA_CLI ?? join(root,'target/debug/bina'));
const sample=join(root,'examples/message-queue');
const key=n=>n.toString(16).padStart(32,'0');
function fixture(t){
    const dir=mkdtempSync(join(tmpdir(),'bina-message-queue-'));
    t.after(()=>rmSync(dir,{recursive:true,force:true}));
    const src=join(dir,'source'), store=join(dir,'store');
    cpSync(sample,src,{recursive:true});
    const decl=join(src,'queue.bapp');
    const args=(...a)=>['app',decl,store,...a];
    const invoke=(...a)=>spawnSync(cli,args(...a),{encoding:'utf8',timeout:15000});
    function ok(expected,...a){const r=invoke(...a);assert.equal(r.status,0,r.stderr);assert.deepEqual(JSON.parse(r.stdout),{result:expected});}
    function fail(match,...a){const r=invoke(...a);assert.notEqual(r.status,0);assert.equal(r.stdout.trim(),'');assert.match(r.stderr,match);}
    function digest(){const h=createHash('sha256');function walk(d){for(const f of readdirSync(d,{withFileTypes:true}).sort((a,b)=>a.name.localeCompare(b.name))){if(f.name==='writer.lock')continue;const p=join(d,f.name);if(f.isDirectory())walk(p);else{h.update(f.name);h.update(readFileSync(p));}}}walk(store);return h.digest('hex');}
    function attempt(...a){return new Promise((res,rej)=>{const c=spawn(cli,args(...a));let stdout='',stderr='';c.stdout.on('data',d=>stdout+=d);c.stderr.on('data',d=>stderr+=d);c.on('error',rej);c.on('close',status=>res({status,stdout,stderr}));});}
    async function retry(...a){for(let n=0;n<50;n++){const r=await attempt(...a);if(r.status===0)return JSON.parse(r.stdout).result;assert.match(r.stderr,/writer.lock held/);await new Promise(r=>setTimeout(r,20));}throw Error('lock retry exhausted');}
    return {src,invoke,ok,fail,digest,retry};
}
test('durable ordered pending messages, idempotent publish and ack, bounded retention and read-only operations',t=>{
    const q=fixture(t);q.ok('initialized','init');
    let before=q.digest();q.ok('empty','next');q.ok('absent','read','slot-1');q.ok('absent','ack','slot-1');assert.equal(q.digest(),before);
    q.fail(/input|key/i,'publish','xyz','tea');q.fail(/input|type/i,'publish',key(1),'slot-1');assert.equal(q.digest(),before);
    q.ok('published','publish',key(1),'tea');q.ok('published','publish',key(2),'cup');
    before=q.digest();q.ok('already-published','publish',key(1),'tea');q.ok('request-conflict','publish',key(1),'cup');q.ok('slot-1','next');q.ok('tea','read','slot-1');assert.equal(q.digest(),before);
    q.ok('acknowledged','ack','slot-1');before=q.digest();q.ok('already-acknowledged','ack','slot-1');q.ok('acknowledged','read','slot-1');q.ok('slot-2','next');q.ok('cup','read','slot-2');q.ok('already-published','publish',key(1),'tea');assert.equal(q.digest(),before);
    for(let i=3;i<=8;i++)q.ok('published','publish',key(i),'tea');
    before=q.digest();q.ok('full','publish',key(9),'cup');q.ok('already-published','publish',key(8),'tea');assert.equal(q.digest(),before);
    for(let i=2;i<=8;i++){q.ok('slot-'+i,'next');q.ok('acknowledged','ack','slot-'+i);}
    before=q.digest();q.ok('empty','next');q.ok('full','publish',key(9),'cup');assert.equal(q.digest(),before);
});
test('late failure rolls back key, pending slot and immutable event atomically',t=>{
    const q=fixture(t);const p=join(q.src,'publish.bina');let body=readFileSync(p,'utf8');
    const needle='            1\n';assert.ok(body.includes(needle));body=body.replace(needle,'            let injected:Bool=assert(refs.count(refs.named("message-kind"),kind)<=1,"injected late failure");\n            1\n');
    writeFileSync(p,body);
    q.ok('initialized','init');q.ok('published','publish',key(1),'tea');const before=q.digest();q.fail(/injected late failure/,'publish',key(10),'tea');assert.equal(q.digest(),before);
    q.ok('slot-1','next');q.ok('absent','read','slot-2');q.ok('published','publish',key(10),'cup');q.ok('cup','read','slot-2');
});
test('independent concurrent processes serialize publish and ack with explicit lock retries',async t=>{
    const q=fixture(t);q.ok('initialized','init');
    const a=await Promise.all(Array.from({length:4},()=>q.retry('publish',key(1),'tea')));
    assert.equal(a.filter(x=>x==='published').length,1);assert.equal(a.filter(x=>x==='already-published').length,3);
    const b=await Promise.all(Array.from({length:7},(_,i)=>q.retry('publish',key(i+2),'cup')));assert.deepEqual(b,Array(7).fill('published'));
    const before=q.digest();q.ok('full','publish',key(9),'tea');assert.equal(q.digest(),before);
    const c=await Promise.all(Array.from({length:4},()=>q.retry('ack','slot-1')));
    assert.equal(c.filter(x=>x==='acknowledged').length,1);assert.equal(c.filter(x=>x==='already-acknowledged').length,3);
    q.ok('slot-2','next');for(let i=2;i<=8;i++)q.ok('cup','read','slot-'+i);
});
test('event records cannot be modified through the acknowledgement grant',t=>{
    const q=fixture(t);
    const p=join(q.src,'ack.bina');
    let body=readFileSync(p,'utf8');
    body=body.replace('            let updated:Bool=', '            let forbidden:Bool=refs.set(event,"message-kind",refs.get(event,"message-kind"));\n            let updated:Bool=');
    writeFileSync(p,body);
    q.ok('initialized','init');q.ok('published','publish',key(1),'tea');
    const before=q.digest();
    q.fail(/read.only|permission|not writable|write grant|write target|not authorized|outside/i,'ack','slot-1');
    assert.equal(q.digest(),before);q.ok('tea','read','slot-1');q.ok('slot-1','next');
});
test('read grants fail closed even if implementation tries to write a slot',t=>{
    const q=fixture(t); const p=join(q.src,'read.bina');
    let body=readFileSync(p,'utf8');
    body='import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool;\n'+body;
    body=body.replace('        if refs.get(position,','        let forbidden:Bool=refs.set(position,"slot-state",refs.named("acknowledged"));\n        if refs.get(position,');
    writeFileSync(p,body);
    q.ok('initialized','init');q.ok('published','publish',key(1),'tea');
    const before=q.digest();
    q.fail(/read.only|permission|not writable|write grant|write target|not authorized|outside|budget/i,'read','slot-1');
    assert.equal(q.digest(),before);q.ok('slot-1','next');
});
