use drover_core::config::ConfigStore;
use drover_core::engine_bundle::{bundled_engine, BundledEngine};
use drover_core::keys::{DeviceKeyVault, PassphraseFileStore, Secret};
use drover_core::local::LocalEngine;
use drover_core::machines::{KeyFileChoice, MachineChange, MachineTest, NewMachine, SignInMethod};
use drover_core::names::TabKind;
use drover_core::passwords::Password;
use drover_core::shelf::KeyShelf;
use drover_core::ssh::{parse_host_key, Connection, Credential};
use drover_core::tmux::{Session, StateKind, StateName, TabState};
use drover_core::{CoreError, Drover, TerminalEvent, TerminalSink};
use russh::keys::ssh_key::private::{KeypairData, RsaKeypair};
use russh::keys::ssh_key::LineEnding;
use russh::keys::{Algorithm, PrivateKey};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::{TcpListener, TcpStream};

struct Target {
    host: String,
    port: u16,
    user: String,
    authorized_keys: String,
}

fn target() -> Option<Target> {
    Some(Target {
        host: std::env::var("DROVER_TEST_SSH_HOST").ok()?,
        port: std::env::var("DROVER_TEST_SSH_PORT").ok()?.parse().ok()?,
        user: std::env::var("DROVER_TEST_SSH_USER").ok()?,
        authorized_keys: std::env::var("DROVER_TEST_AUTHORIZED_KEYS").ok()?,
    })
}

fn drover_in(dir: &std::path::Path) -> Drover {
    Drover::new(
        DeviceKeyVault::new(Box::new(PassphraseFileStore::new(dir.join("device_key")))),
        ConfigStore::new(dir.join("config.json")),
    )
}

fn tmux_only(dir: &std::path::Path) -> Drover {
    drover_in(dir).offering_engine_for(None)
}

async fn sessions_of(drover: &Drover, machine: &str) -> Vec<Session> {
    drover.sessions_list(machine).await.unwrap().sessions
}

async fn engine_state(drover: &Drover, machine: &str) -> Option<&'static str> {
    let listing = drover.sessions_list(machine).await.unwrap();
    listing.engine.map(|state| state.code())
}

#[derive(Default)]
struct MemoryShelf(Mutex<HashMap<String, Vec<u8>>>);

