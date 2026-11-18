//! Values the deployment files must share with the code and with each other.

use std::net::SocketAddr;
use std::time::Duration;

use open_shen_bootstrap::ServerSection;
use open_shen_game::GameSections;
use open_shen_gate::GateConfig;
use toml::{Table, Value};

const DEV_COMPOSE: &str = include_str!("../../../resources/dev-compose.yml");
const SOLO_COMPOSE: &str = include_str!("../../docker-compose.yml");
const COMPOSE_CONFIG: &str = include_str!("../../../resources/open-shen.compose.toml");
const EXAMPLE_CONFIG: &str = include_str!("../../../resources/open-shen.example.toml");
const CADDYFILE: &str = include_str!("../../../resources/Caddyfile");
const DOCKERIGNORE: &str = include_str!("../../../resources/Dockerfile.dockerignore");
const IMAGE_WORKFLOW: &str = include_str!("../../../.github/workflows/image.yml");
const DISPATCH_ROUTER: &str = include_str!("../../open-shen-dispatch/src/http.rs");

/// Each compose file with the config its servers mount.
const COMPOSE_FILES: [(&str, &str, &str); 2] = [
    ("resources/dev-compose.yml", DEV_COMPOSE, COMPOSE_CONFIG),
    ("src/docker-compose.yml", SOLO_COMPOSE, EXAMPLE_CONFIG),
];
const REGIONAL_BINARIES: [&str; 4] = [
    "open-shen-node",
    "open-shen-dbgate",
    "open-shen-game",
    "open-shen-gate",
];

fn listen_port(config: &str, section: &[&str]) -> u16 {
    let mut value = &Value::Table(config.parse::<Table>().unwrap());
    for key in section {
        value = value
            .get(key)
            .unwrap_or_else(|| panic!("no `{key}` in {section:?}"));
    }
    let listen = value["listen"].as_str().unwrap();
    listen.parse::<SocketAddr>().unwrap().port()
}

/// The lines under the service whose `command` runs `binary`.
fn service_running(compose: &str, binary: &str) -> String {
    let command = format!("command: [\"{binary}\"]");
    services(compose)
        .into_iter()
        .find(|block| block.lines().any(|line| line.trim() == command))
        .unwrap_or_else(|| panic!("no service runs {binary}"))
}

/// Each service under `services:` as the lines below its name, read without a YAML parser.
fn services(compose: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let (mut in_services, mut service_indent) = (false, None);
    for line in compose.lines() {
        let indent = line.len() - line.trim_start().len();
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        if indent == 0 {
            in_services = line == "services:";
        } else if in_services && *service_indent.get_or_insert(indent) == indent {
            blocks.push(String::new());
        } else if in_services && let Some(block) = blocks.last_mut() {
            block.push_str(line);
            block.push('\n');
        }
    }
    blocks
}

/// The all-in-one stage limit and the game's save drain, as `config` sets them.
fn shutdown_bounds(config: &str) -> [Duration; 2] {
    let mut config: Table = config.parse().unwrap();
    let server = config
        .remove("server")
        .unwrap_or(Value::Table(Table::new()));
    let server: ServerSection = server.try_into().unwrap();
    let mut game = match config.remove("game") {
        Some(Value::Table(game)) => game,
        _ => Table::new(),
    };
    let tunnel = Table::from_iter([("listen".to_owned(), Value::from("mem"))]);
    game.entry("tunnel").or_insert(Value::Table(tunnel));
    let game: GameSections = Value::Table(game).try_into().unwrap();
    [
        Duration::from_millis(server.shutdown_timeout_ms),
        Duration::from_millis(game.login_save.save_drain_timeout_ms),
    ]
}

fn grace_periods(compose: &str) -> Vec<Duration> {
    compose
        .lines()
        .filter_map(|line| line.trim().strip_prefix("stop_grace_period: "))
        .map(|grace| Duration::from_secs(grace.strip_suffix('s').unwrap().parse().unwrap()))
        .collect()
}

/// Dispatch's routes as Caddy path matchers: `{region}` becomes `*`, `/healthz` stays with sdk.
fn dispatch_paths() -> Vec<String> {
    let routes: Vec<&str> = DISPATCH_ROUTER
        .lines()
        .filter_map(|line| line.trim().strip_prefix(".route(\"")?.split('"').next())
        .collect();
    let calls = DISPATCH_ROUTER.matches(".route(").count();
    assert_eq!(routes.len(), calls, "a `.route(` call is not on one line");
    routes
        .into_iter()
        .filter(|path| *path != "/healthz")
        .map(|path| match path.split_once("/{") {
            Some((prefix, _)) => format!("{prefix}/*"),
            None => path.to_owned(),
        })
        .collect()
}

