import { invoke } from '@tauri-apps/api/core'

export type Board = { id: string; title: string; modified_ms: number }
export type Point = { x: number; y: number }
export type Rect = Point & { width: number; height: number }
export type Card = Rect & { id: string; kind: string; text: string; color: string | null }
export type Side = 'Left' | 'Top' | 'Right' | 'Bottom'
export type End = 'Arrow' | 'Plain'
export type Arrow = {
  id: string
  from: string
  to: string
  from_side: Side
  to_side: Side
  from_end: End
  to_end: End
  color: string | null
  label: string | null
}
export type Snapshot = { info: Board; cards: Card[]; arrows: Arrow[] }
export type Delta = Pick<Snapshot, 'cards' | 'arrows'> & {
  created: string[]
  removed_cards: string[]
  removed_arrows: string[]
  order: string[] | null
  arrow_order: string[] | null
}
export type Hit = {
  board: string
  board_title: string
  card: string | null
  snippet: string
  match_start: number
  match_len: number
}
export type Sync = {
  phase: string
  message: string
  server: string
  generation: number
  conflicts: number
}
export type Settings = { folder: string; shortcut: string; corner: number }
export type Init = { settings: Settings; notice: string; sync: Sync }
export type Report = { board: string; error: string | null; conflict_copy: string | null }
export type Op =
  | ({ type: 'AddCard'; text: string; color: string | null } & Rect)
  | { type: 'AddConnected'; from: string; text: string }
  | { type: 'AddSibling'; of: string; text: string }
  | { type: 'SetText'; id: string; text: string }
  | { type: 'Move' | 'Duplicate'; ids: string[]; dx: number; dy: number }
  | ({ type: 'SetFrame'; id: string } & Rect)
  | { type: 'SetColor'; ids: string[]; color: string | null }
  | { type: 'Delete' | 'ToFront' | 'Arrange'; ids: string[] }
  | { type: 'Cut'; expected: Record<string, string> }
  | { type: 'Connect'; from: string; to: string; label: string | null }
  | { type: 'SetLabel'; id: string; label: string | null }
  | { type: 'SetEnds'; id: string; from_end: End; to_end: End }
  | { type: 'Reverse'; id: string }
  | ({ type: 'PasteList'; text: string } & Point)
export type Edit = Op | 'undo' | 'redo'

// Keep a blur, its final edit and a subsequent board switch in order, even
// when the filesystem or the system credential store is slow.
let tail: Promise<unknown> = Promise.resolve()
export function call<T = void>(type: string, args: Record<string, unknown> = {}): Promise<T> {
  const request = tail.then(() => invoke<T>('request', { action: { type, ...args } }))
  tail = request.catch(() => {})
  return request
}

export function message(error: unknown) {
  window.dispatchEvent(new CustomEvent('nexo-message', { detail: String(error) }))
}

export function run(type: string, args?: Record<string, unknown>) {
  void call(type, args).catch(message)
}
