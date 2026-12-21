const directory={
  engines:{items:[],q:'',filter:'all',hits:[],page:0,busy:false,serial:0},
  clients:{items:[],q:'',filter:'all',hits:[],page:0,busy:false,serial:0}
}
let loadingDirectory=false,packTarget=null
const componentView=()=>Object.hasOwn(directory,view)
function clientChoices(){
  const choices=[...state.clients].sort((a,b)=>Number(b.id==='chat')-Number(a.id==='chat'))
  return detail?.model.kind==='image'&&!isMac
    ?[...choices,{id:'sd-ui',name:'stable-diffusion.cpp Web UI',installed:true,description:'Локальный интерфейс движка в браузере.',repo:'',kinds:['image']}]
    :choices
}
function clientLimit(c){
  if(c.blocked)return tr(c.blocked)
  if(detail?.model.kind==='image')return c.kinds?.includes('image')?'':tr('Выбери текстовую модель')
  if(detail?.model.kind!=='text')return tr('Выбери текстовую модель')
  if(c.id==='codex'&&!engine.startsWith('llama-'))return tr('Требуется llama.cpp с Responses API')
  return ''
}
function limitFor(c){
  if(view==='clients')return clientLimit(c)
  return tr(detail?.engines.find(e=>e.id===c.id)?.blocked||c.blocked||'')
}
function manualProjects(section){
  const skip=new Set(state[section].filter(c=>c.repo).map(c=>c.repo.toLowerCase()))
  return directory[section].items.filter(p=>!skip.has(p.repo.toLowerCase()))
}
async function loadProjects(onlineAllowed=true){
  if(loadingDirectory)return
  loadingDirectory=true
  await Promise.all(['engines','clients'].map(async section=>{
    for(const online of onlineAllowed?[false,true]:[false]){
      try{
        const data=await call('projects',{section,online})
        Object.assign(directory[section],{items:data.projects,updated:data.updated,sources:data.sources})
        if(view===section&&$('componentList'))showComponents()
      }catch(e){if(view===section)warn(e)}
    }
  }))
  loadingDirectory=false
}
function componentIcon(c){
  if(c.id==='basalt')return 'layers-3'
  if(c.id.startsWith('inferssd'))return 'hard-drive'
  if(c.id.startsWith('qw-')||c.id==='qwencode')return 'qwen'
  if(c.id.startsWith('kobold'))return 'box'
  if(c.id.endsWith('-cpu'))return 'cpu'
  if(c.id.startsWith('sd-'))return 'image'
  if(c.id.endsWith('-cuda'))return 'nvidia'
  if(c.id==='whisper')return 'audio-lines'
  return ({deepseek:'deepseek',codex:'openai',chat:'message-square',api:'plug',opencode:'code-xml',freehand:'microsoft'})[c.id]||(view==='clients'?'terminal':'layers')
}
function components(){
  const p=directory[view],eng=view==='engines'
  if($('componentList')?.dataset.section!==view||$('componentList')?.lang!==uiLang){
    $('other').innerHTML=`<div id="componentBar">
      <div class="search">${ico('search')}<input id="componentSearch" placeholder="${eng?tr('Движок, технология или автор'):tr('Клиент, агент или автор')}" autocomplete="off" spellcheck="false" value="${esc(p.q)}">
      <button data-do="clearComponent" id="clearComponent" title="${tr('Очистить')}">${ico('x')}</button>
      <button data-do="searchComponent" title="${tr('Поиск репозиториев на GitHub')}">${ico('github')} GitHub</button></div>
      <div id="componentFilters"></div>
      <div id="componentHelp" class="dim"></div>
    </div><div id="componentList" lang="${uiLang}" data-section="${view}"></div>`
  }
  showComponents()
}
function showComponents(){
  if(!componentView()||!$('componentList'))return
  const p=directory[view],eng=view==='engines',manual=manualProjects(view)
  const list=eng?state[view]:clientChoices()
  $('count').hidden=false
  $('count').textContent=num(list.length+manual.length)
  $('count').title=tr('Профили и другие проекты из каталогов GitHub')
  const can=list.filter(c=>!limitFor(c))
  const tabs=[['all',tr('Все')],['auto',tr('С запуском'),list.length],['ready',tr('Подходят'),can.length],['manual',tr('Вручную'),manual.length]]
  $('componentFilters').innerHTML=tabs.map(([id,text,n])=>`<button data-do="componentFilter" data-id="${id}" class="${p.filter===id?'active':''}">${text}${n!=null?'<small>'+num(n)+'</small>':''}</button>`).join('')
  $('componentHelp').textContent=p.busy?tr('Поиск репозиториев на GitHub…'):p.page?tr('Результаты GitHub. Проверь назначение проекта и его требования перед установкой.'):
    (p.filter==='manual'?tr('Подключение к модели настраивается вручную.'):p.filter==='ready'?tr('Доступны для выбранной модели и этого компьютера.'):tr('Скачать пакет Windows x64 можно и для другого ПК. Ограничения относятся к запуску здесь.'))+
    (p.sources&&p.updated<p.sources?' '+tr('Часть списка взята из кэша.'):'')
  $('clearComponent').hidden=!p.q&&!p.page
  const words=p.q.toLowerCase().trim().split(/\s+/).filter(Boolean)
  const match=c=>{const s=[c.name,c.repo,c.description,c.id,c.origin,tr(c.name),tr(c.description||'')].join(' ').toLowerCase();return words.every(w=>s.includes(w))}
  const cards=(p.filter==='ready'?can:p.filter==='manual'||p.page?[]:list).filter(match)
  const repos=(p.page?p.hits:p.filter==='all'||p.filter==='manual'?manual.filter(match):[])
  const el=$('componentList')
  const group=eng?tr('Движки с настройкой'):tr('Клиенты с настройкой')
  let body=''
  if(cards.length){
    body+=`<div class="groupTitle">${group} <small>${cards.length}</small></div>`
    body+=cards.map(c=>{
      const restriction=limitFor(c),checked=!restriction&&(eng?engine:client)===c.id
      const action=eng?'chooseEngine':'chooseClient'
      const packaged=c.repo&&c.id!=='freehand'
      const attrs=`data-id="${esc(c.id)}"`
      const right=`<div class="componentButtons">${packaged?btn('package','download','','icon',attrs+' title="'+esc(tr('Скачать дистрибутивы Windows x64'))+'" aria-label="'+esc(tr('Скачать {0}',c.name))+'"'):''}
        ${restriction?'':btn(action,checked?'check':null,checked?tr('Выбран'):tr('Выбрать'),checked?'outline selected':'outline',attrs)}
      </div>`
      const message=restriction?`<span class="restriction">${ico('info')}${esc(restriction)}</span>`:''
      const source=c.repo?btn('link','github',c.repo,'smalllink','data-url="https://github.com/'+esc(c.repo)+'"'):''
      const status=c.installed?'<span class="installed">'+ico('check')+tr('Установлен')+'</span>':restriction?'':tr('При старте')
      const models=eng?btn('engineModels','box',c.id==='basalt'?tr('Модели Basalt'):tr('Модели'),'smalllink',attrs+' title="'+esc(tr('Показать сборки для {0}',c.name))+'"'):''
      return item(componentIcon(c),tr(c.name),tr(c.description),right,`${message}<div class="componentMeta">${source}${models}${status}</div>`)
    }).join('')
  }
  if(repos.length){
    body+=`<div class="groupTitle">${p.page?tr('Поиск на GitHub'):tr('Другие проекты')} <small>${repos.length}</small></div>`
    if(!p.page&&cards.length)body+='<div class="dim">'+tr('Подключение к модели настраивается вручную.')+'</div>'
    body+=repos.map(c=>{
      const link='https://github.com/'+c.repo
      const info=`<div class="componentMeta">${btn('link','github',c.repo,'smalllink','data-url="'+esc(link)+'"')}<span>${esc(c.origin)}${c.stars!=null?' · '+num(c.stars)+' ★':''}</span></div>`
      const existing=list.find(x=>x.repo?.toLowerCase()===c.repo.toLowerCase())
      const releases=btn('link','arrow-up-right',tr('Релизы'),'smalllink','data-url="'+esc(link)+'/releases"')
      const managed=!c.archived&&state.managed?.[c.repo.toLowerCase()]
      const attrs='data-id="'+esc(c.repo)+'"'
      const find=c.archived?'':btn('findSetup','download',tr('Найти установщик'),managed?'smalllink':'outline',attrs)
      const right=existing?btn('showExisting','check',tr('В каталоге'),'outline','data-id="'+esc(existing.id)+'"'):managed?btn('manageSetup','download',tr('Установить')+' · '+packageManager(),'outline',attrs):find
      return item('github',c.name,(c.archived?tr('В архиве')+' · ':'')+(c.description||c.repo),right,info+(existing?'':'<div class="componentMeta">'+(managed?find:'')+releases+'</div>'))
    }).join('')
    if(p.page&&repos.length%30===0)body+=btn('moreComponents','chevron-down',tr('Ещё на GitHub'))
  }
  if(!repos.length&&!cards.length)body=empty('search',tr('Совпадений пока нет'),tr('Попробуй другой запрос, выбери «Все» или найди репозиторий на GitHub.'))+btn('searchComponent','github',tr('Поиск на GitHub'))
  el.innerHTML=body
}
function applyFilter(id){
  const p=directory[view];p.filter=id;p.page=0;p.busy=false;p.serial++
  showComponents();$('other').scrollTop=0
}
async function queryProjects(next=false){
  const section=view,p=directory[section],serial=++p.serial
  p.busy=true;showComponents();spin(1)
  try{
    const hits=await call('projectSearch',{section,q:p.q,page:next?p.page+1:1})
    if(serial!==p.serial)return
    if(next&&!hits.length)return toast(tr('Больше совпадений нет'))
    p.page=next?p.page+1:1
    p.hits=next?[...p.hits,...hits]:hits
    p.filter=''
    if(view===section&&!next)$('other').scrollTop=0
  }catch(e){warn(e)}
  finally{spin(-1);if(serial===p.serial){p.busy=false;if(view===section)showComponents()}}
}
const packageManager=()=>isMac?'Homebrew':'WinGet'
async function managedSetup(repo,confirm){
  if(busy)return toast(tr('Дождись завершения текущей операции'))
  const id=state.managed?.[repo.toLowerCase()]
  if(!id)return
  const label=packageManager()+' · '+id
  const help=tr('Подключение к модели настраивается вручную.')
  if(!confirm)return modal(repo,`<div class="info">${esc(label)}</div><p>${tr('Менеджер пакетов установит приложение и его зависимости. Система может запросить подтверждение.')} ${help}</p>${btn('installManaged','download',tr('Установить'),'primary','data-id="'+esc(repo)+'"')}`)
  $('dialog').close()
  busy='managed';settings(true)
  $('action').innerHTML=`<span class="trunc">${esc(label)}</span><progress></progress>`
  const fallback=btn('findSetup','download',tr('Найти установщик'),'outline','data-id="'+esc(repo)+'"')
  try{
    const result=await call('installManaged',{repo})
    if(result.ok)modal(tr('Установлен'),`<div class="info">${esc(label)}</div><p>${help}</p>`)
    else modal(tr('Установка не удалась'),`<p>${esc(label)} · ${esc(result.code)}</p>${fallback}`)
  }catch(e){modal(tr('Установка не удалась'),`<p>${esc(e.message)}</p>${fallback}`)}
  finally{busy='';settings(true);actions()}
}
let setupTarget=null
async function findSetup(repo){
  if(busy)return toast(tr('Дождись завершения текущей операции'))
  const link=btn('link','arrow-up-right',tr('Релизы'),'outline','data-url="https://github.com/'+esc(repo)+'/releases"')
  const platform=isMac?'macOS · '+(appleSilicon?'Apple Silicon':'Intel'):'Windows x64'
  setupTarget=null
  modal(repo,`<p id="setupLoading">${platform} · ${tr('Проверяю параметры…')}</p>${link}`)
  const marker=$('setupLoading')
  try{
    const {tag,files}=await call('releasePackages',{repo})
    if(!$('dialog').open||!marker.isConnected)return
    setupTarget={repo,tag,files}
    const desc=files.length?tr('Проверь автора. Установщик сверит SHA-256 с GitHub и откроет папку. Запусти файл вручную.'):tr('В последнем релизе нет подходящего пакета с SHA-256. Проверь другие релизы.')
    const items=files.map((f,i)=>`<div class="item"><div class="col"><b>${esc(f.name)}</b><span class="dim">${size(f.size)} · SHA-256</span><code>${esc(f.sha256)}</code></div>${btn('saveSetup','download',tr('Скачать'),'primary','data-id="'+i+'"')}</div>`).join('')
    modal(repo,`<div class="info">${platform} · ${esc(tag)}</div><p>${desc}</p>${items}${link}`)
  }catch(e){if($('dialog').open&&marker.isConnected)modal(repo,`<p>${esc(e.message)}</p>${link}`)}
}
async function saveSetup(index){
  const f=setupTarget?.files[index]
  if(!f||busy)return
  const {tag,repo}=setupTarget
  setupTarget=null
  $('dialog').close()
  busy='export';settings(true);showProgress({progress:tr('Подготовка…')})
  try{
    const saved=await call('saveRelease',{repo,tag,name:f.name,sha256:f.sha256})
    if(saved)modal(tr('Файлы проверены'),`<p>${esc(repo)} · ${esc(tag)}</p><div class="info">${esc(saved.path)}</div>`)
  }catch(e){warn(e)}
  finally{busy='';settings(true);actions()}
}
async function packageDialog(id){
  const section=view,c=state[section].find(s=>s.id===id)
  const files=await call('packages',{section,key:id})
  if(!files.length)return
  packTarget={section,key:id}
  const items=files.map(f=>`<div class="item"><div class="col"><b>${esc(f.name)}</b><span class="dim">${size(f.size)} · SHA-256</span><code>${esc(f.sha256)}</code></div></div>`).join('')
  const desc=id==='basalt'?tr('В комплекте Basalt и uv. При первом запуске нужны интернет для Python, NVIDIA Blackwell (sm_120), драйвер R580+ и cuBLAS 13.'):tr('Это дистрибутив для Windows x64. Веса модели загружаются отдельно.')
  modal(tr('Скачать {0}',c.name),`<div class="info">${desc}</div>${items}<p>${tr('Выбери любую папку или съёмный диск. Программа проверит SHA-256 и сохранит исходные файлы без запуска.')}</p>${btn('savePackage','download',tr('Выбрать папку')+' · '+size(files.reduce((n,x)=>n+x.size,0)),'primary')}`)
}
async function savePackage(){
  if(!packTarget||busy)return toast(tr('Дождись завершения текущей операции'))
  const target=packTarget
  $('dialog').close()
  busy='export';settings(true);showProgress({progress:tr('Выбор папки…')})
  try{
    const saved=await call('export',target)
    if(saved)modal(tr('Файлы проверены'),`<p>${tr('Дистрибутивы и список контрольных сумм сохранены в папке')}</p><div class="info">${esc(saved.path)}</div>`)
  }catch(e){warn(e)}
  finally{busy='';settings(true);actions()}
}
