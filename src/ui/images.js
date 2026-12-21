'use strict'
const picture={prompt:'',side:320,steps:8,latest:null}
function showImages(){
  const hint=tr('На процессоре это может занять несколько минут.')
  $('other').innerHTML=`<div class="labeled"><span class="trunc">${esc(active.name)} · ${active.engine==='sd-cpu'?'CPU':'Vulkan'}</span>${btn('imageFolder','folder-open',tr('Папка изображений'))}</div>
    <div class="image-preview" id="imagePreview">${empty('image',tr('Опиши изображение'),hint)}</div>
    <textarea rows="3" maxlength="1500" class="image-prompt" id="imagePrompt" placeholder="${esc(tr('Например, маяк на скале в лучах заката'))}" aria-label="${esc(tr('Опиши изображение'))}"></textarea>
    <div class="image-controls">
      <label class="dim">${tr('Размер')}<select id="imageSide">${[256,320,512,768,1024].map(n=>option(n,n+' × '+n,picture.side)).join('')}</select></label>
      <label class="dim">${tr('Шаги')}<select id="imageSteps">${[4,8].map(n=>option(n,n,picture.steps)).join('')}</select></label>
      ${btn('generateImage','image',tr('Создать'),'primary','id="imageCreate"')}
    </div><div class="dim image-note" id="imageNote" aria-live="polite"></div>`
  $('imagePrompt').value=picture.prompt
  $('imagePrompt').oninput=e=>{picture.prompt=e.target.value}
  $('imageSide').onchange=e=>{picture.side=Number(e.target.value)}
  $('imageSteps').onchange=e=>{picture.steps=Number(e.target.value)}
  if(picture.latest?.id===active.id){
    const img=new Image()
    img.alt=picture.latest.prompt
    img.src='data:image/png;base64,'+picture.latest.png
    $('imagePreview').replaceChildren(img)
    $('imageNote').textContent=tr('На диске')+' · '+picture.latest.name+' · '+picture.latest.elapsed
  }
  $('imagePrompt').focus()
}
function imageTime(start){
  const secs=Math.floor((performance.now()-start)/1000)
  return Math.floor(secs/60)+':'+String(secs%60).padStart(2,'0')
}
async function generateImage(){
  if(busy||!active?.imageStudio)return
  const text=$('imagePrompt').value.trim()
  if(!text){$('imagePrompt').focus();return toast(tr('Опиши изображение'))}
  const start=performance.now(),id=active.id
  busy='image'
  for(const key of ['imagePrompt','imageSide','imageSteps','engine'])if($(key))$(key).disabled=true
  $('imagePreview').innerHTML=`<div class="empty">${ico('image')}<h3>${tr('Генерация изображений')} · <span id="imageClock">0:00</span></h3><progress></progress><span class="dim">${tr('На процессоре это может занять несколько минут.')}</span></div>`
  $('imageCreate').outerHTML=btn('stopImage','square',tr('Остановить генерацию'),'primary')
  $('action').replaceChildren()
  $('imageNote').textContent=''
  const timer=setInterval(()=>{if($('imageClock'))$('imageClock').textContent=imageTime(start)},1000)
  try{
    const reply=await call('generateImage',{model:id,text,side:picture.side,steps:picture.steps})
    picture.latest={...reply,id,prompt:text,elapsed:imageTime(start)}
  }catch(e){warn(e)}
  finally{
    clearInterval(timer)
    busy=''
    active=await call('status')
    renderNav()
    if(!active){await go('local')}else if(view==='chat')showChat()
    settings(true)
  }
}
