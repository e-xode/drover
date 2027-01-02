<script setup>
import { nextTick, onBeforeUnmount, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { demo } from '../shared/demo'
import { movedTo } from '../shared/dragGeometry'
import { errorKey } from '../shared/errors'
import { moveStep } from '../shared/keyboard'
import { isHidden } from '../shared/hidden'
import { machineKeyNeed } from '../shared/keys'
import { isOffline, isReturning } from '../shared/link'
import { woven } from '../shared/order'
import { isQuiet } from '../shared/quiet'
import { asideMark, machineFinished, machineState, sessionFinished, sessionState } from '../shared/states'
import { useDragSlot } from '../shared/useDragSlot'
import { actions, fleet } from '../stores/fleet'
import AppIcon from './AppIcon.vue'
import InlineRename from './InlineRename.vue'
import SessionNotice from './SessionNotice.vue'
import ShareCard from './ShareCard.vue'
import StateMark from './StateMark.vue'

defineProps({
  canFullscreen: { type: Boolean, default: false },
  fullscreen: { type: Boolean, default: false }
})
const emit = defineEmits(['add-machine', 'open-settings', 'review-host-key', 'edit-machine', 'set-up-key', 'navigate', 'toggle-fullscreen', 'try-demo', 'delete-session'])
const { t, te } = useI18n()
const renaming = ref(null)
const failure = ref(null)
const creating = ref(null)
const settingsButton = ref(null)
const SHELF = ':hidden'
const REPEAT_GUARD_MS = 500
const list = ref(null)
const announced = ref('')
let guardedUntil = 0
const drag = useDragSlot({ scroller: list, axis: 'y', ids: listedRows, onDrop: drop, onHold: (held) => actions.holdMachines('drag', held) })

watch(renaming, (edited) => actions.holdMachines('rename', Boolean(edited)))
onBeforeUnmount(() => actions.holdMachines('rename', false))

function listedRows() {
  return JSON.stringify(fleet.machines.map((machine) => [machine.id, isCollapsed(machine.id), rowsOf(machine.id).map((row) => row.key)]))
}

function drop(order, container, id) {
  const machineId = container.dataset.dragMachine
  return machineId ? reorderSessions(machineId, order) : reorderMachines(id, order)
}

function reorderMachines(machineId, ids) {
  return attempt(machineId, () => actions.orderMachines(ids))
}

function reorderSessions(machineId, shown) {
  const names = woven(
    sessionsOf(machineId).map((session) => session.name),
    shown
  )
  return attempt(machineId, () => actions.orderSessions(machineId, names))
}

async function shift(event, ids, id, name, reorder) {
  const step = moveStep(event, 'y')
  if (!step || renaming.value) {
    return
  }
  event.preventDefault()
  const from = ids.indexOf(id)
  const to = from + step
  if (from < 0 || to < 0 || to >= ids.length) {
    return
  }
  announced.value = t('sessions.moved', { name, position: to + 1, count: ids.length })
  const focused = event.target
  reorder(movedTo(ids, from, to))
  await nextTick()
  focused.focus()
  focused.scrollIntoView({ block: 'nearest' })
}

function shiftMachine(event, machine) {
  const ids = fleet.machines.map((item) => item.id)
  return shift(event, ids, machine.id, machine.label, (order) => reorderMachines(machine.id, order))
}

function shiftSession(event, machineId, row) {
  const names = rowsOf(machineId)
    .filter((item) => item.session && !item.aside)
    .map((item) => item.key)
  return shift(event, names, row.session.name, row.session.label, (order) => reorderSessions(machineId, order))
}

function isCollapsed(machineId) {
  return fleet.collapsed.includes(machineId)
}

function setCollapsed(machineId, value) {
  actions.fold(machineId, value)
}

function unfold(machineId) {
  setCollapsed(machineId, false)
}

function focusSettings() {
  settingsButton.value?.focus()
}

defineExpose({ unfold, focusSettings })

function sessionsOf(machineId) {
  return fleet.sessions[machineId] || []
}

function asideOf(machineId) {
  return sessionsOf(machineId).filter((session) => isHidden(fleet, machineId, session.name))
}

function isPeeked(machineId) {
  return fleet.peeked.includes(machineId)
}

function rowsOf(machineId) {
  const aside = asideOf(machineId)
  const inColumn = sessionsOf(machineId).filter((session) => !aside.includes(session))
  if (aside.length === 0) {
    return inColumn.map((session) => ({ key: session.name, session, aside: false }))
  }
  const peeked = isPeeked(machineId) ? aside : []
  return [
    ...inColumn.map((session) => ({ key: session.name, session, aside: false })),
    { key: SHELF, count: aside.length },
    ...peeked.map((session) => ({ key: session.name, session, aside: true }))
  ]
}

function hiddenCount(count) {
  return t('sessions.hidden', { count }, count)
}

function sessionCount(machineId) {
  const count = sessionsOf(machineId).length
  const sessions = t('sessions.count', { count }, count)
  const aside = asideOf(machineId).length
  return aside ? t('sessions.countWithHidden', { sessions, hidden: hiddenCount(aside) }) : sessions
}

function holdsShownAside(machineId) {
  return fleet.selection?.machineId === machineId && isHidden(fleet, machineId, fleet.selection.session)
}

function shelfMark(machineId) {
  return isPeeked(machineId) || isLost(machineId) ? null : asideMark(fleet, machineId)
}

function asideLabel(row) {
  return t(row.aside ? 'sessions.unhide' : 'sessions.hide', { name: row.session.label })
}

function deleteLabel(row) {
  return t('sessions.delete', { name: row.session.label })
}

function askToDelete(machineId, session) {
  emit('delete-session', { machineId, name: session.name, label: session.label, tabs: session.tabs.length })
}

function guardRepeatedClick(event) {
  guardedUntil = event.timeStamp + REPEAT_GUARD_MS
}

async function setAside(event, machineId, session, aside) {
  guardRepeatedClick(event)
  attempt(machineId, () => (aside ? actions.hide(machineId, session) : actions.unhide(machineId, session)))
  if (event.detail === 0) {
    await nextTick()
    list.value?.querySelector(`[data-shelf="${machineId}"]`)?.focus()
  }
}

function filterSidebarClick(event) {
  if (event.detail > 1 && event.timeStamp < guardedUntil) {
    event.preventDefault()
    event.stopPropagation()
    return
  }
  drag.filterClick(event)
}

function tabCount(session) {
  return t('sessions.tabs', { count: session.tabs.length }, session.tabs.length)
}

function startRename(machineId, session = '') {
  failure.value = null
  renaming.value = { machineId, session }
}

function isRenaming(machineId, session = '') {
  return renaming.value?.machineId === machineId && renaming.value?.session === session
}

async function attempt(machineId, job) {
  failure.value = null
  try {
    await job()
    return true
  } catch (err) {
    console.error(err)
    failure.value = { machineId, key: errorKey(err) }
    unfold(machineId)
    return false
  }
}

function rename(machineId, job) {
  renaming.value = null
  return attempt(machineId, job)
}

async function newSession(machineId) {
  creating.value = machineId
  const created = await attempt(machineId, () => actions.addSession(machineId))
  creating.value = null
  if (created) {
    setCollapsed(machineId, false)
    emit('navigate')
  }
}

function renameMachine(machineId, label) {
  return rename(machineId, () => actions.renameMachine(machineId, label))
}

function renameSession(machineId, session, text) {
  return rename(machineId, () => actions.renameSession(machineId, session, text.normalize('NFC')))
}

function isSelected(machineId, session) {
  return fleet.selection?.machineId === machineId && fleet.selection?.session === session
}

function open(machineId, session) {
  actions.select(machineId, session)
  emit('navigate')
}

function keyNeedOf(machine) {
  return machine.local ? '' : machineKeyNeed(errorOf(machine.id)?.code, fleet.key, fleet.keyError, machine.key)
}

function errorTextOf(machine) {
  return keyNeedOf(machine) === 'silent' ? 'key.keychainTitle' : errorKey(errorOf(machine.id))
}

function errorOf(machineId) {
  return fleet.status[machineId]?.error
}

function engineOf(machineId) {
  return fleet.engine[machineId]
}

function needsOf(machineId) {
  return fleet.status[machineId]?.needs
}

function updatesInPlace(machine) {
  return Boolean(machine.local && fleet.status[machine.id]?.outdated && needsOf(machine.id)?.code === 'engine_required')
}

function installLabel(machine) {
  const installing = engineOf(machine.id)?.installing
  if (updatesInPlace(machine)) {
    return installing ? t('machines.engineUpdating') : t('machines.engineUpdate')
  }
  return installing ? t('machines.engineInstalling') : t('machines.engineInstall')
}

function needsText(machine) {
  if (updatesInPlace(machine)) {
    return t('errors.engine_outdated_local')
  }
  const key = errorKey(needsOf(machine.id))
  return t(machine.local && te(`${key}_local`) ? `${key}_local` : key)
}

function renamedFrom(machineId) {
  return fleet.status[machineId]?.renamedFrom
}

function originOf(machine) {
  return machine.local ? t('machines.thisComputer') : `${machine.user}@${machine.host}`
}

function machineTitle(machine) {
  return [...new Set([machine.label, originOf(machine)])].join(' · ')
}

function isUnsaved(machineId) {
  return Boolean(fleet.status[machineId]?.unsaved) && !isCollapsed(machineId)
}

function canInstall(machineId) {
  return ['engine_required', 'engine_lost'].includes(needsOf(machineId)?.code)
}

function newSessionLabel(machineId) {
  return canInstall(machineId) ? t('machines.engineFirst') : t('machines.newSession')
}

function canUpdate(machineId) {
  return fleet.status[machineId]?.state === 'ok' && fleet.status[machineId].outdated && !needsOf(machineId) && !isCollapsed(machineId)
}

function isConnecting(machineId) {
  return fleet.status[machineId]?.state === 'loading'
}

function isLost(machineId) {
  return isOffline(fleet.status[machineId], sessionsOf(machineId))
}

function isComingBack(machineId) {
  return isReturning(fleet.status[machineId], sessionsOf(machineId))
}

function isDown(machineId) {
  return isLost(machineId) || isComingBack(machineId)
}

function isBusy(machineId) {
  return fleet.status[machineId]?.state === 'busy'
}

function isListed(machineId) {
  return ['ok', 'busy'].includes(fleet.status[machineId]?.state)
}

function frontState(machineId) {
  return isLost(machineId) ? null : machineState(fleet, machineId)
}

function dotOf(machine) {
  if (isDown(machine.id)) {
    return isLost(machine.id) && !isConnecting(machine.id) ? 'error' : 'loading'
  }
  return keyNeedOf(machine) === 'none' ? 'idle' : fleet.status[machine.id]?.state || 'idle'
}

function offlineLabel(machine) {
  return t('machines.offlineRetry', { label: machine.label })
}
</script>

<template>
  <nav class="sidebar" :aria-label="t('sessions.menu')" @pointerdown.capture="drag.forget" @click.capture="filterSidebarClick">
    <header class="sidebar__header">
      <span class="sidebar__brand">{{ t('app.name') }}</span>
      <button
        v-if="canFullscreen"
        class="button button--ghost button--icon"
        type="button"
        :data-tip="t(fullscreen ? 'fullscreen.leave' : 'fullscreen.enter')"
        :aria-label="t(fullscreen ? 'fullscreen.leave' : 'fullscreen.enter')"
        @click="emit('toggle-fullscreen')"
      >
        <AppIcon :name="fullscreen ? 'collapse' : 'expand'" />
      </button>
    </header>

    <div ref="list" class="sidebar__list scroll-edge">
      <span class="sidebar__imprint" data-drag-slot aria-hidden="true"></span>
      <template v-if="fleet.machines.length === 0">
        <p class="sidebar__empty muted">{{ t('machines.empty') }}</p>
        <button v-if="!demo" class="button button--link sidebar__demo" type="button" @click="emit('try-demo')">{{ t('demo.try') }}</button>
      </template>

      <section
        v-for="machine in fleet.machines"
        :key="machine.id"
        class="machine"
        :class="{ 'machine--collapsed': isCollapsed(machine.id), 'machine--current': isCollapsed(machine.id) && fleet.selection?.machineId === machine.id }"
        :data-drag-id="machine.id"
      >
        <header class="machine__header" @keydown="shiftMachine($event, machine)">
          <span class="machine__slot">
            <StateMark v-if="frontState(machine.id)" :name="frontState(machine.id)" :finished="machineFinished(fleet, machine.id)" />
            <span v-else class="machine__dot" :class="`machine__dot--${dotOf(machine)}`" aria-hidden="true"></span>
          </span>
          <InlineRename
            v-if="isRenaming(machine.id)"
            :value="machine.label"
            :label="t('machines.rename')"
            :maxlength="64"
            @submit="(label) => renameMachine(machine.id, label)"
            @cancel="renaming = null"
          />
          <span v-else class="machine__title" :data-tip="machineTitle(machine)" :aria-label="machineTitle(machine)" @pointerdown="drag.start" @dblclick="startRename(machine.id)">
            <span class="machine__label">{{ machine.label }}</span>
            <span v-if="isListed(machine.id) || isComingBack(machine.id)" class="machine__count" role="img" :aria-label="sessionCount(machine.id)" :data-tip="sessionCount(machine.id)">{{ sessionsOf(machine.id).length }}</span>
            <span v-if="isQuiet(fleet, machine.id)" class="machine__quiet" role="img" :aria-label="t('notices.quiet')" :data-tip="t('notices.quiet')"><AppIcon name="quiet" /></span>
          </span>
          <button v-if="isLost(machine.id)" class="machine__offline" type="button" :data-tip="offlineLabel(machine)" :aria-label="offlineLabel(machine)" :disabled="isConnecting(machine.id)" @click="actions.reconnect(machine.id)">
            {{ t('machines.offline') }}
            <AppIcon name="retry" />
          </button>
          <button v-else class="button button--ghost button--icon" type="button" :data-tip="newSessionLabel(machine.id)" :aria-label="newSessionLabel(machine.id)" :disabled="creating !== null || Boolean(needsOf(machine.id))" @click="newSession(machine.id)"><AppIcon name="plus" /></button>
          <button v-if="!isCollapsed(machine.id)" class="button button--ghost button--icon machine__edit" type="button" :data-tip="t('machines.edit', { label: machine.label })" :aria-label="t('machines.edit', { label: machine.label })" @click="emit('edit-machine', machine)"><AppIcon name="edit" /></button>
          <button
            class="button button--ghost button--icon machine__toggle"
            type="button"
            :data-tip="t('machines.toggle', { label: machine.label })"
            :aria-label="t('machines.toggle', { label: machine.label })"
            :aria-expanded="!isCollapsed(machine.id)"
            @click="setCollapsed(machine.id, !isCollapsed(machine.id))"
          >
            <AppIcon name="chevron" />
          </button>
        </header>

        <div v-if="renamedFrom(machine.id) && !isCollapsed(machine.id)" class="machine__renamed" role="status">
          <p class="machine__renamed-text">
            <span>{{ t('machines.renamedFrom', { label: renamedFrom(machine.id) }) }}</span>
            <span class="machine__origin">{{ originOf(machine) }}</span>
          </p>
          <button class="button button--ghost button--icon" type="button" :data-tip="t('common.close')" :aria-label="t('common.close')" @click="actions.closeRenamed(machine.id)"><AppIcon name="close" /></button>
        </div>

        <template v-if="!isCollapsed(machine.id)">
          <p v-if="isBusy(machine.id)" class="machine__hint muted">{{ t('machines.slow') }}</p>

          <div v-if="keyNeedOf(machine) === 'none' && !isLost(machine.id)" class="machine__notice">
            <p>{{ t('key.machineNone') }}</p>
            <div class="machine__actions">
              <button class="button" type="button" @click="emit('edit-machine', machine)">{{ t('key.choose') }}</button>
              <button class="button" type="button" @click="emit('set-up-key')">{{ t('key.createDroverKey') }}</button>
            </div>
          </div>
          <div v-else-if="errorOf(machine.id) && !isDown(machine.id)" class="machine__notice" role="alert">
            <p class="error-text">{{ t(errorTextOf(machine)) }}</p>
            <p v-if="engineOf(machine.id)?.error" class="error-text">{{ t(errorKey(engineOf(machine.id).error)) }}</p>
            <div class="machine__actions">
              <button v-if="!machine.local && ['host_key_changed', 'host_key_unknown'].includes(errorOf(machine.id).code)" class="button" type="button" @click="emit('review-host-key', machine)">
                {{ t('machines.hostKeyReview') }}
              </button>
              <template v-else>
                <button v-if="keyNeedOf(machine) === 'locked'" class="button" type="button" @click="emit('set-up-key')">
                  {{ t('key.unlock') }}
                </button>
                <button v-if="!machine.local && ['auth_failed', 'key_unknown', 'windows_machine'].includes(errorOf(machine.id).code)" class="button" type="button" @click="emit('edit-machine', machine)">
                  {{ t('machines.fix') }}
                </button>
                <button v-if="errorOf(machine.id).code !== 'windows_machine'" class="button" type="button" :disabled="isConnecting(machine.id) || engineOf(machine.id)?.installing" @click="actions.reconnect(machine.id)">
                  {{ isConnecting(machine.id) ? t('machines.connecting') : t('common.retry') }}
                </button>
              </template>
            </div>
          </div>
          <p v-else-if="isConnecting(machine.id) && !isDown(machine.id)" class="machine__hint muted">{{ t('machines.connecting') }}</p>
          <div v-else-if="needsOf(machine.id)" class="machine__notice">
            <p class="muted">{{ needsText(machine) }}</p>
            <p v-if="engineOf(machine.id)?.error" class="error-text" role="alert">{{ t(errorKey(engineOf(machine.id).error)) }}</p>
            <div v-if="canInstall(machine.id)" class="machine__actions">
              <button class="button" type="button" :disabled="engineOf(machine.id)?.installing" @click="actions.installEngine(machine.id)">
                {{ installLabel(machine) }}
              </button>
            </div>
          </div>
          <p v-else-if="!isBusy(machine.id) && sessionsOf(machine.id).length === 0" class="machine__hint muted">{{ t('machines.noSession') }}</p>

          <p v-if="isUnsaved(machine.id)" class="machine__hint error-text" role="alert">{{ t('errors.engine_list_unsaved') }}</p>

          <template v-if="canUpdate(machine.id)">
            <button class="machine__update" type="button" :disabled="engineOf(machine.id)?.installing" @click="actions.installEngine(machine.id)">
              {{ engineOf(machine.id)?.installing ? t('machines.engineUpdating') : t('machines.engineUpdate') }}
            </button>
            <p v-if="fleet.windows[machine.id]" class="machine__hint muted">{{ t('machines.engineUpdateWindows') }}</p>
            <p v-if="engineOf(machine.id)?.error" class="machine__hint error-text" role="alert">{{ t(errorKey(engineOf(machine.id).error)) }}</p>
          </template>
        </template>

        <div v-if="failure?.machineId === machine.id && !isCollapsed(machine.id)" class="machine__notice" role="alert">
          <p class="error-text">{{ t(failure.key) }}</p>
          <button class="button" type="button" @click="failure = null">{{ t('common.close') }}</button>
        </div>

        <ul v-if="!isCollapsed(machine.id)" class="machine__sessions" :data-drag-machine="machine.id">
          <li class="machine__imprint" data-drag-slot aria-hidden="true"></li>
          <template v-for="row in rowsOf(machine.id)" :key="row.key">
            <li v-if="!row.session" class="machine__session">
              <button
                class="shelf"
                :class="{ 'shelf--current': holdsShownAside(machine.id) && !isPeeked(machine.id), 'shelf--lost': isLost(machine.id) }"
                type="button"
                :data-shelf="machine.id"
                :data-tip="t(isPeeked(machine.id) ? 'sessions.foldHidden' : 'sessions.seeHidden')"
                :aria-expanded="isPeeked(machine.id)"
                @click="actions.peek(machine.id, !isPeeked(machine.id))"
              >
                <span class="shelf__text">{{ hiddenCount(row.count) }}</span>
                <StateMark v-if="shelfMark(machine.id)" :name="shelfMark(machine.id)" />
                <span class="shelf__chevron"><AppIcon name="chevron" /></span>
              </button>
            </li>
            <li
              v-else
              class="machine__session"
              :data-drag-id="row.aside ? undefined : row.session.name"
              @keydown="row.aside || shiftSession($event, machine.id, row)"
            >
              <div v-if="isRenaming(machine.id, row.session.name)" class="session session--renaming">
                <span class="session__state">
                  <StateMark v-if="sessionState(fleet, machine.id, row.session)" :name="sessionState(fleet, machine.id, row.session)" :finished="sessionFinished(fleet, machine.id, row.session)" />
                </span>
                <InlineRename
                  :value="row.session.label"
                  :label="t('sessions.rename')"
                  :maxlength="32"
                  @submit="(name) => renameSession(machine.id, row.session.name, name)"
                  @cancel="renaming = null"
                />
              </div>
              <template v-else>
                <button
                  class="session"
                  :class="{ 'session--selected': isSelected(machine.id, row.session.name), 'session--lost': isLost(machine.id), 'session--aside': row.aside }"
                  type="button"
                  :aria-current="isSelected(machine.id, row.session.name) ? 'true' : undefined"
                  @click="open(machine.id, row.session.name)"
                  @pointerdown="row.aside || drag.start($event)"
                  @dblclick="startRename(machine.id, row.session.name)"
                >
                  <span class="session__state">
                    <StateMark v-if="sessionState(fleet, machine.id, row.session)" :name="sessionState(fleet, machine.id, row.session)" :finished="sessionFinished(fleet, machine.id, row.session)" />
                  </span>
                  <span class="session__name" :data-tip="row.session.label" :aria-label="row.session.label">{{ row.session.label }}</span>
                  <span class="session__count" role="img" :aria-label="tabCount(row.session)" :data-tip="tabCount(row.session)">{{ row.session.tabs.length }}</span>
                </button>
                <button class="button button--ghost button--icon session__aside session__delete" type="button" :data-tip="deleteLabel(row)" :aria-label="deleteLabel(row)" @click="askToDelete(machine.id, row.session)">
                  <AppIcon name="trash" />
                </button>
                <button class="button button--ghost button--icon session__aside" type="button" :data-tip="asideLabel(row)" :aria-label="asideLabel(row)" @click="setAside($event, machine.id, row.session.name, !row.aside)">
                  <AppIcon :name="row.aside ? 'show' : 'hide'" />
                </button>
              </template>
            </li>
          </template>
        </ul>
      </section>
    </div>

    <span class="visually-hidden" aria-live="polite">{{ announced }}</span>

    <ShareCard />
    <SessionNotice @click="guardRepeatedClick" @opened="emit('navigate')" />

    <footer class="sidebar__footer">
      <button class="button sidebar__add" type="button" @click="emit('add-machine')">
        <AppIcon class="sidebar__add-mark" name="plus" />
        {{ t('machines.add') }}
      </button>
      <button ref="settingsButton" class="button button--ghost button--icon sidebar__settings" type="button" :data-tip="t('settings.title')" :aria-label="t('settings.title')" @click="emit('open-settings')"><AppIcon name="settings" /></button>
    </footer>
  </nav>
</template>

<style lang="scss" scoped src="./SideBar.scss"></style>
