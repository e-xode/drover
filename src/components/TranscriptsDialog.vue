<script setup>
import { computed, onBeforeUnmount, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { transcripts } from '../shared/transcripts'
import AppIcon from './AppIcon.vue'
import BaseDialog from './BaseDialog.vue'

const COPIED_MS = 1500

const emit = defineEmits(['close'])
const { t, locale } = useI18n()
const copied = ref(0)
const asking = ref(false)
const texts = new Map()
let timer = null

transcripts.purge()

const days = computed(() => transcripts.byDay())
const clock = computed(() => new Intl.DateTimeFormat(locale.value, { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' }))

function select(id) {
  const range = document.createRange()
  range.selectNodeContents(texts.get(id))
  const selection = window.getSelection()
  selection.removeAllRanges()
  selection.addRange(range)
}

async function copy({ id, text }) {
  try {
    await navigator.clipboard.writeText(text)
    clearTimeout(timer)
    copied.value = id
    timer = setTimeout(() => (copied.value = 0), COPIED_MS)
  } catch (err) {
    console.error(err)
    select(id)
  }
}

function erase() {
  transcripts.eraseAll()
  asking.value = false
}

onBeforeUnmount(() => clearTimeout(timer))
</script>

<template>
  <BaseDialog class="transcripts" :title="t('transcripts.title')" @close="emit('close')">
    <template v-if="days.length">
      <p class="transcripts__note">{{ t('transcripts.note') }}</p>
      <section v-for="group in days" :key="group.day" class="transcripts__day">
        <h3 class="transcripts__heading">{{ t(`transcripts.${group.day}`) }}</h3>
        <ul class="transcripts__list">
          <li v-for="entry in group.entries" :key="entry.id" class="transcripts__entry">
            <time class="transcripts__time">{{ clock.format(entry.at) }}</time>
            <p :ref="(element) => texts.set(entry.id, element)" class="transcripts__text">{{ entry.text }}</p>
            <button class="button button--ghost button--icon" type="button" :data-tip="t(copied === entry.id ? 'common.copied' : 'common.copy')" :aria-label="t(copied === entry.id ? 'common.copied' : 'common.copy')" @click="copy(entry)">
              <AppIcon :name="copied === entry.id ? 'check' : 'copy'" />
            </button>
          </li>
        </ul>
      </section>
    </template>
    <p v-else class="transcripts__empty">{{ t('transcripts.empty') }}</p>
    <span class="visually-hidden" role="status">{{ copied ? t('common.copied') : '' }}</span>
    <template v-if="days.length" #actions>
      <template v-if="asking">
        <p class="transcripts__ask">{{ t('transcripts.ask') }}</p>
        <button class="button" type="button" @click="asking = false">{{ t('common.cancel') }}</button>
        <button class="button button--danger" type="button" @click="erase">{{ t('transcripts.erase') }}</button>
      </template>
      <button v-else class="button" type="button" @click="asking = true">{{ t('transcripts.eraseAll') }}</button>
    </template>
  </BaseDialog>
</template>

<style lang="scss" scoped src="./TranscriptsDialog.scss"></style>
