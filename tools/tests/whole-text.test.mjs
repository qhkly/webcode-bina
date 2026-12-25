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
const sample=join(root,'examples/whole-text');
const wire=s=>'text:'+Buffer.from(s,'utf8').toString('hex');
function checksum(text){let sum=1;for(const byte of Buffer.from(text,'utf8'))sum=(sum*257+byte)%1000003;return sum;}
function split(text){const parts=[];let part='';for(const scalar of text){if(Buffer.byteLength(part+scalar)>15){parts.push(part);part='';}part+=scalar;}if(part)parts.push(part);return parts;}
const extent=text=>'count-'+String(split(text).length).padStart(2,'0');
const ascii=Array.from({length:256},(_,i)=>String.fromCharCode(33+i%90)).join('');
const emojis=Array.from({length:64},(_,i)=>String.fromCodePoint(0x1f300+i)).join('');
function fixture(t){
    const dir=mkdtempSync(join(tmpdir(),'bina-whole-text-'));
    t.after(()=>rmSync(dir,{recursive:true,force:true}));
    const src=join(dir,'source'),store=join(dir,'store'),decl=join(src,'text.bapp');cpSync(sample,src,{recursive:true});
    const invoke=(...args)=>spawnSync(cli,['app',decl,store,...args],{encoding:'utf8',timeout:15000});
    const ok=(expected,...args)=>{const r=invoke(...args);assert.equal(r.status,0,r.stderr);assert.deepEqual(JSON.parse(r.stdout),expected);};
    const fail=(pattern,...args)=>{const r=invoke(...args);assert.notEqual(r.status,0);assert.equal(r.stdout.trim(),'');assert.match(r.stderr,pattern);};
    function digest(){const h=createHash('sha256');function walk(d){for(const f of readdirSync(d,{withFileTypes:true}).sort((a,b)=>a.name.localeCompare(b.name))){if(f.name==='writer.lock')continue;const p=join(d,f.name);if(f.isDirectory())walk(p);else{h.update(f.name);h.update(readFileSync(p));}}}walk(store);return h.digest('hex');}
    return {src,decl,store,ok,fail,digest};
}
test('whole 256-byte ASCII and worst-case 22 distinct UTF-8 chunks atomically persist and reopen exactly',t=>{
    const q=fixture(t);q.ok({result:'initialized'},'init');
    assert.equal(Buffer.byteLength(ascii),256);assert.equal(split(ascii).length,18);
    assert.equal(Buffer.byteLength(emojis),256);assert.equal(split(emojis).length,22);
    assert.equal(new Set(split(emojis)).size,22);
    for(const text of [ascii,emojis,'中文🙂测试']){
        const e=extent(text);q.ok({result:'created'},'add',wire(text));q.ok({count:1},'count',e);
        const before=q.digest();q.ok({result:'already-present'},'add',wire(text));q.ok({checksum:checksum(text)},'read-first',e);assert.equal(q.digest(),before);
        // Exact independent readback from persisted fields in Bina, not merely a checksum.
        const p=join(q.src,'read.bina'),original=readFileSync(p,'utf8');
        let verify='import keys.bytes(value:Ref)->Bytes;\nimport refs.input(index:Int)->Ref;\nimport refs.named(name:Bytes)->Ref;\nimport refs.select(field:Ref,value:Ref,ordinal:Int)->Ref;\nimport refs.get(owner:Ref,field:Bytes)->Ref;\nfn main()->Int {\nlet record:Ref=refs.select(refs.named("text-extent"),refs.input(1),0);\n';
        split(text).forEach((part,i)=>verify+='let ok'+i+':Bool=assert(keys.bytes(refs.get(record,"part-'+String(i+1).padStart(2,'0')+'"))==bytes(0x'+Buffer.from(part).toString('hex')+'),"byte mismatch");\n');
        writeFileSync(p,verify+'1\n}\n');q.ok({checksum:1},'read-first',e);assert.equal(q.digest(),before);writeFileSync(p,original);
    }
    const swapped=ascii.slice(15,30)+ascii.slice(0,15)+ascii.slice(30);
    q.ok({result:'created'},'add',wire(swapped));q.ok({count:2},'count',extent(ascii));
    const before=q.digest();q.ok({result:'already-present'},'add',wire(swapped));assert.equal(q.digest(),before);
});
test('same text across scopes is independent and wrong-domain visible values cannot be read',t=>{
    const q=fixture(t),body=readFileSync(q.decl,'utf8');
    writeFileSync(q.decl,body+body.split('\n').find(x=>x.startsWith('op private-read-first ')).replace('op private-read-first ','op wrong-domain ')+'\nvalue-read wrong-domain public-chunks\n');
    q.ok({result:'initialized'},'init');q.ok({result:'created'},'add',wire(emojis));q.ok({checksum:0},'private-read-first','count-22');
    q.ok({result:'created'},'private-add',wire(emojis));q.ok({checksum:checksum(emojis)},'private-read-first','count-22');
    const before=q.digest();q.fail(/value not in granted domain/,'wrong-domain','count-22');q.ok({result:'already-present'},'private-add',wire(emojis));assert.equal(q.digest(),before);
});
test('malicious sequence programs cannot commit gaps, noncanonical ranges, orphan values, incorrect order or extent',t=>{
    const q=fixture(t),p=join(q.src,'add.bina'),body=readFileSync(p,'utf8');
    q.ok({result:'initialized'},'init');const before=q.digest();
    const cases=[
        [body.replace('keys.slice_intern(start,end)','keys.slice_intern(start+1,end)'),/whole sequence range order/],
        [body.replace('keys.slice_intern(start,end)','keys.slice_intern(start,end-1)'),/whole sequence noncanonical range/],
        [body.replace('if i<22','if i<1').replace('let complete:Bool=assert(scratch.read(0)==byte_len(raw),"whole text not covered");','let complete:Bool=true;'),/whole sequence incomplete coverage/],
        ['import keys.slice_intern(start:Int,end:Int)->Ref;\nfn main()->Int {let v:Ref=keys.slice_intern(0,15);1}\n',/whole sequence incomplete at commit/],
        [body.replace('packed(refs.named(part(i)),item(i,n))','packed(refs.named(part(i)),item(if i==1 {2} else {if i==2 {1} else {i}},n))'),/whole sequence field order/],
        [body.replace('two_digits(n)));','two_digits(n-1)));'),/whole sequence incomplete coverage or extent/],
        [body.replace('packed(refs.named(part(i)),item(i,n))','packed(refs.named(if i==1 {"extent-number"} else {part(i)}),item(i,n))'),/invalid constructor field or value type/],
        ['import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool;\n'+body.replace('let record:Int=refs.create(rows);','let record:Int=refs.create(rows);let changed:Bool=refs.set(refs.input(record),"text-extent",refs.named("count-01"));'),/write budget|ungranted reference capability/],
        [body.replace('let record:Int=refs.create(rows);','let record:Int=refs.create(rows);let again:Int=refs.create(rows);'),/constructor absent or already used|ungranted reference capability/],
        [body.replace('let record:Int=refs.create(rows);','let record:Int=refs.create(rows);let orphan:Ref=keys.slice_intern(0,15);'),/whole sequence already sealed/],
        [body.replace('let record:Int=refs.create(rows);','let record:Int=refs.create(rows);let fail:Bool=assert(false,"late sequence failure");'),/late sequence failure/]
    ];
    for(const [bad,pattern] of cases){
        assert.notEqual(bad,body);writeFileSync(p,bad);q.fail(pattern,'add',wire(ascii));assert.equal(q.digest(),before);
    }
    writeFileSync(p,body);q.ok({count:0},'count','count-18');q.ok({result:'created'},'add',wire(ascii));
});
test('oversized/invalid UTF-8, multi-constructor and ordinary write grants cannot expand the pilot',t=>{
    const q=fixture(t);q.ok({result:'initialized'},'init');const before=q.digest(),body=readFileSync(q.decl,'utf8');
    for(const bad of [wire('a'.repeat(257)),'text:ff','text:00','text:'])q.fail(/text input|text value/,'add',bad);
    for(const [decl,pattern] of [
        [body.replace('public-text:r public-text 0','public-text:r public-text:2 0'),/whole sequence requires one exact constructor/],
        [body.replace('public-text:r public-text 0','public-text:r public-text 1'),/whole sequence requires one exact constructor/],
        [body.replace('part-01,part-02,part-03','part-01,part-01,part-03'),/invalid whole sequence descriptor/],
        [body+'\ninterface denied-interface\n',/text domains are local only/]
    ]){writeFileSync(q.decl,decl);q.fail(pattern,'add',wire(ascii));}
    writeFileSync(q.decl,body);assert.equal(q.digest(),before);
});
test('four competing independent processes produce one complete 256-byte record',async t=>{
    const q=fixture(t);q.ok({result:'initialized'},'init');
    async function retry(){
        for(let i=0;i<50;i++){
            const r=await new Promise((res,rej)=>{
                const c=spawn(cli,['app',q.decl,q.store,'add',wire(emojis)]);let stdout='',stderr='';
                c.stdout.on('data',d=>stdout+=d);c.stderr.on('data',d=>stderr+=d);
                c.on('error',rej);c.on('close',status=>res({status,stdout,stderr}));
            });
            if(r.status===0)return JSON.parse(r.stdout).result;
            assert.match(r.stderr,/writer.lock held/);await new Promise(r=>setTimeout(r,20));
        }
        throw Error('lock retry exhausted');
    }
    const results=await Promise.all(Array.from({length:4},()=>retry()));
    assert.equal(results.filter(x=>x==='created').length,1);assert.equal(results.filter(x=>x==='already-present').length,3);
    q.ok({count:1},'count','count-22');q.ok({checksum:checksum(emojis)},'read-first','count-22');
});
