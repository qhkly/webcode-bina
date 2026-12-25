'use strict';
const $=id=>document.getElementById(id),token=document.querySelector('meta[name="demo-token"]').content;
const productNames={tea:'茶',cup:'杯'},bits={tea:1,cup:2};
const outcomes={'reserved':'预订成功','already-reserved':'重复请求：此前已预订，不重复扣库存','request-conflict':'请求 ID 已绑定另一商品','sold-out':'库存不足：未预订','log-full':'事件容量已满：未预订'};
let busy=false,lastSearch=null,lastSnapshot=null;
function message(text,error=false){$('message').textContent=text;$('message').classList.toggle('error',error);}
function newId(){$('request-id').value=crypto.randomUUID().replaceAll('-','');}
function render(s){
    $('total').textContent=s.total;$('cached').textContent=s.cached;$('event-count').textContent=s.events.length;
    $('cache-state').textContent=s.cacheBefore<0?'未命中 · 已重算':`命中 · 累计 ${s.cacheAfter} 次`;
    for(const p of Object.keys(productNames)){$(`${p}-stock`).textContent=s.stock[p];$(`${p}-card`).classList.toggle('soldout',s.stock[p]===0);}
    const log=$('events');log.replaceChildren();
    if(!s.events.length){const li=document.createElement('li');li.textContent='暂无记录';log.append(li);}
    for(const event of s.events){const li=document.createElement('li'),title=document.createElement('strong');title.textContent=`#${event.sequence} · ${event.result==='tea-reserved'?'茶预订':'杯预订'}`;li.append(title,document.createTextNode(`库存单元 ${event.unit}`));log.append(li);}
    $('replay').textContent=`茶 ${s.replay.tea} 件 · 杯 ${s.replay.cup} 件（从事件重放）`;
}
async function api(input){const r=await fetch('/api',{method:'POST',headers:{'Content-Type':'application/json','X-Demo-Token':token},body:JSON.stringify(input)});const data=await r.json();if(!r.ok)throw Error(data.error||'请求失败');lastSnapshot=data.snapshot;render(lastSnapshot);return data.result;}
function showSearch(r){const names=mask=>Object.keys(bits).filter(p=>mask&bits[p]).map(p=>productNames[p]).join('、')||'无';$('search-result').textContent=`目录匹配：${names(r.catalog)} ｜ 可用商品：${names(r.available)}`;for(const p of Object.keys(bits))$(`${p}-card`).classList.toggle('match',Boolean(r.available&bits[p]));if(r.available===1)$('reserve-product').value='tea';else if(r.available===2)$('reserve-product').value='cup';}
async function refreshSearch(){if(lastSearch!==null)showSearch(await api({action:'search',keyword:lastSearch}));}
async function run(fn){if(busy)return;busy=true;for(const b of document.querySelectorAll('button'))b.disabled=true;message('正在调用 Bina…');try{await fn();message('Bina 已返回 · 单一 Store');}catch(e){message(e.message,true);}finally{busy=false;for(const b of document.querySelectorAll('button'))b.disabled=false;}}
$('new-id').onclick=newId;for(const p of Object.keys(bits))$(`choose-${p}`).onclick=()=>{$('reserve-product').value=p;};
$('add').onclick=()=>run(async()=>{const k=$('new-keyword').value;const r=await api({action:'add',keyword:k,product:$('add-product').value});$('keyword').value=k;lastSearch=k;showSearch(await api({action:'search',keyword:k}));$('search-result').textContent=(r.result==='added'?'已录入 · ':'已存在 · ')+$('search-result').textContent;});
$('search').onclick=()=>run(async()=>{const k=$('keyword').value;const r=await api({action:'search',keyword:k});lastSearch=k;showSearch(r);});
$('reserve').onclick=()=>run(async()=>{const r=await api({action:'reserve',product:$('reserve-product').value,requestId:$('request-id').value});$('reservation-result').textContent=`${outcomes[r.result]||r.result} · 事件序号 ${r.sequence||'无'} · ${lastSnapshot.cacheBefore<0?'缓存失效后重算':'缓存命中'}`;await refreshSearch();});
$('status').onclick=()=>run(async()=>{const r=await api({action:'status',requestId:$('request-id').value});$('reservation-result').textContent=r.sequence?`已提交 · 事件序号 ${r.sequence}`:'尚无已提交记录';});
$('refresh').onclick=()=>run(async()=>{await api({action:'snapshot'});await refreshSearch();});
$('clear').onclick=()=>run(async()=>{await api({action:'clear'});});
newId();run(()=>api({action:'snapshot'}));
