<script setup>
import { computed, onBeforeUnmount, reactive, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey, normalizeError } from '../shared/errors'
import { compareFingerprint } from '../shared/fingerprint'
import { isKeySelectionComplete, isLastUseOfKey, newKeySelection } from '../shared/keys'
import { actions, fleet } from '../stores/fleet'
import BaseDialog from './BaseDialog.vue'
import CopyField from './CopyField.vue'
import DeviceKeyDialog from './DeviceKeyDialog.vue'
import HostKeyCheck from './HostKeyCheck.vue'
import KeyChoice from './KeyChoice.vue'

const TMUX_INSTALL = 'sudo apt install tmux'
const WINDOWS_ADMIN_KEYS = 'C:\\ProgramData\\ssh\\administrators_authorized_keys'

const props = defineProps({
  machine: { type: Object, default: null }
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
const selection = ref(newKeySelection(props.machine?.key))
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
let refused = false
let closed = false

onBeforeUnmount(() => {
  closed = true
})

const current = computed(() => (editing ? fleet.machines.find((machine) => machine.id === props.machine.id) || props.machine : null))
const status = computed(() => (editing ? fleet.status[props.machine.id] : null))
const values = computed(() => ({ label: form.label.trim(), host: form.host.trim(), port: Number(form.port), user: form.user.trim() }))
const moved = computed(() => editing && (values.value.host !== current.value.host || values.value.port !== current.value.port))
const onlyName = computed(
  () =>
    editing &&
    !moved.value &&
    values.value.user === current.value.user &&
    selection.value.choice === current.value.key &&
    (status.value?.state !== 'error' || values.value.label !== current.value.label)
)
const dropping = computed(
  () => editing && selection.value.choice !== current.value.key && status.value?.error?.code !== 'key_unknown' && isLastUseOfKey(fleet.machines, current.value)
)
const incomplete = computed(
  () =>
    !isKeySelectionComplete(selection.value) ||
    !values.value.label ||
    !values.value.host ||
    !values.value.user ||
    !(values.value.port > 0 && values.value.port < 65536) ||
    (dropping.value && !confirmed.value)
)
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

const submitLabel = computed(() => {
  if (windows.value === 'announced') {
    return t('machines.continueAnyway')
  }
  return editing ? t('common.save') : t('common.continue')
})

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
  if (code === 'auth_failed') {
    await learnServerKind()
    refusedAt.value = step.value === 'authorize' ? new Date().toLocaleTimeString(locale.value) : ''
    refused = true
    step.value = 'authorize'
  } else if (code === 'tmux_missing') {
    step.value = 'tmux'
  } else if (code === 'windows_machine') {
    step.value = 'form'
    windows.value = 'shell'
  } else if (code === 'host_key_changed' && editing && !moved.value) {
    emit('review-host-key', current.value)
  } else {
    const silent = step.value === 'authorize' && refused && ['unreachable', 'timeout'].includes(code)
    error.value = t(silent ? 'machines.maybeBlocked' : errorKey(err))
  }
}

function finish(id) {
  emit('changed', id)
  emit('close')
}

async function save(withEngine = false) {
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
    probe.value = null
    windowsServer.value = null
    serverKindAsked = false
    pasted.value = ''
    refused = false
    if (onlyName.value) {
      await actions.renameMachine(current.value.id, values.value.label)
      finish(current.value.id)
      return
    }
    machineKey.value = await actions.previewKey(selection.value)
    if (editing && !moved.value && current.value.hostKey) {
      await save()
      return
    }
    const presented = await actions.probeMachine(values.value.host, values.value.port)
    if (presented.windows && !warned) {
      windows.value = 'announced'
      return
    }
    probe.value = presented
    step.value = 'identity'
  })
}

function test() {
  return run(() => save())
}

