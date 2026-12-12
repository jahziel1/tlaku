//! Aplicación de escritorio de Tlaku (Tauri 2). La interfaz (TypeScript) es dueña del
//! documento; aquí viven el motor y la conexión con la máquina siguiendo `docs/app-api.md`.
//!
//! - `engine`: cálculo de trabajos, archivos y perfiles de dispositivo (sin Tauri).
//! - `machine`: conexión con la máquina (GRBL o Ruida, ver `machine::active`) en un hilo dedicado,
//!   con eventos `machine://*` (sin Tauri).
//! - `commands`: manejadores de `invoke` que unen lo anterior con la ventana.
//! - `edit`: texto, geometría, vectorizado, cámara (fase 3) y materiales (fase 4), un módulo
//!   por área.

mod automation;
mod autosave;
mod backup;
mod commands;
mod community_catalog;
mod design_remote;
mod edit;
mod engine;
pub mod hwtest;
mod id_migration;
mod job_history;
mod job_resume;
mod live_window;
mod machine;
mod mcp_bridge;
mod mcp_launch;
mod netlink;
mod open_files;
mod prefs;
mod probe;
mod remote;
pub mod script;
mod settings_backup;
pub mod smoke;
mod telemetry;
mod templates;
mod updater;
mod versions;
mod window;

use commands::AppState;
use tauri::{Manager, RunEvent};

/// Contexto de Tauri (`tauri.conf.json` y los recursos de la interfaz).
fn app_context() -> tauri::Context {
    tauri::generate_context!()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = build_app_with(app_context(), true);
    // Archivos con los que se lanzó la app (Windows y Linux: en los argumentos; macOS los manda como
    // evento `Opened`). La interfaz los recoge al arrancar (`open_requests_take`).
    app.state::<open_files::OpenFilesState>()
        .push_initial(open_files::launch_paths(std::env::args().skip(1), |p| {
            p.is_file()
        }));
    app.run(|app, event| match event {
        // Al salir se cancela un trabajo en curso (pausa y reinicio) antes de soltar el puerto, y se
        // cierra el puente del MCP (borra su socket y su archivo de descubrimiento).
        RunEvent::Exit => {
            app.state::<AppState>().shutdown();
            app.state::<mcp_bridge::BridgeState>().shutdown();
            // La telemetría guarda su lote en disco (sin red) y sale en el siguiente arranque.
            telemetry::shutdown();
        }
        // macOS: doble clic en un `.tlaku` (o «Abrir con»), con la app abierta o recién lanzada.
        #[cfg(target_os = "macos")]
        RunEvent::Opened { urls } => open_files::on_opened(app, &urls),
        _ => {}
    });
}

/// Quita de un menú los elementos «Cerrar ventana» (su atajo Cmd+W es de la pestaña) y los menús que queden vacíos.
#[cfg(target_os = "macos")]
fn without_close_window<R: tauri::Runtime>(menu: &tauri::menu::Menu<R>) -> tauri::Result<()> {
    use tauri::menu::MenuItemKind;
    for kind in menu.items()? {
        let MenuItemKind::Submenu(sub) = kind else {
            continue;
        };
        for item in sub.items()? {
            if let MenuItemKind::Predefined(p) = &item
                && p.text()? == "Close Window"
            {
                sub.remove(p)?;
            }
        }
        if sub.items()?.is_empty() {
            menu.remove(&sub)?;
        }
    }
    Ok(())
}

/// Id del elemento «Settings…» del menú de la app (macOS).
#[cfg(target_os = "macos")]
pub(crate) const PREFS_MENU_ID: &str = "tlaku.preferences";

/// Evento hacia la interfaz: abrir las Preferencias (`menu://preferences`, ver `features/settings/boot.ts`).
#[cfg(target_os = "macos")]
const EVENT_PREFERENCES: &str = "menu://preferences";

