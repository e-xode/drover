<script setup>
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey, normalizeError } from '../shared/errors'
import { compareFingerprint } from '../shared/fingerprint'
import {
  IMPORT_KEY,
  PASSWORD,
  PASSWORD_ERRORS,
  isKeySelectionComplete,
  isLastUseOfKey,
  keyStanding,
  needsDeviceKey,
  newKeySelection,
  signInChoice,
  wantsNewPassword
} from '../shared/keys'
import { isQuiet } from '../shared/quiet'
import { useFollowedName } from '../shared/useFollowedName'
import { warnsOfWindows } from '../shared/windows'
import { actions, fleet } from '../stores/fleet'
import AgentHooks from './AgentHooks.vue'
import BaseDialog from './BaseDialog.vue'
import CopyField from './CopyField.vue'
import DeviceKeyDialog from './DeviceKeyDialog.vue'
import HostKeyCheck from './HostKeyCheck.vue'
import KeyChoice from './KeyChoice.vue'
import SettingRow from './SettingRow.vue'
import SwitchButton from './SwitchButton.vue'

const WINDOWS_KEYS = { path: 'C:\\ProgramData\\ssh\\administrators_authorized_keys', userPath: '%USERPROFILE%\\.ssh\\authorized_keys' }

const props = defineProps({
  machine: { type: Object, default: null },
  hooks: { type: Boolean, default: false }
})
const emit = defineEmits(['close', 'changed', 'review-host-key'])
const { t, locale } = useI18n()

const editing = Boolean(props.machine)
const form = reactive({
  label: props.machine?.label || '',
  host: props.machine?.host || '',
  port: props.machine?.port || 22,
  user: props.machine?.user || ''
})
const selection = ref(newKeySelection(signInChoice(props.machine)))
const quiet = ref(editing && isQuiet(fleet, props.machine.id))
const step = ref('form')
const probe = ref(null)
const pasted = ref('')
const machineKey = ref(null)
const refusal = ref('')
const error = ref('')
const refusedAt = ref('')
const windows = ref('')
const windowsServer = ref(null)
let serverKindAsked = false
const busy = ref(false)
const installing = ref(false)
const confirmed = ref(false)
const removing = ref(false)
const showingKey = ref(false)
const hooksOpen = ref(props.hooks)
const formElement = ref(null)
const canBeLocal = ref(false)
const local = ref(false)
const localId = ref('')
let refused = false
let trusted = null
let closed = false

onMounted(async () => {
  if (!editing) {
    canBeLocal.value = await actions.localAvailable()
  } else if (wantsNewPassword(standing.value)) {
    focusPassword()
  }
})

onBeforeUnmount(() => {
  closed = true
  selection.value.password = ''
})

const current = computed(() => (editing ? fleet.machines.find((machine) => machine.id === props.machine.id) || props.machine : null))
const status = computed(() => (editing ? fleet.status[props.machine.id] : null))
const values = computed(() => ({ label: form.label.trim(), host: form.host.trim(), port: Number(form.port), user: form.user.trim() }))
useFollowedName(form, () => current.value?.label)

const moved = computed(() => editing && (values.value.host !== current.value.host || values.value.port !== current.value.port))
const byPassword = computed(() => selection.value.choice === PASSWORD)
const currentChoice = computed(() => signInChoice(current.value))
const standing = computed(() => {
  const code = status.value?.error?.code
  return currentChoice.value === PASSWORD && PASSWORD_ERRORS.includes(code) ? code : ''
})
const keptPassword = computed(
  () => currentChoice.value === PASSWORD && !moved.value && values.value.user === current.value.user && !wantsNewPassword(standing.value)
)
const lacksPassword = computed(() => byPassword.value && !keptPassword.value && !selection.value.password)
const passwordProblem = computed(() => {
  if (busy.value) {
    return ''
  }
  return PASSWORD_ERRORS.includes(refusal.value) ? refusal.value : standing.value
})
const isLocal = computed(() => (editing ? Boolean(current.value.local) : local.value))
const sameConnection = computed(
  () =>
    !moved.value &&
    values.value.user === current.value.user &&
    selection.value.choice === currentChoice.value &&
    !selection.value.password &&
    (status.value?.state !== 'error' || values.value.label !== current.value.label)
)
const onlyName = computed(() => editing && (isLocal.value || sameConnection.value))
const dropping = computed(
  () => editing && !isLocal.value && selection.value.choice !== current.value.key && status.value?.error?.code !== 'key_unknown' && isLastUseOfKey(fleet.machines, current.value)
)
const SET_UP_LABELS = { none: 'key.createDroverKey', locked: 'key.unlock' }
const setUpLabel = computed(() => SET_UP_LABELS[keyStanding(fleet.key, fleet.keyError)] || 'key.setUp')
const lacksDeviceKey = computed(() => !isLocal.value && needsDeviceKey(selection.value, fleet.key.state))
const incomplete = computed(() => (isLocal.value ? editing && !values.value.label : remoteIncomplete.value))
const remoteIncomplete = computed(
  () =>
    !isKeySelectionComplete(selection.value) ||
    (lacksDeviceKey.value && !onlyName.value) ||
    (lacksPassword.value && !onlyName.value) ||
    !values.value.label ||
    !values.value.host ||
    !values.value.user ||
    !(values.value.port > 0 && values.value.port < 65536) ||
    (dropping.value && !confirmed.value)
)
const onWindows = computed(() => Boolean(probe.value?.windows || windowsServer.value))
const different = computed(() => Boolean(probe.value) && compareFingerprint(pasted.value, probe.value.fingerprint) === 'different')
const title = computed(() => {
  if (step.value === 'identity') {
    return t('machines.identityTitle')
  }
  if (step.value === 'authorize') {
    return t('machines.authorizeTitle')
  }
  return editing ? t('machines.edit', { label: current.value.label }) : t('machines.add')
})

