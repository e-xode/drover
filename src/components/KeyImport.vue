<script setup>
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey, normalizeError } from '../shared/errors'
import { actions, fleet } from '../stores/fleet'

const MIN_PASSPHRASE = 8

const props = defineProps({
  replacing: { type: Boolean, default: false }
})
const emit = defineEmits(['done', 'cancel'])
const { t } = useI18n()
const candidates = ref([])
const path = ref('')
const filePassphrase = ref('')
const passphrase = ref('')
const repeat = ref('')
const confirmed = ref(false)
const askFilePassphrase = ref(false)
const busy = ref(false)
const error = ref('')

const needsFilePassphrase = computed(
  () => askFilePassphrase.value || candidates.value.some((candidate) => candidate.path === path.value && candidate.encrypted)
)
const mismatch = computed(() => repeat.value !== '' && repeat.value !== passphrase.value)
const blocked = computed(
  () =>
    busy.value ||
    !path.value.trim() ||
    (props.replacing && !confirmed.value) ||
    (fleet.key.needsPassphrase && (passphrase.value.length < MIN_PASSPHRASE || repeat.value !== passphrase.value))
)

function forgetFileSecret() {
  askFilePassphrase.value = false
  filePassphrase.value = ''
  error.value = ''
}

onMounted(async () => {
  try {
    candidates.value = await actions.listKeyCandidates()
  } catch (err) {
    console.error(err)
    error.value = t(errorKey(err))
  }
})

async function submit() {
  busy.value = true
  error.value = ''
  try {
    await actions.importKey({
      path: path.value,
      filePassphrase: filePassphrase.value,
      passphrase: fleet.key.needsPassphrase ? passphrase.value : null,
      replace: props.replacing
    })
    emit('done')
  } catch (err) {
    console.error(err)
    askFilePassphrase.value ||= ['key_file_locked', 'bad_passphrase'].includes(normalizeError(err).code)
    error.value = t(errorKey(err))
  }
  busy.value = false
}
</script>

<template>
  <form class="key-import" @submit.prevent="submit">
    <p>{{ t('key.importIntro') }}</p>

    <fieldset v-if="candidates.length" class="key-import__found">
      <legend class="field__label">{{ t('key.importFound') }}</legend>
      <label v-for="candidate in candidates" :key="candidate.path" class="key-import__choice">
        <input v-model="path" type="radio" name="key-candidate" :value="candidate.path" @change="forgetFileSecret" />
        <span>{{ candidate.name }}</span>
        <span v-if="candidate.encrypted" class="muted">{{ t('key.importEncrypted') }}</span>
      </label>
    </fieldset>

    <label class="field">
      <span class="field__label">{{ t('key.importPath') }}</span>
      <input v-model="path" class="field__input" autocapitalize="off" autocorrect="off" spellcheck="false" @input="forgetFileSecret" />
      <span class="field__hint">{{ t('key.importPathHint') }}</span>
    </label>

    <label v-if="needsFilePassphrase" class="field">
      <span class="field__label">{{ t('key.importFilePassphrase') }}</span>
      <input v-model="filePassphrase" class="field__input" type="password" autocomplete="off" />
    </label>

    <template v-if="fleet.key.needsPassphrase">
      <label class="field">
        <span class="field__label">{{ t('key.importStorePassphrase') }}</span>
        <input v-model="passphrase" class="field__input" type="password" autocomplete="off" />
        <span class="field__hint">{{ t('key.passphraseHint') }}</span>
      </label>
      <label class="field">
        <span class="field__label">{{ t('key.passphraseRepeat') }}</span>
        <input v-model="repeat" class="field__input" type="password" autocomplete="off" />
      </label>
      <p v-if="mismatch" class="error-text">{{ t('key.passphraseMismatch') }}</p>
    </template>

    <label v-if="replacing" class="key-import__choice">
      <input v-model="confirmed" type="checkbox" />
      <span>{{ t('key.replaceConfirm') }}</span>
    </label>

    <p v-if="error" class="error-text" role="alert">{{ error }}</p>
    <div class="key-import__actions">
      <button class="button" type="button" :disabled="busy" @click="emit('cancel')">{{ t('common.back') }}</button>
      <button class="button button--primary" type="submit" :disabled="blocked">{{ t('key.importSubmit') }}</button>
    </div>
  </form>
</template>

<style lang="scss" scoped src="./KeyImport.scss"></style>
