import {test} from 'node:test';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {mkdtempSync,cpSync,readFileSync,writeFileSync,readdirSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawn,spawnSync} from 'node:child_process';
import {createInterface} from 'node:readline';
const root=fileURLToPath(new URL('../..',import.meta.url));
const cli=resolve(process.env.BINA_CLI??join(root,'target/debug/bina'));
const sample=join(root,'examples/combined-mall');
const key=n=>n.toString(16).padStart(32,'0');
const text=s=>'text:'+Buffer.from(s).toString('hex');
function fixture(t){
    const dir=mkdtempSync(join(tmpdir(),'bina-combined-mall-'));
    t.after(()=>rmSync(dir,{recursive:true,force:true}));
    const src=join(dir,'sample'),store=join(dir,'store'),decl=join(src,'mall.bapp');cpSync(sample,src,{recursive:true});
    const cmd=(...args)=>['app',decl,store,...args];
    const invoke=(...args)=>spawnSync(cli,cmd(...args),{encoding:'utf8',timeout:15000});
    function get(...args){const r=invoke(...args);assert.equal(r.status,0,r.stderr);return JSON.parse(r.stdout);}
    function fail(pattern,...args){const r=invoke(...args);assert.notEqual(r.status,0);assert.equal(r.stdout.trim(),'');assert.match(r.stderr,pattern);}
    function digest(){const h=createHash('sha256');function walk(d){for(const f of readdirSync(d,{withFileTypes:true}).sort((a,b)=>a.name.localeCompare(b.name))){if(f.name==='writer.lock')continue;const p=join(d,f.name);if(f.isDirectory())walk(p);else{h.update(f.name);h.update(readFileSync(p));}}}walk(store);return h.digest('hex');}
    async function session(body){
        const child=spawn(cli,['app-session',decl,store]);let stderr='';child.stderr.on('data',d=>stderr+=d);
        const done=new Promise((res,rej)=>{child.on('error',rej);child.on('close',res);});
        const lines=createInterface({input:child.stdout})[Symbol.asyncIterator]();
        let ended=false;
        try {const call=async(...a)=>{child.stdin.write(a.join(' ')+'\n');const r=await lines.next();assert(!r.done,stderr);return JSON.parse(r.value);};await body(call);child.stdin.end();ended=true;assert.equal(await done,0,stderr);} finally {if(!ended){child.kill();await done.catch(()=>{});}}
    }
    async function retry(...args){for(let i=0;i<50;i++){const r=await new Promise((res,rej)=>{const c=spawn(cli,cmd(...args));let stdout='',stderr='';c.stdout.on('data',d=>stdout+=d);c.stderr.on('data',d=>stderr+=d);c.on('error',rej);c.on('close',status=>res({status,stdout,stderr}));});if(r.status===0)return JSON.parse(r.stdout);assert.match(r.stderr,/writer.lock held/);await new Promise(r=>setTimeout(r,20));}throw Error('lock retry exhausted');}
    assert.deepEqual(get('init'),{result:'initialized'});
    return {src,get,fail,digest,session,retry};
}
test('one persisted mall: dynamic keyword discovery drives reservation, invalidates live cache, and two readers independently replay', {timeout:20000}, async t=>{
    const q=fixture(t), term=text('乌龙茶'), secret=text('仅内部');
    await q.session(async call=>{
        const eq=async(expected,...args)=>assert.deepEqual(await call(...args),expected);
        await eq({matches:0},'public-search',term);await eq({result:'added'},'public-add',term,'tea');
        await eq({result:'added'},'private-add',secret,'cup');await eq({matches:0},'public-search',secret);await eq({matches:0},'public-available-search',secret);await eq({matches:2},'private-search',secret);await eq({matches:2},'private-available-search',secret);
        const discovered=await call('public-available-search',term);assert.equal(discovered.matches,1);const product=['tea','cup'][Math.log2(discovered.matches)];
        await eq({available:5},'cached');await eq({available:5},'cached');await eq({hits:1},'hits');
        await eq({available:2},'private-cached');await eq({result:'reserved'},'reserve',key(1),product);
        await eq({hits:-1},'hits');await eq({hits:-1},'private-hits');await eq({available:4},'cached');await eq({available:4},'total');
        await eq({available:4},'cached');await eq({hits:1},'hits');await eq({available:2},'private-cached');
        await eq({result:'already-reserved'},'reserve',key(1),product);await eq({result:'request-conflict'},'reserve',key(1),'cup');
        await eq({sequence:1},'status',key(1));await eq({available:1},'stock',product);await eq({available:1},'replay',product);await eq({available:3},'replay','cup');
        await eq({result:'cleared'},'clear');await eq({hits:-1},'hits');await eq({available:4},'cached');
    });
    const before=q.digest();await q.session(async call=>{assert.deepEqual(await call('hits'),{hits:-1});assert.deepEqual(await call('cached'),{available:4});assert.deepEqual(await call('public-search',term),{matches:1});assert.deepEqual(await call('status',key(1)),{sequence:1});});
    const replay=async()=>{const next=await q.retry('next','zero');assert.deepEqual(next,{sequence:1});return [await q.retry('read','one'),await q.retry('read-unit','one'),await q.retry('next','one')];};
    const [a,b]=await Promise.all([replay(),replay()]);assert.deepEqual(a,b);assert.equal(a[0].result,'tea-reserved');assert.match(a[1].result,/^tea-(one|two)$/);assert.deepEqual(a[2],{sequence:0});assert.equal(q.digest(),before);
});
test('one mall: late reservation fault rolls back all persistent effects, preserves catalog and cache recomputation; competing requests stay atomic', {timeout:20000}, async t=>{
    const q=fixture(t),term=text('陶瓷');assert.deepEqual(q.get('public-add',term,'cup'),{result:'added'});const before=q.digest();
    const reserve=join(q.src,'reserve.bina'),original=readFileSync(reserve,'utf8');
    const needle='            1\n        }';assert.equal(original.split(needle).length,2);writeFileSync(reserve,original.replace(needle,'            let fault:Bool=assert(false,"combined late fault");\n'+needle));
    q.fail(/combined late fault/,'reserve',key(2),'cup');assert.equal(q.digest(),before);writeFileSync(reserve,original);
    await q.session(async call=>{assert.deepEqual(await call('public-search',term),{matches:2});assert.deepEqual(await call('status',key(2)),{sequence:0});assert.deepEqual(await call('cached'),{available:5});assert.deepEqual(await call('total'),{available:5});assert.deepEqual(await call('next','zero'),{sequence:0});});
    const races=await Promise.all(Array.from({length:3},()=>q.retry('reserve',key(2),'cup')));assert.equal(races.filter(r=>r.result==='reserved').length,1);assert.equal(races.filter(r=>r.result==='already-reserved').length,2);
    assert.deepEqual(q.get('private-status',key(2)),{sequence:0});assert.deepEqual(q.get('private-stock','cup'),{available:1});
    const after=q.digest();await q.session(async call=>{assert.deepEqual(await call('cached'),{available:4});assert.deepEqual(await call('replay','cup'),{available:2});assert.deepEqual(await call('status',key(2)),{sequence:1});});assert.equal(q.digest(),after);
    // Even across the combined app, the public read grant cannot retrieve a private stock unit.
    const read=join(q.src,'read.bina'),readSrc=readFileSync(read,'utf8');writeFileSync(read,'import refs.named(name:Bytes)->Ref;\nimport refs.get(owner:Ref,field:Bytes)->Ref;\nfn main()->Int {let x:Ref=refs.get(refs.named("private-cup"),"stock-status");1}\n');q.fail(/ungranted|unknown/i,'read','one');assert.equal(q.digest(),after);writeFileSync(read,readSrc);
});
test('combined mall bounded capacity: sold-out and full log leave search, stock, request identity and replay unchanged', {timeout:20000}, async t=>{
    const q=fixture(t),tea=text('tea'),cup=text('cup');
    assert.deepEqual(q.get('public-add',tea,'tea'),{result:'added'});assert.deepEqual(q.get('public-add',cup,'cup'),{result:'added'});
    for(let n=1;n<=2;n++)assert.deepEqual(q.get('reserve',key(n),'tea'),{result:'reserved'});
    const before=q.digest();assert.deepEqual(q.get('reserve',key(3),'tea'),{result:'sold-out'});assert.deepEqual(q.get('status',key(3)),{sequence:0});assert.deepEqual(q.get('public-search',tea),{matches:1});assert.deepEqual(q.get('public-available-search',tea),{matches:0});assert.deepEqual(q.get('public-available-search',cup),{matches:2});assert.equal(q.digest(),before);
    for(let n=3;n<=4;n++)assert.deepEqual(q.get('reserve',key(n),'cup'),{result:'reserved'});
    const full=q.digest();assert.deepEqual(q.get('reserve',key(5),'cup'),{result:'log-full'});assert.deepEqual(q.get('status',key(5)),{sequence:0});
    await q.session(async call=>{assert.deepEqual(await call('public-search',cup),{matches:2});assert.deepEqual(await call('cached'),{available:1});assert.deepEqual(await call('total'),{available:1});assert.deepEqual(await call('replay','tea'),{available:0});assert.deepEqual(await call('replay','cup'),{available:1});assert.deepEqual(await call('next','four'),{sequence:0});});assert.equal(q.digest(),full);
});