const hooksPage = computed(() => editing && step.value === 'form' && !removing.value && status.value?.state === 'ok' && hooksOpen.value)
const shownTitle = computed(() => (hooksPage.value ? t('hooks.open') : title.value))

watch(
  () => status.value?.state === 'ok',
  (reached, was) => {
    if (was && !reached) {
      hooksOpen.value = false
    }
  }
)

const submitLabel = computed(() => {
  if (windows.value === 'announced') {
    return t('machines.continueAnyway')
  }
  return editing ? t('common.save') : t('common.continue')
})

async function closeHooks() {
  hooksOpen.value = false
  await nextTick()
  formElement.value?.querySelector('[data-opens="hooks"]')?.focus()
}

function forget() {
  refusal.value = ''
  error.value = ''
  refusedAt.value = ''
  windows.value = ''
}

function back() {
  forget()
  step.value = 'form'
}

function chooseKey() {
  forget()
  confirmed.value = false
}

async function focusPassword() {
  await nextTick()
  formElement.value?.querySelector('[data-field="password"]')?.focus()
}

async function run(job) {
  busy.value = true
  forget()
  try {
    await job()
  } catch (err) {
    console.error(err)
    await fail(err)
  }
  busy.value = false
  if (wantsNewPassword(refusal.value)) {
    focusPassword()
  }
}

function backToPassword(code) {
  step.value = 'form'
  if (wantsNewPassword(code)) {
    selection.value.password = ''
  }
}

async function learnServerKind() {
  if (probe.value) {
    windowsServer.value = probe.value.windows
  } else if (!serverKindAsked) {
    serverKindAsked = true
    windowsServer.value = await actions.announcesWindows(values.value.host, values.value.port)
  }
}

async function fail(err) {
  const { code } = normalizeError(err)
  refusal.value = code
  if (code === 'host_key_changed') {
    trusted = null
  }
  if (byPassword.value && PASSWORD_ERRORS.includes(code)) {
    backToPassword(code)
  } else if (code === 'auth_failed') {
    await learnServerKind()
    refusedAt.value = step.value === 'authorize' ? new Date().toLocaleTimeString(locale.value) : ''
    refused = true
    step.value = 'authorize'
  } else if (code === 'engine_required') {
    step.value = 'engine'
  } else if (code === 'windows_machine') {
    step.value = 'form'
    windows.value = 'shell'
  } else if (code === 'host_key_changed' && editing && !moved.value) {
    emit('review-host-key', current.value)
  } else if (code === 'key_file_unreadable' && fleet.key.deviceLock && selection.value.choice === IMPORT_KEY) {
    Object.assign(selection.value, { path: '', filePassphrase: '' })
    step.value = 'form'
    error.value = t(errorKey(err))
  } else {
    const silent = step.value === 'authorize' && refused && ['unreachable', 'timeout'].includes(code)
    error.value = t(silent ? 'machines.maybeBlocked' : errorKey(err))
  }
}

function finish(id) {
  if (editing && !removing.value) {
    actions.setQuiet(id, quiet.value)
  }
  emit('changed', id)
  emit('close')
}

async function save(withEngine = false) {
  if (byPassword.value && probe.value) {
    trusted = { host: values.value.host, port: values.value.port, presented: probe.value }
  }
  const saved = await actions.saveMachine({
    machine: current.value,
    form: values.value,
    hostKey: probe.value?.publicKey,
    selection: selection.value,
    cancelled: () => closed,
    withEngine
  })
  if (saved) {
    finish(saved.id)
  }
}

