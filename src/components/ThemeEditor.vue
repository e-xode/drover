<script setup>
import { reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey } from '../shared/errors'
import { customOf, isColour, shippedAppearance } from '../shared/theme'
import { ANSI_TOKENS, SCREEN_TOKENS, SHIPPED_NAMES, UI_TOKENS } from '../shared/themes'
import { actions, fleet } from '../stores/fleet'

const TRANSLUCENT = 'overlay'
const GROUPS = [
  { name: 'ui', values: 'ui', tokens: UI_TOKENS },
  { name: 'terminal', values: 'terminal', tokens: SCREEN_TOKENS },
  { name: 'ansi', values: 'terminal', tokens: ANSI_TOKENS }
]

const { t } = useI18n()
const draft = reactive(customOf(fleet.appearance))
const typed = reactive({})
const error = ref('')
let saved = Promise.resolve()
let saving = 0

function save() {
  const custom = customOf(draft)
  saving += 1
  saved = saved.then(async () => {
    error.value = ''
    try {
      await actions.customizeTheme(custom)
    } catch (err) {
      console.error(err)
      error.value = t(errorKey(err))
    }
    saving -= 1
  })
}

watch(
  () => fleet.appearance,
  (shown) => {
    if (!saving) {
      Object.assign(draft, customOf(shown))
    }
  }
)

function restart(base) {
  Object.assign(draft, customOf(shippedAppearance(base)))
  for (const token of Object.keys(typed)) {
    delete typed[token]
  }
  save()
}

function write(values, token, text) {
  const value = text.trim().toLowerCase()
  if (!isColour(token, value)) {
    typed[token] = text
    return
  }
  delete typed[token]
  if (value !== draft[values][token]) {
    draft[values][token] = value
    save()
  }
}

function label(token) {
  return t(`settings.theme.tokens.${token}`)
}
</script>

<template>
  <section class="theme-editor" :aria-label="t('settings.theme.names.custom')">
    <label class="theme-editor__row">
      <span class="theme-editor__label">{{ t('settings.theme.base') }}</span>
      <select class="theme-editor__base" :value="draft.base" @change="restart($event.target.value)">
        <option v-for="name in SHIPPED_NAMES" :key="name" :value="name">{{ t(`settings.theme.names.${name}`) }}</option>
      </select>
    </label>
    <p v-if="fleet.appearance.ignored.length" class="theme-editor__ignored" role="status">
      {{ t('settings.theme.ignored', { count: fleet.appearance.ignored.length, list: fleet.appearance.ignored.join(', ') }, fleet.appearance.ignored.length) }}
    </p>
    <p v-if="error" class="error-text" role="alert">{{ error }}</p>
    <template v-for="group in GROUPS" :key="group.name">
      <h4 class="theme-editor__group">{{ t(`settings.theme.groups.${group.name}`) }}</h4>
      <div v-for="token in group.tokens" :key="token" class="theme-editor__row">
        <span class="theme-editor__label">{{ label(token) }}</span>
        <input
          v-if="token !== TRANSLUCENT"
          class="theme-editor__picker"
          type="color"
          :value="draft[group.values][token]"
          :aria-label="label(token)"
          @change="write(group.values, token, $event.target.value)"
        />
        <input
          class="theme-editor__value"
          :class="{ 'theme-editor__value--invalid': token in typed }"
          type="text"
          spellcheck="false"
          autocapitalize="off"
          autocomplete="off"
          :maxlength="token === TRANSLUCENT ? 9 : 7"
          :value="typed[token] ?? draft[group.values][token]"
          :aria-label="t('settings.theme.value', { label: label(token) })"
          :aria-invalid="token in typed"
          @input="write(group.values, token, $event.target.value)"
        />
      </div>
    </template>
  </section>
</template>

<style lang="scss" scoped src="./ThemeEditor.scss"></style>
