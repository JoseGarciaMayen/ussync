# USSync

[![Checks](https://github.com/JoseGarciaMayen/ussync/actions/workflows/checks.yml/badge.svg)](https://github.com/JoseGarciaMayen/ussync/actions/workflows/checks.yml)
[![Release](https://img.shields.io/github/v/release/JoseGarciaMayen/ussync?label=Descargar%20APK&logo=android)](https://github.com/JoseGarciaMayen/ussync/releases/latest)

USSync es una aplicación para sincronizar de forma autónoma los materiales universitarios de la Universidad de Sevilla (Enseñanza Virtual / Blackboard Learn y SEVIUS).

El teléfono consulta los portales de la universidad en segundo plano, detecta novedades o actualizaciones de apuntes, aplica tus reglas de descarga y guarda los documentos organizados en la carpeta que elijas (por ejemplo, para replicarla en tu PC o tablet con Syncthing).

Además incluye una **app de escritorio para Linux y Windows** que actúa como descargador principal y centro de configuración cómodo: árbol de biblioteca, editor de estructura de carpetas y reorganización con simulación previa.

*Read this in English: [English README](README_EN.md)*

```mermaid
flowchart TD
  EV["Enseñanza Virtual (Blackboard)"] --> PC["USSync PC (principal)"]
  SE["SEVIUS (Docencia)"] --> PC
  PC --> L["Biblioteca local"]
  L -.-> S["Syncthing (Opcional)"]
  S -.-> PH["USSync Android (respaldo)"]
  PH --> EV
  PH --> SE
  PH --> LPH["Biblioteca del teléfono"]
  PC <--> M[".ussync (configuración y catálogo)"]
  PH <--> M
```

---

## Características principales

- **Autenticación segura:** Inicio de sesión mediante WebView oficial de la US (SSO y MFA). USSync nunca solicita ni almacena tus credenciales o contraseña; la sesión se gestiona con cookies locales protegidas en el dispositivo.
- **Soporte de publicación condicional:** Detección de reglas de publicación adaptativa (*Adaptive Release*) en Blackboard. Si un archivo aún no está abierto (por ejemplo, zips de problemas con fecha futura), la app muestra la fecha y hora exacta en la que estará disponible sin dar errores 404.
- **Gestión inteligente de novedades:** Detección de archivos nuevos, modificados y eliminados. Los archivos desaparecidos de la plataforma docente nunca se borran de tu almacenamiento local.
- **Reglas personalizables y filtros:**
  - Descarga automática, preguntar o ignorar por asignatura, carpeta, extensión o tamaño máximo en MB.
  - Bloqueo de extensiones específicas (vídeos pesados, audios, etc.) para ahorrar espacio y datos móviles.
- **Organización personalizable:** elige la estructura de carpetas de la biblioteca con una plantilla (`{asignatura}`, `{curso}`, `{ruta}`, `{extension}`, `{origen}`) o con los presets incluidos. Las descargas nuevas respetan esa estructura.
- **Sin duplicados al reorganizar:** si mueves o renombras carpetas en el PC y Syncthing las replica en el teléfono, USSync reconoce los archivos por ruta, nombre, tamaño y hash, actualiza su ubicación interna y sigue actualizando el archivo donde lo dejaste. No vuelve a descargarlo en la ruta antigua.
- **Protección de apuntes anotados:** Si editas o anotas un PDF localmente, su hash cambia; si el profesor publica una versión nueva del documento, USSync no sobrescribe tus notas, sino que descarga la revisión en una carpeta `Versiones/` junto al archivo, conservando tus apuntes.
- **Sincronización en segundo plano:** Integración con Android WorkManager con opciones de frecuencia, ahorro de batería, restricción de solo Wi-Fi y pausa en horario nocturno.
- **Actualizaciones automáticas:** El instalador integrado comprueba GitHub Releases, descarga las nuevas versiones con barra de progreso y solicita la actualización directamente en tu dispositivo sin necesidad de entrar a navegadores o descargar manualmente.

---

## Descarga e Instalación

1. Descarga la última versión de **[USSync.apk](https://github.com/JoseGarciaMayen/ussync/releases/latest)** desde GitHub Releases.
2. Ábrela en tu teléfono Android y autoriza la instalación desde tu gestor de archivos o navegador.
3. Concede el permiso para buscar e instalar actualizaciones si la app te lo solicita. Las futuras versiones se notificarán y actualizarán directamente desde la propia app.

---

## Replicación con PC o Tablet (Opcional)

Si utilizas Syncthing u otro sistema de sincronización entre dispositivos:
1. En USSync, selecciona la carpeta de tu biblioteca (por ejemplo en tu almacenamiento interno o tarjeta SD) mediante el selector de carpetas de Android (SAF).
2. Configura Syncthing para compartir exclusivamente esa carpeta con tu PC o tablet.
3. No compartas la base de datos interna ni la caché de la aplicación; todos los datos de sesión y configuración permanecen protegidos en el almacenamiento privado de USSync.

---

## App de escritorio (PC)

La app de escritorio está pensada para **Linux y Windows** y sigue el modelo *PC principal, móvil de respaldo*:

- **PC principal:** inicia sesión, escanea, descarga y organiza. Es donde resulta cómodo editar la estructura de carpetas.
- **Móvil de respaldo:** conserva la app Android para descargar manualmente cuando el PC está apagado.
- **Estado compartido:** ambos leen y escriben su propio shard dentro de `.ussync/`, una carpeta oculta en la biblioteca. Con Syncthing (o copia manual) se mantienen sincronizados sin conflictos de escritura.
- **Sin duplicados:** si mueves archivos en el PC, Syncthing los propaga y la app repara los enlaces por nombre, tamaño y hash. No se vuelve a descargar nada.

### Uso

1. Abre la app y elige la carpeta de la biblioteca en **Ajustes**.
2. Pulsa **Iniciar sesión**: se abre un Chromium real donde completas el SSO y el MFA de la US. La app captura solo las cookies de sesión, nunca la contraseña.
3. Pulsa **Escanear** para descubrir asignaturas y documentos.
4. Revisa la pestaña **Descargas** y pulsa **Descargar todo**.
5. Ajusta la estructura de carpetas con los presets o una plantilla propia. La vista previa muestra las rutas resultantes antes de guardar.
6. **Simular reorganización** calcula los movimientos; **Aplicar reorganización** los ejecuta verificando el hash y sin tocar los archivos que hayas modificado.

### Compilación de la app de escritorio

Requisitos: Rust 1.85+, Node 20+, y en Linux las dependencias de Tauri (`libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `patchelf`).

```bash
# Núcleo y pruebas (sin interfaz)
cargo test -p ussync-core -p ussync-net -p ussync-app

# Interfaz
cd desktop
npm install
npm run build

# App de escritorio en desarrollo
npm run tauri dev

# Paquete
npm run tauri build
```

La arquitectura y el estado compartido se describen en [`docs/DESKTOP_ARCHITECTURE.md`](docs/DESKTOP_ARCHITECTURE.md).

---

## Compilación para desarrolladores

El proyecto es una aplicación nativa para Android desarrollada en Kotlin y Jetpack Compose.

### Requisitos:
- JDK 17 (`JAVA_HOME`, o una instalación estándar que el script detecte).
- Android SDK 35 con `platform-tools`.
- Android Studio es opcional: también sirven los command-line tools.

`local.properties` es específico de cada máquina y está ignorado por git. Lo genera
Android Studio o `android-install.sh` con la ruta de tu SDK; no lo subas al
repositorio. Para indicar el SDK manualmente:

```bash
export ANDROID_HOME="$HOME/Android/Sdk"   # o ANDROID_SDK_ROOT
```

`android-install.sh` busca el SDK en `ANDROID_SDK_ROOT`, `ANDROID_HOME`,
`local.properties`, `~/Android/Sdk`, `~/Library/Android/sdk`, `/usr/lib/android-sdk`
y en `Android/Sdk` dentro del propio repositorio.

### Comandos útiles:

- **Ejecutar pruebas unitarias:**
  ```bash
  ./gradlew testDebugUnitTest
  ```
- **Compilar APK de depuración:**
  ```bash
  ./gradlew assembleDebug
  ```
- **Compilar APK de lanzamiento (Release):**
  ```bash
  ./gradlew assembleRelease
  ```
  La firma de release requiere las variables `USSYNC_RELEASE_STORE_FILE`,
  `USSYNC_RELEASE_STORE_PASSWORD`, `USSYNC_RELEASE_KEY_ALIAS` y
  `USSYNC_RELEASE_KEY_PASSWORD`. La clave no se guarda en el repositorio.
  El workflow de GitHub Actions también requiere los secretos
  `USSYNC_RELEASE_KEYSTORE_BASE64`, `USSYNC_RELEASE_STORE_PASSWORD`,
  `USSYNC_RELEASE_KEY_ALIAS` y `USSYNC_RELEASE_KEY_PASSWORD`.
- **Instalar en un dispositivo conectado por ADB:**
  ```bash
  ./android-install.sh
  ```

---

## Aviso legal

USSync es un desarrollo libre e independiente, sin vinculación institucional ni respaldo oficial por parte de la Universidad de Sevilla. El código fuente no almacena material docente, credenciales ni información privada.