function submit() {
  const warned = windows.value === 'announced'
  return run(async () => {
    const confirmedBefore = trusted?.host === values.value.host && trusted.port === values.value.port ? trusted.presented : null
    probe.value = confirmedBefore
    windowsServer.value = null
    serverKindAsked = false
    pasted.value = ''
    refused = false
    if (isLocal.value && !editing) {
      await addLocal()
      return
    }
    if (onlyName.value) {
      await actions.renameMachine(current.value.id, values.value.label)
      finish(current.value.id)
      return
    }
    machineKey.value = await actions.previewKey(selection.value)
    if (confirmedBefore || (editing && !moved.value && current.value.hostKey)) {
      await save()
      return
    }
    const presented = await actions.probeMachine(values.value.host, values.value.port)
    if (warnsOfWindows(presented, warned)) {
      windows.value = 'announced'
      return
    }
    probe.value = presented
    step.value = 'identity'
  })
}

async function addLocal() {
  const added = await actions.addLocalMachine(values.value.label || t('machines.thisComputer'))
  emit('changed', added.id)
  if (['engine_required', 'engine_lost'].includes(fleet.status[added.id]?.needs?.code)) {
    localId.value = added.id
    step.value = 'engine'
    return
  }
  emit('close')
}

async function installLocalEngine() {
  await actions.installEngine(localId.value)
  const failure = fleet.engine[localId.value]?.error
  if (failure) {
    throw failure
  }
  emit('close')
}

function test() {
  return run(() => save())
}

async function installEngine() {
  installing.value = true
  await run(() => (localId.value ? installLocalEngine() : save(true)))
  installing.value = false
}

function remove() {
  return run(async () => {
    const { id } = current.value
    await actions.removeMachine(id)
    finish(id)
  })
}
</script>

