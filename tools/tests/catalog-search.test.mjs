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
const sample=join(root,'examples/catalog-search');
function fixture(t){
    const dir=mkdtempSync(join(tmpdir(),'bina-catalog-search-'));
    t.after(()=>rmSync(dir,{recursive:true,force:true}));
    const src=join(dir,'source'),store=join(dir,'store'),decl=join(src,'catalog.bapp');
    cpSync(sample,src,{recursive:true});
    const invoke=(...args)=>spawnSync(cli,['app',decl,store,...args],{encoding:'utf8',timeout:15000});
    const ok=(expected,...args)=>{const r=invoke(...args);assert.equal(r.status,0,r.stderr);assert.deepEqual(JSON.parse(r.stdout),expected);};
    const fail=(pattern,...args)=>{const r=invoke(...args);assert.notEqual(r.status,0);assert.equal(r.stdout.trim(),'');assert.match(r.stderr,pattern);};
    function digest(){const h=createHash('sha256');function walk(d){for(const f of readdirSync(d,{withFileTypes:true}).sort((a,b)=>a.name.localeCompare(b.name))){if(f.name==='writer.lock')continue;const p=join(d,f.name);if(f.isDirectory())walk(p);else{h.update(f.name);h.update(readFileSync(p));}}}walk(store);return h.digest('hex');}
    const check=expected=>{const before=digest();for(const [word,matches] of Object.entries(expected)){ok({matches},'search',word);ok({matches},'scan',word);}assert.equal(digest(),before);};
    return {src,store,decl,ok,fail,digest,check};
}
const initial={tea:11,cup:36,organic:33,gift:6,herbal:8};
test('authorized exact term postings agree with full catalog scan and known product masks',t=>{
    const q=fixture(t);q.ok({result:'initialized'},'init');q.check(initial);
    const before=q.digest();q.fail(/wrong or unknown app input type/,'search','nonexistent');
    q.fail(/ungranted|permission|outside/i,'retag','staff-only','herbal');
    q.fail(/ungranted|permission|outside/i,'visibility','staff-only','hidden');assert.equal(q.digest(),before);
    q.check(initial);
});
test('retag, duplicate token, visibility and restart keep reverse query and full scan synchronized',t=>{
    const q=fixture(t);q.ok({result:'initialized'},'init');
    q.ok({result:'updated'},'retag','tea-leaf','tea');q.check({...initial,organic:32});
    let before=q.digest();q.ok({result:'unchanged'},'retag','tea-leaf','tea');assert.equal(q.digest(),before);
    q.ok({result:'updated'},'visibility','herbal-gift','visible');q.check({...initial,organic:32,gift:22,herbal:24});
    q.ok({result:'updated'},'visibility','tea-set','hidden');q.check({tea:9,cup:36,organic:32,gift:20,herbal:24});
    q.ok({result:'updated'},'retag','cup-set','organic');q.check({tea:9,cup:36,organic:36,gift:16,herbal:24});
    before=q.digest();q.fail(/wrong or unknown app input type/,'retag','cup-set','visible');assert.equal(q.digest(),before);
});
test('late retag failure leaves both search paths and durable graph unchanged',t=>{
    const q=fixture(t),p=join(q.src,'retag.bina');
    const body=readFileSync(p,'utf8'),needle='        1\n';assert.equal(body.split(needle).length,2);
    writeFileSync(p,body.replace(needle,'        let late:Bool=assert(false,"late retag failure");\n        1\n'));
    q.ok({result:'initialized'},'init');const before=q.digest();
    q.fail(/late retag failure/,'retag','tea-leaf','tea');assert.equal(q.digest(),before);q.check(initial);
});
test('no stale results across reads and update in one running app-session',t=>{
    const q=fixture(t);q.ok({result:'initialized'},'init');
    const r=spawnSync(cli,['app-session',q.decl,q.store],{input:'search tea\nscan tea\nretag tea-leaf tea\nsearch organic\nscan organic\nvisibility tea-set hidden\nsearch tea\nscan tea\nquit\n',encoding:'utf8',timeout:15000});
    assert.equal(r.status,0,r.stderr);
    assert.deepEqual(r.stdout.trim().split('\n').map(JSON.parse),[{matches:11},{matches:11},{result:'updated'},{matches:32},{matches:32},{result:'updated'},{matches:9},{matches:9}]);
    q.check({...initial,tea:9,organic:32,gift:4});
});
