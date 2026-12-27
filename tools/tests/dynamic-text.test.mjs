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
const fixture=join(root,'examples/dynamic-text');
const text=s=>'text:'+Buffer.from(s,'utf8').toString('hex');
function instance(t){
    const dir=mkdtempSync(join(tmpdir(),'bina-dynamic-text-'));
    t.after(()=>rmSync(dir,{recursive:true,force:true}));
    const src=join(dir,'source'),store=join(dir,'store'),decl=join(src,'catalog.bapp');
    cpSync(fixture,src,{recursive:true});
    const invoke=(...args)=>spawnSync(cli,['app',decl,store,...args],{encoding:'utf8',timeout:15000});
    const ok=(expected,...args)=>{const r=invoke(...args);assert.equal(r.status,0,r.stderr);assert.deepEqual(JSON.parse(r.stdout),expected);};
    const fail=(pattern,...args)=>{const r=invoke(...args);assert.notEqual(r.status,0);assert.equal(r.stdout.trim(),'');assert.match(r.stderr,pattern);};
    function digest(){const h=createHash('sha256');function walk(d){for(const f of readdirSync(d,{withFileTypes:true}).sort((a,b)=>a.name.localeCompare(b.name))){if(f.name==='writer.lock')continue;const p=join(d,f.name);if(f.isDirectory())walk(p);else{h.update(f.name);h.update(readFileSync(p));}}}walk(store);return h.digest('hex');}
    return {src,decl,store,invoke,ok,fail,digest};
}
test('fresh dynamic UTF-8 term identities are exact, scoped and durable; no lookup mutation',t=>{
    const q=instance(t);q.ok({result:'initialized'},'init');let before=q.digest();
    q.ok({matches:0},'public-search',text('茶'));q.ok({length:3},'length',text('茶'));q.ok({length:7},'length',text('tea cup'));assert.equal(q.digest(),before);
    q.ok({result:'added'},'public-add',text('茶'),'tea');q.ok({matches:1},'public-search',text('茶'));q.ok({matches:0},'private-search',text('茶'));
    before=q.digest();q.ok({result:'already-present'},'public-add',text('茶'),'tea');q.ok({result:'same'},'public-same',text('茶'),text('茶'));assert.equal(q.digest(),before);
    q.ok({result:'added'},'public-add',text('茶'),'cup');q.ok({matches:3},'public-search',text('茶'));
    q.ok({result:'added'},'private-add',text('茶'),'cup');
    q.ok({matches:3},'public-search',text('茶'));q.ok({matches:2},'private-search',text('茶'));
    q.ok({result:'added'},'public-add',text('é'),'tea');q.ok({result:'added'},'public-add',text('e\u0301'),'cup');
    q.ok({matches:1},'public-search',text('é'));q.ok({matches:2},'public-search',text('e\u0301'));q.ok({result:'different-or-unknown'},'public-same',text('é'),text('e\u0301'));
    q.ok({result:'added'},'public-add',text('123456789012345'),'tea');q.ok({length:15},'length',text('123456789012345'));q.ok({matches:1},'public-search',text('123456789012345'));
    q.ok({result:'added'},'public-add',text('tea cup'),'cup');q.ok({matches:2},'public-search',text('tea cup'));
});
test('canonical text boundaries, mixed encodings and remote exposure reject without persistent effects',t=>{
    const q=instance(t);q.ok({result:'initialized'},'init');const before=q.digest();
    for(const invalid of ['text:','text:0','text:FF','text:ff','text:00','text:61zz','00000000000000000000000000000001']){
        q.fail(/text input|text value/,'public-add',invalid,'tea');
    }
    assert.equal(q.digest(),before);
    const original=readFileSync(q.decl,'utf8');
    writeFileSync(q.decl,original.replace('text-domain private-words','value-domain private-words'));
    q.fail(/cannot mix key and text encodings/,'public-search',text('茶'));
    writeFileSync(q.decl,original+'\ninterface test-contract\n');
    q.fail(/text domains are local only/,'public-search',text('茶'));
    writeFileSync(q.decl,original.replace('text-domain public-words','value-domain public-words').replace('text-domain private-words','value-domain private-words'));
    q.fail(/not bound/,'public-search','00000000000000000000000000000001');
    writeFileSync(q.decl,original);
    assert.equal(q.digest(),before);
    // Crossing the legacy compact 15-byte representation boundary is valid
    // exact text, not an invalid wire value.
    const extended='1234567890123456';
    q.ok({result:'added'},'public-add',text(extended),'tea');
    const after=q.digest();
    q.ok({length:16},'length',text(extended));
    q.ok({matches:1},'public-search',text(extended));
    q.ok({matches:0},'public-search',text(extended.slice(0,15)));
    assert.equal(q.digest(),after);
});
test('after failed staged new text and tag both disappear; same text can be retried',t=>{
    const q=instance(t),p=join(q.src,'add.bina'),body=readFileSync(p,'utf8');
    const needle='        1\n';assert.equal(body.split(needle).length,2);
    writeFileSync(p,body.replace(needle,'        let late:Bool=assert(byte_len(term)!=3,"late tag failure");\n        1\n'));
    q.ok({result:'initialized'},'init');const before=q.digest();
    q.fail(/late tag failure/,'public-add',text('茶'),'tea');assert.equal(q.digest(),before);
    q.ok({matches:0},'public-search',text('茶'));assert.equal(q.digest(),before);
    writeFileSync(p,body);q.ok({result:'added'},'public-add',text('茶'),'cup');q.ok({matches:2},'public-search',text('茶'));
});
test('guest may not derive ungranted text or use read grant to intern; both deny without mutation',t=>{
    const q=instance(t),p=join(q.src,'add.bina'),body=readFileSync(p,'utf8');
    writeFileSync(p,body.replace('keys.intern(term)','keys.intern("ungranted")'));
    q.ok({result:'initialized'},'init');const before=q.digest();
    q.fail(/not granted as an input/,'public-add',text('茶'),'tea');assert.equal(q.digest(),before);
    const search=join(q.src,'search.bina');
    writeFileSync(search,'import keys.input(index:Int)->Bytes;\nimport keys.intern(value:Bytes)->Ref;\nfn main()->Int {let k:Ref=keys.intern(keys.input(1));1}\n');
    q.fail(/ungranted host import|read.only|denied/,'public-search',text('茶'));assert.equal(q.digest(),before);
});
test('app-session accepts encoded whitespace text and observes writes in the same host',t=>{
    const q=instance(t);q.ok({result:'initialized'},'init');
    const k=text('tea cup');
    const input=['public-search '+k,'public-add '+k+' tea','public-search '+k,'public-add '+k+' cup','public-search '+k,'private-search '+k,'quit'].join('\n')+'\n';
    const r=spawnSync(cli,['app-session',q.decl,q.store],{input,encoding:'utf8',timeout:15000});assert.equal(r.status,0,r.stderr);
    assert.deepEqual(r.stdout.trim().split('\n').map(JSON.parse),[{matches:0},{result:'added'},{matches:1},{result:'added'},{matches:3},{matches:0}]);
    q.ok({matches:3},'public-search',k);
});

test('independent concurrent clients intern one exact text tag',async t=>{
    const q=instance(t);q.ok({result:'initialized'},'init');
    const key=text('同步');
    async function publish(){
        for(let i=0;i<50;i++){
            const r=await new Promise((res,rej)=>{
                const c=spawn(cli,['app',q.decl,q.store,'public-add',key,'tea']);
                let stdout='',stderr='';c.stdout.on('data',d=>stdout+=d);c.stderr.on('data',d=>stderr+=d);
                c.on('error',rej);c.on('close',status=>res({status,stdout,stderr}));
            });
            if(r.status===0)return JSON.parse(r.stdout).result;
            assert.match(r.stderr,/writer.lock held/);
            await new Promise(r=>setTimeout(r,20));
        }
        throw Error('lock retry exhausted');
    }
    const results=await Promise.all(Array.from({length:4},()=>publish()));
    assert.equal(results.filter(x=>x==='added').length,1);
    assert.equal(results.filter(x=>x==='already-present').length,3);
    q.ok({matches:1},'public-search',key);
    q.ok({matches:0},'private-search',key);
});
