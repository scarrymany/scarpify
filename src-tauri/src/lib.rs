mod dns;
#[cfg(target_os = "android")]
mod mobile;
#[cfg(windows)]
mod thumbbar;
#[cfg(feature = "smoke-test")]
mod fixtures;
mod audio;
mod handoff;
mod error;
mod lyrics;
mod library;
#[cfg(windows)]
mod media_session;
mod mode;
mod model;
#[cfg(not(target_os = "android"))]
mod presence;
#[cfg(target_os = "android")]
#[path = "presence_android.rs"]
mod presence;
mod shazam;
mod sources;
#[cfg(windows)]
mod terminal_host;
#[cfg(desktop)]
mod tray;
#[cfg(desktop)]
mod tui;

use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};

use audio::devices::{self, OutputDevice};
use audio::engine::{AudioEngine, LoadRequest};
use error::{Error, Result};
use handoff::{Handoff, PlaybackTransfer};
use library::{LegacyLibrary, Library, SavedCollection, Snapshot};
use mode::{AppDirs, Mode, UiPrefs};
use model::{Collection, Provider, ProviderResult, Recognition, Track};
use presence::{NowPlaying, Presence};
use sources::Sources;

const PLAYER_EVENT: &str = "player";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const LIBRARY_FILE: &str = "library.db";
pub(crate) const REPOSITORY_URL: &str = "https://github.com/scarrymany/scarpify";

struct AppState {
    sources: Sources,
    engine: Arc<AudioEngine>,
    presence: Presence,
    library: Library,
    handoff: Handoff,
    lyrics: lyrics::LyricsCache,
}

#[tauri::command]
async fn search_youtube(query: String, state: State<'_, AppState>) -> Result<ProviderResult> {
    Ok(state.sources.search_youtube(query.trim()).await)
}

#[tauri::command]
async fn search_soundcloud(query: String, state: State<'_, AppState>) -> Result<ProviderResult> {
    Ok(state.sources.search_soundcloud(query.trim()).await)
}

#[tauri::command]
async fn artist_page(provider: Provider, id: String, state: State<'_, AppState>) -> Result<model::ArtistPage> {
    state.sources.artist(provider, id.trim()).await
}

#[tauri::command]
async fn release_tracks(provider: Provider, id: String, state: State<'_, AppState>) -> Result<Collection> {
    state.sources.release(provider, id.trim()).await
}

#[tauri::command]
async fn track_playlists_youtube(track: Track, state: State<'_, AppState>) -> Result<model::PlaylistProviderResult> {
    Ok(state.sources.track_playlists_youtube(&track).await)
}

#[tauri::command]
async fn track_playlists_soundcloud(track: Track, state: State<'_, AppState>) -> Result<model::PlaylistProviderResult> {
    Ok(state.sources.track_playlists_soundcloud(&track).await)
}

#[tauri::command]
async fn save_release(collection: Collection, source: String, state: State<'_, AppState>) -> Result<SavedCollection> {
    state.library.save_import(&collection, source.trim())
}

#[tauri::command]
async fn similar_tracks(track: Track, state: State<'_, AppState>) -> Result<Vec<Track>> {
    Ok(state.sources.similar(&track).await)
}

/// Resolves a stream in advance; a failure surfaces later, when the track is actually played.
#[tauri::command]
async fn prefetch(track: Track, state: State<'_, AppState>) -> Result<()> {
    let _ = state.sources.stream(&track).await;
    Ok(())
}

#[tauri::command]
async fn import_playlist(link: String, state: State<'_, AppState>) -> Result<SavedCollection> {
    let link = link.trim();
    let collection = state.sources.import(link).await?;
    state.library.save_import(&collection, link)
}

#[tauri::command]
async fn recognize_video(link: String, state: State<'_, AppState>) -> Result<Recognition> {
    state.sources.recognize(&link).await
}

