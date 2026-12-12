# Contrato entre la app (Tauri) y el motor

Fase 2. La interfaz (TypeScript) es dueña del documento que se edita; el motor (Rust) no
guarda estado del documento: recibe el documento completo y devuelve resultados. La única
excepción es la conexión con la máquina, que vive en Rust.

Los tipos se definen en Rust (crate `tlaku-doc`) con `serde` y se exportan a TypeScript con
`ts-rs` en `apps/desktop/src/bindings/` (`cargo test -p tlaku-doc` los regenera; la ruta sale de
`.cargo/config.toml`). Este archivo describe la forma; el código manda.
JSON con `snake_case`, unidades en mm, mm/min y %, origen abajo a la izquierda, Y hacia arriba.

Este contrato se partió por área (antes era un solo archivo de 55 KB). Busca el comando en la tabla de abajo y abre solo el archivo del área. Los tipos exactos están en `crates/tlaku-doc` y en `apps/desktop/src/bindings/` (generado).

## Índice

| Archivo | Contenido | Comandos con tabla |
|---|---|---:|
| [documento.md](documento.md) | El documento, los objetos, las capas, el perfil de dispositivo y las opciones de trabajo. | 0 |
| [conexion-y-trabajo.md](conexion-y-trabajo.md) | Comandos de importar, calcular, exportar y enviar el trabajo; conexión con la máquina; eventos `machine://*`; imágenes. | 19 |
| [edicion.md](edicion.md) | Curvas, grupos, texto, vectorizado, operaciones de geometría y de formas y arte, dibujo a mano (`freehand_fit`) y reconocer formas (`recognize_shape`), generadores de piezas (`list_generators`, `generate_part`) y uniones en la arista de un objeto (`apply_edge_joint`); incluye los primeros comandos de cámara de la fase 3 (`detect_board`, `calibrate_lens`, marcas). | 25 |
| [taller.md](taller.md) | Campos nuevos de capas y perfiles (puentes, Z, rotativo, dialectos G-code) de las fases de taller. | 0 |
| [materiales.md](materiales.md) | Comandos y contrato de la biblioteca de materiales, la prueba de material y el catálogo de la comunidad. | 8 |
| [maquinas.md](maquinas.md) | Comandos de máquinas de la fase 4, oleada C (`device_defaults`, `probe_port`, `simulate_fault`) y `probe_touch` (ola 6E). | 11 |
| [preferencias.md](preferencias.md) | Preferencias, paquetes `.tlakuprefs` y `.tlakubundle`, respaldo a carpeta, autoguardado, historial de trabajos, plantillas y ventanas. | 35 |
| [red.md](red.md) | GRBL por TCP y WebSocket. | 0 |
| [ruida.md](ruida.md) | Controladoras Ruida por UDP. | 0 |
| [k40.md](k40.md) | Placa M2 Nano (`tlaku-lhymicro`) por USB. | 3 |
| [automatizacion.md](automatizacion.md) | Servidor UDP local con comandos de texto. | 4 |
| [control-remoto.md](control-remoto.md) | Servidor HTTP, seguridad, API, vista en vivo y aviso al terminar. | 9 |
| [diseno-tablet.md](diseno-tablet.md) | Diseñar desde una tablet por la red local (T2a y T2b-1): servidor, emparejamiento, WebSocket con lista blanca de comandos de edición, sincronización del documento, calco por bytes y vista previa del corte (`get_device`, `design_cut_preview`) y scripts (`script_inspect`, `script_run`, S3-B). | 4 |
| [camara.md](camara.md) | Comandos de la cámara (ola 4). | 3 |
| [scripts.md](scripts.md) | Scripts de diseño en JavaScript (sandbox QuickJS): `script_inspect` y `script_run` (los dos en la lista de la tablet desde S3-B) y «Mis scripts» (`script_mine_*`, S3-C, solo en la PC); los errores vuelven como datos con línea y columna; no tocan la máquina. | 2 |
| [mcp-puente.md](mcp-puente.md) | Puente del MCP en vivo (un agente de IA ve y edita el diseño abierto): socket local, protocolo de líneas JSON, métodos, errores; instancia única y asociación de `.tlaku`. | 3 |
| [versiones.md](versiones.md) | Historial de versiones del proyecto (mejora 10): almacén, retención, instantáneas, restaurar. | 10 |
| [telemetria.md](telemetria.md) | Telemetría de uso y errores: anotar eventos, contexto de la interfaz y vista previa del próximo lote. Sin interruptor en la app; apagada si la compilación no trae la dirección. | 3 |

## Comandos por área

Los nombres salen de la primera columna de las tablas de comandos de cada archivo (en `automatizacion.md` son los comandos de texto del UDP). Los eventos (`listen`) están en [conexion-y-trabajo.md](conexion-y-trabajo.md); las rutas HTTP del control remoto, en [control-remoto.md](control-remoto.md). Los comandos de red y Ruida se describen en el texto de [red.md](red.md) y [ruida.md](ruida.md).

