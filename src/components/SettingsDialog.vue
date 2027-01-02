<script setup>
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import logo from '../../src-tauri/icons/128x128.png'
import { backend } from '../backend'
import { resolveLocale } from '../i18n'
import { demo } from '../shared/demo'
import { PROJECT_LINKS, PUBLISHER_LINK, VERSION, addressOf } from '../shared/about'
import { errorKey } from '../shared/errors'
import { everyMachineHasItsKey, keyStanding } from '../shared/keys'
import { NOTICE_STATES } from '../shared/notices'
import { useCover } from '../shared/overlays'
import { neighbour } from '../shared/roving'
import { DEFAULT_DICTATE, NAMED_KEYS, comboOf, isDefaultShortcut, isModifierKey, refusalOf, shortcutsFor } from '../shared/shortcuts'
import { SOUNDS } from '../shared/sounds'
import { useBackLayer } from '../shared/useBackLayer'
import { useNarrow } from '../shared/useNarrow'
import { dictatesWith } from '../shared/voice'
import { actions, fleet } from '../stores/fleet'
import AppIcon from './AppIcon.vue'
import ChoiceGroup from './ChoiceGroup.vue'
import DeviceKeyDialog from './DeviceKeyDialog.vue'
import LicencesText from './LicencesText.vue'
import PrivacyText from './PrivacyText.vue'
import SettingGroup from './SettingGroup.vue'
import SettingLink from './SettingLink.vue'
import SettingRow from './SettingRow.vue'
import SoundSettings from './SoundSettings.vue'
import SpeechSettings from './SpeechSettings.vue'
import SwitchButton from './SwitchButton.vue'
import ThemeChooser from './ThemeChooser.vue'
import TranscriptsList from './TranscriptsList.vue'
import VoiceSettings from './VoiceSettings.vue'

const FAMILIES = ['general', 'appearance', 'notifications', 'sounds', 'keyboard', 'dictation', 'replies', 'deviceKey', 'about']
const SUBPAGES = {
  dictationServer: 'settings.voice.server',
  transcripts: 'transcripts.title',
  replyServer: 'replies.server',
  times: 'replies.times.title',
  privacy: 'about.notices.privacy',
  licences: 'about.notices.licences'
}
const SPEECH_PAGES = { replyServer: 'server', times: 'times' }
const PROJECT = [...PROJECT_LINKS, PUBLISHER_LINK]
const NOTICES = ['privacy', 'licences']
const LANGUAGES = ['auto', 'en', 'fr']
const KEY_ACTIONS = { none: 'key.createDrover', ready: 'settings.deviceKey.show', locked: 'key.unlock' }
const KEY_STATES = { none: 'settings.deviceKey.none', locked: 'settings.deviceKey.locked', silent: 'key.keychainTitle' }
const KEY_SUMMARIES = { none: 'settings.deviceKey.none', locked: 'settings.deviceKey.locked', ready: 'settings.deviceKey.created' }

const props = defineProps({
  canFullscreen: { type: Boolean, default: false }
})
const emit = defineEmits(['close', 'edit-colours', 'try-demo'])

useCover()
const { t, locale } = useI18n()
const family = ref(FAMILIES[0])
const paged = ref(false)
const familyTabs = []
const backButton = ref(null)
const voicePage = ref(null)
const speechPage = ref(null)
const coarse = Boolean(globalThis.window?.matchMedia?.('(pointer: coarse)').matches)
const dictateListed = computed(() => !coarse && dictatesWith(fleet.voice))
const capturing = ref(false)
const refused = ref(null)
const busy = ref(false)
const error = ref('')
const shortcuts = computed(() => shortcutsFor({ fullscreen: props.canFullscreen }))
const showingKey = ref(false)
const asking = ref(false)
const subpage = ref('')
const page = ref(null)
const crumbButton = ref(null)
const linkFailed = ref(false)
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
const languages = computed(() => LANGUAGES.map((value) => ({ value, label: t(`settings.languages.${value}`) })))
const familyTitle = computed(() => t(`settings.families.${family.value}`))
const subpageTitle = computed(() => (subpage.value ? t(SUBPAGES[subpage.value]) : ''))
const backLabel = computed(() => (subpage.value ? t('settings.backTo', { page: familyTitle.value }) : t('settings.back')))
function soundSummary({ on, off }) {
  if (!on) {
    return t('settings.sounds.off')
  }
  return off.length ? t('settings.sounds.some', { count: SOUNDS.length - off.length, total: SOUNDS.length }) : t('settings.sounds.on')
}

