const $=id=>document.getElementById(id)
const esc=x=>String(x??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'})[c])
const ico=x=>`<svg class="i" aria-hidden="true"><use href="#i-${x}"/></svg>`
const btn=(action,icon,label,cls='outline',extra='')=>`<button class="${cls}" data-do="${action}" ${extra}>${icon?ico(icon):''}${esc(tr(label))}</button>`
const num=(n,d=0)=>Number(n).toLocaleString(uiLang,{maximumFractionDigits:d})
const size=n=>!n?'—':n>=1e12?num(n/1e12,2)+' '+tr('ТБ'):n>=1e9?num(n/1e9,1)+' '+tr('ГБ'):num(n/1e6,1)+' '+tr('МБ')
const mem=n=>num(n/2**30,1)+' '+tr('ГиБ')
const fmt=n=>num(n/1024,1)+'K'
const option=(id,name,selected,disabled='')=>`<option value="${esc(id)}" ${id===selected?'selected':''} ${disabled?'disabled':''} title="${esc(tr(disabled))}">${esc(name)}</option>`
let pending=new Map(),seq=0,noticeTimer
function call(op,params={},onDelta){
  return new Promise((ok,fail)=>{
    const id=++seq
    pending.set(id,{ok,fail,onDelta})
    window.ipc.postMessage(JSON.stringify({...params,id,op}))
  })
}
window.receive=event=>{
  const p=pending.get(event.id)
  if(!p)return
  if('progress'in event){if($('checking'))$('checking').textContent=tr(event.progress)+(event.total?' · '+num(event.cur/event.total*100,1)+' %':'');else if(typeof showProgress==='function')showProgress(event);return}
  if('delta'in event){p.onDelta?.(event.delta);return}
  pending.delete(event.id)
  if(event.error)p.fail(Error(tr(event.error)))
  else p.ok(event.data)
}
function toast(msg,timeout=5000){
  clearTimeout(noticeTimer)
  $('toast').hidden=false;$('toast').textContent=String(tr(msg))
  noticeTimer=setTimeout(()=>$('toast').hidden=true,timeout)
}
function warn(e){toast(e?.message||String(e),11000)}
window.addEventListener('unhandledrejection',e=>warn(e.reason))
window.addEventListener('error',e=>warn(e.message))
function modal(title,body){
  $('modal').innerHTML=`<h2>${esc(tr(title))}</h2>`+body
  if(!$('dialog').open)$('dialog').showModal()
  $('dialog').scrollTop=0
}
function empty(icon,title,text){return `<div class="empty">${ico(icon)}<h3>${esc(title)}</h3><span class="dim">${esc(tr(text))}</span></div>`}
