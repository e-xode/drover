<script setup>
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { backend } from '../backend'
import { errorKey } from '../shared/errors'
import { draftOf, keepDraft, typedText, withSpoken } from '../shared/prompt'
import { createTapGuard } from '../shared/tapGuard'
import { useChoice } from '../shared/useChoice'
import { useHeld } from '../shared/useHeld'
import { fleet } from '../stores/fleet'
import AppIcon from './AppIcon.vue'

const STOP_REST_MS = 1000
const ANSWERS = [
  { id: 'esc', label: 'keys.esc', sequence: '\x1b' },
  { id: 'up', text: '↑', sequence: '\x1b[A' },
  { id: 'down', text: '↓', sequence: '\x1b[B' },
  { id: 'enter', text: '↵', title: 'keys.enter', sequence: '\r' }
]

const props = defineProps({
  draftId: { type: String, required: true },
  pane: { type: Object, default: null },
  waiting: { type: Boolean, default: false },
  readWaiting: { type: Function, required: true },
  state: { type: String, default: null },
  keysOpen: { type: Boolean, default: false }
})
const emit = defineEmits(['report', 'inserted-only', 'keys'])
const { t } = useI18n()
const area = ref(null)
const listening = ref(false)
const dictates = backend.dictates()
const draft = computed(() => draftOf(props.draftId))
const sending = ref(false)
const ready = computed(() => Boolean(typedText(draft.value)))
const sendLabel = computed(() => t(props.waiting ? 'prompt.insert' : 'prompt.send'))

const { finger, keyboard } = useHeld()
const guard = createTapGuard()
const writing = ref(false)
const stopping = ref(false)
const stopRests = ref(false)
let stopTimer = null
const wantsChoice = computed(() => props.state === 'waiting' && !draft.value && !writing.value)
const choosing = useChoice({ draftId: () => props.draftId, wanted: wantsChoice, finger, keyboard, swap: () => guard.swap() })
const marked = computed(() => wantsChoice.value && !choosing.value)

watch(
  [() => props.state === 'working', finger],
  ([working]) => {
    if (stopping.value !== working && !finger.value) {
      stopping.value = working
      guard.swap()
    }
  },
  { immediate: true }
)

watch(
  () => props.draftId,
  () => (stopping.value = props.state === 'working')
)

watch(
  () => [props.draftId, props.state === 'waiting'],
  () => (writing.value = false)
)

function press(sequence) {
  if (guard.accepts()) {
    emit('inserted-only', false)
    props.pane?.sendKey?.(sequence)
  }
}

function stop() {
  if (!guard.accepts()) {
    return
  }
  props.pane?.sendKey?.('\x1b')
  stopRests.value = true
  stopTimer = setTimeout(() => (stopRests.value = false), STOP_REST_MS)
}

function bringField() {
  if (guard.accepts()) {
    writing.value = true
  }
}

function fit() {
  const field = area.value
  if (field) {
    field.style.height = 'auto'
    field.style.height = field.scrollHeight ? `${field.scrollHeight}px` : ''
  }
}

function write(event) {
  emit('inserted-only', false)
  keepDraft(props.draftId, event.target.value)
}

async function send() {
  const id = props.draftId
  const pane = props.pane
  const written = draft.value
  const text = typedText(written)
  if (!text || sending.value) {
    return
  }
  const saidInsert = props.waiting
  sending.value = true
  emit('inserted-only', false)
  const held = await props.readWaiting()
  sending.value = false
  if (!pane?.submit?.(text, { enter: !held })) {
    emit('report', 'errors.terminal_not_found')
    return
  }
  guard.swap()
  writing.value = false
  if (draftOf(id) === written) {
    keepDraft(id, '')
  }
  emit('report', '')
  emit('inserted-only', held === 'unread' && !saidInsert && props.draftId === id)
}

async function dictate() {
  if (!guard.accepts()) {
    return
  }
  const asked = props.draftId
  listening.value = true
  emit('report', '')
  try {
    const heard = await backend.dictate(fleet.settings.language)
    keepDraft(asked, withSpoken(draftOf(asked), heard))
  } catch (err) {
    console.error(err)
    emit('report', errorKey(err))
  }
  listening.value = false
}

watch(() => [props.draftId, draft.value, choosing.value], fit, { flush: 'post' })
onMounted(fit)
onBeforeUnmount(() => clearTimeout(stopTimer))
</script>

<template>
  <form class="prompt" :class="{ 'prompt--off': pane?.attached === false }" @submit.prevent="send">
    <button class="prompt__round prompt__keys" :class="{ 'prompt__keys--open': keysOpen }" type="button" :aria-expanded="keysOpen" :title="t('prompt.keys')" :aria-label="t('prompt.keys')" @mousedown.prevent @click="emit('keys')">
      <AppIcon name="keyboard" />
      <span v-if="marked" class="prompt__mark" role="status" :aria-label="t('states.waiting')"></span>
    </button>
    <template v-if="choosing">
      <button class="prompt__round prompt__action prompt__pencil" type="button" :title="t('prompt.write')" :aria-label="t('prompt.write')" @mousedown.prevent @click="bringField">
        <AppIcon name="edit" />
      </button>
      <button v-for="key in ANSWERS" :key="key.id" class="prompt__answer" type="button" :aria-label="key.title && t(key.title)" @mousedown.prevent @click="press(key.sequence)">
        {{ key.text || t(key.label) }}
      </button>
    </template>
    <template v-else>
      <div class="prompt__room">
        <div class="prompt__field">
          <textarea
            ref="area"
            class="prompt__text"
            rows="1"
            :value="draft"
            :placeholder="t('prompt.placeholder')"
            :aria-label="t('prompt.label')"
            @input="write"
            @focus="pane?.disarmCtrl?.()"
          ></textarea>
          <button v-if="dictates" class="prompt__round prompt__mic" type="button" :disabled="listening" :title="t('prompt.dictate')" :aria-label="t('prompt.dictate')" @mousedown.prevent @click="dictate">
            <AppIcon name="mic" />
          </button>
        </div>
      </div>
      <button v-if="ready" class="prompt__round prompt__action prompt__send" type="submit" :disabled="sending" :title="sendLabel" :aria-label="sendLabel" @mousedown.prevent>
        <AppIcon name="send" />
      </button>
      <button v-else-if="stopping" class="prompt__round prompt__action prompt__stop" type="button" :disabled="stopRests" :title="t('prompt.stop')" :aria-label="t('prompt.stop')" @mousedown.prevent @click="stop">
        <AppIcon name="stop" />
      </button>
    </template>
  </form>
</template>

<style lang="scss" scoped src="./PromptField.scss"></style>
