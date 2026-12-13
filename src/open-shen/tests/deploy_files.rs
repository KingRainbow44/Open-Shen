//! Values the deployment files must share with the code and with each other.

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::time::Duration;

use open_shen_admin::AdminConfig;
use open_shen_bootstrap::ServerSection;
use open_shen_game::GameSections;
use open_shen_gate::GateConfig;
use open_shen_transport::catalogue::sdk;
use open_shen_transport::multi::PartitionMap;
use open_shen_transport::plugin::PluginTarget;
use open_shen_transport::{BackendConfig, BrokerConfig, Scope, ServerId, ServiceKind};
use toml::{Table, Value};

const DEV_COMPOSE: &str = include_str!("../../docker-compose.yml");
const INFRA_COMPOSE: &str = include_str!("../../../resources/compose/infra-deploy.yml");
const REGION_COMPOSE: &str = include_str!("../../../resources/compose/region-deploy.yml");
const INFRA_LEAF_COMPOSE: &str = include_str!("../../../resources/compose/infra-leaf.yml");
const REGION_LEAF_COMPOSE: &str = include_str!("../../../resources/compose/region-leaf.yml");
const SOLO_COMPOSE: &str = include_str!("../../../resources/compose/all-deploy.yml");
const EXAMPLE_CONFIG: &str = include_str!("../../../resources/open-shen.example.toml");
const DOCKERFILE: &str = include_str!("../../../resources/Dockerfile");
const DOCKERIGNORE: &str = include_str!("../../../resources/Dockerfile.dockerignore");
const IMAGE_WORKFLOW: &str = include_str!("../../../.github/workflows/image.yml");
const BAKE_FILE: &str = include_str!("../../../resources/docker-bake.hcl");
const RELEASE_WORKFLOW: &str = include_str!("../../../.github/workflows/release.yml");
const QUICK_START: &str = include_str!("../../../docs/wiki/QUICK_START.md");
const DISPATCH_ROUTER: &str = include_str!("../../open-shen-dispatch/src/http.rs");
const CLI_ARGS: &str = include_str!("../../open-shen-cli/src/args.rs");

const REGION_FILES: [(&str, &str); 2] = [
    ("src/docker-compose.yml", DEV_COMPOSE),
    ("resources/compose/region-deploy.yml", REGION_COMPOSE),
];
const GLOBAL_FILES: [(&str, &str); 2] = [
    ("src/docker-compose.yml", DEV_COMPOSE),
    ("resources/compose/infra-deploy.yml", INFRA_COMPOSE),
];
/// The release workflow's archives, named in `QUICK_START.md`.
const RELEASE_ARCHIVES: [&str; 3] = [
    "open-shen-linux-x86_64.tar.gz",
    "open-shen-windows-x86_64.zip",
    "openshen-windows-x86_64.zip",
];
const REGIONAL_BINARIES: [&str; 5] = [
    "open-shen-node",
    "open-shen-dbgate",
    "open-shen-game",
    "open-shen-gate",
    "open-shen-multi",
];

/// Each compose file with the config its servers mount.
fn compose_files() -> [(&'static str, &'static str, String); 4] {
    [
        (
            "src/docker-compose.yml",
            DEV_COMPOSE,
            inline_config(DEV_COMPOSE, "open-shen"),
        ),
        (
            "resources/compose/infra-deploy.yml",
            INFRA_COMPOSE,
            inline_config(INFRA_COMPOSE, "open-shen"),
        ),
        (
            "resources/compose/region-deploy.yml",
            REGION_COMPOSE,
            inline_config(REGION_COMPOSE, "open-shen"),
        ),
        (
            "resources/compose/all-deploy.yml",
            SOLO_COMPOSE,
            EXAMPLE_CONFIG.to_owned(),
        ),
    ]
}

/// The text of a top-level `configs:` entry written as `content: |`, read without a YAML parser.
fn inline_config(compose: &str, name: &str) -> String {
    let header = format!("    {name}:");
    let mut lines = compose
        .lines()
        .skip_while(|line| *line != "configs:")
        .skip_while(|line| *line != header)
        .skip(1)
        .skip_while(|line| line.trim_start().starts_with('#'));
    let content = lines.next().unwrap_or_else(|| panic!("no `{name}` config"));
    assert_eq!(content.trim(), "content: |", "`{name}` is not inline");

    let mut text = String::new();
    for line in lines {
        if line.is_empty() {
            text.push('\n');
            continue;
        }

        let Some(body) = line.strip_prefix("            ") else {
            break;
        };
        text.push_str(body);
        text.push('\n');
    }

    text
}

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

