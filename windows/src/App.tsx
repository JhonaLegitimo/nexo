import { useEffect, useRef, useState } from 'react'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { listen } from '@tauri-apps/api/event'
import {
  Cloud,
  CloudOff,
  Ellipsis,
  FolderOpen,
  GitFork,
  Keyboard,
  LayoutDashboard,
  Minus,
  PanelLeft,
  PenLine,
  Pin,
  Plus,
  Power,
  Redo2,
  Search,
  Settings2,
  Square,
  Trash2,
  Undo2,
  X,
} from 'lucide-react'
import {
  type Board,
  type Hit,
  type Edit,
  type Delta,
  type Sync,
  type Report,
  type Init,
  type Snapshot,
  type Settings,
  type Point,
  call,
  message,
  run,
} from './bridge'
import { applyDelta } from './model'
import { Canvas, type CanvasTools } from './Canvas'
import { IconButton, Menu, type MenuItem, Prompt, Dialog } from './Controls'
import { Preferences, Help } from './Settings'

const panel = getCurrentWindow()
function blur() {
  if (document.activeElement instanceof HTMLElement) document.activeElement.blur()
}
const shortDate = (ms: number) => {
  const date = new Date(ms)
  return new Intl.DateTimeFormat('es', {
    ...(date.toDateString() === new Date().toDateString()
      ? { hour: '2-digit', minute: '2-digit' }
      : { day: 'numeric', month: 'short' }),
  }).format(date)
}
const remember = (key: string, v: string) => localStorage.setItem('nexo.' + key, v)
const get = (key: string) => localStorage.getItem('nexo.' + key)

