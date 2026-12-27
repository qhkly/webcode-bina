import {test} from 'node:test';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {mkdtempSync, cpSync, readFileSync, writeFileSync, readdirSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawnSync} from 'node:child_process';
const root=fileURLToPath(new URL('../..',import.meta.url));
const cli=resolve(process.env.BINA_CLI ?? join(root,'target/debug/bina'));
const sample=join(root,'examples/slice-text');
const wire=s=>'text:'+Buffer.from(s,'utf8').toString('hex');
function checksum(text){let sum=1;for(const byte of Buffer.from(text,'utf8'))sum=(sum*257+byte)%1000003;return sum;}
function fixture(t){
    const dir=mkdtempSync(join(tmpdir(),'bina-slice-text-'));
    t.after(()=>rmSync(dir,{recursive:true,force:true}));
    const src=join(dir,'source'),store=join(dir,'store'),decl=join(src,'text.bapp');cpSync(sample,src,{recursive:true});
    const invoke=(...args)=>spawnSync(cli,['app',decl,store,...args],{encoding:'utf8',timeout:15000});
    const ok=(expected,...args)=>{const r=invoke(...args);assert.equal(r.status,0,r.stderr);assert.deepEqual(JSON.parse(r.stdout),expected);};
    const fail=(pattern,...args)=>{const r=invoke(...args);assert.notEqual(r.status,0);assert.equal(r.stdout.trim(),'');assert.match(r.stderr,pattern);};
    function digest(){const h=createHash('sha256');function walk(d){for(const f of readdirSync(d,{withFileTypes:true}).sort((a,b)=>a.name.localeCompare(b.name))){if(f.name==='writer.lock')continue;const p=join(d,f.name);if(f.isDirectory())walk(p);else{h.update(f.name);h.update(readFileSync(p));}}}walk(store);return h.digest('hex');}
    return {src,decl,store,ok,fail,digest};
}
const parts=['abcdefghijklmno','pqrstuvwxyzABCD','EFGHIJKLMNOPQRS','TUVWXYZ01234567'];
const sixty=parts.join('');
test('one bounded input, Bina-derived slices and independent graph Bytes readback after reopen',t=>{
    const q=fixture(t);q.ok({result:'initialized'},'init');let before=q.digest();
    q.ok({length:256},'input-length',wire('A'.repeat(256)));q.ok({length:10},'input-length',wire('中文🙂'));
    q.ok({checksum:0},'read','first');assert.equal(q.digest(),before);
    q.ok({result:'created'},'add',wire(sixty),'first');q.ok({checksum:checksum(sixty)},'read','first');
    before=q.digest();q.ok({result:'already-present'},'add',wire(sixty),'first');
    q.ok({result:'conflict'},'add',wire(sixty.slice(1)+sixty[0]),'first');assert.equal(q.digest(),before);
    const mixed='中文🙂茶 cup';
    q.ok({result:'created'},'add',wire(mixed),'second');q.ok({checksum:checksum(mixed)},'read','second');
    q.ok({checksum:0},'private-read','first');q.ok({result:'created'},'private-add',wire(mixed),'first');
    q.ok({checksum:checksum(sixty)},'read','first');q.ok({checksum:checksum(mixed)},'private-read','first');
    // Exact byte comparison in Bina, using only a stored record anchor at call time.
    const p=join(q.src,'read.bina'),body=readFileSync(p,'utf8');
    const prefix=body.slice(0,body.indexOf('fn checksum'));
    writeFileSync(p,prefix+'fn main()->Int {let record:Ref=refs.select(refs.named("doc-anchor"),refs.input(1),0);let same:Bool=keys.bytes(refs.get(record,"part-one"))=="'+parts[0]+'" && keys.bytes(refs.get(record,"part-two"))=="'+parts[1]+'" && keys.bytes(refs.get(record,"part-three"))=="'+parts[2]+'" && keys.bytes(refs.get(record,"part-four"))=="'+parts[3]+'";if same {1} else {0}}\n');
    before=q.digest();q.ok({checksum:1},'read','first');assert.equal(q.digest(),before);
    writeFileSync(p,body);q.ok({checksum:checksum(sixty)},'read','first');
});
test('invalid wire, UTF-8 boundary, negative/reversed/empty/oversize ranges fail closed',t=>{
    const q=fixture(t);q.ok({result:'initialized'},'init');const before=q.digest();
    for(const bad of ['text:','text:00','text:ff','text:E88CB6',wire('a'.repeat(257))])q.fail(/text input|text value/,'input-length',bad);
    const p=join(q.src,'input-length.bina'),body=readFileSync(p,'utf8');
    for(const [start,end] of [[-1,1],[2,1],[0,0],[0,999],[1,3],[0,16]]){
        writeFileSync(p,'import keys.slice_exists(start:Int,end:Int)->Bool;\nfn main()->Int {if keys.slice_exists('+start+','+end+') {1} else {0}}\n');
        const diagnostic=start===0&&end===16 ? /slice chunk byte budget/ : /invalid slice range|text value must be/;
        q.fail(diagnostic,'input-length',wire('茶'+'a'.repeat(20)));
    }
    writeFileSync(p,body);assert.equal(q.digest(),before);
});
test('late fifth distinct range aborts all staged chunks and record; oversized entire write still RED',t=>{
    const q=fixture(t),p=join(q.src,'add.bina');q.ok({result:'initialized'},'init');const before=q.digest();
    q.fail(/text needs over four chunks/,'add',wire('A'.repeat(256)),'first');assert.equal(q.digest(),before);
    const body=readFileSync(p,'utf8'),needle='        1\n';assert.equal(body.split(needle).length,2);
    writeFileSync(p,body.replace(needle,'        let extra:Ref=keys.slice_intern(0,1);\n        1\n'));
    q.fail(/slice range budget/,'add',wire(sixty),'first');assert.equal(q.digest(),before);
    q.ok({checksum:0},'read','first');
    writeFileSync(p,body);q.ok({result:'created'},'add',wire(sixty),'first');q.ok({checksum:checksum(sixty)},'read','first');
});
test('readback rejects wrong-domain visible Ref and non-value Ref; no arbitrary guest intern',t=>{
    const q=fixture(t);const decl=readFileSync(q.decl,'utf8');
    writeFileSync(q.decl,decl+'op wrong-domain read.bina DocAnchor one,two,three,four private-docs:r - 0 checksum\nvalue-read wrong-domain public-chunks\n');
    q.ok({result:'initialized'},'init');q.ok({result:'created'},'private-add',wire('秘密'),'first');let before=q.digest();
    q.fail(/value not in granted domain/,'wrong-domain','first');q.ok({checksum:0},'read','first');assert.equal(q.digest(),before);
    const p=join(q.src,'read.bina'),body=readFileSync(p,'utf8');
    writeFileSync(p,'import keys.bytes(value:Ref)->Bytes;\nimport refs.input(index:Int)->Ref;\nfn main()->Int {byte_len(keys.bytes(refs.input(1)))}\n');
    q.fail(/value not in granted domain/,'read','first');assert.equal(q.digest(),before);
    writeFileSync(p,'import keys.bytes(value:Ref)->Bytes;\nimport refs.named(name:Bytes)->Ref;\nfn main()->Int {byte_len(keys.bytes(refs.named("bval-members-private-chunks")))}\n');
    q.fail(/ungranted|unknown/,'read','first');assert.equal(q.digest(),before);
    writeFileSync(p,'import keys.input(index:Int)->Bytes;\nfn main()->Int {byte_len(keys.input(1))}\n');
    q.fail(/ungranted host import/,'read','first');assert.equal(q.digest(),before);writeFileSync(p,body);
    const add=join(q.src,'add.bina'),original=readFileSync(add,'utf8');
    writeFileSync(add,'import keys.intern(value:Bytes)->Ref;\nfn main()->Int {let k:Ref=keys.intern("fabricated");1}\n');
    q.fail(/ungranted host import/,'add',wire('茶'),'second');assert.equal(q.digest(),before);writeFileSync(add,original);
    const input=join(q.src,'input-length.bina'),old=readFileSync(input,'utf8');
    writeFileSync(input,'import keys.slice_intern(start:Int,end:Int)->Ref;\nfn main()->Int {let k:Ref=keys.slice_intern(0,1);1}\n');
    q.fail(/ungranted host import/,'input-length',wire('a'));assert.equal(q.digest(),before);writeFileSync(input,old);
});
test('new declarations do not expand original quota or make text interfaces remotely available',t=>{
    const q=fixture(t);q.ok({result:'initialized'},'init');const before=q.digest(),body=readFileSync(q.decl,'utf8');
    for(const [decl,pattern] of [
        [body.replace('slice-use add public-chunks 4','slice-use add public-chunks 5'),/invalid value quota/],
        [body.replace('op read read.bina DocAnchor one,two,three,four public-docs:r - 0','op read read.bina DocAnchor one,two,three,four public-docs:w - 1'),/read-only value use must not write/],
        [body+'\ninterface denied-interface\n',/text domains are local only/]
    ]){writeFileSync(q.decl,decl);q.fail(pattern,'read','first');}
    writeFileSync(q.decl,body);assert.equal(q.digest(),before);
});

test('running session reads newly persisted graph Bytes without a second text input',t=>{
    const q=fixture(t);q.ok({result:'initialized'},'init');
    const text='茶🙂 '+parts[0],k=wire(text);
    const input=['read first','add '+k+' first','read first','add '+k+' first','read first','quit'].join('\n')+'\n';
    const r=spawnSync(cli,['app-session',q.decl,q.store],{input,encoding:'utf8',timeout:15000});
    assert.equal(r.status,0,r.stderr);
    assert.deepEqual(r.stdout.trim().split('\n').map(JSON.parse),[{checksum:0},{result:'created'},{checksum:checksum(text)},{result:'already-present'},{checksum:checksum(text)}]);
    q.ok({checksum:checksum(text)},'read','first');
});