/// The lines under the service that runs `binary`, by command, entrypoint or its own image.
fn service_running(compose: &str, binary: &str) -> String {
    let lines = [
        format!("command: [\"{binary}\"]"),
        format!("entrypoint: [\"{binary}\"]"),
    ];
    let image = binary
        .strip_prefix("open-shen-")
        .map(|server| format!("/open-shen/{server}:${{OPEN_SHEN_TAG:?"));
    let runs = |line: &str| {
        let line = line.trim();
        lines.iter().any(|own| line == own)
            || image
                .as_ref()
                .is_some_and(|image| line.starts_with("image: ") && line.contains(image.as_str()))
    };

    services(compose)
        .into_iter()
        .find(|block| block.lines().any(runs))
        .unwrap_or_else(|| panic!("no service runs {binary}"))
}

/// `KEY: value` in a service block, quotes dropped.
fn setting<'a>(service: &'a str, key: &str) -> Option<&'a str> {
    let value = service
        .lines()
        .find_map(|line| line.trim().strip_prefix(key)?.strip_prefix(": "))?;
    Some(value.trim_matches('"'))
}

/// The admin service's TLS folder.
///
/// Admin refuses a `0.0.0.0` listen without one.
fn admin_tls_dir<'a>(name: &str, admin: &'a str) -> &'a str {
    setting(admin, "OPEN_SHEN__ADMIN__TLS__DIR").unwrap_or_else(|| panic!("{name}: no TLS dir"))
}

/// Each service under `services:` as the lines below its name, read without a YAML parser.
fn services(compose: &str) -> Vec<String> {
    named_services(compose)
        .into_iter()
        .map(|(_, block)| block)
        .collect()
}

