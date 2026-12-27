<script setup>
import { onMounted, ref } from 'vue'

const props = defineProps({
  value: { type: String, required: true },
  label: { type: String, required: true },
  maxlength: { type: Number, required: true },
  allowEmpty: { type: Boolean, default: false }
})
const emit = defineEmits(['submit', 'cancel'])
const initial = props.value
const text = ref(initial)
const input = ref(null)
let finished = false

function finish(keep) {
  if (finished) {
    return
  }
  finished = true
  const next = text.value.trim()
  if (keep && (next || props.allowEmpty) && next !== initial) {
    emit('submit', next)
  } else {
    emit('cancel')
  }
}

onMounted(() => {
  input.value.focus()
  input.value.select()
})
</script>

<template>
  <input
    ref="input"
    v-model="text"
    class="inline-rename"
    :aria-label="label"
    :maxlength="maxlength"
    autocapitalize="off"
    autocorrect="off"
    spellcheck="false"
    @keydown.enter.prevent="finish(true)"
    @keydown.esc.prevent.stop="finish(false)"
    @blur="finish(true)"
  />
</template>

<style lang="scss" scoped src="./InlineRename.scss"></style>