<template>
  <DeviceKeyDialog v-if="showingKey" @close="showingKey = false" />
  <BaseDialog v-else :title="shownTitle" :back="hooksPage ? t('common.back') : ''" @back="closeHooks" @close="emit('close')">
    <form v-show="!removing && step === 'form'" id="machine-form" ref="formElement" @submit.prevent="submit">
      <div v-show="!hooksPage">
        <fieldset v-if="canBeLocal" class="machine-dialog__kinds" role="radiogroup" :aria-label="t('machines.kind')" :disabled="busy">
          <label class="machine-dialog__kind">
            <input v-model="local" type="radio" name="machine-kind" :value="false" @change="forget" />
            <span>{{ t('machines.remote') }}</span>
          </label>
          <label class="machine-dialog__kind">
            <input v-model="local" type="radio" name="machine-kind" :value="true" @change="forget" />
            <span>{{ t('machines.thisComputer') }}</span>
          </label>
        </fieldset>
        <p v-if="!editing" class="muted machine-dialog__needs">{{ t(isLocal ? 'machines.localNeeds' : 'machines.needs') }}</p>
        <fieldset v-if="isLocal" class="machine-dialog__fields" :disabled="busy">
          <label class="field">
            <span class="field__label">{{ t('machines.label') }}</span>
            <input v-model="form.label" class="field__input" :placeholder="t('machines.thisComputer')" maxlength="64" />
          </label>
        </fieldset>
        <fieldset v-else class="machine-dialog__fields" :disabled="busy">
          <label class="field">
            <span class="field__label">{{ t('machines.label') }}</span>
            <input v-model="form.label" class="field__input" :placeholder="t('machines.labelPlaceholder')" maxlength="64" />
          </label>
          <label class="field">
            <span class="field__label">{{ t('machines.host') }}</span>
            <input v-model="form.host" class="field__input" autocapitalize="off" autocorrect="off" spellcheck="false" @input="forget" />
          </label>
          <div class="machine-dialog__row">
            <label class="field machine-dialog__user">
              <span class="field__label">{{ t('machines.user') }}</span>
              <input v-model="form.user" class="field__input" autocapitalize="off" autocorrect="off" spellcheck="false" />
            </label>
            <label class="field machine-dialog__port">
              <span class="field__label">{{ t('machines.port') }}</span>
              <input v-model.number="form.port" class="field__input" type="number" min="1" max="65535" @input="forget" />
            </label>
          </div>
          <KeyChoice v-model="selection" :refusal="refusal" :problem="passwordProblem" :unchanged="keptPassword" @change="chooseKey" />
          <button v-if="lacksDeviceKey" class="button machine-dialog__set-up" type="button" @click="showingKey = true">
            {{ t(setUpLabel) }}
          </button>
          <button v-else-if="editing && !selection.choice" class="button button--ghost machine-dialog__link" type="button" @click="showingKey = true">
            {{ t('key.show') }}
          </button>
          <label v-if="dropping" class="machine-dialog__confirm">
            <input v-model="confirmed" type="checkbox" />
            <span>{{ t('key.dropConfirm') }}</span>
          </label>
        </fieldset>
        <SettingRow v-if="editing" :class="{ 'machine-dialog__notify': status?.state === 'ok' }" :name="t('settings.families.notifications')" beside>
          <template v-if="quiet" #about>{{ t('machines.quietHint') }}</template>
          <SwitchButton :on="!quiet" :label="t('settings.families.notifications')" :disabled="busy" @toggle="quiet = !quiet" />
        </SettingRow>
      </div>
      <AgentHooks v-if="editing && status?.state === 'ok'" :machine-id="current.id" :opened="hooksOpen" @open="hooksOpen = true" />
      <p v-if="windows" v-show="!hooksPage" class="machine-dialog__notice" role="alert">
        {{ t(windows === 'announced' ? 'machines.windowsAnnounced' : 'errors.windows_machine') }}
      </p>
    </form>
    <template v-if="removing">
      <p>{{ t('machines.removeConfirm', { label: current.label }) }}</p>
      <p v-if="isLastUseOfKey(fleet.machines, current)">{{ t('machines.removeKey') }}</p>
    </template>
    <template v-else-if="step === 'identity'">
      <p>{{ t('machines.identityIntro', { host: values.host }) }}</p>
      <HostKeyCheck v-model:pasted="pasted" :presented="probe" />
    </template>
    <template v-else-if="step === 'authorize'">
      <p>{{ t('machines.authorizeIntro') }}</p>
      <p v-if="windowsServer === null" class="muted">{{ t('machines.authorizeUnknown') }}</p>
      <template v-if="windowsServer">
        <p class="machine-dialog__step">{{ t('machines.authorizeWindows', WINDOWS_KEYS) }}</p>
        <CopyField :value="machineKey.publicKey" />
      </template>
      <template v-else>
        <p class="machine-dialog__step">{{ t('machines.authorizeRun', { user: values.user }) }}</p>
        <CopyField :value="machineKey.installCommand" />
        <p class="muted">{{ t('machines.authorizeExpect', { user: values.user }) }}</p>
        <template v-if="windowsServer === null">
          <p class="machine-dialog__step">{{ t('machines.authorizeIfWindows', WINDOWS_KEYS) }}</p>
          <CopyField :value="machineKey.publicKey" />
        </template>
      </template>
      <p class="machine-dialog__step">{{ t('machines.authorizeTest') }}</p>
      <p v-if="refusedAt" class="error-text" role="alert">{{ t('machines.stillRefused', { time: refusedAt, user: values.user }) }}</p>
    </template>
    <template v-else-if="step === 'engine'">
      <p>{{ t(localId ? 'machines.engineIntroLocal' : 'machines.engineIntro') }}</p>
      <p v-if="!localId && !onWindows" class="machine-dialog__step">{{ t('machines.engineKeeps') }}</p>
    </template>
    <p v-if="busy && step === 'form' && !removing && !onlyName && !isLocal" class="muted" role="status">{{ t('machines.checking') }}</p>
    <p v-if="error && !hooksPage" class="error-text" role="alert">{{ error }}</p>

    <template v-if="!hooksPage" #actions>
      <template v-if="removing">
        <button class="button" type="button" :disabled="busy" @click="removing = false">{{ t('common.cancel') }}</button>
        <button class="button button--danger" type="button" :disabled="busy" @click="remove">{{ t('common.remove') }}</button>
      </template>
      <template v-else-if="step === 'form'">
        <button v-if="editing" class="button button--danger machine-dialog__remove" type="button" :disabled="busy" @click="removing = true">
          {{ t('common.remove') }}
        </button>
        <button class="button" type="button" @click="emit('close')">{{ t('common.cancel') }}</button>
        <button class="button button--primary" type="submit" form="machine-form" :disabled="busy || incomplete">
          {{ submitLabel }}
        </button>
      </template>
      <template v-else>
        <button v-if="localId" class="button" type="button" :disabled="busy" @click="emit('close')">{{ t('common.close') }}</button>
        <button v-else class="button" type="button" :disabled="busy" @click="back">{{ t('common.back') }}</button>
        <button v-if="step === 'identity'" class="button button--primary" type="button" :disabled="busy || different" @click="test">
          {{ busy ? t('machines.testing') : t('machines.trust') }}
        </button>
        <button v-else-if="step === 'engine'" class="button button--primary" type="button" :disabled="busy" @click="installEngine">
          {{ installing ? t('machines.engineInstalling') : t('machines.engineInstall') }}
        </button>
        <button v-else class="button button--primary" type="button" :disabled="busy" @click="test">
          {{ busy ? t('machines.testing') : t('machines.test') }}
        </button>
      </template>
    </template>
  </BaseDialog>
</template>

<style lang="scss" scoped src="./MachineDialog.scss"></style>
