<script setup>
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { resolveLocale } from '../i18n'
import { errorKey } from '../shared/errors'
import { everyMachineHasItsKey, keyStanding } from '../shared/keys'
import { neighbour } from '../shared/roving'
import { NAMED_KEYS, shortcutsFor } from '../shared/shortcuts'
import { actions, fleet } from '../stores/fleet'
import AppIcon from './AppIcon.vue'
import DeviceKeyDialog from './DeviceKeyDialog.vue'
import ThemeChooser from './ThemeChooser.vue'

const FAMILIES = ['general', 'appearance', 'keyboard', 'deviceKey']
const LANGUAGES = ['auto', 'en', 'fr']
const KEY_ACTIONS = { none: 'key.createDrover', ready: 'settings.deviceKey.show', locked: 'key.unlock' }
const KEY_STATES = { none: 'settings.deviceKey.none', locked: 'settings.deviceKey.locked', silent: 'key.keychainTitle' }
const KEY_SUMMARIES = { none: 'settings.deviceKey.none', locked: 'settings.deviceKey.locked', ready: 'settings.deviceKey.created' }

const props = defineProps({
  canFullscreen: { type: Boolean, default: false }
})
const emit = defineEmits(['close', 'edit-colours'])
const { t } = useI18n()
const family = ref(FAMILIES[0])
const paged = ref(false)
const familyTabs = []
const backButton = ref(null)
const busy = ref(false)
const error = ref('')
const shortcuts = computed(() => shortcutsFor({ fullscreen: props.canFullscreen }))
const showingKey = ref(false)
const asking = ref(false)
const standing = computed(() => keyStanding(fleet.key, fleet.keyError))
const keyAction = computed(() => KEY_ACTIONS[standing.value] || 'common.retry')
function keptLabel() {
  if (fleet.key.storage !== 'keyring') {
    return 'settings.deviceKey.protected'
  }
  return fleet.key.deviceLock ? 'settings.deviceKey.underLock' : 'settings.deviceKey.kept'
}

const keyState = computed(() => {
  if (standing.value === 'none' && fleet.key.state === 'unreadable') {
    return 'settings.deviceKey.unusable'
  }
  if (standing.value === 'ready') {
    return keptLabel()
  }
  return KEY_STATES[standing.value] || errorKey(fleet.keyError)
})
const ownKeysOnly = computed(() => standing.value === 'none' && everyMachineHasItsKey(fleet.machines))
const systemLanguage = computed(() => t(`settings.languageInText.${resolveLocale('auto')}`))
const summaries = computed(() => ({
  general: t(`settings.languages.${fleet.settings.language}`),
  appearance: t(`settings.theme.names.${fleet.appearance.name}`),
  keyboard: '',
  deviceKey: KEY_SUMMARIES[standing.value] ? t(KEY_SUMMARIES[standing.value]) : ''
}))

function keyLabel(key) {
  return NAMED_KEYS.includes(key) ? t(`settings.key.${key}`) : key
}

function isShown(element) {
  return Boolean(element?.getClientRects().length)
}

function focusFamily() {
  const tab = familyTabs[FAMILIES.indexOf(family.value)]
  const held = isShown(tab) ? tab : backButton.value
  held?.focus()
}

async function openFamily(name) {
  family.value = name
  paged.value = true
  await nextTick()
  if (isShown(backButton.value)) {
    backButton.value.focus()
  }
}

async function backToFamilies() {
  paged.value = false
  await nextTick()
  focusFamily()
}

async function onRailKeydown(event) {
  const next = neighbour(FAMILIES, family.value, event.key)
  if (!next) {
    return
  }
  event.preventDefault()
  family.value = next
  await nextTick()
  focusFamily()
}

function onKeydown(event) {
  if (event.key === 'Escape' && !showingKey.value) {
    emit('close')
  }
}

async function askKeyAgain() {
  asking.value = true
  try {
    await actions.refreshKey()
  } catch (err) {
    console.error(err)
  }
  asking.value = false
}

function openKey() {
  if (fleet.keyError) {
    return askKeyAgain()
  }
  showingKey.value = true
  return null
}

async function closeKey() {
  showingKey.value = false
  await nextTick()
  focusFamily()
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

onMounted(() => {
  window.addEventListener('keydown', onKeydown)
  focusFamily()
})
onBeforeUnmount(() => window.removeEventListener('keydown', onKeydown))
</script>

<template>
  <DeviceKeyDialog v-if="showingKey" @close="closeKey" />
  <div v-else class="settings" :class="{ 'settings--paged': paged }" role="dialog" aria-modal="true" :aria-label="t('settings.title')">
    <div class="settings__panel">
      <header class="settings__header">
        <button ref="backButton" class="button button--ghost button--icon settings__back" type="button" :title="t('settings.back')" :aria-label="t('settings.back')" @click="backToFamilies"><AppIcon class="settings__back-mark" name="chevron" /></button>
        <h2 class="settings__title">
          <span class="settings__title-all">{{ t('settings.title') }}</span>
          <span class="settings__title-family">{{ t(`settings.families.${family}`) }}</span>
        </h2>
        <button class="button button--ghost button--icon" type="button" :title="t('common.close')" :aria-label="t('common.close')" @click="emit('close')"><AppIcon name="close" /></button>
      </header>
      <div class="settings__columns">
        <div class="settings__rail" role="tablist" aria-orientation="vertical" :aria-label="t('settings.title')" @keydown="onRailKeydown">
          <button
            v-for="(name, index) in FAMILIES"
            :id="`settings-family-${name}`"
            :key="name"
            :ref="(element) => (familyTabs[index] = element)"
            class="settings__family"
            type="button"
            role="tab"
            aria-controls="settings-page"
            :aria-selected="name === family"
            :tabindex="name === family ? 0 : -1"
            @click="openFamily(name)"
          >
            <span class="settings__family-name">{{ t(`settings.families.${name}`) }}</span>
            <span class="settings__family-value">{{ summaries[name] }}</span>
            <AppIcon class="settings__family-mark" name="chevron" />
          </button>
        </div>
        <div id="settings-page" class="settings__page scroll-edge" role="tabpanel" :aria-labelledby="`settings-family-${family}`">
          <section v-if="family === 'general'" class="settings__field">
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
          <section v-else-if="family === 'appearance'" class="settings__field">
            <h3 class="settings__label">{{ t('settings.theme.label') }}</h3>
            <ThemeChooser @edit="emit('edit-colours')" />
          </section>
          <section v-else-if="family === 'keyboard'" class="settings__field">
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
          <section v-else class="settings__field">
            <h3 class="settings__label">{{ t('settings.deviceKey.label') }}</h3>
            <div class="settings__line">
              <span>{{ t(keyState) }}</span>
              <button class="button" type="button" :disabled="asking" @click="openKey">{{ t(keyAction) }}</button>
            </div>
            <p v-if="fleet.key.moveFailed" class="settings__hint">{{ t('settings.deviceKey.moveFailed') }}</p>
            <p v-if="ownKeysOnly" class="settings__hint">{{ t('settings.deviceKey.hint') }}</p>
          </section>
        </div>
      </div>
    </div>
  </div>
</template>

<style lang="scss" scoped src="./SettingsDialog.scss"></style>
