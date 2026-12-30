import { version } from '../../package.json'
import { number } from './trial.json'

const REPOSITORY = 'https://github.com/e-xode/drover'
const PUBLISHER_PAGES = {
  en: 'https://www.e-xode.net/en/products/drover',
  fr: 'https://www.e-xode.net/fr/produits/drover'
}

export const VERSION = version
export const SHOWN_VERSION = `${version} trial ${number}`

export const PROJECT_LINKS = [
  { name: 'source', where: 'github.com/e-xode/drover', narrow: 'GitHub' },
  { name: 'contribute', where: 'GitHub', narrow: '' },
  { name: 'notes', where: 'GitHub', narrow: '' }
]

export const PUBLISHER_LINK = { name: 'publisher', where: 'e-xode.net', narrow: 'e-xode.net' }

export function addressOf(name, locale, release = VERSION) {
  const addresses = {
    source: REPOSITORY,
    contribute: `${REPOSITORY}/blob/main/CONTRIBUTING.md`,
    notes: `${REPOSITORY}/releases/tag/v${release}`,
    publisher: PUBLISHER_PAGES[locale] || PUBLISHER_PAGES.en
  }
  return addresses[name]
}
