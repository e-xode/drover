import { createApp } from 'vue'
import '@xterm/xterm/css/xterm.css'
import 'virtual:default-theme.css'
import './styles/base.scss'
import App from './App.vue'
import { openBackend } from './backend'
import { i18n } from './i18n'
import { abandonDemo } from './shared/demo'
import { keepFindBarClosed } from './shared/keyboard'

if (!window.matchMedia('(pointer: coarse)').matches) {
  window.addEventListener('contextmenu', (event) => event.preventDefault())
}

window.addEventListener('keydown', keepFindBarClosed)

openBackend()
  .then(() => createApp(App).use(i18n).mount('#app'))
  .catch(abandonDemo)
