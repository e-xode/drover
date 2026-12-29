const QUERY = '?'

export function statusReportHandler(reported) {
  return (data) => {
    if (!data.startsWith(QUERY)) {
      reported()
    }
    return true
  }
}
