import type { Arrow, Card, Delta, Point, Rect, Side, Snapshot } from './bridge'

function update<T extends { id: string }>(
  rows: T[],
  changed: T[],
  removed: string[],
  order: string[] | null,
) {
  if (!changed.length && !removed.length && !order) return rows
  const byId = new Map(rows.map((item) => [item.id, item]))
  for (const id of removed) byId.delete(id)
  for (const item of changed) byId.set(item.id, item)
  return order ? order.map((id) => byId.get(id)).filter((v): v is T => !!v) : [...byId.values()]
}
export function applyDelta(board: Snapshot, delta: Delta): Snapshot {
  return {
    info: board.info,
    cards: update(board.cards, delta.cards, delta.removed_cards, delta.order),
    arrows: update(board.arrows, delta.arrows, delta.removed_arrows, delta.arrow_order),
  }
}

export type View = Point & { zoom: number }
export const center = (r: Rect) => ({ x: r.x + r.width / 2, y: r.y + r.height / 2 })
export const world = (point: Point, v: View) => ({
  x: (point.x - v.x) / v.zoom,
  y: (point.y - v.y) / v.zoom,
})
export const clamp = (n: number, min: number, max: number) => Math.max(min, Math.min(max, n))
export function zoomAt(v: View, p: Point, scale: number) {
  const anchor = world(p, v),
    zoom = clamp(scale, 0.1, 4)
  return { zoom, x: p.x - anchor.x * zoom, y: p.y - anchor.y * zoom }
}
export function fit(cards: Card[], width: number, height: number): View {
  if (!cards.length) return { zoom: 1, x: width / 2, y: height / 2 }
  let left = Infinity,
    top = Infinity,
    right = -Infinity,
    bottom = -Infinity
  for (const c of cards) {
    left = Math.min(left, c.x)
    top = Math.min(top, c.y)
    right = Math.max(right, c.x + c.width)
    bottom = Math.max(bottom, c.y + c.height)
  }
  const zoom = clamp(Math.min((width - 100) / (right - left), (height - 100) / (bottom - top)), 0.1, 1)
  return { x: (width - (right + left) * zoom) / 2, y: (height - (bottom + top) * zoom) / 2, zoom }
}
export const directions: Record<Side, Point> = {
  Left: { x: -1, y: 0 },
  Right: { x: 1, y: 0 },
  Top: { x: 0, y: -1 },
  Bottom: { x: 0, y: 1 },
}
export function anchor(c: Rect, s: Side, offset = 0) {
  const d = directions[s],
    m = center(c)
  return { x: m.x + d.x * (c.width / 2 + offset), y: m.y + d.y * (c.height / 2 + offset) }
}
export function curve(a: Rect, b: Rect, edge: Arrow) {
  const p = anchor(a, edge.from_side, 3),
    q = anchor(b, edge.to_side, 3)
  const bend = clamp(Math.hypot(p.x - q.x, p.y - q.y) * 0.45, 36, 200)
  const u = anchor(a, edge.from_side, bend),
    v = anchor(b, edge.to_side, bend)
  return {
    path: `M${p.x} ${p.y} C${u.x} ${u.y} ${v.x} ${v.y} ${q.x} ${q.y}`,
    x: (p.x + 3 * u.x + 3 * v.x + q.x) / 8,
    y: (p.y + 3 * u.y + 3 * v.y + q.y) / 8,
  }
}
export function nearest(cards: Card[], from: Card, side: Side) {
  const d = directions[side],
    o = center(from)
  let best: Card | undefined,
    score = Infinity
  for (const card of cards) {
    const target = center(card),
      x = target.x - o.x,
      y = target.y - o.y
    const ahead = x * d.x + y * d.y
    if (ahead <= 0 || card.kind === 'group') continue
    const dist = ahead + 2 * Math.abs(x * d.y - y * d.x)
    if (dist < score) {
      best = card
      score = dist
    }
  }
  return best
}

// Same outline as AppKit. Cycles, shared descendants and multiline text are valid.
export function outline(board: Snapshot, selection: string[]) {
  const ids = new Set(selection)
  const cards = board.cards
    .filter((c) => ids.has(c.id) && c.kind !== 'group')
    .sort((a, b) => a.y - b.y || a.x - b.x)
  if (cards.length === 1) return cards[0].text
  const children = new Map<string, Set<string>>(),
    hasParent = new Set<string>()
  for (const { from, to } of board.arrows) {
    if (!ids.has(from) || !ids.has(to)) continue
    if (!children.has(from)) children.set(from, new Set())
    children.get(from)!.add(to)
    hasParent.add(to)
  }
  const seen = new Set<string>(),
    lines: string[] = []
  const emit = (c: Card, prefix: string) => {
    if (seen.has(c.id)) return
    seen.add(c.id)
    const [title, ...more] = c.text.split('\n')
    lines.push(prefix + '- ' + title, ...more.map((t) => prefix + '  ' + t))
    const next = children.get(c.id)
    if (next) for (const child of cards) if (next.has(child.id)) emit(child, prefix + '\t')
  }
  for (const c of cards) if (!hasParent.has(c.id)) emit(c, '')
  for (const c of cards) emit(c, '')
  return lines.join('\n')
}

export const task = /^(\s*)(?:[-*] )?\[([ xX])\]\s?/
export function toggleTask(text: string, index: number) {
  return text
    .split('\n')
    .map((line, i) =>
      i !== index
        ? line
        : task.test(line)
          ? line.replace(task, '$1')
          : line.replace(/^(\s*)/, '$1- [ ] '),
    )
    .join('\n')
}

export const colors: Record<string, string> = {
  '1': '#fb464c',
  '2': '#e9973f',
  '3': '#e0de71',
  '4': '#44cf6e',
  '5': '#53dfdd',
  '6': '#a882ff',
}
export function tint(color: string | null) {
  return color ? (colors[color] ?? (/^#[0-9a-f]{6}$/i.test(color) ? color : undefined)) : undefined
}
