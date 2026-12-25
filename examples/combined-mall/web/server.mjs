// Local, experimental adapter. Bina is the only persistent state and business engine.
import http from 'node:http';
import {spawn,spawnSync} from 'node:child_process';
import {randomBytes} from 'node:crypto';
import {mkdirSync,existsSync,readFileSync,writeFileSync,realpathSync,lstatSync} from 'node:fs';
import {resolve,join,dirname,basename} from 'node:path';
import {fileURLToPath} from 'node:url';
import {createInterface} from 'node:readline';
const here=dirname(fileURLToPath(import.meta.url));
const app=resolve(here,'../mall.bapp');
const cli=resolve(process.env.BINA_CLI??join(here,'../../../target/debug/bina'));
const products=['tea','cup'], cursors=['zero','one','two','three','four'];
if(process.argv.length!==4||process.argv[2]!=='--state')throw Error('usage: node server.mjs --state NEW_OR_PREVIOUS_DEMO_DIRECTORY');
const requested=resolve(process.argv[3]);const state=join(realpathSync(dirname(requested)),basename(requested));const marker=join(state,'.bina-combined-mall-web');const store=join(state,'store');
if(!existsSync(state)){
    mkdirSync(state,{mode:0o700});
    const init=spawnSync(cli,['app',app,store,'init'],{encoding:'utf8',timeout:10000,maxBuffer:65536});
    if(init.status!==0)throw Error('Cannot initialize isolated demo Store');
    writeFileSync(marker,'combined-mall-web/v1\n',{mode:0o600,flag:'wx'});
}else if(lstatSync(state).isSymbolicLink()||realpathSync(state)!==state||!existsSync(marker)||lstatSync(marker).isSymbolicLink()||readFileSync(marker,'utf8')!=='combined-mall-web/v1\n'||!existsSync(store)||lstatSync(store).isSymbolicLink())throw Error('Refusing an unrecognized state directory');
const child=spawn(cli,['app-session',app,store],{stdio:['pipe','pipe','pipe']});
const lines=createInterface({input:child.stdout})[Symbol.asyncIterator]();
let childFailed=false,jobDeadline=Infinity;
child.on('error',()=>{childFailed=true;});child.on('exit',()=>{childFailed=true;});child.stderr.resume();child.stdin.on('error',()=>{childFailed=true;});
async function call(...args){
    if(childFailed||performance.now()>=jobDeadline)throw Error('Bina session unavailable or time budget expired');
    let timer;
    try {
        child.stdin.write(args.join(' ')+'\n');
        const r=await Promise.race([lines.next(),new Promise((_,reject)=>{timer=setTimeout(()=>reject(Error('Bina operation timed out')),Math.max(1,Math.min(4000,Math.ceil(jobDeadline-performance.now()))));})]);
        if(r.done||r.value.length>8192)throw Error('Invalid Bina response');
        const result=JSON.parse(r.value);if(!result||typeof result!=='object'||Array.isArray(result))throw Error('Invalid Bina response');return result;
    }catch(e){childFailed=true;child.kill();throw e;}finally{clearTimeout(timer);}
}
const token=randomBytes(32).toString('hex');
const html=readFileSync(join(here,'index.html'),'utf8').replace('__DEMO_TOKEN__',token);
const js=readFileSync(join(here,'client.js'),'utf8'),css=readFileSync(join(here,'style.css'),'utf8');
const wire=s=>'text:'+Buffer.from(s).toString('hex');
function keyword(s){if(typeof s!=='string'||!s.isWellFormed()||!s.length||Buffer.byteLength(s)>15||s.includes('\0'))throw new BadRequest('Keyword must be 1–15 valid UTF-8 bytes');return wire(s);}
function product(s){if(!products.includes(s))throw new BadRequest('Unknown public product');return s;}
function requestId(s){if(typeof s!=='string'||!/^[0-9a-f]{32}$/.test(s))throw new BadRequest('Request ID must be 32 lowercase hex digits');return s;}
class BadRequest extends Error{}
function fields(object,names){if(!object||typeof object!=='object'||Array.isArray(object)||Object.keys(object).sort().join(',')!==[...names].sort().join(','))throw new BadRequest('Unexpected fields');}
async function snapshot(){
    const stock={};for(const p of products)stock[p]=(await call('stock',p)).available;
    const cacheBefore=(await call('hits')).hits,cached=(await call('cached')).available,cacheAfter=(await call('hits')).hits,total=(await call('total')).available;
    if(cached!==total)throw Error('Bina cache and source disagree');
    const events=[];let c=0;
    for(let i=0;i<4;i++){const {sequence}=await call('next',cursors[c]);if(sequence===0)break;if(sequence!==c+1)throw Error('Noncontiguous log');c=sequence;events.push({sequence,result:(await call('read',cursors[c])).result,unit:(await call('read-unit',cursors[c])).result});}
    const replay={};for(const p of products)replay[p]=(await call('replay',p)).available;
    return {stock,total,cached,cacheBefore,cacheAfter,events,replay};
}
async function action(input){
    let result={};
    switch(input?.action){
    case 'snapshot':fields(input,['action']);break;
    case 'add':fields(input,['action','keyword','product']);result=await call('public-add',keyword(input.keyword),product(input.product));break;
    case 'search':fields(input,['action','keyword']);{const k=keyword(input.keyword);result={catalog:(await call('public-search',k)).matches,available:(await call('public-available-search',k)).matches};}break;
    case 'reserve':fields(input,['action','product','requestId']);{const id=requestId(input.requestId);result=await call('reserve',id,product(input.product));result.sequence=(await call('status',id)).sequence;}break;
    case 'status':fields(input,['action','requestId']);result=await call('status',requestId(input.requestId));break;
    case 'clear':fields(input,['action']);result=await call('clear');break;
    default:throw new BadRequest('Unsupported public action');
    }
    return {result,snapshot:await snapshot()};
}
let pending=0,chain=Promise.resolve();
function queue(input){if(pending>=8)return Promise.reject(new BadRequest('Busy; retry shortly'));pending++;const deadline=performance.now()+8000;const job=chain.then(async()=>{if(performance.now()>=deadline)throw new BadRequest('Busy; retry shortly');jobDeadline=deadline;try{return await action(input);}finally{jobDeadline=Infinity;}});chain=job.catch(()=>{}).finally(()=>pending--);return job;}
async function body(req){let chunks=[],n=0;for await(const b of req){n+=b.length;if(n>2048)throw new BadRequest('Request too large');chunks.push(b);}try{return JSON.parse(new TextDecoder('utf-8',{fatal:true}).decode(Buffer.concat(chunks)));}catch{throw new BadRequest('Invalid JSON');}}
function reply(res,status,content,type='application/json; charset=utf-8'){
    res.writeHead(status,{'Content-Type':type,'Cache-Control':'no-store','X-Content-Type-Options':'nosniff','Referrer-Policy':'no-referrer','Content-Security-Policy':"default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'"});res.end(type.startsWith('application/json')?JSON.stringify(content):content);
}
let address;
const server=http.createServer({maxHeaderSize:4096},async(req,res)=>{
    try{
        if(req.headers.host!==address)return reply(res,403,{error:'Local host required'});
        if(req.method==='GET'&&req.url==='/')return reply(res,200,html,'text/html; charset=utf-8');
        if(req.method==='GET'&&req.url==='/client.js')return reply(res,200,js,'text/javascript; charset=utf-8');
        if(req.method==='GET'&&req.url==='/style.css')return reply(res,200,css,'text/css; charset=utf-8');
        if(req.method!=='POST'||req.url!=='/api')return reply(res,404,{error:'Not found'});
        if(req.headers.origin!==`http://${address}`||req.headers['x-demo-token']!==token)return reply(res,403,{error:'Local demo authorization required'});
        if(req.headers['content-type']!=='application/json')return reply(res,415,{error:'JSON required'});
        if(Number(req.headers['content-length'])>2048)throw new BadRequest('Request too large');
        const input=await body(req);const result=await queue(input);return reply(res,200,result);
    }catch(e){if(!res.headersSent&&!res.destroyed)reply(res,e instanceof BadRequest?400:503,{error:e instanceof BadRequest?e.message:'Bina unavailable; restart the demo and check request status before retrying'});}
});
server.requestTimeout=8000;server.headersTimeout=5000;server.keepAliveTimeout=2000;server.maxConnections=16;
await call('stock','tea'); // refuse to advertise an unopenable Store
server.listen(0,'127.0.0.1',()=>{address=`127.0.0.1:${server.address().port}`;console.log(JSON.stringify({url:`http://${address}/`}));});
let stopping=false;function stop(){if(stopping)return;stopping=true;server.close();server.closeAllConnections();child.stdin.end();setTimeout(()=>{if(!childFailed)child.kill();},1500).unref();}process.on('SIGINT',stop);process.on('SIGTERM',stop);