/// macOS: agrega «Settings…» (Cmd+,) al menú de la app, entre «About» y «Services», como cualquier app
/// del sistema. El menú por defecto de Tauri no lo trae, así que las Preferencias solo se hallaban
/// por la interfaz. Con el atajo en el menú, Cmd+, ya no llega a la web: lo atiende `open_preferences`.
#[cfg(target_os = "macos")]
fn with_settings_item<R: tauri::Runtime>(
    handle: &tauri::AppHandle<R>,
    menu: &tauri::menu::Menu<R>,
) -> tauri::Result<()> {
    use tauri::menu::{MenuItemBuilder, MenuItemKind, PredefinedMenuItem};
    // El primer submenú es el de la app (el que lleva el nombre del programa).
    let Some(MenuItemKind::Submenu(app_menu)) = menu.items()?.into_iter().next() else {
        return Ok(());
    };
    let item = MenuItemBuilder::with_id(PREFS_MENU_ID, "Settings…")
        .accelerator("CmdOrCtrl+,")
        .build(handle)?;
    // [About, ---, Settings…, ---, Services, ...]: el separador de después ya existía.
    app_menu.insert(&item, 2)?;
    app_menu.insert(&PredefinedMenuItem::separator(handle)?, 3)?;
    Ok(())
}

/// Pide a la ventana con el foco (o a la principal) que abra las Preferencias.
#[cfg(target_os = "macos")]
fn open_preferences<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    use tauri::Emitter;
    let target = app
        .webview_windows()
        .into_iter()
        .find(|(label, w)| label != "live" && w.is_focused().unwrap_or(false))
        .map(|(label, _)| label)
        .unwrap_or_else(|| "main".to_string());
    let _ = app.emit_to(target, EVENT_PREFERENCES, ());
}

/// La aplicación con todos sus comandos registrados. La comparten `run` y la prueba de humo
/// (`smoke`), que le pasa un contexto sin ventanas.
fn build_app(context: tauri::Context) -> tauri::App {
    build_app_with(context, false)
}

