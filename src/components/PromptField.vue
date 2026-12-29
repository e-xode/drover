<script setup>
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { backend } from '../backend'
import { errorKey } from '../shared/errors'
import { draftOf, keepDraft, typedText, withSpoken } from '../shared/prompt'
import { fleet } from '../stores/fleet'
import AppIcon from './AppIcon.vue'

const props = defineProps({
  draftId: { type: String, required: true },
  pane: { type: Object, default: null },
  waiting: { type: Boolean, default: false },
  keysOpen: { type: Boolean, default: false }
})
const emit = defineEmits(['report', 'keys'])
const { t } = useI18n()
const area = ref(null)
const listening = ref(false)
const dictates = backend.dictates()
const draft = computed(() => draftOf(props.draftId))
const ready = computed(() => Boolean(typedText(draft.value)))
const sendLabel = computed(() => t(props.waiting ? 'prompt.insert' : 'prompt.send'))

function fit() {
  const field = area.value
  if (field) {
    field.style.height = 'auto'
    field.style.height = field.scrollHeight ? `${field.scrollHeight}px` : ''
  }
}

function write(event) {
  keepDraft(props.draftId, event.target.value)
}

function send() {
  const text = typedText(draft.value)
  if (!text) {
    return
  }
  if (!props.pane?.submit?.(text, { enter: !props.waiting })) {
    emit('report', 'errors.terminal_not_found')
    return
  }
  keepDraft(props.draftId, '')
  emit('report', '')
}

async function dictate() {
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

watch(() => [props.draftId, draft.value], fit, { flush: 'post' })
onMounted(fit)
</script>

<template>
  <form class="prompt" @submit.prevent="send">
    <button class="prompt__keys" :class="{ 'prompt__keys--open': keysOpen }" type="button" :aria-expanded="keysOpen" :title="t('prompt.keys')" :aria-label="t('prompt.keys')" @mousedown.prevent @click="emit('keys')">
      <AppIcon name="keyboard" />
    </button>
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
        <button v-if="dictates" class="prompt__mic" type="button" :disabled="listening" :title="t('prompt.dictate')" :aria-label="t('prompt.dictate')" @mousedown.prevent @click="dictate">
          <AppIcon name="mic" />
        </button>
      </div>
    </div>
    <button v-if="ready" class="prompt__send" type="submit" :title="sendLabel" :aria-label="sendLabel" @mousedown.prevent>
      <AppIcon name="send" />
    </button>
  </form>
</template>

<style lang="scss" scoped src="./PromptField.scss"></style>
