<script setup>
import { computed, nextTick, onMounted, reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey } from '../shared/errors'
import { neighbour } from '../shared/roving'
import { customOf, isColour, isCustomEdited, shippedAppearance } from '../shared/theme'
import { ANSI_TOKENS, SCREEN_TOKENS, SHIPPED_NAMES, UI_TOKENS } from '../shared/themes'
import { useCover } from '../shared/overlays'
import { useBackLayer } from '../shared/useBackLayer'
import { actions, fleet } from '../stores/fleet'

const TRANSLUCENT = 'overlay'
const GROUPS = [
  { name: 'ui', values: 'ui', tokens: UI_TOKENS },
  { name: 'terminal', values: 'terminal', tokens: SCREEN_TOKENS },
  { name: 'ansi', values: 'terminal', tokens: ANSI_TOKENS }
]
const GROUP_NAMES = GROUPS.map((group) => group.name)

const emit = defineEmits(['close'])
useCover()
useBackLayer(
  () => true,
  () => emit('close')
)
const { t } = useI18n()
const draft = reactive(customOf(fleet.appearance))
const typed = reactive({})
const error = ref('')
const shown = ref(GROUP_NAMES[0])
const group = computed(() => GROUPS.find((one) => one.name === shown.value))
const doneButton = ref(null)
const baseChoice = ref(null)
const offered = ref('')
const segments = []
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
  (appearance) => {
    if (!saving) {
      Object.assign(draft, customOf(appearance))
    }
  }
)

function offer(base) {
  if (isCustomEdited(draft)) {
    offered.value = base === draft.base ? '' : base
    return
  }
  restart(base)
}

function restart(base) {
  offered.value = ''
  Object.assign(draft, customOf(shippedAppearance(base)))
  for (const token of Object.keys(typed)) {
    delete typed[token]
  }
  save()
}

async function answer(replaces) {
  if (replaces) {
    restart(offered.value)
  } else {
    offered.value = ''
  }
  await nextTick()
  baseChoice.value?.focus()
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

async function onSegmentKeydown(event) {
  const next = neighbour(GROUP_NAMES, shown.value, event.key, { flat: true })
  if (!next) {
    return
  }
  event.preventDefault()
  shown.value = next
  await nextTick()
  segments[GROUP_NAMES.indexOf(next)]?.focus()
}

onMounted(() => doneButton.value?.focus())
</script>

<template>
  <aside class="theme-editor" role="complementary" :aria-label="t('settings.theme.panel')" @keydown.esc="emit('close')">
    <header class="theme-editor__header">
      <h2 class="theme-editor__title">{{ t('settings.theme.panel') }}</h2>
      <button ref="doneButton" class="button theme-editor__done" type="button" @click="emit('close')">{{ t('common.done') }}</button>
    </header>
    <div class="theme-editor__fixed">
      <label class="theme-editor__row">
        <span class="theme-editor__label">{{ t('settings.theme.base') }}</span>
        <select ref="baseChoice" class="theme-editor__base" :value="offered || draft.base" @change="offer($event.target.value)">
          <option v-for="name in SHIPPED_NAMES" :key="name" :value="name">{{ t(`settings.theme.names.${name}`) }}</option>
        </select>
      </label>
      <div v-if="offered" class="theme-editor__replace" role="alert">
        <p class="theme-editor__question">{{ t('settings.theme.replace', { base: t(`settings.theme.names.${offered}`) }) }}</p>
        <button class="button theme-editor__answer" type="button" @click="answer(false)">{{ t('common.cancel') }}</button>
        <button class="button button--danger theme-editor__answer" type="button" @click="answer(true)">{{ t('common.confirm') }}</button>
      </div>
      <p v-if="fleet.appearance.ignored.length" class="theme-editor__ignored" role="status">
        {{ t('settings.theme.ignored', { count: fleet.appearance.ignored.length, list: fleet.appearance.ignored.join(', ') }, fleet.appearance.ignored.length) }}
      </p>
      <p v-if="error" class="error-text" role="alert">{{ error }}</p>
      <div class="theme-editor__segments" role="tablist" :aria-label="t('settings.theme.segments')" @keydown="onSegmentKeydown">
        <button
          v-for="(one, index) in GROUPS"
          :id="`theme-editor-segment-${one.name}`"
          :key="one.name"
          :ref="(element) => (segments[index] = element)"
          class="theme-editor__segment"
          type="button"
          role="tab"
          aria-controls="theme-editor-colours"
          :aria-selected="one.name === shown"
          :tabindex="one.name === shown ? 0 : -1"
          @click="shown = one.name"
        >
          {{ t(`settings.theme.groups.${one.name}`) }}
        </button>
      </div>
      <div v-if="shown === 'ansi'" class="theme-editor__strip" aria-hidden="true">
        <span v-for="token in ANSI_TOKENS" :key="token" :style="{ color: draft.terminal[token] }">{{ t('settings.theme.sample') }}</span>
      </div>
    </div>
    <div id="theme-editor-colours" class="theme-editor__list scroll-edge" role="tabpanel" :aria-labelledby="`theme-editor-segment-${shown}`">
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
    </div>
  </aside>
</template>

<style lang="scss" scoped src="./ThemeEditor.scss"></style>
