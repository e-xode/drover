import { watch } from 'vue'

export function useFollowedName(form, name) {
  watch(name, (label, before) => {
    if (label !== undefined && form.label === before) {
      form.label = label
    }
  })
}