#[tauri::command]
async fn play(app: AppHandle, track: Track, state: State<'_, AppState>) -> Result<()> {
    let generation = state.engine.begin_load();
    #[cfg(target_os = "android")]
    if let Err(error) = mobile::prepare(&app, &track).await {
        state.engine.fail_load(generation);
        return Err(error);
    }
    #[cfg(not(target_os = "android"))]
    let _ = app;
    let result = play_track(&state.sources, &state.engine, &track, generation).await;
    if result.is_err() {
        state.engine.fail_load(generation);
    }
    result
}

async fn play_track(sources: &Sources, engine: &AudioEngine, track: &Track, generation: u64) -> Result<()> {
    match start_playback(sources, engine, track, generation).await {
        // A cached URL can expire or be refused by the CDN; one fresh resolution fixes that.
        Err(err) if !matches!(err, Error::Cancelled) => {
            sources.forget_stream(track);
            start_playback(sources, engine, track, generation).await
        }
        result => result,
    }
}

async fn start_playback(sources: &Sources, engine: &AudioEngine, track: &Track, generation: u64) -> Result<()> {
    let stream = sources.stream(track).await?;
    engine
        .load(
            LoadRequest {
                source: stream.source,
                format_hint: stream.format_hint,
                gain: stream.gain,
            },
            generation,
        )
        .await
}

/// `None` hides the activity (paused or stopped), mirroring Spotify's behaviour.
#[tauri::command]
fn update_presence(now_playing: Option<NowPlaying>, state: State<'_, AppState>) {
    match now_playing {
        Some(now_playing) => state.presence.show(now_playing),
        None => state.presence.hide(),
    }
}

#[cfg(windows)]
#[tauri::command]
fn update_media_session(state: Option<media_session::MediaState>, session: State<'_, media_session::MediaSession>) {
    session.update(state);
}

/// Only Windows has this session; elsewhere the window's updates are accepted and ignored.
#[cfg(not(windows))]
#[tauri::command]
fn update_media_session(state: Option<serde_json::Value>) {
    let _ = state;
}

#[tauri::command]
fn set_presence_enabled(enabled: bool, state: State<'_, AppState>) {
    state.presence.set_enabled(enabled);
}

#[tauri::command]
fn pause(state: State<'_, AppState>) {
    state.engine.pause();
}

#[tauri::command]
async fn resume(app: AppHandle, state: State<'_, AppState>) -> Result<()> {
    #[cfg(target_os = "android")]
    mobile::resume(&app).await?;
    #[cfg(not(target_os = "android"))]
    let _ = app;
    state.engine.resume();
    Ok(())
}

#[tauri::command]
async fn set_system_theme(app: AppHandle, theme: String) -> Result<()> {
    #[cfg(target_os = "android")]
    mobile::set_theme(&app, &theme).await?;
    #[cfg(not(target_os = "android"))]
    let _ = (app, theme);
    Ok(())
}

#[tauri::command]
async fn sync_media_session(app: AppHandle, liked: bool, repeat: String, shuffle: bool, artwork: Option<String>) -> Result<()> {
    #[cfg(target_os = "android")]
    mobile::sync_session(&app, liked, &repeat, shuffle, artwork.as_deref().unwrap_or("")).await?;
    #[cfg(not(target_os = "android"))]
    let _ = (app, liked, repeat, shuffle, artwork);
    Ok(())
}

#[tauri::command]
async fn background_app(app: AppHandle) -> Result<()> {
    #[cfg(target_os = "android")]
    mobile::background(&app).await?;
    #[cfg(not(target_os = "android"))]
    let _ = app;
    Ok(())
}

#[tauri::command]
fn stop(state: State<'_, AppState>) {
    state.engine.stop();
}

#[tauri::command]
fn seek(position_ms: u64, state: State<'_, AppState>) {
    state.engine.seek(Duration::from_millis(position_ms));
}

