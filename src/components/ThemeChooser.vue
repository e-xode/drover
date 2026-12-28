<script setup>
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey } from '../shared/errors'
import { appearanceOf, customOf, shippedAppearance, swatchOf } from '../shared/theme'
import { CUSTOM, THEME_NAMES } from '../shared/themes'
import { actions, fleet } from '../stores/fleet'
import ThemeEditor from './ThemeEditor.vue'

const { t } = useI18n()
const busy = ref(false)
const error = ref('')
const custom = computed(() =>
  fleet.appearance.name === CUSTOM
    ? fleet.appearance
    : appearanceOf({ theme: CUSTOM, customTheme: fleet.settings.customTheme || customOf(fleet.appearance) })
)
const themes = computed(() =>
  THEME_NAMES.map((name) => ({ name, swatch: swatchOf(name === CUSTOM ? custom.value : shippedAppearance(name)) }))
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

async function choose(name) {
  if (busy.value || name === fleet.appearance.name) {
    return
  }
  busy.value = true
  await attempt(() => actions.chooseTheme(name))
  busy.value = false
}

onMounted(() => attempt(actions.readAppearance))
</script>

<template>
  <div class="theme-chooser" role="group" :aria-label="t('settings.theme.label')">
    <button
      v-for="theme in themes"
      :key="theme.name"
      class="theme-chooser__row"
      type="button"
      :aria-pressed="theme.name === fleet.appearance.name"
      @click="choose(theme.name)"
    >
      <span class="theme-chooser__swatch" aria-hidden="true">
        <i v-for="(colour, index) in theme.swatch" :key="index" class="theme-chooser__colour" :style="{ background: colour }"></i>
      </span>
      <span class="theme-chooser__name">{{ t(`settings.theme.names.${theme.name}`) }}</span>
    </button>
  </div>
  <p class="theme-chooser__hint">{{ t(fleet.appearance.name === CUSTOM ? 'settings.theme.customHint' : 'settings.theme.hint') }}</p>
  <p v-if="error" class="error-text" role="alert">{{ error }}</p>
  <ThemeEditor v-if="fleet.appearance.name === CUSTOM" />
</template>

<style lang="scss" scoped src="./ThemeChooser.scss"></style>
