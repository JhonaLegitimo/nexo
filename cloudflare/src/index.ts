import { DurableObject } from 'cloudflare:workers'
import { createRemoteJWKSet, jwtVerify } from 'jose'

interface Env {
  ACCESS_TEAM: string
  ACCESS_AUD: string
  ALLOWED_EMAIL: string
  BOARDS: DurableObjectNamespace<Workspace>
}

const deny = () => new Response('Acceso denegado', { status: 403 })
const devicePattern = /^[a-f0-9]{64}$/
let keys: ReturnType<typeof createRemoteJWKSet> | undefined

function page(content: string) {
  return new Response(
    `<!doctype html><html lang="es"><meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <title>Nexo · Sincronización</title>
    <style>body{margin:0;background:#ecf5f0;color:#182c24;font:16px/1.5 system-ui}
    main{margin:15vh auto;padding:36px;max-width:390px;border-radius:22px;background:white;box-shadow:0 10px 48px #16392911}
    h1{font-size:24px}strong{color:#087044}button{font:inherit;font-weight:600;background:#156c46;color:white;border:none;border-radius:22px;padding:9px 22px;cursor:pointer}
    code{font-size:1.4rem;letter-spacing:.1em}</style>
    <main><strong>Nexo</strong>` +
      content +
      '</main></html>',
    {
      headers: {
        'content-type': 'text/html; charset=utf-8',
        'cache-control': 'no-store',
        // For a form POST, no-referrer also serializes Origin as "null".
        // Keep Origin for this site's confirmation form only.
        'referrer-policy': 'same-origin',
        'x-frame-options': 'DENY',
        'content-security-policy':
          "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'; form-action 'self'; base-uri 'none'",
      },
    },
  )
}

async function login(request: Request, env: Env, space: DurableObjectStub<Workspace>) {
  const url = new URL(request.url)
  const device = url.searchParams.get('device') ?? ''
  const jwt = request.headers.get('Cf-Access-Jwt-Assertion')
  if (!jwt || !devicePattern.test(device)) return deny()
  const issuer = `https://${env.ACCESS_TEAM}.cloudflareaccess.com`
  keys ??= createRemoteJWKSet(new URL(issuer + '/cdn-cgi/access/certs'))
  const claims = await jwtVerify(jwt, keys, {
    issuer,
    audience: env.ACCESS_AUD,
    algorithms: ['RS256'],
    requiredClaims: ['exp', 'email'],
  }).catch(() => null)
  if (
    !claims ||
    typeof claims.payload.email !== 'string' ||
    claims.payload.email.toLowerCase() !== env.ALLOWED_EMAIL.trim().toLowerCase()
  )
    return deny()

  if (request.method === 'GET') {
    return page(`<h1>Vincular este equipo</h1>
      <p>Comprueba que en los ajustes de Nexo aparece este mismo identificador.</p>
      <p><code>${device.slice(0, 8).toUpperCase()}</code></p>
      <p>Este equipo podrá leer y modificar todos tus tableros. Si recibiste este enlace de otra persona, cierra la página.</p>
      <form method="post" action="/login?device=${device}"><button>Autorizar equipo</button></form>`)
  }
  if (request.method !== 'POST' || request.headers.get('Origin') !== url.origin) return deny()
  await space.grant(device, claims.payload.exp!)
  return page(
    '<h1>Equipo autorizado</h1><p>Volvé a Nexo y pulsá <b>Confirmar vinculación</b> para sincronizar.</p>',
  )
}

export default {
  async fetch(request: Request, env: Env) {
    if (!env.ACCESS_AUD || !env.ALLOWED_EMAIL || !/^[a-z0-9-]+$/.test(env.ACCESS_TEAM || '')) {
      return new Response('Falta configurar Cloudflare Access', { status: 503 })
    }
    const path = new URL(request.url).pathname
    if (path === '/' && request.method === 'GET') {
      return page(
        '<h1>Servicio de sincronización</h1><p>Para vincular esta computadora, abrí <b>Nexo → Ajustes → Sincronización</b> y elegí <b>Vincular por correo</b>.</p><p>Solo autorizá el equipo si el identificador coincide con el que muestra tu aplicación.</p>',
      )
    }
    const space = env.BOARDS.getByName(env.ALLOWED_EMAIL.trim().toLowerCase())
    if (path === '/login') return login(request, env, space)
    if (path !== '/sync') return new Response('Nexo', { status: 404 })
    const secret = request.headers.get('Authorization')?.match(/^Bearer ([a-f0-9]{64})$/)?.[1]
    if (
      request.headers.get('Upgrade')?.toLowerCase() !== 'websocket' ||
      !secret ||
      request.headers.has('Origin')
    )
      return deny()
    const bytes = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(secret))
    const device = Array.from(new Uint8Array(bytes), (x) => x.toString(16).padStart(2, '0')).join('')
    return space.fetch('https://space.internal/sync', {
      headers: { Upgrade: 'websocket', 'X-Device': device },
    })
  },
} satisfies ExportedHandler<Env>

