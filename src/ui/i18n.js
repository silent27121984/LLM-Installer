// The first column is the canonical UI text. Protocol identifiers and user data
// stay untouched. Each dictionary is bundled with the executable for offline use.
const languages={ru:'Русский',en:'English',zh:'简体中文',es:'Español',pt:'Português',fr:'Français',de:'Deutsch',ja:'日本語',ko:'한국어',it:'Italiano'}
const languageIds=Object.keys(languages)
const phrases=new Map()
let uiLang=uiPrefs.language
function addTranslations(rows){
  for(const row of rows.trim().split(/\r?\n/)){
    if(!row.trim())continue
    const values=row.split('|').map(v=>v.trim())
    if(values.length!==languageIds.length||values.some(v=>!v))throw Error('Translation columns: '+values[0])
    phrases.set(values[0],values)
  }
}
function tr(source,...args){
  if(typeof source!=='string')return source
  let phrase=phrases.get(source)?.[languageIds.indexOf(uiLang)]??source
  if(isMac&&source.includes('Windows')&&phrases.has(source)){
    phrase=phrase.replaceAll('Windows x64',appleSilicon?'macOS arm64':'macOS Intel').replaceAll('Windows','macOS')
  }
  return args.length?phrase.replace(/\{(\d+)\}/g,(_,i)=>args[i]??''):phrase
}
function staticLabels(){
  document.documentElement.lang=uiLang
  for(const [selector,key] of [
    ['.head-model span','Модель'],['.tablehead>span:nth-child(2)','Квантование'],
    ['.tablehead>span:nth-child(3)','Размер'],['.tablehead>span:nth-child(4)','Память'],
    ['.panel-top span','Настройка запуска'],['#find','Поиск'],['#repos','Репозитории'],
    ['#source option:first-child','Все источники'],['#source option:last-child','С диска']
  ])document.querySelector(selector).textContent=tr(key)
  $('query').placeholder=tr('Название модели или ссылка на репозиторий')
  $('reset').title=tr('Сбросить поиск')
  $('dateSort').title=tr('Сначала новые по известной дате файлов или репозитория')
  $('import').title=tr('Добавить файл с компьютера')
  $('detailBtn').title=tr('Подробности и файлы')
  document.querySelector('.close').title=tr('Закрыть')
  $('source').setAttribute('aria-label',tr('Источник'))
  $('quant').setAttribute('aria-label',tr('Квантование'))
  const prev=$('quant').value
  $('quant').innerHTML=option('',tr('Все кванты'),prev)+[1,2,3,4,5,6,8,16,32].map(n=>option(String(n),n+' '+tr('бит'),prev)).join('')+option('?',tr('Не указан'),prev)
  const pref=$('preferencesBtn')
  pref.title=tr('Настройки')+(isMac?' · ⌘,':' · Ctrl+,')
  if(isMac)pref.setAttribute('aria-keyshortcuts','Meta+,')
  pref.innerHTML=ico('settings')+tr('Настройки')
}
