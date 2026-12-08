use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use novel_factory::{
    api::build_router,
    config::{
        models_yaml::{LlmProtocol, ModelPricing, ProviderConfig},
        ConfigSnapshot,
    },
    llm::{build_provider_headers, compute_cost, parser::parse_llm_json},
    models::{
        book::{BookConfig, BookKind, ChapterStatus},
        canon::{
            CalendarSpec, CanonBundle, Character, LocationGraph, LocationNode, TravelEdge,
            WorldLaws,
        },
        event::{EventType, WorldEvent},
        plan::{SceneBlueprint, VolumePlan},
    },
    pipeline::context_pack::build_context_pack_sync,
    storage::{
        atomic_write_sync,
        book_fs::{book_dir, create_book_sync, save_blueprint_sync},
        events::{append_events_sync, read_events_sync},
        importer::{import_book_sync, ImportBookRequest, ImportChapterInput},
        sha256_hex,
        sqlite::{db_path_for, list_chapters_sync, open_db_sync, rebuild_index_sync},
    },
    world::{
        replay::{replay_world_state, SliceQuery},
        solver::{run_all_solvers, SolverInput},
    },
    AppState,
};
use std::collections::{HashMap, HashSet};
use tempfile::TempDir;
use tower::ServiceExt;

fn sample_canon() -> CanonBundle {
    let mut canon = CanonBundle::default();
    canon.world_laws = WorldLaws {
        world_name: "Test Realm".to_string(),
        setting_type: "historical_intrigue".to_string(),
        calendar: CalendarSpec {
            era_name: "Yongle".to_string(),
            epoch_year: 1420,
            days_per_year: 365.0,
            age_mode: "exact_years".to_string(),
        },
        allow_instant_travel: false,
        allow_instant_comms: false,
        default_comms_mode: "fast_courier".to_string(),
        default_travel_mode: "normal".to_string(),
        forbidden_terms: vec!["手机".to_string(), "区块链".to_string()],
        rules: vec![],
        metadata: HashMap::new(),
    };
    canon.locations = LocationGraph {
        time_unit: "days".to_string(),
        nodes: vec![
            LocationNode {
                id: "capital".to_string(),
                name: "京城".to_string(),
                aliases: vec!["都城".to_string()],
                region: "Central".to_string(),
                controlling_faction: "court".to_string(),
                features: String::new(),
                status: "normal".to_string(),
            },
            LocationNode {
                id: "border_fort".to_string(),
                name: "宣府".to_string(),
                aliases: vec!["边关".to_string()],
                region: "North".to_string(),
                controlling_faction: "court".to_string(),
                features: String::new(),
                status: "normal".to_string(),
            },
        ],
        edges: vec![
            TravelEdge {
                from: "capital".to_string(),
                to: "border_fort".to_string(),
                mode: "normal".to_string(),
                min_hours: 120.0, // 5 days
                bidirectional: true,
            },
            TravelEdge {
                from: "capital".to_string(),
                to: "border_fort".to_string(),
                mode: "fast_courier".to_string(),
                min_hours: 48.0, // 2 days
                bidirectional: true,
            },
        ],
    };
    canon.characters = vec![
        Character {
            id: "hero".to_string(),
            name: "林渊".to_string(),
            aliases: vec!["林大人".to_string()],
            birth_year: 1400,
            role: "protagonist".to_string(),
            faction_id: "court".to_string(),
            initial_location: "capital".to_string(),
            initial_title: "编修".to_string(),
            sliders: Default::default(),
            ghost: String::new(),
            wound: String::new(),
            lie: String::new(),
            want: String::new(),
            need: String::new(),
            voice_fingerprint: "克制、简练、少用形容词".to_string(),
            sample_lines: vec!["账册给我，别废话。".to_string()],
            hard_constraints: vec!["绝不当众失态".to_string()],
            timeline: vec![],
        },
        Character {
            id: "mentor".to_string(),
            name: "沈青云".to_string(),
            aliases: vec!["老宗师".to_string()],
            birth_year: 1365,
            role: "mentor".to_string(),
            faction_id: "court".to_string(),
            initial_location: "capital".to_string(),
            initial_title: "侍郎".to_string(),
            sliders: Default::default(),
            ghost: String::new(),
            wound: String::new(),
            lie: String::new(),
            want: String::new(),
            need: String::new(),
            voice_fingerprint: "沉缓古雅".to_string(),
            sample_lines: vec![],
            hard_constraints: vec![],
            timeline: vec![],
        },
    ];
    canon
}

#[test]
fn test_solver_1_no_look_ahead_positive_and_negative() {
    let cfg = BookConfig::default_for("b1", "Test", BookKind::LongForm, "historical_intrigue");
    let canon = sample_canon();
    let events = vec![WorldEvent::new(
        EventType::ConceptLifecycle,
        10,
        200.0,
        "Founding of Steam Bureau",
        serde_json::json!({
            "concept_id": "steam_bureau",
            "name": "蒸汽署",
            "aliases": ["机巧院"],
            "stage": "named",
            "effective_chapter": 10,
            "effective_time": 200.0
        }),
    )];

    // Counter-proof: mentioning alias '机巧院' prematurely at world_time=100 (ch5) MUST BLOCK
    let rep_bad = run_all_solvers(&SolverInput {
        book_cfg: &cfg,
        canon: &canon,
        existing_events: &events,
        existing_chapters: &[],
        chapter_index: 5,
        world_time: 100.0,
        blueprint: None,
        draft_text: "林渊低声提起机巧院的新造火器。",
        proposed_events: &[],
        ack_advisory_codes: &[],
        enforce_word_count: false,
    });
    assert!(!rep_bad.passed_blocking);
    assert!(rep_bad
        .blocking
        .iter()
        .any(|i| i.code == "NO_LOOK_AHEAD_VIOLATION"));

    // Positive control: mentioning '蒸汽署' at world_time=210 (ch11) MUST PASS
    let rep_ok = run_all_solvers(&SolverInput {
        book_cfg: &cfg,
        canon: &canon,
        existing_events: &events,
        existing_chapters: &[],
        chapter_index: 11,
        world_time: 210.0,
        blueprint: None,
        draft_text: "林渊低声提起蒸汽署的新造火器。",
        proposed_events: &[],
        ack_advisory_codes: &[],
        enforce_word_count: false,
    });
    assert!(rep_ok.passed_blocking, "unexpected blocking: {:?}", rep_ok.blocking);
}

#[test]
fn test_solver_2_spacetime_cfl_forward_flashback_and_instant_world_law() {
    let cfg = BookConfig::default_for("b1", "Test", BookKind::LongForm, "historical_intrigue");
    let mut canon = sample_canon();

    let events = vec![
        WorldEvent::new(
            EventType::CharacterDelta,
            1,
            10.0,
            "Hero in capital",
            serde_json::json!({ "character_id": "hero", "location_id": "capital" }),
        ),
        WorldEvent::new(
            EventType::CharacterDelta,
            4,
            30.0,
            "Hero still in capital on day 30",
            serde_json::json!({ "character_id": "hero", "location_id": "capital" }),
        ),
    ];

    // Counter-proof forward teleport: capital (t=10) -> border_fort (t=11, 24h < 120h) MUST BLOCK
    let proposed_teleport = vec![WorldEvent::new(
        EventType::CharacterDelta,
        2,
        11.0,
        "Hero teleports to border",
        serde_json::json!({ "character_id": "hero", "location_id": "border_fort" }),
    )];
    let rep_bad = run_all_solvers(&SolverInput {
        book_cfg: &cfg,
        canon: &canon,
        existing_events: &events,
        existing_chapters: &[],
        chapter_index: 2,
        world_time: 11.0,
        blueprint: None,
        draft_text: "林渊登上城楼。",
        proposed_events: &proposed_teleport,
        ack_advisory_codes: &[],
        enforce_word_count: false,
    });
    assert!(!rep_bad.passed_blocking);
    assert!(rep_bad
        .blocking
        .iter()
        .any(|i| i.code == "CFL_TELEPORTATION_VIOLATION"));

    // Counter-proof backward (flashback) teleport: inserting flashback at t=29.5 in border_fort cannot return to capital by t=30.0 (12h < 120h)
    let proposed_flashback_bad = vec![WorldEvent::new(
        EventType::CharacterDelta,
        5,
        29.5,
        "Flashback teleport",
        serde_json::json!({ "character_id": "hero", "location_id": "border_fort" }),
    )];
    let rep_fb_bad = run_all_solvers(&SolverInput {
        book_cfg: &cfg,
        canon: &canon,
        existing_events: &events,
        existing_chapters: &[],
        chapter_index: 5,
        world_time: 29.5,
        blueprint: None,
        draft_text: "林渊立于宣府城头。",
        proposed_events: &proposed_flashback_bad,
        ack_advisory_codes: &[],
        enforce_word_count: false,
    });
    assert!(!rep_fb_bad.passed_blocking);
    assert!(rep_fb_bad
        .blocking
        .iter()
        .any(|i| i.code == "CFL_TELEPORTATION_VIOLATION"));

    // Positive control: capital (t=10) -> border_fort (t=16, 144h >= 120h) -> capital (t=30, 336h >= 120h) MUST PASS
    let proposed_valid = vec![WorldEvent::new(
        EventType::CharacterDelta,
        2,
        16.0,
        "Hero rides to border over 6 days",
        serde_json::json!({ "character_id": "hero", "location_id": "border_fort" }),
    )];
    let rep_ok = run_all_solvers(&SolverInput {
        book_cfg: &cfg,
        canon: &canon,
        existing_events: &events,
        existing_chapters: &[],
        chapter_index: 2,
        world_time: 16.0,
        blueprint: None,
        draft_text: "六日跋涉后，林渊抵达宣府。",
        proposed_events: &proposed_valid,
        ack_advisory_codes: &[],
        enforce_word_count: false,
    });
    assert!(rep_ok.passed_blocking, "unexpected blocking: {:?}", rep_ok.blocking);

    // Generalized World Law test: xianxia/sci-fi with allow_instant_travel = true allows 24h jump
    canon.world_laws.allow_instant_travel = true;
    let rep_xianxia = run_all_solvers(&SolverInput {
        book_cfg: &cfg,
        canon: &canon,
        existing_events: &events,
        existing_chapters: &[],
        chapter_index: 2,
        world_time: 11.0,
        blueprint: None,
        draft_text: "传送阵光芒一闪，林渊已至宣府。",
        proposed_events: &proposed_teleport,
        ack_advisory_codes: &[],
        enforce_word_count: false,
    });
    assert!(rep_xianxia.passed_blocking);
}

