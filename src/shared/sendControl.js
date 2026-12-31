import { computed, ref, watch } from 'vue'
import { offersSend } from './promptControl'
import { createTapGuard } from './tapGuard'

const TYPING_EVENTS = ['keydown', 'compositionstart', 'paste']

export function createSendControl({ kind, attached, veiled, connected, placed, write, disarm }) {
  const offer = ref('')
  const guard = createTapGuard()
  let edits = 0

  function withdraw() {
    offer.value = ''
  }

  function edited() {
    edits += 1
  }

  const sendable = computed(() => offer.value === 'seen' && offersSend(kind()) && attached() && !veiled())

  watch(kind, withdraw, { flush: 'sync' })
  watch(
    attached,
    (now) => {
      if (!now) {
        withdraw()
      }
    },
    { flush: 'sync' }
  )

  return {
    pending: computed(() => offer.value !== ''),
    sendable,
    edits: () => edits,
    inserted() {
      edits = 0
      if (offersSend(kind()) && offer.value !== 'seen') {
        offer.value = 'inserted'
      }
    },
    filled(filled) {
      if (filled && offer.value === 'inserted') {
        offer.value = 'seen'
      } else if (!filled && offer.value === 'seen') {
        withdraw()
      }
    },
    pressed(sequence) {
      edited()
      write(sequence)
    },
    submit() {
      if (!sendable.value || !placed() || !connected()) {
        return false
      }
      withdraw()
      disarm()
      write('\r')
      guard.swap()
      return true
    },
    acceptsTap: () => guard.accepts(),
    listen(element) {
      TYPING_EVENTS.forEach((event) => element.addEventListener(event, edited, true))
      return () => TYPING_EVENTS.forEach((event) => element.removeEventListener(event, edited, true))
    }
  }
}
