import { createI18n } from 'vue-i18n'
import en from './en.json'
import fr from './fr.json'

const preferred = (globalThis.navigator?.language || 'en').slice(0, 2)

export const i18n = createI18n({
  legacy: false,
  locale: preferred === 'fr' ? 'fr' : 'en',
  fallbackLocale: 'en',
  messages: { en, fr }
})
