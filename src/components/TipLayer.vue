<script setup>
import { onBeforeUnmount, onMounted, ref } from 'vue'
import { watchTips } from '../shared/tips'

const frame = ref(null)
const tip = ref(null)
const bubble = ref(null)
let stop = null

onMounted(() => {
  stop = watchTips({ page: document, view: window, frame: frame.value, tip: tip.value, bubble: bubble.value })
})
onBeforeUnmount(() => stop?.())
</script>

<template>
  <div ref="frame" class="tip-frame" aria-hidden="true">
    <div ref="tip" class="tip">
      <div ref="bubble" class="tip__bubble"></div>
    </div>
  </div>
</template>

<style lang="scss" scoped src="./TipLayer.scss"></style>
