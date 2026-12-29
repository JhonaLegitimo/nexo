import {
  useEffect,
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type PointerEvent as ReactPointerEvent,
  type Ref,
} from 'react'
import {
  ArrowLeftRight,
  CheckSquare2,
  Copy,
  CopyPlus,
  Focus,
  Layers,
  Minus,
  Plus,
  Scissors,
  Trash2,
  Type,
} from 'lucide-react'
import {
  type Card,
  type Edit,
  type Point,
  type Rect,
  type Side,
  type Snapshot,
  type Delta,
  type Arrow,
  run,
  message,
} from './bridge'
import {
  anchor,
  center,
  colors,
  curve,
  directions,
  fit,
  nearest,
  outline,
  tint,
  toggleTask,
  world,
  zoomAt,
  type View,
} from './model'
import { CardBody, Editor, IconButton, Menu, Prompt, type MenuItem } from './Controls'

type Camera = View
type Drag = {
  pointer: number
  start: Point
  at: Point
  view: View
  ids: string[]
  mode: 'pan' | 'move' | 'marquee' | 'connect' | 'resize'
  side?: Side
}
type Props = {
  board: Snapshot
  mutate: (change: Edit, group?: string) => Promise<Delta | null>
  ref: Ref<CanvasTools>
  folder: string
}
export type CanvasTools = {
  add: () => void
  arrange: () => void
  fit: () => void
  focus: (id: string) => void
  paste: () => void
  resetZoom: () => void
}
const sides = Object.keys(directions) as Side[]
const palette = ['Rojo', 'Naranja', 'Amarillo', 'Verde', 'Cian', 'Morado']
const inputTarget = (t: EventTarget | null) =>
  t instanceof HTMLElement && !!t.closest('input,textarea,dialog,[contenteditable=true]')
function box(a: Point, b: Point): Rect {
  return {
    x: Math.min(a.x, b.x),
    y: Math.min(a.y, b.y),
    width: Math.abs(a.x - b.x),
    height: Math.abs(a.y - b.y),
  }
}
function intersects(a: Rect, b: Rect) {
  return a.x + a.width >= b.x && a.x <= b.x + b.width && a.y + a.height >= b.y && a.y <= b.y + b.height
}
function local(point: Point, el: HTMLElement) {
  const rect = el.getBoundingClientRect()
  return { x: point.x - rect.left, y: point.y - rect.top }
}
const pos = (e: { clientX: number; clientY: number }) => ({ x: e.clientX, y: e.clientY })
const unique = (items: string[]) => [...new Set(items)]
const emptyIdea = (text: string) =>
  text.split('\n').every((line) => /^(?:[-*•]|(?:[-*] )?\[[ xX]\])?$/.test(line.trim()))
const keyFor = (folder: string, id: string) => 'nexo.view.' + JSON.stringify([folder, id])
function savedView(key: string) {
  try {
    const v = JSON.parse(localStorage.getItem(key) ?? 'null')
    if (v && [v.x, v.y, v.zoom].every(Number.isFinite) && v.zoom >= 0.1 && v.zoom <= 4) return v as View
  } catch {
    /* Ignore invalid local preferences. */
  }
}

