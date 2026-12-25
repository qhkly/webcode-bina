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
const sample=join(root,'examples/business-cache');
function fixture(t){
    const dir=mkdtempSync(join(tmpdir(),'bina-business-cache-'));
    t.after(()=>rmSync(dir,{recursive:true,force:true}));
    const src=join(dir,'source'),store=join(dir,'store'),decl=join(src,'catalog.bapp');cpSync(sample,src,{recursive:true});
    const app=(...args)=>spawnSync(cli,['app',decl,store,...args],{encoding:'utf8',timeout:15000});
    const ok=(expected,...args)=>{const r=app(...args);assert.equal(r.status,0,r.stderr);assert.deepEqual(JSON.parse(r.stdout),expected);};
    const fail=(pattern,...args)=>{const r=app(...args);assert.notEqual(r.status,0);assert.equal(r.stdout.trim(),'');assert.match(r.stderr,pattern);};
    const session=commands=>spawnSync(cli,['app-session',decl,store],{input:commands.concat('quit').join('\n')+'\n',encoding:'utf8',timeout:15000});
    const transcript=(expected,commands)=>{const r=session(commands);assert.equal(r.status,0,r.stderr);assert.deepEqual(r.stdout.trim().split('\n').map(JSON.parse),expected);};
    function digest(){const h=createHash('sha256');function walk(d){for(const f of readdirSync(d,{withFileTypes:true}).sort((a,b)=>a.name.localeCompare(b.name))){if(f.name==='writer.lock')continue;const p=join(d,f.name);if(f.isDirectory())walk(p);else{h.update(f.name);h.update(readFileSync(p));}}}walk(store);return h.digest('hex');}
    return {src,decl,store,ok,fail,session,transcript,digest};
}
test('real resident business result cache has miss, hit, explicit clear, private bank isolation and restart',t=>{
    const q=fixture(t);q.ok({result:'initialized'},'init');const before=q.digest();
    q.transcript([
        {hits:-1},{total:80},{hits:0},{total:80},{hits:1},{total:80},
        {hits:-1},{total:30},{hits:0},{hits:1},{result:'cleared'},{hits:-1},{hits:0},
        {total:80},{hits:0}
    ],['hits','cached-total','hits','cached-total','hits','scan-total','private-hits','private-cached-total','private-hits','hits','clear','hits','private-hits','cached-total','hits']);
    assert.equal(q.digest(),before);
    q.transcript([{hits:-1},{hits:-1},{total:80},{total:30}],['hits','private-hits','cached-total','private-cached-total']);
    assert.equal(q.digest(),before);
});
test('price and stock changed with source version, invalidate old cache, and compare with fresh scan',t=>{
    const q=fixture(t);q.ok({result:'initialized'},'init');
    q.transcript([
        {version:0},{total:80},{total:80},{hits:1},{result:'unchanged'},{version:0},{hits:1},
        {result:'updated'},{version:1},{hits:-1},{total:120},{total:120},
        {result:'updated'},{version:2},{hits:-1},{total:90},{total:90},
        {total:30},{result:'updated'},{version:1},{hits:-1},{hits:-1},{total:40},{total:90}
    ],['version','cached-total','cached-total','hits','update-price public-tea ten','version','hits',
       'update-price public-tea thirty','version','hits','cached-total','scan-total',
       'update-stock tea-one reserved','version','hits','cached-total','scan-total',
       'private-cached-total','private-update-price private-tea forty','private-version','hits','private-hits','private-cached-total','cached-total']);
    q.ok({total:90},'scan-total');q.ok({version:2},'version');q.ok({total:40},'private-scan-total');
    q.transcript([{hits:-1},{total:90},{total:90}],['hits','cached-total','scan-total']);
});
test('even when a cache-aware source updater retains old cells, version mismatch forces recomputation and clears bank',t=>{
    const q=fixture(t),p=join(q.src,'price.bina'),body=readFileSync(p,'utf8');
    // Presence of a cache import deliberately switches the existing host into its
    // cache-aware retention path. Source version still changes in the same commit.
    writeFileSync(p,'import cache.size()->Int;\n'+body.replace('    let product:Ref=','    let old_size:Int=cache.size();\n    let product:Ref='));
    q.ok({result:'initialized'},'init');
    q.transcript([
        {total:80},{total:80},{hits:1},{result:'updated'},{version:1},{hits:1},
        {total:120},{hits:-1},{total:120},{hits:0},{total:120},{total:120},{hits:1}
    ],['cached-total','cached-total','hits','update-price public-tea thirty','version','hits',
        'cached-total','hits','cached-total','hits','scan-total','cached-total','hits']);
});
test('late source failure rolls back price and version; failed session cache is discarded and restarted reads correct source',t=>{
    const q=fixture(t),p=join(q.src,'price.bina'),body=readFileSync(p,'utf8');
    const needle='        let bumped:Bool=refs.set(header,"current-epoch",next);';assert.equal(body.split(needle).length,2);
    writeFileSync(p,'import cache.invalidate()->Bool;\n'+body.replace(needle,needle+'\n        let dropped:Bool=cache.invalidate();\n        let late:Bool=assert(false,"late price failure");'));
    q.ok({result:'initialized'},'init');const before=q.digest();
    const r=q.session(['cached-total','update-price public-tea thirty']);assert.notEqual(r.status,0);assert.match(r.stderr,/late price failure/);assert.equal(q.digest(),before);
    q.ok({version:0},'version');q.ok({total:80},'scan-total');q.transcript([{hits:-1},{total:80}],['hits','cached-total']);assert.equal(q.digest(),before);
    writeFileSync(p,body);
    q.transcript([{total:80},{result:'updated'},{hits:-1},{total:120},{version:1}],['cached-total','update-price public-tea thirty','hits','cached-total','version']);
});
test('source write authority, cache read grant and bounded version exhaustion fail safely',t=>{
    const q=fixture(t);q.ok({result:'initialized'},'init');const before=q.digest();
    q.fail(/ungranted|permission|catalog mismatch/i,'update-price','private-tea','forty');
    q.fail(/ungranted|permission|catalog mismatch/i,'update-stock','staff-tea','reserved');
    const p=join(q.src,'cached.bina'),body=readFileSync(p,'utf8');
    writeFileSync(p,'import refs.named(name:Bytes)->Ref;\nimport refs.get(owner:Ref,field:Bytes)->Ref;\nfn main()->Int {let v:Ref=refs.get(refs.named("private-tea"),"unit-price");1}\n');
    const denied=q.session(['cached-total']);assert.notEqual(denied.status,0);assert.match(denied.stderr,/ungranted|unknown/i);assert.equal(q.digest(),before);writeFileSync(p,body);
    for(const price of ['twenty','thirty','forty','ten'])q.ok({result:'updated'},'update-price','public-tea',price);
    const full=q.digest();q.ok({version:4},'version');q.ok({total:80},'scan-total');
    q.fail(/catalog version exhausted/,'update-price','public-tea','twenty');assert.equal(q.digest(),full);
    q.transcript([{hits:-1},{total:80},{version:4}],['hits','cached-total','version']);
});

test('cache-aware source update explicitly invalidates the bank on a successful commit',t=>{
    const q=fixture(t),p=join(q.src,'price.bina'),body=readFileSync(p,'utf8');
    const needle='        let bumped:Bool=refs.set(header,"current-epoch",next);';
    writeFileSync(p,'import cache.invalidate()->Bool;\n'+body.replace(needle,needle+'\n        let dropped:Bool=cache.invalidate();'));
    q.ok({result:'initialized'},'init');
    q.transcript([{total:80},{total:80},{hits:1},{result:'updated'},{version:1},{hits:-1},{total:120},{total:120}],
        ['cached-total','cached-total','hits','update-price public-tea thirty','version','hits','cached-total','scan-total']);
});
