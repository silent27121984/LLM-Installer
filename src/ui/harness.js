'use strict'
let active,busy=false,picture=false,online=false
function bottom(){ $('thread').scrollTop=$('thread').scrollHeight }
function message(role,text){
  $('thread').querySelector('.empty')?.remove()
  const node=document.createElement('div')
  node.className='msg '+role
  node.textContent=text
  $('thread').append(node);bottom()
  return node
}
function control(label,id,values,selected){
  return '<label class="dim">'+esc(tr(label))+'<select id="'+id+'">'+values.map(n=>option(n,id==='side'?n+' × '+n:n,selected)).join('')+'</select></label>'
}
function sendState(){
  $('input').disabled=!online
  $('send').disabled=!online
  $('send').innerHTML=ico(busy?'square':'arrow-up')
  $('send').title=busy?tr(picture?'Остановить генерацию':'Остановить ответ'):tr('Отправить')
  $('send').setAttribute('aria-label',$('send').title)
  for(const node of document.querySelectorAll('#options select,[data-do="new"]'))node.disabled=busy||!online
}
function disconnected(){
  online=false;sendState()
  $('engine').textContent=tr('Сервер выключен')
  $('note').textContent=tr('Запусти модель в LLM Installer.')
  if(!$('thread').childElementCount)$('thread').innerHTML=empty('plug',tr('Сервер выключен'),tr('Запусти модель в LLM Installer.'))
}
async function load(){
  const data=await call('status')
  if(!data)return disconnected()
  active=data;picture=data.kind==='image';online=true
  $('title').textContent=active.name
  $('mark').innerHTML=ico(picture?'image':'message-square')
  $('engine').textContent='LLM Harness  ·  '+active.engine+(picture?'':'  ·  '+fmt(active.context))
  $('tools').innerHTML=picture?btn('imageFolder','folder-open',tr('Папка изображений')):btn('new','plus',tr('Новый диалог'))
  $('input').placeholder=tr(picture?'Например, маяк на скале в лучах заката':'Напиши сообщение')
  $('input').setAttribute('aria-label',tr(picture?'Опиши изображение':'Напиши сообщение'))
  $('input').maxLength=picture?1500:1000000
  if(picture){
    $('options').innerHTML=control('Размер','side',[256,320,512,768,1024],320)+control('Шаги','steps',active.turbo?[4,8]:[8,20,30],active.turbo?8:20)
    $('note').textContent=tr('На процессоре это может занять несколько минут.')
    if(!$('thread').childElementCount||$('thread').querySelector('.empty'))$('thread').innerHTML=empty('image',tr('Опиши изображение'),tr('Enter отправляет сообщение, Shift + Enter добавляет строку.'))
  }else{
    const [msgs,names]=await Promise.all([call('messages'),call('skillChat',{model:active.id})])
    $('options').innerHTML=names.length?'<label class="dim">'+tr('Скилл')+'<select id="skill">'+option('',tr('Без скилла'),'')+names.map(n=>option(n,n,active.skill)).join('')+'</select></label>':''
    $('note').textContent=tr('История хранится на этом ПК. В контекст входят последние сообщения.')
    $('thread').innerHTML=msgs.length?'':empty('message-square',tr('Модель готова'),tr('Enter отправляет сообщение, Shift + Enter добавляет строку.'))
    for(const m of msgs)message(m.role,m.content)
  }
  sendState();$('input').focus()
}
async function send(){
  const text=$('input').value.trim()
  if(!text||busy||!online)return
  busy=true;sendState()
  message('user',text);$('input').value=''
  const node=message('assistant','…'),start=performance.now()
  let timer
  try{
    if(picture){
      const side=Number($('side').value),steps=Number($('steps').value)
      const elapsed=()=>{const t=Math.floor((performance.now()-start)/1000);return Math.floor(t/60)+':'+String(t%60).padStart(2,'0')}
      const tick=()=>node.textContent=tr('Генерация изображений')+' · '+elapsed()
      tick();timer=setInterval(tick,1000)
      const result=await call('generateImage',{model:active.id,text,side,steps})
      clearInterval(timer)
      const img=new Image(),caption=document.createElement('span')
      img.alt=text;img.onload=bottom;img.src='data:image/png;base64,'+result.png
      caption.className='dim';caption.textContent=result.name+' · '+side+' × '+side+' · '+elapsed()
      node.replaceChildren(img,caption)
    }else{
      let content=''
      const reply=await call('chat',{text,skill:$('skill')?.value||''},s=>{content+=s;node.textContent=content;bottom()})
      node.textContent=reply.answer
      $('note').textContent=(reply.rate?num(reply.rate,2)+' '+tr('ток/с')+' · ':'')+(reply.omitted?tr('За пределами контекста осталось сообщений')+' — '+reply.omitted:tr('История сохранена на этом ПК'))
    }
  }catch(e){node.textContent=e.message;if(!$('input').value)$('input').value=text}
  finally{
    clearInterval(timer)
    busy=false;sendState();bottom();$('input').focus()
    if(!await call('status'))disconnected()
  }
}
async function action(key){
  if(key==='send')return busy?call(picture?'stopImage':'cancel'):send()
  if(key==='imageFolder')return call('imageFolder')
  if(key==='close')return $('dialog').close()
  if(key==='new'&&!busy)return modal(tr('Очистить диалог?'),'<p>'+tr('Сохранённые сообщения этой модели будут удалены с компьютера.')+'</p>'+btn('clear','trash-2',tr('Очистить'),'primary'))
  if(key==='clear'&&!busy){$('dialog').close();await call('clear');await load()}
}
document.addEventListener('click',e=>action(e.target.closest('button')?.dataset.do).catch(warn))
$('input').onkeydown=e=>{if(e.key==='Enter'&&!e.shiftKey&&!e.isComposing){e.preventDefault();send().catch(warn)}}
document.documentElement.lang=uiLang
document.querySelector('.close').innerHTML=ico('x')
document.querySelector('.close').title=tr('Закрыть')
$('toast').onclick=()=>$('toast').hidden=true
sendState()
load().catch(warn)
setInterval(async()=>{
  if(busy)return
  const info=await call('status')
  if(!info&&online)disconnected()
  else if(info&&(!online||info.engine!==active?.engine||info.context!==active?.context))await load()
},3500)
