# Arquitectura de USSync Desktop (PC)

USSync Desktop es el cliente principal para **Linux y Windows**, construido en **Rust + Tauri + React**, diseñado para convivir con la app Android mediante una biblioteca compartida (por ejemplo, sincronizada con Syncthing).

## Principios de diseño

1. **PC principal, móvil de respaldo:** el PC centraliza la edición de estructura de carpetas, el escaneo y las descargas habituales; Android conserva la capacidad de descargar manualmente cuando el PC está apagado.
2. **Sin duplicados al reorganizar:** la reconciliación de archivos locales busca coincidencias por ruta esperada, nombre, tamaño y hash SHA-256 (`ussync-core::reconcile`). Si mueves o renombras carpetas en el PC, la app repara los enlaces sin volver a descargar el documento.
3. **Estado compartido sin conflictos de escritura:** ningún dispositivo escribe sobre el mismo archivo de metadatos que otro. Cada dispositivo escribe su propio *shard* dentro de `.ussync/` y lee el conjunto combinado.

## Estructura del workspace Rust

- **`crates/ussync-core`**: lógica pura compartida:
  - `layout.rs`: plantillas de estructura de carpetas (`{asignatura}`, `{curso}`, `{ruta}`, `{extension}`, `{origen}`), `ignore_segments` (para aplanar carpetas como `Tema *`) y `max_depth`.
  - `reconcile.rs`: reconciliación entre documentos remotos e índice local (detección de archivos movidos, modificados localmente o pendientes).
  - `manifest.rs`: lectura y escritura atómica de *shards* en `.ussync/`.
  - `rules.rs`, `publish.rs`, `index.rs`, `hash.rs`, `names.rs`, `model.rs`.
- **`crates/ussync-net`**: clientes HTTP para **Enseñanza Virtual (Blackboard)** y **SEVIUS**, además de gestión de cookies de sesión.
- **`crates/ussync-app`**: base de datos SQLite local (`store.rs`) y orquestación de escaneo, descarga, simulación y aplicación de reorganizaciones (`sync.rs`).
- **`desktop/src-tauri`**: backend Tauri (`commands.rs`, `state.rs`, `dto.rs`, `login.rs` con captura de cookies vía Chromium).
- **`desktop/src`**: interfaz React (`App.tsx`, `api.ts`, `styles.css`) con árbol de biblioteca, pestaña de descargas y editor de layout con vista previa en vivo.

## Estado compartido en `.ussync/`

Dentro de la carpeta de la biblioteca seleccionada se crea el directorio oculto `.ussync/accounts/<account_id>/` con subdirectorios por tipo de dato:

- `config/`: configuración de la cuenta, plantilla de layout, *overrides* por asignatura y reglas (un *shard* por dispositivo).
- `catalog/`: instantáneas del catálogo remoto descubiertas en cada escaneo.
- `devices/`: presencia y metadatos de cada dispositivo.
- `claims/`: reservas activas de descarga para evitar trabajo duplicado.
- `journal/`: registro de operaciones.

De este modo, Syncthing puede sincronizar la biblioteca completa (incluyendo `.ussync/`) sin generar conflictos de escritura entre el PC y el teléfono.
