import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import { readFileSync } from 'node:fs'
import { cssVariables } from './src/shared/colours.js'

const host = process.env.TAURI_DEV_HOST
const DEFAULT_THEME = new URL('./themes/night.json', import.meta.url)
const DEFAULT_THEME_STYLES = 'virtual:default-theme.css'
const RESOLVED_STYLES = `\0${DEFAULT_THEME_STYLES}`

function defaultThemeInStyles() {
  const rules = Object.entries(cssVariables(JSON.parse(readFileSync(DEFAULT_THEME, 'utf8')))).map(([name, value]) => `${name}:${value}`)
  return {
    name: 'drover-default-theme',
    resolveId: (id) => (id === DEFAULT_THEME_STYLES ? RESOLVED_STYLES : null),
    load: (id) => (id === RESOLVED_STYLES ? `:root{${rules.join(';')}}` : null)
  }
}

export default defineConfig({
  plugins: [vue(), defaultThemeInStyles()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: 'ws', host, port: 1421 } : undefined,
    watch: { ignored: ['**/src-tauri/**', '**/crates/**', '**/target/**'] }
  },
  build: {
    target: 'es2022',
    chunkSizeWarningLimit: 900
  },
  test: {
    environment: 'node',
    include: ['tests/unit/**/*.test.js']
  }
})
