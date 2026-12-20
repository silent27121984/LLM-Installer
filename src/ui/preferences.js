// Keep the underlying view alive while settings are open, including its filters,
// scroll position, in-progress downloads and the draft in the chat composer.
let prefsReturnFocus=null,prefsSaving=false
function modelDirectory(){return state.root.replace(/[\\/]+$/,'')+(isMac?'/models':'\\models')}
function preferencesOpen(){return !$('preferences').hidden}
function setPreferences(open,fromFolder=false){
  if(!state||open===preferencesOpen())return
  const prefs=$('preferences'),btn=$('preferencesBtn')
  if(open){
    prefsReturnFocus=document.activeElement
    drawPreferences()
  }
  prefs.hidden=!open
  document.body.classList.toggle('preferencesOpen',open)
  for(const node of document.querySelectorAll('main,#panel,#skillPanel'))node.inert=open
  btn.classList.toggle('on',open)
  btn.setAttribute('aria-expanded',String(open))
  if(open){
    prefs.scrollTop=0
    $(fromFolder?'changeFolder':'uiLanguage').focus({preventScroll:!fromFolder})
  }else{
    const previous=prefsReturnFocus?.isConnected?prefsReturnFocus:btn
    previous.focus({preventScroll:true})
    prefsReturnFocus=null
  }
}
function drawPreferences(){
  const light=document.documentElement.dataset.theme==='light'
  const t=key=>esc(tr(key))
  const themeChoice=(name,label,icon,on)=>`<button data-do="prefTheme" data-id="${name}" aria-pressed="${on}">${ico(icon)}${t(label)}</button>`
  const folder=modelDirectory()
  $('preferences').innerHTML=`<div class="prefsWrap">
    <header><button class="icon" data-do="prefsBack" title="${t('Назад')} · Esc">${ico('arrow-left')}</button><h1 id="prefsTitle">${t('Настройки')}</h1><div class="grow"></div><span class="prefsVersion">LLM Installer · ${appVersion}</span></header>
    <div class="prefsSections">
      <section><h2>${ico('monitor')}${t('Интерфейс')}</h2>
        <div class="prefRow"><label for="uiLanguage">${t('Язык интерфейса')}<small>${t('Язык модели и переписки не изменится.')}</small></label>
          <select id="uiLanguage">${Object.entries(languages).map(([id,name])=>option(id,name,uiLang)).join('')}</select>
        </div>
        <div class="prefRow"><span id="themeLabel">${t('Тема')}</span><div class="themeSwitch" role="group" aria-labelledby="themeLabel">
          ${themeChoice('dark','Тёмная','moon',!light)}${themeChoice('light','Светлая','sun',light)}
        </div></div>
      </section>
      <section><h2>${ico('hard-drive')}${t('Место установки моделей')}</h2>
        <div class="prefRow"><div class="where"><span>${t('Папка для новых моделей')}</span>
          <code title="${esc(folder)}">${esc(folder)}</code>
          ${state.hw.free_disk?'<small>'+t('Свободно на диске')+' · '+size(state.hw.free_disk)+'</small>':''}
          <small>${t('Скачанные модели останутся на месте.')}</small>
        </div><div class="prefButtons">
          ${btn('browse','folder',tr('Выбрать папку'),'outline','id="changeFolder"'+(busy?' disabled':''))}
          ${btn('default',null,tr('По умолчанию'),'prefReset','title="'+esc(state.defaultRoot)+'"'+(busy||state.root===state.defaultRoot?' disabled':''))}
        </div></div>
      </section>
      <section><h2>${ico('globe')}${t('Каталоги')}</h2>
        <label class="prefRow" for="autoRefresh"><span>${t('Обновлять списки при запуске')}<small>${t('Модели, движки и клиенты. Можно обновить вручную кнопкой ↻. Веса моделей не скачиваются.')}</small></span>
          <span class="toggle"><input id="autoRefresh" type="checkbox" role="switch" ${uiPrefs.autoRefresh?'checked':''}></span>
        </label>
      </section>
      <p class="prefsSaved">${ico('check')}${t('Изменения сохраняются автоматически')}</p>
    </div>
  </div>`
}
async function updatePrefs(patch){
  if(prefsSaving)return
  prefsSaving=true
  for(const el of document.querySelectorAll('#uiLanguage,#autoRefresh,.themeSwitch button'))el.disabled=true
  const chosen=patch.language
  try{
    if(patch.theme){
      await call('theme',{value:patch.theme})
      document.documentElement.dataset.theme=patch.theme
    }else{
      const value={...uiPrefs,...patch}
      await call('preferences',{value})
      Object.assign(uiPrefs,value)
    }
    if(chosen&&uiLang!==chosen){
      uiLang=chosen
      $('toast').hidden=true
      staticLabels()
      renderNav()
      filterRows(false)
      if(view==='skills')$('other').replaceChildren()
      if(view==='chat'&&$('input'))lastChat=$('input').value
      if(detail)settings(true)
      if($('catalog').hidden&&!componentView()&&busy!=='chat')otherView()
    }
  }finally{
    prefsSaving=false
    if(preferencesOpen()){
      const y=$('preferences').scrollTop
      drawPreferences()
      $('preferences').scrollTop=y
      const next=patch.theme?document.querySelector('.themeSwitch [data-id="'+patch.theme+'"]'):$(chosen?'uiLanguage':'autoRefresh')
      if(document.activeElement===document.body)next?.focus({preventScroll:true})
    }
  }
}
document.addEventListener('change',ev=>{
  if(ev.target.id==='uiLanguage')updatePrefs({language:ev.target.value}).catch(warn)
  if(ev.target.id==='autoRefresh')updatePrefs({autoRefresh:ev.target.checked}).catch(warn)
})
