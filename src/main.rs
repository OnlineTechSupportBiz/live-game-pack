#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
// Copyright 2026 Online Tech Support LLC
//! Live Game Pack: Crossword, Word Finder, Territory Wars and Ring Royale in one app with a chat vote
//! interstitial after every 2 rounds. Usage: live-game-pack [--demo] [--port 4135] [--size 576x1024]

use live_game_pack::api::{self, ApiShared};
use live_game_pack::config::Config;
use live_game_pack::demo::DemoFeed;
use live_game_pack::engine::Game;
use live_game_pack::map::Map;
use live_game_pack::pack::LivePackApp;
use live_game_pack::ui::TerritoryWarsApp;
use live_game_pack::wins::WinsStore;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

struct Args {
    demo: bool,
    bots: bool,
    fast: bool,
    headless: bool,
    seconds: f64,
    port: u16,
    no_api: bool,
    size: (f32, f32),
}

fn parse_args() -> Args {
    let mut a = Args { demo: false, bots: false, fast: false, headless: false, seconds: 30.0, port: 4135, no_api: false, size: (576.0, 1024.0) };
    if let Ok(v) = std::env::var("LIVE_PACK_WINDOW") {
        if let Some(sz) = parse_size(&v) { a.size = sz; }
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--demo" => a.demo = true,
            "--bots" | "--live-bots" => a.bots = true,
            "--fast" => a.fast = true,
            "--headless" => a.headless = true,
            "--no-api" => a.no_api = true,
            "--seconds" => { if let Some(v) = args.get(i + 1).and_then(|v| v.parse::<f64>().ok()) { a.seconds = v; i += 1; } }
            "--port" => { if let Some(v) = args.get(i + 1).and_then(|v| v.parse::<u16>().ok()) { a.port = v; i += 1; } }
            "--size" => { if let Some(v) = args.get(i + 1).and_then(|v| parse_size(v)) { a.size = v; i += 1; } }
            other => {
                if let Some(v) = other.strip_prefix("--port=") { if let Ok(p) = v.parse() { a.port = p; } }
                else if let Some(v) = other.strip_prefix("--size=") { if let Some(sz) = parse_size(v) { a.size = sz; } }
                else if let Some(v) = other.strip_prefix("--seconds=") { if let Ok(s) = v.parse() { a.seconds = s; } }
            }
        }
        i += 1;
    }
    a
}

fn parse_size(s: &str) -> Option<(f32, f32)> {
    let (w, h) = s.split_once('x').or_else(|| s.split_once('X'))?;
    let w: f32 = w.trim().parse().ok()?; let h: f32 = h.trim().parse().ok()?;
    if w >= 200.0 && h >= 200.0 { Some((w, h)) } else { None }
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn main() {
    let args = parse_args();
    let mut cfg = match Config::load() {
        Ok(c) => c,
        Err(e) => { eprintln!("Live Game Pack: {e}"); std::process::exit(2); }
    };
    if args.fast { cfg.apply_fast(); }
    if args.demo { cfg.demo.enabled = true; }
    let map = match Map::load() {
        Ok(m) => Arc::new(m),
        Err(e) => { eprintln!("Live Game Pack: {e}"); std::process::exit(2); }
    };
    let now = now_ms();
    let demo = if cfg.demo.enabled { Some(DemoFeed::new(&cfg)) } else { None };

    let mut wins = WinsStore::load();
    let mut game = Game::new(map.clone(), cfg.clone(), now, Default::default(), None);
    wins.apply_to_game(&mut game);
    wins.ensure_today(&mut game);

    // Two channels: the API feeds the pack, the pack forwards Territory Wars actions to the native game.
    let (tx_api, rx_api) = mpsc::channel();
    let (tx_tw, rx_tw) = mpsc::channel();
    let config_json = serde_json::to_string(&cfg).unwrap_or_else(|_| "{}".to_string());
    let shared = Arc::new(ApiShared {
        tx: tx_api,
        state_json: Arc::new(Mutex::new("{}".to_string())),
        config_json: Arc::new(Mutex::new(config_json)),
    });

    // Territory Wars writes its raw snapshot into its own slot; the API keeps serving the pack state.
    let tw_state = Arc::new(Mutex::new("{}".to_string()));
    let tw_shared = Arc::new(ApiShared {
        tx: tx_tw.clone(),
        state_json: tw_state.clone(),
        config_json: shared.config_json.clone(),
    });

    let audio_enabled = cfg.audio.enabled;
    let audio_volume = cfg.audio.volume;
    let demo_on = cfg.demo.enabled;
    let ring_cfg = cfg.ring.clone();
    let start_game = cfg.start_game.clone();

    let api_port = if args.no_api { None } else {
        match api::spawn(args.port, shared.clone()) {
            Ok(p) => {
                println!("Live Game Pack | API http://127.0.0.1:{p} | demo: {}", if demo_on { "on" } else { "off" });
                Some(p)
            }
            Err(e) => { eprintln!("API disabled (port {}: {e}). Pass --port to change it.", args.port); None }
        }
    };
    let _ = api_port;

    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Live Game Pack  •  A Crossword  B Word Finder  C Territory Wars  D Ring Royale")
        .with_inner_size([args.size.0, args.size.1])
        .with_min_inner_size([300.0, 533.0])
        .with_app_id("live-game-pack");
    if let Ok(x) = std::env::var("TW_WINDOW_POS") {
        if let Some((sx, sy)) = x.split_once(',') {
            if let (Ok(px), Ok(py)) = (sx.trim().parse::<f32>(), sy.trim().parse::<f32>()) { viewport = viewport.with_position([px, py]); }
        }
    }
    let options = eframe::NativeOptions { viewport, renderer: eframe::Renderer::Wgpu, vsync: true, ..Default::default() };

    let _ = args.headless;
    let _ = args.bots;
    let _ = args.seconds;

    let result = eframe::run_native(
        "Live Game Pack",
        options,
        Box::new(move |cc| {
            let tw = TerritoryWarsApp::new(
                cc,
                map.clone(),
                cfg.clone(),
                game,
                demo,
                wins,
                rx_tw,
                tw_shared.clone(),
            );
            let app = LivePackApp::new(
                cc,
                tw,
                tx_tw,
                rx_api,
                shared.clone(),
                tw_state.clone(),
                demo_on,
                audio_enabled,
                audio_volume,
                ring_cfg,
                &start_game,
            );
            Ok(Box::new(app))
        }),
    );
    if let Err(e) = result {
        eprintln!("Live Game Pack: could not open the window: {e}");
        std::process::exit(1);
    }
}
