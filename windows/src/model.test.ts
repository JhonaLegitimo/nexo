import { describe, it, expect } from 'vitest'
import type { Card, Arrow, Snapshot, Delta } from './bridge'
import { applyDelta, curve, fit, nearest, outline, toggleTask, world, zoomAt } from './model'
const a: Card = { id: 'a', kind: 'text', width: 260, height: 50, x: 0, y: 0, color: null, text: 'Raíz' }
const b: Card = { ...a, id: 'b', x: 380, text: 'Dos\nlíneas' }
const edge: Arrow = {
  id: 'ab',
  from: 'a',
  to: 'b',
  from_side: 'Right',
  to_side: 'Left',
  from_end: 'Plain',
  to_end: 'Arrow',
  label: null,
  color: null,
}
const snapshot: Snapshot = {
  info: { id: 'i', title: 'i', modified_ms: 0 },
  cards: [a, b],
  arrows: [edge],
}
const delta: Delta = {
  cards: [],
  arrows: [],
  created: [],
  removed_arrows: [],
  removed_cards: [],
  order: null,
  arrow_order: null,
}

describe('JSON Canvas', () => {
  it('retira conexiones y recupera el orden enviado por el núcleo al deshacer', () => {
    const cut = applyDelta(snapshot, { ...delta, removed_cards: ['a'], removed_arrows: ['ab'] })
    expect(cut.cards).toEqual([b])
    expect(cut.arrows).toEqual([])
    expect(applyDelta(cut, { ...delta, cards: [a], arrows: [edge], order: ['a', 'b'] })).toEqual(
      snapshot,
    )
  })
  it('copia el texto literal y respeta niveles, ciclos y líneas adicionales', () => {
    expect(outline(snapshot, ['b'])).toBe('Dos\nlíneas')
    expect(
      outline({ ...snapshot, arrows: [edge, { ...edge, from: 'b', to: 'a', id: 'ba' }] }, ['a', 'b']),
    ).toBe('- Raíz\n\t- Dos\n\t  líneas')
    expect(outline(snapshot, ['ab'])).toBe('')
  })
  it('mantiene el punto bajo el cursor y encuadra todas las tarjetas', () => {
    const view = fit([a, b], 800, 500),
      point = { x: 710, y: 210 }
    expect(world(point, zoomAt(view, point, 2))).toEqual(world(point, view))
    expect(view.x).toBe(80)
    expect(nearest([a, b], a, 'Right')).toBe(b)
    expect(curve(a, b, edge).x).toBe(320)
  })
  it('conserva indentación y no modifica otras líneas al alternar casillas', () => {
    expect(toggleTask('a\n  - [x] hecho', 1)).toBe('a\n  hecho')
    expect(toggleTask('a\n  hecho', 1)).toBe('a\n  - [ ] hecho')
  })
})
