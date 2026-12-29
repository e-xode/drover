<script setup>
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey } from '../shared/errors'
import { neighbour } from '../shared/roving'
import { appearanceOf, customOf, shippedAppearance, swatchOf } from '../shared/theme'
import { CUSTOM, THEME_NAMES } from '../shared/themes'
import { actions, fleet } from '../stores/fleet'

const emit = defineEmits(['edit'])
const { t } = useI18n()
const error = ref('')
const wanted = ref(fleet.appearance.name)
const origin = fleet.appearance.base
const rows = []
let chosen = Promise.resolve()
let choosing = 0
const custom = computed(() =>
  fleet.appearance.name === CUSTOM
    ? fleet.appearance
    : appearanceOf({ theme: CUSTOM, customTheme: fleet.settings.customTheme || customOf(fleet.appearance) })
)
const themes = computed(() =>
  THEME_NAMES.map((name) => ({ name, swatch: swatchOf(name === CUSTOM ? custom.value : shippedAppearance(name)) }))
)
const customShown = computed(() => fleet.appearance.name === CUSTOM)
const hint = computed(() =>
  customShown.value
    ? t('settings.theme.customHint', { base: t(`settings.theme.names.${fleet.appearance.base}`) })
    : t('settings.theme.hint')
)

async function attempt(job) {
  error.value = ''
  try {
    await job()
  } catch (err) {
    console.error(err)
    error.value = t(errorKey(err))
  }
}

function choose(name) {
  wanted.value = name
  choosing += 1
  chosen = chosen.then(async () => {
    if (name !== fleet.appearance.name) {
      await attempt(() => actions.chooseTheme(name, origin))
    }
    choosing -= 1
    if (!choosing) {
      wanted.value = fleet.appearance.name
    }
  })
}

async function onKeydown(event) {
  const next = neighbour(THEME_NAMES, wanted.value, event.key)
  if (!next) {
    return
  }
  event.preventDefault()
  choose(next)
  await nextTick()
  rows[THEME_NAMES.indexOf(next)]?.focus()
}

watch(
  () => fleet.appearance.name,
  (name) => {
    if (!choosing) {
      wanted.value = name
    }
  }
)

onMounted(() => attempt(actions.readAppearance))
</script>

<template>
  <div class="theme-chooser" role="radiogroup" :aria-label="t('settings.theme.label')" @keydown="onKeydown">
    <button
      v-for="(theme, index) in themes"
      :key="theme.name"
      :ref="(element) => (rows[index] = element)"
      class="theme-chooser__row"
      type="button"
      role="radio"
      :aria-checked="theme.name === fleet.appearance.name"
      :tabindex="theme.name === wanted ? 0 : -1"
      @click="choose(theme.name)"
    >
      <span class="theme-chooser__swatch" aria-hidden="true">
        <i v-for="(colour, place) in theme.swatch" :key="place" class="theme-chooser__colour" :style="{ background: colour }"></i>
      </span>
      <span class="theme-chooser__name">{{ t(`settings.theme.names.${theme.name}`) }}</span>
    </button>
  </div>
  <div class="theme-chooser__under">
    <p class="theme-chooser__hint">{{ hint }}</p>
    <button class="button theme-chooser__edit" :class="{ 'theme-chooser__edit--absent': !customShown }" type="button" @click="emit('edit')">{{ t('settings.theme.edit') }}</button>
  </div>
  <p v-if="error" class="error-text" role="alert">{{ error }}</p>
</template>

<style lang="scss" scoped src="./ThemeChooser.scss"></style>
