import {test} from 'node:test';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {mkdtempSync, cpSync, readFileSync, writeFileSync, readdirSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawnSync, spawn} from 'node:child_process';
const root=fileURLToPath(new URL('../..',import.meta.url));
const cli=resolve(process.env.BINA_CLI ?? join(root,'target/debug/bina'));
const sample=join(root,'examples/segmented-text');
const wire=s=>'text:'+Buffer.from(s,'utf8').toString('hex');
const labels=['one','two','three','four'];
function chunks(text){
    const parts=[];let part='';
    for(const scalar of text){
        if(Buffer.byteLength(part+scalar)>15){parts.push(part);part='';}
        part+=scalar;
    }
    if(part)parts.push(part);
    assert.ok(parts.length>=1 && parts.length<=4,'fixture requires 1..4 greedy UTF-8 chunks');
    const extent=labels[parts.length-1];
    while(parts.length<4)parts.push('~');
    return [extent,...parts.map(wire)];
}
function fixture(t){
    const dir=mkdtempSync(join(tmpdir(),'bina-segmented-text-'));
    t.after(()=>rmSync(dir,{recursive:true,force:true}));
    const src=join(dir,'source'),store=join(dir,'store'),decl=join(src,'text.bapp');cpSync(sample,src,{recursive:true});
    const invoke=(...args)=>spawnSync(cli,['app',decl,store,...args],{encoding:'utf8',timeout:15000});
    const ok=(expected,...args)=>{const r=invoke(...args);assert.equal(r.status,0,r.stderr);assert.deepEqual(JSON.parse(r.stdout),expected);};
    const fail=(pattern,...args)=>{const r=invoke(...args);assert.notEqual(r.status,0);assert.equal(r.stdout.trim(),'');assert.match(r.stderr,pattern);};
    function digest(){const h=createHash('sha256');function walk(d){for(const f of readdirSync(d,{withFileTypes:true}).sort((a,b)=>a.name.localeCompare(b.name))){if(f.name==='writer.lock')continue;const p=join(d,f.name);if(f.isDirectory())walk(p);else{h.update(f.name);h.update(readFileSync(p));}}}walk(store);return h.digest('hex');}
    return {src,decl,store,ok,fail,digest};
}
const asciiA='abcdefghijklmno',asciiB='pqrstuvwxyzABCD',asciiC='EFGHIJKLMNOPQRS',asciiD='TUVWXYZ01234567';
test('Bina ordered composition reuses chunks and preserves exact variable-length text across reopen',t=>{
    const q=fixture(t);q.ok({result:'initialized'},'init');let before=q.digest();
    q.ok({length:0},'find',...chunks(asciiA+'茶'));assert.equal(q.digest(),before);
    const texts=['~',asciiA+'~',asciiA+'茶',asciiA+' cup',asciiA+asciiB,asciiB+asciiA,asciiA+asciiB+asciiC+asciiD,'中文🙂中文🙂中文🙂中文🙂'];
    for(const s of texts){q.ok({result:'created'},'add',...chunks(s));q.ok({length:Buffer.byteLength(s)},'find',...chunks(s));}
    before=q.digest();
    for(const s of texts)q.ok({result:'already-present'},'add',...chunks(s));
    q.ok({count:5},'prefix-count',wire(asciiA));assert.equal(q.digest(),before);
    q.ok({length:0},'private-find',...chunks(asciiA+'茶'));q.ok({result:'created'},'private-add',...chunks(asciiA+'茶'));
    q.ok({length:18},'private-find',...chunks(asciiA+'茶'));q.ok({length:18},'find',...chunks(asciiA+'茶'));
    q.ok({length:0},'private-find',...chunks(asciiA+' cup'));
});
test('canonical split and extent are checked by Bina, not merely client convention',t=>{
    const q=fixture(t);q.ok({result:'initialized'},'init');
    const s=asciiA+'茶';q.ok({result:'created'},'add',...chunks(s));const before=q.digest();
    for(const args of [
        ['two',wire(asciiA.slice(0,14)),wire(asciiA.slice(14)+'茶'),wire('~'),wire('~')],
        ['one',wire(asciiA),wire('unexpected'),wire('~'),wire('~')],
        ['three',wire(asciiA),wire('茶'),wire('~'),wire('~')]
    ]){q.fail(/noncanonical text split/,'add',...args);q.fail(/noncanonical text split/,'find',...args);}
    q.ok({length:18},'find',...chunks(s));assert.equal(q.digest(),before);
    // A 14-byte ASCII lead plus a four-byte scalar necessarily makes a 14-byte first chunk.
    const mixed='abcdefghijklmn🙂xyz';q.ok({result:'created'},'add',...chunks(mixed));q.ok({length:21},'find',...chunks(mixed));
});
test('all newly interned chunks and text record roll back together after late fault',t=>{
    const q=fixture(t),p=join(q.src,'add.bina'),body=readFileSync(p,'utf8'),needle='        1\n';
    assert.equal(body.split(needle).length,2);
    writeFileSync(p,body.replace(needle,'        let fail:Bool=assert(false,"late text failure");\n        1\n'));
    q.ok({result:'initialized'},'init');const before=q.digest(),s=asciiA+asciiB+asciiC+asciiD;
    q.fail(/late text failure/,'add',...chunks(s));assert.equal(q.digest(),before);
    q.ok({length:0},'find',...chunks(s));q.ok({count:0},'prefix-count',wire(asciiA));assert.equal(q.digest(),before);
    writeFileSync(p,body);q.ok({result:'created'},'add',...chunks(s));q.ok({length:60},'find',...chunks(s));
});
test('real 256-byte request and declaration cannot escape the existing four-input limit',t=>{
    const q=fixture(t);q.ok({result:'initialized'},'init');const before=q.digest();
    const long='A'.repeat(256),parts=long.match(/.{1,15}/g);assert.equal(parts.length,18);
    q.fail(/wrong app input count/,'add','four',...parts.map(wire));assert.equal(q.digest(),before);
    // Four 15-byte slots are not enough for every <=60-byte UTF-8 string:
    // 13 four-byte scalars greedily require five chunks.
    const emojiParts=['🙂🙂🙂','🙂🙂🙂','🙂🙂🙂','🙂🙂🙂','🙂'];
    assert.equal(Buffer.byteLength(emojiParts.join('')),52);
    q.fail(/wrong app input count/,'add','four',...emojiParts.map(wire));
    assert.equal(q.digest(),before);
    const body=readFileSync(q.decl,'utf8');
    // Even declaring 18 positions cannot relax the typed host limit.
    const expanded=body.replace('op add add.bina Extent,TextChunk,TextChunk,TextChunk,TextChunk','op add add.bina Extent,'+Array(18).fill('TextChunk').join(','));
    assert.notEqual(expanded,body);writeFileSync(q.decl,expanded);
    q.fail(/invalid value input or root effect budget/,'find',...chunks('one'));
    assert.equal(q.digest(),before);
});
test('competing independent processes create one exact segmented record',async t=>{
    const q=fixture(t);q.ok({result:'initialized'},'init');const args=chunks(asciiA+asciiB+asciiC+asciiD);
    async function retry(){
        for(let i=0;i<50;i++){
            const r=await new Promise((res,rej)=>{
                const c=spawn(cli,['app',q.decl,q.store,'add',...args]);let out='',err='';
                c.stdout.on('data',d=>out+=d);c.stderr.on('data',d=>err+=d);c.on('error',rej);c.on('close',status=>res({status,out,err}));
            });
            if(r.status===0)return JSON.parse(r.out).result;
            assert.match(r.err,/writer.lock held/);await new Promise(r=>setTimeout(r,20));
        }
        throw Error('write lock retry exhausted');
    }
    const results=await Promise.all(Array.from({length:4},()=>retry()));
    assert.equal(results.filter(x=>x==='created').length,1);assert.equal(results.filter(x=>x==='already-present').length,3);
    q.ok({length:60},'find',...args);q.ok({count:1},'prefix-count',wire(asciiA));
});
