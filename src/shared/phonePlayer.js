export function createPhonePlayer(api, usual) {
  let turn = 0
  let finish = () => {}

  function stop() {
    turn += 1
    finish()
    usual.stop()
    api.speechHush().catch((err) => console.error(err))
  }

  function unlessStopped(coming) {
    return new Promise((resolve, reject) => {
      finish = () => resolve(null)
      coming.then(resolve, reject)
    })
  }

  function ahead(more) {
    const coming = more()
    coming.catch((err) => console.error(err))
    return coming
  }

  function usually(piece, coming, more) {
    let fetched = coming
    const next = () => {
      const given = fetched ?? more()
      fetched = null
      return given
    }
    return usual.play(piece, next)
  }

  async function play(bytes, more = async () => null, started = () => {}) {
    turn += 1
    const asked = turn
    finish()
    let piece = bytes
    while (piece && asked === turn) {
      const coming = ahead(more)
      const outcome = unlessStopped(api.speechPlay(piece))
      if (piece === bytes) {
        started()
      }
      const ended = await outcome
      if (ended === 'unavailable') {
        return usually(piece, coming, more)
      }
      piece = ended === 'ended' && asked === turn ? await unlessStopped(coming) : null
    }
  }

  return { play, stop }
}