function repliesSummary() {
  const { voice } = fleet.speech
  if (voice !== 'device') {
    return t(`replies.choices.${voice}`)
  }
  return t(fleet.voice.choices.includes('device') ? 'replies.choices.phone' : 'replies.choices.computer')
}

const summaries = computed(() => ({
  general: t(`settings.languages.${fleet.settings.language}`),
  appearance: t(`settings.theme.names.${fleet.appearance.name}`),
  notifications: t(fleet.noticeSettings.shown ? 'settings.notices.on' : 'settings.notices.off'),
  sounds: soundSummary(fleet.sounds),
  keyboard: '',
  dictation: t(`settings.voice.choices.${fleet.voice.transcriber}`),
  replies: repliesSummary(),
  deviceKey: KEY_SUMMARIES[standing.value] ? t(KEY_SUMMARIES[standing.value]) : '',
  about: VERSION
}))

function keyLabel(key) {
  return NAMED_KEYS.includes(key) ? t(`settings.key.${key}`) : key
}

function spelled(combo) {
  return combo.map(keyLabel).join(' ')
}

function stopCapture() {
  capturing.value = false
  refused.value = null
}

function startCapture() {
  refused.value = null
  capturing.value = true
}

function resetShortcut() {
  stopCapture()
  actions.setShortcut([...DEFAULT_DICTATE])
}

function onCapture(event) {
  if (!capturing.value) {
    return
  }
  const bare = !event.ctrlKey && !event.altKey && !event.metaKey
  if (event.key === 'Tab' && bare) {
    stopCapture()
    return
  }
  event.preventDefault()
  event.stopPropagation()
  if (event.repeat || isModifierKey(event.key)) {
    return
  }
  if (event.key === 'Escape' && bare && !event.shiftKey) {
    stopCapture()
    return
  }
  const refusal = refusalOf(event)
  if (refusal) {
    refused.value = { ...refusal, combo: comboOf(event) }
    return
  }
  actions.setShortcut(comboOf(event))
  stopCapture()
}

function refusalText({ reason, name, combo }) {
  const why = reason === 'taken' ? `taken.${name}` : reason
  return t(`settings.capture.${why}`, { keys: spelled(combo) })
}

watch(family, stopCapture)
watch(
  [family, subpage],
  () => {
    if (page.value) {
      page.value.scrollTop = 0
    }
  },
  { flush: 'post' }
)

function isShown(element) {
  return Boolean(element?.getClientRects().length)
}

function focusFamily() {
  const tab = familyTabs[FAMILIES.indexOf(family.value)]
  const held = isShown(tab) ? tab : backButton.value
  held?.focus()
}

function keepTyped() {
  if (page.value?.contains(document.activeElement)) {
    voicePage.value?.spareKey()
    speechPage.value?.spareKey()
    document.activeElement.blur()
  }
}

function showFamily(name) {
  keepTyped()
  subpage.value = ''
  family.value = name
}

async function openFamily(name) {
  showFamily(name)
  paged.value = true
  await nextTick()
  if (isShown(backButton.value)) {
    backButton.value.focus()
  }
}

async function openPage(name) {
  subpage.value = name
  await nextTick()
  const held = isShown(backButton.value) ? backButton.value : crumbButton.value
  held?.focus()
}

async function leavePage() {
  const name = subpage.value
  if (!name) {
    return
  }
  keepTyped()
  subpage.value = ''
  await nextTick()
  const row = page.value?.querySelector(`[data-opens="${name}"]`)
  if (row) {
    row.focus()
  } else {
    focusFamily()
  }
}

async function backToFamilies() {
  paged.value = false
  await nextTick()
  focusFamily()
}

function goBack() {
  return subpage.value ? leavePage() : backToFamilies()
}

function closeSettings() {
  keepTyped()
  emit('close')
}

async function onRailKeydown(event) {
  const next = neighbour(FAMILIES, family.value, event.key)
  if (!next) {
    return
  }
  event.preventDefault()
  showFamily(next)
  await nextTick()
  focusFamily()
}

const narrow = useNarrow()
useBackLayer(
  () => true,
  closeSettings
)
useBackLayer(() => narrow.value && paged.value, backToFamilies)
useBackLayer(() => Boolean(subpage.value), leavePage)