#[tauri::command]
fn set_volume(volume: f32, state: State<'_, AppState>) {
    state.engine.set_volume(volume);
}

#[tauri::command]
async fn audio_devices() -> Vec<OutputDevice> {
    devices::list()
}

/// `None` follows the system default output.
#[tauri::command]
async fn set_audio_device(device: Option<String>, state: State<'_, AppState>) -> Result<()> {
    state.engine.set_output_device(device).await
}

// Library commands are async so SQLite writes never run on the window's main thread.

#[tauri::command]
async fn library_snapshot(state: State<'_, AppState>) -> Result<Snapshot> {
    state.library.snapshot()
}

#[tauri::command]
async fn library_import_legacy(legacy: LegacyLibrary, state: State<'_, AppState>) -> Result<Snapshot> {
    state.library.import_legacy(&legacy)?;
    state.library.snapshot()
}

#[tauri::command]
async fn library_set_liked(track: Track, liked: bool, state: State<'_, AppState>) -> Result<()> {
    state.library.set_liked(&track, liked)
}

#[tauri::command]
async fn library_move_liked(from: usize, to: usize, state: State<'_, AppState>) -> Result<()> {
    state.library.move_liked(from, to)
}

#[tauri::command]
async fn library_mark_played(track: Track, state: State<'_, AppState>) -> Result<()> {
    state.library.mark_played(&track)
}

#[tauri::command]
async fn playlist_create(name: String, state: State<'_, AppState>) -> Result<SavedCollection> {
    state.library.create_playlist(name.trim())
}

#[tauri::command]
async fn playlist_rename(id: String, name: String, state: State<'_, AppState>) -> Result<()> {
    state.library.rename(&id, name.trim())
}

#[tauri::command]
async fn playlist_add_tracks(id: String, tracks: Vec<Track>, state: State<'_, AppState>) -> Result<SavedCollection> {
    state.library.add_tracks(&id, &tracks)
}

#[tauri::command]
async fn playlist_remove_track(id: String, track: Track, state: State<'_, AppState>) -> Result<SavedCollection> {
    state.library.remove_track(&id, &track)
}

#[tauri::command]
async fn playlist_move_track(id: String, from: usize, to: usize, state: State<'_, AppState>) -> Result<SavedCollection> {
    state.library.move_track(&id, from, to)
}

#[tauri::command]
async fn collection_set_cover(id: String, cover: Option<String>, state: State<'_, AppState>) -> Result<()> {
    state.library.set_cover(&id, cover.as_deref())
}

#[tauri::command]
async fn collection_set_pinned(id: String, pinned: bool, state: State<'_, AppState>) -> Result<()> {
    state.library.set_pinned(&id, pinned)
}

#[tauri::command]
async fn collection_delete(id: String, state: State<'_, AppState>) -> Result<()> {
    state.library.delete(&id)
}

#[tauri::command]
async fn collections_reorder(ids: Vec<String>, state: State<'_, AppState>) -> Result<()> {
    state.library.reorder_collections(&ids)
}

/// Copies a library brought over from another device without deleting what is already here.
#[tauri::command]
async fn library_merge(snapshot: Snapshot, state: State<'_, AppState>) -> Result<Snapshot> {
    state.library.merge_snapshot(&snapshot)?;
    state.library.snapshot()
}

#[tauri::command]
async fn handoff_phone_start(playback: PlaybackTransfer, state: State<'_, AppState>) -> Result<handoff::PhoneCode> {
    let library = state.library.snapshot()?;
    state.handoff.start_phone(playback, library)
}

#[tauri::command]
async fn handoff_phone_stop(state: State<'_, AppState>) -> Result<()> {
    state.handoff.stop_phone();
    Ok(())
}

#[tauri::command]
async fn handoff_phone_receive(code: String) -> Result<handoff::PhoneTransfer> {
    tauri::async_runtime::spawn_blocking(move || handoff::receive_from_phone(&code))
        .await
        .map_err(|err| Error::Unavailable(err.to_string()))?
}

