<script setup>
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey } from '../shared/errors'
import { TAB_KINDS, isValidSessionName, suggestSessionName } from '../shared/names'
import { actions } from '../stores/fleet'
import BaseDialog from './BaseDialog.vue'

const props = defineProps({
  machine: { type: Object, required: true }
})
const emit = defineEmits(['close'])
const { t } = useI18n()
const name = ref('')
const directory = ref('')
const kind = ref('claude')
const busy = ref(false)
const error = ref('')
const valid = computed(() => isValidSessionName(name.value))

function normalizeName() {
  name.value = suggestSessionName(name.value)
}

async function create() {
  busy.value = true
  error.value = ''
  try {
    await actions.addTab(props.machine.id, name.value, kind.value, directory.value.trim())
    emit('close')
  } catch (err) {
    error.value = t(errorKey(err))
  }
  busy.value = false
}
</script>

<template>
  <BaseDialog :title="t('sessions.createTitle', { label: machine.label })" @close="emit('close')">
    <form id="session-form" @submit.prevent="create">
      <label class="field">
        <span class="field__label">{{ t('sessions.name') }}</span>
        <input
          v-model="name"
          class="field__input"
          :placeholder="t('sessions.namePlaceholder')"
          maxlength="32"
          autocapitalize="off"
          autocorrect="off"
          spellcheck="false"
          @blur="normalizeName"
        />
        <span class="field__hint">{{ t('sessions.nameHint') }}</span>
      </label>
      <label class="field">
        <span class="field__label">{{ t('sessions.directory') }}</span>
        <input
          v-model="directory"
          class="field__input"
          :placeholder="t('sessions.directoryPlaceholder')"
          autocapitalize="off"
          autocorrect="off"
          spellcheck="false"
        />
      </label>
      <fieldset class="session-dialog__kinds">
        <legend class="field__label">{{ t('sessions.firstTab') }}</legend>
        <label v-for="option in TAB_KINDS" :key="option" class="session-dialog__kind">
          <input v-model="kind" type="radio" name="kind" :value="option" />
          {{ t(`kinds.${option}`) }}
        </label>
      </fieldset>
    </form>
    <p v-if="error" class="error-text" role="alert">{{ error }}</p>
    <template #actions>
      <button class="button" type="button" @click="emit('close')">{{ t('common.cancel') }}</button>
      <button class="button button--primary" type="submit" form="session-form" :disabled="busy || !valid">{{ t('sessions.create') }}</button>
    </template>
  </BaseDialog>
</template>

<style lang="scss" scoped src="./SessionDialog.scss"></style>
