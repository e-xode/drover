import { computed, ref } from 'vue'
import { offersSend } from './promptControl'

export function createSendOffer(kind) {
  const offer = ref('')

  function withdraw() {
    offer.value = ''
  }

  return {
    pending: computed(() => offer.value !== ''),
    echoed: computed(() => offersSend(kind()) && (offer.value === 'seen' || (kind() === 'opencode' && offer.value === 'inserted'))),
    withdraw,
    inserted() {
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
    }
  }
}