export function Canvas({ board, mutate, ref, folder }: Props) {
  const surface = useRef<HTMLDivElement>(null)
  const [view, setView] = useState<Camera>({ x: 0, y: 0, zoom: 1 })
  const [selected, select] = useState<string[]>([])
  const [editing, setEditing] = useState<{
    id: string
    initial: string
    group: string
    fresh: boolean
  } | null>(null)
  const creating = useRef<{ extra: string } | null>(null)
  const [label, setLabel] = useState<Arrow | null>(null)
  const [menu, setMenu] = useState<{ point: Point; items: MenuItem[] } | null>(null)
  const [drag, setDrag] = useState<Drag | null>(null)
  const [space, setSpace] = useState(false)
  const [size, setSize] = useState({ width: 0, height: 0 })
  const key = keyFor(folder, board.info.id)
  const cards = useMemo(() => new Map(board.cards.map((c) => [c.id, c])), [board.cards])
  const arrows = useMemo(() => new Map(board.arrows.map((a) => [a.id, a])), [board.arrows])
  const selectedCards = selected.filter((id) => cards.has(id))
  const mounted = useRef(true)
  useLayoutEffect(() => {
    const el = surface.current!
    mounted.current = true
    const measure = () => setSize({ width: el.clientWidth, height: el.clientHeight })
    const observer = new ResizeObserver(measure)
    observer.observe(el)
    measure()
    setView(savedView(key) ?? fit(board.cards, el.clientWidth, el.clientHeight))
    return () => {
      mounted.current = false
      observer.disconnect()
      run('editing', { active: false })
    }
  }, [key])
  useEffect(() => {
    const timer = window.setTimeout(() => {
      localStorage.setItem(key, JSON.stringify(view))
    }, 180)
    return () => window.clearTimeout(timer)
  }, [key, view])
  useEffect(() => {
    select((old) => old.filter((id) => cards.has(id) || arrows.has(id)))
  }, [cards, arrows])
  useEffect(() => {
    if (!label) return
    run('editing', { active: true })
    return () => run('editing', { active: false })
  }, [label])
  const midpoint = () => ({ x: size.width / 2, y: size.height / 2 })
  const fitAll = () => setView(fit(board.cards, size.width, size.height))
  const zoom = (factor: number) => setView((v) => zoomAt(v, midpoint(), v.zoom * factor))
  const resetZoom = () => setView((v) => zoomAt(v, midpoint(), 1))
  function reveal(card: Card, force = false) {
    setView((v) => {
      const p = center(card)
      if (
        !force &&
        card.x * v.zoom + v.x >= 20 &&
        (card.x + card.width) * v.zoom + v.x <= size.width - 20 &&
        card.y * v.zoom + v.y >= 20 &&
        (card.y + card.height) * v.zoom + v.y <= size.height - 20
      )
        return v
      if (force) return { ...v, x: size.width / 2 - p.x * v.zoom, y: size.height / 2 - p.y * v.zoom }
      const adjust = (offset: number, start: number, length: number, room: number) => {
        const near = start * v.zoom + offset,
          far = near + length * v.zoom
        if (near < 24 || length * v.zoom > room - 48) return offset + 24 - near
        return far > room - 24 ? offset + room - 24 - far : offset
      }
      return {
        ...v,
        x: adjust(v.x, card.x, card.width, size.width),
        y: adjust(v.y, card.y, card.height, size.height),
      }
    })
  }
  function focus(id: string) {
    const card = cards.get(id)
    if (card) {
      select([id])
      reveal(card, true)
      surface.current?.focus({ preventScroll: true })
    }
  }
  function edit(card: Card, newGroup?: string) {
    if (card.kind === 'link') {
      run('open_link', { url: card.text })
      return
    }
    if (card.kind === 'file') {
      run('reveal_file', { file: card.text })
      return
    }
    run('editing', { active: true })
    select([card.id])
    setEditing({
      id: card.id,
      initial: card.text,
      group: newGroup ?? crypto.randomUUID(),
      fresh: !!newGroup,
    })
  }
  async function create(op: Edit, begin = true, group?: string) {
    const draft = { extra: '' }
    if (begin) {
      group ??= crypto.randomUUID()
      creating.current = draft
      run('editing', { active: true })
    }
    const result = await mutate(op, group)
    if (begin && creating.current !== draft) return
    if (begin) creating.current = null
    if (!result || !mounted.current || !result.created.length) {
      if (begin && mounted.current) run('editing', { active: false })
      return
    }
    select(result.created)
    const card = result.cards.find((c) => c.id === result.created[0])
    if (card) {
      reveal(card)
      if (begin) {
        const text = card.text + draft.extra
        if (draft.extra) void mutate({ type: 'SetText', id: card.id, text }, group)
        edit({ ...card, text }, group)
      }
    } else if (begin) run('editing', { active: false })
    return card
  }
  function add(text = '', point?: Point) {
    const center = world(midpoint(), view)
    const start = point ?? { x: center.x - 130, y: center.y - 28 }
    const p = { ...start }
    if (!point)
      while (board.cards.some((c) => Math.abs(c.x - p.x) < 12 && Math.abs(c.y - p.y) < 12)) {
        p.x += 22
        p.y += 22
      }
    return create({ type: 'AddCard', ...p, width: 260, height: 0, text, color: null })
  }
  function branch(id: string, sibling: boolean) {
    void create(
      sibling ? { type: 'AddSibling', of: id, text: '' } : { type: 'AddConnected', from: id, text: '' },
    )
  }
  async function arrange() {
    const result = await mutate({ type: 'Arrange', ids: selectedCards })
    if (result && mounted.current) {
      const changed = new Map(result.cards.map((c) => [c.id, c]))
      setView(
        fit(
          board.cards.map((c) => changed.get(c.id) ?? c),
          size.width,
          size.height,
        ),
      )
    }
  }
  async function copy(ids: string[], cut = false) {
    const text = outline(board, ids)
    if (!text) {
      message('Selecciona una tarjeta con texto.')
      return
    }
    const initial = board
    try {
      await navigator.clipboard.writeText(text)
      if (cut && mounted.current) {
        if (latest.current !== initial) {
          message('Cambió el tablero. Se copió el texto sin retirar la nota.')
          return
        }
        const expected = Object.fromEntries(
          board.cards.filter((c) => ids.includes(c.id) && c.kind !== 'group').map((c) => [c.id, c.text]),
        )
        await mutate({ type: 'Cut', expected })
      }
    } catch {
      message('No se pudo copiar. Las tarjetas siguen en el tablero.')
    }
  }
  const latest = useRef(board)
  latest.current = board
  function pasteText(text: string, point?: Point) {
    if (!text.trim()) return
    const near = world(midpoint(), view)
    void create({ type: 'PasteList', text, ...(point ?? { x: near.x - 130, y: near.y - 30 }) }, false)
  }
  async function paste(point?: Point) {
    try {
      pasteText(await navigator.clipboard.readText(), point)
    } catch {
      message('Usa Ctrl+V para pegar el texto en el lienzo.')
    }
  }
  function duplicate(ids: string[]) {
    void create({ type: 'Duplicate', ids, dx: 24, dy: 24 }, false)
  }
  function tasks(ids: string[]) {
    if (!ids.length) {
      void add('- [ ] ')
      return
    }
    const group = crypto.randomUUID()
    for (const id of ids) {
      const c = cards.get(id)
      if (c?.kind === 'text') void mutate({ type: 'SetText', id, text: toggleTask(c.text, 0) }, group)
    }
  }
  useImperativeHandle(ref, () => ({
    add: () => void add(),
    arrange,
    fit: fitAll,
    focus,
    paste,
    resetZoom,
  }))
  useEffect(() => {
    const el = surface.current!
    function wheel(e: WheelEvent) {
      e.preventDefault()
      const p = local(pos(e), el)
      const f = e.deltaMode === 1 ? 18 : 1
      if (e.ctrlKey || e.metaKey) setView((v) => zoomAt(v, p, v.zoom * Math.exp(-e.deltaY * f * 0.0025)))
      else
        setView((v) => ({
          ...v,
          x: v.x - f * (e.shiftKey ? e.deltaY : e.deltaX),
          y: v.y - f * (e.shiftKey ? 0 : e.deltaY),
        }))
    }
    el.addEventListener('wheel', wheel, { passive: false })
    return () => el.removeEventListener('wheel', wheel)
  }, [])
  useEffect(() => {
    const onPaste = (e: ClipboardEvent) => {
      if (inputTarget(e.target) || document.querySelector('dialog[open]')) return
      e.preventDefault()
      pasteText(e.clipboardData?.getData('text/plain') ?? '')
    }
    const keydown = (e: KeyboardEvent) => {
      if (
        inputTarget(e.target) ||
        e.isComposing ||
        document.querySelector('dialog[open],.menu') ||
        e.defaultPrevented
      )
        return
      const k = e.key.toLowerCase(),
        ctrl = e.ctrlKey || e.metaKey,
        first = cards.get(selectedCards[0])
      if (creating.current && !e.altKey && !ctrl && e.key.length === 1) {
        creating.current.extra += e.key
        e.preventDefault()
        return
      }
      if (e.key === 'Escape') {
        if (drag) {
          setDrag(null)
          run('editing', { active: false })
        } else if (selected.length) select([])
        else run('hide')
      } else if (ctrl && k === 'a')
        select(board.cards.filter((c) => c.kind !== 'group').map((c) => c.id))
      else if (ctrl && k === 'n' && !e.shiftKey && !e.altKey) void add()
      else if (ctrl && k === 'd') duplicate(selected)
      else if (ctrl && (k === 'c' || k === 'x')) void copy(selected, k === 'x')
      else if (ctrl && e.shiftKey && k === 'o') void arrange()
      else if (ctrl && e.shiftKey && k === 'l') tasks(selectedCards)
      else if (ctrl && (k === 'z' || k === 'y')) void mutate(e.shiftKey || k === 'y' ? 'redo' : 'undo')
      else if (ctrl && ['+', '='].includes(k)) zoom(1.2)
      else if (ctrl && k === '-') zoom(1 / 1.2)
      else if (ctrl && k === '1') fitAll()
      else if (ctrl && k === '0') resetZoom()
      else if (k === 'delete' || k === 'backspace') {
        if (selected.length) void mutate({ type: 'Delete', ids: selected })
      } else if (k === 'enter' && first) edit(first)
      else if (k === 'tab' && first) branch(first.id, e.shiftKey)
      else if (k.startsWith('arrow') && first) {
        const side = e.key.slice(5) as Side
        const direction = directions[side]
        if (e.altKey) {
          const d = e.shiftKey ? 1 : 10
          void mutate({ type: 'Move', ids: selectedCards, dx: direction.x * d, dy: direction.y * d })
        } else {
          const next = nearest(board.cards, first, side)
          if (next) {
            select([next.id])
            reveal(next)
          }
        }
      } else if (k === ' ') {
        setSpace(true)
      } else if (!e.altKey && !ctrl && e.key.length === 1 && !e.repeat) void add(e.key)
      else return
      e.preventDefault()
    }
    const release = (e: KeyboardEvent) => {
      if (e.key === ' ') setSpace(false)
    }
    const blur = () => setSpace(false)
    window.addEventListener('paste', onPaste)
    window.addEventListener('keydown', keydown)
    window.addEventListener('keyup', release)
    window.addEventListener('blur', blur)
    return () => {
      window.removeEventListener('paste', onPaste)
      window.removeEventListener('keydown', keydown)
      window.removeEventListener('keyup', release)
      window.removeEventListener('blur', blur)
    }
  })

  function pointerDown(e: ReactPointerEvent, id?: string, side?: Side, resize = false) {
    if (e.button > 1 || inputTarget(e.target)) return
    e.stopPropagation()
    surface.current?.focus({ preventScroll: true })
    const point = local(pos(e), surface.current!)
    const multi = e.ctrlKey || e.shiftKey
    let mode: Drag['mode'] = 'marquee',
      ids = selected
    if (space || e.button === 1) mode = 'pan'
    else if (id) {
      if (multi && ids.includes(id)) {
        select(ids.filter((s) => s !== id))
        return
      }
      if (!ids.includes(id) || side || resize) ids = multi ? [...ids, id] : [id]
      select(ids)
      if (arrows.has(id)) return
      mode = side ? 'connect' : resize ? 'resize' : 'move'
    } else if (!multi) {
      ids = []
      select([])
    }
    if (mode !== 'pan' && mode !== 'marquee') run('editing', { active: true })
    ;(e.target as Element).setPointerCapture(e.pointerId)
    setDrag({ mode, start: point, at: point, pointer: e.pointerId, view, ids, side })
  }
  function pointerMove(e: ReactPointerEvent) {
    if (!drag || e.pointerId !== drag.pointer) return
    const at = local(pos(e), surface.current!)
    setDrag({ ...drag, at })
    if (drag.mode === 'pan')
      setView({ ...view, x: drag.view.x + at.x - drag.start.x, y: drag.view.y + at.y - drag.start.y })
    if (drag.mode === 'marquee') {
      const rect = box(world(drag.start, view), world(at, view))
      select(
        unique([
          ...drag.ids,
          ...board.cards.filter((c) => c.kind !== 'group' && intersects(c, rect)).map((c) => c.id),
        ]),
      )
    }
  }
  function targetAt(p: Point, from: string) {
    return [...board.cards]
      .reverse()
      .find(
        (c) =>
          c.id !== from &&
          c.kind !== 'group' &&
          p.x >= c.x &&
          p.x <= c.x + c.width &&
          p.y >= c.y &&
          p.y <= c.y + c.height,
      )
  }
  async function pointerUp(e: ReactPointerEvent) {
    if (!drag || e.pointerId !== drag.pointer) return
    setDrag(null)
    const at = local(pos(e), surface.current!)
    const dx = Math.round((at.x - drag.start.x) / view.zoom),
      dy = Math.round((at.y - drag.start.y) / view.zoom)
    const first = cards.get(drag.ids[0])
    let enteringEditor = false
    try {
      if (e.type === 'pointercancel' || Math.abs(dx) + Math.abs(dy) < 2) return
      if (drag.mode === 'move')
        await mutate({ type: 'Move', ids: drag.ids.filter((id) => cards.has(id)), dx, dy })
      if (drag.mode === 'resize' && first)
        await mutate({
          type: 'SetFrame',
          id: first.id,
          x: first.x,
          y: first.y,
          width: first.width + dx,
          height: first.height + dy,
        })
      if (drag.mode === 'connect' && first) {
        const p = world(at, view),
          target = targetAt(p, first.id)
        const group = crypto.randomUUID()
        const to =
          target ??
          (await create(
            { type: 'AddCard', x: p.x - 130, y: p.y - 20, width: 260, height: 0, text: '', color: null },
            false,
            group,
          ))
        if (to) {
          await mutate({ type: 'Connect', from: first.id, to: to.id, label: null }, group)
          if (!target) {
            enteringEditor = true
            edit(to, group)
            return
          }
        }
      }
    } finally {
      if (!enteringEditor && !surface.current?.querySelector('textarea'))
        run('editing', { active: false })
    }
  }
  function context(e: React.MouseEvent, id?: string) {
    if (inputTarget(e.target)) return
    e.preventDefault()
    e.stopPropagation()
    const ids = id ? (selected.includes(id) ? selected : [id]) : []
    const card = id ? cards.get(id) : undefined,
      arrow = id ? arrows.get(id) : undefined
    const point = pos(e),
      p = world(local(point, surface.current!), view)
    select(ids)
    const items: MenuItem[] = []
    if (card)
      items.push(
        { label: 'Editar', icon: <Type />, shortcut: 'Intro', run: () => edit(card) },
        { label: 'Idea conectada', shortcut: 'Tab', run: () => branch(card.id, false) },
        { label: 'Idea hermana', shortcut: 'Mayús+Tab', run: () => branch(card.id, true) },
        { label: 'Casillas', icon: <CheckSquare2 />, shortcut: 'Ctrl+Mayús+L', run: () => tasks(ids) },
        'line',
        { label: 'Cortar', icon: <Scissors />, shortcut: 'Ctrl+X', run: () => void copy(ids, true) },
        { label: 'Copiar texto', icon: <Copy />, shortcut: 'Ctrl+C', run: () => void copy(ids) },
        { label: 'Duplicar', icon: <CopyPlus />, shortcut: 'Ctrl+D', run: () => duplicate(ids) },
        { label: 'Traer al frente', icon: <Layers />, run: () => void mutate({ type: 'ToFront', ids }) },
      )
    if (arrow)
      items.push(
        { label: 'Editar etiqueta', icon: <Type />, run: () => setLabel(arrow) },
        {
          label: 'Invertir flecha',
          icon: <ArrowLeftRight />,
          run: () => void mutate({ type: 'Reverse', id: arrow.id }),
        },
        {
          label: (arrow.from_end === 'Arrow' ? 'Quitar' : 'Añadir') + ' punta al inicio',
          run: () =>
            void mutate({
              type: 'SetEnds',
              id: arrow.id,
              from_end: arrow.from_end === 'Arrow' ? 'Plain' : 'Arrow',
              to_end: arrow.to_end,
            }),
        },
        {
          label: (arrow.to_end === 'Arrow' ? 'Quitar' : 'Añadir') + ' punta al final',
          run: () =>
            void mutate({
              type: 'SetEnds',
              id: arrow.id,
              from_end: arrow.from_end,
              to_end: arrow.to_end === 'Arrow' ? 'Plain' : 'Arrow',
            }),
        },
      )
    if (id)
      items.push(
        'line',
        {
          custom: (
            <div className="swatches">
              {[null, ...Object.keys(colors)].map((v, i) => (
                <button
                  key={i}
                  aria-label={palette[i - 1] ?? 'Sin color'}
                  title={palette[i - 1] ?? 'Sin color'}
                  style={{ background: tint(v) }}
                  onClick={() => void mutate({ type: 'SetColor', ids, color: v })}
                >
                  {i === 0 ? '∅' : ''}
                </button>
              ))}
            </div>
          ),
        },
        'line',
        {
          label: 'Eliminar',
          icon: <Trash2 />,
          danger: true,
          shortcut: 'Supr',
          run: () => void mutate({ type: 'Delete', ids }),
        },
      )
    else
      items.push(
        { label: 'Nueva idea', icon: <Plus />, shortcut: 'Ctrl+N', run: () => void add('', p) },
        { label: 'Pegar lista', shortcut: 'Ctrl+V', run: () => void paste(p) },
        { label: 'Ver todo', icon: <Focus />, shortcut: 'Ctrl+1', run: fitAll },
      )
    setMenu({ point, items })
  }
  let step = 24 * view.zoom
  while (step < 14) step *= 2
  const moving = drag && ['move', 'resize'].includes(drag.mode)
  const selectedSet = new Set(selected)
  const shown = board.cards.map((c) => {
    if (!drag || !moving || !selectedSet.has(c.id)) return c
    const dx = (drag.at.x - drag.start.x) / view.zoom,
      dy = (drag.at.y - drag.start.y) / view.zoom
    return drag.mode === 'move'
      ? { ...c, x: c.x + dx, y: c.y + dy }
      : { ...c, width: Math.max(80, c.width + dx), height: Math.max(40, c.height + dy) }
  })
  const displayed = new Map(shown.map((c) => [c.id, c]))
  const startCard = drag && displayed.get(drag.ids[0])
  const connecting =
    drag?.mode === 'connect' && startCard && drag.side
      ? { from: anchor(startCard, drag.side), to: world(drag.at, view) }
      : null
  const target = connecting && startCard ? targetAt(connecting.to, startCard.id) : null
  const visible = {
    ...world({ x: -150, y: -150 }, view),
    width: (size.width + 300) / view.zoom,
    height: (size.height + 300) / view.zoom,
  }
  const dragBox = drag?.mode === 'marquee' ? box(drag.start, drag.at) : null
  return (
    <div
      ref={surface}
      className={'canvas' + (space ? ' grab' : '') + (drag?.mode === 'pan' ? ' panning' : '')}
      tabIndex={-1}
      aria-label="Lienzo"
      style={{
        backgroundSize: step + 'px ' + step + 'px',
        backgroundPosition: view.x - step / 2 + 'px ' + (view.y - step / 2) + 'px',
      }}
      onContextMenu={(e) => context(e)}
      onPointerDown={(e) => pointerDown(e)}
      onPointerMove={pointerMove}
      onPointerUp={pointerUp}
      onPointerCancel={pointerUp}
      onDoubleClick={(e) => {
        if (e.target === surface.current) void add('', world(local(pos(e), surface.current!), view))
      }}
    >
      <div
        className="world"
        style={{ transform: `translate(${view.x}px,${view.y}px) scale(${view.zoom})` }}
      >
        <svg className="edges" width="1" height="1" overflow="visible">
          {board.arrows.map((a, i) => {
            const from = displayed.get(a.from),
              to = displayed.get(a.to)
            if (!from || !to) return null
            const c = curve(from, to, a)
            const color = selectedSet.has(a.id) ? 'var(--accent-ink)' : (tint(a.color) ?? 'var(--arrow)')
            const mark = 'url(#head' + i + ')'
            return (
              <g
                key={a.id}
                onPointerDown={(e) => pointerDown(e, a.id)}
                onContextMenu={(e) => context(e, a.id)}
                onDoubleClick={(e) => {
                  e.stopPropagation()
                  setLabel(a)
                }}
              >
                <defs>
                  <marker
                    id={'head' + i}
                    markerWidth="7"
                    markerHeight="7"
                    refX="6.5"
                    refY="3.5"
                    orient="auto-start-reverse"
                  >
                    <path d="M0 0 7 3.5 0 7 1.6 3.5Z" fill={color} />
                  </marker>
                </defs>
                <path
                  d={c.path}
                  fill="none"
                  stroke="transparent"
                  className="edge-hit"
                  strokeWidth={14 / view.zoom}
                />
                <path
                  d={c.path}
                  fill="none"
                  stroke={color}
                  strokeWidth={selectedSet.has(a.id) ? 2.5 : 1.8}
                  markerStart={a.from_end === 'Arrow' ? mark : undefined}
                  markerEnd={a.to_end === 'Arrow' ? mark : undefined}
                />
                {a.label && (
                  <text x={c.x} y={c.y} textAnchor="middle" dominantBaseline="central">
                    {a.label}
                  </text>
                )}
              </g>
            )
          })}
          {connecting && (
            <line
              x1={connecting.from.x}
              x2={connecting.to.x}
              y1={connecting.from.y}
              y2={connecting.to.y}
              stroke="var(--accent-ink)"
              strokeWidth="2"
              strokeDasharray="5 3"
            />
          )}
        </svg>
        {shown.map((c) => {
          const active = editing?.id === c.id
          if (!active && !selectedSet.has(c.id) && !intersects(c, visible)) return null
          const color = tint(c.color)
          return (
            <article
              key={c.id}
              data-card={c.id}
              className={[
                'card',
                c.kind,
                selectedSet.has(c.id) || target === c ? 'selected' : '',
                active ? 'editing' : '',
                color ? 'tinted' : '',
              ].join(' ')}
              style={
                {
                  left: c.x,
                  top: c.y,
                  width: c.width,
                  height: c.height,
                  '--tint': color,
                } as CSSProperties
              }
              onPointerDown={(e) => pointerDown(e, c.id)}
              onContextMenu={(e) => context(e, c.id)}
              onDoubleClick={(e) => {
                e.stopPropagation()
                edit(c)
              }}
            >
              {active ? (
                <Editor
                  initial={editing.initial}
                  end={(text) => {
                    if (editing.fresh && emptyIdea(text))
                      void mutate({ type: 'Delete', ids: [c.id] }, editing.group)
                    setEditing(null)
                    run('editing', { active: false })
                  }}
                  branch={(sibling) => branch(c.id, sibling)}
                  save={(text, height) => {
                    const group = editing.group
                    void mutate({ type: 'SetText', id: c.id, text }, group)
                    if (Math.abs(c.height - height) > 1)
                      void mutate(
                        { type: 'SetFrame', id: c.id, x: c.x, y: c.y, width: c.width, height },
                        group,
                      )
                  }}
                />
              ) : (
                <CardBody card={c} change={(text) => void mutate({ type: 'SetText', id: c.id, text })} />
              )}
              {!active &&
                c.kind !== 'group' &&
                sides.map((s) => (
                  <button
                    key={s}
                    className={'port ' + s}
                    title="Arrastra para conectar"
                    aria-label={'Conectar ' + s}
                    tabIndex={-1}
                    onPointerDown={(e) => pointerDown(e, c.id, s)}
                  />
                ))}
              {!active && selectedSet.has(c.id) && (
                <span className="resize" onPointerDown={(e) => pointerDown(e, c.id, undefined, true)} />
              )}
            </article>
          )
        })}
      </div>
      {!board.cards.length && (
        <div className="blank">
          <svg
            viewBox="0 0 104 68"
            width="104"
            height="68"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.6"
          >
            <path d="M43 34 C54 34 52 15 64 15 M43 34 C54 34 52 53 64 53 M60 11l4 4-4 4 M60 49l4 4-4 4" />
            <rect x="3" y="21" width="40" height="26" rx="6" />
            <rect x="68" y="4" width="32" height="22" rx="5" />
            <rect x="68" y="42" width="32" height="22" rx="5" />
            <path d="M11 31h23M11 37h13M75 15h17M75 53h17" />
          </svg>
          <strong>Tu primera idea</strong>
          <span>Haz doble clic o empieza a escribir</span>
          <small>
            Usa <kbd>Tab</kbd> para conectar otra tarjeta
          </small>
        </div>
      )}
      {dragBox && (
        <div
          className="marquee"
          style={{ left: dragBox.x, top: dragBox.y, width: dragBox.width, height: dragBox.height }}
        />
      )}
      <div
        className="zoom"
        onPointerDown={(e) => e.stopPropagation()}
        onDoubleClick={(e) => e.stopPropagation()}
      >
        <IconButton label="Alejar (Ctrl+−)" onClick={() => zoom(1 / 1.2)}>
          <Minus />
        </IconButton>
        <button title="Tamaño real (Ctrl+0)" onClick={resetZoom}>
          {Math.round(view.zoom * 100)}%
        </button>
        <IconButton label="Acercar (Ctrl++)" onClick={() => zoom(1.2)}>
          <Plus />
        </IconButton>
        <i />
        <IconButton label="Ver todo (Ctrl+1)" onClick={fitAll}>
          <Focus />
        </IconButton>
      </div>
      {menu && (
        <div onPointerDown={(e) => e.stopPropagation()}>
          <Menu {...menu} close={() => setMenu(null)} />
        </div>
      )}
      {label && (
        <div onPointerDown={(e) => e.stopPropagation()}>
          <Prompt
            title="Etiqueta de la flecha"
            initial={label.label ?? ''}
            close={() => setLabel(null)}
            done={(text) => void mutate({ type: 'SetLabel', id: label.id, label: text || null })}
          />
        </div>
      )}
    </div>
  )
}
