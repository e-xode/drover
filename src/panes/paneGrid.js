export function createPaneGrid({ terminal, fit, frame, remember }) {
  let told = null
  let order = null

  function tell() {
    if (!order || (told.cols === terminal.cols && told.rows === terminal.rows)) {
      return
    }
    told = { cols: terminal.cols, rows: terminal.rows }
    order(told.cols, told.rows).catch((err) => console.error(err))
  }

  return {
    current: () => ({ cols: terminal.cols, rows: terminal.rows }),
    fitVisible() {
      fit.fit()
      remember(terminal.cols, terminal.rows)
      tell()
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
