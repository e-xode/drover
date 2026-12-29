import { createApp } from 'vue'
import '@xterm/xterm/css/xterm.css'
import 'virtual:default-theme.css'
import './styles/base.scss'
import App from './App.vue'
import { i18n } from './i18n'
import { keepFindBarClosed } from './shared/keyboard'

if (!window.matchMedia('(pointer: coarse)').matches) {
  window.addEventListener('contextmenu', (event) => event.preventDefault())
}

window.addEventListener('keydown', keepFindBarClosed)

createApp(App).use(i18n).mount('#app')
