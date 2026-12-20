'use strict'
const skillState={items:new Map(),links:[],id:'',cat:'',q:'',filter:'all',order:'popular',page:{github:0,claw:0},more:{github:true,claw:true},matches:null,searchPage:0,searchMore:false,online:false,serial:0,limit:48,results:[],status:'',ready:false,model:'',client:'',chat:{},fetching:new Set(),checked:new Set(),review:null}
const skillTopics=[
  ['Веб и дизайн','layout-grid',/frontend|front-end|web-design|react|vue-|html|figma|design-system|brand-|ui-|ux-|css|tailwind|interface|theme-factory|expo-|web-artifact|typography|mobile-app|swiftui|ios-|design-mobile/],
  ['Тесты и отладка','list-checks',/test|diagnos|debug|playwright|review|verify|verificati|triage|fix-ci|tdd|sentry|troubleshoot/],
  ['Документы','file-plus-2',/pdf|xlsx|excel|ppt-|pptx|slides|presentation|word-doc|docx|spreadsheet|powerpoint|markdown|doc-coauthor|docs?-writ|word-processing|document/],
  ['Изображения','image',/image|photo|illustrat|canvas|png|draw-|art-|algorithmic-art|logo|icons|nano-banana|screenshot|midjourney/],
  ['Видео и аудио','audio-lines',/audio|video|music|transcrib|whisper|tts|speech|voice|hyperframes|remotion|subtitle|caption|animation|gif-|ffmpeg/],
  ['Данные и БД','database',/data-|dataset|analytic|postgre|supabase|prisma|sql|database|kusto|jupyter|bigquery|csv|visualiz|mongodb/],
  ['Поиск и наука','globe',/research|web-search|search-engine|tavily|search-exa|arxiv|paper|science|web-scrap|news-|summariz|ddg-|brave-search|literature/],
  ['Безопасность','shield-check',/security|audit|vulnerab|secur|threat|safety|compliance|guardrail|skill-vet|1password|skillscan|authentication|oauth|secrets/],
  ['Инфраструктура','monitor',/azure|kubernet|cloudflare|docker|deploy|devops|appinsights|serverless|firebase|cloud-|worker|nginx|aws-|k8s|linux|terraform|infrastructure|ci-cd|hosting/],
  ['Программирование','code-xml',/cod(e|ing)|implement|architecture|refactor|git|^gh-|program|rust|python|java|cpp|backend|golang|dotnet|development|prototype|domain-model|scaffold|api-|typescript|cli-|software|aspnet/],
  ['Модели и ИИ','boxes',/huggingface|^hf-|llm|inference|training|trainer|model-|gemini|embedding|transformer|gradio|agent-sdk|claude-api|fine-tun|gpt|openai|foundry/],
  ['Автоматизация','zap',/automati|browser|agent-browser|agentic|workflow|mcp|n8n|scrape|webhook|skill-creator|find-skills|skill-installer|superpower|writing-skills|using-skills/],
  ['Маркетинг','chart-column',/seo|marketing|competitor|launch-|copywriting|social-|prospect|funnel|advert|lead-gen|landing-page|content-|conversion|outreach|pricing|paid-|growth/],
  ['Коммуникации','messages-square',/gmail|mail|chat|slack|discord|telegram|reddit|twitter|feishu|lark-|imessage|wechat|outlook|internal-comms/],
  ['Работа и заметки','list-checks',/plan|grill|handoff|writing|brainstorm|productiv|notion|calendar|trello|obsidian|goal|triage|retro|ticket|meeting|memory|tasks|linear|teach|spec|self-improving|knowledge|todo|explain|notes|organize|roadmap/],
  ['Бизнес и финансы','chart-column',/money|financ|stripe|invoice|stock-|invest|business|payment|sales|crypto|accounting/],
  ['Другие','box',/.*/]
]
const skillRu={
  'find-skills':'Подбирает скиллы под задачу и объясняет, как их подключить.',
  'agent-browser':'Управляет браузером для навигации по сайтам, заполнения форм и проверки страниц.',
  'frontend-design':'Помогает спроектировать интерфейс, выбрать типографику и написать код веб-страницы.',
  'grill-me':'Задаёт уточняющие вопросы по плану и выявляет решения, которые ещё предстоит принять.',
  'grill-with-docs':'Сверяет план с документацией проекта и помогает зафиксировать принятые решения.',
  'improve-codebase-architecture':'Ищет места, где можно упростить код и разделить ответственность модулей.',
  'tdd':'Ведёт разработку через тесты. Сначала проверка поведения, затем реализация и рефакторинг.',
  'grilling':'Помогает проработать идею в диалоге и уточнить требования перед началом работы.',
  'handoff':'Готовит краткую передачу контекста и следующего шага для новой сессии.',
  'setup-matt-pocock-skills':'Помогает настроить набор скиллов Matt Pocock для текущего проекта.',
  'prototype':'Помогает собрать прототип и проверить ключевые решения до основной разработки.',
  'triage':'Разбирает входящие задачи, определяет приоритет и уточняет следующий шаг.',
  'domain-modeling':'Описывает предметную область, связи между сущностями и термины проекта.',
  'remotion-best-practices':'Помогает создавать видео и анимацию в React с помощью Remotion.',
  'codebase-design':'Помогает проектировать модули, понятные интерфейсы и структуру кода.',
  'teach':'Разбирает тему по шагам и проверяет понимание на примерах.',
  'diagnosing-bugs':'Помогает воспроизвести ошибку, проверить гипотезы и найти причину сбоя.',
  'code-review':'Проверяет изменения кода, ищет ошибки и пропущенные сценарии тестирования.',
  'vercel-react-best-practices':'Помогает ускорить приложения React и Next.js и уменьшить размер клиентского кода.',
  'web-design-guidelines':'Проверяет интерфейс на доступность, читаемость и удобство работы.',
  'implement':'Помогает реализовать запланированные изменения и проверить результат.',
  'to-spec':'Превращает обсуждение в спецификацию с требованиями и критериями готовности.',
  'to-tickets':'Делит план на задачи с отдельными критериями проверки.',
  'systematic-debugging':'Помогает последовательно проверить причины ошибки до внесения исправления.',
  'brainstorming':'Уточняет цель, сравнивает варианты и помогает согласовать план.',
  'pdf':'Помогает читать, собирать и обрабатывать PDF, извлекать таблицы и текст.',
  'docx':'Создание, редактирование и проверка документов Word.',
  'pptx':'Помогает создавать и редактировать презентации PowerPoint.',
  'xlsx':'Работает с электронными таблицами, формулами и форматированием ячеек.',
  'skill-creator':'Помогает создать новый скилл, уточнить инструкции и проверить работу на примерах.',
  'webapp-testing':'Проверяет веб-приложения в браузере с помощью Playwright.',
  'canvas-design':'Помогает создавать статичные графические композиции и плакаты.',
  'mcp-builder':'Помогает создать MCP-сервер для подключения инструментов к агентам.',
  'self-improving-agent':'Сохраняет разбор ошибок, исправлений и полезных решений для будущих задач.',
  'skill-vetter':'Помогает проверить сторонний скилл перед установкой и оценить запрашиваемые права.',
  'github':'Помогает работать с задачами, проверками и запросами на слияние через GitHub CLI.',
  'weather':'Получает прогноз погоды и текущие условия по названию места.',
  'writing-plans':'Готовит пошаговый план реализации по требованиям задачи.',
  'nano-pdf':'Помогает редактировать PDF с помощью текстовых запросов.',
  'obsidian':'Помогает искать и редактировать заметки в хранилище Obsidian.'
}
function skillMerge(items){
  for(const s of items){
    const find=x=>skillTopics.findIndex(([_,i,re])=>re.test(x.toLowerCase()))
    let ix=find(s.name)
    if(ix===skillTopics.length-1)ix=find(s.repo+' '+s.description.slice(0,200))
    s.topic=skillTopics[ix][0];s.icon=skillTopics[ix][1]
    s.author=s.owner?'@'+s.owner:s.repo
    s.search=[s.name,s.author,s.topic,s.description].join(' ').toLowerCase()
    s.locale=''
    skillState.items.set(s.id,s)
  }
}
function skSummary(s){
  if(s.locale===uiLang)return s.summary
  s.locale=uiLang
  s.summary=(uiLang==='ru'&&skillRu[s.name])||s.description||tr(skillState.checked.has(s.id)?'Подробности доступны в предпросмотре SKILL.md.':'Открой карточку, чтобы получить описание из SKILL.md')
  s.localized=[tr(s.topic),s.summary].join(' ').toLowerCase()
  return s.summary
}
function skillNav(){
  const p=skillState,counts={}
  for(const s of p.items.values())counts[s.topic]=(counts[s.topic]||0)+1
  const rows=[['Все категории',p.items.size],...skillTopics.map(([k])=>[k,counts[k]||0]).filter(v=>v[1])]
  $('cats').innerHTML=rows.map(([k,n],i)=>`<button data-do="sk-category" class="${(i?p.cat===k:!p.cat)?'on':''}" title="${esc(tr(k))}" data-id="${i?k:''}">${esc(tr(k))}<small>${num(n)}</small></button>`).join('')
  $('count').textContent=num(p.results.length)
}
function skillView(){
  const p=skillState
  if(!$('skillSearch')||p.locale!==uiLang){
    if(p.locale!==uiLang)p.status=''
    p.locale=uiLang
    $('other').innerHTML=`<div id="skBar">
      <div class="search">${ico('search')}<input id="skillSearch" placeholder="${esc(tr('Название, задача или ссылка на GitHub'))}" spellcheck="false" autocomplete="off" value="${esc(p.q)}">
      <button id="skClear" data-do="sk-clear" title="${esc(tr('Сбросить поиск'))}">${ico('x')}</button>
      <button data-do="sk-search" title="${esc(tr('Найти в сетевых каталогах'))}">${ico('globe')} ${esc(tr('Поиск'))}</button></div>
      <div class="skTabs"><div id="skFilter"></div>
        <select id="skillOrder" aria-label="${esc(tr('Сортировка скиллов'))}">${[['popular','Рекомендуемые'],['stars','По звёздам'],['downloads','По скачиваниям'],['installs','По установкам'],['name','По названию']].map(([k,v])=>option(k,tr(v),p.order)).join('')}</select>
      </div>
      <div id="skNotice" class="dim"></div>
    </div><div id="skillList"></div><div id="skMore"></div>`
  }
  renderSkills()
  if(!p.ready&&!p.online)refreshSkills()
  else if(p.ready&&!p.online&&!p.paused)skBackground()
}
async function refreshSkills(fresh=false){
  const p=skillState
  if(p.online)return
  if(p.background){p.paused=true;p.generation=(p.generation||0)+1;p.background=false}
  p.online=true;spin(1);p.status=tr('Обновляю каталоги…')
  try{
    const init=await call('skillInit')
    skillMerge(init.items);p.links=init.bindings;p.ready=true;renderSkills(false)
    if(fresh){p.page={github:0,claw:0};p.more={github:true,claw:true}}
    const notes=[]
    await Promise.all(['github','claw'].map(async source=>{
      try{
        const data=await call('skillFeed',{source,page:0,fresh})
        skillMerge(data.items);p.more[source]=data.more;p.page[source]=1
        if(data.offline)notes.push((source==='github'?'GitHub':'ClawHub')+' · '+tr('из кэша'))
      }catch(e){notes.push((source==='github'?'GitHub':'ClawHub')+' · '+e.message)}
    }))
    p.status=notes.join(' · ')
  }catch(e){p.status=e.message}
  finally{p.online=false;spin(-1);renderSkills(false)}
  if(p.ready&&p.page.github){p.paused=false;skBackground(fresh)}
}
async function skBackground(fresh=false){
  const p=skillState
  if(p.background||p.paused||!p.page.github||!p.more.github)return
  const serial=p.generation=(p.generation||0)+1
  p.background=true
  let cached=false
  try{
    while(view==='skills'&&serial===p.generation&&p.more.github&&!p.paused){
      const step=p.page.github
      await new Promise(r=>setTimeout(r,cached?25:step<3?350:900))
      if(view!=='skills'||serial!==p.generation||p.paused)break
      const data=await call('skillFeed',{source:'github',page:step,fresh})
      if(serial!==p.generation)break
      cached=data.cached
      skillMerge(data.items);p.page.github=step+1;p.more.github=data.more
      if(view==='skills'){
        if(!p.matches&&p.filter!=='active'&&p.filter!=='claw'&&$('other').scrollTop<10&&step%(cached?10:4)===0)renderSkills(false,true)
        else {skillNav();skTabs()}
      }
      if(step>500)break
    }
  }catch(e){p.status=tr('Загрузка приостановлена')+'. '+e.message;p.paused=true}
  finally{if(serial===p.generation){p.background=false;if(view==='skills')renderSkills(false,true)}}
}
function skTabs(){
  const p=skillState
  $('skFilter').innerHTML=[['all',tr('Все')],['github','GitHub'],['claw','ClawHub'],['active',tr('Подключены')]].map(([k,v])=>`<button class="${p.filter===k?'on':''}" data-do="sk-tab" data-id="${k}">${esc(v)}${k==='active'?' '+new Set(p.links.map(b=>b.skill.id)).size:''}</button>`).join('')
  $('skClear').hidden=!p.q&&!p.matches&&!p.cat
  const show=p.background||p.paused&&p.more.github
  $('skNotice').innerHTML=`<span>${esc(p.status||(!show?'':p.paused?tr('Загрузка приостановлена'):tr('Загружаю каталог GitHub')+' · '+num(p.items.size)))}</span>${show?btn('sk-pause',null,p.paused?tr('Продолжить'):tr('Пауза'),''):''}`
  $('skNotice').hidden=!p.status&&!show
}
function renderSkills(reset=true,keepPanel=false){
  if(view!=='skills'||!$('skFilter'))return
  const p=skillState
  const words=p.q.toLowerCase().trim().split(/\s+/).filter(Boolean)
  const enabled=new Set(p.links.map(b=>b.skill.id))
  const rows=[...p.items.values()].filter(s=>{
    if(p.filter==='github'&&s.owner||p.filter==='claw'&&!s.owner||p.filter==='active'&&!enabled.has(s.id)||p.cat&&p.cat!==s.topic)return false
    if(!p.matches&&words.length)skSummary(s)
    return p.matches?p.matches.has(s.id):words.every(w=>s.search.includes(w)||s.localized.includes(w))
  })
  const value=s=>p.order==='popular'?(s.description||uiLang==='ru'&&skillRu[s.name]?1e10:0)+(s.installs||s.downloads||0):s[p.order]??-1
  rows.sort((a,b)=>p.order==='name'?a.name.localeCompare(b.name):value(b)-value(a)||a.name.localeCompare(b.name))
  p.results=rows
  if(reset){p.limit=42;$('other').scrollTop=0}
  if(!rows.some(s=>s.id===p.id)){p.id=rows[0]?.id||'';keepPanel=false}
  skillNav();skTabs();skList();if(!keepPanel||!$('skClient'))skillPanel()
}
function skList(){
  const p=skillState
  const active=new Set(p.links.map(b=>b.skill.id))
  $('skillList').innerHTML=p.results.slice(0,p.limit).map(s=>`<button class="skRow ${s.id===p.id?'chosen':''}" data-do="sk-select" data-id="${esc(s.id)}" aria-pressed="${s.id===p.id}">
    <span class="mark">${ico(s.icon)}</span><span class="skBody">
    <span class="skName"><b class="trunc">${esc(s.name)}</b>${active.has(s.id)?ico('circle-check'):''}<span class="skTopic trunc">${esc(tr(s.topic))}</span></span>
    <span class="skDesc">${esc(skSummary(s))}</span>
    <span class="skMeta"><span class="skFrom">${ico(s.owner?'box':'github')}<span class="trunc">${esc(s.author)}</span></span>
    <span title="${esc(s.owner?tr('Звёзды скилла в ClawHub'):tr('Звёзды репозитория GitHub'))}">★ ${metric(s.stars)}</span>
    <span title="${esc(tr('Установки по данным {0}',s.owner?'ClawHub':'skills.sh'))}">${ico('package')} ${metric(s.installs)}</span>
    <span title="${esc(s.owner?tr('Скачивания скилла в ClawHub'):tr('Скачивания одноимённого архива последнего релиза GitHub'))}">${ico('download')} ${metric(s.downloads)}</span>
    </span></span></button>`).join('')
  let extra=p.results.length>p.limit?btn('sk-more','chevron-down',tr('Показать ещё')):''
  if(!p.results.length)extra=empty('search',p.online?tr('Загружаю список…'):p.filter==='active'?tr('Нет подключённых скиллов'):tr('Нет совпадений'),tr('Измени категорию или запусти поиск по GitHub.'))
  if(p.matches){
    if(p.searchMore)extra+=btn('sk-next','globe',tr('Ещё из поиска'))
    extra+=btn('sk-clear','arrow-left',tr('К каталогу'))
  }else if(!p.online&&p.filter!=='active'){
    if(p.q.trim())extra+=btn('sk-search','globe',tr('Найти в сети'))
    else for(const [key,name] of [['github','GitHub'],['claw','ClawHub']])if(p.more[key]&&!(key==='github'&&p.background)&&[key,'all'].includes(p.filter))extra+=btn('sk-feed','cloud-download',tr('Ещё из {0}',name),'outline','data-id="'+key+'"')
  }
  $('skMore').innerHTML=extra
}
function metric(n){return n==null?'—':num(n)}
function skillTargets(s){
  const p=skillState,tools=['Веб и дизайн','Тесты и отладка','Программирование','Инфраструктура','Безопасность','Автоматизация'].includes(s.topic)
  const score=m=>(m.installed?100:0)+(m.id===sel?10:0)+(m.id===active?.id?5:0)+(tools&&m.categories.includes('Программирование')?24:0)+(m.categories.includes('Инструменты')?4:0)+(['good','estimate'].includes(m.fit)?7:0)
  const text=[...models.values()].filter(m=>m.kind==='text'&&(m.installed||m.id===sel))
  text.sort((a,b)=>score(b)-score(a))
  const chosen=text.find(m=>m.id===p.model)||text[0]
  const target=p.client||state.clients.find(c=>c.id===client&&!c.blocked)?.id||'chat'
  return {chosen,target,text}
}
function skTitle(m){return nameOf(m)+(m.quant?' · '+m.quant:'')+(m.installed?'':' · '+tr('требуется загрузка'))}
const skHelp={
  all:'Привязать к этой модели во всех 10 клиентах, встроенном чате и API. Пакет добавляется в библиотеку. В FreeHand агент может выполнять команды без подтверждения.',
  chat:'Выбери скилл над перепиской. Встроенный чат читает текст инструкции, запуск скриптов недоступен.',
  opencode:'При старте откроется профиль Code. Скилл доступен агенту по имени и описанию. Можно попросить явно применить его.',
  pi:'Pi загрузит пакет при старте. Введи /skill:имя или опиши задачу.',
  codex:'Запусти Codex CLI через llama.cpp. Введи $ и имя скилла в рабочей папке профиля.',
  deepseek:'DeepSeek Harness получит отдельную папку скиллов при запуске. Перезапусти уже открытый клиент.',
  freehand:'Текст скиллов добавляется к запросам. FreeHand в WSL может выполнять команды без подтверждения.',
  aichat:'AIChat получает текст подключённых скиллов как роль при запуске.',
  api:'Покажу готовое системное сообщение в JSON. Включи его в messages своего API-клиента.',
  goose:'Goose найдёт скилл в папке проекта при следующем запуске с этой моделью.',
  crush:'Crush найдёт пакет по пути в настройках профиля. При запуске открой задачу и укажи имя скилла.',
  qwencode:'Qwen Code ищет скиллы в проекте. Открой новую сессию из установщика.',
  kilo:'Путь к скиллу добавляется в профиль Kilo при запуске выбранной модели.'
}
function skUrl(s){return s.owner?'https://clawhub.ai/'+s.owner+'/skills/'+s.name:'https://github.com/'+s.repo+(s.path?'/tree/HEAD/'+s.path.split('/').map(encodeURIComponent).join('/'):'')}
function skillPanel(){
  if(view!=='skills')return
  const p=skillState,s=p.items.get(p.id),panel=$('skillPanel')
  const head=`<div class="panel-top">${esc(tr('Подключение скилла'))}${btn('sk-info','circle-help','','icon','title="'+esc(tr('Как работают скиллы'))+'"')}</div>`
  if(!s){panel.innerHTML=head+empty('zap',tr('Выбери скилл'),tr('Здесь появятся описание, модель и клиент.'));return}
  const {chosen,target,text}=skillTargets(s),id=chosen?.id
  const links=p.links.filter(b=>b.skill.id===s.id)
  const whole=target==='all'
  const linked=whole?state.clients.every(c=>links.some(b=>b.model===id&&b.client===c.id)):links.find(b=>b.model===id&&b.client===target)
  const available=whole||state.clients.find(c=>c.id===target&&!c.blocked)
  const name=whole?tr('Все клиенты'):tr(state.clients.find(c=>c.id===target)?.name||target)
  const tag=s.owner?'ClawHub':'GitHub'
  const metrics=[['★',s.stars,s.owner?'Звёзды':'Звёзды реп.'],['package',s.installs,'Установки'],['download',s.downloads,'Скачивания']]
  const actions=linked&&whole?btn('sk-off','x',tr('Отключить у всех'),'outline'):linked?btn('sk-go',target==='api'?'code-xml':'arrow-right',target==='api'?tr('Показать JSON'):tr('К запуску модели'),'primary')+`<div class="actions">${btn('sk-folder','folder',tr('Файлы'))+btn('sk-off','x',tr('Отключить'))}</div>`:
    btn('sk-review','download',tr('Просмотреть и подключить'),'primary',!chosen||!available||p.review==='loading'?'disabled':'')
  panel.innerHTML=head+`<div class="skInfo">
    <div class="summary"><span class="skType">${ico(s.icon)}${esc(tr(s.topic))}</span><h2>${esc(s.name)}</h2>
    <button data-do="link" data-url="${esc(skUrl(s))}">${ico('arrow-up-right')}<span class="trunc">${tag} · ${esc(s.author)}</span></button>
    <p class="skText">${esc(skSummary(s))}</p>
    ${uiLang==='ru'&&skillRu[s.name]&&s.description?`<details class="skOriginal"><summary>${esc(tr('Описание автора'))}</summary><p class="skText">${esc(s.description)}</p></details>`:''}
    <div class="skStats">${metrics.map(([i,n,k])=>`<div><b>${metric(n)}</b><small>${i==='★'?i:ico(i)} ${esc(tr(k))}</small></div>`).join('')}</div>
    <button class="skNote" data-do="sk-info">${ico('info')}${s.owner?'ClawHub':'GitHub / skills.sh'} · ${esc(tr('прочерк, если нет данных'))}</button></div>
    <div class="fields">
    ${fields(tr('Модель'),`<select aria-label="${esc(tr('Модель для скилла'))}" id="skModel">${option('',tr('Автовыбор'),p.model)}${text.map(m=>option(m.id,skTitle(m),p.model)).join('')}</select>`,btn('sk-catalog',null,tr('Каталог'),''))}
    <div class="skChoice">${ico(chosen?.installed?'circle-check':'info')}<span>${esc(chosen?skTitle(chosen):tr('Выбери текстовую модель в каталоге'))}</span></div>
    ${fields(tr('Клиент'),`<select id="skClient" aria-label="${esc(tr('Клиент для скилла'))}">${option('',tr('Авто')+' · '+tr(state.clients.find(c=>c.id===client&&!c.blocked)?.name||'Встроенный чат'),p.client)}${option('all',tr('Все клиенты'),p.client)}${state.clients.map(c=>option(c.id,tr(c.name),p.client,c.blocked?tr(c.blocked):'')).join('')}</select>`,btn('sk-all',null,whole?tr('Выбрать один'):tr('Все клиенты'),''))}
    <div class="dim">${esc(tr(isMac&&whole?'Для всех клиентов этой модели, включая чат и API.':skHelp[target]||''))}</div></div>
    ${links.length?`<div class="skLinks"><b>${esc(tr('Подключено'))} · ${links.length}</b>${links.map(b=>`<div><button data-do="sk-pair" data-id="${p.links.indexOf(b)}"><span>${esc(tr(state.clients.find(c=>c.id===b.client)?.name||b.client))} · ${esc(models.get(b.model)?.name||b.model)}</span></button>${btn('sk-off','x','','icon','data-id="'+p.links.indexOf(b)+'" title="'+esc(tr('Отключить от этой пары'))+'"')}</div>`).join('')}</div>`:''}
    </div><div class="skActions">${linked?`<div class="skReady">${ico('circle-check')}${esc(tr('Подключено'))} · ${esc(name)}</div>`:''}${actions}${btn('sk-export','folder',tr('В другой клиент…'),'skExport',p.review==='loading'?'disabled':'')}</div>`
  clearTimeout(p.metadataTimer)
  if(!p.checked.has(s.id)&&!s.owner&&(!s.description||s.stars==null)){
    p.metadataTimer=setTimeout(()=>{if(view==='skills'&&p.id===s.id&&!p.checked.has(s.id))skillRead(s)},500)
  }
}
async function skillRead(s){
  const p=skillState
  if(p.fetching.has(s.id))return
  p.fetching.add(s.id);p.checked.add(s.id)
  try{
    const row=await call('skillRead',{key:s.id})
    skillMerge([row])
    if(view==='skills'&&s.id===p.id){
      p.results=p.results.map(item=>item.id===row.id?row:item)
      skList();skillPanel()
    }
  }catch(e){if(view==='skills'&&s.id===p.id)warn(e)}
  finally{p.fetching.delete(s.id)}
}
function skReset(){
  const p=skillState
  p.q='';p.cat='';p.filter='all';p.matches=null;p.serial++;p.status=''
  if($('skillSearch'))$('skillSearch').value=''
  renderSkills()
}
async function skillSearch(more=false){
  const p=skillState,q=p.q.trim()
  if(!q){skReset();$('skillSearch').focus();return}
  const turn=++p.serial
  if(!more){p.searchPage=0;p.matches=null}
  p.status=tr('Идёт поиск по GitHub и каталогам скиллов…');skTabs();spin(1)
  try{
    const data=await call('skillSearch',{q,page:p.searchPage})
    if(turn!==p.serial)return
    skillMerge(data.items)
    p.searchPage++;p.searchMore=data.more
    const hits=new Set(more?p.matches||[]:[])
    for(const s of data.items)hits.add(s.id)
    p.filter='all';p.cat=''
    p.matches=hits.size?hits:null
    p.status=[...(data.notice?data.notice.split(' · ').map(label=>tr(label)):[]),tr('Найдено в сети'),num(hits.size)].join(' · ')
    renderSkills(!more)
  }catch(e){if(turn===p.serial){p.status=e.message;renderSkills(false)}}
  finally{spin(-1)}
}
async function skFeed(source){
  const p=skillState
  if(p.online)return
  p.online=true;spin(1);p.status=tr('Загружаю следующую страницу…');skTabs()
  try{
    const data=await call('skillFeed',{source,page:p.page[source]})
    const before=p.items.size
    skillMerge(data.items);p.page[source]++;p.more[source]=data.more
    p.status=tr('Добавлено в каталог')+' · '+num(p.items.size-before)
  }catch(e){p.status=e.message}
  finally{p.online=false;spin(-1);renderSkills(false)}
}
async function skillReview(s,model,client){
  const p=skillState
  if(p.review==='loading'||busy)return
  p.review='loading';skillPanel()
  modal(tr('Просмотр скилла'),`<p id="skLoading">${esc(tr('Загружаю файлы {0} для проверки…',s.name))}</p>`)
  try{
    const r=await call('skillPreview',{key:s.id})
    if(!$('dialog').open||!$('skLoading')||p.id!==s.id)return
    p.review={key:s.id,model,client,digest:r.digest}
    skillMerge([r.skill])
    if(view==='skills'){p.results=p.results.map(item=>item.id===r.skill.id?r.skill:item);skList()}
    const exporting=client==='export'
    const target=exporting?tr('После подтверждения выбери папку skills нужного клиента.'):client==='all'?tr('Все клиенты'):tr(state.clients.find(c=>c.id===client)?.name||client)
    const title=exporting?tr('Экспорт папки скилла'):skTitle(models.get(model))
    const untrusted=r.files.filter(f=>/\.(ps1|py|exe|cmd|bat|js|ts|sh|dll|vbs|mjs|cjs|jar|com|msi|lnk)$/i.test(f))
    modal(exporting?tr('Сохранить скилл'):tr('Подключить скилл'),`<h3>${esc(r.folder)}</h3><p>${esc(s.author)} · ${esc(tr('Файлов'))} · ${r.files.length} · ${num(r.size/1024,1)} ${tr('КиБ')}</p><div class="info">${esc(title)}<br>${esc(target)}</div>
      <p>${esc(tr('Проверь инструкции и автора. Скилл может направлять действия агента. Установщик не запускает вложенные скрипты.'))}${untrusted.length?' '+esc(tr('В пакете есть исполняемые файлы или скрипты ({0}).',untrusted.length)):''}</p>
      <details class="skFiles"><summary>${esc(tr('Файлы и SHA-256'))}</summary><pre>${esc(r.files.join('\n'))}\n\n${esc(r.digest)}</pre></details>
      <details class="skFiles" open><summary>SKILL.md</summary><pre>${esc(r.text)}</pre></details>
      <div id="skErr" role="status"></div>${btn('sk-install',exporting?'folder':'check',exporting?tr('Выбрать папку и сохранить'):tr('Подключить')+' · '+target,'primary','id="skConfirm"')}`)
  }catch(e){if($('skLoading')&&$('dialog').open)modal(tr('Не удалось получить скилл'),`<p>${esc(e.message)}</p>${btn('link','arrow-up-right',tr('Открыть источник'),'outline','data-url="'+esc(skUrl(s))+'"')}`)}
  finally{if(p.review==='loading')p.review=null;skillPanel()}
}
async function skillAction(act,b){
  const p=skillState,k=b.dataset.id
  switch(act){
    case 'sk-info':return modal(tr('Как работают скиллы'),`<p>${esc(tr('Скилл — папка с инструкцией SKILL.md, примерами и иногда программами. Выбери модель и клиент, просмотри содержимое и подтверди подключение.'))}</p>
    <p>${esc(tr('Автовыбор отдаёт приоритет установленным текстовым моделям и учитывает категорию задачи. Для кода выше модели с меткой «Программирование». Кнопка «Каталог» позволяет выбрать другую сборку.'))}</p>
    <p>${esc(tr('Клиент получает выбранные скиллы при запуске из LLM Installer. Для смены комплекта перезапусти клиент через установщик. При ручном переключении модели внутри клиента комплект остаётся прежним.'))}</p>
    <p>${esc(tr('★ показывает звёзды репозитория GitHub или скилла ClawHub. Рядом указаны установки по данным skills.sh или ClawHub и отдельный счётчик скачиваний. GitHub сообщает скачивания только для файлов релизов. Учитывается архив с именем скилла в последнем релизе. Прочерк означает отсутствие данных.'))}</p>
    <p>${esc(tr('Поиск в сети использует skills.sh и SkillsMP. Можно вставить ссылку GitHub на репозиторий или папку скилла в основной ветке. Обновление каталога не меняет подключённые файлы.'))}</p>`)
    case 'sk-select':
      p.id=k
      for(const row of document.querySelectorAll('.skRow')){
        row.classList.toggle('chosen',row===b);row.setAttribute('aria-pressed',String(row===b))
      }
      skillPanel()
      if(!p.checked.has(k)&&!p.items.get(k)?.owner)skillRead(p.items.get(k))
      return
    case 'sk-search':return skillSearch()
    case 'sk-next':return skillSearch(true)
    case 'sk-feed':return skFeed(k)
    case 'sk-more':p.limit+=60;return skList()
    case 'sk-category':p.cat=k;p.matches=null;p.status='';p.serial++;return renderSkills()
    case 'sk-tab':p.filter=k;p.serial++;p.matches=null;p.status='';p.cat='';if(k==='active'){p.q='';$('skillSearch').value=''}return renderSkills()
    case 'sk-pause':p.paused=!p.paused;if(!p.paused){p.status='';skBackground()}skTabs();return
    case 'sk-clear':return skReset()
    case 'sk-all':p.client=p.client==='all'?'':'all';return skillPanel()
    case 'sk-catalog':p.model='';return go('catalog')
    case 'sk-pair':p.model=p.links[k].model;p.client=p.links[k].client;return skillPanel()
  }
  if(busy)return toast(tr('Дождись завершения текущей операции'))
  const s=p.items.get(p.id)
  if(!s)return
  const {chosen,target}=skillTargets(s)
  const request={key:s.id,model:chosen?.id,client:target}
  switch(act){
    case 'sk-review':return skillReview(s,request.model,target)
    case 'sk-export':return skillReview(s,'','export')
    case 'sk-folder':return call('skillFolder',request)
    case 'sk-install':{
      const data=p.review
      if(!data?.digest||s.id!==data.key)return
      b.disabled=true
      try{
        if(data.client==='export'){
          const dest=await call('skillExport',data)
          if(!dest){b.disabled=false;return}
          p.review=null;$('dialog').close()
          toast(tr('Скилл сохранён в {0}',dest),10000)
          return
        }
        p.links=await call('skillInstall',data)
        p.model=data.model;p.client=data.client
        const l=p.links.find(v=>v.skill.id===data.key&&v.client===data.client&&v.model===data.model)
        if(l&&l.client==='chat')p.chat[l.model]=l.folder
        if(data.client==='all')p.chat[data.model]=p.links.find(v=>v.skill.id===data.key&&v.client==='chat'&&v.model===data.model)?.folder||''
        p.review=null;$('dialog').close()
        renderSkills(false);toast(tr('Скилл подключён. Для внешнего клиента запусти новую сессию из установщика.'))
      }catch(e){if($('skErr'))$('skErr').textContent=e.message;b.disabled=false}
      return
    }
    case 'sk-off':{
      if(target==='all'&&k==null){
        p.links=await call('skillDetach',request)
        delete p.chat[request.model];renderSkills(false);toast(tr('Скилл отключён для всех клиентов этой модели.'));return
      }
      const link=k!=null?p.links[+k]:p.links.find(v=>v.skill.id===s.id&&v.client===target&&v.model===request.model)
      if(!link)return
      p.links=await call('skillDetach',{key:link.skill.id,model:link.model,client:link.client})
      if(link.client==='chat'&&p.chat[link.model]===link.folder)delete p.chat[link.model]
      renderSkills(false);toast(tr('Скилл отключён. Изменение вступит в силу в новой сессии.'))
      return
    }
    case 'sk-go':{
      if(target==='api'){
        const data=await call('skillApi',request)
        return modal(tr('Инструкции для API'),`<p>${esc(tr('Добавь это сообщение первым элементом массива messages в запросе к /v1/chat/completions. Текст можно выделить и скопировать.'))}</p><pre class="skCode">${esc(JSON.stringify(data,null,2))}</pre>`)
      }
      if(!chosen)return
      await go(chosen.installed?'local':'catalog')
      client=target
      if(client==='codex'&&!engine.startsWith('llama-'))engine='llama-cpu'
      await selectModel(chosen.id)
      filterRows()
      if(client!==target||!engine)return toast(tr('Для этой модели требуется совместимый движок. Проверь «Сравнить».'))
      toast(tr('Выбраны модель и клиент. Нажми «Старт».'))
      return
    }
  }
}
document.addEventListener('change',e=>{
  const id=e.target.id,v=e.target.value,p=skillState
  if(id==='skillOrder'){p.order=v;renderSkills()}
  if(id==='skClient'){p.client=v;skillPanel()}
  if(id==='skModel'){p.model=v;skillPanel()}
  if(id==='chatSkill'&&active)p.chat[active.id]=v
})
document.addEventListener('input',e=>{
  if(e.target.id!=='skillSearch')return
  const p=skillState;p.q=e.target.value;p.matches=null;p.status='';p.serial++;renderSkills()
})
document.addEventListener('keydown',e=>{
  if(e.target.id==='skillSearch'&&e.key==='Enter'){e.preventDefault();skillSearch()}
  if(e.target.id==='skillSearch'&&e.key==='Escape')skReset()
})