fn ignore_patterns() -> Vec<&'static str> {
    DOCKERIGNORE
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect()
}

#[test]
fn compose_files_publish_the_default_gate_port() {
    let port = GateConfig::default().listen.port();
    for (name, compose, config) in COMPOSE_FILES {
        assert_eq!(listen_port(config, &["gate"]), port, "{name}'s config");
        let published = format!("\"{port}:{port}/udp\"");
        assert!(
            compose.contains(&published),
            "{name} does not publish {published}"
        );
    }
}

#[test]
fn the_caddyfile_routes_every_dispatch_path() {
    let matcher = CADDYFILE
        .lines()
        .find_map(|line| line.trim().strip_prefix("@dispatch path "))
        .expect("the Caddyfile names dispatch's paths");
    let matched: Vec<&str> = matcher.split_whitespace().collect();
    let paths = dispatch_paths();
    assert!(!paths.is_empty());
    for path in paths {
        assert!(
            matched.contains(&path.as_str()),
            "{path} is not sent to dispatch"
        );
    }
    let dispatch = listen_port(COMPOSE_CONFIG, &["dispatch", "http"]);
    let sdk = listen_port(COMPOSE_CONFIG, &["sdk", "http"]);
    let upstreams: Vec<&str> = CADDYFILE.lines().map(str::trim).collect();
    assert!(upstreams.contains(&format!("reverse_proxy @dispatch dispatch:{dispatch}").as_str()));
    assert!(upstreams.contains(&format!("reverse_proxy sdk:{sdk}").as_str()));
}

#[test]
fn every_regional_server_health_check_runs_its_own_binary() {
    for binary in REGIONAL_BINARIES {
        let probe = format!("test: [\"CMD\", \"{binary}\", \"--health\"]");
        let service = service_running(DEV_COMPOSE, binary);
        assert!(service.lines().any(|line| line.trim() == probe), "{binary}");
    }
}

#[test]
fn sdk_and_dispatch_health_checks_probe_healthz() {
    for (binary, section) in [("open-shen-sdk", "sdk"), ("open-shen-dispatch", "dispatch")] {
        let port = listen_port(COMPOSE_CONFIG, &[section, "http"]);
        let url = format!("http://127.0.0.1:{port}/healthz");
        let probe = format!("test: [\"CMD\", \"curl\", \"-fsS\", \"{url}\"]");
        let service = service_running(DEV_COMPOSE, binary);
        assert!(service.lines().any(|line| line.trim() == probe), "{binary}");
    }
}

#[test]
fn the_caddyfile_strips_cf_connecting_ip() {
    let strip = "request_header -CF-Connecting-IP";
    assert!(CADDYFILE.lines().any(|line| line.trim() == strip));
}

#[test]
fn stop_grace_period_exceeds_the_shutdown_bounds() {
    for (name, compose, config) in COMPOSE_FILES {
        let graces = grace_periods(compose);
        assert!(!graces.is_empty(), "{name} sets no stop_grace_period");
        for bound in shutdown_bounds(config) {
            for grace in &graces {
                assert!(*grace > bound, "{name}: {grace:?} is not above {bound:?}");
            }
        }
    }
}

#[test]
fn the_dockerignore_keeps_the_committed_keys_and_excludes_databases() {
    let patterns = ignore_patterns();
    for excluded in ["**/*.db", "/keys"] {
        assert!(patterns.contains(&excluded), "{excluded} is not ignored");
    }
    let keys: Vec<&&str> = patterns.iter().filter(|p| p.contains("keys")).collect();
    assert_eq!(
        keys,
        [&"/keys"],
        "only the top-level keys folder is ignored"
    );
    assert!(!patterns.iter().any(|p| p.contains("resources")));
}

#[test]
fn the_image_workflow_builds_resources_dockerfile_on_version_tags() {
    let lines: Vec<&str> = IMAGE_WORKFLOW.lines().map(str::trim).collect();
    for expected in [
        "tags: [\"v*.*.*\"]",
        "file: resources/Dockerfile",
        "push: true",
        "submodules: recursive",
    ] {
        assert!(lines.contains(&expected), "{expected}");
    }
    assert!(!IMAGE_WORKFLOW.contains("pull_request") && !IMAGE_WORKFLOW.contains("branches"));
    let actions: Vec<&str> = lines
        .iter()
        .filter_map(|line| line.trim_start_matches("- ").strip_prefix("uses: "))
        .collect();
    assert!(!actions.is_empty());
    for action in actions {
        let pin = action.split_once('@').map_or("", |(_, pin)| pin);
        let sha = pin.split_whitespace().next().unwrap_or("");
        let pinned = sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit());
        assert!(pinned, "{action} is not pinned by commit SHA");
    }
}