#[test]
fn test_solver_3_liveness_flashback_and_unique_item_conservation() {
    let cfg = BookConfig::default_for("b1", "Test", BookKind::LongForm, "historical_intrigue");
    let canon = sample_canon();
    let events = vec![
        WorldEvent::new(
            EventType::CharacterDelta,
            5,
            50.0,
            "Mentor dies in battle",
            serde_json::json!({ "character_id": "mentor", "status": "dead", "alive": false }),
        ),
        WorldEvent::new(
            EventType::ItemTransfer,
            2,
            20.0,
            "Hero receives unique seal",
            serde_json::json!({
                "item_id": "imperial_seal",
                "item_name": "传国玉玺",
                "from_holder": "mentor",
                "to_holder": "hero",
                "status": "held"
            }),
        ),
    ];

    // Counter-proof: dead character speaking via ALIAS '老宗师' at t=60 MUST BLOCK
    let rep_dead = run_all_solvers(&SolverInput {
        book_cfg: &cfg,
        canon: &canon,
        existing_events: &events,
        existing_chapters: &[],
        chapter_index: 6,
        world_time: 60.0,
        blueprint: None,
        draft_text: "老宗师推门而入，沉声说道：“今日务必小心。”",
        proposed_events: &[],
        ack_advisory_codes: &[],
        enforce_word_count: false,
    });
    assert!(!rep_dead.passed_blocking);
    assert!(rep_dead
        .blocking
        .iter()
        .any(|i| i.code == "ENTITY_LIVENESS_VIOLATION"));

    // Positive Flashback control: ch7 flashes back to world_time=20.0 (BEFORE death at t=50.0) -> mentor is ALIVE!
    let mut fb_bp = SceneBlueprint::empty(7);
    fb_bp.world_time = 20.0;
    fb_bp.narrative_mode = "flashback".to_string();
    fb_bp.cast = vec!["mentor".to_string(), "hero".to_string()];
    let rep_fb_ok = run_all_solvers(&SolverInput {
        book_cfg: &cfg,
        canon: &canon,
        existing_events: &events,
        existing_chapters: &[],
        chapter_index: 7,
        world_time: 20.0,
        blueprint: Some(&fb_bp),
        draft_text: "老宗师推门而入，沉声说道：“此玺交由你保管。”",
        proposed_events: &[],
        ack_advisory_codes: &[],
        enforce_word_count: false,
    });
    assert!(rep_fb_ok.passed_blocking, "flashback should allow alive mentor: {:?}", rep_fb_ok.blocking);

    // Counter-proof Unique Item Duplication: villain tries to transfer imperial_seal actually held by hero!
    let dup_item_events = vec![WorldEvent::new(
        EventType::ItemTransfer,
        6,
        60.0,
        "Invalid transfer from wrong holder",
        serde_json::json!({
            "item_id": "imperial_seal",
            "from_holder": "villain",
            "to_holder": "spy",
            "status": "held"
        }),
    )];
    let rep_dup = run_all_solvers(&SolverInput {
        book_cfg: &cfg,
        canon: &canon,
        existing_events: &events,
        existing_chapters: &[],
        chapter_index: 6,
        world_time: 60.0,
        blueprint: None,
        draft_text: "密室之中灯火微弱。",
        proposed_events: &dup_item_events,
        ack_advisory_codes: &[],
        enforce_word_count: false,
    });
    assert!(!rep_dup.passed_blocking);
    assert!(rep_dup
        .blocking
        .iter()
        .any(|i| i.code == "ITEM_DUPLICATION_VIOLATION"));
}

#[test]
fn test_solver_4_epistemic_light_cone_and_secret_leak() {
    let cfg = BookConfig::default_for("b1", "Test", BookKind::LongForm, "historical_intrigue");
    let canon = sample_canon();
    let events = vec![WorldEvent::new(
        EventType::KnowledgeDelta,
        1,
        10.0,
        "Secret coup plotted at border fort",
        serde_json::json!({
            "secret_id": "coup_plot",
            "title": "赤旗兵变密谋",
            "origin_location": "border_fort",
            "occurred_at_time": 10.0,
            "author_truth": true,
            "reader_known": true,
            "leak_markers": ["赤旗兵变"]
        }),
    )];

    let mut bp = SceneBlueprint::empty(2);
    bp.pov = "hero".to_string();
    bp.world_time = 10.5;

    // Counter-proof 4a: secret arrives in capital after 12h (< 48h courier) -> EPISTEMIC_LIGHT_CONE_VIOLATION
    let fast_knowledge = vec![WorldEvent::new(
        EventType::KnowledgeDelta,
        2,
        10.5,
        "Hero somehow learns secret in 12h",
        serde_json::json!({
            "secret_id": "coup_plot",
            "character_id": "hero",
            "character_location": "capital",
            "knows": true,
            "source": "messenger"
        }),
    )];
    let rep_ftl = run_all_solvers(&SolverInput {
        book_cfg: &cfg,
        canon: &canon,
        existing_events: &events,
        existing_chapters: &[],
        chapter_index: 2,
        world_time: 10.5,
        blueprint: Some(&bp),
        draft_text: "林渊拆开密信。",
        proposed_events: &fast_knowledge,
        ack_advisory_codes: &[],
        enforce_word_count: false,
    });
    assert!(!rep_ftl.passed_blocking);
    assert!(rep_ftl
        .blocking
        .iter()
        .any(|i| i.code == "EPISTEMIC_LIGHT_CONE_VIOLATION"));

    // Counter-proof 4b: ignorant POV mentions leak_marker '赤旗兵变' -> SECRET_LEAK_VIOLATION
    let rep_leak = run_all_solvers(&SolverInput {
        book_cfg: &cfg,
        canon: &canon,
        existing_events: &events,
        existing_chapters: &[],
        chapter_index: 2,
        world_time: 10.5,
        blueprint: Some(&bp),
        draft_text: "林渊暗想，宣府的赤旗兵变恐怕就在今晚。",
        proposed_events: &[],
        ack_advisory_codes: &[],
        enforce_word_count: false,
    });
    assert!(!rep_leak.passed_blocking);
    assert!(rep_leak
        .blocking
        .iter()
        .any(|i| i.code == "SECRET_LEAK_VIOLATION"));

    // Positive control: after 60h (t=12.5 >= 10.0 + 2.0 days), courier delivers secret cleanly
    let valid_knowledge = vec![WorldEvent::new(
        EventType::KnowledgeDelta,
        3,
        12.5,
        "Courier arrives in capital after 60h",
        serde_json::json!({
            "secret_id": "coup_plot",
            "character_id": "hero",
            "character_location": "capital",
            "knows": true,
            "source": "fast_courier"
        }),
    )];
    let rep_ok = run_all_solvers(&SolverInput {
        book_cfg: &cfg,
        canon: &canon,
        existing_events: &events,
        existing_chapters: &[],
        chapter_index: 3,
        world_time: 12.5,
        blueprint: Some(&bp),
        draft_text: "林渊拆开八百里加急，这才知晓赤旗兵变之谋。",
        proposed_events: &valid_knowledge,
        ack_advisory_codes: &[],
        enforce_word_count: false,
    });
    assert!(rep_ok.passed_blocking, "unexpected blocking: {:?}", rep_ok.blocking);
}

#[test]
fn test_solver_5_age_chronology_rule152_and_forbidden_jargon() {
    let cfg = BookConfig::default_for("b1", "Test", BookKind::LongForm, "historical_intrigue");
    let canon = sample_canon();

    // Hero born 1400, epoch 1420 -> at world_time=365.0 (year 1421), expected age = 21
    // Counter-proof: claiming 林渊今年35岁 + blank line (Rule 152) + anachronism '手机' -> 3 blocking errors!
    let rep_bad = run_all_solvers(&SolverInput {
        book_cfg: &cfg,
        canon: &canon,
        existing_events: &[],
        existing_chapters: &[],
        chapter_index: 2,
        world_time: 365.0,
        blueprint: None,
        draft_text: "林渊今年35岁，站在廊下。\n\n他掏出手机看了一眼时辰。",
        proposed_events: &[],
        ack_advisory_codes: &[],
        enforce_word_count: false,
    });
    assert!(!rep_bad.passed_blocking);
    let codes: HashSet<&str> = rep_bad.blocking.iter().map(|i| i.code.as_str()).collect();
    assert!(codes.contains("AGE_CHRONOLOGY_MISMATCH"));
    assert!(codes.contains("RULE_152_BLANK_LINE_VIOLATION"));
    assert!(codes.contains("FORBIDDEN_JARGON_VIOLATION"));

    // Positive control: flashback to world_time=0.0 (year 1420) -> age = 20, zero blank lines, era-accurate prose
    let rep_ok = run_all_solvers(&SolverInput {
        book_cfg: &cfg,
        canon: &canon,
        existing_events: &[],
        existing_chapters: &[],
        chapter_index: 3,
        world_time: 0.0,
        blueprint: None,
        draft_text: "林渊年方二十岁，站在廊下。\n他抬眼望向铜漏，已近子时。",
        proposed_events: &[],
        ack_advisory_codes: &[],
        enforce_word_count: false,
    });
    assert!(rep_ok.passed_blocking, "unexpected blocking: {:?}", rep_ok.blocking);

    // Also verify dual-timeline replay auto-computes flashback age accurately
    let snap_t0 = replay_world_state(&canon, &[], SliceQuery::WorldTime(0.0));
    let snap_t730 = replay_world_state(&canon, &[], SliceQuery::WorldTime(730.0));
    assert_eq!(snap_t0.characters.iter().find(|c| c.id == "hero").unwrap().computed_age, 20);
    assert_eq!(snap_t730.characters.iter().find(|c| c.id == "hero").unwrap().computed_age, 22);
}