/// Each service under `services:` as its name and the lines below it.
fn named_services(compose: &str) -> Vec<(&str, String)> {
    let mut blocks: Vec<(&str, String)> = Vec::new();
    let (mut in_services, mut service_indent) = (false, None);
    for line in compose.lines() {
        let indent = line.len() - line.trim_start().len();
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }

        if indent == 0 {
            in_services = line == "services:";
        } else if in_services && *service_indent.get_or_insert(indent) == indent {
            let name = line.trim().split(':').next().unwrap_or_default();
            blocks.push((name, String::new()));
        } else if in_services && let Some((_, block)) = blocks.last_mut() {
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

/// A NATS config size: `k`, `m` and `g` count in thousands, `kb`, `mb` and `gb` in 1024s.
fn nats_size(text: &str) -> usize {
    let digits = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let (number, suffix) = text.split_at(digits);
    let unit = match suffix.to_ascii_lowercase().as_str() {
        "" => 1,
        "k" => 1000,
        "kb" => 1 << 10,
        "m" => 1_000_000,
        "mb" => 1 << 20,
        "g" => 1_000_000_000,
        "gb" => 1 << 30,
        other => panic!("{other:?} is not a NATS size suffix"),
    };

    number.parse::<usize>().unwrap() * unit
}

/// The broker's default payload limit, read off a hub config that sets none.
fn broker_max_payload() -> usize {
    let config = "kind = \"hub\"\n[hub]\naddress = \"tcp:127.0.0.1:1\"";
    let config: BrokerConfig = toml::from_str(config).unwrap();
    let BackendConfig::Hub { hub } = config.backend else {
        unreachable!("the config names the hub");
    };

    hub.max_payload_bytes
}

fn ignore_patterns() -> Vec<&'static str> {
    DOCKERIGNORE
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect()
}

fn assert_actions_pinned(workflow_lines: &[&str]) {
    let actions: Vec<&str> = workflow_lines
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

#[test]
fn compose_files_publish_the_default_gate_port() {
    let port = GateConfig::default().listen.port();
    let configs = [
        inline_config(DEV_COMPOSE, "open-shen"),
        inline_config(REGION_COMPOSE, "open-shen"),
        EXAMPLE_CONFIG.to_owned(),
    ];
    for config in configs {
        assert_eq!(listen_port(&config, &["gate"]), port);
    }

    let published = [
        format!("\"{port}:{port}/udp\""),
        format!("\"${{GATE_1_PORT:-{port}}}:{port}/udp\""),
    ];
    let with_a_gate = REGION_FILES
        .into_iter()
        .chain([("resources/compose/all-deploy.yml", SOLO_COMPOSE)]);
    for (name, compose) in with_a_gate {
        let publishes = published.iter().any(|form| compose.contains(form));
        assert!(publishes, "{name} does not publish {port}/udp");
    }
}

#[test]
fn compose_files_publish_the_default_admin_port() {
    let port = AdminConfig::default().listen.port();
    let published = [
        format!("ports: [\"127.0.0.1:{port}:{port}\"]"),
        format!("ports: [\"127.0.0.1:${{ADMIN_PORT:-{port}}}:{port}\"]"),
    ];
    let (listen, endpoint) = (format!("0.0.0.0:{port}"), format!("https://admin:{port}"));
    for (name, compose) in REGION_FILES {
        let admin = service_running(compose, "open-shen-admin");
        let publishes = admin
            .lines()
            .any(|line| published.iter().any(|form| line.trim() == form));
        assert!(publishes, "{name} does not publish {port} on loopback");
        let listens = setting(&admin, "OPEN_SHEN__ADMIN__LISTEN");
        assert_eq!(listens, Some(listen.as_str()), "{name}");

        let cli = service_running(compose, "open-shen-cli");
        let dials = setting(&cli, "OPEN_SHEN_ADMIN_ENDPOINT");
        assert_eq!(dials, Some(endpoint.as_str()), "{name}");
    }
}

#[test]
fn every_containerised_admin_sets_a_tls_dir() {
    let owned: Vec<&str> = DOCKERFILE
        .lines()
        .filter_map(|line| line.trim().strip_prefix("&& chown open-shen "))
        .flat_map(str::split_whitespace)
        .collect();
    for (name, compose) in REGION_FILES {
        let admin = service_running(compose, "open-shen-admin");
        let dir = admin_tls_dir(name, &admin);
        let mount = format!("- admin-tls:{dir}");
        let mounted = admin.lines().any(|line| line.trim() == mount);
        assert!(mounted, "{name}: {dir} is not the admin-tls volume");
        assert!(
            owned.contains(&dir),
            "{name}: the image does not give {dir} to its user"
        );
    }
}

#[test]
fn admin_and_cli_share_the_admin_tls_volume() {
    for (name, compose) in REGION_FILES {
        let admin = service_running(compose, "open-shen-admin");
        let dir = admin_tls_dir(name, &admin);
        let cli = service_running(compose, "open-shen-cli");
        let mount = format!("\"admin-tls:{dir}:ro\"");
        let volumes = cli
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with("volumes: ["));
        let mounted = volumes.into_iter().any(|line| line.contains(&mount));
        assert!(mounted, "{name}: cli does not mount admin-tls at {dir}");
        let ca = format!("{dir}/cert.pem");
        assert_eq!(
            setting(&cli, "OPEN_SHEN_ADMIN_CA"),
            Some(ca.as_str()),
            "{name}"
        );
    }
}

#[test]
fn the_caddyfile_routes_every_dispatch_path() {
    let paths = dispatch_paths();
    assert!(!paths.is_empty());
    for (name, compose) in GLOBAL_FILES {
        let caddyfile = inline_config(compose, "caddy");
        let matcher = caddyfile
            .lines()
            .find_map(|line| line.trim().strip_prefix("@dispatch path "))
            .unwrap_or_else(|| panic!("{name}: the Caddyfile names no dispatch paths"));
        let matched: Vec<&str> = matcher.split_whitespace().collect();
        for path in &paths {
            let sent = matched.contains(&path.as_str());
            assert!(sent, "{name}: {path} is not sent to dispatch");
        }

        let config = inline_config(compose, "open-shen");
        let dispatch = listen_port(&config, &["dispatch", "http"]);
        let sdk = listen_port(&config, &["sdk", "http"]);
        let upstreams: Vec<&str> = caddyfile.lines().map(str::trim).collect();
        let proxied = |upstream: String| {
            upstreams.contains(&upstream.as_str())
                || upstreams.contains(&format!("{upstream} {{").as_str())
        };
        assert!(
            proxied(format!("reverse_proxy @dispatch dispatch:{dispatch}")),
            "{name}"
        );
        assert!(proxied(format!("reverse_proxy sdk:{sdk}")), "{name}");
    }
}

#[test]
fn every_regional_server_health_check_runs_its_own_binary() {
    for (name, compose) in REGION_FILES {
        for binary in REGIONAL_BINARIES {
            let probe = format!("test: [\"CMD\", \"{binary}\", \"--health\"]");
            let service = service_running(compose, binary);
            let probed = service.lines().any(|line| line.trim() == probe);
            assert!(probed, "{name}: {binary}");
        }
    }
}

#[test]
fn sdk_and_dispatch_health_checks_probe_healthz() {
    for (name, compose) in GLOBAL_FILES {
        let config = inline_config(compose, "open-shen");
        for (binary, section) in [("open-shen-sdk", "sdk"), ("open-shen-dispatch", "dispatch")] {
            let port = listen_port(&config, &[section, "http"]);
            let url = format!("http://127.0.0.1:{port}/healthz");
            let probe = format!("test: [\"CMD\", \"curl\", \"-fsS\", \"{url}\"]");
            let service = service_running(compose, binary);
            let probed = service.lines().any(|line| line.trim() == probe);
            assert!(probed, "{name}: {binary}");
        }
    }
}

#[test]
fn the_caddyfile_strips_cf_connecting_ip() {
    let strip = "request_header -CF-Connecting-IP";
    for (name, compose) in GLOBAL_FILES {
        let caddyfile = inline_config(compose, "caddy");
        assert!(caddyfile.lines().any(|line| line.trim() == strip), "{name}");
    }
}

#[test]
fn the_caddyfile_lets_the_device_id_header_through() {
    let allow = "expected_underscore_headers x-rpc-device_id";
    for (name, compose) in GLOBAL_FILES {
        let caddyfile = inline_config(compose, "caddy");
        assert!(caddyfile.lines().any(|line| line.trim() == allow), "{name}");
    }
}

#[test]
fn every_sdk_answers_get_gate_address_with_the_gate_it_publishes() {
    let port = GateConfig::default().listen.port();
    let with_a_gate = [
        (
            DEV_COMPOSE,
            "open-shen-sdk",
            format!("${{PUBLIC_IP:-127.0.0.1}}:{port}"),
        ),
        (SOLO_COMPOSE, "open-shen", format!("${{PUBLIC_IP}}:{port}")),
    ];
    for (compose, binary, gate) in with_a_gate {
        let sdk = service_running(compose, binary);
        let address = setting(&sdk, "OPEN_SHEN__SDK__GATE_ADDRESS");
        assert_eq!(address, Some(gate.as_str()), "{binary}");
    }

    let global_sdk = service_running(INFRA_COMPOSE, "open-shen-sdk");
    let address = setting(&global_sdk, "OPEN_SHEN__SDK__GATE_ADDRESS");
    assert!(address.is_some_and(|value| value.starts_with("${GATE_ADDRESS:?")));
}

#[test]
fn the_all_in_one_cli_finds_the_admin_token_in_the_variable_the_server_reads() {
    let variable = "OPEN_SHEN_ADMIN_TOKEN";
    let solo = service_running(SOLO_COMPOSE, "open-shen");
    let tokens = setting(&solo, "OPEN_SHEN__ADMIN__TOKENS").expect("no admin tokens");
    assert!(tokens.contains(&format!("token_env = \"{variable}\"")));
    assert!(setting(&solo, variable).is_some(), "{variable} is not set");

    let read_by_cli = format!("env = \"{variable}\"");
    assert!(CLI_ARGS.contains(&read_by_cli), "the CLI misses {variable}");
}

#[test]
fn stop_grace_period_exceeds_the_shutdown_bounds() {
    for (name, compose, config) in compose_files() {
        let graces = grace_periods(compose);
        assert!(!graces.is_empty(), "{name} sets no stop_grace_period");
        for bound in shutdown_bounds(&config) {
            for grace in &graces {
                assert!(*grace > bound, "{name}: {grace:?} is not above {bound:?}");
            }
        }
    }
}

#[test]
fn nats_max_payload_matches_the_broker_payload_limit() {
    let configs = [(INFRA_COMPOSE, "nats"), (REGION_LEAF_COMPOSE, "leaf")];
    for (compose, name) in configs {
        let nats_conf = inline_config(compose, name);
        let max_payload = nats_conf
            .lines()
            .find_map(|line| line.trim().strip_prefix("max_payload:"))
            .unwrap_or_else(|| panic!("`{name}` sets no max_payload"));
        assert_eq!(
            nats_size(max_payload.trim()),
            broker_max_payload(),
            "`{name}`"
        );
    }
}

/// The `domain:` line of a NATS config's `jetstream` block.
fn jetstream_domain(nats_conf: &str) -> &str {
    let domain = nats_conf
        .lines()
        .find_map(|line| line.trim().strip_prefix("domain:"));

    domain.expect("a jetstream domain").trim()
}

#[test]
fn region_servers_open_buckets_in_the_jetstream_domain_their_nats_serves() {
    let key = "OPEN_SHEN__BROKER__NATS__JETSTREAM_DOMAIN";
    let pairs = [
        (INFRA_COMPOSE, "nats", REGION_COMPOSE),
        (REGION_LEAF_COMPOSE, "leaf", REGION_LEAF_COMPOSE),
    ];
    for (nats_compose, name, servers) in pairs {
        let domain = jetstream_domain(&inline_config(nats_compose, name)).to_owned();
        let set = servers
            .lines()
            .find_map(|line| line.trim().strip_prefix(key));
        let set = set.unwrap_or_else(|| panic!("no {key} beside `{name}`"));
        assert_eq!(set.trim_start_matches(':').trim(), domain, "`{name}`");
    }
}

#[test]
fn the_region_stack_runs_the_split_default_partition_count() {
    let config = inline_config(REGION_COMPOSE, "open-shen")
        .parse::<Table>()
        .unwrap();
    let split = Some(i64::from(PartitionMap::SPLIT_DEFAULT.count()));

    assert_eq!(config["multi"]["partitions"].as_integer(), split);
    assert_eq!(config["node"]["partitions"].as_integer(), split);
}

/// `(kind, subject)` of every `account: infra` import in the account block opening with `header`.
fn infra_imports(accounts: &str, header: &str) -> BTreeSet<(String, String)> {
    let block = accounts
        .lines()
        .skip_while(|line| line.trim() != header)
        .skip(1)
        .take_while(|line| !line.trim().ends_with(": {"));
    let mut imports = BTreeSet::new();
    for line in block {
        let Some((kind, rest)) = line.trim().trim_start_matches("{ ").split_once(": {") else {
            continue;
        };
        let Some(subject) = rest.trim().strip_prefix("account: infra, subject: \"") else {
            continue;
        };
        let subject = subject.split('"').next().unwrap();
        imports.insert((kind.to_owned(), subject.to_owned()));
    }

    imports
}

/// What a leaf region calls in infra and hears from it, from the catalogue.
fn region_needs() -> BTreeSet<(String, String)> {
    let global = |op: &str| format!("global.sdk.{op}");
    let mut needs: BTreeSet<_> = sdk::REGION_RPCS
        .iter()
        .chain(&sdk::SIGNED_RPCS)
        .map(|op| ("service".to_owned(), global(op)))
        .collect();
    needs.extend(
        sdk::REGION_TOPICS
            .iter()
            .map(|op| ("stream".to_owned(), global(op))),
    );

    let any_id = ServerId::new(1).unwrap();
    for kind in [ServiceKind::Sdk, ServiceKind::Dispatch] {
        let targets = [
            PluginTarget::Any(kind),
            PluginTarget::Every(kind),
            PluginTarget::Instance(kind, any_id),
        ];
        for target in targets {
            let subject = target.subject(&Scope::Global).unwrap().to_string();
            let subject = subject.replace(&format!(".{}.", any_id.get()), ".*.");
            needs.insert(("service".to_owned(), subject));
        }
    }

    needs
}

#[cfg(unix)]
#[test]
fn every_leaf_region_imports_exactly_what_the_catalogue_says_it_needs() {
    let script = inline_config(INFRA_LEAF_COMPOSE, "nats-leaf-accounts").replace("$$", "$");
    let script = script.replace("cat > /etc/nats/leaf-accounts.conf <<EOF", "cat <<EOF");
    let script = script.replace("exec nats-server -c /etc/nats/leaf.conf", "exit 0");
    let users = format!("eu:{0},na:{0}", "ab".repeat(16));

    let output = std::process::Command::new("sh")
        .args(["-c", &script])
        .env("NATS_LEAF_USERS", users)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let accounts = String::from_utf8(output.stdout).unwrap();

    let needs = region_needs();
    for region in ["eu", "na"] {
        let header = format!("region_{region}: {{");
        assert_eq!(infra_imports(&accounts, &header), needs, "{region}");
    }
}

#[cfg(unix)]
#[test]
fn every_leaf_region_imports_the_rpcs_an_operator_signs() {
    let script = inline_config(INFRA_LEAF_COMPOSE, "nats-leaf-accounts").replace("$$", "$");
    let script = script.replace("cat > /etc/nats/leaf-accounts.conf <<EOF", "cat <<EOF");
    let script = script.replace("exec nats-server -c /etc/nats/leaf.conf", "exit 0");
    let output = std::process::Command::new("sh")
        .args(["-c", &script])
        .env("NATS_LEAF_USERS", format!("eu:{}", "ab".repeat(16)))
        .output()
        .unwrap();
    let accounts = String::from_utf8(output.stdout).unwrap();

    let imports = infra_imports(&accounts, "region_eu: {");
    for operation in sdk::SIGNED_RPCS {
        let import = ("service".to_owned(), format!("global.sdk.{operation}"));
        assert!(imports.contains(&import), "{operation}");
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
        "resources/docker-bake.hcl",
        "push: true",
        "submodule update --init --recursive",
    ] {
        assert!(lines.contains(&expected), "{expected}");
    }

    assert!(!IMAGE_WORKFLOW.contains("pull_request") && !IMAGE_WORKFLOW.contains("branches"));
    assert_actions_pinned(&lines);
}

/// The servers the bake file's matrix builds.
fn bake_targets() -> Vec<&'static str> {
    let matrix = BAKE_FILE
        .lines()
        .find_map(|line| line.trim().strip_prefix("server = "))
        .expect("the bake file has no server matrix");

    matrix
        .trim_matches(['[', ']'])
        .split(", ")
        .map(|server| server.trim_matches('"'))
        .collect()
}

