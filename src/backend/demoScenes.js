export const DOT = '\x1b[32m●\x1b[0m '
export const CLAUDE_MARK = '❯ '
export const RAIL = '  ┃  '

const RED = '31'
const GREEN = '32'
const GREY = '38;5;244'
const SHOP_AFTER_MS = 20000
const NIGHTLY_AFTER_MS = 60000

const you = (text) => ['> ', text, GREY]
const asked = (text) => [RAIL, text]
const step = (text) => [DOT, text]
const said = (text) => [DOT, text]
const result = (text, colour = GREY) => ['  └  ', text, colour]
const removed = (text) => ['  ', text, RED]
const added = (text) => ['  ', text, GREEN]
const read = (file) => ['  → ', `Read ${file}`, GREY]
const edited = (file) => ['  ← ', `Edit ${file}`, GREY]
const answered = (text) => ['  ', text]

function opencodeTurn(request, file, outcome) {
  return { lines: [asked(request), '', read(file), edited(file), '', answered(outcome), ''] }
}

function permission(command, done, answers) {
  const ran = step(`Bash(${command})`)
  return {
    command,
    yes: [ran, result(done), '', said(answers.yes), ''],
    no: [ran, result('Rejected', RED), '', said(answers.no), '']
  }
}

export function createScenes(say) {
  const text = (name) => say(`scenes.${name}`)
  return {
    shop: {
      lines: [
        you(text('shop.ask')),
        '',
        step('Read(src/cart/total.js)'),
        result('84 lines'),
        said(text('shop.plan')),
        step('Update(src/cart/total.js)'),
        removed('41 - total -= discount.amount'),
        added('41 + total = sum(lines) - active'),
        step('Bash(npm test -- cart)')
      ],
      later: { after: SHOP_AFTER_MS, state: 'done', lines: [result('42 tests passed'), '', said(text('shop.end')), ''] }
    },
    logs: { lines: ['~/shop $ tail -n 3 server.log', 'GET /products 200 12 ms', 'GET /cart 200 8 ms', 'POST /cart/discount 200 21 ms'] },
    api: {
      lines: [
        you(text('api.ask')),
        '',
        step('Read(src/routes/customers.js)'),
        result('52 lines'),
        step('Update(src/routes/customers.js)'),
        added('18 + const page = req.query.page ?? 1'),
        said(text('api.works'))
      ],
      ask: permission('npm run migrate', '1 migration applied', { yes: text('api.yes'), no: text('api.no') })
    },
    docs: opencodeTurn(text('docs.ask'), 'docs/install.md', text('docs.end')),
    notes: { lines: ['~/notes $ ls', 'meeting.md  todo.md'] },
    search: opencodeTurn(text('search.ask'), 'src/search.js', text('search.end')),
    release: {
      lines: [you(text('release.ask')), '', step('Bash(npm run release -- --dry)'), result('connection lost', RED), '', ['● ', text('release.failure'), RED], '']
    },
    nightly: {
      lines: [you(text('nightly.ask')), '', step('Bash(npm update)'), result('12 packages updated'), step('Bash(npm test)')],
      later: {
        after: NIGHTLY_AFTER_MS,
        state: 'waiting',
        kind: 'permission',
        lines: [result('214 tests passed')],
        ask: permission('git push origin nightly', 'nightly -> nightly', { yes: text('nightly.yes'), no: text('nightly.no') })
      }
    },
    packages: { lines: ['~/packages $ ls dist', 'shop-2.4.0.tar.gz  SHA256SUMS'] },
    invoices: { lines: [you(text('invoices.ask')), '', step('Write(exports/march.csv)'), result('128 lines'), said(text('invoices.end')), ''] },
    reports: { lines: ['PS C:\\Users\\camille> dir reports -Name', 'february.csv', 'march.csv'] },
    website: opencodeTurn(text('website.ask'), 'src/contact.css', text('website.end'))
  }
}
