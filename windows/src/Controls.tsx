import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { Check, X } from 'lucide-react'
import { type Card, type Point } from './bridge'
import { clamp, task, toggleTask } from './model'

export function IconButton({
  children,
  label,
  onClick,
  pressed,
  kind = '',
}: {
  children: ReactNode
  label: string
  onClick: () => void
  pressed?: boolean
  kind?: string
}) {
  return (
    <button
      className={'icon ' + kind}
      title={label}
      aria-label={label}
      aria-pressed={pressed}
      onClick={onClick}
    >
      {children}
    </button>
  )
}

export type MenuItem =
  | { label: string; shortcut?: string; danger?: boolean; icon?: ReactNode; run: () => void }
  | 'line'
  | { custom: ReactNode }
export function Menu({ point, items, close }: { point: Point; items: MenuItem[]; close: () => void }) {
  const ref = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const el = ref.current!
    el.style.left = clamp(point.x, 8, innerWidth - el.offsetWidth - 8) + 'px'
    el.style.top = clamp(point.y, 8, innerHeight - el.offsetHeight - 8) + 'px'
    const dismiss = (e: Event) => {
      if (!el.contains(e.target as Node)) close()
    }
    const key = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.stopImmediatePropagation()
        close()
      }
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.stopImmediatePropagation()
        e.preventDefault()
        const buttons = Array.from(el.querySelectorAll('button'))
        const i = buttons.indexOf(document.activeElement as HTMLButtonElement)
        buttons[(i + (e.key === 'ArrowDown' ? 1 : -1) + buttons.length) % buttons.length]?.focus()
      }
    }
    window.addEventListener('pointerdown', dismiss, true)
    window.addEventListener('keydown', key, true)
    return () => {
      window.removeEventListener('pointerdown', dismiss, true)
      window.removeEventListener('keydown', key, true)
    }
  }, [point, close])
  return (
    <div role="menu" className="menu" ref={ref} onContextMenu={(e) => e.preventDefault()}>
      {items.map((item, i) =>
        item === 'line' ? (
          <hr key={i} />
        ) : 'custom' in item ? (
          <div key={i} onClick={close}>
            {item.custom}
          </div>
        ) : (
          <button
            role="menuitem"
            key={i}
            className={item.danger ? 'danger' : ''}
            onClick={() => {
              close()
              item.run()
            }}
          >
            {item.icon}
            <span>{item.label}</span>
            {item.shortcut && <kbd>{item.shortcut}</kbd>}
          </button>
        ),
      )}
    </div>
  )
}

export function Dialog({
  title,
  children,
  close,
}: {
  title: string
  children: ReactNode
  close: () => void
}) {
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    dialog.current?.showModal()
    const d = dialog.current
    return () => d?.close()
  }, [])
  return (
    <dialog
      ref={dialog}
      onCancel={close}
      aria-label={title}
      onKeyDown={(e) => e.stopPropagation()}
      onClick={(e) => {
        if (e.target === dialog.current) close()
      }}
    >
      <section>
        <div className="dialog-head">
          <h2>{title}</h2>
          <IconButton label="Cerrar" onClick={close}>
            <X />
          </IconButton>
        </div>
        {children}
      </section>
    </dialog>
  )
}

export function Prompt({
  title,
  initial,
  done,
  close,
}: {
  title: string
  initial: string
  done: (value: string) => void
  close: () => void
}) {
  const [text, set] = useState(initial)
  return (
    <Dialog title={title} close={close}>
      <form
        onSubmit={(e) => {
          e.preventDefault()
          close()
          done(text.trim())
        }}
      >
        <input
          aria-label={title}
          autoFocus
          onFocus={(e) => e.currentTarget.select()}
          value={text}
          onChange={(e) => set(e.target.value)}
        />
        <footer>
          <button type="button" onClick={close}>
            Cancelar
          </button>
          <button className="primary">Guardar</button>
        </footer>
      </form>
    </Dialog>
  )
}