function validContent(value: unknown) {
  if (value === null) return true
  if (
    !value ||
    typeof value !== 'object' ||
    !('title' in value) ||
    !('doc' in value) ||
    typeof value.title !== 'string' ||
    !value.title ||
    value.title.length > 512 ||
    typeof value.doc !== 'object' ||
    !value.doc ||
    !('nodes' in value.doc) ||
    !Array.isArray(value.doc.nodes) ||
    !('edges' in value.doc) ||
    !Array.isArray(value.doc.edges)
  )
    return false
  const ids = new Set<string>()
  for (const item of [...value.doc.nodes, ...value.doc.edges]) {
    if (typeof item?.id !== 'string' || !item.id || ids.has(item.id)) return false
    ids.add(item.id)
  }
  return true
}

const now = () => Math.floor(Date.now() / 1000)
type Row = { id: string; rev: number; body: string }
export class Workspace extends DurableObject<Env> {
  private sql: SqlStorage
  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env)
    this.sql = ctx.storage.sql
    this.sql
      .exec(`CREATE TABLE IF NOT EXISTS devices (device TEXT PRIMARY KEY, expires INTEGER NOT NULL);
      CREATE TABLE IF NOT EXISTS boards (id TEXT PRIMARY KEY, rev INTEGER UNIQUE NOT NULL, body TEXT NOT NULL);`)
  }

  async grant(device: string, expires: number) {
    this.sql.exec('DELETE FROM devices WHERE expires<=?', now())
    this.sql.exec('INSERT OR REPLACE INTO devices VALUES (?,?)', device, expires)
  }

  async fetch(request: Request) {
    const device = request.headers.get('X-Device') ?? ''
    const row = this.sql
      .exec<{ expires: number }>('SELECT expires FROM devices WHERE device=?', device)
      .toArray()[0]
    if (!row || row.expires <= now()) return deny()
    const [client, server] = Object.values(new WebSocketPair())
    this.ctx.acceptWebSocket(server)
    server.serializeAttachment({ expires: row.expires })
    return new Response(null, { status: 101, webSocket: client })
  }

  private active(socket: WebSocket) {
    if ((socket.deserializeAttachment()?.expires ?? 0) > now()) return true
    socket.close(4001, 'Sesión vencida')
    return false
  }

  async webSocketMessage(socket: WebSocket, message: string | ArrayBuffer) {
    if (!this.active(socket)) return
    const fail = (message: string) => socket.send(JSON.stringify({ type: 'error', message }))
    if (typeof message !== 'string' || new TextEncoder().encode(message).length > 7_500_000)
      return fail('El tablero supera el límite de 7,5 MB')
    let packet
    try {
      packet = JSON.parse(message)
    } catch {
      return fail('Mensaje no válido')
    }
    const seq = this.sql
      .exec<{ seq: number }>('SELECT COALESCE(MAX(rev),0) AS seq FROM boards')
      .one().seq
    if (packet?.type === 'pull' && Number.isSafeInteger(packet.since) && packet.since >= 0) {
      if (packet.since > seq) return fail('El servidor perdió revisiones. Revisa la copia local.')
      for (const row of this.sql.exec<Row>(
        'SELECT * FROM boards WHERE rev>? ORDER BY rev',
        packet.since,
      )) {
        socket.send(
          JSON.stringify({
            type: 'item',
            change: { id: row.id, rev: row.rev, value: JSON.parse(row.body) },
          }),
        )
      }
      socket.send(
        JSON.stringify({ type: 'ready', seq, expires: socket.deserializeAttachment().expires }),
      )
      return
    }
    const c = packet?.change
    if (
      packet?.type !== 'put' ||
      typeof c?.id !== 'string' ||
      !/^[0-9a-f]{32}$/.test(c.id) ||
      !Number.isSafeInteger(c.rev) ||
      c.rev < 0 ||
      !validContent(c.value)
    )
      return fail('Cambio de tablero no válido')
    // No await between reading the revision and storing its replacement.
    const current = this.sql
      .exec<{ rev: number }>('SELECT rev FROM boards WHERE id=?', c.id)
      .toArray()[0]
    if ((current?.rev ?? 0) !== c.rev) {
      socket.send('{"type":"stale"}')
      return
    }
    const rev = seq + 1
    this.sql.exec(
      'INSERT INTO boards VALUES (?,?,?) ON CONFLICT(id) DO UPDATE SET rev=excluded.rev, body=excluded.body',
      c.id,
      rev,
      JSON.stringify(c.value),
    )
    socket.send(JSON.stringify({ type: 'ack', id: c.id, rev }))
    for (const peer of this.ctx.getWebSockets()) {
      if (peer !== socket && peer.readyState === WebSocket.OPEN && this.active(peer))
        peer.send('{"type":"changed"}')
    }
  }

  async webSocketClose(socket: WebSocket, code: number) {
    if (socket.readyState !== WebSocket.CLOSED) socket.close(code === 1000 ? 1000 : 1001)
  }
}
