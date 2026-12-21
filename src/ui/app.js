'use strict'
const $=id=>document.getElementById(id)
const esc=x=>String(x??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'})[c])
const ico=x=>`<svg class="i" aria-hidden="true"><use href="#i-${x}"/></svg>`
const btn=(action,icon,label,cls='outline',extra='')=>`<button class="${cls}" data-do="${action}" ${extra}>${icon?ico(icon):''}${esc(tr(label))}</button>`
const num=(n,d=0)=>Number(n).toLocaleString(uiLang,{maximumFractionDigits:d})
const size=n=>!n?'—':n>=1e12?num(n/1e12,2)+' '+tr('ТБ'):n>=1e9?num(n/1e9,1)+' '+tr('ГБ'):num(n/1e6,1)+' '+tr('МБ')
const mem=n=>num(n/2**30,1)+' '+tr('ГиБ')
const fmt=n=>num(n/1024,1)+'K'
const option=(id,name,selected,disabled='')=>`<option value="${esc(id)}" ${id===selected?'selected':''} ${disabled?'disabled':''} title="${esc(tr(disabled))}">${esc(name)}</option>`
const categories=['Чат','Программирование','Без цензуры','Рассуждения','Генерация изображений','Зрение','Распознавание речи','Синтез речи','Музыка и звук','Видео','Эмбеддинги','Перевод','Инструменты','Ролевые игры','Математика','3D','Другие']
const pages={catalog:['layout-grid','Каталог','Каталог моделей'],local:['hard-drive','Установленные','Установленные'],engines:['layers','Движки','Движки'],clients:['messages-square','Клиенты','Клиенты и чаты'],chat:['message-square','Мой чат','Мой чат'],bench:['chart-column','Тесты','Тесты скорости'],skills:['zap','Скиллы','Скиллы']}
const fitLabel={good:'Подходит',estimate:'Вероятно',tight:'Впритык',low:'Мало ОЗУ',unknown:'Уточнить'}
const fitIcon={good:'circle-check',estimate:'circle-check',tight:'info',low:'triangle-alert',unknown:'circle-help'}
let state,detail,sel,engine,client,ctx,mtp,active,token='',view='catalog',cat='',fit=false,query='',nextPage=1,matchIds=null
let busy='',updating=0,seq=0,current=0,results=[],shown=0,noticeTimer,lastChat='',searchGen=0

let newest=false,engineFilter=null,profileKey="",autoEngine=false
let models=new Map(),pending=new Map(),scores=[],resolved=new Set()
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
  if('progress'in event){if($('checking'))$('checking').textContent=tr(event.progress)+(event.total?' · '+num(event.cur/event.total*100,1)+' %':'');else showProgress(event);return}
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
function note(msg=''){$('note').textContent=msg;$('note').hidden=!msg}
function brand(m){
  const n=(m.name+' '+m.repo).toLowerCase()
  for(const [key,value] of [['qwen','qwen'],['deepseek','deepseek'],['gemma','gemma'],['mistral','mistral'],['llama','meta'],['whisper','openai'],['stable-diffusion','stability'],['stable diffusion','stability'],['flux','flux'],['kimi','kimi'],['glm','zai'],['phi-','microsoft'],['minimax','minimax'],['gpt','openai'],['cohere','cohere']])if(n.includes(key))return value
  return ({audio:'audio-lines',image:'image',embedding:'boxes',video:'monitor'})[m.kind]||'box'
}
function nameOf(m){
  return ({atomic:'Qwen4 35B-A3B · AtomicChat',huawei:'Qwen4 35B-A3B · Huawei',gsq:'Qwen4 35B-A3B · GSQ-RCO',heabsy:'Qwen4 35B-A3B · Heabsy'})[m.id]||m.name.replace(/[-._ ](UD-|AD-|HC-)?(I?Q\d[\w_]*|F16|BF16)$/i,'')
}
function subtitle(m){
  return ({atomic:'AtomicChat · Uncensored',huawei:'Huawei · MACaQ-R',gsq:'Heretic v2 · Uncensored',heabsy:'Heabsy · Uncensored'})[m.id]||m.repo.split('/')[0]||tr('С диска')
}
function renderNav(){
  pages.chat=active?.imageStudio?['image','Изображения','Изображения']:['message-square','Мой чат','Мой чат']
  $('nav').innerHTML=Object.entries(pages).map(([v,[i,label]])=>`<button data-view="${v}" class="${v===view?'on':''}">${ico(i)}${tr(label)}${v==='local'?'<small>'+[...models.values()].filter(m=>m.installed).length+'</small>':''}</button>`).join('')
  const counts={}
  for(const m of models.values())for(const k of m.categories)counts[k]=(counts[k]||0)+1
  $('cats').innerHTML=categories.map(c=>`<button class="${cat===c&&view==='catalog'?'on':''}" data-cat="${c}" title="${tr(c)}">${tr(c)}<small>${num(counts[c]||0)}</small></button>`).join('')
  const h=state.hw,cpu=h.cpu.replace(/^AMD |^Intel\(R\) /,'').split(' with ')[0]
  $('hardware').innerHTML=`${ico('cpu')}<span><b class="trunc">${esc(cpu)}</b><small>${num(h.ram/2**30,1)} ${tr('ГиБ ОЗУ')}</small></span>${ico('chevron-right')}`
  $('pageTitle').textContent=tr(pages[view][2])
  $('catalog').hidden=!['catalog','local'].includes(view);$('other').hidden=!$('catalog').hidden
  $('count').hidden=$('catalog').hidden&&!componentView()&&view!=='skills'
  $('skillPanel').hidden=view!=='skills'
  $('panel').hidden=view==='skills'
  document.querySelector('.sidehead').textContent=view==='skills'?tr('Категории скиллов'):tr('Категории')
  $('refresh').title=view==='skills'?tr('Обновить список скиллов'):tr('Обновить каталог и данные компьютера')
  if(view==='skills')skillNav()
  $('fit').classList.toggle('on',fit)
  $('fit').innerHTML=ico('circle-check')+tr('Подходят')
  $('import').innerHTML=ico('file-plus-2')
  $('source').hidden=view==='local'
  $('find').hidden=view==='local'
  $('find').title=engineFilter?tr('Искать среди сборок для движка'):tr('Поиск в интернете по Enter')
  $('repos').hidden=view==='local'
  renderStatus()
  if(componentView()&&$('componentList')?.dataset.section===view)showComponents()
}
function renderStatus(){
  $('server').textContent=active?tr('Сервер работает'):tr('Сервер выключен')
  $('server').classList.toggle('live',!!active)
  $('server').title=active?.name||tr('Информация о сервере')
}
function merge(rows){
  for(const r of rows)models.set(r.id,r)
}
function setState(data,init=false){
  if(!data)return
  state=data;active=data.active;models.clear();merge(data.rows)
  if(init){sel=data.model;engine=data.engine;autoEngine=data.autoEngine===true;client=data.client;ctx=data.context;mtp=data.mtp}
  if(!models.has(sel))sel=models.keys().next().value
  if(!data.clients.some(c=>c.id===client&&!c.blocked))client='chat'
  renderNav()
}
function filterRows(reset=true){
  if($('catalog').hidden)return
  const source=$('source').value,bits=$('quant').value
  const words=$('query').value.trim().toLowerCase().split(/\s+/).filter(Boolean)
  const list=[...models.values()].filter(m=>{
    if(view==='local'&&!m.installed)return false
    if(view!=='local'&&source&&source!==m.source)return false
    if(cat&&!m.categories.includes(cat))return false
    if(bits && (bits==='?'?m.bits!==0:m.bits!==Number(bits)))return false
    if(fit&&(!['good','estimate'].includes(m.fit)||!m.launchable))return false
    if(engineFilter&&!engineFilter.has(m.id))return false
    if(matchIds)return matchIds.has(m.id)
    if(!words.length)return true
    const hay=[m.name,m.repo,m.quant,...m.categories,...m.categories.map(c=>tr(c)),m.ext].join(' ').toLowerCase()
    return words.every(w=>hay.includes(w))
  })
  // Give installed and representative cross-family models priority.
  const featured=['qwen2.5-coder-1.5b-instruct-q4_k_m','gemma-3-1b-it-q4_k_m','llama-3.2-3b-instruct-q4_k_m','stable-diffusion-v1-5-pruned-emaonly-q4_0','whisper base-q5_1','mistral-7b-instruct-v0.3-iq3_m','qwen3-4b-q4_k_m']
  const rank=m=>m.installed?-30:featured.includes(m.name.toLowerCase())?-20+featured.indexOf(m.name.toLowerCase()):['atomic','huawei','gsq','heabsy'].includes(m.id)?-10:!m.launchable?3:m.size?0:m.approx?1:2
  results=list.sort((a,b)=>(newest?dateKey(b).localeCompare(dateKey(a)):0)||rank(a)-rank(b))
  $('dateSort').textContent=newest?tr('Сначала новые ↓'):tr('По дате ↓')
  $('dateSort').classList.toggle('on',newest)
  $('dateSort').setAttribute('aria-pressed',String(newest))
  $('count').textContent=num(list.length)
  $('reset').hidden=!$('query').value&&!matchIds&&!cat&&!fit&&!source&&!bits&&!newest&&!engineFilter
  const prev=$('scroll').scrollTop,limit=reset?65:Math.max(65,shown)
  shown=0;$('rows').replaceChildren()
  renderMore(limit)
  $('scroll').scrollTop=reset?0:prev
}
function renderMore(n=65){
  const rows=results.slice(shown,shown+n)
  shown+=rows.length
  $('rows').insertAdjacentHTML('beforeend',rows.map(m=>{
    const about=[subtitle(m),m.ext].filter(Boolean).join(' · ')
    const fitText=m.launchable?tr(fitLabel[m.fit]):m.installed?tr('На диске'):tr('Скачать')
    return `<button class="row grid ${m.id===sel?'active':''}" data-model="${esc(m.id)}" title="${esc(m.name+' · '+m.repo+' · '+fitText)}" aria-pressed="${sel===m.id}">
      <span class="identity"><span class="mark">${ico(brand(m))}</span><span><b>${esc(nameOf(m))}</b><small>${m.installed?ico('circle-check'):m.gated?ico('lock-keyhole'):''}<span class="trunc">${esc(about)}</span>${dateLine(m)}</small></span></span>
      <span class="q"><span>${esc(m.quant||'—')}</span></span>
      <span>${m.size?size(m.size):m.approx?'≈'+size(m.approx):'—'}</span><span class="fit ${m.fit}">${ico(m.launchable?fitIcon[m.fit]:m.installed?'hard-drive':'download')}${fitText}</span>
    </button>`
  }).join(''))
  let more=shown<results.length?btn('more','chevron-down',tr('Показать ещё')):''
  if(view==='catalog'&&!more&&!engineFilter&&$('source').value!=='local'&&!/^https?:/.test($('query').value))more+=btn('online','globe',matchIds?tr('Ещё из сети'):tr('Найти в сети'))
  if(!results.length){
    more=`<div class="empty">${ico('search')}<h3>${tr('Нет совпадений')}</h3><span class="dim">${tr('Измени фильтры, укажи ссылку на репозиторий или добавь файл с диска.')}</span>${more}${btn('reset',null,tr('Сбросить фильтры'))}${btn('import','plus',tr('Добавить файл'))}</div>`
  }
  $('more').innerHTML=more
}
function resetFilter(){
  newest=false
  cat='';fit=false;$('source').value='';$('query').value='';$('quant').value=''
  cancelQuery();renderNav();filterRows()
}
function cancelQuery(keepEngine=false){if(!keepEngine){engineFilter=null;profileKey="";note()}matchIds=null;nextPage=1;searchGen++}
function spin(dir){
  updating+=dir
  $('refresh').classList.toggle('spin',updating>0)
}
async function refreshFeeds(){
  const failures=[]
  await Promise.all([['github',''],['huggingface',''],['huggingface','@popular'],['huggingface','@recent'],['huggingface','@basalt'],['huggingface','@strata']].map(async ([source,category])=>{
    spin(1)
    try{
      const data=await call('search',{source,page:1,category})
      if(source==='github'&&data.length){const ids=new Set(data.map(m=>m.id));for(const [id,m] of models)if(id.startsWith('gallery-')&&!m.installed&&!ids.has(id))models.delete(id)}
      merge(data)
      if(engineFilter&&profileKey){const key=profileKey,ids=await call('engineModels',{key});if(profileKey===key)engineFilter=new Set(ids)}
      renderNav();filterRows(false)
    }catch(e){failures.push((source==='github'?'GitHub':'Hugging Face')+' · '+e.message)}
    finally{spin(-1)}
  }))
  if(failures.length)toast(tr('Сохранён локальный каталог.')+' '+[...new Set(failures)].join(' '),8500)
}
async function lookup(more=false){
  if(view==='local')return
  if(engineFilter){filterRows();if(results[0])await selectModel(results[0].id);return}
  const q=$('query').value.trim(),g=++searchGen
  let src=$('source').value
  if(/^https:\/\/github\.com\//i.test(q))src='github'
  if(/^https:\/\/(huggingface\.co|hf\.co)\//i.test(q))src='huggingface'
  if(src==='local')return filterRows()
  if(src)$('source').value=src
  if(!more){matchIds=null;nextPage=1}
  note(tr('Идёт поиск в сети…'))
  const sources=src?[src]:['github','huggingface']
  const seen=new Set(matchIds||[]),errors=[]
  spin(1)
  await Promise.all(sources.map(async source=>{
    try{
      const rows=await call('search',{q,source,page:nextPage,category:cat})
      if(g!==searchGen)return
      merge(rows);rows.forEach(r=>seen.add(r.id))
    }catch(e){errors.push(e.message)}
  }))
  spin(-1)
  if(g!==searchGen)return
  const added=seen.size-(matchIds?.size||0)
  nextPage++;matchIds=seen.size?seen:null
  note((added?tr('Получено из сети')+' · '+num(added):tr('Больше сборок не найдено'))+(errors.length?' · '+errors[0]:''))
  renderNav();filterRows(!more)
  if(!more&&results.length)await selectModel(results[0].id)
}
function params(){return {model:sel,context:ctx,mtp,engine,autoEngine,client}}
async function selectModel(id,keep=false,resolveOnline=true){
  if(!id)return
  const turn=++current
  sel=id
  for(const b of document.querySelectorAll('.row')){
    b.classList.toggle('active',b.dataset.model===sel);b.setAttribute('aria-pressed',String(b.dataset.model===sel))
  }
  if(detail?.model.id!==sel){detail=null;if(!busy)$('action').replaceChildren();$('settings').innerHTML=`<div class="dim">${tr('Проверяю параметры…')}</div>`}
  const receive=d=>{
    if(turn!==current)return
    detail=d;models.set(sel,d.row)
    if(autoEngine)engine=d.recommended||''
    else if(profileKey&&engineFilter?.has(sel)&&d.engines.some(e=>e.id===profileKey&&!e.blocked))engine=profileKey
    if(d.engines.find(e=>e.id===engine)?.blocked!==''||!d.engines.some(e=>!e.blocked))engine=d.engines.find(e=>!e.blocked)?.id||''
    if(engine.endsWith('strata')&&ctx<8192)ctx=8192
    if(!d.model.mtp||!d.engines.find(e=>e.id===engine)?.mtp)mtp=false
    if(client==='codex'&&!engine.startsWith('llama-'))client='chat'
    settings(keep)
  }
  const d=await call('details',params())
  if(turn!==current)return
  receive(d)
  if(resolveOnline&&d.model.source!=='local'&&!resolved.has(id)&&(!d.model.file_date||!d.path&&d.model.files.some(f=>!f.size))){
    resolved.add(id)
    try{
      const value=await call('resolve',params())
      if(turn===current){receive(value);filterRows(false)}
    }catch(e){if(turn===current&&!d.model.size)toast(tr('Размер пока неизвестен.')+' '+e.message)}
  }
}
function engineName(id){return state.engines.find(e=>e.id===id)?.name||id}
function fields(title,control,help=''){
  return `<div><div class="label">${tr(title)}${help}</div>${control}</div>`
}
function settings(keep=false){
  const d=detail;if(!d)return
  const m=d.model,r=d.row,isText=m.kind==='text',choices=d.engines.filter(e=>state.engines.find(s=>s.id===e.id)?.kinds.includes(m.kind))
  const chosen=d.engines.find(e=>e.id===engine&&!e.blocked)
  const est=chosen?.estimate||choices[0]?.estimate
  const weightKey=m.files.map(f=>f.sha256).join(',')
  const saved=scores.find(s=>s.id===sel&&(s.weights===weightKey||!s.weights&&!d.previous)&&s.engine===engine&&s.context===ctx&&s.mtp===mtp&&s.tests[0].rate&&s.cpu===state.hw.cpu&&s.gpu===state.hw.gpu)
  const rate=saved?num(saved.tests[0].rate,2):est?.rate
  const partName=m.name.split(' · ')[0]
  const title=['atomic','gsq','heabsy','huawei'].includes(m.id)?partName+' · '+subtitle(m).replace(' · ',' '):nameOf(m)
  let summary=`<div class="summary"><h2>${esc(title)}</h2>
  ${m.url?`<button data-do="origin" title="${esc(m.repo)}">${ico('arrow-up-right')}<span class="trunc">${esc(m.repo)}</span></button>`:`<span class="dim">${tr('Локальный файл')}</span>`}
  <div class="tags"><span class="chip">${esc(m.quant||r.ext)}</span>${r.bits?num(r.bits,2)+' '+tr('бит')+' · ':''}${size(m.size)}${d.path?'<span class="installed">'+ico('circle-check')+`${tr('На диске')}</span>`:''}</div>${versionPanel(d)}</div>`
  const selectedEngine=autoEngine?'auto':engine
  const automatic=chosen?option('auto',tr('Авто')+' · '+engineName(d.recommended||engine),selectedEngine):option('',tr('Только скачивание'),'')
  let fieldsHtml=fields(tr('Движок'),`<select id="engine" aria-label="${tr('Движок')}" ${busy||!chosen?'disabled':''}>${automatic}${choices.map(e=>option(e.id,engineName(e.id)+(e.blocked?' · '+tr('недоступен'):''),selectedEngine,e.blocked)).join('')}</select>`,btn('compare',null,tr('Сравнить'),''))
  if(!chosen){
    const why=(r.ext==='BASALT'||r.ext==='STRATA'?choices.find(e=>e.id===r.ext.toLowerCase())?.blocked:choices.find(e=>e.blocked)?.blocked)||tr('Автоматический запуск для этого формата пока не поддерживается.')
    fieldsHtml+=`<div class="dim">${esc(tr(why))}${/[.!?]$/.test(why)?'':'.'} ${tr('Веса можно сохранить на диск.')}</div>`
  }else if(isText){
    fieldsHtml+=fields(tr('Клиент'),`<select id="client" aria-label="${tr('Клиент')}" ${busy?'disabled':''}>${state.clients.map(c=>option(c.id,tr(c.name)+(clientLimit(c)?' · '+tr('недоступен'):''),client,clientLimit(c))).join('')}</select>`,btn('clientInfo','circle-help','',''))
    if(client==='freehand')fieldsHtml+=`<div class="dim">${tr('FreeHand работает в Ubuntu через WSL и может выполнять команды без подтверждения.')}</div>`
    fieldsHtml+=`<div class="split">${fields(tr('Контекст'),`<select id="ctx" aria-label="${tr('Контекст')}" ${busy?'disabled':''}>${[2048,4096,8192,16384,32768,65536,131072,262144,524288].map(n=>option(n,fmt(n),ctx,engine.endsWith('strata')&&n<8192?tr('Минимум 8K'):'')).join('')}</select>`,btn('context','circle-help','',''))}<label class="toggle" title="${m.mtp&&chosen.mtp?tr('Черновое предсказание следующих токенов'):tr('MTP не подтверждён для этой сборки')}">MTP<input type="checkbox" id="mtp" ${mtp?'checked':''} ${!m.mtp||!chosen.mtp||busy?'disabled':''}/></label></div>`
  }else if(d.imageStudio){
    fieldsHtml+=`<div class="dim">${tr('Генерация прямо в LLM Installer')}<br>Z-Image-Turbo + Qwen3 4B + VAE</div>`
  }else{fieldsHtml+=`<div class="dim">${m.kind==='embedding'?tr('Локальный API для эмбеддингов'):tr('Откроется веб-интерфейс движка на этом компьютере')}</div>`}
  let stat=est?`<div class="stats">
    <div class="statline">${isText&&chosen?`<div title="${esc(tr(est.basis))}"><small>${ico('gauge')}${saved?tr('Замер'):est.basis.startsWith('Замеры')?tr('Прошлые тесты'):tr('Оценка')}</small><b>${esc(rate||'—')} <em>${tr('ток/с')}</em></b></div>`:''}
    <div><small>${ico('cpu')}${tr('Нужно памяти')}</small><b>${est.memory?'≈ '+num(est.memory,1):'—'} <em>${tr('ГиБ')}</em></b></div></div>
    <p>${esc(tr(est.reason))}</p></div>`:''
  const folder=modelDirectory()
  const top=$('settings').scrollTop
  $('settings').innerHTML=summary+'<div class="fields">'+fieldsHtml+'</div>'+stat+(d.path?'':`<button class="destination" data-do="folder" title="${tr('Папка для новых моделей')} · ${esc(folder)}">${ico('folder')}<span class="trunc"><bdi dir="ltr">${esc(folder)}</bdi></span>${ico('chevron-right')}</button>`)+
    (m.gated&&!d.path?`<input type="password" class="token" id="token" placeholder="${tr('Токен Hugging Face')}" autocomplete="off"><span class="dim">${tr('Прими условия на странице модели. Токен действует до закрытия окна.')}</span>`:'')
  if($('token'))$('token').value=token
  $('settings').scrollTop=keep?top:0
  if(!busy)actions()
  if(view==='clients'||view==='engines')otherView()
}
function actions(){
  if(!detail||busy)return
  const ready=!!detail.path
  const supported=!!engine
  const same=active&&active.id===sel&&active.engine===engine
  const test=same&&active.kind==='text'
  let line=supported?btn('start','play',ready?tr('Старт'):tr('Старт · скачать и запустить'),'primary'):ready?'':btn('install','download',tr('Скачать модель'),'primary')
  let extra=ready?btn('explore','folder-open',tr('Файлы')):supported?btn('install','download',tr('Скачать')):''
  if(test)extra+=btn('benchmark','gauge',tr('Тест'))
  if(same&&active.imageStudio)line=view==='chat'?'':btn('showImages','image',tr('Изображения'),'primary')
  if(active)extra+=btn('stop','square',tr('Стоп'))
  else if(supported&&detail.model.kind==='text')extra+=btn('compare','gauge',tr('Скорость'))
  $('action').innerHTML=line+(extra?'<div class="actions">'+extra+'</div>':'')
}

function showProgress({progress,cur,total}){
  if(!busy)return
  const txt=total?num(cur/total*100,1)+' %'+(total>4096?' · '+size(cur)+' / '+size(total):''):''
  $('action').innerHTML=`<span class="trunc" title="${esc(tr(progress))}">${esc(tr(progress))}</span><progress ${total?'value="'+cur+'" max="'+total+'"':''}></progress><div class="labeled"><span>${txt}</span>${btn('cancel','x',tr('Отмена'),'')}</div>`
}
async function run(op,key=""){
  if(busy)return
  if(op==='stop'&&!active)return
  if(op==='start'&&detail?.model.kind==='text'&&!engine)return
  const req={...params(),token,key}
  busy=op
  settings(true)
  showProgress({progress:tr('Подготовка…')})
  try{
    const reply=await call(op,req)
    if(op==='benchmark'){
      scores=await call('scores')
      await go('bench')
    }else if(op==='stop'){toast(tr('Сервер остановлен'))}
    else if(reply.chat||reply.imageStudio){active=await call('status');await go('chat')}
    else toast(reply.message)
  }catch(e){warn(e)}
  finally{
    busy=''
    if(preferencesOpen())drawPreferences()
    $('action').replaceChildren()
    setState(await call('refresh'))
    filterRows(false)
    await selectModel(sel,true)
    if(['clients','engines','bench'].includes(view)||view==='chat'&&!active)otherView()
  }
}
function item(icon,name,desc,right='',extra=''){
  return `<div class="item"><span class="mark">${ico(icon)}</span><div class="col"><h3>${esc(name)}</h3><span class="dim">${esc(tr(desc))}</span>${extra}</div>${right}</div>`
}
function compare(){
  if(!detail)return
  let body=`<div class="info">${esc(detail.model.name)} · ${fmt(ctx)}${mtp?' · MTP':''}<br>${tr('Прогноз относится к генерации ответа. Для фактического замера запусти модель и нажми «Тест».')}</div>`
  for(const e of detail.engines){
    const info=state.engines.find(s=>s.id===e.id)
    if(!info.kinds.includes(detail.model.kind))continue
    body+=item('layers',info.name+(e.estimate.rate&&!e.blocked?' · '+e.estimate.rate+' '+tr('ток/с'):''),e.blocked||e.estimate.basis||info.description,e.blocked?'':btn('chooseEngine',null,engine===e.id?tr('Выбран'):tr('Выбрать'),'outline','data-id="'+e.id+'"'))
  }
  modal(tr('Сравнение движков'),body)
}
function otherView(){
  const el=$('other')
  if(view==='skills')return skillView()
  if(componentView())return components()
  if(view==='bench'){
    el.innerHTML=`<div class="info">${tr('В тесте два запроса разной длины и три задачи на Python, JavaScript и SQL. Длинный запрос на CPU может занять несколько минут. Сравнивай результаты с одинаковым контекстом.')}</div>`
    if(active?.kind==='text')el.innerHTML+=item('gauge',active.name,engineName(active.engine)+' · '+fmt(active.context),btn('benchmark','play',tr('Начать тест'),'outline',busy?'disabled':''))
    if(!scores.length)el.innerHTML+=empty('chart-column',tr('Пока нет результатов'),tr('Запусти текстовую модель и нажми «Тест». Здесь будут храниться последние 100 проверок.'))
    scores.forEach((s,i)=>{
      const test=s.tests[0]
      el.innerHTML+=item('chart-column',s.name,engineName(s.engine)+' · '+fmt(s.context)+(s.mtp?' · MTP':'')+' · '+new Date(s.ts).toLocaleString(uiLang),btn('result',null,test.rate?num(test.rate,2)+' '+tr('ток/с'):tr('Подробности'),'outline','data-id="'+i+'"'))
    })
  }
  if(view==='chat')showChat()
}
function empty(icon,title,text){return `<div class="empty">${ico(icon)}<h3>${esc(title)}</h3><span class="dim">${esc(tr(text))}</span></div>`}
function message(role,text){
  const node=document.createElement('div')
  node.className='msg '+role;node.textContent=text
  $('thread').append(node);$('thread').scrollTop=$('thread').scrollHeight
  return node
}
async function showChat(){
  if(active?.imageStudio)return showImages()
  if(active?.kind!=='text'){
    $('other').innerHTML=empty('message-square',tr('Запусти текстовую модель'),tr('Выбери модель в каталоге, укажи «Встроенный чат» в поле «Клиент» и нажми «Старт».'))+btn('chatMode','arrow-left',tr('К выбору модели'))
    return
  }
  const [msgs,names]=await Promise.all([call('messages'),call('skillChat',{model:active.id})])
  if(view!=='chat')return
  $('other').innerHTML=`<div class="labeled"><span class="trunc">${esc(active.name)} · ${fmt(active.context)}</span>${btn('new','plus',tr('Новый диалог'),'outline')}</div>${names.length?`<div class="chatSkill"><label for="chatSkill">${tr('Скилл')}</label><select id="chatSkill">${option('',tr('Без скилла'),'')}${names.map(n=>option(n,n,skillState.chat[active.id])).join('')}</select></div>`:''}<div id="thread"></div><div class="compose"><textarea rows="2" placeholder="${tr('Напиши сообщение')}" id="input"></textarea>${btn('send','arrow-up','','primary',`id="send" title="${tr('Отправить')}"`)}</div><div class="dim" style="padding-top:7px" id="chatNote">${tr('История хранится на этом ПК. В контекст входят последние сообщения.')}</div>`
  if(!msgs.length)$('thread').innerHTML=empty('message-square',tr('Модель готова'),tr('Enter отправляет сообщение, Shift + Enter добавляет строку.'))
  for(const m of msgs)message(m.role,m.content)
  $('input').value=lastChat;$('input').focus()
}
async function send(){
  const val=$('input')?.value.trim()
  if(!val||busy)return
  $('thread').querySelector('.empty')?.remove()
  message('user',val);$('input').value='';lastChat=''
  const node=message('assistant','…')
  let accum=''
  $('send').disabled=true;busy='chat'
  $('send').disabled=false;$('send').dataset.do='abortChat';$('send').innerHTML=ico('square');$('send').title=tr('Остановить ответ')
  try{
    const reply=await call('chat',{text:val,skill:$('chatSkill')?.value||''},s=>{
      accum+=s;node.textContent=accum
      if($('thread'))$('thread').scrollTop=$('thread').scrollHeight
    })
    node.textContent=reply.answer
    if($('chatNote'))$('chatNote').textContent=(reply.rate?num(reply.rate,2)+' '+tr('ток/с')+' · ':'')+(reply.omitted?tr('За пределами контекста осталось сообщений')+' — '+reply.omitted:tr('История сохранена на этом ПК'))
  }catch(e){node.textContent=e.message;lastChat=val;if($('input'))$('input').value=val}
  finally{busy='';if(preferencesOpen())drawPreferences();if($('send')){$('send').disabled=false;$('send').dataset.do='send';$('send').innerHTML=ico('arrow-up');$('send').title=tr('Отправить')}actions()}
}
async function go(v,c=''){
  if(busy==='image')return toast(tr('Дождись завершения текущей операции'))
  if(busy==='chat'&&view==='chat')return toast(tr('Дождись ответа модели'))
  if($('input'))lastChat=$('input').value
  if(view==='skills'&&v!=='skills'){$('other').replaceChildren();$('cats').scrollTop=0}
  view=v;cat=c
  if(active?.imageStudio)actions()
  if(['catalog','local'].includes(view)){
    $('source').value='';$('query').value='';$('quant').value='';fit=false;cancelQuery()
  }
  renderNav()
  if($('catalog').hidden){otherView();$('other').scrollTop=0;return}
  filterRows()
  if(results.length&&!results.some(m=>m.id===sel))await selectModel(results[0].id)
  if(cat&&!results.length)lookup()
}
function hardware(){
  const h=state.hw
  modal(tr('Этот компьютер'),[
    [tr('Процессор'),h.cpu],[tr('Ядра и потоки'),h.cores+' / '+h.threads],
    [tr('ОЗУ для Windows'),mem(h.ram)],[tr('Свободно ОЗУ'),mem(h.available)],[tr('Видеокарта'),h.gpu||tr('Не определена')],
    [tr('Видеопамять'),isMac&&!h.vram?(appleSilicon?tr('Общая память'):'—'):mem(h.vram)],[tr('Свободно на диске'),size(h.free_disk)]
  ].map(([k,v])=>`<div class="labeled"><b>${tr(k)}</b><span>${esc(v)}</span></div>`).join('')+
  `<p>${tr('Встроенная графика использует общую память. При оценке оставляем запас для Windows. Фактический расход зависит от архитектуры, длины диалога и кэша.')}</p>`+btn('rescan','refresh-cw',tr('Проверить заново')))
}
async function click(e){
  const b=e.target.closest('button')
  if(!b||b.disabled)return
  const {do:act,view:v,cat:c,model:id,id:k}=b.dataset
  if(busy==='image'&&!['stopImage','imageFolder','close'].includes(act))return toast(tr('Дождись завершения текущей операции'))
  if(preferencesOpen()&&(v||c||act==='sk-category')){
    setPreferences(false)
    if(v===view)return
  }
  if(act?.startsWith('sk-'))return skillAction(act,b)
  if(v)return go(v)
  if(c)return go('catalog',c===cat?'':c)
  if(id)return selectModel(id)
  if(['start','install','benchmark','stop','browse','default','import','chooseEngine','chooseClient','new'].includes(act)&&busy)return toast(tr('Дождись завершения текущей операции'))
  if(['start','install','stop','benchmark','chooseEngine','chooseClient','browse','default','new'].includes(act))$('dialog').close()
  switch(act){
    case 'preferences':return setPreferences(!preferencesOpen())
    case 'prefsBack':return setPreferences(false)
    case 'prefTheme':return updatePrefs({theme:k})
    case 'close':$('dialog').close();return
    case 'reset':return resetFilter()
    case 'dateSort':newest=!newest;return filterRows()
    case 'repos':return repositories()
    case 'repoSearch':return queryRepos()
    case 'repoMore':return queryRepos(true)
    case 'pickRepo':return pickRepo(k)
    case 'checkUpdate':return checkUpdate()
    case 'update':case 'rollback':$('dialog').close();return run(act,k)
    case 'more':return renderMore()
    case 'online':return lookup(!!matchIds)
    case 'find':return lookup()
    case 'fit':fit=!fit;renderNav();filterRows();return
    case 'compare':return compare()
    case 'hardware':return hardware()
    case 'status':return modal(tr('Локальный сервер'),active?`<h3>${esc(active.name)}</h3><p>${esc(engineName(active.engine))} · ${fmt(active.context)}${active.mtp?' · MTP':''}</p><p>${esc(active.api)}</p><p>${tr('Имя модели в API')}<br><code>${esc(active.serverId)}</code></p><p>${tr('После закрытия установщика сервер продолжает работать. Нажми «Стоп», чтобы освободить память.')}</p>${btn('stop','square',tr('Стоп'),'primary')}`:`<p>${tr('Сервер LLM Installer выключен. Выбери модель, движок и клиент, затем нажми «Старт».')}</p>`)
    case 'start':case 'install':case 'stop':case 'benchmark':return run(act)
    case 'abortChat':await call('cancel');return
    case 'cancel':await call('cancel');toast(tr('Отмена после завершения текущего шага'));return
    case 'refresh':case 'rescan':
      if(view==='skills'&&act==='refresh')return refreshSkills(true)
      setState(await call('refresh'));filterRows(false);await selectModel(sel,true)
      if(act==='rescan')return hardware()
      if($('catalog').hidden)otherView()
      resolved.clear();loadProjects()
      return refreshFeeds()
    case 'componentFilter':return applyFilter(k)
    case 'clearComponent':directory[view].q='';$('componentSearch').value='';applyFilter('all');$('componentSearch').focus();return
    case 'searchComponent':return queryProjects()
    case 'moreComponents':return queryProjects(true)
    case 'package':return packageDialog(k)
    case 'savePackage':return savePackage()
    case 'findSetup':return findSetup(k)
    case 'manageSetup':return managedSetup(k,false)
    case 'installManaged':return managedSetup(k,true)
    case 'saveSetup':return saveSetup(Number(k))
    case 'showExisting':{
      const p=directory[view];p.q=state[view].find(s=>s.id===k)?.name||'';$('componentSearch').value=p.q;applyFilter('auto');return
    }
    case 'engineModels':{
      await go('catalog')
      const generation=searchGen
      const ids=await call('engineModels',{key:k})
      if(view!=='catalog'||generation!==searchGen)return
      engineFilter=new Set(ids);profileKey=k;renderNav()
      const title=engineName(k)
      note(title+' · '+tr('Отбор по формату и семейству. Совместимость с ПК проверяется отдельно.'))
      filterRows()
      if(results[0]){
        autoEngine=false;engine=k
        await selectModel(results[0].id)
        if(engine!==k)note(title+' · '+tr('Сборки для этого движка. Запуск выбранного профиля на этом ПК недоступен.'))
      }
      return
    }
    case 'origin':case 'link':return call('source',{url:act==='origin'?detail.model.url:b.dataset.url})
    case 'explore':return call('explore',{model:sel})
    case 'folder':return setPreferences(true,true)
    case 'default':case 'browse':case 'import':{
      const data=await call(act,{caption:tr('Выбрать папку')})
      if(data){
        setState(data)
        if(act==='import'){sel=data.model;await go('local')}
        else{
          if(preferencesOpen())drawPreferences()
          toast(tr('Папка для новых моделей сохранена'))
        }
        filterRows(false)
        await selectModel(sel,act!=='import',false)
      }
      return
    }
    case 'chooseEngine':profileKey='';autoEngine=false;engine=k;if(engine.endsWith('strata')&&ctx<8192)ctx=8192;await selectModel(sel,true);if(view==='engines')otherView();return
    case 'chooseClient':client=k;settings(true);if(view==='clients')otherView();return
    case 'chatMode':client='chat';settings(true);return go('catalog')
    case 'send':return send()
    case 'showImages':return go('chat')
    case 'imageFolder':return call('imageFolder')
    case 'generateImage':return generateImage()
    case 'stopImage':{
      b.disabled=true
      try{await call('stopImage')}finally{b.disabled=false}
      return
    }
    case 'new':return modal(tr('Очистить диалог?'),`<p>${tr('Сохранённые сообщения этой модели будут удалены с компьютера.')}</p>`+btn('clear','trash-2',tr('Очистить'),'primary'))
    case 'clear':if(busy)return;$('dialog').close();await call('clear');return showChat()
    case 'clientInfo':{
      const info=state.clients.find(c=>c.id===client)
      return modal(tr(info.name),`<p>${esc(tr(info.description))}</p><p>${info.installed?tr('Клиент доступен на компьютере.'):tr('При первом старте установщик загрузит клиент.')}</p><p>${tr('В режиме llama.cpp совместимые текстовые модели появятся в клиенте под своими названиями. В память загружается одна модель за раз.')}</p>`)
    }
    case 'context':return modal(tr('Контекст и MTP'),`<p>${tr('Контекст — сколько токенов модель одновременно видит в запросе, истории и ответе. 32K — это 32 768 токенов. Большое окно расходует больше памяти и может замедлить обработку длинных запросов.')}</p><p>${tr('Встроенный чат хранит историю на диске и отправляет последние сообщения, которые помещаются по консервативной оценке длины. Старые сообщения остаются видны. У других клиентов свои правила сжатия истории.')}</p><p>${tr('MTP позволяет модели предложить и проверить несколько токенов за шаг. Выигрыш зависит от задач и железа. Галочка доступна только у сборок с подтверждённой поддержкой.')}</p>`)
    case 'detail':{
      if(!detail)return
      const m=detail.model
      return modal(m.name,`<p>${esc(m.categories.map(c=>tr(c)).join(' · '))}</p><p>${esc(m.description)}</p>${dateDetails(m)}<div class="info">${m.params_b?num(m.params_b,3)+tr('B параметров')+' · ':''}${m.active_b?num(m.active_b,2)+tr('B активных')+' · ':''}${esc(m.quant||tr('Квантование не указано'))} · ${size(m.size)}</div><p>${detail.path?esc(detail.path):tr('Файлы для скачивания')}</p>${m.files.map(f=>`<div class="item"><div class="col"><b>${esc(f.name)}</b><span class="dim">${size(f.size)} · ${f.sha256?'SHA-256 · '+esc(f.sha256.slice(0,12))+'…':tr('Источник не указал SHA-256')}</span></div></div>`).join('')}${m.url?btn('origin','arrow-up-right',tr('Страница модели')):''}${m.url.includes('huggingface.co')?`<p>${tr('Токен для моделей с ограниченным доступом')}</p><input type="password" id="access" placeholder="hf_…" autocomplete="off"><span class="dim">${tr('Используется только для загрузки с Hugging Face и не сохраняется.')}</span>`:''}`)
    }
    case 'result':{
      const s=scores[+k]
      return modal(tr('Результаты теста'),`<h3>${esc(s.name)}</h3><p>${esc(engineName(s.engine))} · ${fmt(s.context)} · ${s.mtp?'MTP':tr('Стандартный режим')}</p><p>${esc(s.cpu)} · ${esc(s.gpu)}</p>`+s.tests.map(t=>item(t.expected?t.correct?'circle-check':'triangle-alert':'gauge',tr(t.name)+' · '+num(t.seconds,2)+' '+tr('с'),t.expected?tr('Ответ')+' — '+t.answer+' · '+tr('ожидается')+' '+t.expected:num(t.tokens)+' '+tr('токенов'),t.rate?'<b>'+num(t.rate,2)+` ${tr('ток/с')}</b>`:'')).join(''))
    }
  }
}
document.addEventListener('click',e=>click(e).catch(warn))
$('toast').onclick=()=>$('toast').hidden=true
$('dialog').addEventListener('click',e=>{if(e.target===$('dialog')&&e.offsetX<0)$('dialog').close()})
$('query').oninput=()=>{cancelQuery(!!engineFilter);filterRows()}
$('scroll').onscroll=()=>{const el=$('scroll');if(el.scrollTop+el.clientHeight>el.scrollHeight-380&&shown<results.length)renderMore()}
document.addEventListener('input',e=>{if(e.target.id==='componentSearch'){directory[view].q=e.target.value;applyFilter(directory[view].filter||'all');return}if(['token','access'].includes(e.target.id)){token=e.target.value;if(e.target.id==='access'&&$('token'))$('token').value=token}})
document.addEventListener('change',async e=>{
  const id=e.target.id,v=e.target.value
  if(id==='engine'){autoEngine=v==='auto';if(!autoEngine)engine=v;profileKey=''}
  else if(id==='client')client=v
  else if(id==='ctx')ctx=Number(v)
  else if(id==='mtp')mtp=e.target.checked
  else if(id==='source'||id==='quant'){if(id==='source')cancelQuery();filterRows();return}
  else return
  if(engine.endsWith('strata')&&ctx<8192)ctx=8192
  await selectModel(sel,true)
})
document.addEventListener('keydown',e=>{
  if($('dialog').open)return
  if((e.ctrlKey||isMac&&e.metaKey)&&e.code==='Comma'){e.preventDefault();return setPreferences(!preferencesOpen())}
  if(preferencesOpen()){if(e.key==='Escape')setPreferences(false);return}
  if((e.ctrlKey||isMac&&e.metaKey)&&e.key.toLowerCase()==='f'){e.preventDefault();if(view==='skills'){$('skillSearch')?.focus();return}if(componentView()){$('componentSearch').focus();return}go('catalog');$('query').focus()}
  if(e.target.id==='componentSearch'&&e.key==='Enter'){e.preventDefault();return queryProjects()}
  if(e.key==='Enter'&&e.target.id==='query')lookup()
  if(e.key==='Enter'&&e.target.id==='input'&&!e.shiftKey&&!e.isComposing){e.preventDefault();send()}
  if(e.key==='Escape'&&e.target.id==='query')resetFilter()
  if(e.target.matches('[data-model]')&&['ArrowDown','ArrowUp'].includes(e.key)){
    e.preventDefault();const row=e.key==='ArrowDown'?e.target.nextElementSibling:e.target.previousElementSibling
    if(row){row.focus();row.click()}
  }
})
async function init(){
  staticLabels()
  $('refresh').innerHTML=ico('refresh-cw');$('reset').innerHTML=ico('x');$('lens').innerHTML=ico('search')
  $('detailBtn').innerHTML=ico('info');document.querySelector('.close').innerHTML=ico('x')
  setState(await call('init'),true)
  $('preferencesBtn').disabled=false
  scores=await call('scores')
  filterRows();await selectModel(sel,false,uiPrefs.autoRefresh)
  if(uiPrefs.autoRefresh)refreshFeeds()
  loadProjects(uiPrefs.autoRefresh)
  setInterval(async()=>{
    if(busy)return
    const info=await call('status')
    if(JSON.stringify(info)!==JSON.stringify(active)){active=info;renderNav();actions();if(view==='chat')showChat()}
  },8000)
}
init()
