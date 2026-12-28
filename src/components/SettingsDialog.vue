<script setup>
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { resolveLocale } from '../i18n'
import { errorKey } from '../shared/errors'
import { NAMED_KEYS, shortcutsFor } from '../shared/shortcuts'
import { actions, fleet } from '../stores/fleet'
import BaseDialog from './BaseDialog.vue'
import ThemeChooser from './ThemeChooser.vue'

const LANGUAGES = ['auto', 'en', 'fr']

const props = defineProps({
  canFullscreen: { type: Boolean, default: false }
})
const emit = defineEmits(['close'])
const { t } = useI18n()
const busy = ref(false)
const error = ref('')
const shortcuts = computed(() => shortcutsFor({ fullscreen: props.canFullscreen }))
const systemLanguage = computed(() => t(`settings.languageInText.${resolveLocale('auto')}`))

function keyLabel(key) {
  return NAMED_KEYS.includes(key) ? t(`settings.key.${key}`) : key
}

async function choose(language) {
  if (busy.value || language === fleet.settings.language) {
    return
  }
  busy.value = true
  error.value = ''
  try {
    await actions.setLanguage(language)
  } catch (err) {
    console.error(err)
    error.value = t(errorKey(err))
  }
  busy.value = false
}
</script>

<template>
  <BaseDialog :title="t('settings.title')" @close="emit('close')">
    <section class="settings__field">
      <h3 class="settings__label">{{ t('settings.theme.label') }}</h3>
      <ThemeChooser />
    </section>
    <section class="settings__field">
      <h3 class="settings__label">{{ t('settings.language') }}</h3>
      <div class="settings__choices" role="group" :aria-label="t('settings.language')">
        <button
          v-for="language in LANGUAGES"
          :key="language"
          class="settings__choice"
          type="button"
          :aria-pressed="language === fleet.settings.language"
          @click="choose(language)"
        >
          {{ t(`settings.languages.${language}`) }}
        </button>
      </div>
      <p v-if="fleet.settings.language === 'auto'" class="settings__hint">{{ t('settings.autoHint', { language: systemLanguage }) }}</p>
      <p v-if="error" class="error-text" role="alert">{{ error }}</p>
    </section>
    <section class="settings__field">
      <h3 class="settings__label">{{ t('settings.shortcuts') }}</h3>
      <ul class="settings__keys">
        <li v-for="shortcut in shortcuts" :key="shortcut.name" class="settings__shortcut">
          <span>{{ t(`settings.shortcut.${shortcut.name}`) }}</span>
          <span class="settings__combos">
            <template v-for="(combo, index) in shortcut.combos" :key="index">
              <span v-if="index > 0" class="settings__or">{{ t('settings.or') }}</span>
              <span class="settings__combo">
                <kbd v-for="key in combo" :key="key" class="settings__key">{{ keyLabel(key) }}</kbd>
              </span>
            </template>
          </span>
        </li>
      </ul>
      <p class="settings__hint">{{ t('settings.shortcutsHint') }}</p>
    </section>
  </BaseDialog>
</template>

<style lang="scss" scoped src="./SettingsDialog.scss"></style>
