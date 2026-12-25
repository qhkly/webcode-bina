import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdtempSync, readFileSync, writeFileSync, readdirSync, rmSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';

const root = fileURLToPath(new URL('../..', import.meta.url));
const cli = resolve(process.env.BINA_CLI ?? join(root, 'target/debug/bina'));
const fixture = join(root,'examples/order-system');
const files=['mall.bapp','reference-mall-stock.bina','reference-mall-orders.bina','reference-mall-reserve.bina'];
function run(...args) {
    return spawnSync(cli, args, { encoding:'utf8',timeout:15000 });
}
function ok(r,value) {
    assert.equal(r.status,0,r.stderr);
    assert.deepEqual(JSON.parse(r.stdout),value);
}
function fails(r,message) {
    assert.notEqual(r.status,0);
    assert.equal(r.stdout.trim(),'');
    assert.match(r.stderr,message);
}
// Mutation tests must alter exactly one intended source site; appending helper
// functions is not evidence that the failure was actually injected.
function replaceOnce(source, needle, replacement) {
    const index=source.indexOf(needle);
    assert.notEqual(index,-1,'fixture mutation anchor missing: '+needle);
    assert.equal(source.indexOf(needle,index+needle.length),-1,'ambiguous fixture mutation anchor: '+needle);
    return source.replace(needle,replacement);
}
function digest(dir) {
    const h=createHash('sha256');
    function walk(d,prefix='') {
        for (const f of readdirSync(d,{withFileTypes:true}).sort((a,b)=>a.name.localeCompare(b.name))) {
            const relative=prefix+f.name;
            if (f.isDirectory()) walk(join(d,f.name),relative+'/');
            else {h.update(relative); h.update(readFileSync(join(d,f.name)));}
        }
    }
    walk(dir);
    return h.digest('hex');
}

test('declaration validation and fingerprint fail closed before binding',()=>{
    const dir=mkdtempSync(join(tmpdir(),'bina-app-declaration-'));
    try {
        const source=readFileSync(join(fixture,'mall.bapp'),'utf8');
        for (const [i, text, pattern] of [
            [1,source.replace('stock-product=tea stock-status=available','stock-product=req-a stock-status=available'),/wrong field value type/],
            [2,source.replace('stock-product=tea stock-status=available','stock-product=tea'),/incomplete or unknown/],
            [3,source.replace('collection orders Order','collection orders Order tea-one'),/overlapping collection|wrong collection member/],
            [4,source.replace('orders 1 result=','missing 1 result='),/create outside/],
            [5,source.replace('stock:w,orders:r','stock:w,stock:r'),/duplicate collection/],
            [6,source.replace('class Product','class Product\nclass bapp-v1-forged'),/reserved application or artifact namespace/],
            [7,source.replace('class Product','class Product\nclass product'),/duplicate graph name/],
            [8,source.replace('reference-mall-stock.bina','../other.bina'),/invalid declaration name/],
            [9,source.replace('orders 1 result=','orders 99 result='),/budget exceeds/],
        ]) {
            const path=join(dir,`bad-${i}.bapp`),store=join(dir,`bad-${i}`);
            writeFileSync(path,text);
            fails(run('app',path,store,'init'),pattern);
            assert.equal(existsSync(store),false);
        }
        for (const f of files) writeFileSync(join(dir,f),readFileSync(join(fixture,f)));
        const decl=join(dir,'mall.bapp'),store=join(dir,'data');
        const invoke=(...args)=>run('app',decl,store,...args);
        ok(invoke('init'),{result:'initialized'});
        const before=digest(store);
        fails(invoke('init'),/already initialized/);
        fails(invoke('reserve','req-a','tea'),/input type/);
        fails(invoke('reserve','tea'),/input count/);
        fails(invoke('unknown'),/unknown app operation/);
        writeFileSync(decl,source.replace('stock:r,orders:r - 0 stock','stock:w,orders:r - 1 stock'));
        fails(invoke('stock','tea'),/not bound/);
        assert.equal(digest(store),before);
        // The original declaration is still the only accepted authority.
        writeFileSync(decl,source);
        ok(invoke('stock','tea'),{stock:2});
        assert.equal(digest(store),before);
    } finally {rmSync(dir,{recursive:true,force:true});}
});