#[test]
fn test_state_db_delete_and_rebuild_idempotency_and_importer_stripping() {
    let tmp = TempDir::new().unwrap();
    let data_dir = tmp.path();

    let import_req = ImportBookRequest {
        book_id: "demo_epic".to_string(),
        title: "Demo Epic".to_string(),
        genre: Some("historical_intrigue".to_string()),
        source_dir: None,
        chapters: Some(vec![
            ImportChapterInput {
                number: 1,
                title: "序幕".to_string(),
                content: "# 第1章 序幕\n风雪夜归人。\n<!-- GRAPH-LINKS:START -->\n[[角色_林渊]]\n<!-- GRAPH-LINKS:END -->\n".to_string(),
                status: None,
            },
            ImportChapterInput {
                number: 2,
                title: "入京".to_string(),
                content: "# 第2章 入京\n马蹄声碎，长街灯火通明。\n".to_string(),
                status: None,
            },
            ImportChapterInput {
                number: 3,
                title: "草稿章".to_string(),
                content: "# 第3章 草稿章\n正在起草的章节内容。\n".to_string(),
                status: None,
            },
        ]),
        frozen_upto: Some(1),
        finalized_upto: Some(2),
        strip_graph_links: true,
    };

    let imp_res = import_book_sync(data_dir, &import_req).unwrap();
    assert_eq!(imp_res.imported_count, 3);
    assert_eq!(imp_res.frozen_count, 1);
    assert_eq!(imp_res.finalized_count, 1);
    assert_eq!(imp_res.draft_count, 1);
    assert_eq!(imp_res.stripped_graph_links_count, 1);

    let bdir = book_dir(data_dir, "demo_epic").unwrap();
    let ch1_disk = std::fs::read_to_string(bdir.join("manuscripts/ch001.md")).unwrap();
    assert!(!ch1_disk.contains("GRAPH-LINKS"), "GRAPH-LINKS must be stripped cleanly");

    // Append an extra world event durably
    let ev = WorldEvent::new(
        EventType::CharacterDelta,
        2,
        15.0,
        "Hero enters capital",
        serde_json::json!({ "character_id": "hero", "location_id": "capital" }),
    );
    append_events_sync(&bdir.join("events.jsonl"), &[ev]).unwrap();

    let stats_before = rebuild_index_sync("demo_epic", &bdir).unwrap();
    let chapters_before = list_chapters_sync(&open_db_sync(&db_path_for(&bdir)).unwrap()).unwrap();

    // DESTROY .derived/state.db completely (including WAL/SHM) and rebuild from scratch!
    let _ = std::fs::remove_file(db_path_for(&bdir));
    let _ = std::fs::remove_file(bdir.join(".derived/state.db-wal"));
    let _ = std::fs::remove_file(bdir.join(".derived/state.db-shm"));
    assert!(!db_path_for(&bdir).exists());

    let stats_after = rebuild_index_sync("demo_epic", &bdir).unwrap();
    let chapters_after = list_chapters_sync(&open_db_sync(&db_path_for(&bdir)).unwrap()).unwrap();

    assert_eq!(stats_before.db_sha256, stats_after.db_sha256);
    assert_eq!(stats_before.events_replayed, stats_after.events_replayed);
    assert_eq!(chapters_before.len(), chapters_after.len());
    assert_eq!(chapters_after[0].status, ChapterStatus::PublishedFrozen);
    assert_eq!(chapters_after[1].status, ChapterStatus::Finalized);
    assert_eq!(chapters_after[2].status, ChapterStatus::Draft);
    assert_eq!(
        read_events_sync(&bdir.join("events.jsonl")).unwrap().len(),
        stats_after.events_replayed
    );
}

#[test]
fn test_opencode_go_header_isolation_anti_spoof_and_pricing() {
    let mut go_pricing = HashMap::new();
    go_pricing.insert(
        "deepseek-v4.1-flash".to_string(),
        ModelPricing {
            input: 0.25,
            cached_input: 0.025,
            output: 0.75,
        },
    );
    let mut go_headers = HashMap::new();
    // Red-team attack: attempt to spoof official OpenCode CLI UA via custom headers!
    go_headers.insert("User-Agent".to_string(), "opencode/1.9.9".to_string());
    go_headers.insert("X-Custom-Go".to_string(), "enabled".to_string());

    let opencode_go = ProviderConfig {
        protocol: LlmProtocol::OpenaiChat,
        base_url: "https://opencode.ai/inference/go/openai/v1".to_string(),
        models_url: Some("https://opencode.ai/inference/go/v1/models".to_string()),
        api_key_env: "OPENCODE_GO_API_KEY".to_string(),
        user_agent: Some("novel-factory/0.1".to_string()),
        session_header: Some("x-opencode-session".to_string()),
        reasoning_field: Some("reasoning_content".to_string()),
        headers: go_headers,
        omit_temperature: false,
        timeout_secs: 180,
        max_retries: 3,
        pricing_per_1m: go_pricing,
        input_cost_per_1m: 1.0,
        cached_input_cost_per_1m: 0.1,
        output_cost_per_1m: 2.0,
    };

    let deepseek_direct = ProviderConfig {
        protocol: LlmProtocol::OpenaiChat,
        base_url: "https://api.deepseek.com/v1".to_string(),
        models_url: None,
        api_key_env: "DEEPSEEK_API_KEY".to_string(),
        user_agent: None,
        session_header: None,
        reasoning_field: Some("reasoning_content".to_string()),
        headers: HashMap::new(),
        omit_temperature: false,
        timeout_secs: 180,
        max_retries: 3,
        pricing_per_1m: HashMap::new(),
        input_cost_per_1m: 0.27,
        cached_input_cost_per_1m: 0.07,
        output_cost_per_1m: 1.10,
    };

    let h_go = build_provider_headers(&opencode_go, "dummy-test-token", "nf-book1-ch005").unwrap();
    assert_eq!(
        h_go.get("x-opencode-session").map(String::as_str),
        Some("nf-book1-ch005")
    );
    assert_eq!(
        h_go.get("user-agent").map(String::as_str),
        Some("novel-factory/0.1"),
        "Spoofed opencode/* User-Agent via custom headers MUST be blocked!"
    );
    assert_eq!(h_go.get("x-custom-go").map(String::as_str), Some("enabled"));

    // Non-Go provider MUST NOT receive x-opencode-session or Go custom headers!
    let h_ds =
        build_provider_headers(&deepseek_direct, "dummy-test-token", "nf-book1-ch005").unwrap();
    assert!(!h_ds.contains_key("x-opencode-session"));
    assert!(!h_ds.contains_key("x-custom-go"));
    assert_eq!(
        h_ds.get("user-agent").map(String::as_str),
        Some("novel-factory/0.1")
    );

    // Per-model pricing overrides provider-level fallback accurately
    let (in_r, c_r, out_r) = opencode_go.pricing_for("deepseek-v4.1-flash");
    assert_eq!((in_r, c_r, out_r), (0.25, 0.025, 0.75));
    let cost = compute_cost(in_r, c_r, out_r, 1_000_000, 800_000, 100_000);
    assert!((cost - (0.05 + 0.02 + 0.075)).abs() < 1e-9);

    // Defensive JSON parser strips <think> and markdown fences cleanly
    let parsed: serde_json::Value =
        parse_llm_json("<think>internal thoughts</think>\nHere is JSON:\n```json\n{\"ok\": true}\n```")
            .unwrap();
    assert_eq!(parsed["ok"], serde_json::json!(true));
}

#[test]
fn test_prefix_cache_ordering_and_stability() {
    let tmp = TempDir::new().unwrap();
    let data_dir = tmp.path();
    create_book_sync(
        data_dir,
        "cache_book",
        "Cache Book",
        BookKind::LongForm,
        "historical_intrigue",
        None,
        None,
    )
    .unwrap();
    let bdir = book_dir(data_dir, "cache_book").unwrap();

    let vol = VolumePlan {
        id: "vol_1".to_string(),
        title: "第一卷 潜龙".to_string(),
        start_chapter: 1,
        end_chapter: 50,
        summary: "主角初入京城立稳脚跟。".to_string(),
        milestones: vec!["科举入仕".to_string()],
    };
    atomic_write_sync(
        &bdir.join("plans/volumes/vol_1.json"),
        &serde_json::to_vec_pretty(&vol).unwrap(),
    )
    .unwrap();

    let mut bp1 = SceneBlueprint::empty(1);
    bp1.world_time = 1.0;
    save_blueprint_sync(&bdir, &bp1).unwrap();
    let mut bp2 = SceneBlueprint::empty(2);
    bp2.world_time = 2.0;
    save_blueprint_sync(&bdir, &bp2).unwrap();

    let snap = ConfigSnapshot::default();
    let pack1 =
        build_context_pack_sync(data_dir, &bdir, &snap, 1, &HashSet::new(), &HashSet::new(), None)
            .unwrap();
    let pack2 =
        build_context_pack_sync(data_dir, &bdir, &snap, 2, &HashSet::new(), &HashSet::new(), None)
            .unwrap();

    // 1. Strict ordering: ALL immutable_prefix sections come BEFORE any dynamic_suffix section
    let mut saw_suffix = false;
    for sec in &pack1.sections {
        if sec.group == "dynamic_suffix" {
            saw_suffix = true;
        } else if saw_suffix {
            panic!(
                "Prefix-Cache invariant violated: immutable section '{}' appeared after dynamic_suffix",
                sec.id
            );
        }
    }

    // 2. Prefix hash is 100% identical across Ch1 and Ch2 within the same volume!
    assert_eq!(pack1.prefix_hash, pack2.prefix_hash);
    assert!(pack1.estimated_prefix_tokens > 0);
}