/// Igual que `build_app`; con `single_instance` registra el plugin de instancia única (solo `run`:
/// las pruebas de humo y de hardware abren varias apps a la vez y no deben chocar entre sí).
fn build_app_with(context: tauri::Context, single_instance: bool) -> tauri::App {
    let builder = tauri::Builder::default();
    // Debe ser el primer plugin. Un segundo Tlaku (p. ej. al abrir un `.tlaku` con la app ya abierta)
    // entrega sus argumentos a este y se cierra; los archivos se abren en una pestaña nueva de la
    // ventana que ya existe.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let builder = if single_instance {
        builder.plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            open_files::on_second_instance(app, &argv);
        }))
    } else {
        builder
    };
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let _ = single_instance;
    // En Flatpak la interfaz se entera de que las actualizaciones las da Flathub (`updater.rs`).
    let builder = match updater::sandbox_init_script() {
        Some(script) => builder.append_invoke_initialization_script(script),
        None => builder,
    };
    builder
        .plugin(tauri_plugin_dialog::init())
        // Reiniciar tras instalar una actualización (`features/help/updater.ts`).
        .plugin(tauri_plugin_process::init())
        // Abrir el navegador con los formularios del proyecto (`features/help/openExternal.ts`). El
        // permiso de `capabilities/default.json` limita las direcciones a las del repositorio y su sitio;
        // los enlaces `<a>` no se abren solos (`open_js_links_on_click(false)`): solo lo que la interfaz pide.
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        // El actualizador solo se registra si tauri.conf.json trae su llave pública (ver `updater.rs`).
        .setup(|app| {
            // Antes que nada: copia los datos de la carpeta del id anterior (`id_migration.rs`).
            id_migration::run(app.handle());
            // Tras la migración (lee la cola de `app_data_dir`). Sin la variable de compilación no hace nada.
            telemetry::start(app.handle());
            updater::setup(app)
        })
        // macOS: el menú por defecto trae «Cerrar ventana» con Cmd+W, que cerraría la ventana entera antes de que la
        // interfaz lo vea. Con pestañas, Cmd+W cierra la pestaña activa (comando `tabs.close`).
        .menu(|handle| {
            let menu = tauri::menu::Menu::default(handle)?;
            #[cfg(target_os = "macos")]
            {
                without_close_window(&menu)?;
                with_settings_item(handle, &menu)?;
            }
            Ok(menu)
        })
        .on_menu_event(|_app, _event| {
            #[cfg(target_os = "macos")]
            if _event.id() == PREFS_MENU_ID {
                open_preferences(_app);
            }
        })
        .manage(AppState::default())
        .manage(automation::AutomationState::default())
        .manage(remote::RemoteState::default())
        .manage(design_remote::DesignRemoteState::default())
        .manage(live_window::LiveWindowState::default())
        .manage(mcp_bridge::BridgeState::default())
        .manage(open_files::OpenFilesState::default())
        .invoke_handler(tauri::generate_handler![
            commands::app_version,
            commands::set_engine_locale,
            mcp_launch::mcp_launch_info,
            mcp_bridge::mcp_bridge_configure,
            mcp_bridge::mcp_bridge_reply,
            open_files::open_requests_take,
            commands::import_file,
            commands::save_project,
            commands::load_project,
            commands::compute_job,
            commands::export_gcode,
            commands::list_devices,
            commands::save_device,
            commands::delete_device,
            commands::reorder_devices,
            commands::job_link_warning,
            commands::list_ports,
            probe::probe_port,
            automation::automation_configure,
            remote::remote_configure,
            remote::remote_status,
            remote::remote_regenerate,
            remote::remote_kick,
            remote::remote_update,
            remote::remote_set_route,
            remote::remote_set_live,
            remote::remote_camera_frame,
            remote::remote_start_result,
            design_remote::design_remote_status,
            design_remote::design_remote_configure,
            design_remote::design_remote_tls_regenerate,
            design_remote::design_remote_setup_open,
            design_remote::design_remote_setup_close,
            design_remote::design_remote_save_root,
            design_remote::design_remote_new_code,
            design_remote::design_remote_kick,
            design_remote::design_remote_reply,
            design_remote::design_remote_document_changed,
            commands::connect,
            commands::disconnect,
            commands::machine_command,
            commands::probe_touch,
            commands::machine_realtime,
            commands::jog,
            commands::start_job,
            commands::pause_job,
            commands::resume_job,
            commands::cancel_job,
            commands::frame_job,
            commands::frame_hull,
            commands::jog_to,
            commands::jog_axis,
            commands::jog_axis_to,
            commands::fire_test,
            commands::set_override,
            commands::simulate_fault,
            commands::ruida_info,
            commands::ruida_files,
            commands::ruida_prepare_store,
            commands::ruida_file_delete,
            commands::ruida_file_run,
            commands::ruida_settings_read,
            commands::ruida_settings_preview,
            commands::ruida_settings_preview_file,
            commands::ruida_settings_apply,
            commands::ruida_settings_restore,
            commands::ruida_settings_export,
            commands::ruida_calibrate,
            commands::ruida_backups,
            commands::ruida_backup_text,
            commands::lhy_preview,
            commands::lhy_home,
            commands::lhy_state,
            commands::galvo_preview,
            commands::galvo_state,
            commands::galvo_red_run,
            commands::galvo_red_light,
            commands::galvo_confirm_move,
            job_history::job_history_load,
            job_history::job_history_append,
            job_history::job_history_update,
            job_history::job_history_remove,
            job_history::job_history_clear,
            job_history::job_history_import,
            job_history::job_history_export,
            job_resume::interrupted_job,
            job_resume::interrupted_job_view,
            job_resume::discard_interrupted_job,
            job_resume::continue_check,
            job_resume::continue_frame,
            job_resume::continue_job,
            commands::galvo_frame,
            commands::galvo_adjust_frame,
            commands::galvo_verify,
            edit::text::list_fonts,
            edit::text::text_outline,
            edit::text::font_capabilities,
            edit::text::import_shx_fonts,
            edit::variables::read_csv,
            edit::variables::probe_images,
            edit::codes::generate_code,
            edit::geometry::geometry_op,
            edit::nest::nest_start,
            edit::nest::nest_poll,
            edit::nest::nest_cancel,
            edit::remnants::load_remnants,
            edit::remnants::save_remnants,
            edit::shape_ops::shape_op,
            edit::review::review_design,
            edit::parts::list_generators,
            edit::parts::generate_part,
            edit::edge_joints::apply_edge_joint,
            edit::design::warp_objects,
            edit::design::hull_outline,
            edit::freehand::freehand_fit,
            edit::recognize::recognize_shape,
            edit::design::tangent_circles,
            edit::trace::trace_image,
            edit::trace::trace_image_bytes,
            edit::cut_preview::design_cut_preview,
            script::run::script_inspect,
            script::run::script_run,
            script::mine::script_mine_list,
            script::mine::script_mine_load,
            script::mine::script_mine_save,
            script::mine::script_mine_delete,
            edit::trace::vectors_to_bitmap,
            edit::trace::save_processed_image,
            edit::imaging::preview_image,
            edit::tonal::tonal_preview,
            edit::printcut::fit_registration,
            edit::printcut::plan_tiles,
            edit::art::art_import_svg,
            edit::art::art_list_user,
            edit::art::art_add_user,
            edit::art::art_remove_user,
            edit::art::art_save_user,
            edit::components::component_list_user,
            edit::components::component_save_user,
            edit::components::component_rename_user,
            edit::components::component_remove_user,
            edit::camera::detect_board,
            edit::camera::calibrate_lens,
            edit::camera::camera_marks,
            edit::camera::detect_camera_marks,
            edit::camera::camera_head_align_plan,
            edit::camera::camera_head_align_refine,
            edit::camera::camera_head_align_solve,
            edit::camera::camera_head_align_shift,
            edit::camera::compose_bed_image,
            edit::camera::detect_circle_in_image,
            edit::camera::load_camera_setup,
            edit::camera::save_camera_setup,
            edit::camera::save_board_file,
            edit::camera::fetch_camera_frame,
            edit::materials::load_material_library,
            edit::materials::load_factory_materials,
            edit::materials::save_material_library,
            edit::materials::import_material_library,
            edit::materials::export_material_library,
            edit::materials::material_test,
            community_catalog::community_catalog_cached,
            community_catalog::community_catalog_refresh,
            edit::devices::device_defaults,
            edit::devices::rotary_test,
            edit::devices::read_lbdev,
            edit::files::import_file_with,
            edit::files::export_design_file,
            edit::files::print_design,
            autosave::autosave_write,
            autosave::autosave_list,
            autosave::autosave_read,
            autosave::autosave_discard,
            versions::commands::versions_list,
            versions::commands::versions_thumb,
            versions::commands::versions_read,
            versions::commands::versions_capture,
            versions::commands::versions_snapshot,
            versions::commands::versions_delete,
            versions::commands::versions_clear,
            versions::commands::versions_projects,
            versions::commands::versions_config_get,
            versions::commands::versions_config_set,
            prefs::load_preferences,
            prefs::save_preferences,
            prefs::export_preferences,
            prefs::import_preferences,
            prefs::paths_exist,
            templates::list_templates,
            templates::save_template,
            templates::load_template,
            templates::delete_template,
            prefs::export_user_bundle,
            prefs::import_user_bundle,
            backup::backup_config_get,
            backup::backup_config_set,
            backup::backup_run,
            backup::backup_safety,
            backup::backup_list,
            backup::backup_check_newer,
            backup::backup_mark_seen,
            settings_backup::write_settings_backup,
            settings_backup::read_settings_backup,
            settings_backup::grbl_settings_autobackup,
            window::new_window,
            live_window::live_window_open,
            live_window::live_window_close,
            live_window::live_window_send,
            live_window::live_window_hello,
            telemetry::telemetry_record,
            telemetry::telemetry_set_context,
            telemetry::telemetry_preview,
        ])
        .build(context)
        .expect("no se pudo iniciar la aplicación Tlaku")
}

#[cfg(test)]
mod tests {
    use super::commands::app_version;

    #[test]
    fn version_coincide_con_el_paquete() {
        assert_eq!(app_version(), env!("CARGO_PKG_VERSION"));
    }
}
