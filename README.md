# Nexo

Notas como tarjetas conectadas con flechas, para listas de ideas y sus relaciones.
Reemplaza a Notas para ese uso: se abre encima de lo que estés haciendo, en
cualquier escritorio o sobre una app a pantalla completa, sin cambiarte de pantalla,
y gasta menos memoria.

- **Núcleo en Rust** (`core/`): tableros, guardado, deshacer, búsqueda, «Ordenar» y «pegar lista».
- **Interfaz nativa en Swift/AppKit** (`macos/`): un panel flotante, el lienzo y la barra lateral.
- **Tus notas son archivos normales**: `~/Nexo/*.canvas`, en formato [JSON Canvas](https://jsoncanvas.org),
  que también abre Obsidian.

## Compilar e instalar

Requisitos: macOS 14 o posterior, Rust (`cargo`) y las Command Line Tools de Apple
(`xcode-select --install`). No hace falta Xcode.

```bash
./scripts/build.sh      # crea build/Nexo.app
./scripts/install.sh    # la copia a ~/Applications y la abre
```

Después de cambiar el código, vuelve a correr `./scripts/build.sh` antes de `install.sh`.

Pruebas del núcleo:

```bash
cargo test -p nexo-core
```

## Abrir Nexo

- **⌃⌥N** desde cualquier app (se cambia en Ajustes).
- **Esquina de abajo a la derecha**: deja el ratón ahí un instante. La esquina se elige en Ajustes.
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

## Uso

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
- Se guarda solo, medio segundo después de cada cambio, al ocultar el panel y al salir.
- Lo que eliminas va a `~/Nexo/.papelera/`.
- Si editas un tablero en otra app (Obsidian) mientras Nexo tiene cambios sin guardar,
  tu versión se guarda aparte como «Título (conflicto fecha).canvas» y Nexo te avisa.

## Memoria

Medido con `footprint` en esta Mac (macOS 27, Apple Silicon):

| | Memoria |
| --- | --- |
| Nexo con el panel abierto | ~23 MB |
| Nexo con un tablero de 300 tarjetas a la vista | ~44 MB |
| Nexo oculto más de 10 minutos | ~17 MB |
| Notas recién abierta, en segundo plano | ~56–63 MB |

Tras 10 minutos oculto, Nexo libera la ventana, la caché de búsqueda y los tableros
consultados sin cambios ni historial. Al volver a abrirlo, reconstruye el panel.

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
core/            núcleo Rust (nexo-core): canvas, store, board, layout, paste, search
uniffi-bindgen/  genera los enlaces Swift del núcleo
macos/           app AppKit (Swift Package): panel, lienzo, barra lateral, ajustes
scripts/         build.sh, install.sh, make-icon.swift
```

## Pendiente

Importar desde Notas, sincronizar con iCloud o el iPhone, imágenes y adjuntos,
grupos o marcos, enlaces entre tableros y exportar a PNG o PDF.