test('generic app real transactions, readonly grants and durable rollback',()=>{
    const dir=mkdtempSync(join(tmpdir(),'bina-app-rollback-'));
    try {
        for (const f of files) writeFileSync(join(dir,f),readFileSync(join(fixture,f)));
        const decl=join(dir,'mall.bapp'),store=join(dir,'data');
        const reservePath=join(dir,files[3]),stockPath=join(dir,files[1]);
        const reserve=readFileSync(reservePath,'utf8'),stock=readFileSync(stockPath,'utf8');
        const invoke=(...args)=>run('app',decl,store,...args);
        ok(invoke('init'),{result:'initialized'});
        const before=digest(store);
        const late=replaceOnce(reserve,'            1\n','            let missing:Ref=refs.select(field,product,n);\n            1\n');
        assert.notEqual(late,reserve);
        writeFileSync(reservePath,late);
        fails(invoke('reserve','tea','req-a'),/ordinal/);
        assert.equal(digest(store),before);
        writeFileSync(reservePath,reserve.replace('"request",request','"request",product'));
        fails(invoke('reserve','tea','req-a'),/type/);
        assert.equal(digest(store),before);
        const twoWrites=replaceOnce(reserve,'let order:Ref=create_order', 'let extra:Bool=refs.set(refs.select(field,product,1),"stock-status",refs.named("reserved"));\n            let order:Ref=create_order');
        assert.notEqual(twoWrites,reserve);
        writeFileSync(reservePath,twoWrites);
        fails(invoke('reserve','tea','req-a'),/write budget/);
        assert.equal(digest(store),before);
        writeFileSync(reservePath,reserve);
        const badStock=`import refs.input(index:Int)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.select(field:Ref,value:Ref,ordinal:Int)->Ref;
import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool;
fn main()->Int {
 let u:Ref=refs.select(refs.named("stock-product"),refs.input(1),0);
 let ok:Bool=refs.set(u,"stock-status",refs.named("available"));
 0
}`;
        writeFileSync(stockPath,badStock);
        fails(invoke('stock','tea'),/read-only|write budget/);
        assert.equal(digest(store),before);
        const noCreate=`import refs.input(index:Int)->Ref;
import refs.create(f1:Bytes,v1:Ref,f2:Bytes,v2:Ref,f3:Bytes,v3:Ref,f4:Bytes,v4:Ref)->Ref;
fn main()->Int {
 let x:Ref=refs.input(1);
 let y:Ref=refs.create("order-product",x,"unit",x,"request",x,"order-status",x);
 0
}`;
        writeFileSync(stockPath,noCreate);
        fails(invoke('stock','tea'),/create|constructor|import/);
        assert.equal(digest(store),before);
        writeFileSync(stockPath,'fn main()->Bool {true}\n');
        fails(invoke('stock','tea'),/must return Int/);
        assert.equal(digest(store),before);
        writeFileSync(stockPath,stock);
        ok(invoke('reserve','tea','req-a'),{result:'created'});
        const committed=digest(store);
        // Creation grant does not allow editing old Order members.
        const badOrder=`import refs.input(index:Int)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.select(field:Ref,value:Ref,ordinal:Int)->Ref;
import refs.set(owner:Ref,field:Bytes,value:Ref)->Bool;
fn main()->Int {
 let o:Ref=refs.select(refs.named("request"),refs.input(2),0);
 let ok:Bool=refs.set(o,"order-status",refs.named("open"));
 1
}`;
        writeFileSync(reservePath,badOrder);
        fails(invoke('reserve','tea','req-a'),/read-only/);
        assert.equal(digest(store),committed);
        writeFileSync(reservePath,reserve);
        ok(invoke('stock','tea'),{stock:1});
        ok(invoke('orders'),{orders:1});
        ok(invoke('reserve','tea','req-a'),{result:'already-created'});
        ok(invoke('reserve','cup','req-a'),{result:'request-conflict'});
        assert.equal(digest(store),committed);
        ok(invoke('reserve','tea','req-b'),{result:'created'});
        ok(invoke('reserve','tea','req-c'),{result:'sold-out'});
        ok(invoke('reserve','cup','req-c'),{result:'created'});
        ok(invoke('orders'),{orders:3});
        const durable=digest(store);
        // Independently traverse the exact persisted Order -> StockUnit references.
        const audit=`import refs.named(name:Bytes)->Ref;
import refs.count(field:Ref,value:Ref)->Int;
import refs.select(field:Ref,value:Ref,ordinal:Int)->Ref;
import refs.get(owner:Ref,field:Bytes)->Ref;
fn unique(f:Ref,v:Ref,u:Ref,i:Int)->Bool {
 if i==0 {true} else {refs.get(refs.select(f,v,i-1),"unit")!=u && unique(f,v,u,i-1)}
}
fn audit(f:Ref,v:Ref,i:Int,n:Int)->Int {
 if i==n {0} else {
  let o:Ref=refs.select(f,v,i);
  let u:Ref=refs.get(o,"unit");
  let valid:Bool=refs.get(o,"order-product")==refs.get(u,"stock-product") && refs.get(u,"stock-status")==refs.named("reserved") && unique(f,v,u,i);
  (if valid {1} else {0})+audit(f,v,i+1,n)
 }
}
fn main()->Int {
 let f:Ref=refs.named("order-status");
 let v:Ref=refs.named("open");
 audit(f,v,0,refs.count(f,v))
}`;
        writeFileSync(join(dir,files[2]),audit);
        ok(invoke('orders'),{orders:3});
        assert.equal(digest(store),durable);
    } finally {rmSync(dir,{recursive:true,force:true});}
});

