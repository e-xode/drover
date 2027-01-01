<script setup>
defineProps({
  on: { type: Boolean, required: true },
  label: { type: String, required: true },
  disabled: { type: Boolean, default: false }
})
const emit = defineEmits(['toggle'])
</script>

<template>
  <button class="switch" type="button" role="switch" :aria-checked="on" :aria-label="label" :disabled="disabled" @click="emit('toggle')" />
</template>

<style lang="scss" scoped src="./SwitchButton.scss"></style>
