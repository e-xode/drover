import { createI18n } from 'vue-i18n'
import en from './en.json'
import fr from './fr.json'

const messages = { en, fr }

export function resolveLocale(language, navigatorLanguage = globalThis.navigator?.language) {
  if (Object.hasOwn(messages, language)) {
    return language
  }
  const preferred = (navigatorLanguage || 'en').slice(0, 2)
  return Object.hasOwn(messages, preferred) ? preferred : 'en'
}

export const i18n = createI18n({
  legacy: false,
  locale: resolveLocale('auto'),
  fallbackLocale: 'en',
  messages: { ...messages }
})

let wording = ''

function overlaid(texts, variants) {
  const entries = Object.entries(variants).map(([name, variant]) => [name, typeof variant === 'object' ? overlaid(texts[name], variant) : variant])
  return { ...texts, ...Object.fromEntries(entries) }
}

export function wordFor(system) {
  const wanted = system === 'ios' ? system : ''
  if (wanted === wording) {
    return
  }
  wording = wanted
  for (const [locale, texts] of Object.entries(messages)) {
    i18n.global.setLocaleMessage(locale, wanted ? overlaid(texts, texts[wanted]) : texts)
  }
}