export function App() {
  const [settings, setSettings] = useState<Settings>()
  const [sync, setSync] = useState<Sync>({
    phase: 'local',
    message: 'Solo en este equipo',
    server: '',
    generation: 0,
    conflicts: 0,
  })
  const [boards, setBoards] = useState<Board[]>([])
  const [board, setBoard] = useState<Snapshot>()
  const [query, setQuery] = useState('')
  const [hits, setHits] = useState<Hit[]>([])
  const [sidebar, setSidebar] = useState(get('sidebar') !== 'false')
  const [pinned, setPinned] = useState(get('pinned') !== 'false')
  const [dialog, setDialog] = useState<'settings' | 'help' | 'new' | Board | null>(null)
  const [remove, setRemove] = useState<Board>()
  const [notice, setNotice] = useState('')
  const [error, setError] = useState('')
  const [menu, setMenu] = useState<{ point: Point; items: MenuItem[] } | null>(null)
  const canvas = useRef<CanvasTools>(null),
    search = useRef<HTMLInputElement>(null)
  const current = useRef(''),
    folder = useRef(''),
    version = useRef(0)
  const timer = useRef<number | undefined>(undefined),
    syncRef = useRef(sync)
  const dirty = useRef(false)

  async function list() {
    const rows = await call<Board[]>('list')
    setBoards(rows)
    return rows
  }
  async function save() {
    window.clearTimeout(timer.current)
    const reports = await call<Report[]>('flush')
    const failure = reports.find((r) => r.error)
    if (failure) throw new Error('No se pudo guardar ' + failure.board + '. ' + failure.error)
    dirty.current = false
    const copy = reports.find((r) => r.conflict_copy)
    if (copy) {
      message('Se guardó la edición en «' + copy.conflict_copy + '».')
      if (current.current === copy.board) await openBoard(copy.conflict_copy!)
    }
    if (reports.length) await list()
  }
  async function openBoard(id: string, focus?: string | null) {
    const ticket = ++version.current
    const snapshot = await call<Snapshot>('open', { board: id })
    if (ticket !== version.current) return
    current.current = id
    remember('last.' + folder.current, id)
    setBoard(snapshot)
    void panel.setTitle('Nexo — ' + id).catch(message)
    if (focus) requestAnimationFrame(() => canvas.current?.focus(focus))
  }
  async function reload(initial = false) {
    const rows = await list()
    const previous = initial ? get('last.' + folder.current) : current.current
    const id = rows.find((b) => b.id === previous)?.id ?? rows[0]?.id
    if (id) await openBoard(id)
    else {
      current.current = ''
      setBoard(undefined)
    }
  }
  async function check() {
    const next = await call<Sync>('status')
    const prev = syncRef.current
    if (next.generation !== prev.generation) {
      if (document.querySelector('.card textarea, .canvas dialog[open]') || dirty.current) return
      await reload()
      if (next.conflicts > prev.conflicts)
        message('Se conservó una copia recuperable en los tableros «Conflicto».')
    }
    if (
      next.message !== prev.message ||
      next.phase !== prev.phase ||
      next.generation !== prev.generation ||
      next.server !== prev.server
    ) {
      setSync(next)
      syncRef.current = next
    }
  }
  async function boot() {
    try {
      const init = await call<Init>('init')
      folder.current = init.settings.folder
      setSettings(init.settings)
      setSync(init.sync)
      syncRef.current = init.sync
      if (init.notice) message(init.notice)
      await reload(true)
      setError('')
    } catch (e) {
      setError(String(e))
    }
  }
  useEffect(() => {
    function toast(e: Event) {
      setNotice((e as CustomEvent).detail)
    }
    function online() {
      if (syncRef.current.phase !== 'local') run('sync')
    }
    window.addEventListener('online', online)
    window.addEventListener('nexo-message', toast)
    void boot()
    const listeners = [
      listen('panel-hide', () => {
        blur()
        setMenu(null)
        void save().catch(message)
      }),
      listen('panel-show', () => {
        if (!document.querySelector('.card textarea'))
          void save()
            .then(() => reload())
            .catch(message)
        run('scan')
      }),
      listen('settings', () => {
        blur()
        setDialog('settings')
      }),
      listen('exit-request', () => {
        blur()
        void save()
          .then(() => run('quit'))
          .catch(message)
      }),
    ]
    return () => {
      window.removeEventListener('online', online)
      window.removeEventListener('nexo-message', toast)
      listeners.forEach((p) => void p.then((unlisten) => unlisten()))
    }
  }, [])
  useEffect(() => {
    if (sync.phase === 'local') return
    const timer = window.setInterval(() => void check().catch(message), 1200)
    return () => window.clearInterval(timer)
  }, [sync.phase])
  useEffect(() => {
    remember('sidebar', String(sidebar))
  }, [sidebar])
  useEffect(() => {
    remember('pinned', String(pinned))
    void panel.setAlwaysOnTop(pinned).catch(message)
  }, [pinned])
  useEffect(() => {
    if (!notice) return
    const timer = window.setTimeout(() => setNotice(''), 5500)
    return () => window.clearTimeout(timer)
  }, [notice])
  useEffect(() => {
    if (!query.trim()) {
      setHits([])
      return
    }
    let valid = true
    const timer = window.setTimeout(
      () =>
        void call<Hit[]>('search', { query: query.trim() })
          .then((rows) => {
            if (valid) setHits(rows)
          })
          .catch(message),
      100,
    )
    return () => {
      valid = false
      window.clearTimeout(timer)
    }
  }, [query, boards])
  async function mutate(change: Edit, group?: string): Promise<Delta | null> {
    if (!board || current.current !== board.info.id) return null
    const id = board.info.id
    try {
      const delta = await (typeof change === 'string'
        ? call<Delta | null>(change, { board: id })
        : call<Delta>('apply', { board: id, op: change, group }))
      if (!delta) return null
      setBoard((prev) => (prev?.info.id === id ? applyDelta(prev, delta) : prev))
      dirty.current = true
      window.clearTimeout(timer.current)
      timer.current = window.setTimeout(
        () => void save().catch(message),
        typeof change !== 'string' && change.type === 'SetText' ? 500 : 100,
      )
      return delta
    } catch (e) {
      message(e)
      return null
    }
  }
  function selectBoard(id: string, card?: string | null) {
    blur()
    setQuery('')
    void save()
      .then(() => openBoard(id, card))
      .catch(message)
  }
  async function manage(action: 'create' | 'rename' | 'trash', title: string, old?: Board) {
    await save()
    if (action === 'trash' && old) {
      await call('trash', { board: old.id })
      await reload()
      message('«' + old.title + '» se movió a la papelera de Nexo.')
    } else {
      const row = await call<Board>(action, { title: title || 'Tablero nuevo', board: old?.id })
      setQuery('')
      await list()
      await openBoard(row.id)
    }
    setError('')
  }
  function openSearch() {
    setSidebar(true)
    requestAnimationFrame(() => {
      search.current?.focus()
      search.current?.select()
    })
  }
  function hide() {
    blur()
    void save()
      .then(() => run('hide'))
      .catch(message)
  }
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing || dialog || remove || menu) return
      const k = e.key.toLowerCase()
      if (e.ctrlKey && k === 'f') openSearch()
      else if (e.ctrlKey && e.shiftKey && k === 'n') {
        blur()
        setDialog('new')
      } else if (e.ctrlKey && !e.altKey && k === 'n') {
        blur()
        if (canvas.current) canvas.current.add()
        else setDialog('new')
      } else if (e.ctrlKey && e.altKey && k === 's') setSidebar(!sidebar)
      else if (e.ctrlKey && k === ',') {
        blur()
        setDialog('settings')
      } else if (k === 'f1') setDialog('help')
      else if (e.ctrlKey && k === 'w') hide()
      else if (k === 'escape' && !board && !(e.target instanceof HTMLInputElement)) hide()
      else return
      e.preventDefault()
    }
    window.addEventListener('keydown', key, true)
    return () => window.removeEventListener('keydown', key, true)
  })
  function boardMenu(e: React.MouseEvent, b: Board) {
    e.preventDefault()
    e.stopPropagation()
    setMenu({
      point: { x: e.clientX, y: e.clientY },
      items: [
        { icon: <PenLine />, label: 'Cambiar nombre', run: () => setDialog(b) },
        { icon: <FolderOpen />, label: 'Abrir carpeta', run: () => run('reveal', { trash: false }) },
        'line',
        { label: 'Mover a la papelera', icon: <Trash2 />, danger: true, run: () => setRemove(b) },
      ],
    })
  }
  function more() {
    setMenu({
      point: { x: window.innerWidth - 345, y: 49 },
      items: [
        { label: 'Deshacer', icon: <Undo2 />, shortcut: 'Ctrl+Z', run: () => void mutate('undo') },
        { label: 'Rehacer', icon: <Redo2 />, shortcut: 'Ctrl+Y', run: () => void mutate('redo') },
        { label: 'Pegar lista', shortcut: 'Ctrl+V', run: () => canvas.current?.paste() },
        { label: 'Buscar en todo', icon: <Search />, shortcut: 'Ctrl+F', run: openSearch },
        'line',
        { label: 'Ver todo', shortcut: 'Ctrl+1', run: () => canvas.current?.fit() },
        { label: 'Tamaño real', shortcut: 'Ctrl+0', run: () => canvas.current?.resetZoom() },
        { label: 'Abrir papelera', icon: <Trash2 />, run: () => run('reveal', { trash: true }) },
        'line',
        { label: 'Atajos de teclado', shortcut: 'F1', icon: <Keyboard />, run: () => setDialog('help') },
        { label: 'Ajustes', shortcut: 'Ctrl+,', icon: <Settings2 />, run: () => setDialog('settings') },
        {
          label: 'Salir de Nexo',
          icon: <Power />,
          run: () =>
            void save()
              .then(() => run('quit'))
              .catch(message),
        },
      ],
    })
  }

  return (
    <main
      className={sidebar ? 'with-sidebar' : ''}
      onContextMenu={(e) => {
        if (!(e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement))
          e.preventDefault()
      }}
    >
      {sidebar && (
        <aside>
          <div className="side-brand" data-tauri-drag-region>
            <span className="brand-mark">
              <GitFork />
            </span>
            Nexo
            <IconButton
              label={sync.message + ' · Ajustes de sincronización'}
              kind={'sync ' + sync.phase}
              onClick={() => setDialog('settings')}
            >
              {sync.phase === 'offline' || sync.phase === 'error' ? <CloudOff /> : <Cloud />}
            </IconButton>
          </div>
          <div className="search">
            <Search />
            <input
              ref={search}
              type="search"
              aria-label="Buscar en todo"
              placeholder="Buscar en todo"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Escape') {
                  setQuery('')
                  blur()
                } else if (e.key === 'Enter' && hits.length) selectBoard(hits[0].board, hits[0].card)
              }}
            />
          </div>
          <div className="side-label">
            {query.trim() ? 'Resultados' : 'Tableros'}
            <span>{query.trim() ? hits.length : boards.length}</span>
          </div>
          <nav aria-label="Tableros">
            {query.trim() ? (
              hits.length ? (
                hits.map((h, i) => (
                  <button className="hit" key={i} onClick={() => selectBoard(h.board, h.card)}>
                    <span>
                      {h.snippet.slice(0, h.match_start)}
                      <mark>{h.snippet.slice(h.match_start, h.match_start + h.match_len)}</mark>
                      {h.snippet.slice(h.match_start + h.match_len)}
                    </span>
                    <small>{h.card ? h.board_title : 'Tablero'}</small>
                  </button>
                ))
              ) : (
                <p className="muted">Sin resultados</p>
              )
            ) : (
              boards.map((b) => (
                <div
                  className={'board-row' + (board?.info.id === b.id ? ' active' : '')}
                  key={b.id}
                  onContextMenu={(e) => boardMenu(e, b)}
                >
                  <button
                    className="board-button"
                    title={b.title}
                    onClick={() => selectBoard(b.id)}
                    onDoubleClick={() => setDialog(b)}
                  >
                    <LayoutDashboard />
                    <span>
                      {b.title}
                      <small>{shortDate(b.modified_ms)}</small>
                    </span>
                  </button>
                  <button
                    aria-label={'Opciones de ' + b.title}
                    className="options"
                    onClick={(e) => boardMenu(e, b)}
                  >
                    <Ellipsis />
                  </button>
                </div>
              ))
            )}
          </nav>
          <div className="sidebar-footer">
            <button title="Nuevo tablero (Ctrl+Mayús+N)" onClick={() => setDialog('new')}>
              <Plus />
              Nuevo tablero
            </button>
            <IconButton label="Ajustes (Ctrl+,)" onClick={() => setDialog('settings')}>
              <Settings2 />
            </IconButton>
          </div>
        </aside>
      )}
      <header data-tauri-drag-region>
        <IconButton label="Mostrar u ocultar tableros (Ctrl+Alt+S)" onClick={() => setSidebar(!sidebar)}>
          <PanelLeft />
        </IconButton>
        <h1 data-tauri-drag-region onDoubleClick={() => board && setDialog(board.info)}>
          {board?.info.title ?? 'Nexo'}
        </h1>
        <button
          className="arrange"
          title="Ordenar las tarjetas (Ctrl+Mayús+O)"
          disabled={!board?.cards.length}
          onClick={() => canvas.current?.arrange()}
        >
          <GitFork />
          Ordenar
        </button>
        <IconButton
          label="Nueva idea (Ctrl+N)"
          kind="add"
          onClick={() => (board ? canvas.current?.add() : setDialog('new'))}
        >
          <Plus />
        </IconButton>
        <IconButton label="Mantener encima" pressed={pinned} onClick={() => setPinned(!pinned)}>
          <Pin />
        </IconButton>
        <IconButton label="Más opciones" onClick={more}>
          <Ellipsis />
        </IconButton>
        <div className="caption">
          <IconButton
            label="Minimizar"
            onClick={() => {
              void panel.minimize()
            }}
          >
            <Minus />
          </IconButton>
          <IconButton
            label="Maximizar o restaurar"
            onClick={() => {
              void panel.toggleMaximize()
            }}
          >
            <Square />
          </IconButton>
          <IconButton label="Ocultar panel" onClick={hide}>
            <X />
          </IconButton>
        </div>
      </header>
      {board && settings ? (
        <Canvas
          key={JSON.stringify([settings.folder, board.info.id])}
          ref={canvas}
          folder={settings.folder}
          board={board}
          mutate={mutate}
        />
      ) : (
        <div className="no-board">
          {error ? (
            <>
              <p>{error}</p>
              <button onClick={() => void boot()}>Reintentar</button>
            </>
          ) : settings ? (
            <button className="primary" onClick={() => setDialog('new')}>
              <Plus />
              Crear tablero
            </button>
          ) : (
            <span>Abriendo Nexo…</span>
          )}
        </div>
      )}
      {menu && <Menu {...menu} close={() => setMenu(null)} />}
      {dialog === 'help' && <Help close={() => setDialog(null)} />}
      {dialog === 'settings' && settings && (
        <Preferences
          settings={settings}
          sync={sync}
          close={() => setDialog(null)}
          update={setSettings}
          check={() => void check().catch(message)}
          folder={() =>
            void save()
              .then(() => call<Settings | null>('folder'))
              .then(async (next) => {
                if (next) {
                  setDialog(null)
                  setQuery('')
                  setBoard(undefined)
                  current.current = ''
                  await boot()
                }
              })
              .catch(message)
          }
        />
      )}
      {dialog && (dialog === 'new' || typeof dialog === 'object') && (
        <Prompt
          title={dialog === 'new' ? 'Nuevo tablero' : 'Cambiar nombre'}
          initial={dialog === 'new' ? 'Tablero nuevo' : dialog.title}
          close={() => setDialog(null)}
          done={(title) => {
            if (title)
              void manage(
                dialog === 'new' ? 'create' : 'rename',
                title,
                dialog === 'new' ? undefined : dialog,
              ).catch(message)
          }}
        />
      )}
      {remove && (
        <Dialog title="Mover a la papelera" close={() => setRemove(undefined)}>
          <p>
            Se quitará «{remove.title}» de {sync.phase === 'local' ? 'este equipo' : 'todos tus equipos'}
            . Podrás recuperarlo en la papelera de Nexo.
          </p>
          <footer>
            <button onClick={() => setRemove(undefined)}>Cancelar</button>
            <button
              className="danger"
              onClick={() => {
                setRemove(undefined)
                void manage('trash', '', remove).catch(message)
              }}
            >
              Mover a la papelera
            </button>
          </footer>
        </Dialog>
      )}
      {notice && (
        <div className="toast" role="status">
          <span>{notice}</span>
          <button aria-label="Descartar aviso" onClick={() => setNotice('')}>
            <X />
          </button>
        </div>
      )}
    </main>
  )
}
