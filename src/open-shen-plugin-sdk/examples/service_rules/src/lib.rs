//! Answers the sdk, dispatch and multi checks by its config's rules, and records their events and node's.

use std::cell::RefCell;
use std::sync::OnceLock;

use open_shen_plugin_sdk::events::GateAddress;
use open_shen_plugin_sdk::prelude::*;

const CHECKS: [CheckKind; 5] = [
    CheckKind::AccountLogin,
    CheckKind::AccountRegister,
    CheckKind::RegionList,
    CheckKind::RegionCurrent,
    CheckKind::MailSend,
];
const EVENTS: [EventKind; 6] = [
    EventKind::AccountRegistered,
    EventKind::NodePlayerOnline,
    EventKind::NodePlayerOffline,
    EventKind::SocialFriendRequested,
    EventKind::MatchMatched,
    EventKind::NodeServerChanged,
];

static RULES: OnceLock<Vec<Rule>> = OnceLock::new();

thread_local! {
    static HEARD: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// One config line.
enum Rule {
    /// `deny login <name or address>`
    Login(String),
    /// `deny register <name or address>`
    Register(String),
    /// `hide region <name>`
    Hide(String),
    /// `gate <host> <port>`
    Gate(GateAddress),
    /// `deny region <name>`
    Region(String),
    /// `deny mail <word in the title, or the sender>`
    Mail(String),
    /// `panic`: every check traps.
    Panic,
}

impl Rule {
    fn parse(line: &str) -> Option<Self> {
        let words: Vec<&str> = line.split_whitespace().collect();
        let rule = match words.as_slice() {
            ["deny", "login", word] => Self::Login((*word).to_owned()),
            ["deny", "register", word] => Self::Register((*word).to_owned()),
            ["hide", "region", name] => Self::Hide((*name).to_owned()),
            ["gate", host, port] => {
                Self::Gate(GateAddress { host: (*host).to_owned(), port: port.parse().ok()? })
            }
            ["deny", "region", name] => Self::Region((*name).to_owned()),
            ["deny", "mail", word] => Self::Mail((*word).to_owned()),
            ["panic"] => Self::Panic,
            _ => return None,
        };

        Some(rule)
    }
}

fn rules() -> &'static [Rule] {
    RULES.get().map_or(&[], Vec::as_slice)
}

struct ServiceRules;

impl Plugin for ServiceRules {
    fn init(cx: &Init) -> Result<(), String> {
        let _ = RULES.set(cx.config().lines().filter_map(Rule::parse).collect());
        // A role raises only its own: the others answer unavailable, or denied when ungranted.
        for kind in CHECKS {
            let _ = cx.check(kind);
        }
        for kind in EVENTS {
            let _ = cx.listen(kind, Mode::Deferred);
        }
        cx.command(CommandSpec::new("heard").summary("Lists the events heard"))?;
        Ok(())
    }

    fn on_check(check: Check) -> Verdict {
        for rule in rules() {
            let verdict = match (rule, &check) {
                (Rule::Login(word), Check::AccountLogin(account))
                    if account.name == *word || account.address == *word =>
                {
                    Verdict::deny("this account may not log in")
                }
                (Rule::Register(word), Check::AccountRegister(registration))
                    if registration.name == *word || registration.address == *word =>
                {
                    Verdict::deny("this name may not register")
                }
                (Rule::Hide(name), Check::RegionList(list)) => {
                    let mut regions = list.regions.clone();
                    regions.retain(|region| region.name != *name);
                    Verdict::Replace(Replacement::Regions(regions))
                }
                (Rule::Region(name), Check::RegionCurrent(current)) if current.region == *name => {
                    Verdict::deny("this region is closed")
                }
                (Rule::Gate(gate), Check::RegionCurrent(_)) => {
                    Verdict::Replace(Replacement::Gate(gate.clone()))
                }
                (Rule::Mail(word), Check::MailSend(mail))
                    if mail.title.contains(word.as_str()) || mail.sender == *word =>
                {
                    Verdict::deny("this mail may not be sent")
                }
                (Rule::Panic, _) => panic!("service_rules was told to panic"),
                _ => continue,
            };

            return verdict;
        }

        Verdict::Allow
    }

    fn on_event(event: Event) {
        let line = match event {
            Event::AccountRegistered(account) => {
                format!("registered {} from {}", account.name, account.address)
            }
            Event::NodePlayerOnline(player) => {
                format!("{} online on game {}", player.uid, player.game_id)
            }
            Event::NodePlayerOffline(player) => format!("{} offline", player.uid),
            Event::SocialFriendRequested(ask) => format!("{} asked {}", ask.requester, ask.target),
            Event::MatchMatched(matched) => {
                let players: Vec<String> = matched.players.iter().map(u32::to_string).collect();
                format!("match {}: {}", matched.match_id, players.join(" "))
            }
            Event::NodeServerChanged(change) => {
                let server = change.server;
                format!("{:?} {} {:?}", server.kind, server.server_id, change.state)
            }
            _ => return,
        };

        host::log(LogLevel::Info, &line);
        HEARD.with_borrow_mut(|heard| heard.push(line));
    }

    fn on_command(_call: CommandCall) -> CommandReply {
        let heard = HEARD.with_borrow(|heard| heard.join("\n"));
        CommandReply::line(&heard)
    }
}

export_plugin!(ServiceRules);
