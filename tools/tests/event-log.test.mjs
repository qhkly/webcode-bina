import {test} from 'node:test';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {mkdtempSync, cpSync, readFileSync, writeFileSync, readdirSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawn, spawnSync} from 'node:child_process';
const root=fileURLToPath(new URL('../..',import.meta.url));
const cli=resolve(process.env.BINA_CLI ?? join(root,'target/debug/bina'));
const sample=join(root,'examples/event-log');
const key=n=>n.toString(16).padStart(32,'0');
const cursors=['zero','one','two','three','four'];
function fixture(t){
    const dir=mkdtempSync(join(tmpdir(),'bina-event-log-'));
    t.after(()=>rmSync(dir,{recursive:true,force:true}));
    const src=join(dir,'source'),store=join(dir,'store'),decl=join(src,'mall-log.bapp');cpSync(sample,src,{recursive:true});
    const args=(...a)=>['app',decl,store,...a];
    const invoke=(...a)=>spawnSync(cli,args(...a),{encoding:'utf8',timeout:15000});
    const get=(...a)=>{const r=invoke(...a);assert.equal(r.status,0,r.stderr);return JSON.parse(r.stdout);};
    const ok=(expected,...a)=>assert.deepEqual(get(...a),expected);
    const fail=(pattern,...a)=>{const r=invoke(...a);assert.notEqual(r.status,0);assert.equal(r.stdout.trim(),'');assert.match(r.stderr,pattern);};
    function digest(){const h=createHash('sha256');function walk(d){for(const f of readdirSync(d,{withFileTypes:true}).sort((a,b)=>a.name.localeCompare(b.name))){if(f.name==='writer.lock')continue;const p=join(d,f.name);if(f.isDirectory())walk(p);else{h.update(f.name);h.update(readFileSync(p));}}}walk(store);return h.digest('hex');}
    function replay(product,available,prefix=''){
        ok({available},prefix+'stock',product);ok({available},prefix+'replay',product);
    }
    async function retry(...a){
        for(let i=0;i<50;i++){
            const r=await new Promise((res,rej)=>{
                const c=spawn(cli,args(...a));let stdout='',stderr='';
                c.stdout.on('data',d=>stdout+=d);c.stderr.on('data',d=>stderr+=d);c.on('error',rej);c.on('close',status=>res({status,stdout,stderr}));
            });
            if(r.status===0)return JSON.parse(r.stdout);
            assert.match(r.stderr,/writer.lock held/);await new Promise(r=>setTimeout(r,20));
        }
        throw Error('lock retry exhausted');
    }
    return {src,decl,store,get,ok,fail,digest,replay,retry};
}
test('stock reservation and immutable event are one effect, ordered replay by independent clients does not consume',t=>{
    const q=fixture(t);q.ok({result:'initialized'},'init');let before=q.digest();
    q.ok({sequence:0},'next','zero');q.ok({result:'absent'},'read','one');q.ok({sequence:0},'status',key(1));q.replay('tea',2);q.replay('cup',3);assert.equal(q.digest(),before);
    q.ok({result:'reserved'},'reserve',key(1),'tea');q.ok({sequence:1},'status',key(1));q.replay('tea',1);
    before=q.digest();q.ok({result:'already-reserved'},'reserve',key(1),'tea');q.ok({result:'request-conflict'},'reserve',key(1),'cup');assert.equal(q.digest(),before);
    q.ok({result:'reserved'},'reserve',key(2),'cup');q.ok({result:'reserved'},'reserve',key(3),'tea');q.replay('tea',0);q.replay('cup',2);
    before=q.digest();q.ok({result:'sold-out'},'reserve',key(4),'tea');q.ok({sequence:0},'status',key(4));assert.equal(q.digest(),before);
    q.ok({result:'reserved'},'reserve',key(4),'cup');q.replay('cup',1);
    before=q.digest();q.ok({result:'log-full'},'reserve',key(5),'cup');q.ok({sequence:0},'status',key(5));q.ok({result:'already-reserved'},'reserve',key(4),'cup');q.replay('cup',1);
    const units=cursors.slice(1).map(cursor=>q.get('read-unit',cursor).result);
    assert.deepEqual(new Set([units[0],units[2]]),new Set(['tea-one','tea-two']));
    assert.ok(units[1].startsWith('cup-') && units[3].startsWith('cup-') && units[1]!==units[3]);
    const expected=['tea-reserved','cup-reserved','tea-reserved','cup-reserved'].map((event,i)=>[event,units[i]]);
    // Two independently restarted callers can rewind and follow their own cursors.
    for(const start of [0,2,0]){
        let cursor=start;
        while(cursor<4){q.ok({sequence:cursor+1},'next',cursors[cursor]);cursor++;q.ok({result:expected[cursor-1][0]},'read',cursors[cursor]);q.ok({result:expected[cursor-1][1]},'read-unit',cursors[cursor]);}
        q.ok({sequence:0},'next','four');
    }
    for(let i=1;i<=4;i++)q.ok({sequence:i},'status',key(i));
    assert.equal(q.digest(),before);
});
test('private log and request identity reuse are scoped separately, including same sequence and key',t=>{
    const q=fixture(t);q.ok({result:'initialized'},'init');
    q.ok({result:'reserved'},'private-reserve',key(1),'cup');
    let before=q.digest();q.ok({sequence:0},'next','zero');q.ok({sequence:0},'status',key(1));q.ok({result:'absent'},'read','one');q.replay('cup',3);assert.equal(q.digest(),before);
    q.ok({result:'reserved'},'reserve',key(1),'tea');
    q.ok({result:'tea-reserved'},'read','one');q.ok({result:'cup-reserved'},'private-read','one');q.ok({result:'private-cup'},'private-read-unit','one');
    q.ok({sequence:1},'status',key(1));q.ok({sequence:1},'private-status',key(1));q.replay('tea',1);q.replay('cup',0,'private-');
    before=q.digest();q.fail(/input|key/i,'reserve','not-a-key','tea');q.fail(/input|type/i,'reserve',key(2),'private-tea');assert.equal(q.digest(),before);
});
test('late failure after stock write and event creation rolls back request, sequence, stock and log',t=>{
    const q=fixture(t),p=join(q.src,'reserve.bina'),body=readFileSync(p,'utf8'),needle='            1\n';
    assert.equal(body.split(needle).length,2);
    writeFileSync(p,body.replace(needle,'            let late:Bool=assert(false,"late log failure");\n            1\n'));
    q.ok({result:'initialized'},'init');const before=q.digest();
    q.fail(/late log failure/,'reserve',key(1),'tea');assert.equal(q.digest(),before);
    q.ok({sequence:0},'status',key(1));q.ok({sequence:0},'next','zero');q.replay('tea',2);
    writeFileSync(p,body);q.ok({result:'reserved'},'reserve',key(1),'tea');q.ok({sequence:1},'status',key(1));q.replay('tea',1);
});
test('event update is denied through both reservation and read-only grants; private names remain inaccessible',t=>{
    const q=fixture(t);q.ok({result:'initialized'},'init');q.ok({result:'reserved'},'reserve',key(1),'tea');let before=q.digest();
    const reserve=join(q.src,'reserve.bina'),body=readFileSync(reserve,'utf8');
    writeFileSync(reserve,body.replace('        if refs.get(previous,"event-product")','        let forbidden:Bool=refs.set(previous,"event-product",product);\n        if refs.get(previous,"event-product")'));
    q.fail(/read.only|permission|write budget|not writable/i,'reserve',key(1),'cup');assert.equal(q.digest(),before);writeFileSync(reserve,body);
    const read=join(q.src,'read.bina'),original=readFileSync(read,'utf8');
    writeFileSync(read,'import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool;\n'+original.replace('        let product:Ref=','        let forbidden:Bool=refs.set(event,"event-product",refs.named("cup"));\n        let product:Ref='));
    q.fail(/read.only|permission|write budget|not writable/i,'read','one');assert.equal(q.digest(),before);
    writeFileSync(read,'import refs.named(name:Bytes)->Ref;\nimport refs.get(owner:Ref,field:Bytes)->Ref;\nfn main()->Int {let x:Ref=refs.get(refs.named("private-tea"),"stock-status");1}\n');
    q.fail(/ungranted|unknown/i,'read','one');assert.equal(q.digest(),before);
    writeFileSync(read,original);q.ok({result:'tea-reserved'},'read','one');
});
test('independent concurrent publishers assign a unique contiguous sequence; two clients can replay simultaneously with lock retry',async t=>{
    const q=fixture(t);q.ok({result:'initialized'},'init');
    const duplicate=await Promise.all(Array.from({length:4},()=>q.retry('reserve',key(1),'tea')));
    assert.equal(duplicate.filter(x=>x.result==='reserved').length,1);assert.equal(duplicate.filter(x=>x.result==='already-reserved').length,3);
    const writers=await Promise.all([q.retry('reserve',key(2),'tea'),q.retry('reserve',key(3),'cup'),q.retry('reserve',key(4),'cup')]);
    assert.ok(writers.every(x=>x.result==='reserved'));
    const seqs=Array.from({length:4},(_,i)=>q.get('status',key(i+1)).sequence);assert.deepEqual([...seqs].sort(),[1,2,3,4]);
    for(let i=0;i<seqs.length;i++)q.ok({result:i<2?'tea-reserved':'cup-reserved'},'read',cursors[seqs[i]]);
    const before=q.digest();
    async function reader(){const events=[];let cursor=0;for(let i=0;i<4;i++){const next=await q.retry('next',cursors[cursor]);assert.equal(next.sequence,cursor+1);cursor=next.sequence;events.push(await q.retry('read',cursors[cursor]));}assert.deepEqual(await q.retry('next','four'),{sequence:0});return events;}
    const [a,b]=await Promise.all([reader(),reader()]);assert.deepEqual(a,b);q.replay('tea',0);q.replay('cup',1);assert.equal(q.digest(),before);
});
