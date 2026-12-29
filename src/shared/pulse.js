export const TRACKS = {
  working: {
    attribute: 'step',
    steps: [
      ['1', 500],
      ['2', 500],
      ['3', 1500],
      ['4', 500],
      ['5', 500],
      [null, 1500]
    ]
  },
  waiting: {
    attribute: 'wait',
    steps: [
      ['draw', 2800],
      ['erase', 1200],
      [null, 1000]
    ]
  },
  failed: {
    attribute: 'fail',
    steps: [
      ['draw', 2800],
      ['erase', 1200],
      [null, 1000]
    ]
  },
  loading: {
    attribute: 'load',
    steps: [
      ['1', 500],
      ['2', 500],
      ['3', 500]
    ]
  }
}

const EARLY_MS = 2

export function createPulse({ root, setTimer = setTimeout, clearTimer = clearTimeout, now = () => performance.now() }) {
  const claims = new Map()
  const running = new Map()
  let allowed = true
  let timer = null

  function show(name, index) {
    const { attribute, steps } = TRACKS[name]
    const [value, delay] = steps[index]
    if (value === null) {
      delete root.dataset[attribute]
    } else {
      root.dataset[attribute] = value
    }
    running.set(name, { index, due: now() + delay })
  }

  function stop(name) {
    delete root.dataset[TRACKS[name].attribute]
    running.delete(name)
  }

  function wanted(name) {
    return allowed && (claims.get(name) || 0) > 0
  }

  function tick() {
    timer = null
    const time = now()
    for (const [name, { index, due }] of running) {
      if (due - time < EARLY_MS) {
        show(name, (index + 1) % TRACKS[name].steps.length)
      }
    }
    schedule()
  }

  function schedule() {
    if (timer !== null) {
      clearTimer(timer)
      timer = null
    }
    if (running.size > 0) {
      const next = Math.min(...[...running.values()].map((track) => track.due))
      timer = setTimer(tick, Math.max(0, Math.ceil(next - now())))
    }
  }

  function sync() {
    for (const name of Object.keys(TRACKS)) {
      if (wanted(name) && !running.has(name)) {
        show(name, 0)
      } else if (!wanted(name) && running.has(name)) {
        stop(name)
      }
    }
    schedule()
  }

  function claim(name) {
    let held = true
    claims.set(name, (claims.get(name) || 0) + 1)
    sync()
    return () => {
      if (held) {
        held = false
        claims.set(name, claims.get(name) - 1)
        sync()
      }
    }
  }

  function allow(on) {
    allowed = Boolean(on)
    sync()
  }

  return { claim, allow, isRunning: () => timer !== null, tracks: () => [...running.keys()] }
}

let shared = null

export function windowPulse() {
  if (!shared) {
    shared = createPulse({ root: document.documentElement })
  }
  return shared
}
