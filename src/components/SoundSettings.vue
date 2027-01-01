<script setup>
import { useI18n } from 'vue-i18n'
import { backend } from '../backend'
import { cues } from '../shared/cues'
import { SOUNDS } from '../shared/sounds'
import { actions, fleet } from '../stores/fleet'
import AppIcon from './AppIcon.vue'
import SwitchButton from './SwitchButton.vue'

const { t } = useI18n()

const nameOf = (sound) => t(`settings.sounds.names.${sound}`)

async function preview(sound) {
  cues.wake()
  await cues.play(sound, backend.listenFreelyHush)
  await cues.rest()
}

function toggle(sound) {
  const { off } = fleet.sounds
  actions.setSounds({ off: SOUNDS.filter((item) => off.includes(item) !== (item === sound)) })
}
</script>

<template>
  <div class="sounds">
    <div class="sounds__row sounds__row--all">
      <span class="sounds__name">{{ t('settings.sounds.all') }}</span>
      <SwitchButton :on="fleet.sounds.on" :label="t('settings.sounds.all')" @toggle="actions.setSounds({ on: !fleet.sounds.on })" />
    </div>
    <ul class="sounds__list">
      <li v-for="sound in SOUNDS" :key="sound" class="sounds__row" :class="{ 'sounds__row--muted': !fleet.sounds.on }">
        <span class="sounds__name">{{ nameOf(sound) }}</span>
        <button class="button button--ghost button--icon" type="button" :data-tip="t('settings.sounds.play', { sound: nameOf(sound) })" :aria-label="t('settings.sounds.play', { sound: nameOf(sound) })" @click="preview(sound)"><AppIcon name="play" /></button>
        <SwitchButton :on="!fleet.sounds.off.includes(sound)" :label="nameOf(sound)" :disabled="!fleet.sounds.on" @toggle="toggle(sound)" />
      </li>
    </ul>
  </div>
</template>

<style lang="scss" scoped src="./SoundSettings.scss"></style>
