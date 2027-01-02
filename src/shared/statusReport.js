const QUERY = '?'

export function reportsDone(data) {
  return data.split(':').includes('state=done')
}

export function statusReportHandler(reported) {
  return (data) => {
    if (!data.startsWith(QUERY)) {
      reported(data)
    }
    return true
  }
}
