# Nexo

Notas como tarjetas conectadas con flechas, para listas de ideas y sus relaciones.
Reemplaza a Notas para ese uso: se abre encima de lo que estés haciendo, en
cualquier escritorio o sobre una app a pantalla completa, sin cambiarte de pantalla,
y gasta menos memoria.

- **Núcleo en Rust** (`core/`): tableros, guardado, deshacer, búsqueda, «Ordenar» y «pegar lista».
- **Interfaz nativa en Swift/AppKit** (`macos/`): un panel flotante, el lienzo y la barra lateral.
- **Windows x64 con Tauri 2 y React** (`windows/`) comparte el núcleo Rust y el formato de Mac.
- **[Sincronización opcional con Cloudflare](docs/sincronizacion.md)** entre los equipos que vincules por correo.
- **Tus notas son archivos normales**: `~/Nexo/*.canvas`, en formato [JSON Canvas](https://jsoncanvas.org),
  que también abre Obsidian.

## Pasar una nota entre equipos

1. En los dos equipos, abre **Ajustes → Sincronización → Vincular por correo**. Usa el mismo
   servidor, comprueba el identificador y confirma la vinculación en cada app.
2. Pega texto en el lienzo o crea una tarjeta. Si estás editando, termina con Esc.
3. En el segundo equipo, selecciona la tarjeta con un clic y usa **Ctrl+X** en Windows
   o **⌘X** en Mac. Pega el texto en cualquier aplicación. Nexo sincroniza la retirada de
   la tarjeta. Para conservarla, usa Ctrl+C o ⌘C.

Cada equipo conserva su propio portapapeles. Sin vincular, Nexo funciona en local.

## Windows

Desde una distribución preparada, ejecuta el instalador x64 o descomprime el ZIP
completo y abre `nexo.exe`. Mantén `WebView2Loader.dll` junto al ejecutable si está incluida.
El botón de cierre oculta el panel. El menú del icono de la bandeja permite salir de Nexo.

| Acción | Atajo de Windows |
| --- | --- |
| Mostrar u ocultar el panel desde cualquier app | Ctrl+Alt+N, configurable en Ajustes |
| Esquina activa | 1,5 s en la esquina inferior derecha por defecto. Retira el puntero para cancelar |
| Crear, editar y terminar | Ctrl+N, Intro y Esc |
| Crear una idea conectada o hermana | Tab y Mayús+Tab |
| Cortar, copiar o pegar una lista | Ctrl+X, Ctrl+C y Ctrl+V |
| Casillas y orden automático | Ctrl+Mayús+L y Ctrl+Mayús+O |
| Deshacer y rehacer | Ctrl+Z y Ctrl+Y |
| Buscar, crear tablero y cambiar la barra lateral | Ctrl+F, Ctrl+Mayús+N y Ctrl+Alt+S |
| Zoom y encuadre | Ctrl+rueda, Ctrl+0 y Ctrl+1 |
| Ajustes y todos los atajos | Ctrl+, y F1 |

Para compilar, instala [los requisitos de Tauri en Windows](https://v2.tauri.app/start/prerequisites/),
Rust estable x64 y Node.js 22.12 o posterior. Desde la raíz, en PowerShell,
establece opcionalmente `NEXO_SYNC_URL` para precargar el servidor en Ajustes.

```powershell
./scripts/build-windows.ps1
```

El script instala las dependencias fijadas en el archivo de bloqueo de npm, ejecuta
las pruebas de React y deja el instalador NSIS y el ZIP en `build/releases/`. Para
desarrollo, desde `windows/` usa `npm ci` y `npm run tauri dev`.

## Compilar e instalar en Mac

Requisitos: macOS 14 o posterior, Rust (`cargo`) y las Command Line Tools de Apple
(`xcode-select --install`). No hace falta Xcode.

```bash
./scripts/build.sh      # crea build/Nexo.app
./scripts/install.sh    # la copia a ~/Applications y la abre
```

Después de cambiar el código, vuelve a correr `./scripts/build.sh` antes de `install.sh`.
Si recibiste el ZIP de fuentes para Mac, descomprímelo y abre `Instalar Nexo.command`
para ejecutar los dos pasos con el servidor preconfigurado. También puedes ejecutar
`bash "Instalar Nexo.command"` en Terminal dentro de la carpeta descomprimida.

Después de compilar, puedes comprobar el núcleo, el lienzo, la edición de texto,
las tareas en segundo plano y los gestos de la esquina.

```bash
cargo test -p nexo-core
swift test --package-path macos
```

Si las Command Line Tools de Apple no encuentran `TestingMacros`, indica la
carpeta de macros de la instalación activa de Swift al repetir la prueba.

```bash
plugins="$(dirname "$(xcrun --find swiftc)")/../lib/swift/host/plugins/testing"
swift test --package-path macos -Xswiftc -plugin-path -Xswiftc "$plugins"
```

## Abrir Nexo en Mac

- **⌃⌥N** desde cualquier app (se cambia en Ajustes).
- **Esquina activa**. Mantén el puntero 1,5 segundos en la esquina elegida en Ajustes
  (abajo a la derecha por defecto). Una miniatura indica el progreso. Retira el puntero
  para cancelar. Para ocultar el panel, sal de la esquina y vuelve unos 150 ms.
- **Icono en la barra de menús**: un clic muestra u oculta el panel; con clic derecho tienes Ajustes y Salir.
- **Esc** (sin nada seleccionado) o el mismo atajo lo ocultan.
- La ventana tiene los tres botones de siempre: cerrar (oculta el panel), minimizar
  (⌘M; vuelve con el atajo o desde el Dock) y ampliar (llena la pantalla y, con otro
  clic, vuelve a su tamaño).

Nexo no aparece en el Dock: así puede abrirse sobre una app a pantalla completa sin
cambiarte de escritorio. Al usar el panel (clic o dos dedos encima) pasa a ser la app
de delante, porque macOS solo manda el pellizco del trackpad a esa app. Si alguna vez
el pellizco deja de responder, sal de Nexo (clic derecho en el icono › Salir) y ábrelo de nuevo.

Para que la esquina no choque con la de macOS, quita «Nota rápida» en
Ajustes del Sistema › Escritorio y Dock › Esquinas activas.

El atajo y la esquina solo funcionan mientras Nexo está abierto. Para tenerlo siempre
listo, marca «Abrir Nexo al iniciar sesión» en Ajustes (clic derecho en el icono).

## Atajos de Mac

| Acción | Cómo |
| --- | --- |
| Nueva idea | Doble clic en un espacio vacío, ⌘N o escribir directamente |
| Editar | ↩ o doble clic sobre la tarjeta; Esc termina |
| Idea conectada / hermana | Tab / ⇧Tab |
| Unir dos tarjetas | Arrastra uno de los puntos del borde hasta otra tarjeta; si lo sueltas en vacío, crea una idea conectada |
| Flecha | Doble clic: etiqueta. Clic derecho: invertir, puntas, color. ⌫ la borra |
| Pegar lista | ⌘V con texto copiado de Notas u otra app: cada línea es una tarjeta y la sangría se vuelve flecha |
| Ordenar | Botón «Ordenar» o ⇧⌘O (se deshace con ⌘Z) |
| Casillas | ⇧⌘L, como en Notas: en la línea donde escribes, en las tarjetas elegidas o en una idea nueva (otra vez ⇧⌘L las quita). También vale escribir `- [ ] tarea`. ↩ crea la siguiente y ↩ en una vacía termina la lista. Se marca con un clic |
| Formato | `# Título`, `- viñeta`, `**negrita**` |
| Color, duplicar, traer al frente | Clic derecho en la tarjeta; ⌘D duplica |
| Moverse | Flechas entre tarjetas; ⌥ + flechas mueve la tarjeta |
| Zoom | Pellizco en cualquier parte del panel, también si vienes de otra app; ⌘ + rueda; ⌘+ / ⌘-; ⌘1 ver todo; ⌘0 tamaño real; Espacio + arrastrar desplaza |
| Buscar en todo | ⌘F (no distingue acentos ni mayúsculas: «accion» encuentra «Acción») |
| Tableros | Barra lateral (⌃⌘S): + nuevo, doble clic renombra, clic derecho mueve a la papelera |

El menú ⋯ del panel tiene la lista completa de atajos.

## Dónde se guardan las notas

- Cada tablero es `~/Nexo/<título>.canvas`; la carpeta se cambia en Ajustes.
- El guardado automático empieza en segundo plano medio segundo después del último
  cambio o al ocultar el panel. Al salir o cambiar de carpeta se espera al guardado
  de la última edición.
- Lo que eliminas va a `~/Nexo/.papelera/`.
- Si editas un tablero en otra app (Obsidian) mientras Nexo tiene cambios sin guardar,
  tu versión se guarda aparte como «Título (conflicto fecha).canvas» y Nexo te avisa.

## Consumo de memoria y CPU en Mac

Medición local del 17 de diciembre de 2026 con la app instalada en macOS 27 y
Apple Silicon, antes de corregir la acumulación de puertos de la esquina activa.
Cada fila resume 25 segundos con el panel en el mismo estado.
La memoria es la huella física del proceso (`phys_footprint`, MB decimales).
La CPU corresponde al tiempo de usuario y de sistema respecto a un núcleo.

| Estado | Memoria media | CPU media | Movimientos del ratón |
| --- | ---: | ---: | ---: |
| Panel abierto | 43,38 MB | 0,293 % | 719 |
| Panel oculto tras liberar la ventana | 30,24 MB | 0,015 % | 0 |

La ventana dejó de aparecer en la lista de ventanas del proceso un segundo después
de ocultarla. La huella bajó a 27,87 MB al prolongar la observación. El consumo
depende del tablero, la actividad del puntero y las cachés de macOS.

<details>
<summary>Mediciones anteriores al cambio de la esquina activa</summary>

Mediciones históricas con `footprint` en macOS 27 y Apple Silicon.

| | Memoria |
| --- | --- |
| Nexo con el panel abierto | ~23 MB |
| Nexo con un tablero de 300 tarjetas a la vista | ~44 MB |
| Nexo oculto más de 10 minutos | ~17 MB |
| Notas recién abierta, en segundo plano | ~56–63 MB |

</details>

Al ocultar el panel, Nexo guarda los cambios y detiene las animaciones. Después de
un segundo libera la ventana, la caché de búsqueda y los tableros consultados sin
cambios ni historial. Al volver conserva la posición, el zoom, la selección, la búsqueda
y el historial de deshacer del tablero. Con el puntero quieto, la esquina espera
el primer movimiento sin mantener un temporizador activo. Mientras el puntero se
mueve, lo comprueba cada 160 ms en segundo plano y acelera al entrar en la esquina.
El detector se suspende al apagar las pantallas o desactivarlo en Ajustes.

### Tableros grandes

El historial conserva hasta 300 pasos por tablero. Al borrar o traer al frente,
Nexo guarda las posiciones de los elementos afectados. Al mover y ordenar,
guarda las coordenadas.
Los historiales de deshacer y rehacer comparten un presupuesto estimado de 32 MiB.
Al superarlo se descartan pasos antiguos de deshacer o los más lejanos de rehacer.
Se conserva al menos un paso, incluso si él solo supera el presupuesto. Los cambios
pendientes de guardar se conservan aunque se recorte el historial.

Con 256 tarjetas y flechas en total, el lienzo empieza a usar una cuadrícula para
localizar los elementos visibles y los que están bajo el puntero. Al arrastrar se
reutilizan las medidas del texto. El editor aplica el formato a las líneas afectadas.
La búsqueda espera 100 ms al escribir, descarta las consultas anteriores e incluye
los cambios pendientes. Al reconstruir el panel vuelve a buscar sin esa espera.

### Puertos de la esquina activa

En macOS 27.2.1, retirar el monitor global del ratón dejaba una referencia a un
puerto Mach cerrado por cada pausa del puntero. Ahora Nexo reutiliza los monitores
local y global mientras la esquina está habilitada. Al quedar el puntero quieto,
solo se detiene el temporizador.

En una prueba aislada con los monitores de AppKit y 8.500 ciclos simulados de
movimiento y pausa, la versión anterior acumuló 8.500 referencias y su huella
creció 6,78 MB. Con el cambio, el proceso empezó y terminó con 128 puertos y
la huella pasó de 5,72 a 5,74 MB. La prueba excluye la ventana y los tableros.

### Prueba de rendimiento del núcleo

La prueba usa una carpeta temporal con 2.000 tarjetas y 1.800 flechas. Mide las
operaciones del núcleo Rust, sin incluir el dibujo de AppKit ni las notas personales.

```bash
cargo build --release -p nexo-core --example rendimiento
/usr/bin/time -l target/release/examples/rendimiento
```

Medianas de tres ejecuciones en la misma Mac con Apple Silicon. Los tiempos son
por operación. El pico de memoria del proceso incluye el historial de 281 altas
de tarjetas al final de cada ejecución.

| Medida | Versión `840e8c2` | Con los cambios |
| --- | ---: | ---: |
| Editar el texto de una tarjeta | 543 µs | 3,5 µs |
| Mover una tarjeta | 633 µs | 78 µs |
| Ajustar una altura | 609 µs | 66 µs |
| Deshacer y rehacer | 979 µs | 7,3 µs |
| Buscar con límite de 80 resultados | 2.031 µs | 31 µs |
| Buscar sin coincidencias | 556 µs | 197 µs |
| Añadir una tarjeta | 684 µs | 42 µs |
| Pico de memoria del proceso de prueba | 64,9 MB | 8,1 MB |

## Estructura

```
core/            núcleo Rust (nexo-core): canvas, store, board, layout, paste, search, sync
uniffi-bindgen/  genera los enlaces Swift del núcleo
macos/           app AppKit (Swift Package): panel, lienzo, barra lateral, ajustes
windows/         interfaz React, TypeScript y aplicación Tauri con integración Win32
cloudflare/      Worker, Durable Object con SQLite y pruebas de integración
scripts/         compilación y empaquetado de Windows y macOS
```

## Pendiente

Importar desde Notas, sincronizar con iCloud o el iPhone, imágenes y adjuntos,
grupos o marcos, enlaces entre tableros y exportar a PNG o PDF.