#[test]
fn the_bake_file_builds_every_dockerfile_target() {
    let mut stages: Vec<&str> = DOCKERFILE
        .lines()
        .filter_map(|line| line.strip_prefix("FROM runtime AS "))
        .collect();
    let mut built = bake_targets();
    stages.sort_unstable();
    built.sort_unstable();
    assert_eq!(built, stages);
    assert!(BAKE_FILE.contains("dockerfile = \"resources/Dockerfile\""));
}

#[test]
fn every_compose_image_is_a_bake_target_that_starts_its_own_binary() {
    let targets = bake_targets();
    for (name, compose, _) in compose_files() {
        let images = compose
            .lines()
            .filter_map(|line| line.trim().strip_prefix("image: "))
            .filter_map(|image| image.split_once("/open-shen/")?.1.split_once(':'))
            .map(|(server, _)| server);
        for server in images {
            assert!(targets.contains(&server), "{name}: {server} is not built");

            let stage = format!("FROM runtime AS {server}");
            let from = DOCKERFILE.find(&stage).expect("the target has no stage");
            let entrypoint = DOCKERFILE[from..]
                .lines()
                .skip(1)
                .take_while(|line| !line.starts_with("FROM "))
                .find_map(|line| line.strip_prefix("ENTRYPOINT "));
            let binary = format!("[\"open-shen-{server}\"]");
            let expected = (server != "bin").then_some(binary.as_str());
            assert_eq!(entrypoint, expected, "{server}");
        }
    }
}

#[test]
fn the_release_workflow_attaches_the_quick_start_archives_on_version_tags() {
    let lines: Vec<&str> = RELEASE_WORKFLOW.lines().map(str::trim).collect();
    for expected in [
        "tags: [\"v*.*.*\"]",
        "contents: write",
        "submodule update --init --recursive",
    ] {
        assert!(lines.contains(&expected), "{expected}");
    }

    assert!(!RELEASE_WORKFLOW.contains("pull_request") && !RELEASE_WORKFLOW.contains("branches"));

    for archive in RELEASE_ARCHIVES {
        let entry = format!("archive: {archive}");
        assert!(lines.contains(&entry.as_str()), "{entry}");
        assert!(
            QUICK_START.contains(&format!("`{archive}`")),
            "quick start names {archive}"
        );
    }

    assert_actions_pinned(&lines);
}