function onKeydown(event) {
  if (event.key !== 'Escape' || showingKey.value) {
    return
  }
  if (subpage.value) {
    leavePage()
  } else {
    closeSettings()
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

async function openLink(name) {
  linkFailed.value = false
  try {
    await backend.openLink(addressOf(name, locale.value))
  } catch (err) {
    console.error(err)
    linkFailed.value = true
  }
}

function toggleState(name) {
  const { states } = fleet.noticeSettings
  actions.setNotices({ states: NOTICE_STATES.filter((item) => states.includes(item) !== (item === name)) })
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
  window.addEventListener('keydown', onCapture, true)
  focusFamily()
})
onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeydown)
  window.removeEventListener('keydown', onCapture, true)
})
</script>

<template>
  <DeviceKeyDialog v-if="showingKey" @close="closeKey" />
  <div v-else class="settings" :class="{ 'settings--paged': paged }" role="dialog" aria-modal="true" :aria-label="t('settings.title')">
    <div class="settings__panel">
      <header class="settings__header">
        <button ref="backButton" class="button button--ghost button--icon settings__back" type="button" :data-tip="backLabel" :aria-label="backLabel" @click="goBack"><AppIcon class="settings__back-mark" name="chevron" /></button>
        <h2 class="settings__title">
          <span class="settings__title-all">{{ t('settings.title') }}</span>
          <span class="settings__title-family">{{ subpageTitle || familyTitle }}</span>
        </h2>
        <button class="button button--ghost button--icon" type="button" :data-tip="t('common.close')" :aria-label="t('common.close')" @click="closeSettings"><AppIcon name="close" /></button>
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
        <div
          id="settings-page"
          ref="page"
          class="settings__page scroll-edge"
          :class="{ 'settings__page--flush': subpage === 'transcripts' }"
          role="tabpanel"
          :aria-labelledby="subpage ? undefined : `settings-family-${family}`"
          :aria-label="subpageTitle || undefined"
        >
          <div v-if="subpage" class="settings__crumb">
            <button ref="crumbButton" class="button button--ghost button--icon" type="button" :data-tip="backLabel" :aria-label="backLabel" @click="leavePage"><AppIcon class="settings__back-mark" name="chevron" /></button>
            <h3 class="settings__subtitle">{{ subpageTitle }}</h3>
          </div>
          <TranscriptsList v-if="subpage === 'transcripts'" />
          <PrivacyText v-else-if="subpage === 'privacy'" />
          <LicencesText v-else-if="subpage === 'licences'" />
          <SettingGroup v-else-if="family === 'general'">
            <SettingRow :name="t('settings.language')" stacked>
              <ChoiceGroup :label="t('settings.language')" :options="languages" :chosen="fleet.settings.language" @choose="choose" />
              <template v-if="fleet.settings.language === 'auto' || error" #about>
                <span v-if="fleet.settings.language === 'auto'">{{ t('settings.autoHint', { language: systemLanguage }) }}</span>
                <p v-if="error" class="error-text" role="alert">{{ error }}</p>
              </template>
            </SettingRow>
            <SettingRow v-if="!demo" :name="t('settings.demo.label')" beside>
              <template #about>{{ t('settings.demo.about') }}</template>
              <button class="button" type="button" :aria-label="t('settings.demo.open')" @click="emit('try-demo')">{{ t('settings.demo.run') }}</button>
            </SettingRow>
          </SettingGroup>
          <section v-else-if="family === 'appearance'" class="settings__field">
            <h3 class="settings__label">{{ t('settings.theme.label') }}</h3>
            <ThemeChooser @edit="emit('edit-colours')" />
          </section>
          <template v-else-if="family === 'notifications'">
            <SettingGroup>
              <SettingRow :name="t('settings.notices.inside')" beside>
                <template #about>{{ t('settings.notices.insideHint') }}</template>
                <SwitchButton :on="fleet.noticeSettings.shown" :label="t('settings.notices.inside')" @toggle="actions.setNotices({ shown: !fleet.noticeSettings.shown })" />
              </SettingRow>
              <SettingRow :name="t('settings.notices.system')" muted>
                <span class="settings__later">{{ t('settings.notices.later') }}</span>
              </SettingRow>
            </SettingGroup>
            <SettingGroup :title="t('settings.notices.when')">
              <SettingRow v-for="name in NOTICE_STATES" :key="name" :name="t(`settings.notices.states.${name}`)" :dimmed="!fleet.noticeSettings.shown" beside>
                <template #icon>
                  <span class="settings__state" :class="`settings__state--${name}`"><AppIcon :name="name" /></span>
                </template>
                <SwitchButton :on="fleet.noticeSettings.states.includes(name)" :label="t(`settings.notices.states.${name}`)" :disabled="!fleet.noticeSettings.shown" @toggle="toggleState(name)" />
              </SettingRow>
            </SettingGroup>
          </template>
          <SoundSettings v-else-if="family === 'sounds'" />
          <section v-else-if="family === 'keyboard'" class="settings__field">
            <ul class="settings__keys">
              <li v-if="dictateListed" class="settings__shortcut settings__shortcut--editable">
                <span>{{ t('settings.shortcut.dictate') }}</span>
                <span class="settings__combos">
                  <template v-if="capturing">
                    <span class="settings__ask" role="status">{{ t('settings.capture.ask') }}</span>
                    <button class="button button--ghost button--icon" type="button" :data-tip="t('common.cancel')" :aria-label="t('common.cancel')" @click="stopCapture"><AppIcon name="close" /></button>
                  </template>
                  <template v-else>
                    <button v-if="!isDefaultShortcut(fleet.shortcut)" class="button button--link" type="button" @click="resetShortcut">{{ t('settings.capture.reset') }}</button>
                    <span class="settings__combo">
                      <kbd v-for="key in fleet.shortcut" :key="key" class="settings__key">{{ keyLabel(key) }}</kbd>
                    </span>
                    <button class="button button--ghost button--icon" type="button" :data-tip="t('settings.capture.change')" :aria-label="t('settings.capture.change')" @click="startCapture"><AppIcon name="edit" /></button>
                  </template>
                </span>
                <p v-if="refused" class="settings__refused" role="alert">{{ refusalText(refused) }}</p>
              </li>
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
          <VoiceSettings v-else-if="family === 'dictation'" ref="voicePage" :page="subpage === 'dictationServer' ? 'server' : ''" @open="openPage" />
          <SpeechSettings v-else-if="family === 'replies'" ref="speechPage" :page="SPEECH_PAGES[subpage] ?? ''" @open="(name) => (name ? openPage(name) : leavePage())" />
          <section v-else-if="family === 'deviceKey'" class="settings__field">
            <div class="settings__line">
              <span>{{ t(keyState) }}</span>
              <button class="button" type="button" :disabled="asking" @click="openKey">{{ t(keyAction) }}</button>
            </div>
            <p v-if="fleet.key.moveFailed" class="settings__hint">{{ t('settings.deviceKey.moveFailed') }}</p>
            <p v-if="ownKeysOnly" class="settings__hint">{{ t('settings.deviceKey.hint') }}</p>
          </section>
          <template v-else>
            <div class="settings__field settings__identity">
              <img class="settings__logo" :src="logo" alt="" />
              <div class="settings__names">
                <p class="settings__product">{{ t('app.name') }}</p>
                <p class="settings__purpose">{{ t('about.purpose') }}</p>
                <i18n-t class="settings__release" keypath="about.release" tag="p" scope="global">
                  <template #version><span class="settings__version">{{ VERSION }}</span></template>
                </i18n-t>
              </div>
            </div>
            <SettingGroup :title="t('about.groups.project')">
              <ul class="settings__keys">
                <li v-for="link in PROJECT" :key="link.name">
                  <button class="settings__row" type="button" :data-tip="t('about.opens')" @click="openLink(link.name)">
                    <span class="settings__row-name">{{ t(`about.links.${link.name}`) }}</span>
                    <span class="settings__where settings__where--wide">{{ link.where }}</span>
                    <span v-if="link.narrow" class="settings__where settings__where--narrow">{{ link.narrow }}</span>
                    <AppIcon class="settings__row-mark" name="out" />
                  </button>
                </li>
              </ul>
            </SettingGroup>
            <SettingGroup :title="t('about.groups.notices')">
              <SettingLink v-for="name in NOTICES" :key="name" :name="t(`about.notices.${name}`)" :opens="name" @open="openPage(name)" />
              <p v-if="linkFailed" class="error-text" role="alert">{{ t(demo ? 'demo.noLink' : 'about.openFailed') }}</p>
            </SettingGroup>
          </template>
        </div>
      </div>
    </div>
  </div>
</template>

<style lang="scss" scoped src="./SettingsDialog.scss"></style>