#[tauri::command]
async fn lyrics_for(track: Track, state: State<'_, AppState>) -> Result<lyrics::Lyrics> {
    state.lyrics.lookup(state.sources.http(), &track).await
}

fn app_dirs(app: &AppHandle) -> Result<AppDirs> {
    let unavailable = |e: tauri::Error| Error::Unavailable(e.to_string());
    Ok(AppDirs {
        data: app.path().app_data_dir().map_err(unavailable)?,
        cache: app.path().app_cache_dir().map_err(unavailable)?,
    })
}

/// Hands over to the terminal mode in Windows Terminal; `false` means none is available yet.
#[cfg(windows)]
#[tauri::command]
async fn open_terminal_mode(prefs: UiPrefs, app: AppHandle) -> Result<bool> {
    let dirs = app_dirs(&app)?;
    let Some(terminal) = terminal_host::find(&dirs.cache) else { return Ok(false) };

    let io_error = |e: std::io::Error| Error::Unavailable(e.to_string());
    let prefs = UiPrefs { mode: Mode::Tui, ..prefs };
    dirs.save_prefs(&prefs).map_err(io_error)?;
    let executable = std::env::current_exe().map_err(io_error)?;
    terminal_host::launch(&terminal, &executable).map_err(io_error)?;
    app.exit(0);
    Ok(true)
}

/// Downloads Microsoft's portable Windows Terminal for systems that do not have one.
#[cfg(windows)]
#[tauri::command]
async fn install_terminal(app: AppHandle) -> Result<()> {
    let dirs = app_dirs(&app)?;
    let http = http_client()?;
    terminal_host::install(&http, &dirs.cache)
        .await
        .map(drop)
        .map_err(|e| Error::Unavailable(e.to_string()))
}

/// Keeps the shared settings file current, so the terminal mode always starts with them.
#[tauri::command]
async fn sync_terminal_prefs(prefs: UiPrefs, app: AppHandle) -> Result<()> {
    #[cfg(desktop)]
    app.state::<tray::Tray>().update(&prefs.locale, prefs.close_to_tray);
    let prefs = UiPrefs { mode: Mode::Gui, ..prefs };
    app_dirs(&app)?
        .save_prefs(&prefs)
        .map_err(|e| Error::Unavailable(e.to_string()))
}

/// Settings changed in the terminal, handed to the window it switched back to.
#[tauri::command]
fn terminal_handoff(app: AppHandle) -> Result<Option<UiPrefs>> {
    if !mode::has_flag(mode::GUI_FLAG) {
        return Ok(None);
    }
    Ok(Some(app_dirs(&app)?.load_prefs()))
}

pub(crate) fn http_builder() -> reqwest::ClientBuilder {
    // YouTube and SoundCloud already connect on Android with this client.
    // Spotify is handled separately: its Fastly address has an IPv6 that is
    // unreachable from some networks, and a finished TCP handshake there never
    // falls back to IPv4.
    reqwest::Client::builder().connect_timeout(CONNECT_TIMEOUT).gzip(true)
}

fn http_client() -> reqwest::Result<reqwest::Client> {
    http_builder().build()
}

