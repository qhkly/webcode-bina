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
const sample=join(root,'examples/dynamic-catalog-search');
const wire=s=>'text:'+Buffer.from(s,'utf8').toString('hex');
const docs={
    'tea-v1':'China green tea 茶礼盒 jasmine',
    'mug-v1':'Tea Mug Café ceramic',
    'gift-v1':'abcdefghijklmn🙂礼盒 Gift',
    'book-v1':'Hidden Tea handbook'
};
const queries=['China','tea','Tea','茶','礼盒','Café','Cafe\u0301','n🙂礼','🙂',' Gift','Hidden','staff-secret','absent','A'.repeat(256)];
const initial=Object.entries(docs).map(([name,text],i)=>({name,text,bit:1<<i,visible:i!==3}));
function expected(list,query,prefix){return list.reduce((sum,item)=>sum+(item.visible&&(prefix?item.text.startsWith(query):item.text.includes(query))?item.bit:0),0);}
function fixture(t){
    const dir=mkdtempSync(join(tmpdir(),'bina-dynamic-catalog-search-'));
    t.after(()=>rmSync(dir,{recursive:true,force:true}));
    const src=join(dir,'source'),store=join(dir,'store'),decl=join(src,'catalog.bapp');cpSync(sample,src,{recursive:true});
    const invoke=(...args)=>spawnSync(cli,['app',decl,store,...args],{encoding:'utf8',timeout:15000});
    const ok=(expected,...args)=>{const r=invoke(...args);assert.equal(r.status,0,r.stderr);assert.deepEqual(JSON.parse(r.stdout),expected);};
    const fail=(pattern,...args)=>{const r=invoke(...args);assert.notEqual(r.status,0);assert.equal(r.stdout.trim(),'');assert.match(r.stderr,pattern);};
    function digest(){const h=createHash('sha256');function walk(d){for(const f of readdirSync(d,{withFileTypes:true}).sort((a,b)=>a.name.localeCompare(b.name))){if(f.name==='writer.lock')continue;const p=join(d,f.name);if(f.isDirectory())walk(p);else{h.update(f.name);h.update(readFileSync(p));}}}walk(store);return h.digest('hex');}
    function seed(){
        q.ok({result:'initialized'},'init');
        for(const [name,text] of Object.entries(docs))q.ok({result:'created'},'doc-add',wire(text),name);
        q.ok({result:'created'},'private-doc-add',wire('staff-secret Tea 礼盒'),'staff-v1');
    }
    function compare(list,words=queries){
        const before=digest();
        for(const word of words){
            ok({matches:expected(list,word,true)},'prefix',wire(word));
            ok({matches:expected(list,word,false)},'contains',wire(word));
            ok({matches:expected(list,word,false)},'scan',wire(word));
        }
        assert.equal(digest(),before);
    }
    const q={src,decl,store,ok,fail,digest,seed,compare};return q;
}
test('dynamic unknown product text and query give exact prefix/substring results, including across UTF-8 chunk boundary',t=>{
    const q=fixture(t);q.seed();q.compare(initial);
    assert.equal(expected(initial,'n🙂礼',false),4);
    const before=q.digest();
    for(const word of ['text:','text:ff','text:00','text:ABC',wire('a'.repeat(257))])q.fail(/text input|text value/,'contains',word);
    q.fail(/wrong or unknown app input type/,'doc-add',wire('attempt'),'staff-v1');
    q.fail(/wrong or unknown app input type/,'switch','staff-item','tea-v1','visible');
    q.fail(/wrong or unknown app input type/,'switch','tea','staff-v1','visible');
    assert.equal(q.digest(),before);
});
test('new immutable doc does not become searchable until atomic pointer switch; hide and restore after restart',t=>{
    const q=fixture(t);q.seed();const next='Roasted oolong 茶 special';
    q.ok({result:'created'},'doc-add',wire(next),'tea-v2');
    q.ok({matches:0},'contains',wire('oolong'));q.ok({matches:1},'contains',wire('green'));
    let before=q.digest();q.fail(/document not ready/,'switch','tea','pending-v1','visible');assert.equal(q.digest(),before);
    q.ok({result:'updated'},'switch','tea','tea-v2','visible');
    const changed=initial.map(x=>x.bit===1?{...x,text:next}:x);
    q.compare(changed,['green','oolong','茶','Tea','Roasted']);
    before=q.digest();q.ok({result:'unchanged'},'switch','tea','tea-v2','visible');assert.equal(q.digest(),before);
    q.ok({result:'updated'},'switch','tea','tea-v2','hidden');
    q.compare(changed.map(x=>x.bit===1?{...x,visible:false}:x),['oolong','茶','Tea']);
    q.ok({result:'updated'},'switch','tea','tea-v1','visible');q.compare(initial,['green','oolong','茶']);
    q.ok({result:'updated'},'switch','book','book-v1','visible');q.compare(initial.map(x=>x.bit===8?{...x,visible:true}:x),['Hidden','Tea']);
});
test('late failure between pointer and visibility writes rolls back both while uploaded new version remains',t=>{
    const q=fixture(t);q.seed();q.ok({result:'created'},'doc-add',wire('New version'),'tea-v2');
    const before=q.digest(),p=join(q.src,'switch.bina'),body=readFileSync(p,'utf8');
    const needle='    let state_ok:Bool=';assert.equal(body.split(needle).length,2);
    writeFileSync(p,body.replace(needle,'    let late:Bool=assert(false,"late switch failure");\n'+needle));
    q.fail(/late switch failure/,'switch','tea','tea-v2','hidden');assert.equal(q.digest(),before);
    q.compare(initial,['green','New version']);
    writeFileSync(p,body);q.ok({result:'updated'},'switch','tea','tea-v2','visible');
    q.ok({matches:1},'contains',wire('New version'));
});
test('value-query permits only input and visible same-domain graph bytes; forbidden capabilities and budget fail closed',t=>{
    const q=fixture(t),decl=readFileSync(q.decl,'utf8');
    // Deliberately grant the private record projection but specify the public domain.
    writeFileSync(q.decl,decl+'op wrong-domain wrong-domain.bina TextChunk staff-v1 private-docs:r - 0 matches\nvalue-query wrong-domain public-chunks\n');
    writeFileSync(join(q.src,'wrong-domain.bina'),'import keys.input(index:Int)->Bytes;\nimport keys.bytes(value:Ref)->Bytes;\nimport refs.named(name:Bytes)->Ref;\nimport refs.select(field:Ref,value:Ref,ordinal:Int)->Ref;\nimport refs.get(owner:Ref,field:Bytes)->Ref;\nfn main()->Int {let query:Bytes=keys.input(1);let record:Ref=refs.select(refs.named("staff-anchor"),refs.named("staff-v1"),0);byte_len(keys.bytes(refs.get(record,"staff-one")))}\n');
    q.seed();const before=q.digest();q.fail(/value not in granted domain/,'wrong-domain',wire('staff'));
    const p=join(q.src,'contains.bina'),body=readFileSync(p,'utf8');
    const bad=[
        ['import keys.intern(value:Bytes)->Ref;\nfn main()->Int {let k:Ref=keys.intern("fabricated");1}\n',/ungranted host import/],
        ['import keys.slice_intern(start:Int,end:Int)->Ref;\nfn main()->Int {let k:Ref=keys.slice_intern(0,1);1}\n',/ungranted host import/],
        ['import keys.slice_lookup(start:Int,end:Int)->Ref;\nfn main()->Int {let k:Ref=keys.slice_lookup(0,1);1}\n',/ungranted host import/],
        ['import keys.bytes(value:Ref)->Bytes;\nimport refs.named(name:Bytes)->Ref;\nfn main()->Int {byte_len(keys.bytes(refs.named("tea")))}\n',/value not in granted domain/],
        ['import keys.bytes(value:Ref)->Bytes;\nimport refs.named(name:Bytes)->Ref;\nfn main()->Int {byte_len(keys.bytes(refs.named("staff-v1")))}\n',/ungranted|unknown/],
        ['import keys.input(index:Int)->Bytes;\nfn main()->Int {let count:Int=while i:Int=0;i<65 {let raw:Bytes=keys.input(1);i+1};count}\n',/key call budget/],
        ['import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool;\nimport refs.named(name:Bytes)->Ref;\nfn main()->Int {let changed:Bool=refs.set(refs.named("book"),"visibility",refs.named("visible"));1}\n',/read.only|write budget|ungranted/],
        ['import refs.create(fields:Bytes)->Ref;\nfn main()->Int {let x:Ref=refs.create(bytes(0x));1}\n',/ungranted host import/]
    ];
    for(const [source,pattern] of bad){writeFileSync(p,source);q.fail(pattern,'contains',wire('tea'));assert.equal(q.digest(),before);}
    writeFileSync(p,body);
    const withWrong=readFileSync(q.decl,'utf8');
    writeFileSync(q.decl,withWrong.replace('listings:r,public-docs:r - 0 matches','listings:w,public-docs:r - 1 matches'));
    q.fail(/read-only value use must not write/,'prefix',wire('tea'));
    writeFileSync(q.decl,withWrong.replace('op prefix prefix.bina TextChunk ','op prefix prefix.bina TextChunk,TextChunk '));
    q.fail(/invalid value input or root effect budget/,'prefix',wire('tea'),wire('x'));
    writeFileSync(q.decl,withWrong+'\ninterface no-remote\n');
    q.fail(/text domains are local only/,'prefix',wire('tea'));
    writeFileSync(q.decl,withWrong);assert.equal(q.digest(),before);
});
test('real app-session reads new active product text immediately after pointer switch',t=>{
    const q=fixture(t);q.seed();const old=wire('green'),fresh=wire('New tea');
    const input=['contains '+old,'doc-add '+fresh+' tea-v2','contains '+wire('New tea'),'switch tea tea-v2 visible','prefix '+wire('New tea'),'contains '+old,'switch tea tea-v2 hidden','contains '+wire('New tea'),'quit'].join('\n')+'\n';
    const r=spawnSync(cli,['app-session',q.decl,q.store],{input,encoding:'utf8',timeout:15000});
    assert.equal(r.status,0,r.stderr);
    assert.deepEqual(r.stdout.trim().split('\n').map(JSON.parse),[{matches:1},{result:'created'},{matches:0},{result:'updated'},{matches:1},{matches:0},{result:'updated'},{matches:0}]);
    q.ok({matches:0},'contains',wire('New tea'));
});
