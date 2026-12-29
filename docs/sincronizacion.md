# Sincronizar Nexo entre Mac y Windows

La sincronización es opcional y se activa por equipo y por carpeta. Para usar el servicio ya
configurado, basta con instalar Nexo en ambos equipos. Los pasos de administración de Cloudflare
solo hacen falta para publicar o mantener un servicio propio.

## Vincular los equipos

1. Empieza por la Mac si ahí tienes tus tableros. En **Ajustes** comprueba la carpeta de notas.
   Nexo incluirá todos sus archivos `.canvas` actuales y futuros. Usa una carpeta de Nexo
   independiente en cada equipo.
2. En **Sincronización**, verifica la dirección del servidor y pulsa **Vincular por correo**.
   La dirección debe ser el origen HTTPS del Worker, sin `/login` ni `/sync`.
3. Usa la dirección de correo autorizada en Cloudflare Access. Escribe el código solo en el
   navegador. Si ya tienes una sesión válida, Access puede reutilizarla.
4. Compara los ocho caracteres que aparecen en el navegador con los de Nexo. Si coinciden,
   pulsa **Autorizar equipo** en el navegador y luego **Confirmar vinculación** en la app.
   No autorices enlaces que recibas de otra persona.
5. Espera a ver **Sincronizado** y repite los pasos en Windows. El icono de nube abre los ajustes.

La primera vez se crea `.respaldo-inicial/` con los archivos que había en la carpeta antes de
descargar cambios. Si dos tableros tienen el mismo nombre y contenido se conserva uno. Si
difieren se conservan ambos con nombres distintos. La Bandeja inicial vacía puede adoptar las
notas de la otra instalación.

## Comprobar el paso de texto

En un tablero de prueba, crea una tarjeta con «Prueba de Nexo» y termina la edición con Esc.
Espera a verla en el segundo equipo. Selecciónala con un clic y pulsa **Ctrl+X** en Windows o
**⌘X** en Mac. Pega en un editor de texto del mismo equipo. Cuando se sincronice, la tarjeta
desaparecerá en ambos. Repite en sentido contrario. Si solo quieres copiar, usa **Ctrl+C** o **⌘C**.

- Dentro del editor de una tarjeta, cortar actúa sobre el texto seleccionado.
- Un corte de tarjeta comprueba la escritura al portapapeles y que el texto siga siendo el
  mismo antes de eliminarlo. Si falla alguna comprobación conserva la tarjeta.
- Al pegar sobre el lienzo, cada línea se convierte en una tarjeta y la sangría crea conexiones.
  Para conservar saltos de línea dentro de una sola tarjeta, pega mientras la editas.
- Copiar, seleccionar, hacer zoom o desplazar la vista son acciones locales. Las aplicaciones
  no observan ni intercambian el portapapeles del sistema.
- Nexo envía el tablero modificado tras guardar. Agrupa la escritura al hacer una pausa y
  transmite el movimiento al soltar la tarjeta. No se transmiten las posiciones intermedias.
- Se sincronizan los documentos JSON Canvas y sus referencias. Los archivos externos enlazados
  y las preferencias de interfaz se quedan en cada equipo.

## Sin conexión y recuperación

Puedes seguir editando sin red o con la sesión vencida. Conserva la carpeta completa,
incluido `.nexo-sync.json`. Este índice contiene identificadores, revisiones y copias de los
documentos confirmados. Nexo vuelve a comparar los archivos con el índice al reconectar.
Usa **Reintentar** o **Sincronizar ahora** si quieres comprobar la conexión en el momento.
Si Access solicita renovar el acceso, vuelve a vincular el equipo.

| Situación | Qué hacer |
| --- | --- |
| Cambios en tarjetas o flechas distintas | Se combinan automáticamente al reconectar. |
| Ediciones incompatibles | Abre el tablero «Conflicto …» y copia las tarjetas que quieras recuperar. |
| Corte simultáneo a una edición | El corte se respeta y la edición se conserva en una copia de conflicto. |
| Tablero enviado a la papelera | Tras la sincronización busca el archivo en `.papelera/`. Copia el archivo a la carpeta principal con un nombre libre para restaurarlo como tablero nuevo. |
| Falta un archivo | Revisa `.respaldo-inicial/` y la papelera. Para que un cambio de nombre o una eliminación se replique, hazlo desde Nexo. |
| Cambios remotos en espera | Termina la edición o el arrastre. Los cambios pendientes se procesarán al guardar. |
| Archivo dañado o superior a 7,5 MB por mensaje | Corrige el archivo o divide el tablero. El resto de las subidas puede continuar. |

