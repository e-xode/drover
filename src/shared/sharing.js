import { inOrder } from './order'

export function sharedOnto(shown, listed) {
  const labels = new Map(listed.map((machine) => [machine.id, machine.label]))
  const renamed = shown.map((machine) => (labels.has(machine.id) ? { ...machine, label: labels.get(machine.id) } : machine))
  return inOrder(
    renamed,
    listed.map((machine) => machine.id),
    'id'
  )
}
