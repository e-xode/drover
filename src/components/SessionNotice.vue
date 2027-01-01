<script setup>
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { currentNotice } from '../shared/notices'
import { actions, fleet } from '../stores/fleet'
import AppIcon from './AppIcon.vue'
import StateMark from './StateMark.vue'

defineProps({
  line: { type: Boolean, default: false }
})
const emit = defineEmits(['opened'])
const { t, te } = useI18n()
const notice = computed(() => currentNotice(fleet))

const what = computed(() => {
  const { state, label, count, counts } = notice.value
  if (count === 1) {
    return t(`notices.one.${state}`, { name: label })
  }
  if (counts.length === 1) {
    return t(`notices.many.${state}`, { count })
  }
  return counts.map((group) => t(`notices.counted.${group.name}`, { count: group.count }, group.count).replaceAll(' ', '\u00a0')).join(', ')
})

const where = computed(() => {
  const { count, state, kind, machines } = notice.value
  const place = machines.join(', ')
  const reason = `notices.kinds.${kind}`
  return count === 1 && state === 'waiting' && kind && te(reason) ? `${place} · ${t(reason)}` : place
})

function open() {
  if (actions.openNotice()) {
    emit('opened')
  }
}
</script>

<template>
  <div class="session-notice" :class="{ 'session-notice--line': line }" role="status">
    <Transition name="session-notice">
      <div v-if="notice" class="session-notice__box">
        <button class="session-notice__open" type="button" :data-tip="`${what} (${where})`" :aria-label="`${what} (${where})`" @click="open">
          <span class="session-notice__mark" aria-hidden="true"><StateMark :name="notice.state" /></span>
          <span class="session-notice__text">
            <span class="session-notice__what" :class="{ 'session-notice__what--mixed': notice.counts.length > 1 }">{{ what }}</span>
            <span class="session-notice__where">{{ where }}</span>
          </span>
        </button>
        <button class="button button--ghost button--icon" type="button" :data-tip="t('notices.close')" :aria-label="t('notices.close')" @click="actions.closeNotice()"><AppIcon name="close" /></button>
      </div>
    </Transition>
  </div>
</template>

<style lang="scss" scoped src="./SessionNotice.scss"></style>
