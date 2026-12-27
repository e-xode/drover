import { createApp } from 'vue'
import '@xterm/xterm/css/xterm.css'
import './styles/base.scss'
import App from './App.vue'
import { i18n } from './i18n'

createApp(App).use(i18n).mount('#app')