| Archivo | Comandos |
|---|---|
| [documento.md](documento.md) | (sin tabla de comandos; ver el texto del archivo) |
| [conexion-y-trabajo.md](conexion-y-trabajo.md) | `import_file`, `compute_job`, `tonal_preview`, `export_gcode`, `save_project`, `load_project`, `list_devices`, `save_device`, `delete_device`, `reorder_devices`, `job_link_warning`, `list_ports`, `connect`, `disconnect`, `machine_command`, `machine_realtime`, `jog`, `start_job`, `pause_job`, `resume_job`, `cancel_job`, `frame_job` |
| [edicion.md](edicion.md) | `list_fonts`, `read_csv`, `probe_images`, `text_outline`, `font_capabilities`, `geometry_op`, `shape_op`, `freehand_fit`, `recognize_shape`, `review_design`, `nest_start`, `nest_poll`, `nest_cancel`, `load_remnants`, `save_remnants`, `list_generators`, `generate_part`, `apply_edge_joint`, `trace_image`, `trace_image_bytes`, `vectors_to_bitmap`, `save_processed_image`, `preview_image`, `fit_registration`, `plan_tiles`, `art_import_svg`, `art_list_user`, `art_add_user`, `art_remove_user`, `art_save_user`, `component_list_user`, `component_save_user`, `component_rename_user`, `component_remove_user`, `detect_board`, `calibrate_lens`, `load_camera_setup`, `save_camera_setup`, `save_board_file`, `fetch_camera_frame`, `camera_marks`, `detect_camera_marks`, `camera_head_align_plan`, `camera_head_align_refine`, `camera_head_align_solve`, `camera_head_align_shift` |
| [taller.md](taller.md) | (sin tabla de comandos; ver el texto del archivo) |
| [materiales.md](materiales.md) | `load_material_library`, `load_factory_materials`, `save_material_library`, `import_material_library`, `export_material_library`, `material_test`, `community_catalog_cached`, `community_catalog_refresh` |
| [maquinas.md](maquinas.md) | `device_defaults`, `rotary_test`, `read_lbdev`, `probe_port`, `simulate_fault`, `probe_touch`, `interrupted_job`, `interrupted_job_view`, `discard_interrupted_job`, `continue_check`, `continue_frame`, `continue_job` |
| [preferencias.md](preferencias.md) | `load_preferences`, `save_preferences`, `export_preferences`, `import_preferences`, `paths_exist`, `set_engine_locale`, `mcp_launch_info`, `autosave_write`, `autosave_list`, `autosave_read`, `autosave_discard`, `job_history_load`, `job_history_append`, `job_history_update`, `job_history_remove`, `job_history_clear`, `job_history_import`, `job_history_export`, `export_user_bundle`, `import_user_bundle`, `backup_config_get`, `backup_config_set`, `backup_run`, `backup_safety`, `backup_list`, `backup_check_newer`, `backup_mark_seen`, `list_templates`, `save_template`, `load_template`, `delete_template`, `new_window`, `live_window_open`, `live_window_close`, `live_window_send`, `live_window_hello` |
| [red.md](red.md) | (sin tabla de comandos; ver el texto del archivo) |
| [ruida.md](ruida.md) | (sin tabla de comandos; ver el texto del archivo) |
| [k40.md](k40.md) | `lhy_preview`, `lhy_home`, `lhy_state` |
| [automatizacion.md](automatizacion.md) | `PING`, `START`, `STATUS`, `STOP` |
| [control-remoto.md](control-remoto.md) | `remote_configure`, `remote_status`, `remote_regenerate`, `remote_kick`, `remote_update`, `remote_set_route`, `remote_set_live`, `remote_camera_frame`, `remote_start_result` |
| [diseno-tablet.md](diseno-tablet.md) | `design_remote_status`, `design_remote_configure`, `design_remote_tls_regenerate`, `design_remote_setup_open`, `design_remote_setup_close`, `design_remote_save_root`, `design_remote_new_code`, `design_remote_kick`, `design_remote_reply`, `design_remote_document_changed` |
| [camara.md](camara.md) | `calibrate_lens`, `compose_bed_image`, `detect_circle_in_image`, `fetch_camera_frame` |
| [scripts.md](scripts.md) | `script_inspect`, `script_run`, `script_mine_list`, `script_mine_load`, `script_mine_save`, `script_mine_delete` |
| [mcp-puente.md](mcp-puente.md) | `mcp_bridge_configure`, `mcp_bridge_reply`, `open_requests_take` |
| [versiones.md](versiones.md) | `versions_list`, `versions_thumb`, `versions_read`, `versions_capture`, `versions_snapshot`, `versions_delete`, `versions_clear`, `versions_projects`, `versions_config_get`, `versions_config_set` |
| [telemetria.md](telemetria.md) | `telemetry_record`, `telemetry_set_context`, `telemetry_preview` |