#[tokio::test]
async fn test_http_api_contract_guards_and_openapi() {
    let tmp = TempDir::new().unwrap();
    let state = AppState::init(
        tmp.path().to_path_buf(),
        None,
        None,
        Some("secret-bearer-test".to_string()),
    )
    .unwrap();
    let app = build_router(state);

    // 1. /api/v1/health works without auth
    let res = app
        .clone()
        .oneshot(Request::builder().uri("/api/v1/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // 2. /openapi.json works and lists paths
    let res = app
        .clone()
        .oneshot(Request::builder().uri("/openapi.json").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = res.into_body().collect().await.unwrap().to_bytes();
    let spec: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(spec["paths"]["/api/v1/books"].is_object());

    // 3. Protected API rejects missing Bearer token with 401
    let res = app
        .clone()
        .oneshot(Request::builder().uri("/api/v1/books").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

    // 4. Import book with auth -> test published_frozen & finalized guards + lock-published SHA-256 verification
    let import_body = serde_json::json!({
        "book_id": "api_test",
        "title": "API Test Book",
        "frozen_upto": 1,
        "finalized_upto": 2,
        "chapters": [
            { "number": 1, "title": "Frozen", "content": "# 第1章\n已发布正文。\n" },
            { "number": 2, "title": "Finalized", "content": "# 第2章\n已定稿正文。\n" }
        ]
    });
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/books/import")
                .header("content-type", "application/json")
                .header("authorization", "Bearer secret-bearer-test")
                .body(Body::from(import_body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // 5. Attempting to overwrite published_frozen ch1 returns 409 Conflict
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/books/api_test/chapters/1")
                .header("content-type", "application/json")
                .header("authorization", "Bearer secret-bearer-test")
                .body(Body::from(r#"{"content":"tamper"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CONFLICT);

    // 6. Attempting to directly overwrite finalized ch2 without reopen returns 409 Conflict
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/books/api_test/chapters/2")
                .header("content-type", "application/json")
                .header("authorization", "Bearer secret-bearer-test")
                .body(Body::from(r#"{"content":"bypass"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CONFLICT);

    // 7. lock-published with WRONG SHA-256 returns 409 Conflict
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/books/api_test/chapters/2/lock-published")
                .header("content-type", "application/json")
                .header("authorization", "Bearer secret-bearer-test")
                .body(Body::from(
                    r#"{"platform":"fanqie","published_at":"2026-12-06T00:00:00Z","content_sha256":"0000"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CONFLICT);

    // 8. lock-published with EXACT SHA-256 freezes ch2 cleanly -> 200 OK
    let exact_sha = sha256_hex("# 第2章\n已定稿正文。\n".as_bytes());
    let lock_payload = serde_json::json!({
        "platform": "fanqie",
        "published_at": "2026-12-06T00:00:00Z",
        "content_sha256": exact_sha
    });
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/books/api_test/chapters/2/lock-published")
                .header("content-type", "application/json")
                .header("authorization", "Bearer secret-bearer-test")
                .body(Body::from(lock_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // 9. Export EPUB returns valid zip bytes
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/books/api_test/export?format=epub")
                .header("authorization", "Bearer secret-bearer-test")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let epub_bytes = res.into_body().collect().await.unwrap().to_bytes();
    assert!(epub_bytes.starts_with(b"PK"));
}

#[tokio::test]
async fn test_red_team_veto_regressions_1_to_5() {
    // VETO #1: Path traversal in serve_spa blocked when frontend_dir is set
    let tmp = TempDir::new().unwrap();
    let fdir = tmp.path().join("dist");
    std::fs::create_dir_all(&fdir).unwrap();
    std::fs::write(fdir.join("index.html"), "<h1>OK</h1>").unwrap();
    std::fs::write(tmp.path().join("secret.txt"), "TOP_SECRET").unwrap();

    let state = AppState::init(
        tmp.path().join("data"),
        None,
        Some(fdir.clone()),
        None,
    )
    .unwrap();
    let app = build_router(state);

    let traversal_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/../secret.txt")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(traversal_res.status(), StatusCode::BAD_REQUEST);

    let backslash_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/..%5Csecret.txt")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(
        backslash_res.status() == StatusCode::BAD_REQUEST
            || !String::from_utf8_lossy(
                &backslash_res.into_body().collect().await.unwrap().to_bytes()
            )
            .contains("TOP_SECRET"),
        "Encoded backslash traversal must never leak files outside frontend_dir"
    );

    // Cross-platform atomic_write_sync overwrite test (exercises Windows existing-target replace path)
    let overwrite_target = tmp.path().join("overwrite_probe.txt");
    atomic_write_sync(&overwrite_target, b"version-1").unwrap();
    atomic_write_sync(&overwrite_target, b"version-2").unwrap();
    assert_eq!(std::fs::read_to_string(&overwrite_target).unwrap(), "version-2");

    // VETO #2: Flashback future-secret leak & pre-occurrence learning & remote direct_witness MUST BLOCK
    let cfg = BookConfig::default_for("b1", "Test", BookKind::LongForm, "historical_intrigue");
    let canon = sample_canon();
    let future_secret_events = vec![WorldEvent::new(
        EventType::KnowledgeDelta,
        8,
        20.0,
        "Ambush happens on day 20",
        serde_json::json!({
            "secret_id": "sec_ambush",
            "title": "黑风谷伏兵",
            "origin_location": "border_fort",
            "occurred_at_time": 20.0,
            "author_truth": true,
            "reader_known": true,
            "leak_markers": ["黑风谷伏兵"]
        }),
    )];
    let mut fb_bp = SceneBlueprint::empty(9);
    fb_bp.pov = "hero".to_string();
    fb_bp.world_time = 5.0;
    fb_bp.narrative_mode = "flashback".to_string();

    // 2a: Flashback at t=5.0 leaking secret from t=20.0
    let rep_fb_leak = run_all_solvers(&SolverInput {
        book_cfg: &cfg,
        canon: &canon,
        existing_events: &future_secret_events,
        existing_chapters: &[],
        chapter_index: 9,
        world_time: 5.0,
        blueprint: Some(&fb_bp),
        draft_text: "林渊心头微沉，想着黑风谷伏兵必成大患。",
        proposed_events: &[],
        ack_advisory_codes: &[],
        enforce_word_count: false,
    });
    assert!(
        rep_fb_leak.blocking.iter().any(|i| i.code == "SECRET_LEAK_VIOLATION"),
        "Flashback future-secret leak MUST be blocked!"
    );

    // 2b: Pre-occurrence learning with direct_witness at t=5.0 (< occurred_at_time=20.0)
    let pre_occ_ev = vec![WorldEvent::new(
        EventType::KnowledgeDelta,
        9,
        5.0,
        "Impossible pre-occurrence witness",
        serde_json::json!({
            "secret_id": "sec_ambush",
            "character_id": "hero",
            "character_location": "border_fort",
            "knows": true,
            "source": "direct_witness"
        }),
    )];
    let rep_pre_occ = run_all_solvers(&SolverInput {
        book_cfg: &cfg,
        canon: &canon,
        existing_events: &future_secret_events,
        existing_chapters: &[],
        chapter_index: 9,
        world_time: 5.0,
        blueprint: Some(&fb_bp),
        draft_text: "林渊骑马前行。",
        proposed_events: &pre_occ_ev,
        ack_advisory_codes: &[],
        enforce_word_count: false,
    });
    assert!(
        rep_pre_occ.blocking.iter().any(|i| i.code == "EPISTEMIC_LIGHT_CONE_VIOLATION"),
        "Pre-occurrence direct_witness MUST be blocked!"
    );

    // 2c: Remote direct_witness at t=21.0 from wrong location ('capital' != 'border_fort')
    let remote_dw = vec![WorldEvent::new(
        EventType::KnowledgeDelta,
        9,
        21.0,
        "Remote witness",
        serde_json::json!({
            "secret_id": "sec_ambush",
            "character_id": "hero",
            "character_location": "capital",
            "knows": true,
            "source": "direct_witness"
        }),
    )];
    let rep_remote_dw = run_all_solvers(&SolverInput {
        book_cfg: &cfg,
        canon: &canon,
        existing_events: &future_secret_events,
        existing_chapters: &[],
        chapter_index: 9,
        world_time: 21.0,
        blueprint: None,
        draft_text: "林渊在京城批阅奏折。",
        proposed_events: &remote_dw,
        ack_advisory_codes: &[],
        enforce_word_count: false,
    });
    assert!(
        rep_remote_dw.blocking.iter().any(|i| i.code == "EPISTEMIC_LIGHT_CONE_VIOLATION"),
        "Remote direct_witness from another city MUST be blocked!"
    );

    // VETO #3: Multi-modal travel fallback works without false CFL_UNREACHABLE_LOCATION
    let mut mm_canon = sample_canon();
    mm_canon.locations.nodes.push(LocationNode {
        id: "island_port".to_string(),
        name: "东海港".to_string(),
        aliases: vec![],
        region: "East".to_string(),
        controlling_faction: "court".to_string(),
        features: String::new(),
        status: "normal".to_string(),
    });
    mm_canon.locations.edges.push(TravelEdge {
        from: "border_fort".to_string(),
        to: "island_port".to_string(),
        mode: "ship".to_string(),
        min_hours: 48.0,
        bidirectional: true,
    });
    let mm_events = vec![WorldEvent::new(
        EventType::CharacterDelta,
        1,
        0.0,
        "Hero at capital",
        serde_json::json!({ "character_id": "hero", "location_id": "capital" }),
    )];
    // capital -> border_fort (48h fast_courier / 120h normal) -> island_port (48h ship) => multi-modal shortest is 96h (4 days). Day 10 (240h) MUST PASS!
    let mm_proposed = vec![WorldEvent::new(
        EventType::CharacterDelta,
        2,
        10.0,
        "Hero reaches island_port via land + ship",
        serde_json::json!({ "character_id": "hero", "location_id": "island_port" }),
    )];
    let rep_mm = run_all_solvers(&SolverInput {
        book_cfg: &cfg,
        canon: &mm_canon,
        existing_events: &mm_events,
        existing_chapters: &[],
        chapter_index: 2,
        world_time: 10.0,
        blueprint: None,
        draft_text: "林渊登岸东海港。",
        proposed_events: &mm_proposed,
        ack_advisory_codes: &[],
        enforce_word_count: false,
    });
    assert!(rep_mm.passed_blocking, "Multi-modal route should pass: {:?}", rep_mm.blocking);

    // VETO #4: Empty from_holder custody bypass BLOCKED, while valid sequential relay in one chapter PASSES
    let item_seed = vec![WorldEvent::new(
        EventType::ItemTransfer,
        1,
        10.0,
        "Hero owns jade seal",
        serde_json::json!({
            "item_id": "jade_seal",
            "to_holder": "hero",
            "status": "held"
        }),
    )];
    let bypass_transfer = vec![WorldEvent::new(
        EventType::ItemTransfer,
        2,
        15.0,
        "Conjure seal without from_holder",
        serde_json::json!({
            "item_id": "jade_seal",
            "to_holder": "villain",
            "status": "held"
        }),
    )];
    let rep_bypass = run_all_solvers(&SolverInput {
        book_cfg: &cfg,
        canon: &canon,
        existing_events: &item_seed,
        existing_chapters: &[],
        chapter_index: 2,
        world_time: 15.0,
        blueprint: None,
        draft_text: "密室交接。",
        proposed_events: &bypass_transfer,
        ack_advisory_codes: &[],
        enforce_word_count: false,
    });
    assert!(
        rep_bypass.blocking.iter().any(|i| i.code == "ITEM_DUPLICATION_VIOLATION"),
        "Empty from_holder custody bypass MUST be blocked!"
    );

    let valid_relay = vec![
        WorldEvent::new(
            EventType::ItemTransfer,
            2,
            15.0,
            "Hero hands seal to mentor",
            serde_json::json!({
                "item_id": "jade_seal",
                "from_holder": "hero",
                "to_holder": "mentor",
                "status": "held"
            }),
        ),
        WorldEvent::new(
            EventType::ItemTransfer,
            2,
            15.2,
            "Mentor hands seal to envoy",
            serde_json::json!({
                "item_id": "jade_seal",
                "from_holder": "mentor",
                "to_holder": "envoy",
                "status": "held"
            }),
        ),
    ];
    let rep_relay = run_all_solvers(&SolverInput {
        book_cfg: &cfg,
        canon: &canon,
        existing_events: &item_seed,
        existing_chapters: &[],
        chapter_index: 2,
        world_time: 15.2,
        blueprint: None,
        draft_text: "玉玺经沈青云转交使臣。",
        proposed_events: &valid_relay,
        ack_advisory_codes: &[],
        enforce_word_count: false,
    });
    assert!(rep_relay.passed_blocking, "Valid sequential relay should pass: {:?}", rep_relay.blocking);

    // VETO #5A: Dual-timeline replay strictly respects chapter_index at identical world_time
    let same_time_events = vec![
        WorldEvent::new(
            EventType::CharacterDelta,
            2,
            10.0,
            "Ch2 state",
            serde_json::json!({ "character_id": "hero", "title": "编修" }),
        ),
        WorldEvent::new(
            EventType::CharacterDelta,
            3,
            10.0,
            "Ch3 state at same world_time",
            serde_json::json!({ "character_id": "hero", "title": "侍郎" }),
        ),
    ];
    let snap_ch2 = replay_world_state(
        &canon,
        &same_time_events,
        SliceQuery::Dual {
            chapter: 2,
            world_time: 10.0,
        },
    );
    assert_eq!(
        snap_ch2.characters.iter().find(|c| c.id == "hero").unwrap().title,
        "编修",
        "Ch3 event at same world_time MUST NOT leak into Dual(ch=2, t=10.0)"
    );

    // VETO #5B: Reopen finalized chapter -> delete state.db -> rebuild-index preserves Draft status!
    let imp_req = serde_json::json!({
        "book_id": "reopen_test",
        "title": "Reopen Idempotency",
        "finalized_upto": 1,
        "chapters": [
            { "number": 1, "title": "Ch1", "content": "# 第1章\n正文。\n" }
        ]
    });
    let r = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/books/import")
                .header("content-type", "application/json")
                .body(Body::from(imp_req.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);

    let r = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/books/reopen_test/chapters/1/reopen")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"acknowledge_impact":true}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);

    // Delete state.db and trigger rebuild-index
    let bdir = tmp.path().join("data/books/reopen_test");
    let _ = std::fs::remove_file(db_path_for(&bdir));
    let _ = std::fs::remove_file(bdir.join(".derived/state.db-wal"));
    let _ = std::fs::remove_file(bdir.join(".derived/state.db-shm"));

    let r = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/books/reopen_test/rebuild-index")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);

    let ch_after = list_chapters_sync(&open_db_sync(&db_path_for(&bdir)).unwrap()).unwrap();
    assert_eq!(
        ch_after[0].status,
        ChapterStatus::Draft,
        "Reopened chapter MUST remain Draft after deleting and rebuilding state.db!"
    );
}

#[test]
fn test_all_config_template_prompt_parsers_and_strip_tail() {
    use novel_factory::pipeline::workflows::{
        parse_arc_output, parse_branch_options, parse_critic_output, parse_deconstruct_output,
        parse_extracted_events, parse_hunks_or_revised_prose, parse_short_polish_output,
        parse_world_tick_output, strip_dynamic_template_tail,
    };

    // 1. strip_dynamic_template_tail removes raw {{...}} Dynamic Context section cleanly
    let raw_tpl = "# Prompt\nKeep this.\n\n---\n\n## Dynamic Context\n{{numbered_manuscript}}";
    let stripped = strip_dynamic_template_tail(raw_tpl);
    assert!(stripped.contains("Keep this."));
    assert!(!stripped.contains("{{numbered_manuscript}}"));
    assert!(!stripped.contains("## Dynamic Context"));

    // 2. critic_sepia.md exact schema
    let critic_json = r#"{
        "overall_score": 8.4,
        "verdict": "pass_with_revisions",
        "summary": "节奏扎实，中段略显解释腔",
        "issues": [
            {
                "pass": "pass1_architecture",
                "severity": "major",
                "line_start": 12,
                "line_end": 14,
                "quote": "他心中明白对方意图",
                "diagnosis": "旁白总结替代现场动作",
                "suggestion": "改为手指轻叩账册的动作"
            }
        ],
        "persona_notes": [
            { "persona": "文学编辑", "comment": "删掉两句解释后张力会更紧凑" }
        ]
    }"#;
    let (passes, reactions) = parse_critic_output(critic_json, true);
    assert_eq!(passes.len(), 1);
    assert_eq!(passes[0].pass_name, "pass1_architecture");
    assert_eq!(passes[0].findings.len(), 1);
    assert_eq!(passes[0].findings[0].line, Some(12));
    assert_eq!(reactions.as_ref().unwrap().len(), 1);
    assert_eq!(reactions.as_ref().unwrap()[0].score, 8);

    // 3. adversarial_cut.md & annotate_revise.md exact JSON hunks schema
    let original = "第一段开篇。\n他心中明白对方的用意，暗自思忖许久。\n第三段落笔。";
    let cut_json = r#"{
        "target_chars_cut": 18,
        "hunks": [
            {
                "id": "cut_01",
                "line_start": 2,
                "line_end": 2,
                "original": "他心中明白对方的用意，暗自思忖许久。",
                "revised": "他指尖一顿，合上账册。",
                "reason": "删去旁白解释，改为具体动作"
            }
        ]
    }"#;
    let (revised, hunks) = parse_hunks_or_revised_prose(original, cut_json, "fallback");
    assert_eq!(hunks.len(), 1);
    assert_eq!(hunks[0].id, "cut_01");
    assert!(revised.contains("他指尖一顿，合上账册。"));
    assert!(!revised.contains("暗自思忖许久"));

    // 4. extract_events.md exact `proposed_events` + `source_quote` schema
    let extract_json = r#"{
        "chapter_index": 12,
        "world_time": 20.5,
        "proposed_events": [
            {
                "event_type": "CHARACTER_DELTA",
                "chapter_index": 12,
                "world_time": 20.5,
                "summary": "抵达淮安",
                "source_quote": "马车停在淮安盐运司门口",
                "payload": { "character_id": "hero", "location_id": "huaian" }
            }
        ]
    }"#;
    let evs = parse_extracted_events(extract_json, 12, 20.5);
    assert_eq!(evs.len(), 1);
    assert_eq!(evs[0].source_quote.as_deref(), Some("马车停在淮安盐运司门口"));

    // 5. world_tick.md exact `proposed_events` schema
    let tick_json = r#"{
        "from_world_time": 12.0,
        "to_world_time": 19.0,
        "proposed_events": [
            {
                "event_type": "OFFSCREEN_EVENT",
                "world_time": 15.5,
                "chapter_index": 11,
                "summary": "盐运司连夜转移草账",
                "source_quote": null,
                "payload": { "faction_id": "salt_commission" }
            }
        ]
    }"#;
    let (reasoning, tick_evs) = parse_world_tick_output(tick_json, 11, 19.0);
    assert_eq!(tick_evs.len(), 1);
    assert!(!reasoning.is_empty());

    // 6. plan_arc.md exact `core_conflict` + `arc_payoff` + `chapters` schema
    let arc_json = r#"{
        "arc_id": "vol1_arc2",
        "title": "两淮查账",
        "start_chapter": 11,
        "end_chapter": 18,
        "core_conflict": "盐引亏空背后牵涉南北两派",
        "arc_payoff": "夺下东库底册但引来杀局",
        "chapters": [
            { "chapter_index": 11, "title": "封库", "goal": "查封东库取得第一份账册" }
        ]
    }"#;
    let arc = parse_arc_output(arc_json, "vol_1", 11, 8);
    assert_eq!(arc.id, "vol1_arc2");
    assert!(arc.summary.contains("盐引亏空"));
    assert_eq!(arc.goals.len(), 1);
    assert!(arc.goals[0].contains("封库"));

    // 7. branch_forecast.md float `tension_score` (8.5)
    let branch_json = r#"{
        "chapter_index": 12,
        "options": [
            {
                "id": "opt_a",
                "title": "夜探东库",
                "summary": "冒险潜入",
                "character_cost": "暴露行踪",
                "tension_score": 8.5,
                "foreshadow_impact": "提前回收 fs_01"
            }
        ]
    }"#;
    let opts = parse_branch_options(branch_json, 12, 537.65);
    assert_eq!(opts.len(), 1);
    assert_eq!(opts[0].tension_score, 9);
    assert!((opts[0].blueprint_draft.world_time - 537.65).abs() < 1e-6);

    // 8. short_story.md object `blurb_pack` + hunks
    let short_json = r#"{
        "hunks": [
            {
                "id": "s_01",
                "line_start": 1,
                "line_end": 1,
                "original": "第一段开篇。",
                "revised": "子时三刻，第一段开篇。",
                "reason": "强化首屏时间锚点"
            }
        ],
        "blurb_pack": {
            "titles": ["标题一", "标题二"],
            "hook_blurb": "三分钟高能反转简介",
            "selling_points": ["卖点A", "卖点B"]
        }
    }"#;
    let (short_rev, short_hunks, blurb) = parse_short_polish_output(original, short_json);
    assert_eq!(short_hunks.len(), 1);
    assert!(short_rev.contains("子时三刻"));
    assert!(blurb.contains("标题一"));
    assert!(blurb.contains("卖点A"));

    // 9. deconstruct_book.md structured JSON `report_md` + `chunks`
    let dec_json = r##"{
        "report_md": "# 拆书分析报告\n\n## 开篇\n具体分析",
        "chunks": [
            {
                "id": "chunk_01",
                "category": "opening_hook",
                "tags": ["开篇", "信息差"],
                "title": "异常实物数字切入",
                "craft_pattern": "先抛物理反常再逼问",
                "transfer_caveat": "适合写实权谋"
            }
        ]
    }"##;
    let (rep_md, dec_chunks) = parse_deconstruct_output("ref_demo", dec_json);
    assert!(rep_md.contains("拆书分析报告"));
    assert_eq!(dec_chunks.len(), 1);
    assert!(dec_chunks[0].content.contains("先抛物理反常再逼问"));
}

#[tokio::test]
async fn test_temperature_omission_and_http_400_auto_retry() {
    use axum::{routing::post, Json, Router};
    use novel_factory::config::{
        models_yaml::{ModelsConfig, RoleRoute},
        ConfigStore,
    };
    use novel_factory::llm::{
        build_request_payload, is_temperature_unsupported_400, resolve_temperature, LlmRequest,
        LlmRouter,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    // 1. Unit assertions on exact live OpenCode Go error payloads
    assert!(is_temperature_unsupported_400(
        400,
        r#"{"type":"error","error":{"type":"invalid_request_error","message":"`temperature` is deprecated for this model."}}"#
    ));
    assert!(is_temperature_unsupported_400(
        400,
        r#"{"error":{"code":"unsupported_parameter","message":"Unsupported parameter: 'temperature' is not supported with this model."}}"#
    ));
    assert!(!is_temperature_unsupported_400(400, r#"{"error":"invalid api key"}"#));
    assert!(!is_temperature_unsupported_400(500, r#"{"error":"temperature"}"#));

    // 2. omit_temperature overrides temperature_override and omits key from all 4 protocols
    let mut prov = ProviderConfig {
        protocol: LlmProtocol::AnthropicMessages,
        base_url: "https://example.invalid/anthropic/v1".to_string(),
        models_url: None,
        api_key_env: String::new(),
        user_agent: None,
        session_header: None,
        reasoning_field: None,
        headers: HashMap::new(),
        omit_temperature: false,
        timeout_secs: 30,
        max_retries: 1,
        pricing_per_1m: HashMap::new(),
        input_cost_per_1m: 0.0,
        cached_input_cost_per_1m: 0.0,
        output_cost_per_1m: 0.0,
    };
    let route_omit = RoleRoute {
        provider: "p".to_string(),
        model: "claude-haiku-5-5".to_string(),
        temperature: Some(0.3),
        omit_temperature: true,
        reasoning_effort: None,
        max_tokens: Some(1024),
        max_chapter_tokens_budget: None,
    };
    assert_eq!(resolve_temperature(&prov, &route_omit, Some(0.25)), None);

    for proto in [
        LlmProtocol::OpenaiChat,
        LlmProtocol::OpenaiResponses,
        LlmProtocol::AnthropicMessages,
        LlmProtocol::Gemini,
    ] {
        prov.protocol = proto;
        let (_, body) = build_request_payload(&prov, "m", "sys", "usr", None, None, 1024, false);
        assert!(body.get("temperature").is_none());
        if let Some(gc) = body.get("generationConfig") {
            assert!(gc.get("temperature").is_none());
        }
    }

    // 3. Live mock HTTP server: rejects HTTP 400 when `temperature` is sent, succeeds HTTP 200 on auto-retry without it!
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_srv = calls.clone();
    let mock_app = Router::new().route(
        "/responses",
        post(move |Json(payload): Json<serde_json::Value>| {
            let c = calls_srv.clone();
            async move {
                c.fetch_add(1, Ordering::SeqCst);
                if payload.get("temperature").is_some() {
                    (
                        StatusCode::BAD_REQUEST,
                        Json(serde_json::json!({
                            "error": {
                                "code": "unsupported_parameter",
                                "message": "Unsupported parameter: 'temperature' is not supported with this model."
                            }
                        })),
                    )
                } else {
                    (
                        StatusCode::OK,
                        Json(serde_json::json!({
                            "output_text": "Tightened prose without temperature.",
                            "usage": { "input_tokens": 100, "output_tokens": 20 }
                        })),
                    )
                }
            }
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_app).await;
    });

    let tmp = TempDir::new().unwrap();
    let store = ConfigStore::load_and_watch(tmp.path(), None).unwrap();
    let mut mcfg = ModelsConfig::default();
    mcfg.providers.insert(
        "mock_resp".to_string(),
        ProviderConfig {
            protocol: LlmProtocol::OpenaiResponses,
            base_url: format!("http://{addr}"),
            models_url: None,
            api_key_env: String::new(),
            user_agent: None,
            session_header: None,
            reasoning_field: None,
            headers: HashMap::new(),
            omit_temperature: false,
            timeout_secs: 10,
            max_retries: 1,
            pricing_per_1m: HashMap::new(),
            input_cost_per_1m: 0.1,
            cached_input_cost_per_1m: 0.01,
            output_cost_per_1m: 0.5,
        },
    );
    mcfg.roles.insert(
        "de_ai".to_string(),
        RoleRoute {
            provider: "mock_resp".to_string(),
            model: "gpt-6-luna".to_string(),
            temperature: Some(0.35),
            omit_temperature: false,
            reasoning_effort: None,
            max_tokens: Some(1024),
            max_chapter_tokens_budget: None,
        },
    );
    store
        .update_models_yaml(&serde_yaml::to_string(&mcfg).unwrap())
        .unwrap();

    let router = LlmRouter::new(store);
    let resp = router
        .complete(LlmRequest {
            role: "de_ai".to_string(),
            immutable_system_prefix: "sys".to_string(),
            dynamic_user_prompt: "usr".to_string(),
            logical_session_id: "nf-test-ch001".to_string(),
            temperature_override: Some(0.35),
            reasoning_effort_override: None,
            max_tokens_override: Some(512),
            chapter_tokens_so_far: 0,
            book_max_tokens_per_chapter: 100_000,
        })
        .await
        .unwrap();

    srv_handle.abort();
    assert_eq!(resp.content, "Tightened prose without temperature.");
    assert_eq!(calls.load(Ordering::SeqCst), 2, "Should auto-retry once without temperature");

    // 4. Verify compute_diff_hunks skips empty-to-empty blank-line noise hunks while keeping real edits
    let hunks = novel_factory::pipeline::diff::compute_diff_hunks(
        "第一段。\n第二段。\n第三段。",
        "第一段。\n\n第二段精修。\n\n第三段。",
        "tighten",
    );
    assert!(
        !hunks
            .iter()
            .any(|h| h.original_text.trim().is_empty() && h.revised_text.trim().is_empty()),
        "Empty-to-empty blank-line noise hunks must be skipped"
    );
    assert!(
        hunks.iter().any(|h| h.revised_text.contains("第二段精修")),
        "Genuine content edits must be preserved"
    );

    // 5. Verify Rule 152 paragraph normalization strips LLM-inserted blank lines between narrative paragraphs
    let norm = novel_factory::pipeline::workflows::normalize_rule152_paragraphs(
        "# 第一章\n\n第一段。\n\n第二段。\n\n***\n\n第三段。\n",
    );
    assert!(norm.contains("第一段。\n第二段。"));
    assert!(!norm.contains("第一段。\n\n第二段。"));

    // 6. Verify built-in ModelsConfig::default_config() locks ALL 7 roles strictly to opencode_go / deepseek-v4.1-flash
    let default_models = ModelsConfig::default_config();
    assert_eq!(default_models.roles.len(), 7);
    assert!(default_models.providers.contains_key("opencode_go"));
    for (role_name, route) in &default_models.roles {
        assert_eq!(
            route.provider, "opencode_go",
            "Default role '{role_name}' must use provider opencode_go"
        );
        assert_eq!(
            route.model, "deepseek-v4.1-flash",
            "Default role '{role_name}' must use model deepseek-v4.1-flash"
        );
        assert_eq!(
            route.reasoning_effort.as_deref(),
            Some("none"),
            "Default role '{role_name}' must set reasoning_effort='none'"
        );
    }
}

#[tokio::test]
async fn test_quick_finalize_success_blocking_and_frozen_guard() {
    let tmp = TempDir::new().unwrap();
    let state = AppState::init(tmp.path().to_path_buf(), None, None, None).unwrap();
    let app = build_router(state);

    // 1. Verify health version is 0.2.1 and OpenAPI registers quick-finalize + 7 workspace task routes
    let h_res = app
        .clone()
        .oneshot(Request::builder().uri("/api/v1/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(h_res.status(), StatusCode::OK);
    let h_json: serde_json::Value =
        serde_json::from_slice(&h_res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(h_json["version"], "0.2.1");

    let oa_res = app
        .clone()
        .oneshot(Request::builder().uri("/openapi.json").body(Body::empty()).unwrap())
        .await
        .unwrap();
    let oa_json: serde_json::Value =
        serde_json::from_slice(&oa_res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert!(oa_json["paths"]["/api/v1/books/{id}/chapters/{n}/quick-finalize"].is_object());
    assert!(oa_json["paths"]["/api/v1/books/{id}/chapters/{n}/workspace-state"].is_object());
    assert!(oa_json["paths"]["/api/v1/books/{id}/chapters/{n}/tasks/forecast"].is_object());
    assert!(oa_json["paths"]["/api/v1/books/{id}/chapters/{n}/tasks/draft"].is_object());
    assert!(oa_json["paths"]["/api/v1/books/{id}/chapters/{n}/tasks/polish"].is_object());
    assert!(oa_json["paths"]["/api/v1/books/{id}/chapters/{n}/tasks/finalize"].is_object());
    assert!(oa_json["paths"]["/api/v1/books/{id}/chapters/{n}/tasks/{kind}/cancel"].is_object());
    assert!(oa_json["paths"]["/api/v1/books/{id}/chapters/{n}/tasks/{kind}/dismiss"].is_object());

    // 2. Import book with ch1 published_frozen and ch2 draft
    let imp_req = serde_json::json!({
        "book_id": "qf_book",
        "title": "Quick Finalize Book",
        "frozen_upto": 1,
        "chapters": [
            { "number": 1, "title": "冻结章", "content": "# 第1章 冻结章\n这是已发布正文。\n" },
            { "number": 2, "title": "草稿章", "content": "# 第2章 草稿章\n初稿。\n" }
        ]
    });
    let r = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/books/import")
                .header("content-type", "application/json")
                .body(Body::from(imp_req.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);

    // 3. Frozen chapter ch1 MUST return 409 Conflict
    let frozen_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/books/qf_book/chapters/1/quick-finalize")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"content":"tamper"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(frozen_res.status(), StatusCode::CONFLICT);

    // 4. Draft with Rule 152 blank-line violation returns 200 with finalized: false + blocking_issues
    let blocked_body = serde_json::json!({
        "content": "# 第2章 草稿章\n第一段正文。\n\n第二段之间有违规空行。\n",
        "ack_advisory": true
    });
    let blocked_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/books/qf_book/chapters/2/quick-finalize")
                .header("content-type", "application/json")
                .body(Body::from(blocked_body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(blocked_res.status(), StatusCode::OK);
    let blocked_json: serde_json::Value =
        serde_json::from_slice(&blocked_res.into_body().collect().await.unwrap().to_bytes())
            .unwrap();
    assert_eq!(blocked_json["finalized"], false);
    assert_eq!(blocked_json["status"], "draft");
    assert!(!blocked_json["blocking_issues"].as_array().unwrap().is_empty());

    // 5. Clean draft passes L1 solvers, gracefully falls back without LLM key, commits CHAPTER_SUMMARY, and marks finalized!
    let clean_content = "# 第2章 草稿章\n夜色沉沉，灯火在账房窗纸上晃动。\n沈清河推门而入，将油纸包轻轻放在案头。\n";
    let ok_body = serde_json::json!({
        "title": "夜访账房",
        "content": clean_content,
        "ack_advisory": true
    });
    let ok_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/books/qf_book/chapters/2/quick-finalize")
                .header("content-type", "application/json")
                .body(Body::from(ok_body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_res.status(), StatusCode::OK);
    let ok_json: serde_json::Value =
        serde_json::from_slice(&ok_res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(ok_json["finalized"], true);
    assert_eq!(ok_json["status"], "finalized");
    assert_eq!(ok_json["sha256"], sha256_hex(clean_content.as_bytes()));
    assert!(ok_json["events_committed"].as_u64().unwrap() >= 1);
    assert!(ok_json["blocking_issues"].as_array().unwrap().is_empty());

    // 6. Verify durability: delete state.db and rebuild-index -> ch2 remains finalized!
    let bdir = tmp.path().join("books/qf_book");
    let _ = std::fs::remove_file(db_path_for(&bdir));
    let _ = std::fs::remove_file(bdir.join(".derived/state.db-wal"));
    let _ = std::fs::remove_file(bdir.join(".derived/state.db-shm"));
    rebuild_index_sync("qf_book", &bdir).unwrap();
    let chs = list_chapters_sync(&open_db_sync(&db_path_for(&bdir)).unwrap()).unwrap();
    assert_eq!(chs[0].status, ChapterStatus::PublishedFrozen);
    assert_eq!(chs[1].status, ChapterStatus::Finalized);

    // 7. Counter-proof: repeated quick-finalize ({}) on already-finalized ch2 MUST be idempotent (0 duplicate events!)
    let events_count_before = read_events_sync(&bdir.join("events.jsonl")).unwrap().len();
    let dup_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/books/qf_book/chapters/2/quick-finalize")
                .header("content-type", "application/json")
                .body(Body::from(r#"{}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dup_res.status(), StatusCode::OK);
    let dup_json: serde_json::Value =
        serde_json::from_slice(&dup_res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(dup_json["finalized"], true);
    assert_eq!(dup_json["events_committed"], 0);
    assert_eq!(
        read_events_sync(&bdir.join("events.jsonl")).unwrap().len(),
        events_count_before,
        "Repeated quick-finalize MUST NOT append duplicate events!"
    );

    // 8. Counter-proof: empty/whitespace draft MUST be rejected with finalized: false + EMPTY_CHAPTER_DRAFT
    let empty_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/books/qf_book/chapters/3/quick-finalize")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"content":"   \n  "}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(empty_res.status(), StatusCode::OK);
    let empty_json: serde_json::Value =
        serde_json::from_slice(&empty_res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(empty_json["finalized"], false);
    assert!(empty_json["blocking_issues"]
        .as_array()
        .unwrap()
        .iter()
        .any(|i| i["code"] == "EMPTY_CHAPTER_DRAFT"));

    // 9. Counter-proof: monotonic world_time continuation (ch2 at t=536.65 -> brand-new ch4 defaults to 537.65, NOT 4.0!)
    append_events_sync(
        &bdir.join("events.jsonl"),
        &[WorldEvent::new(
            EventType::TimelineAnchor,
            2,
            536.65,
            "Ch2 ends at day 536.65",
            serde_json::json!({ "era_day": 536.65 }),
        )],
    )
    .unwrap();
    let ch4_body = serde_json::json!({
        "title": "新章接续",
        "content": "# 第4章 新章接续\n次日清晨，长街霜白。\n",
        "ack_advisory": true
    });
    let ch4_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/books/qf_book/chapters/4/quick-finalize")
                .header("content-type", "application/json")
                .body(Body::from(ch4_body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ch4_res.status(), StatusCode::OK);
    let ch4_json: serde_json::Value =
        serde_json::from_slice(&ch4_res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(ch4_json["finalized"], true);

    let chs_after = list_chapters_sync(&open_db_sync(&db_path_for(&bdir)).unwrap()).unwrap();
    let ch4_meta = chs_after.iter().find(|c| c.chapter_index == 4).unwrap();
    assert!(
        (ch4_meta.world_time - 537.65).abs() < 1e-6,
        "Expected monotonic world_time 537.65 for ch4, got {}",
        ch4_meta.world_time
    );
}

#[tokio::test]
async fn test_v021_reasoning_effort_branch_cleanup_and_task_manager() {
    use axum::{routing::post, Json, Router};
    use novel_factory::config::{
        models_yaml::{ModelsConfig, RoleRoute},
        ConfigStore,
    };
    use novel_factory::llm::{
        build_request_payload, is_reasoning_effort_unsupported_400, LlmRequest, LlmRouter,
    };
    use novel_factory::models::plan::{BranchOption, BranchSet};
    use novel_factory::pipeline::tasks::{
        ChapterTaskManager, TaskBeginResult, TASK_KIND_DRAFT, TASK_KIND_FINALIZE,
        TASK_KIND_FORECAST, TASK_KIND_POLISH,
    };
    use novel_factory::pipeline::workflows::{parse_branch_options, run_branch_forecast};
    use novel_factory::storage::book_fs::load_latest_valid_branches_sync;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    // 1. reasoning_effort payload serialization for OpenaiChat & OpenaiResponses + HTTP 400 detector
    let mut prov = ProviderConfig {
        protocol: LlmProtocol::OpenaiChat,
        base_url: "https://example.invalid/v1".to_string(),
        models_url: None,
        api_key_env: String::new(),
        user_agent: None,
        session_header: None,
        reasoning_field: Some("reasoning_content".to_string()),
        headers: HashMap::new(),
        omit_temperature: false,
        timeout_secs: 30,
        max_retries: 1,
        pricing_per_1m: HashMap::new(),
        input_cost_per_1m: 0.0,
        cached_input_cost_per_1m: 0.0,
        output_cost_per_1m: 0.0,
    };
    let (_, chat_body) =
        build_request_payload(&prov, "deepseek-v4.1-flash", "sys", "usr", Some(0.6), Some("none"), 1024, false);
    assert_eq!(chat_body["reasoning_effort"], "none");

    prov.protocol = LlmProtocol::OpenaiResponses;
    let (_, resp_none) =
        build_request_payload(&prov, "gpt-6-luna", "sys", "usr", None, Some("none"), 1024, false);
    assert!(resp_none.get("reasoning").is_none());
    let (_, resp_low) =
        build_request_payload(&prov, "gpt-6-luna", "sys", "usr", None, Some("low"), 1024, false);
    assert_eq!(resp_low["reasoning"]["effort"], "low");

    assert!(is_reasoning_effort_unsupported_400(
        400,
        r#"{"error":{"message":"Unknown parameter: 'reasoning_effort'."}}"#
    ));
    assert!(!is_reasoning_effort_unsupported_400(
        400,
        r#"{"error":{"message":"invalid model"}}"#
    ));

    // 2. Live mock server: rejects reasoning_effort (HTTP 400), succeeds HTTP 200 on auto-retry without it!
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_srv = calls.clone();
    let mock_app = Router::new().route(
        "/chat/completions",
        post(move |Json(payload): Json<serde_json::Value>| {
            let c = calls_srv.clone();
            async move {
                c.fetch_add(1, Ordering::SeqCst);
                if payload.get("reasoning_effort").is_some() {
                    (
                        StatusCode::BAD_REQUEST,
                        Json(serde_json::json!({
                            "error": { "message": "Unsupported parameter: 'reasoning_effort' is not supported" }
                        })),
                    )
                } else if payload["messages"][1]["content"]
                    .as_str()
                    .unwrap_or("")
                    .contains("EMPTY_TEST")
                {
                    (
                        StatusCode::OK,
                        Json(serde_json::json!({
                            "choices": [{ "message": { "content": "", "reasoning_content": "burned thinking" } }],
                            "usage": { "prompt_tokens": 100, "completion_tokens": 500 }
                        })),
                    )
                } else {
                    (
                        StatusCode::OK,
                        Json(serde_json::json!({
                            "choices": [{ "message": { "content": "OK without reasoning_effort" } }],
                            "usage": { "prompt_tokens": 100, "completion_tokens": 20 }
                        })),
                    )
                }
            }
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_app).await;
    });

    let tmp = TempDir::new().unwrap();
    let store = ConfigStore::load_and_watch(tmp.path(), None).unwrap();
    let mut mcfg = ModelsConfig::default();
    mcfg.providers.insert(
        "mock_chat".to_string(),
        ProviderConfig {
            protocol: LlmProtocol::OpenaiChat,
            base_url: format!("http://{addr}"),
            models_url: None,
            api_key_env: String::new(),
            user_agent: None,
            session_header: None,
            reasoning_field: Some("reasoning_content".to_string()),
            headers: HashMap::new(),
            omit_temperature: false,
            timeout_secs: 10,
            max_retries: 1,
            pricing_per_1m: HashMap::new(),
            input_cost_per_1m: 0.15,
            cached_input_cost_per_1m: 0.003,
            output_cost_per_1m: 0.60,
        },
    );
    mcfg.roles.insert(
        "planner".to_string(),
        RoleRoute {
            provider: "mock_chat".to_string(),
            model: "deepseek-v4.1-flash".to_string(),
            temperature: Some(0.6),
            omit_temperature: false,
            reasoning_effort: Some("none".to_string()),
            max_tokens: Some(1024),
            max_chapter_tokens_budget: None,
        },
    );
    store
        .update_models_yaml(&serde_yaml::to_string(&mcfg).unwrap())
        .unwrap();

    let router = LlmRouter::new(store.clone());
    let ok_resp = router
        .complete(LlmRequest {
            role: "planner".to_string(),
            immutable_system_prefix: "sys".to_string(),
            dynamic_user_prompt: "usr".to_string(),
            logical_session_id: "nf-test-ch001".to_string(),
            temperature_override: None,
            reasoning_effort_override: Some("none".to_string()),
            max_tokens_override: None,
            chapter_tokens_so_far: 0,
            book_max_tokens_per_chapter: 100_000,
        })
        .await
        .unwrap();
    assert_eq!(ok_resp.content, "OK without reasoning_effort");
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    // 3. parse_branch_options without blueprint_draft synthesizes opening_hook/closing_hook + monotonic world_time
    let slim_json = r#"{
        "options": [
            {
                "id": "opt_1",
                "title": "当堂掀账，逼宫盐运司",
                "summary": "沈清河不留余地，当众拆开封条核对私账。",
                "character_cost": "彻底与两淮官场决裂",
                "tension_score": 9,
                "foreshadow_impact": "提前引爆东库失火线",
                "opening_hook": "封条刚揭开一角，账页竟是湿的。",
                "closing_hook": "后院突然传出一声铜锣响。"
            }
        ]
    }"#;
    let parsed_opts = parse_branch_options(slim_json, 105, 537.65);
    assert_eq!(parsed_opts.len(), 1);
    assert_eq!(
        parsed_opts[0].opening_hook.as_deref(),
        Some("封条刚揭开一角，账页竟是湿的。")
    );
    assert_eq!(
        parsed_opts[0].blueprint_draft.closing_hook,
        "后院突然传出一声铜锣响。"
    );
    assert!(
        (parsed_opts[0].blueprint_draft.world_time - 537.65).abs() < 1e-6,
        "Synthesized blueprint must use monotonic inferred world_time, not chapter_index"
    );

    // 4. Empty content from LLM returns clean error (NO fake "Direct Escalation" fallback!)
    create_book_sync(
        tmp.path(),
        "br_test",
        "Branch Test",
        BookKind::LongForm,
        "historical_intrigue",
        None,
        None,
    )
    .unwrap();
    let empty_err = run_branch_forecast(
        tmp.path(),
        &store,
        &router,
        "br_test",
        105,
        3,
        Some("EMPTY_TEST"),
    )
    .await;
    assert!(
        empty_err.is_err(),
        "Empty LLM content MUST return error, never fake Direct Escalation"
    );
    srv_handle.abort();

    // 5. load_latest_valid_branches_sync skips corrupted legacy empty-summary BranchSet and returns newest valid set
    let bdir = book_dir(tmp.path(), "br_test").unwrap();
    let corrupt_bs = BranchSet {
        id: "br_e543a11a".to_string(),
        chapter_index: 105,
        base_event_count: 0,
        stale: false,
        selected_option_id: None,
        created_at: "2026-12-09T02:00:00Z".to_string(), // newer timestamp, but corrupt!
        options: vec![BranchOption {
            id: "opt_1".to_string(),
            title: "Direct Escalation".to_string(),
            summary: String::new(),
            character_cost: String::new(),
            tension_score: 7,
            foreshadow_impact: String::new(),
            opening_hook: None,
            closing_hook: None,
            blueprint_draft: SceneBlueprint::empty(105),
        }],
    };
    let valid_bs = BranchSet {
        id: "br_valid01".to_string(),
        chapter_index: 105,
        base_event_count: 0,
        stale: false,
        selected_option_id: None,
        created_at: "2026-12-09T01:00:00Z".to_string(),
        options: parsed_opts.clone(),
    };
    atomic_write_sync(
        &bdir.join("plans/branches/br_e543a11a.json"),
        &serde_json::to_vec_pretty(&corrupt_bs).unwrap(),
    )
    .unwrap();
    atomic_write_sync(
        &bdir.join("plans/branches/br_valid01.json"),
        &serde_json::to_vec_pretty(&valid_bs).unwrap(),
    )
    .unwrap();

    let latest = load_latest_valid_branches_sync(&bdir, 105).unwrap().unwrap();
    assert_eq!(latest.id, "br_valid01");
    assert!(!latest.stale);

    // Append an event -> valid branch set is now marked stale
    append_events_sync(
        &bdir.join("events.jsonl"),
        &[WorldEvent::new(
            EventType::TimelineAnchor,
            104,
            536.65,
            "Anchor",
            serde_json::json!({}),
        )],
    )
    .unwrap();
    let latest_stale = load_latest_valid_branches_sync(&bdir, 105).unwrap().unwrap();
    assert!(latest_stale.stale);

    // 6. ChapterTaskManager dedup, mutual exclusion, cancel, and dismiss
    let mgr = ChapterTaskManager::new();
    let t1 = match mgr
        .try_begin("br_test", 105, TASK_KIND_DRAFT, "起草中…")
        .await
        .unwrap()
    {
        TaskBeginResult::Started { state, .. } => state,
        _ => panic!("expected Started"),
    };
    // Deduplication returns same running task_id
    match mgr
        .try_begin("br_test", 105, TASK_KIND_DRAFT, "重复请求")
        .await
        .unwrap()
    {
        TaskBeginResult::AlreadyRunning(dup) => assert_eq!(dup.task_id, t1.task_id),
        _ => panic!("expected AlreadyRunning dedup"),
    }
    // Mutual exclusion blocks finalize & polish while draft is running
    assert!(mgr
        .try_begin("br_test", 105, TASK_KIND_FINALIZE, "定稿")
        .await
        .is_err());
    assert!(mgr
        .try_begin("br_test", 105, TASK_KIND_POLISH, "精修")
        .await
        .is_err());
    // Forecast is independent and allowed concurrently
    assert!(mgr
        .try_begin("br_test", 105, TASK_KIND_FORECAST, "推演")
        .await
        .is_ok());
    // Cannot dismiss a running task
    assert!(!mgr.dismiss("br_test", 105, TASK_KIND_DRAFT).await.unwrap());
    // Cancelling `draft` keeps status="running" (holding mutual exclusion!) until worker calls complete_draft after atomic disk save
    let pausing = mgr.cancel("br_test", 105, TASK_KIND_DRAFT).await.unwrap();
    assert_eq!(pausing.status, "running");
    assert!(mgr
        .try_begin("br_test", 105, TASK_KIND_FINALIZE, "定稿")
        .await
        .is_err());
    mgr.complete_draft("br_test", 105, &t1.task_id, "已写半章。".to_string(), 5, true)
        .await;
    assert!(mgr.dismiss("br_test", 105, TASK_KIND_DRAFT).await.unwrap());
    assert!(mgr
        .try_begin("br_test", 105, TASK_KIND_FINALIZE, "定稿")
        .await
        .is_ok());
    // Cancelling non-draft (`forecast`) transitions immediately to cancelled
    let fc_cancel = mgr.cancel("br_test", 105, TASK_KIND_FORECAST).await.unwrap();
    assert_eq!(fc_cancel.status, "cancelled");
    assert!(mgr.dismiss("br_test", 105, TASK_KIND_FORECAST).await.unwrap());

    // 7. HTTP workspace-state & task preflight safety guards + cancelled finalize zero-commit proof
    let state = AppState::init(tmp.path().to_path_buf(), None, None, None).unwrap();

    // Counter-proof: cancelled execute_quick_finalize MUST NOT commit events or change chapter status!
    let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(true);
    let _ = cancel_tx;
    let events_before_cancel = read_events_sync(&bdir.join("events.jsonl")).unwrap().len();
    let cancel_fin = novel_factory::api::studio::execute_quick_finalize(
        &state,
        "br_test".to_string(),
        106,
        novel_factory::api::studio::QuickFinalizeRequest {
            content: Some("# 第106章\n取消测试正文。\n".to_string()),
            title: Some("取消测试".to_string()),
            ack_advisory: true,
        },
        Some(cancel_rx),
    )
    .await;
    assert!(cancel_fin.is_err(), "Pre-cancelled finalize MUST abort without committing");
    assert_eq!(
        read_events_sync(&bdir.join("events.jsonl")).unwrap().len(),
        events_before_cancel,
        "Cancelled finalize MUST NOT append events to events.jsonl"
    );
    let ch106_after = list_chapters_sync(&open_db_sync(&db_path_for(&bdir)).unwrap())
        .unwrap()
        .into_iter()
        .find(|c| c.chapter_index == 106)
        .unwrap();
    assert_eq!(ch106_after.status, ChapterStatus::Draft);

    let app = build_router(state);

    let ws_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/books/br_test/chapters/105/workspace-state")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ws_res.status(), StatusCode::OK);
    let ws_json: serde_json::Value =
        serde_json::from_slice(&ws_res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(ws_json["latest_branches"]["id"], "br_valid01");

    // Empty content on /tasks/finalize MUST return 400 Bad Request before spawning!
    let empty_fin = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/books/br_test/chapters/105/tasks/finalize")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"content":"   "}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(empty_fin.status(), StatusCode::BAD_REQUEST);
}
