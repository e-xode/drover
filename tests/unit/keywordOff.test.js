import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'

const commands = readFileSync(new URL('../../src-tauri/src/lib.rs', import.meta.url), 'utf8')

describe('hands-free while voice to text is off', () => {
  it('is refused by the command itself, on every system', () => {
    expect(commands).toMatch(
      /async fn keyword_start\([^)]*\) -> Result<\(\), CoreError> \{\s*if voice\.transcriber\(\)\? == Transcriber::Off \{\s*return Err\(CoreError::DictationUnavailable\);\s*\}\s*watch_keyword\(/
    )
  })
})
