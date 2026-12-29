import test from 'node:test'
import { execFile } from 'node:child_process'
import { promisify } from 'node:util'

import assert from 'node:assert/strict'
import { createHash, randomBytes } from 'node:crypto'
import { Miniflare, Response } from 'miniflare'
import { generateKeyPair, exportJWK, SignJWT } from 'jose'

const base = 'https://nexo.example'
const user = 'owner@example.test'
const issuer = 'https://example.cloudflareaccess.com'
const device = () => randomBytes(32).toString('hex')
const digest = (key) => createHash('sha256').update(key).digest('hex')
const { privateKey, publicKey } = await generateKeyPair('RS256')
const jwk = await exportJWK(publicKey)
async function issue(email = user, aud = 'aud', expiry = '10m') {
  return new SignJWT({ email })
    .setProtectedHeader({ alg: 'RS256', kid: 'key' })
    .setAudience(aud)
    .setIssuer(issuer)
    .setExpirationTime(expiry)
    .sign(privateKey)
}

async function environment(t) {
  const mf = new Miniflare({
    modules: true,
    scriptPath: '.wrangler/test/index.js',
    compatibilityDate: '2026-01-15',
    durableObjects: { BOARDS: { className: 'Workspace', useSQLite: true } },
    bindings: { ACCESS_TEAM: 'example', ACCESS_AUD: 'aud', ALLOWED_EMAIL: user },
    outboundService: async (req) => {
      assert.equal(req.url, issuer + '/cdn-cgi/access/certs')
      return Response.json({ keys: [{ ...jwk, kid: 'key', alg: 'RS256' }] })
    },
  })
  t.after(() => mf.dispose())
  const authorize = async (secret, token, origin = base) =>
    mf.dispatchFetch(base + '/login?device=' + digest(secret), {
      method: 'POST',
      headers: { 'CF-Access-Jwt-Assertion': token, Origin: origin },
    })
  const connect = (secret) =>
    mf.dispatchFetch(base + '/sync', {
      headers: { Upgrade: 'websocket', Authorization: 'Bearer ' + secret },
    })
  const client = async () => {
    const secret = device()
    assert.equal((await authorize(secret, await issue())).status, 200)
    const response = await connect(secret)
    assert.equal(response.status, 101)
    const ws = response.webSocket
    const queue = [],
      waiters = []
    ws.addEventListener('message', ({ data }) => {
      if (waiters.length) waiters.shift()(JSON.parse(data))
      else queue.push(JSON.parse(data))
    })
    ws.accept()
    return {
      send: (packet) => ws.send(JSON.stringify(packet)),
      read: () => (queue.length ? queue.shift() : new Promise((r) => waiters.push(r))),
      close: () => ws.close(1000),
    }
  }
  return { mf, client, connect, authorize }
}

test(
  'login requires the exact Access identity, audience and same-origin confirmation',
  { timeout: 15000 },
  async (t) => {
    const { authorize, connect, mf } = await environment(t)
    const secret = device()
    const root = await mf.dispatchFetch(base + '/')
    assert.equal(root.status, 200)
    assert.ok((await root.text()).includes('Vincular por correo'))
    assert.equal((await mf.dispatchFetch(base + '/login?device=' + digest(secret))).status, 403)
    assert.equal(
      (await authorize(secret, await issue(user, 'aud', Math.floor(Date.now() / 1000) - 120))).status,
      403,
    )
    assert.equal((await connect(secret)).status, 403)
    assert.equal((await authorize(secret, 'invalid')).status, 403)
    assert.equal((await authorize(secret, await issue('no@example.test'))).status, 403)
    assert.equal((await authorize(secret, await issue(user, 'wrong'))).status, 403)
    assert.equal((await authorize(secret, await issue(), 'https://other.test')).status, 403)
    assert.equal((await authorize(secret, await issue(), 'null')).status, 403)
    const screen = await mf.dispatchFetch(base + '/login?device=' + digest(secret), {
      headers: { 'Cf-Access-Jwt-Assertion': await issue() },
    })
    assert.equal(screen.headers.get('referrer-policy'), 'same-origin')
    const html = await screen.text()
    assert.ok(html.includes(digest(secret).slice(0, 8).toUpperCase()))
    assert.ok(html.includes('action="/login?device=' + digest(secret) + '"'))
    assert.equal((await connect(secret)).status, 403)
    const linked = await authorize(secret, await issue(), new URL(screen.url || base).origin)
    assert.equal(linked.status, 200)
    assert.ok((await linked.text()).includes('Equipo autorizado'))
  },
)

test(
  'two clients get one notice, stale saves are rejected and deletions persist',
  { timeout: 15000 },
  async (t) => {
    const { client } = await environment(t)
    const a = await client(),
      b = await client()
    const id = 'a'.repeat(32)
    const value = { title: 'Notas', doc: { nodes: [{ id: '1', text: 'hola' }], edges: [] } }
    a.send({ type: 'pull', since: 0 })
    const start = await a.read()
    assert.equal(start.type, 'ready')
    assert.equal(start.seq, 0)
    assert.ok(start.expires > Date.now() / 1000)
    a.send({ type: 'put', change: { id, rev: 0, value } })
    assert.deepEqual(await a.read(), { type: 'ack', id, rev: 1 })
    assert.deepEqual(await b.read(), { type: 'changed' })
    b.send({ type: 'put', change: { id, rev: 0, value: null } })
    assert.deepEqual(await b.read(), { type: 'stale' })
    b.send({ type: 'pull', since: 0 })
    assert.deepEqual(await b.read(), { type: 'item', change: { id, rev: 1, value } })
    assert.equal((await b.read()).seq, 1)
    b.send({ type: 'put', change: { id, rev: 1, value: null } })
    assert.deepEqual(await b.read(), { type: 'ack', id, rev: 2 })
    assert.deepEqual(await a.read(), { type: 'changed' })
    a.close()
    b.close()
    const c = await client()
    c.send({ type: 'pull', since: 1 })
    assert.deepEqual(await c.read(), { type: 'item', change: { id, rev: 2, value: null } })
    assert.equal((await c.read()).seq, 2)
    c.send({ type: 'put', change: { id, rev: 2, value: { title: 'malformed' } } })
    assert.equal((await c.read()).type, 'error')
    c.close()
  },
)

if (process.env.NEXO_RUST_TEST === '1') {
  test(
    'two native clients exchange notes through the actual Worker bundle',
    { timeout: 180000 },
    async (t) => {
      const { mf, authorize } = await environment(t)
      const a = device(),
        b = device()
      for (const secret of [a, b]) assert.equal((await authorize(secret, await issue())).status, 200)
      const options = {
        env: { ...process.env, NEXO_TEST_PORT: (await mf.ready).port, NEXO_TEST_A: a, NEXO_TEST_B: b },
        windowsHide: true,
      }
      try {
        const { stdout } = await promisify(execFile)(
          'cargo',
          ['test', '--locked', '-p', 'nexo-core', 'miniflare_bridge', '--', '--ignored', '--nocapture'],
          options,
        )
        assert.match(stdout, /1 passed/)
      } catch (error) {
        assert.fail([error.stdout, error.stderr].join('\n'))
      }
    },
  )
}