function inline(text: string) {
  return text
    .split(/(\*\*[^*]+\*\*)/g)
    .map((chunk, i) => (i % 2 ? <strong key={i}>{chunk.slice(2, -2)}</strong> : chunk))
}
export function CardBody({ card, change }: { card: Card; change: (text: string) => void }) {
  return (
    <div className="body">
      {card.text.split('\n').map((line, i) => {
        const box = line.match(task),
          heading = line.match(/^(#{1,3})\s+/)
        if (box) {
          const checked = box[2] !== ' '
          return (
            <div className={'task' + (checked ? ' done' : '')} key={i}>
              <button
                role="checkbox"
                aria-label={line.slice(box[0].length) || 'Tarea'}
                aria-checked={checked}
                onPointerDown={(e) => e.stopPropagation()}
                onDoubleClick={(e) => e.stopPropagation()}
                onClick={() => {
                  const lines = card.text.split('\n')
                  lines[i] = line.replace(task, box[1] + (checked ? '- [ ] ' : '- [x] '))
                  change(lines.join('\n'))
                }}
              >
                {checked && <Check size={12} strokeWidth={3} />}
              </button>
              <span>{inline(line.slice(box[0].length))}</span>
            </div>
          )
        }
        return (
          <div key={i} className={heading ? 'h' + heading[1].length : ''}>
            {inline(
              (heading ? line.slice(heading[0].length) : line.replace(/^[-*]\s/, '• ')) || '\u200b',
            )}
          </div>
        )
      })}
    </div>
  )
}

type EditorProps = {
  initial: string
  save: (text: string, height: number) => void
  end: (text: string) => void
  branch: (sibling: boolean) => void
}
export function Editor({ initial, save, end, branch }: EditorProps) {
  const ref = useRef<HTMLTextAreaElement>(null)
  const last = useRef(initial),
    timer = useRef<number | undefined>(undefined)
  const commit = () => {
    window.clearTimeout(timer.current)
    const el = ref.current
    if (el && el.value !== last.current) {
      last.current = el.value
      const headingExtra = el.value
        .split('\n')
        .reduce((n, line) => n + (/^# /.test(line) ? 6 : /^## /.test(line) ? 3 : 0), 0)
      save(el.value, Math.max(40, el.scrollHeight + 2 + headingExtra))
    }
  }
  useLayoutEffect(() => {
    const el = ref.current!
    el.focus({ preventScroll: true })
    el.setSelectionRange(el.value.length, el.value.length)
    el.style.height = '0px'
    el.style.height = el.scrollHeight + 'px'
    return () => window.clearTimeout(timer.current)
  }, [])
  function resize() {
    const el = ref.current!
    el.style.height = '0px'
    el.style.height = el.scrollHeight + 'px'
    window.clearTimeout(timer.current)
    timer.current = window.setTimeout(commit, 420)
  }
  return (
    <textarea
      aria-label="Texto de la tarjeta"
      ref={ref}
      defaultValue={initial}
      placeholder="Escribe una idea…"
      onPointerDown={(e) => e.stopPropagation()}
      onDoubleClick={(e) => e.stopPropagation()}
      onInput={resize}
      onBlur={(e) => {
        commit()
        end(e.currentTarget.value)
      }}
      onKeyDown={(e) => {
        if (e.nativeEvent.isComposing) return
        const el = e.currentTarget
        const pos = el.selectionStart,
          start = el.value.lastIndexOf('\n', pos - 1) + 1
        const line = el.value.slice(start, pos)
        if (e.key === 'Escape') {
          e.preventDefault()
          e.stopPropagation()
          el.blur()
        } else if (e.key === 'Tab') {
          e.preventDefault()
          e.stopPropagation()
          el.blur()
          branch(e.shiftKey)
        } else if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === 'l') {
          e.preventDefault()
          const next = toggleTask(el.value, el.value.slice(0, pos).split('\n').length - 1)
          const cursor = pos + next.length - el.value.length
          el.value = next
          el.setSelectionRange(Math.max(start, cursor), Math.max(start, cursor))
          resize()
        } else if (e.key === 'Enter' && !e.shiftKey && task.test(line) && pos === el.selectionEnd) {
          e.preventDefault()
          const match = line.match(task)!
          if (line.length === match[0].length) el.setRangeText('', start, pos, 'end')
          else el.setRangeText('\n' + match[1] + '- [ ] ', pos, pos, 'end')
          resize()
        }
      }}
    />
  )
}