async function installEngine() {
  installing.value = true
  await run(() => save(true))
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
  <BaseDialog v-else :title="title" @close="emit('close')">
    <template v-if="removing">
      <p>{{ t('machines.removeConfirm', { label: current.label }) }}</p>
      <p v-if="isLastUseOfKey(fleet.machines, current)">{{ t('machines.removeKey') }}</p>
    </template>
    <form v-else-if="step === 'form'" id="machine-form" @submit.prevent="submit">
      <p class="muted machine-dialog__needs">{{ t('machines.needs') }}</p>
      <fieldset class="machine-dialog__fields" :disabled="busy">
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
        <KeyChoice v-model="selection" :refusal="refusal" @change="chooseKey" />
        <button v-if="editing && !selection.choice" class="button button--ghost machine-dialog__link" type="button" @click="showingKey = true">
          {{ t('key.show') }}
        </button>
        <label v-if="dropping" class="machine-dialog__confirm">
          <input v-model="confirmed" type="checkbox" />
          <span>{{ t('key.dropConfirm') }}</span>
        </label>
      </fieldset>
      <p v-if="windows" class="machine-dialog__notice" role="alert">
          {{ t(windows === 'announced' ? 'machines.windowsAnnounced' : 'errors.windows_machine') }}
        </p>
    </form>
    <template v-else-if="step === 'identity'">
      <p>{{ t('machines.identityIntro', { host: values.host }) }}</p>
      <HostKeyCheck v-model:pasted="pasted" :presented="probe" />
    </template>
    <template v-else-if="step === 'authorize'">
      <p>{{ t('machines.authorizeIntro') }}</p>
      <p v-if="windowsServer === null" class="muted">{{ t('machines.authorizeUnknown') }}</p>
      <template v-if="windowsServer">
        <p class="machine-dialog__step">{{ t('machines.authorizeWindows', { path: WINDOWS_ADMIN_KEYS }) }}</p>
        <CopyField :value="machineKey.publicKey" />
      </template>
      <template v-else>
        <p class="machine-dialog__step">{{ t('machines.authorizeRun', { user: values.user }) }}</p>
        <CopyField :value="machineKey.installCommand" />
        <p class="muted">{{ t('machines.authorizeExpect', { user: values.user }) }}</p>
        <template v-if="windowsServer === null">
          <p class="machine-dialog__step">{{ t('machines.authorizeIfWindows', { path: WINDOWS_ADMIN_KEYS }) }}</p>
          <CopyField :value="machineKey.publicKey" />
        </template>
      </template>
      <p class="machine-dialog__step">{{ t('machines.authorizeTest') }}</p>
      <p v-if="refusedAt" class="error-text" role="alert">{{ t('machines.stillRefused', { time: refusedAt, user: values.user }) }}</p>
    </template>
    <template v-else>
      <p>{{ t('machines.tmuxIntro') }}</p>
      <p class="machine-dialog__step">{{ t('machines.tmuxInstead') }}</p>
      <CopyField :value="TMUX_INSTALL" />
    </template>
    <p v-if="busy && step === 'form' && !removing && !onlyName" class="muted" role="status">{{ t('machines.checking') }}</p>
    <p v-if="error" class="error-text" role="alert">{{ error }}</p>

    <template #actions>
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
        <button class="button" type="button" :disabled="busy" @click="back">{{ t('common.back') }}</button>
        <button v-if="step === 'identity'" class="button button--primary" type="button" :disabled="busy || different" @click="test">
          {{ busy ? t('machines.testing') : t('machines.trust') }}
        </button>
        <template v-else-if="step === 'tmux'">
          <button class="button" type="button" :disabled="busy" @click="test">
            {{ busy && !installing ? t('machines.testing') : t('machines.testAgain') }}
          </button>
          <button class="button button--primary" type="button" :disabled="busy" @click="installEngine">
            {{ installing ? t('machines.engineInstalling') : t('machines.engineInstall') }}
          </button>
        </template>
        <button v-else class="button button--primary" type="button" :disabled="busy" @click="test">
          {{ busy ? t('machines.testing') : t('machines.test') }}
        </button>
      </template>
    </template>
  </BaseDialog>
</template>

<style lang="scss" scoped src="./MachineDialog.scss"></style>
