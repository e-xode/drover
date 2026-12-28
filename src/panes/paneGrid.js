export function createPaneGrid({ terminal, fit, frame, remember }) {
  let told = null
  let order = null

  function send() {
    told = { cols: terminal.cols, rows: terminal.rows }
    order(told.cols, told.rows).catch((err) => console.error(err))
  }

  function tell() {
    if (order && (told.cols !== terminal.cols || told.rows !== terminal.rows)) {
      send()
    }
  }

  function fitFrame() {
    fit.fit()
    remember(terminal.cols, terminal.rows)
  }

  return {
    current: () => ({ cols: terminal.cols, rows: terminal.rows }),
    fitVisible() {
      fitFrame()
      tell()
    },
    fitShown() {
      fitFrame()
      if (order) {
        send()
      }
    },
    followFrame() {
      if (frame.cols === 0) {
        return false
      }
      if (!told) {
        terminal.resize(frame.cols, frame.rows)
      }
      return true
    },
    attached(asked, send) {
      told = asked
      order = send
    },
    detached() {
      order = null
    }
  }
}
