<script setup>
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'

const props = defineProps({
  value: { type: String, required: true }
})
const { t } = useI18n()
const copied = ref(false)
const block = ref(null)

function selectBlock() {
  const range = document.createRange()
  range.selectNodeContents(block.value)
  const selection = window.getSelection()
  selection.removeAllRanges()
  selection.addRange(range)
}

async function copy() {
  try {
    await navigator.clipboard.writeText(props.value)
    copied.value = true
    setTimeout(() => {
      copied.value = false
    }, 1500)
  } catch (err) {
    console.error(err)
    selectBlock()
  }
}
</script>

<template>
  <div class="copy-field">
    <code ref="block" class="code-block">{{ value }}</code>
    <button class="button" type="button" @click="copy">{{ copied ? t('common.copied') : t('common.copy') }}</button>
  </div>
</template>

<style lang="scss" scoped src="./CopyField.scss"></style>
