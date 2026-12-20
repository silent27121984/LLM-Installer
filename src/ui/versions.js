'use strict'

const projectDates=new Map()
function day(iso){
  if(!/^\d{4}-\d\d-\d\d/.test(iso||''))return ''
  const date=new Date(iso.slice(0,10)+'T00:00:00Z')
  if(!Number.isFinite(date.getTime()))return ''
  if(!projectDates.has(uiLang))projectDates.set(uiLang,new Intl.DateTimeFormat(uiLang,{day:'2-digit',month:'2-digit',year:'numeric',timeZone:'UTC'}))
  return projectDates.get(uiLang).format(date)
}
function dateKey(m){return (m.file_date||m.published||m.modified||'').slice(0,10)}
function dayLabel(m,short=false){
  if(day(m.file_date))return (short?'':tr('Версия файлов')+' · ')+day(m.file_date)
  if(day(m.published))return (short?tr('Реп.')+' ':tr('Репозиторий создан')+' · ')+day(m.published)
  if(day(m.modified))return (short?tr('Изм.')+' ':tr('Репозиторий изменён')+' · ')+day(m.modified)
  return ''
}
function dateLine(m){
  const stamp=dayLabel(m,true)
  return stamp?`<time title="${esc(dayLabel(m))}">${esc(stamp)}</time>`:''
}
function versionPanel(d){
  const m=d.model
  const label=dayLabel(m)
  const button=d.path&&m.source!=='local'?btn('checkUpdate','refresh-cw',tr('Проверить обновление'),'version-link',busy?'disabled':''):''
  return (label?`<div class="stamp">${esc(label)}</div>`:'')+button
}
function dateDetails(m){
  if(m.source==='local')return '<p>'+tr('Файл подключён с диска. Дата публикации и проверка обновлений недоступны.')+'</p>'
  const labels=[[tr('Версия файлов'),day(m.file_date)||tr('Дата не указана')],[tr('Создание репозитория'),day(m.published)],[tr('Изменение репозитория'),day(m.modified)],[tr('Ревизия'),m.revision&&m.revision!=='main'?m.revision.slice(0,14):'']]
  return labels.filter(pair=>pair[1]).map(([k,v])=>`<div class="labeled"><b>${k}</b><span>${esc(v)}</span></div>`).join('')
}
function previousButton(){
  return detail?.previous?btn('rollback','refresh-cw',tr('Вернуть предыдущую версию'),'outline',active?'disabled':''):''
}
async function checkUpdate(){
  if(!detail?.path || busy)return
  const m=detail.model, id=m.id
  modal(tr('Обновление модели'),`<h3>${esc(m.name)}</h3><p id="checking">${tr('Сверяю файлы и контрольные суммы…')}</p>`)
  try{
    const reply=await call('checkUpdate',{model:id,token})
    if(!versionDialog(id))return
    const text=reply.changed?tr('Доступна новая версия'):tr('Установлена актуальная версия')
    const notes=reply.changed?`<p>${tr('Изменено файлов · {0} из {1}. Новая копия будет проверена по SHA-256. Текущая версия останется на диске для возврата.',num(reply.files.length),num(m.files.length))}</p><div class="info">${tr('Размер копии')} · ${size(reply.size)}<br>${tr('Свободно')} · ${size(reply.available)}</div>`:
      `<p>${tr('Все файлы этой сборки совпадают по SHA-256 с опубликованными. Скачивать заново ничего не нужно.')}</p>`
    const publish=reply.date?`<div class="labeled"><b>${tr('Версия в источнике')}</b><span>${day(reply.date)}</span></div>`:''
    modal(text,`<h3>${esc(m.name)}</h3><p>${esc(m.repo)} · ${esc(m.quant||detail.row.ext)}</p>
      <div class="labeled"><b>${tr('На диске')}</b><span>${day(m.file_date)||tr('Дата неизвестна')}</span></div>${publish}
      ${notes}${active&&(reply.changed||detail.previous)?'<p>'+tr('Перед сменой версии нажми «Стоп».')+'</p>':''}
      ${reply.changed?btn('update','download',tr('Обновить')+' · '+size(reply.size),'primary','data-id="'+esc(reply.key)+'" '+(active?'disabled':'')):''}
      ${previousButton()}${btn('pickRepo','box',tr('Другие сборки'),'outline','data-id="'+esc(m.url)+'"')}${btn('origin','arrow-up-right',tr('Страница модели'))}`)
  }catch(e){
    if(versionDialog(id))modal(tr('Обновление модели'),`<h3>${esc(m.name)}</h3><p>${esc(e.message)}</p>${previousButton()}${btn('pickRepo','box',tr('Другие сборки'),'outline','data-id="'+esc(m.url)+'"')}${btn('origin','arrow-up-right',tr('Страница модели'))}`)
  }
}
function versionDialog(id){return $('dialog').open&&$('checking')&&id===sel}
let repoPage=1,repoSerial=0,repoCount=0,repoOptions=null
function repositories(){
  const initial=$('source').value==='github'?'github':'huggingface'
  const q=$('query').value.trim()
  modal(tr('Репозитории моделей'),`<div id="repositoryPicker">
   <div class="repo-filters"><select id="repoHost" aria-label="${tr('Сервис')}">${option('huggingface','Hugging Face',initial)}${option('github','GitHub',initial)}</select>
    <select id="repoFormat" aria-label="${tr('Формат')}">${[['',tr('Все форматы')],['gguf','GGUF'],['safetensors','Safetensors'],['onnx','ONNX'],['basalt','Basalt'],['strata','Strata']].map(([key,title])=>option(key,title,'')).join('')}</select>
    <select id="repoOrder" aria-label="${tr('Сортировка')}"></select></div>
    <div class="repo-find"><input id="repoQuery" autocomplete="off" spellcheck="false" value="${esc(q.startsWith('http')?'':q)}">${btn('repoSearch','search',tr('Найти'))}</div>
    <div class="dim" id="repoHint"></div><div id="repoList"></div><div id="repoNext"></div></div>`)
  repoHost()
  $('repoQuery').focus()
}
function repoHost(){
  const gh=$('repoHost').value==='github'
  $('repoOrder').innerHTML=option('popular',gh?tr('По звёздам'):tr('По загрузкам'),'popular')+(gh?'':option('created',tr('Сначала новые'),''))+option('updated',tr('По обновлению'),'')
  $('repoQuery').placeholder=gh?tr('Название или тема на GitHub'):tr('Название модели или @автор')
  return queryRepos()
}
async function queryRepos(more=false){
  const g=++repoSerial
  if(!more){
    repoPage=1;repoCount=0
    $('repoList').replaceChildren()
    repoOptions={q:$('repoQuery').value.trim(),format:$('repoFormat').value,sort:$('repoOrder').value,source:$('repoHost').value}
  }
  $('repoNext').textContent=tr('Загружаю список…')
  const gh=repoOptions.source==='github'
  $('repoHint').textContent=gh?tr('Проверить наличие весов можно кнопкой «Сборки».'):tr('Открой репозиторий, чтобы увидеть варианты сборки.')
  try{
    const result=await call('repositories',{...repoOptions,page:repoPage})
    if(g!==repoSerial||!$('repoList'))return
    const rows=result.items
    $('repoNext').textContent=''
    if(!rows.length&&!more){$('repoNext').textContent=tr('Ничего не найдено. Измени запрос или формат.');return}
    const root=gh?'https://github.com/':'https://huggingface.co/'
    const body=rows.map(r=>`<div class="repo-row"><div class="col"><button data-do="link" data-url="${esc(root+r.repo)}" title="${tr('Открыть страницу')}"><span class="trunc">${esc(r.repo)}</span>${ico('arrow-up-right')}</button>
      <span class="dim">${tr('Создан')} ${day(r.created)||'—'} · ${tr('Изменён')} ${day(r.modified)||'—'} · ${num(r.count||0)} ${gh?'★':tr('загрузок')}</span></div>
      ${btn('pickRepo',null,tr('Сборки'),'outline','data-id="'+esc(root+r.repo)+'"')}</div>`).join('')
    $('repoList').insertAdjacentHTML('beforeend',body)
    repoCount+=rows.length
    $('repoHint').textContent=tr('Репозиториев в списке')+' · '+num(repoCount)+(gh?' · '+tr('Наличие весов проверяется при открытии'):'')
    repoPage++
    if(result.more)$('repoNext').innerHTML=btn('repoMore','chevron-down',tr('Ещё репозитории'))
    if(more)$('repoList').children[repoCount-rows.length]?.scrollIntoView({block:'start'})
  }catch(e){
    if(g===repoSerial&&$('repoNext'))$('repoNext').innerHTML=esc(e.message)+btn(more?'repoMore':'repoSearch','refresh-cw',tr('Повторить'))
  }
}
async function pickRepo(url){
  $('dialog').close()
  await go('catalog')
  $('query').value=url
  await lookup()
}
document.addEventListener('keydown',e=>{if(e.key==='Enter'&&e.target.id==='repoQuery'){e.preventDefault();queryRepos()}})
document.addEventListener('change',e=>{
  if(e.target.id==='repoHost')repoHost()
  if(['repoOrder','repoFormat'].includes(e.target.id))queryRepos()
})
