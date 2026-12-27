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
  messages
})