test('same generic entry works for a different schema without app-specific Rust',()=>{
    const dir=mkdtempSync(join(tmpdir(),'bina-app-other-'));
    try {
        const decl=join(dir,'books.bapp'),store=join(dir,'data');
        writeFileSync(decl,`bapp 1
class Shelf
class Book located-at:Shelf
objects Shelf north south
object Book one located-at=north
object Book two located-at=north
object Book three located-at=south
collection library Book one two three
op count count.bina Shelf - library:r - 0 count
`);
        writeFileSync(join(dir,'count.bina'),`import refs.input(index:Int)->Ref;
import refs.named(name:Bytes)->Ref;
import refs.count(field:Ref,value:Ref)->Int;
fn main()->Int {refs.count(refs.named("located-at"),refs.input(1))}
`);
        const invoke=(...args)=>run('app',decl,store,...args);
        ok(invoke('init'),{result:'initialized'});
        ok(invoke('count','north'),{count:2});
        ok(invoke('count','south'),{count:1});
        fails(invoke('count','one'),/input type/);
    } finally {rmSync(dir,{recursive:true,force:true});}
});

test('unmapped integer outcome remains an explicit success after a durable write',()=>{
    const dir=mkdtempSync(join(tmpdir(),'bina-app-output-'));
    try {
        for (const f of files) writeFileSync(join(dir,f),readFileSync(join(fixture,f)));
        const decl=join(dir,'mall.bapp'),store=join(dir,'data');
        const sourcePath=join(dir,files[3]);
        const source=readFileSync(sourcePath,'utf8');
        const custom=replaceOnce(source,'            1\n','            99\n');
        assert.notEqual(custom,source);
        writeFileSync(sourcePath,custom);
        const invoke=(...args)=>run('app',decl,store,...args);
        ok(invoke('init'),{result:'initialized'});
        ok(invoke('reserve','tea','req-a'),{result_code:99});
        ok(invoke('orders'),{orders:1});
        ok(invoke('stock','tea'),{stock:1});
    } finally {rmSync(dir,{recursive:true,force:true});}
});

test('app runtime first-fault location and real call chain, with atomic rollback',()=>{
    const dir=mkdtempSync(join(tmpdir(),'bina-app-fault-location-'));
    try {
        for (const f of files) writeFileSync(join(dir,f),readFileSync(join(fixture,f)));
        const decl=join(dir,'mall.bapp'),store=join(dir,'data');
        const sourcePath=join(dir,files[3]),original=readFileSync(sourcePath,'utf8');
        const invoke=(...args)=>run('app',decl,store,...args);
        ok(invoke('init'),{result:'initialized'});
        const before=digest(store);
        const faultExpression='refs.select(field,p,i)';
        const late=replaceOnce(original,'            1\n','            let missing:Ref=through(field,product,n);\n            1\n')+
            '\nfn through(field:Ref,p:Ref,i:Int)->Ref { late(field,p,i) }\n'+
            'fn late(field:Ref,p:Ref,i:Int)->Ref { let label:Bytes="茶😀"; '+faultExpression+' }\n';
        assert.notEqual(late,original);
        writeFileSync(sourcePath,late);
        const checked=run('check-json',sourcePath);
        assert.equal(checked.status,0,checked.stderr);
        assert.equal(JSON.parse(checked.stdout).unresolved_imports,8);
        const offset=late.indexOf(faultExpression),beforeFault=late.slice(0,offset).split('\n');
        const line=beforeFault.length,col=Array.from(beforeFault.at(-1)).length+1;
        const end=col+Array.from(faultExpression).length;
        const failed=invoke('reserve','tea','req-a');
        fails(failed,/query ordinal out of range/);
        assert(failed.stderr.includes(`reference-mall-reserve.bina:${line}:${col}: runtime: query ordinal out of range`),failed.stderr);
        assert(failed.stderr.includes(`call chain: main -> reserve_available -> through -> late; span ${line}:${col}-${line}:${end}`),failed.stderr);
        assert.equal(digest(store),before);
        ok(invoke('stock','tea'),{stock:2});
        ok(invoke('orders'),{orders:0});
        // Compile-time location and ungranted import are distinct failure modes.
        writeFileSync(sourcePath,'fn main()->Int {\n    let n:Int=true;\n    n\n}\n');
        const invalid=invoke('reserve','tea','req-a');
        fails(invalid,/reference-mall-reserve\.bina:2:15: type: type error: variable initializer/);
        assert(!invalid.stderr.includes('call chain:'),invalid.stderr);
        writeFileSync(sourcePath,'import nope.value()->Int;\nfn main()->Int {nope.value()}\n');
        const denied=invoke('reserve','tea','req-a');
        fails(denied,/ungranted host import nope\.value/);
        assert(denied.stderr.includes('source span unavailable'),denied.stderr);
        assert(!/reference-mall-reserve\.bina:\d+:\d+/.test(denied.stderr),denied.stderr);
        assert.equal(digest(store),before);
        writeFileSync(sourcePath,original);
        ok(invoke('reserve','tea','req-a'),{result:'created'});
        ok(invoke('stock','tea'),{stock:1});
        ok(invoke('orders'),{orders:1});
    } finally {rmSync(dir,{recursive:true,force:true});}
});