impl KeyShelf for MemoryShelf {
    fn load(&self, name: &str) -> Result<Option<Secret>, CoreError> {
        Ok(self.0.lock().unwrap().get(name).cloned().map(Into::into))
    }
    fn save(&self, name: &str, secret: &[u8]) -> Result<(), CoreError> {
        self.0
            .lock()
            .unwrap()
            .insert(name.to_string(), secret.to_vec());
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<(), CoreError> {
        self.0.lock().unwrap().remove(name);
        Ok(())
    }
}

type Captured = Arc<Mutex<Vec<u8>>>;
type Flag = Arc<Mutex<bool>>;

async fn tabs_of(drover: &Drover, machine: &str, session: &str) -> Vec<String> {
    sessions_of(drover, machine)
        .await
        .into_iter()
        .find(|known| known.name == session)
        .map(|known| known.tabs.into_iter().map(|tab| tab.tmux_name).collect())
        .unwrap_or_default()
}

const TYPED: &str = "e-xode.Audio Synth";
const WRITTEN: &str = "t--e--xode-0-audio-1-synth";

async fn keeps_the_name_as_typed(writer: &Drover, reader: &Drover, machine: &str, session: &str) {
    let written = writer
        .session_rename(machine, session, TYPED)
        .await
        .unwrap();
    assert_eq!(written, WRITTEN);
    let shown = |sessions: Vec<Session>| {
        let found = sessions.into_iter().find(|found| found.name == WRITTEN);
        found.map(|found| (found.label, found.tabs[0].tmux_name.clone()))
    };
    let (label, first) = shown(sessions_of(reader, machine).await).unwrap();
    assert_eq!(label, TYPED);
    let added = writer
        .tab_create(machine, WRITTEN, TabKind::Bash, None, 80, 24)
        .await
        .unwrap();
    assert!(added.tmux_name.starts_with(&format!("drv_{WRITTEN}_bash_")));
    writer.tab_kill(machine, &first).await.unwrap();
    let (label, _) = shown(sessions_of(reader, machine).await).unwrap();
    assert_eq!(label, TYPED);
    writer.session_delete(machine, WRITTEN).await.unwrap();
    assert_eq!(shown(sessions_of(reader, machine).await), None);
}

async fn a_tab_is_moved_and_read_back(
    writer: &Drover,
    reader: &Drover,
    machine: &str,
    session: &str,
) {
    let before = tabs_of(writer, machine, session).await;
    assert!(before.len() > 1, "{before:?}");
    let wanted: Vec<String> = before.iter().rev().cloned().collect();
    writer.tabs_order(machine, session, &wanted).await.unwrap();
    assert_eq!(tabs_of(reader, machine, session).await, wanted);
    writer.tabs_order(machine, session, &before).await.unwrap();
    assert_eq!(tabs_of(reader, machine, session).await, before);
}

async fn placing(drover: &Drover, machine: &str, session: &str) -> (bool, Option<u32>, usize) {
    let sessions = sessions_of(drover, machine).await;
    let found = sessions.iter().find(|found| found.name == session).unwrap();
    (found.hidden, found.order, found.tabs.len())
}

async fn a_session_is_hidden_for_every_client(
    writer: &Drover,
    reader: &Drover,
    machine: &str,
    session: &str,
) {
    let (_, order, tabs) = placing(reader, machine, session).await;
    let arranged = tabs_of(reader, machine, session).await;
    writer.session_hide(machine, session, true).await.unwrap();
    assert_eq!(placing(reader, machine, session).await, (true, order, tabs));
    assert_eq!(tabs_of(reader, machine, session).await, arranged);
    let names: Vec<String> = sessions_of(reader, machine)
        .await
        .into_iter()
        .map(|found| found.name)
        .collect();
    reader.sessions_order(machine, &names).await.unwrap();
    let (hidden, order, _) = placing(writer, machine, session).await;
    assert!(hidden);
    let added = writer
        .tab_create(machine, session, TabKind::Bash, None, 80, 24)
        .await
        .unwrap();
    assert_eq!(
        placing(reader, machine, session).await,
        (true, order, tabs + 1)
    );
    writer.tab_kill(machine, &added.tmux_name).await.unwrap();
    reader.session_hide(machine, session, false).await.unwrap();
    assert_eq!(
        placing(writer, machine, session).await,
        (false, order, tabs)
    );
    assert_eq!(tabs_of(writer, machine, session).await, arranged);
}

fn collector() -> (TerminalSink, Captured, Flag) {
    let bytes = Arc::new(Mutex::new(Vec::new()));
    let exited = Arc::new(Mutex::new(false));
    let (b, e) = (bytes.clone(), exited.clone());
    let sink: TerminalSink = Arc::new(move |_, event| match event {
        TerminalEvent::Data(data) => b.lock().unwrap().extend_from_slice(&data),
        TerminalEvent::Exit { .. } => *e.lock().unwrap() = true,
    });
    (sink, bytes, exited)
}

async fn wait_for(bytes: &Captured, needle: &str) -> bool {
    for _ in 0..100 {
        if String::from_utf8_lossy(&bytes.lock().unwrap()).contains(needle) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

async fn wait_session(drover: &Drover, machine: &str, ready: impl Fn(&Session) -> bool) -> Session {
    let mut last = Vec::new();
    for _ in 0..100 {
        last = sessions_of(drover, machine).await;
        if let Some(session) = last.iter().find(|session| ready(session)) {
            return session.clone();
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the session never got there: {last:?}");
}

const CLAUDE_INTERVAL_SECONDS: u64 = 15;
const FAKE_CLAUDE: &str = r#"mkdir -p ~/.local/bin && cat > /tmp/claude <<'EOF'
#!/bin/bash
if [ "$1" = agents ]; then
  echo "$PWD $* $CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC" >> /tmp/claude.asked
  printf '[{"pid":%s,"cwd":"/tmp/a\\"b","name":"n|x","sessionId":"s","status":"busy"}]' "$(cat /tmp/claude.pid)"
  exit
fi
echo $$ > /tmp/claude.pid
sleep 60
EOF
chmod +x /tmp/claude && ln -sf /tmp/claude ~/.local/bin/claude && /tmp/claude
"#;

async fn a_tmux_tab_tells_what_its_claude_does(drover: &Drover, machine: &str) -> u64 {
    for _ in 0..100 {
        let started = Instant::now();
        let sessions = sessions_of(drover, machine).await;
        let with_the_question = started.elapsed();
        let Some(state) = sessions[0].tabs[0].state else {
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        assert_eq!((state.name, state.kind), (StateName::Working, None));
        let mut without_the_question = Vec::new();
        for _ in 0..5 {
            let started = Instant::now();
            let again = sessions_of(drover, machine).await;
            without_the_question.push(started.elapsed());
            assert_eq!(again[0].tabs[0].state, Some(state));
        }
        eprintln!(
            "listing over SSH: {with_the_question:?} with the question to Claude Code, without it {without_the_question:?}"
        );
        return state.since;
    }
    panic!("the tmux tab never told what its Claude Code does");
}

#[tokio::test(flavor = "multi_thread")]
async fn sessions_survive_a_disconnection_and_keys_are_checked() {
    let Some(target) = target() else {
        assert!(
            std::env::var("DROVER_TEST_REQUIRED").is_err(),
            "DROVER_TEST_REQUIRED is set but the DROVER_TEST_SSH_* variables are incomplete"
        );
        eprintln!("skipped: DROVER_TEST_SSH_* not set");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let drover = tmux_only(dir.path());
    let key = drover
        .key_create(Some("integration passphrase"), false)
        .unwrap();
    std::fs::write(
        &target.authorized_keys,
        format!("{}\n", key.public_key.unwrap()),
    )
    .unwrap();

    let host_key = drover
        .machine_probe(&target.host, target.port)
        .await
        .unwrap()
        .host_key;
    assert!(host_key.fingerprint.starts_with("SHA256:"));
    let machine = drover
        .machine_add(NewMachine {
            label: "container".to_string(),
            host: target.host.clone(),
            port: target.port,
            user: target.user.clone(),
            host_key: host_key.public_key.clone(),
            key: String::new(),
            sign_in: Default::default(),
            password: None,
        })
        .unwrap();

    assert!(drover
        .sessions_list(&machine.id)
        .await
        .unwrap()
        .sessions
        .is_empty());
    let created = drover.session_create(&machine.id, 80, 24).await.unwrap();
    assert_eq!(created.name, "auto--1");
    let automatic_tab = created.tabs[0].tmux_name.clone();
    assert_eq!(automatic_tab, "drv_auto--1_bash_1");

    let (sink, typed, _) = collector();
    let shell = drover
        .terminal_open(&machine.id, &automatic_tab, 80, 24, sink)
        .await
        .unwrap();
    drover
        .terminal_write(
            shell,
            "mkdir -p '/tmp/été dir' && cd '/tmp/été dir'\n"
                .as_bytes()
                .to_vec(),
        )
        .await
        .unwrap();
    let moved = wait_session(&drover, &machine.id, |s| s.label == "été dir").await;
    assert_eq!(moved.name, "auto--1");

    let second = drover
        .tab_create(
            &machine.id,
            "auto--1",
            TabKind::Bash,
            Some(&automatic_tab),
            80,
            24,
        )
        .await
        .unwrap();
    assert_eq!(second.tmux_name, "drv_auto--1_bash_2");
    assert_eq!(second.directory, "/tmp/été dir");

    drover
        .terminal_write(shell, FAKE_CLAUDE.as_bytes().to_vec())
        .await
        .unwrap();
    wait_session(&drover, &machine.id, |s| s.tabs[0].kind == TabKind::Claude).await;
    let working_since = a_tmux_tab_tells_what_its_claude_does(&drover, &machine.id).await;
    let watched = Instant::now();
    let clicking = tmux_only(dir.path());
    clicking.key_unlock("integration passphrase").unwrap();
    assert_eq!(
        sessions_of(&clicking, &machine.id).await[0].tabs[0].state,
        None
    );
    clicking
        .sessions_order(&machine.id, &["auto--1".to_string()])
        .await
        .unwrap();
    clicking.reset_connections().await;

    drover
        .session_rename(&machine.id, "auto--1", "demo")
        .await
        .unwrap();
    let renamed = drover.sessions_list(&machine.id).await.unwrap().sessions;
    assert_eq!(renamed.len(), 1);
    assert_eq!(
        renamed[0].tabs[0]
            .state
            .map(|state| (state.name, state.since)),
        Some((StateName::Working, working_since))
    );
    assert_eq!(renamed[0].tabs[1].state, None);
    assert_eq!(
        (renamed[0].name.as_str(), renamed[0].label.as_str()),
        ("demo", "demo")
    );
    assert_eq!(renamed[0].tabs.len(), 2);
    assert_eq!(renamed[0].tabs[0].tmux_name, "drv_demo_bash_1");
    assert!(matches!(
        drover.session_rename(&machine.id, "demo", "auto--7").await,
        Err(CoreError::InvalidName(_))
    ));
    let tab_name = "drv_demo_bash_1".to_string();
    let second_name = "drv_demo_bash_2".to_string();

    drover.terminal_write(shell, vec![3]).await.unwrap();
    let stopped = wait_session(&drover, &machine.id, |s| s.tabs[0].kind == TabKind::Bash).await;
    assert_eq!(stopped.tabs[0].state, None);
    let allowed = 1 + watched.elapsed().as_secs() / CLAUDE_INTERVAL_SECONDS;
    drover
        .terminal_write(
            shell,
            "echo asked-$(($(wc -l < /tmp/claude.asked) <= ALLOWED))-times-$(grep -vc '^/ agents --json 1$' /tmp/claude.asked)-wrongly; cd /tmp && rm -f /tmp/claude /tmp/claude.pid /tmp/claude.asked ~/.local/bin/claude && rmdir '/tmp/été dir'\n"
                .replace("ALLOWED", &allowed.to_string())
                .into_bytes(),
        )
        .await
        .unwrap();
    assert!(
        wait_for(&typed, "asked-1-times-0-wrongly").await,
        "Claude Code was asked too often, or not as the listing must ask it"
    );
    wait_session(&drover, &machine.id, |s| s.tabs[0].directory == "/tmp").await;
    assert!(matches!(
        drover
            .tab_create(
                &machine.id,
                "demo",
                TabKind::Bash,
                Some(&second_name),
                80,
                24
            )
            .await,
        Err(CoreError::DirectoryMissing(_))
    ));
    drover.terminal_close(shell).await.unwrap();

    let (sink, bytes, exited) = collector();
    let terminal = drover
        .terminal_open(&machine.id, &tab_name, 80, 24, sink)
        .await
        .unwrap();
    drover
        .terminal_write(terminal, b"echo marker-$((40+2)); pwd\n".to_vec())
        .await
        .unwrap();
    assert!(
        wait_for(&bytes, "marker-42").await,
        "no output from the first attach"
    );
    assert!(wait_for(&bytes, "/tmp").await);
    drover.terminal_resize(terminal, 100, 30).await.unwrap();
    drover.terminal_close(terminal).await.unwrap();
    for _ in 0..50 {
        if *exited.lock().unwrap() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(*exited.lock().unwrap(), "no exit event after close");
    let mut detached = false;
    for _ in 0..50 {
        let sessions = drover.sessions_list(&machine.id).await.unwrap().sessions;
        if sessions[0].tabs.iter().all(|t| !t.attached) {
            detached = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(detached, "the tmux client stayed attached after close");

    let fresh = tmux_only(dir.path());
    assert!(matches!(
        fresh.sessions_list(&machine.id).await,
        Err(CoreError::KeyLocked)
    ));
    fresh.key_unlock("integration passphrase").unwrap();
    let (sink, bytes, _) = collector();
    let again = fresh
        .terminal_open(&machine.id, &tab_name, 80, 24, sink)
        .await
        .unwrap();
    assert!(
        wait_for(&bytes, "marker-42").await,
        "the session did not survive"
    );
    fresh.terminal_close(again).await.unwrap();

    let other = fresh.session_create(&machine.id, 80, 24).await.unwrap();
    fresh
        .session_hide(&machine.id, &other.name, true)
        .await
        .unwrap();
    assert_eq!(
        placing(&fresh, &machine.id, &other.name).await,
        (true, None, 1)
    );
    fresh
        .session_hide(&machine.id, &other.name, false)
        .await
        .unwrap();
    assert_eq!(
        placing(&fresh, &machine.id, &other.name).await,
        (false, None, 1)
    );
    let wanted = ["demo".to_string(), other.name.clone()];
    fresh.sessions_order(&machine.id, &wanted).await.unwrap();
    let reader = tmux_only(dir.path());
    reader.key_unlock("integration passphrase").unwrap();
    let placed = |sessions: Vec<Session>| -> Vec<(String, Option<u32>)> {
        sessions
            .into_iter()
            .map(|session| (session.name, session.order))
            .collect()
    };
    assert_eq!(
        placed(reader.sessions_list(&machine.id).await.unwrap().sessions),
        [
            ("demo".to_string(), Some(1000)),
            (other.name.clone(), Some(2000))
        ]
    );
    fresh
        .session_rename(&machine.id, &other.name, "alpha")
        .await
        .unwrap();
    let added = fresh
        .tab_create(&machine.id, "alpha", TabKind::Bash, None, 80, 24)
        .await
        .unwrap();
    fresh
        .tab_kill(&machine.id, "drv_alpha_bash_1")
        .await
        .unwrap();
    assert_eq!(
        placed(reader.sessions_list(&machine.id).await.unwrap().sessions),
        [
            ("demo".to_string(), Some(1000)),
            ("alpha".to_string(), Some(2000))
        ]
    );
    for title in [
        "l'été \"quoted\" #{pane_tty} $HOME",
        "-t x",
        "ends;",
        "a\\;",
        "",
    ] {
        fresh
            .tab_rename(&machine.id, &added.tmux_name, title)
            .await
            .unwrap();
        let sessions = reader.sessions_list(&machine.id).await.unwrap().sessions;
        let alpha = sessions
            .iter()
            .find(|session| session.name == "alpha")
            .unwrap();
        assert_eq!(alpha.tabs[0].title, title);
        assert_eq!(alpha.order, Some(2000));
    }
    fresh.tab_kill(&machine.id, &added.tmux_name).await.unwrap();

    fresh.tab_kill(&machine.id, &tab_name).await.unwrap();
    fresh.tab_kill(&machine.id, &second_name).await.unwrap();
    assert!(fresh
        .sessions_list(&machine.id)
        .await
        .unwrap()
        .sessions
        .is_empty());

    let rsa = RsaKeypair::random(&mut rand::rng(), 3072).unwrap();
    let rsa = PrivateKey::new(KeypairData::from(rsa), "rsa test").unwrap();
    let rsa_file = dir.path().join("id_rsa");
    std::fs::write(&rsa_file, &*rsa.to_openssh(LineEnding::LF).unwrap()).unwrap();
    let imported = fresh
        .key_import(
            dir.path(),
            rsa_file.to_str().unwrap(),
            None,
            Some("integration passphrase"),
            true,
        )
        .unwrap();
    fresh.reset_connections().await;
    assert!(matches!(
        fresh.sessions_list(&machine.id).await,
        Err(CoreError::AuthFailed)
    ));
    let mut authorized = std::fs::read_to_string(&target.authorized_keys).unwrap();
    authorized.push_str(&format!("{}\n", imported.public_key.unwrap()));
    std::fs::write(&target.authorized_keys, authorized).unwrap();
    assert!(matches!(
        fresh.sessions_list(&machine.id).await,
        Err(CoreError::AuthFailed)
    ));
    fresh.machine_reconnect(&machine.id).await.unwrap();
    assert!(fresh
        .sessions_list(&machine.id)
        .await
        .unwrap()
        .sessions
        .is_empty());

    let own = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let own_file = dir.path().join("id_own");
    std::fs::write(&own_file, &*own.to_openssh(LineEnding::LF).unwrap()).unwrap();
    let shelved = tmux_only(dir.path()).with_shelf(Box::new(MemoryShelf::default()));
    let added = shelved
        .key_add(dir.path(), own_file.to_str().unwrap(), None)
        .unwrap();
    shelved
        .machine_update(
            &machine.id,
            MachineChange {
                label: machine.label.clone(),
                host: machine.host.clone(),
                port: machine.port,
                user: machine.user.clone(),
                key: added.name.clone(),
                host_key: None,
                sign_in: None,
                password: None,
            },
        )
        .await
        .unwrap();
    assert!(matches!(
        shelved.sessions_list(&machine.id).await,
        Err(CoreError::AuthFailed)
    ));
    let mut authorized = std::fs::read_to_string(&target.authorized_keys).unwrap();
    authorized.push_str(&format!("{}\n", added.public_key));
    std::fs::write(&target.authorized_keys, authorized).unwrap();
    assert!(matches!(
        shelved.sessions_list(&machine.id).await,
        Err(CoreError::AuthFailed)
    ));
    shelved.machine_reconnect(&machine.id).await.unwrap();
    assert!(shelved
        .sessions_list(&machine.id)
        .await
        .unwrap()
        .sessions
        .is_empty());

    let direct_vault = DeviceKeyVault::new(Box::new(PassphraseFileStore::new(
        dir.path().join("device_key"),
    )));
    direct_vault.unlock("integration passphrase").unwrap();
    let direct = Connection::open(
        &target.host,
        target.port,
        &target.user,
        &parse_host_key(&host_key.public_key).unwrap(),
        Credential::Key(direct_vault.private_key().unwrap()),
    )
    .await
    .unwrap();
    assert_eq!(direct.exec("printf ok").await.unwrap().stdout, "ok");
    let mut image = b"\x89PNG\r\n\x1a\n".to_vec();
    image.resize(3 * 1024 * 1024, 7);
    let refused = direct.upload("exit 3", vec![7; 8 * 1024 * 1024]).await;
    assert_eq!(refused.unwrap().status, Some(3));
    let path = shelved.image_upload(&machine.id, image).await.unwrap();
    assert!(path.ends_with(".png") && path.contains("/.cache/drover/images/paste-"));
    let check = format!("stat -c '%s %a' '{path}'");
    assert_eq!(
        shelved
            .image_upload(&machine.id, b"echo".to_vec())
            .await
            .unwrap_err()
            .code(),
        "image_unsupported"
    );
    assert_eq!(
        direct.exec(&check).await.unwrap().stdout.trim(),
        "3145728 600"
    );
    assert!(matches!(
        direct.exec("head -c 3000000 /dev/zero").await,
        Err(CoreError::RemoteCommand(_))
    ));
    assert_eq!(direct.exec("printf again").await.unwrap().stdout, "again");

    let other_dir = tempfile::tempdir().unwrap();
    let stranger = drover_in(other_dir.path());
    let stranger_key = stranger
        .key_create(Some("another passphrase"), false)
        .unwrap()
        .public_key
        .unwrap();
    let unknown = stranger
        .machine_add(NewMachine {
            label: "refused".to_string(),
            host: target.host.clone(),
            port: target.port,
            user: target.user.clone(),
            host_key: host_key.public_key.clone(),
            key: String::new(),
            sign_in: Default::default(),
            password: None,
        })
        .unwrap();
    assert!(matches!(
        stranger.sessions_list(&unknown.id).await,
        Err(CoreError::AuthFailed)
    ));

    let forged = stranger
        .machine_add(NewMachine {
            label: "forged".to_string(),
            host: target.host.clone(),
            port: target.port,
            user: target.user.clone(),
            host_key: stranger_key,
            key: String::new(),
            sign_in: Default::default(),
            password: None,
        })
        .unwrap();
    match stranger.sessions_list(&forged.id).await {
        Err(CoreError::HostKeyChanged(fingerprint)) => {
            assert_eq!(fingerprint, host_key.fingerprint)
        }
        other => panic!(
            "expected a host key refusal, got {:?}",
            other.map(|listing| listing.sessions.len())
        ),
    }

    a_key_is_tried_before_anything_is_saved(
        &target.host,
        target.port,
        &target.user,
        &target.authorized_keys,
    )
    .await;
    a_server_that_hangs_up_at_the_first_refusal_refuses_the_key(&target.host, target.port).await;
    a_login_shell_that_is_not_sh_gets_the_same_commands(&target).await;
    the_engine_is_installed_on_request_and_keeps_sessions(&target).await;
    Box::pin(a_password_signs_in_through_the_real_server(&target)).await;
    Box::pin(the_engine_is_installed_over_a_password_connection(&target)).await;
}

const PASSWORD_USER: &str = "secret";
const PROMPTED_USER: &str = "asked";
const THROW_AWAY_PASSWORD: &str = "throw-away test password";

fn password(typed: &str) -> Password {
    Password::new(typed.to_string()).unwrap()
}

fn password_machine(user: &str, host: &str, port: u16, host_key: &str, typed: &str) -> NewMachine {
    NewMachine {
        label: user.to_string(),
        host: host.to_string(),
        port,
        user: user.to_string(),
        host_key: host_key.to_string(),
        key: String::new(),
        sign_in: SignInMethod::Password,
        password: Some(password(typed)),
    }
}

async fn a_password_signs_in_through_the_real_server(target: &Target) {
    for user in [PASSWORD_USER, PROMPTED_USER] {
        let dir = tempfile::tempdir().unwrap();
        let (port, accepted) = counting_proxy(target.host.clone(), target.port).await;
        let drover = tmux_only(dir.path());
        let probe = drover.machine_probe("127.0.0.1", port).await.unwrap();
        let host_key = probe.host_key.public_key;
        let added = |typed: &str| {
            drover
                .machine_add(password_machine(user, "127.0.0.1", port, &host_key, typed))
                .unwrap()
        };

        let mistaken = added("a mistaken password");
        let before = accepted.load(Ordering::SeqCst);
        for _ in 0..3 {
            assert!(
                matches!(
                    drover.sessions_list(&mistaken.id).await,
                    Err(CoreError::PasswordRefused)
                ),
                "{user}"
            );
        }
        assert_eq!(accepted.load(Ordering::SeqCst) - before, 1, "{user}");

        let machine = added(THROW_AWAY_PASSWORD);
        drover.sessions_list(&machine.id).await.unwrap();
        let test = MachineTest {
            host: machine.host.clone(),
            port: machine.port,
            user: machine.user.clone(),
            host_key: machine.host_key.clone(),
            key: String::new(),
            file: None,
            sign_in: SignInMethod::Password,
            password: None,
            machine_id: Some(machine.id.clone()),
        };
        drover.machine_test(dir.path(), test).await.unwrap();
    }
}

async fn the_engine_is_installed_over_a_password_connection(target: &Target) {
    if bundled_engine().is_err() {
        assert!(
            std::env::var("DROVER_TEST_REQUIRED").is_err(),
            "DROVER_TEST_REQUIRED is set but this build carries no engine"
        );
        eprintln!("skipped: built without the bundled-engine feature");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let drover = drover_in(dir.path());
    let probe = drover
        .machine_probe(&target.host, target.port)
        .await
        .unwrap();
    let host_key = probe.host_key.public_key;
    let machine = drover
        .machine_add(password_machine(
            PASSWORD_USER,
            &target.host,
            target.port,
            &host_key,
            THROW_AWAY_PASSWORD,
        ))
        .unwrap();
    let shell = Connection::open(
        &target.host,
        target.port,
        PASSWORD_USER,
        &parse_host_key(&host_key).unwrap(),
        Credential::Password {
            password: Arc::new(password(THROW_AWAY_PASSWORD)),
            sent: Arc::default(),
        },
    )
    .await
    .unwrap();
    let machine = machine.id.as_str();
    let installed = format!(r#"[ -x {ENGINE_FILE} ] && echo there; echo end"#);

    assert_eq!(
        engine_state(&drover, machine).await,
        Some("engine_required")
    );
    assert_eq!(shell.exec(&installed).await.unwrap().stdout, "end\n");
    drover.engine_install(machine).await.unwrap();
    assert_eq!(shell.exec(&installed).await.unwrap().stdout, "there\nend\n");

    let session = drover.session_create(machine, 80, 24).await.unwrap();
    assert!(session.tabs[0].engine);
    drover
        .tab_kill(machine, &session.tabs[0].tmux_name)
        .await
        .unwrap();
    let removal = format!(
        r#"{ENGINE_FILE} stop && rm -rf "$HOME/.local/share/drover" "/tmp/drover-$(id -u)" && echo removed"#
    );
    let removed = shell.exec(&removal).await.unwrap().stdout;
    assert!(removed.ends_with("removed\n"), "{removed}");
    shell.close().await;
}

const FISH_USER: &str = "fishy";

async fn a_login_shell_that_is_not_sh_gets_the_same_commands(target: &Target) {
    let mut fishy = bench(target, FISH_USER).await;
    assert_eq!(fishy.says("echo $SHELL").await, "/usr/bin/fish\n");
    assert!(fishy.says("echo (math 1+1)").await.starts_with('2'));
    if bundled_engine().is_ok() {
        assert_eq!(
            engine_state(&fishy.drover, &fishy.machine).await,
            Some("engine_required")
        );
        assert!(matches!(
            fishy.drover.session_create(&fishy.machine, 80, 24).await,
            Err(CoreError::EngineRequired)
        ));
    }
    fishy.drover = fishy.reopened().offering_engine_for(None);
    let drover = &fishy.drover;
    let machine = fishy.machine.as_str();

    drover
        .machine_test(fishy.dir.path(), fishy.test())
        .await
        .unwrap();
    assert!(sessions_of(drover, machine).await.is_empty());
    let created = drover.session_create(machine, 80, 24).await.unwrap();
    let tab = created.tabs[0].tmux_name.clone();
    assert_eq!(fishy.tabs().await, std::slice::from_ref(&tab));

    let (sink, bytes, _) = collector();
    let terminal = drover
        .terminal_open(machine, &tab, 80, 24, sink)
        .await
        .unwrap();
    type_in(drover, terminal, "echo fish-(math 20+3)\n").await;
    assert!(
        wait_for(&bytes, "fish-23").await,
        "the terminal of a fish account did not answer"
    );
    drover.terminal_close(terminal).await.unwrap();

    drover
        .tab_rename(machine, &tab, "l'été; $(id) \\")
        .await
        .unwrap();
    drover
        .session_rename(machine, &created.name, "pond")
        .await
        .unwrap();
    let listed = sessions_of(drover, machine).await;
    assert_eq!(listed[0].name, "pond");
    assert_eq!(listed[0].tabs[0].title, "l'été; $(id) \\");
    drover
        .sessions_order(machine, &["pond".to_string()])
        .await
        .unwrap();
    let reader = fishy.reopened().offering_engine_for(None);
    keeps_the_name_as_typed(drover, &reader, machine, "pond").await;
    fishy.close_every_tab().await;
    let mut reader = bench(target, FISH_USER).await;
    reader.drover = reader.reopened().offering_engine_for(None);
    Box::pin(the_name_of_a_machine_reaches_another_client(
        &fishy, &reader,
    ))
    .await;
    let removal = r#"rm -rf "$HOME/.local/share/drover/machine" && echo removed"#;
    assert_eq!(fishy.says(removal).await, "removed\n");
}

const NO_TMUX_USER: &str = "bare";
const ENGINE_PASSPHRASE: &str = "engine passphrase";
const ENGINE_FILE: &str = r#""$HOME/.local/share/drover/engine/drover-engine""#;
const FOOTPRINT: &str = r#"find "$HOME" -type f ! -name .bash_history | sort; ls -d "$HOME/.local/share/drover" "/tmp/drover-$(id -u)" 2>/dev/null; echo end"#;
const FLOOD_SECONDS: u64 = 2;
const ENGINE_RATE: usize = 4 << 20;

struct Bench {
    dir: tempfile::TempDir,
    drover: Drover,
    machine: String,
    shell: Connection,
    target: (String, u16, String, String),
}

impl Bench {
    async fn says(&self, command: &str) -> String {
        self.shell.exec(command).await.unwrap().stdout
    }

    fn test(&self) -> MachineTest {
        let (host, port, user, host_key) = self.target.clone();
        MachineTest {
            host,
            port,
            user,
            host_key,
            key: String::new(),
            file: None,
            sign_in: Default::default(),
            password: None,
            machine_id: None,
        }
    }

    fn reopened(&self) -> Drover {
        let drover = drover_in(self.dir.path());
        drover.key_unlock(ENGINE_PASSPHRASE).unwrap();
        drover
    }

    async fn tabs(&self) -> Vec<String> {
        let sessions = sessions_of(&self.drover, &self.machine).await;
        sessions
            .iter()
            .flat_map(|session| session.tabs.iter())
            .map(|tab| tab.tmux_name.clone())
            .collect()
    }

    async fn close_every_tab(&self) {
        for tab in self.tabs().await {
            self.drover.tab_kill(&self.machine, &tab).await.unwrap();
        }
        assert!(self.tabs().await.is_empty());
    }

    async fn remove_the_engine(&self) {
        let removal = format!(
            r#"{ENGINE_FILE} stop && rm -rf "$HOME/.local/share/drover" "/tmp/drover-$(id -u)" && echo removed"#
        );
        assert!(self.says(&removal).await.ends_with("removed\n"));
    }
}

async fn the_name_of_a_machine_reaches_another_client(writer: &Bench, reader: &Bench) {
    const NAME: &str = r#"l'été $(id) `id` \ " ; | & %s"#;
    let (one, other) = (&writer.drover, &reader.drover);
    let kept = r#"cat "$HOME"/.local/share/drover/machine/*.name; stat -c %a "$HOME"/.local/share/drover/machine/*.name"#;
    let given = one.machines_list().unwrap()[0].label.clone();
    one.sessions_list(&writer.machine).await.unwrap();
    one.shared_publish(&writer.machine).await.unwrap();
    assert_eq!(writer.says(kept).await, format!("{given}\n600\n"));
    other.sessions_list(&reader.machine).await.unwrap();
    one.machine_rename(&writer.machine, NAME).unwrap();
    one.shared_publish(&writer.machine).await.unwrap();
    assert_eq!(writer.says(kept).await, format!("{NAME}\n600\n"));
    let listed = other.sessions_list(&reader.machine).await.unwrap();
    assert!(listed.sharing.machines_changed);
    assert_eq!(other.machines_list().unwrap()[0].label, NAME);
    other.machine_rename(&reader.machine, "back").unwrap();
    other.shared_publish(&reader.machine).await.unwrap();
    one.sessions_list(&writer.machine).await.unwrap();
    assert_eq!(one.machines_list().unwrap()[0].label, "back");
    other.machine_rename(&reader.machine, "first").unwrap();
    other.shared_publish(&reader.machine).await.unwrap();
    one.machine_rename(&writer.machine, "late").unwrap();
    one.shared_publish(&writer.machine).await.unwrap();
    assert_eq!(writer.says(kept).await, "first\n600\n");
    assert_eq!(one.machines_list().unwrap()[0].label, "first");
}

async fn bench(target: &Target, user: &str) -> Bench {
    let dir = tempfile::tempdir().unwrap();
    let drover = drover_in(dir.path());
    let public_key = drover
        .key_create(Some(ENGINE_PASSPHRASE), false)
        .unwrap()
        .public_key
        .unwrap();
    let mut authorized = std::fs::read_to_string(&target.authorized_keys).unwrap();
    authorized.push_str(&format!("{public_key}\n"));
    std::fs::write(&target.authorized_keys, authorized).unwrap();
    let host_key = drover
        .machine_probe(&target.host, target.port)
        .await
        .unwrap()
        .host_key
        .public_key;
    let machine = drover
        .machine_add(NewMachine {
            label: user.to_string(),
            host: target.host.clone(),
            port: target.port,
            user: user.to_string(),
            host_key: host_key.clone(),
            key: String::new(),
            sign_in: Default::default(),
            password: None,
        })
        .unwrap();
    let vault = DeviceKeyVault::new(Box::new(PassphraseFileStore::new(
        dir.path().join("device_key"),
    )));
    vault.unlock(ENGINE_PASSPHRASE).unwrap();
    let shell = Connection::open(
        &target.host,
        target.port,
        user,
        &parse_host_key(&host_key).unwrap(),
        Credential::Key(vault.private_key().unwrap()),
    )
    .await
    .unwrap();
    Bench {
        dir,
        drover,
        machine: machine.id,
        shell,
        target: (target.host.clone(), target.port, user.to_string(), host_key),
    }
}

fn kept(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

fn sha256_of(bytes: &[u8]) -> &'static str {
    use sha2::{Digest, Sha256};
    kept(
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    )
}

fn counter() -> (TerminalSink, Arc<AtomicUsize>) {
    let received = Arc::new(AtomicUsize::new(0));
    let count = received.clone();
    let sink: TerminalSink = Arc::new(move |_, event| {
        if let TerminalEvent::Data(data) = event {
            count.fetch_add(data.len(), Ordering::Relaxed);
        }
    });
    (sink, received)
}

async fn type_in(drover: &Drover, terminal: u64, text: &str) {
    drover
        .terminal_write(terminal, text.as_bytes().to_vec())
        .await
        .unwrap();
}

async fn the_engine_is_installed_on_request_and_keeps_sessions(target: &Target) {
    let Ok(engine) = bundled_engine() else {
        assert!(
            std::env::var("DROVER_TEST_REQUIRED").is_err(),
            "DROVER_TEST_REQUIRED is set but this build carries no engine"
        );
        eprintln!("skipped: built without the bundled-engine feature");
        return;
    };
    a_machine_without_tmux_gets_the_engine_only_when_asked(target, &engine).await;
    an_older_engine_is_replaced_on_request_and_a_tab_tells_its_state(target, &engine).await;
    a_machine_with_tmux_keeps_its_sessions_beside_the_engine(target).await;
}

const EARLIER_ENGINE: &str = r#"d="$HOME/.local/share/drover/engine"; mkdir -p "$d" && chmod 700 "$d" && printf '%s\n' '#!/bin/sh' 'case "$1" in version) echo "drover-engine 0.7.0 contract 1";; has|kill|title) exit 3;; esac' > "$d/drover-engine" && chmod 700 "$d/drover-engine" && echo placed"#;

async fn tab_state(drover: &Drover, machine: &str, name: StateName) -> TabState {
    let told = |session: &Session| {
        session.tabs[0]
            .state
            .is_some_and(|state| state.name == name)
    };
    let session = wait_session(drover, machine, told).await;
    session.tabs[0].state.unwrap()
}

async fn an_older_engine_is_replaced_on_request_and_a_tab_tells_its_state(
    target: &Target,
    engine: &BundledEngine,
) {
    let bare = bench(target, NO_TMUX_USER).await;
    let drover = &bare.drover;
    let machine = bare.machine.as_str();
    let untouched = bare.says(FOOTPRINT).await;
    assert_eq!(bare.says(EARLIER_ENGINE).await, "placed\n");
    let identity = format!(
        r#"stat -c '%i' {ENGINE_FILE}; sha256sum < {ENGINE_FILE}; ls -A "$HOME/.local/share/drover/engine""#
    );
    let earlier = bare.says(&identity).await;

    let listed = drover.sessions_list(machine).await.unwrap();
    assert!(listed.outdated && listed.engine.is_none() && listed.sessions.is_empty());
    drover
        .machine_test(bare.dir.path(), bare.test())
        .await
        .unwrap();
    drover.machine_reconnect(machine).await.unwrap();
    assert_eq!(bare.says(&identity).await, earlier);

    let forged = BundledEngine {
        system: engine.system,
        version: engine.version,
        binary: engine.binary,
        sha256: kept("0".repeat(64)),
        console: engine.console,
    };
    let truncated = BundledEngine {
        system: engine.system,
        version: engine.version,
        binary: &engine.binary[..engine.binary.len() / 2],
        sha256: engine.sha256,
        console: engine.console,
    };
    let impostor: &'static [u8] = b"#!/bin/sh\necho drover-engine 9.9.9 contract 1\n";
    let another_version = BundledEngine {
        system: engine.system,
        version: engine.version,
        binary: impostor,
        sha256: sha256_of(impostor),
        console: engine.console,
    };
    for refused in [&forged, &truncated, &another_version] {
        let refusal = drover
            .engine_install_from(machine, refused)
            .await
            .unwrap_err();
        assert_eq!(refusal.code(), "engine_install_failed");
        assert_eq!(bare.says(&identity).await, earlier);
    }
    let older = BundledEngine {
        system: engine.system,
        version: "0.6.0",
        binary: engine.binary,
        sha256: engine.sha256,
        console: engine.console,
    };
    drover.engine_install_from(machine, &older).await.unwrap();
    assert_eq!(bare.says(&identity).await, earlier);

    drover.engine_install_from(machine, engine).await.unwrap();
    let placed = format!(
        r#"sha256sum < {ENGINE_FILE}; stat -c '%a' {ENGINE_FILE}; ls -A "$HOME/.local/share/drover/engine""#
    );
    assert_eq!(
        bare.says(&placed).await,
        format!("{}  -\n700\ndrover-engine\n", engine.sha256)
    );
    let replaced = bare.says(&identity).await;
    drover.engine_install_from(machine, engine).await.unwrap();
    assert_eq!(bare.says(&identity).await, replaced);

    let created = drover.session_create(machine, 80, 24).await.unwrap();
    let tab = created.tabs[0].tmux_name.clone();
    assert!(created.tabs[0].engine && created.tabs[0].state.is_none());
    let (sink, bytes, _) = collector();
    let terminal = drover
        .terminal_open(machine, &tab, 80, 24, sink)
        .await
        .unwrap();
    type_in(
        drover,
        terminal,
        "printf '\\033]7501;state=blocked:kind=question:msg=c2VjcmV0\\007'; echo told-$((40+2))\n",
    )
    .await;
    assert!(wait_for(&bytes, "told-42").await);
    let waiting = tab_state(drover, machine, StateName::Waiting).await;
    assert_eq!(waiting.kind, Some(StateKind::Question));
    let listing = bare.says(&format!("{ENGINE_FILE} list")).await;
    assert!(listing.contains("|waiting|question|") && !listing.contains("c2VjcmV0"));
    type_in(drover, terminal, "printf '\\033]7501;state=done\\007'\n").await;
    let done = tab_state(drover, machine, StateName::Done).await;
    assert!(done.kind.is_none() && done.since != waiting.since);
    assert_eq!(tab_state(drover, machine, StateName::Done).await, done);
    drover.terminal_close(terminal).await.unwrap();

    keeps_the_name_as_typed(drover, &bare.reopened(), machine, &created.name).await;
    bare.close_every_tab().await;
    bare.remove_the_engine().await;
    assert_eq!(bare.says(FOOTPRINT).await, untouched);
}

async fn refused_install(bare: &Bench, engine: &BundledEngine, untouched: &str) {
    let refusal = bare
        .drover
        .engine_install_from(&bare.machine, engine)
        .await
        .unwrap_err();
    assert_eq!(refusal.code(), "engine_install_failed");
    assert_eq!(bare.says(FOOTPRINT).await, untouched);
}

async fn a_machine_without_tmux_gets_the_engine_only_when_asked(
    target: &Target,
    engine: &BundledEngine,
) {
    let bare = bench(target, NO_TMUX_USER).await;
    let drover = &bare.drover;
    let machine = bare.machine.as_str();
    let untouched = bare.says(FOOTPRINT).await;
    assert!(untouched.ends_with("end\n") && !untouched.contains("drover"));

    for _ in 0..2 {
        assert_eq!(engine_state(drover, machine).await, Some("engine_required"));
    }
    assert!(matches!(
        drover.session_create(machine, 80, 24).await,
        Err(CoreError::EngineRequired)
    ));
    assert!(matches!(
        drover.machine_test(bare.dir.path(), bare.test()).await,
        Err(CoreError::EngineRequired)
    ));
    let without = bare.reopened().offering_engine_for(None);
    assert!(matches!(
        without.sessions_list(machine).await,
        Err(CoreError::TmuxMissing)
    ));
    assert!(matches!(
        without.session_create(machine, 80, 24).await,
        Err(CoreError::TmuxMissing)
    ));
    assert!(matches!(
        without.machine_test(bare.dir.path(), bare.test()).await,
        Err(CoreError::TmuxMissing)
    ));
    drover.machine_reconnect(machine).await.unwrap();
    drover.reset_connections().await;
    assert_eq!(engine_state(drover, machine).await, Some("engine_required"));
    assert_eq!(bare.says(FOOTPRINT).await, untouched);

    let forged = BundledEngine {
        system: engine.system,
        version: engine.version,
        binary: engine.binary,
        sha256: kept("0".repeat(64)),
        console: engine.console,
    };
    refused_install(&bare, &forged, &untouched).await;
    let truncated = BundledEngine {
        system: engine.system,
        version: engine.version,
        binary: &engine.binary[..engine.binary.len() / 2],
        sha256: engine.sha256,
        console: engine.console,
    };
    refused_install(&bare, &truncated, &untouched).await;
    let impostor: &'static [u8] = b"#!/bin/sh\necho drover-engine 9.9.9 contract 2\n";
    let other_contract = BundledEngine {
        system: engine.system,
        version: engine.version,
        binary: impostor,
        sha256: sha256_of(impostor),
        console: engine.console,
    };
    refused_install(&bare, &other_contract, &untouched).await;
    let malformed = BundledEngine {
        system: engine.system,
        version: engine.version,
        binary: engine.binary,
        sha256: "0; touch /tmp/drover-injected",
        console: engine.console,
    };
    assert_eq!(
        drover
            .engine_install_from(machine, &malformed)
            .await
            .unwrap_err()
            .code(),
        "invalid_input"
    );
    let elsewhere = BundledEngine {
        system: "Linux aarch64",
        version: engine.version,
        binary: engine.binary,
        sha256: engine.sha256,
        console: engine.console,
    };
    assert_eq!(
        drover
            .engine_install_from(machine, &elsewhere)
            .await
            .unwrap_err()
            .code(),
        "engine_unsupported"
    );
    assert_eq!(bare.says(FOOTPRINT).await, untouched);
    assert_eq!(engine_state(drover, machine).await, Some("engine_required"));

    drover.engine_install_from(machine, engine).await.unwrap();
    let placed = r#"d="$HOME/.local/share/drover/engine"; stat -c '%a' "$d" "$d/drover-engine"; ls -A "$d"; sha256sum < "$d/drover-engine""#;
    assert_eq!(
        bare.says(placed).await,
        format!("700\n700\ndrover-engine\n{}  -\n", engine.sha256)
    );
    let identity = format!("stat -c '%i %Y' {ENGINE_FILE}");
    let installed = bare.says(&identity).await;
    drover.engine_install_from(machine, engine).await.unwrap();
    an_engine_in_place_is_kept(&bare, &forged, &installed, &identity).await;
    assert_eq!(bare.says(&identity).await, installed);
    drover
        .machine_test(bare.dir.path(), bare.test())
        .await
        .unwrap();

    assert_eq!(engine_state(drover, machine).await, None);
    assert!(sessions_of(drover, machine).await.is_empty());
    let created = drover.session_create(machine, 80, 24).await.unwrap();
    assert!(created.tabs[0].engine);
    let first = created.tabs[0].tmux_name.clone();
    assert_eq!(first, "drv_auto--1_bash_1");

    let (sink, bytes, exited) = collector();
    let terminal = drover
        .terminal_open(machine, &first, 80, 24, sink)
        .await
        .unwrap();
    type_in(
        drover,
        terminal,
        "echo marker-$((40+2)); seq 1 400; cd /tmp\n",
    )
    .await;
    assert!(
        wait_for(&bytes, "marker-42").await,
        "no echo from the engine"
    );
    assert!(wait_for(&bytes, "\n400\r").await);
    let moved = wait_session(drover, machine, |s| s.tabs[0].directory == "/tmp").await;
    assert!(moved.tabs[0].attached);
    assert_eq!(moved.label, "tmp");
    drover.terminal_resize(terminal, 100, 30).await.unwrap();
    drover.terminal_close(terminal).await.unwrap();
    for _ in 0..50 {
        if *exited.lock().unwrap() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(*exited.lock().unwrap(), "no exit event after close");
    wait_session(drover, machine, |s| !s.tabs[0].attached).await;

    let fresh = bare.reopened();
    let (sink, bytes, _) = collector();
    let again = fresh
        .terminal_open(machine, &first, 80, 24, sink)
        .await
        .unwrap();
    assert!(
        wait_for(&bytes, "marker-42").await,
        "the history did not come back with the session"
    );
    type_in(&fresh, again, "echo again-$((1+1))\n").await;
    assert!(wait_for(&bytes, "again-2").await);
    fresh.terminal_close(again).await.unwrap();

    let second = drover
        .tab_create(machine, "auto--1", TabKind::Bash, Some(&first), 80, 24)
        .await
        .unwrap();
    assert_eq!(second.tmux_name, "drv_auto--1_bash_2");
    assert_eq!(second.directory, "/tmp");
    for title in ["l'été \"quoted\"; $(id) `id` $HOME", "-t x", ""] {
        drover
            .tab_rename(machine, &second.tmux_name, title)
            .await
            .unwrap();
        let listed = sessions_of(drover, machine).await;
        assert_eq!(listed[0].tabs[1].title, title);
    }
    drover
        .session_rename(machine, "auto--1", "demo")
        .await
        .unwrap();
    let other = drover.session_create(machine, 80, 24).await.unwrap();
    assert!(matches!(
        drover.session_rename(machine, &other.name, "demo").await,
        Err(CoreError::SessionExists)
    ));
    let wanted = [other.name.clone(), "demo".to_string()];
    drover.sessions_order(machine, &wanted).await.unwrap();
    let listed = sessions_of(&fresh, machine).await;
    let shown: Vec<(&str, Option<u32>, usize)> = listed
        .iter()
        .map(|session| (session.name.as_str(), session.order, session.tabs.len()))
        .collect();
    assert_eq!(
        shown,
        [
            (other.name.as_str(), Some(1000), 1),
            ("demo", Some(2000), 2)
        ]
    );
    a_tab_is_moved_and_read_back(drover, &fresh, machine, "demo").await;
    assert_eq!(
        bare.tabs().await[1..],
        ["drv_demo_bash_1".to_string(), "drv_demo_bash_2".to_string()]
    );

    let (sink, received) = counter();
    let flooded = drover
        .terminal_open(machine, "drv_demo_bash_1", 80, 24, sink)
        .await
        .unwrap();
    let (sink, bytes, _) = collector();
    let quiet = drover
        .terminal_open(machine, "drv_demo_bash_2", 80, 24, sink)
        .await
        .unwrap();
    type_in(
        drover,
        flooded,
        &format!("yes {}\n", "0123456789".repeat(7)),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let asked = Instant::now();
    type_in(drover, quiet, "echo quick-$((3+4))\n").await;
    assert!(wait_for(&bytes, "quick-7").await);
    assert!(
        asked.elapsed() < Duration::from_secs(2),
        "a flood in one tab delayed another: {:?}",
        asked.elapsed()
    );
    let before = received.load(Ordering::Relaxed);
    tokio::time::sleep(Duration::from_secs(FLOOD_SECONDS)).await;
    let flow = received.load(Ordering::Relaxed) - before;
    assert!(flow > 0, "the flooded tab went silent");
    assert!(
        flow <= ENGINE_RATE * FLOOD_SECONDS as usize * 3 / 2,
        "the flood was not held back: {flow} bytes in {FLOOD_SECONDS} s"
    );
    drover.terminal_write(flooded, vec![3]).await.unwrap();
    drover.terminal_close(flooded).await.unwrap();
    drover.terminal_close(quiet).await.unwrap();

    bare.close_every_tab().await;
    bare.remove_the_engine().await;
    assert_eq!(bare.says(FOOTPRINT).await, untouched);
    assert_eq!(engine_state(drover, machine).await, Some("engine_required"));
}

async fn an_engine_in_place_is_kept(
    bare: &Bench,
    engine: &BundledEngine,
    kept: &str,
    identity: &str,
) {
    bare.drover
        .engine_install_from(&bare.machine, engine)
        .await
        .unwrap();
    assert_eq!(bare.says(identity).await, kept);
}

async fn a_machine_with_tmux_keeps_its_sessions_beside_the_engine(target: &Target) {
    let dev = bench(target, &target.user).await;
    let drover = &dev.drover;
    let machine = dev.machine.as_str();
    let in_tmux = |tab: &str| format!("tmux has-session -t '={tab}' 2>/dev/null && echo tmux");
    let in_engine = |tab: &str| format!("{ENGINE_FILE} has {tab} 2>/dev/null && echo engine");

    let old_name = "auto--1";
    let old_tab = "drv_auto--1_bash_1";
    let seeded = format!("tmux new-session -d -s {old_tab} && echo seeded");
    assert_eq!(dev.says(&seeded).await, "seeded\n");
    let engine_folder = r#"ls -d "$HOME/.local/share/drover" 2>/dev/null; echo end"#;

    let listed = drover.sessions_list(machine).await.unwrap();
    assert!(matches!(listed.engine, Some(CoreError::EngineRequired)));
    assert_eq!(listed.sessions[0].name, old_name);
    assert!(!listed.sessions[0].tabs[0].engine);
    assert!(matches!(
        drover.session_create(machine, 80, 24).await,
        Err(CoreError::EngineRequired)
    ));
    assert!(matches!(
        drover
            .tab_create(machine, old_name, TabKind::Bash, Some(old_tab), 80, 24)
            .await,
        Err(CoreError::EngineRequired)
    ));
    assert!(matches!(
        drover.machine_test(dev.dir.path(), dev.test()).await,
        Err(CoreError::EngineRequired)
    ));
    drover.tab_rename(machine, old_tab, "before").await.unwrap();
    assert_eq!(
        sessions_of(drover, machine).await[0].tabs[0].title,
        "before"
    );
    assert_eq!(dev.tabs().await, [old_tab.to_string()]);
    assert_eq!(dev.says(engine_folder).await, "end\n");

    drover.engine_install(machine).await.unwrap();
    assert_eq!(dev.tabs().await, [old_tab.to_string()]);
    let new = drover.session_create(machine, 80, 24).await.unwrap();
    let new_tab = new.tabs[0].tmux_name.clone();
    assert_ne!(new.name, old_name);
    assert_eq!(dev.says(&in_engine(&new_tab)).await, "engine\n");
    assert_eq!(dev.says(&in_tmux(&new_tab)).await, "");
    let beside = drover
        .tab_create(machine, old_name, TabKind::Bash, Some(old_tab), 80, 24)
        .await
        .unwrap();
    assert_eq!(dev.says(&in_engine(&beside.tmux_name)).await, "engine\n");
    assert_eq!(dev.tabs().await.len(), 3);

    let (sink, bytes, _) = collector();
    let terminal = drover
        .terminal_open(machine, old_tab, 80, 24, sink)
        .await
        .unwrap();
    type_in(drover, terminal, "echo still-$((20+3))\n").await;
    assert!(
        wait_for(&bytes, "still-23").await,
        "the tmux tab stopped answering once the engine was there"
    );
    drover.terminal_close(terminal).await.unwrap();

    drover
        .session_rename(machine, old_name, "mixed")
        .await
        .unwrap();
    assert_eq!(dev.says(&in_tmux("drv_mixed_bash_1")).await, "tmux\n");
    assert_eq!(dev.says(&in_engine("drv_mixed_bash_2")).await, "engine\n");
    for tab in ["drv_mixed_bash_1", "drv_mixed_bash_2"] {
        drover
            .tab_rename(machine, tab, "l'été; $(id)")
            .await
            .unwrap();
    }
    let wanted = [new.name.clone(), "mixed".to_string()];
    drover.sessions_order(machine, &wanted).await.unwrap();
    let listed = sessions_of(drover, machine).await;
    assert_eq!(listed[0].name, new.name);
    assert_eq!(listed[1].order, Some(2000));
    let titles: Vec<&str> = listed[1]
        .tabs
        .iter()
        .map(|tab| tab.title.as_str())
        .collect();
    assert_eq!(titles, ["l'été; $(id)", "l'été; $(id)"]);
    a_tab_is_moved_and_read_back(drover, &dev.reopened(), machine, "mixed").await;
    a_session_is_hidden_for_every_client(drover, &dev.reopened(), machine, "mixed").await;
    let written = drover
        .session_rename(machine, "mixed", TYPED)
        .await
        .unwrap();
    assert_eq!(written, WRITTEN);
    let tabs = [1, 2].map(|index| format!("drv_{WRITTEN}_bash_{index}"));
    assert_eq!(dev.says(&in_tmux(&tabs[0])).await, "tmux\n");
    assert_eq!(dev.says(&in_engine(&tabs[1])).await, "engine\n");
    let listed = sessions_of(&dev.reopened(), machine).await;
    assert!(listed
        .iter()
        .any(|session| session.label == TYPED && session.tabs.len() == 2));
    drover
        .session_rename(machine, WRITTEN, "mixed")
        .await
        .unwrap();

    an_engine_whose_file_is_gone_hides_nothing_and_a_dead_one_blocks_nothing(&dev).await;

    drover.session_delete(machine, "mixed").await.unwrap();
    let left = dev.tabs().await;
    assert!(
        !left.iter().any(|tab| tab.starts_with("drv_mixed_")),
        "{left:?}"
    );
    drover.session_delete(machine, "mixed").await.unwrap();
    dev.close_every_tab().await;
    assert_eq!(dev.says(&in_tmux("drv_mixed_bash_1")).await, "");
    let reader = bench(target, &target.user).await;
    Box::pin(the_name_of_a_machine_reaches_another_client(&dev, &reader)).await;
    let removal = r#"rm -rf "$HOME/.local/share/drover" "/tmp/drover-$(id -u)" && echo removed"#;
    assert_eq!(dev.says(removal).await, "removed\n");
    assert_eq!(dev.says(engine_folder).await, "end\n");
    assert!(sessions_of(drover, machine).await.is_empty());
}

async fn an_engine_whose_file_is_gone_hides_nothing_and_a_dead_one_blocks_nothing(dev: &Bench) {
    let drover = &dev.drover;
    let machine = dev.machine.as_str();
    let listening = r#"grep -c " 00010000 .* /tmp/drover-$(id -u)/2/engine.sock$" /proc/net/unix"#;
    assert_eq!(dev.says(listening).await, "1\n");
    let every_tab = dev.tabs().await;
    let gone = format!("rm {ENGINE_FILE} && echo gone");
    assert_eq!(dev.says(&gone).await, "gone\n");

    assert_eq!(engine_state(drover, machine).await, Some("engine_lost"));
    assert_eq!(dev.tabs().await, ["drv_mixed_bash_1"]);
    let refused = drover.session_create(machine, 80, 24).await.unwrap_err();
    assert_eq!(refused.code(), "engine_lost");
    let refused = drover
        .session_rename(machine, "mixed", "hidden")
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "engine_lost");
    let (sink, bytes, _) = collector();
    let terminal = drover
        .terminal_open(machine, "drv_mixed_bash_1", 80, 24, sink)
        .await
        .unwrap();
    type_in(drover, terminal, "echo beside-$((30+4))\n").await;
    assert!(
        wait_for(&bytes, "beside-34").await,
        "the tmux tab stopped answering while the engine could not be asked"
    );
    drover.terminal_close(terminal).await.unwrap();

    drover.engine_install(machine).await.unwrap();
    assert_eq!(engine_state(drover, machine).await, None);
    assert_eq!(dev.tabs().await, every_tab);
    assert_eq!(dev.says(&gone).await, "gone\n");

    let killed = r#"pkill -9 -u "$(id -u)" -f '^/proc/self/exe serve 2$'; sleep 1; [ -S "/tmp/drover-$(id -u)/2/engine.sock" ] && echo stale; grep -c " /tmp/drover-$(id -u)/2/engine.sock$" /proc/net/unix"#;
    assert_eq!(dev.says(killed).await, "stale\n0\n");
    assert_eq!(engine_state(drover, machine).await, Some("engine_required"));
    assert_eq!(dev.tabs().await, ["drv_mixed_bash_1"]);
    let refused = drover.session_create(machine, 80, 24).await.unwrap_err();
    assert_eq!(refused.code(), "engine_required");
    drover
        .session_rename(machine, "mixed", "after")
        .await
        .unwrap();
    assert_eq!(sessions_of(drover, machine).await[0].name, "after");
    drover
        .session_rename(machine, "after", "mixed")
        .await
        .unwrap();
}

const ONE_ATTEMPT_USER: &str = "strict";

async fn a_server_that_hangs_up_at_the_first_refusal_refuses_the_key(host: &str, port: u16) {
    let dir = tempfile::tempdir().unwrap();
    let stranger = drover_in(dir.path());
    stranger
        .key_create(Some("a passphrase nobody authorised"), false)
        .unwrap();
    let probe = stranger.machine_probe(host, port).await.unwrap();
    let test = || MachineTest {
        host: host.to_string(),
        port,
        user: ONE_ATTEMPT_USER.to_string(),
        host_key: probe.host_key.public_key.clone(),
        key: String::new(),
        file: None,
        sign_in: Default::default(),
        password: None,
        machine_id: None,
    };
    for _ in 0..4 {
        assert!(matches!(
            stranger.machine_test(dir.path(), test()).await,
            Err(CoreError::AuthFailed)
        ));
    }
}

async fn counting_proxy(host: String, port: u16) -> (u16, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let local = listener.local_addr().unwrap().port();
    let accepted = Arc::new(AtomicUsize::new(0));
    let count = accepted.clone();
    tokio::spawn(async move {
        while let Ok((mut client, _)) = listener.accept().await {
            count.fetch_add(1, Ordering::SeqCst);
            let host = host.clone();
            tokio::spawn(async move {
                if let Ok(mut server) = TcpStream::connect((host.as_str(), port)).await {
                    let _ = tokio::io::copy_bidirectional(&mut client, &mut server).await;
                }
            });
        }
    });
    (local, accepted)
}

async fn a_key_is_tried_before_anything_is_saved(
    host: &str,
    port: u16,
    user: &str,
    authorized_keys: &str,
) {
    let dir = tempfile::tempdir().unwrap();
    let drover = tmux_only(dir.path());
    let public_key = drover
        .key_create(Some("a passphrase of its own"), false)
        .unwrap()
        .public_key
        .unwrap();
    let (proxy, accepted) = counting_proxy(host.to_string(), port).await;
    let probe = drover.machine_probe("127.0.0.1", proxy).await.unwrap();
    assert!(!probe.windows);
    assert!(!probe.windows_engine);
    assert!(probe.check_command.starts_with("ssh-keygen -lf /etc/ssh/"));
    let other = tempfile::tempdir().unwrap();
    let carrying = tmux_only(other.path()).carrying_engine_for("Windows x86_64");
    let probe_of_carrying = carrying.machine_probe("127.0.0.1", proxy).await.unwrap();
    assert!(probe_of_carrying.windows_engine && !probe_of_carrying.windows);
    let test = |key_file: Option<&str>| MachineTest {
        host: "127.0.0.1".to_string(),
        port: proxy,
        user: user.to_string(),
        host_key: probe.host_key.public_key.clone(),
        key: String::new(),
        file: key_file.map(|path| KeyFileChoice {
            path: path.to_string(),
            file_passphrase: None,
        }),
        sign_in: Default::default(),
        password: None,
        machine_id: None,
    };

    assert!(matches!(
        drover.machine_test(dir.path(), test(None)).await,
        Err(CoreError::AuthFailed)
    ));
    let mut authorized = std::fs::read_to_string(authorized_keys).unwrap();
    authorized.push_str(&format!("{public_key}\n"));
    std::fs::write(authorized_keys, &authorized).unwrap();
    drover.machine_test(dir.path(), test(None)).await.unwrap();

    let restricted = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let restricted_file = dir.path().join("id_restricted");
    std::fs::write(
        &restricted_file,
        &*restricted.to_openssh(LineEnding::LF).unwrap(),
    )
    .unwrap();
    authorized.push_str(&format!(
        "command=\"export PATH=/nonexistent; eval \\\"$SSH_ORIGINAL_COMMAND\\\"\" {}\n",
        restricted.public_key().to_openssh().unwrap()
    ));
    std::fs::write(authorized_keys, &authorized).unwrap();
    let restricted_path = restricted_file.to_str().unwrap().to_string();
    assert!(matches!(
        drover
            .machine_test(dir.path(), test(Some(&restricted_path)))
            .await,
        Err(CoreError::TmuxMissing)
    ));
    assert!(drover.machines_list().unwrap().is_empty());
    assert!(!std::fs::read_to_string(dir.path().join("config.json"))
        .unwrap()
        .contains("id_restricted"));

    let other = tempfile::tempdir().unwrap();
    let stranger = drover_in(other.path());
    stranger
        .key_create(Some("yet another passphrase"), false)
        .unwrap();
    let machine = stranger
        .machine_add(NewMachine {
            label: "refused".to_string(),
            host: "127.0.0.1".to_string(),
            port: proxy,
            user: user.to_string(),
            host_key: probe.host_key.public_key.clone(),
            key: String::new(),
            sign_in: Default::default(),
            password: None,
        })
        .unwrap();
    let before = accepted.load(Ordering::SeqCst);
    for _ in 0..10 {
        assert!(matches!(
            stranger.sessions_list(&machine.id).await,
            Err(CoreError::AuthFailed)
        ));
    }
    assert_eq!(accepted.load(Ordering::SeqCst), before + 1);

    let mut others = Vec::new();
    for _ in 0..4 {
        let twin = stranger
            .machine_add(NewMachine {
                label: "refused too".to_string(),
                host: "127.0.0.1".to_string(),
                port: proxy,
                user: user.to_string(),
                host_key: probe.host_key.public_key.clone(),
                key: String::new(),
                sign_in: Default::default(),
                password: None,
            })
            .unwrap();
        others.push(twin.id);
    }
    let answers = tokio::join!(
        stranger.sessions_list(&others[0]),
        stranger.sessions_list(&others[1]),
        stranger.sessions_list(&others[2]),
        stranger.sessions_list(&others[3]),
    );
    for answer in [answers.0, answers.1, answers.2, answers.3] {
        assert!(matches!(answer, Err(CoreError::AuthFailed)));
    }
    assert_eq!(accepted.load(Ordering::SeqCst), before + 5);
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot really an image";

#[tokio::test(flavor = "multi_thread")]
async fn this_computer_keeps_sessions_without_a_connection() {
    let Ok(engine) = bundled_engine() else {
        assert!(
            std::env::var("DROVER_TEST_REQUIRED").is_err(),
            "DROVER_TEST_REQUIRED is set but this build carries no engine"
        );
        eprintln!("skipped: built without the bundled-engine feature");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let runtime = tempfile::tempdir().unwrap();
    let file = dir.path().join("engine/drover-engine");
    let images = dir.path().join("images");
    let local = LocalEngine::at(engine.system, file.clone(), images.clone())
        .keeping_its_runtime_in(runtime.path());
    let drover = drover_in(dir.path()).with_local_engine(local);
    let machine = drover.machine_add_local("This computer").unwrap();
    assert!(machine.local && machine.host.is_empty() && machine.host_key.is_empty());

    assert_eq!(
        engine_state(&drover, &machine.id).await,
        Some("engine_required")
    );
    assert!(matches!(
        drover.session_create(&machine.id, 100, 30).await,
        Err(CoreError::EngineRequired)
    ));
    assert!(!file.exists());
    let older = BundledEngine {
        version: "0.0.1",
        ..engine
    };
    let refused = drover.engine_install_from(&machine.id, &older).await;
    assert_eq!(refused.unwrap_err().code(), "engine_install_failed");
    assert!(!file.exists());

    drover
        .engine_install_from(&machine.id, &engine)
        .await
        .unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), engine.binary);
    assert_eq!(engine_state(&drover, &machine.id).await, None);
    assert!(sessions_of(&drover, &machine.id).await.is_empty());

    let folder = dir.path().join("it's here; $(id) & `x`");
    std::fs::create_dir(&folder).unwrap();
    let created = drover.session_create(&machine.id, 100, 30).await.unwrap();
    let first = created.tabs[0].tmux_name.clone();
    assert!(created.tabs[0].engine);
    let (sink, bytes, exited) = collector();
    let terminal = drover
        .terminal_open(&machine.id, &first, 100, 30, sink)
        .await
        .unwrap();
    type_in(
        &drover,
        terminal,
        &format!(
            "cd '{}' && echo moved-$((6*7))\r",
            folder.display().to_string().replace('\'', "'\\''")
        ),
    )
    .await;
    assert!(wait_for(&bytes, "moved-42").await);
    let there = wait_session(&drover, &machine.id, |session| {
        session.tabs[0].directory == folder.to_str().unwrap()
    })
    .await;
    assert!(there.tabs[0].attached);
    let second = drover
        .tab_create(
            &machine.id,
            &created.name,
            TabKind::Bash,
            Some(&first),
            100,
            30,
        )
        .await
        .unwrap();
    assert_eq!(second.directory, folder.to_str().unwrap());
    let third = drover
        .tab_create(&machine.id, &created.name, TabKind::Bash, None, 100, 30)
        .await
        .unwrap();
    assert_eq!(third.index, 3);

    drover.terminal_resize(terminal, 132, 43).await.unwrap();
    type_in(&drover, terminal, "stty size\r").await;
    assert!(wait_for(&bytes, "43 132").await);

    let title = "l'été; $(id) & `x`";
    drover.tab_rename(&machine.id, &first, title).await.unwrap();
    assert!(drover.tab_rename(&machine.id, &first, "a|b").await.is_err());
    assert!(drover
        .tab_rename(&machine.id, "drv_a_bash_1; id", "a")
        .await
        .is_err());
    drover
        .session_rename(&machine.id, &created.name, "desk")
        .await
        .unwrap();
    let renamed = wait_session(&drover, &machine.id, |session| session.name == "desk").await;
    assert_eq!(renamed.tabs.len(), 3);
    assert_eq!(renamed.tabs[0].title, title);
    let other = drover.session_create(&machine.id, 80, 24).await.unwrap();
    assert!(matches!(
        drover
            .session_rename(&machine.id, &other.name, "desk")
            .await,
        Err(CoreError::SessionExists)
    ));
    drover
        .sessions_order(&machine.id, &[other.name.clone(), "desk".to_string()])
        .await
        .unwrap();
    let ordered: Vec<String> = sessions_of(&drover, &machine.id)
        .await
        .into_iter()
        .map(|session| session.name)
        .collect();
    assert_eq!(ordered, [other.name.clone(), "desk".to_string()]);
    a_tab_is_moved_and_read_back(&drover, &drover, &machine.id, "desk").await;

    let typed = drover
        .image_upload(&machine.id, PNG.to_vec())
        .await
        .unwrap();
    let saved = std::fs::read_dir(&images).unwrap().next().unwrap().unwrap();
    assert!(typed.contains(saved.file_name().to_str().unwrap()));
    assert_eq!(std::fs::read(saved.path()).unwrap(), PNG);

    drover.terminal_close(terminal).await.unwrap();
    for _ in 0..100 {
        if *exited.lock().unwrap() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(*exited.lock().unwrap());
    assert!(drover
        .terminal_write(terminal, b"late".to_vec())
        .await
        .is_err());
    let (again, replayed, _) = collector();
    let reattached = drover
        .terminal_open(&machine.id, "drv_desk_bash_1", 100, 30, again)
        .await
        .unwrap();
    assert!(wait_for(&replayed, "moved-42").await);
    drover.terminal_close(reattached).await.unwrap();

    for session in sessions_of(&drover, &machine.id).await {
        for tab in session.tabs {
            drover.tab_kill(&machine.id, &tab.tmux_name).await.unwrap();
        }
    }
    drover
        .tab_kill(&machine.id, "drv_desk_bash_1")
        .await
        .unwrap();
    assert!(sessions_of(&drover, &machine.id).await.is_empty());
    drover.machine_remove(&machine.id).await.unwrap();
    assert!(drover.machines_list().unwrap().is_empty());
}