fn init_state(app: &AppHandle) -> std::result::Result<AppState, Box<dyn std::error::Error>> {
    let http = http_client()?;
    let cache_dir = app.path().app_cache_dir()?;
    std::fs::create_dir_all(&cache_dir)?;
    let data_dir = app.path().app_data_dir()?;
    std::fs::create_dir_all(&data_dir)?;

    let emitter = app.clone();
    let engine = AudioEngine::spawn(http.clone(), move |event| {
        #[cfg(windows)]
        thumbbar::on_player_event(&event);
        let _ = emitter.emit(PLAYER_EVENT, &event);
        #[cfg(target_os = "android")]
        mobile::event(&emitter, event);
    });

    Ok(AppState {
        sources: Sources::new(http, cache_dir)?,
        engine,
        presence: Presence::spawn(),
        library: Library::open(&data_dir.join(LIBRARY_FILE))?,
        handoff: Handoff::new(),
        lyrics: lyrics::LyricsCache::open(&data_dir),
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "android")]
    let _ = rustls::crypto::ring::default_provider().install_default();
    #[cfg(desktop)]
    run_terminal_if_requested();

    let builder = tauri::Builder::default();
    // Registered first: a second launch only brings the running window back, e.g. from the tray.
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| tray::show(app)));
    #[cfg(target_os = "android")]
    let builder = builder.plugin(mobile::init());

    builder
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let state = init_state(app.handle())?;
            app.manage(state);
            #[cfg(target_os = "android")]
            {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let engine = handle.state::<AppState>().engine.clone();
                    if let Err(error) = mobile::configure(&handle, engine).await {
                        let _ = handle.emit(PLAYER_EVENT, audio::engine::PlayerEvent::Error { message: error.to_string() });
                    }
                });
            }

            #[cfg(desktop)]
            {
                let prefs = app_dirs(app.handle())?.load_prefs();
                let tray = tray::Tray::create(app.handle(), &prefs.locale, prefs.close_to_tray)?;
                app.manage(tray);
            }

            #[cfg(windows)]
            thumbbar::attach(app.handle());

            #[cfg(windows)]
            if let Some(window) = app.get_webview_window(tray::MAIN_WINDOW) {
                let session = media_session::MediaSession::spawn(app.handle().clone(), window.hwnd()?.0);
                app.manage(session);
            }

            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                handle.state::<AppState>().sources.warm_up().await;
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            #[cfg(desktop)]
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.app_handle().state::<tray::Tray>().closes_to_tray() {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            background_app,
            sync_media_session,
            set_system_theme,
            search_youtube,
            search_soundcloud,
            artist_page,
            release_tracks,
            track_playlists_youtube,
            track_playlists_soundcloud,
            save_release,
            similar_tracks,
            prefetch,
            import_playlist,
            recognize_video,
            play,
            pause,
            resume,
            stop,
            seek,
            set_volume,
            audio_devices,
            set_audio_device,
            update_presence,
            set_presence_enabled,
            update_media_session,
            library_snapshot,
            library_import_legacy,
            library_set_liked,
            library_move_liked,
            library_mark_played,
            playlist_create,
            playlist_rename,
            playlist_add_tracks,
            playlist_remove_track,
            playlist_move_track,
            collection_set_cover,
            collection_set_pinned,
            collection_delete,
            collections_reorder,
            library_merge,
            handoff_phone_start,
            handoff_phone_stop,
            handoff_phone_receive,
            lyrics_for,
            #[cfg(windows)]
            open_terminal_mode,
            #[cfg(windows)]
            install_terminal,
            terminal_handoff,
            sync_terminal_prefs
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// Runs the terminal interface when it is asked for; returns only if the window should open.
#[cfg(desktop)]
fn run_terminal_if_requested() {
    let Some(dirs) = AppDirs::locate() else { return };
    let prefs = dirs.load_prefs();
    if mode::requested(std::env::args().skip(1), &prefs) != Mode::Tui {
        if prefs.mode == Mode::Tui {
            // `--gui` was passed explicitly; the next plain launch opens the window too.
            let _ = dirs.save_prefs(&UiPrefs { mode: Mode::Gui, ..prefs });
        }
        return;
    }

    match tui::run(&dirs, prefs.clone()) {
        Ok(()) => std::process::exit(0),
        // A terminal that cannot start must not lock the user out: fall back to the window.
        Err(err) => {
            eprintln!("terminal mode failed: {err}");
            let _ = dirs.save_prefs(&UiPrefs { mode: Mode::Gui, ..prefs });
        }
    }
}
