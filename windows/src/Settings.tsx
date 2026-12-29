import { useEffect, useState } from 'react'
import { Cloud, ExternalLink, FolderOpen, Keyboard, Monitor, ShieldCheck } from 'lucide-react'
import { disable, enable, isEnabled } from '@tauri-apps/plugin-autostart'
import { type Settings, type Sync, call, message, run } from './bridge'
import { Dialog } from './Controls'

export function Preferences({
  settings,
  update,
  sync,
  close,
  check,
  folder,
}: {
  settings: Settings
  update: (s: Settings) => void
  sync: Sync
  close: () => void
  check: () => void
  folder: () => void
}) {
  const [server, setServer] = useState(sync.server || import.meta.env.VITE_NEXO_SYNC_URL || '')
  const [fingerprint, setFingerprint] = useState('')
  const [launch, setLaunch] = useState(false)
  const [failure, setFailure] = useState('')
  const [record, setRecord] = useState(false)
  const [waiting, setWaiting] = useState(false)
  useEffect(() => {
    isEnabled().then(setLaunch).catch(message)
  }, [])
  useEffect(() => {
    if (sync.phase === 'online') setFingerprint('')
  }, [sync.phase])
  async function perform(action: () => Promise<void>) {
    setFailure('')
    setWaiting(true)
    try {
      await action()
    } catch (e) {
      setFailure(String(e))
    } finally {
      setWaiting(false)
    }
  }
  const options = (shortcut: string, corner: number) =>
    void perform(async () => {
      const result = await call<Settings>('options', { shortcut, corner })
      update(result)
    })
  return (
    <Dialog title="Ajustes de Nexo" close={close}>
      <div className="settings">
        <h3>
          <Monitor />
          Panel de Windows
        </h3>
        <div className="row">
          <span>Atajo global</span>
          <button
            className={record ? 'listening' : ''}
            onClick={() => setRecord(true)}
            onBlur={() => setRecord(false)}
            onKeyDown={(e) => {
              if (!record) return
              e.preventDefault()
              if (e.key === 'Escape') {
                setRecord(false)
                return
              }
              if (!e.ctrlKey || !/^([A-Z0-9])$/i.test(e.key)) return
              setRecord(false)
              options(
                ['Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift', e.key.toUpperCase()]
                  .filter(Boolean)
                  .join('+'),
                settings.corner,
              )
            }}
          >
            <Keyboard />
            {record ? 'Pulsa Ctrl + otra tecla' : settings.shortcut}
          </button>
        </div>
        <label className="row">
          Esquina activa
          <select
            value={settings.corner}
            onChange={(e) => options(settings.shortcut, Number(e.target.value))}
          >
            {[
              'Ninguna',
              'Superior izquierda',
              'Superior derecha',
              'Inferior izquierda',
              'Inferior derecha',
            ].map((text, i) => (
              <option key={i} value={i}>
                {text}
              </option>
            ))}
          </select>
        </label>
        <label className="row">
          Iniciar en la bandeja al entrar en Windows
          <input
            type="checkbox"
            checked={launch}
            onChange={() =>
              void perform(async () => {
                await (launch ? disable() : enable())
                setLaunch(!launch)
              })
            }
          />
        </label>
        <h3>
          <FolderOpen />
          Carpeta de notas
        </h3>
        <div className="row">
          <span className="path" title={settings.folder}>
            {settings.folder}
          </span>
          <button onClick={() => run('reveal', { trash: false })}>Abrir</button>
          <button onClick={folder}>Cambiar…</button>
        </div>
        <h3>
          <Cloud />
          Sincronización
        </h3>
        <p className="sync-status">
          <i className={sync.phase} />
          {sync.message}
        </p>
        <p>
          Tus tableros se guardan en este equipo. Al vincularlo se sincronizarán todos con tu servicio de
          Cloudflare.
        </p>
        {sync.phase !== 'local' && sync.phase !== 'auth' ? (
          <div className="row">
            <span className="path">{sync.server}</span>
            <button onClick={() => run('sync')}>
              {sync.phase === 'online' ? 'Sincronizar ahora' : 'Reintentar'}
            </button>
            <button
              onClick={() =>
                void perform(async () => {
                  await call('disconnect')
                  check()
                })
              }
            >
              Desvincular
            </button>
          </div>
        ) : (
          <>
            <input
              type="url"
              aria-label="Servidor de sincronización"
              placeholder="https://nexo-sync.ejemplo.workers.dev"
              value={server}
              onChange={(e) => {
                setServer(e.target.value)
                setFingerprint('')
              }}
            />
            {fingerprint && (
              <p className="notice">
                <ShieldCheck />
                Verifica que el navegador muestre <strong>{fingerprint}</strong> antes de autorizar este
                equipo.
              </p>
            )}
            <footer>
              {sync.phase === 'auth' && (
                <button
                  onClick={() =>
                    void perform(async () => {
                      await call('disconnect')
                      setFingerprint('')
                      check()
                    })
                  }
                >
                  Desvincular
                </button>
              )}
              <button
                className={fingerprint ? '' : 'primary'}
                disabled={waiting || !server.trim()}
                onClick={() =>
                  void perform(async () => {
                    setFingerprint(await call<string>('link', { server: server.trim() }))
                  })
                }
              >
                {fingerprint ? 'Nuevo enlace' : 'Vincular por correo'}
                <ExternalLink />
              </button>
              {fingerprint && (
                <button
                  disabled={waiting}
                  className="primary"
                  onClick={() =>
                    void perform(async () => {
                      await call('confirm')
                      check()
                    })
                  }
                >
                  Confirmar vinculación
                </button>
              )}
            </footer>
          </>
        )}
        {failure && (
          <p role="alert" className="danger">
            {failure}
          </p>
        )}
      </div>
    </Dialog>
  )
}

export function Help({ close }: { close: () => void }) {
  return (
    <Dialog title="Atajos de Nexo" close={close}>
      <div className="keys">
        {Object.entries({
          'Nueva idea': 'Ctrl+N o doble clic',
          'Editar tarjeta': 'Intro',
          'Idea conectada / hermana': 'Tab / Mayús+Tab',
          'Conectar tarjetas': 'Arrastra desde el borde',
          'Casillas de tareas': 'Ctrl+Mayús+L',
          Ordenar: 'Ctrl+Mayús+O',
          'Pegar lista con sangrías': 'Ctrl+V',
          'Cortar / copiar': 'Ctrl+X / Ctrl+C',
          Duplicar: 'Ctrl+D',
          'Deshacer / rehacer': 'Ctrl+Z / Ctrl+Y',
          'Navegar / mover': 'Flechas / Alt+flechas',
          'Seleccionar varias': 'Mayús+clic o arrastrar',
          Desplazar: 'Espacio + arrastrar',
          'Acercar o alejar': 'Ctrl + rueda',
          'Ver todo / tamaño real': 'Ctrl+1 / Ctrl+0',
          'Buscar en todo': 'Ctrl+F',
          'Nuevo tablero': 'Ctrl+Mayús+N',
          'Barra lateral': 'Ctrl+Alt+S',
          'Cerrar edición u ocultar': 'Esc',
        }).map(([label, keys]) => (
          <div key={label} className="row">
            <span>{label}</span>
            <kbd>{keys}</kbd>
          </div>
        ))}
      </div>
    </Dialog>
  )
}