**Desvincular** detiene la sincronización local y elimina la credencial de esa carpeta del
almacén del sistema. Los archivos y el índice se conservan. Los cambios hechos mientras
está desvinculada se pueden enviar al volver a vincularla. Para cambiar de servidor,
crea otra carpeta e importa solo los archivos `.canvas` que quieras llevar.

## Privacidad y funcionamiento

La clave aleatoria del dispositivo se genera en Rust y se guarda en el Administrador de
credenciales de Windows o en el Llavero de macOS al validar la vinculación. Solo su
huella se incluye en el enlace del navegador. La conexión nativa usa WSS y la autorización
caduca con la sesión que Access certificó al vincular el equipo. Al desvincular se elimina
la copia local de la clave. Cualquier copia previa de esa clave caduca con la autorización.

El Worker valida la firma, el emisor, la audiencia, el vencimiento y el correo del JWT de
Access. Un Durable Object con SQLite guarda la última versión de cada tablero y un registro
de las eliminaciones. Cuando el servidor confirma una revisión, avisa a los demás equipos por
WebSocket. Si un cliente envía una revisión antigua, debe descargar los cambios y combinarlos
antes de reintentar. El servidor puede leer el contenido de los tableros. No hay cifrado de
extremo a extremo ni historial completo en la nube.

La app consulta su estado local para actualizar la interfaz. La conexión usa
[hibernación de WebSockets](https://developers.cloudflare.com/durable-objects/best-practices/websockets/).
No hay una consulta periódica a Cloudflare. Las conexiones, mensajes y el almacenamiento
cuentan según las [tarifas vigentes de Durable Objects](https://developers.cloudflare.com/durable-objects/platform/pricing/).
El límite de 7,5 MB por mensaje deja margen respecto al
[límite de fila de SQLite](https://developers.cloudflare.com/durable-objects/platform/limits/).

## Mantener otro servicio de Cloudflare

1. En `cloudflare/`, ejecuta `npm ci` y `npm run integration` con Rust estable disponible.
   La prueba levanta un Worker local con Miniflare, usa identidades de prueba y conecta dos
   clientes Rust a través de WebSockets. No accede a las notas ni al correo real.
2. Inicia sesión con `cf login`, revisa la cuenta, el plan y las cuotas en el panel. Comprueba
   que el nombre del Worker en `cloudflare.config.ts` es el deseado. Si cambias el nombre,
   actualiza también el enlace de `BOARDS` y la configuración local de Wrangler.
3. Usa `cf deploy --dry-run` y luego `npm run deploy`. Se utiliza `cloudflare.config.ts` para el
   despliegue con `cf` y `wrangler.jsonc` para las pruebas locales. Sin los tres secretos el
   servicio responde 503. Conserva la clase SQLite `Workspace` para mantener sus datos al actualizar.
4. En Zero Trust configura una aplicación de Access de tipo *Self-hosted* para **solo**
   `<host-del-worker>/login`. Selecciona [One-time PIN](https://developers.cloudflare.com/cloudflare-one/integrations/identity-providers/one-time-pin/)
   y una política de acceso que solo permita el correo del propietario. Comprueba el efecto
   sobre otras aplicaciones si vas a añadir un proveedor global de identidad.
5. Configura como secretos del Worker `ACCESS_TEAM` (solo el subdominio del equipo),
   `ACCESS_AUD` (la audiencia de esa aplicación) y `ALLOWED_EMAIL` (el mismo correo).
   Consulta la [validación de tokens de Access](https://developers.cloudflare.com/cloudflare-one/access-controls/applications/http-apps/authorization-cookie/validating-json/).
   No los incluyas en el código ni en la configuración del cliente.
6. Comprueba que `/` muestra las instrucciones, `/login` redirige a Access y `/sync` sin
   credencial devuelve 403. La ruta nativa `/sync` exige una clave de dispositivo autorizada.
   Para preparar las apps puedes definir `NEXO_SYNC_URL` con el origen HTTPS público y ejecutar
   `scripts/build-windows.ps1`, `scripts/package-mac.ps1` o `scripts/build.sh` según el equipo.
