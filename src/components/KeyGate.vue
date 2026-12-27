<script setup>
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey } from '../shared/errors'
import { actions, fleet } from '../stores/fleet'

const { t } = useI18n()
const passphrase = ref('')
const repeat = ref('')
const busy = ref(false)
const error = ref('')

const creating = computed(() => fleet.key.state === 'missing')
const mismatch = computed(() => creating.value && fleet.key.needsPassphrase && repeat.value !== '' && repeat.value !== passphrase.value)
const blocked = computed(
  () => busy.value || (fleet.key.needsPassphrase && (passphrase.value.length < 8 || (creating.value && repeat.value !== passphrase.value)))
)

async function submit() {
  busy.value = true
  error.value = ''
  try {
    if (creating.value) {
      await actions.createKey(fleet.key.needsPassphrase ? passphrase.value : null)
    } else {
      await actions.unlockKey(passphrase.value)
    }
  } catch (err) {
    error.value = t(errorKey(err))
  }
  busy.value = false
}
</script>

<template>
  <main class="key-gate">
    <form class="key-gate__card" @submit.prevent="submit">
      <h1 class="key-gate__title">{{ creating ? t('key.createTitle') : t('key.unlockTitle') }}</h1>
      <template v-if="creating">
        <p>{{ t('key.createIntro') }}</p>
        <p class="muted">{{ fleet.key.needsPassphrase ? t('key.createPassphrase') : t('key.createKeyring') }}</p>
      </template>
      <p v-else>{{ t('key.unlockIntro') }}</p>

      <template v-if="fleet.key.needsPassphrase">
        <label class="field">
          <span class="field__label">{{ t('key.passphrase') }}</span>
          <input v-model="passphrase" class="field__input" type="password" autocomplete="off" autofocus />
          <span v-if="creating" class="field__hint">{{ t('key.passphraseHint') }}</span>
        </label>
        <label v-if="creating" class="field">
          <span class="field__label">{{ t('key.passphraseRepeat') }}</span>
          <input v-model="repeat" class="field__input" type="password" autocomplete="off" />
        </label>
        <p v-if="mismatch" class="error-text">{{ t('key.passphraseMismatch') }}</p>
      </template>

      <p v-if="error" class="error-text" role="alert">{{ error }}</p>
      <button class="button button--primary" type="submit" :disabled="blocked">
        {{ creating ? t('key.create') : t('key.unlock') }}
      </button>
    </form>
  </main>
</template>

<style lang="scss" scoped src="./KeyGate.scss"></style>
