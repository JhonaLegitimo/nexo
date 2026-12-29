// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { Canvas } from './Canvas'
import type { Snapshot, Edit, Delta } from './bridge'
import { useState } from 'react'
import { applyDelta } from './model'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => null) }))
const board: Snapshot = {
  info: { title: 'Ideas', id: 'Ideas', modified_ms: 0 },
  arrows: [],
  cards: [
    {
      id: '1',
      kind: 'text',
      width: 260,
      height: 40,
      x: 10,
      y: 20,
      color: null,
      text: 'Texto para la PC',
    },
  ],
}
beforeEach(() => {
  vi.stubGlobal(
    'ResizeObserver',
    class {
      observe() {}
      disconnect() {}
    },
  )
  HTMLElement.prototype.setPointerCapture = vi.fn()
  Object.defineProperty(HTMLElement.prototype, 'clientWidth', { configurable: true, get: () => 800 })
  Object.defineProperty(HTMLElement.prototype, 'clientHeight', { configurable: true, get: () => 600 })
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})
function setup() {
  const mutate = vi.fn(async () => null)
  render(<Canvas ref={null} board={board} folder="test" mutate={mutate} />)
  const card = screen.getByText('Texto para la PC')
  fireEvent.pointerDown(card, { pointerId: 2, button: 0, clientX: 400, clientY: 300 })
  fireEvent.pointerUp(card, { pointerId: 2, button: 0, clientX: 400, clientY: 300 })
  return { mutate, card }
}
it('Ctrl+X espera al portapapeles antes de retirar la tarjeta', async () => {
  let finish!: () => void
  const writeText = vi.fn(
    () =>
      new Promise<void>((resolve) => {
        finish = resolve
      }),
  )
  Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true })
  const { mutate } = setup()
  fireEvent.keyDown(window, { key: 'x', ctrlKey: true })
  expect(writeText).toHaveBeenCalledWith('Texto para la PC')
  expect(mutate).not.toHaveBeenCalled()
  finish()
  await waitFor(() =>
    expect(mutate).toHaveBeenCalledWith({ type: 'Cut', expected: { '1': 'Texto para la PC' } }),
  )
})
it('una copia fallida nunca borra datos', async () => {
  const error = vi.fn()
  window.addEventListener('nexo-message', error, { once: true })
  Object.defineProperty(navigator, 'clipboard', {
    value: {
      writeText: vi.fn(async () => {
        throw Error('sin acceso')
      }),
    },
    configurable: true,
  })
  const { mutate } = setup()
  fireEvent.keyDown(window, { key: 'x', ctrlKey: true })
  await waitFor(() => expect(error).toHaveBeenCalled())
  expect(mutate).not.toHaveBeenCalled()
})
it('arrastrar informa exactamente un desplazamiento al terminar', () => {
  const { mutate, card } = setup()
  fireEvent.pointerDown(card, { pointerId: 2, button: 0, clientX: 400, clientY: 300 })
  for (let i = 1; i <= 20; i++)
    fireEvent.pointerMove(card, { pointerId: 2, clientX: 400 + i, clientY: 300 })
  expect(mutate).not.toHaveBeenCalled()
  fireEvent.pointerUp(card, { pointerId: 2, button: 0, clientX: 442, clientY: 310 })
  expect(mutate).toHaveBeenCalledExactlyOnceWith({ type: 'Move', ids: ['1'], dx: 42, dy: 10 })
})
it('Ctrl+X dentro del editor no corta la tarjeta', () => {
  const { mutate, card } = setup()
  fireEvent.doubleClick(card)
  const field = screen.getByLabelText('Texto de la tarjeta')
  fireEvent.keyDown(field, { key: 'x', ctrlKey: true })
  expect(mutate).not.toHaveBeenCalled()
})

it('seleccionar, copiar y mover la vista nunca mutan el tablero', async () => {
  const writeText = vi.fn(async () => {})
  Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true })
  const { mutate } = setup()
  fireEvent.keyDown(window, { key: 'c', ctrlKey: true })
  fireEvent.wheel(screen.getByLabelText('Lienzo'), { deltaY: 20 })
  fireEvent.wheel(screen.getByLabelText('Lienzo'), { deltaY: -30, ctrlKey: true })
  await waitFor(() => expect(writeText).toHaveBeenCalledWith('Texto para la PC'))
  expect(mutate).not.toHaveBeenCalled()
})

it('pegar en el lienzo crea una sola operación y conserva las sangrías', () => {
  const { mutate } = setup()
  fireEvent.paste(screen.getByLabelText('Lienzo'), {
    clipboardData: { getData: () => 'Idea\n\tDetalle' },
  })
  expect(mutate).toHaveBeenCalledExactlyOnceWith(
    expect.objectContaining({ type: 'PasteList', text: 'Idea\n\tDetalle' }),
    undefined,
  )
})

function captureEdits() {
  const log = vi.fn<(change: Edit, group?: string) => void>()
  function Harness() {
    const [snapshot, setSnapshot] = useState(board)
    async function mutate(change: Edit, group?: string) {
      log(change, group)
      if (typeof change === 'string' || change.type !== 'AddCard') return null
      const delta: Delta = {
        created: ['new'],
        cards: [{ ...board.cards[0], id: 'new', text: change.text }],
        arrows: [],
        removed_cards: [],
        removed_arrows: [],
        order: null,
        arrow_order: null,
      }
      await Promise.resolve()
      setSnapshot((old) => applyDelta(old, delta))
      return delta
    }
    return <Canvas ref={null} board={snapshot} folder="test" mutate={mutate} />
  }
  render(<Harness />)
  return log
}

it('la escritura rápida durante el alta se conserva en la misma tarjeta', async () => {
  const log = captureEdits()
  for (const key of 'idea con espacios') fireEvent.keyDown(window, { key })
  const editor = await screen.findByLabelText<HTMLTextAreaElement>('Texto de la tarjeta')
  expect(editor.value).toBe('idea con espacios')
  expect(log).toHaveBeenCalledTimes(2)
  expect(log).toHaveBeenLastCalledWith(
    { type: 'SetText', id: 'new', text: editor.value },
    log.mock.calls[0][1],
  )
})

it('salir de una tarjeta nueva vacía la quita en el mismo paso de deshacer', async () => {
  const log = captureEdits()
  fireEvent.keyDown(window, { key: 'n', ctrlKey: true })
  const editor = await screen.findByLabelText('Texto de la tarjeta')
  fireEvent.keyDown(editor, { key: 'Escape' })
  expect(log.mock.calls[0][1]).toBeTruthy()
  expect(log).toHaveBeenLastCalledWith({ type: 'Delete', ids: ['new'] }, log.mock.calls[0][1])
})
