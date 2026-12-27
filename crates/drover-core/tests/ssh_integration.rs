use drover_core::config::ConfigStore;
use drover_core::keys::{DeviceKeyVault, PassphraseFileStore, Secret};
use drover_core::machines::NewMachine;
use drover_core::names::TabKind;
use drover_core::shelf::KeyShelf;
use drover_core::ssh::{parse_host_key, Connection};
use drover_core::tmux::Session;
use drover_core::{CoreError, Drover, TerminalEvent, TerminalSink};
use russh::keys::ssh_key::private::{KeypairData, RsaKeypair};
use russh::keys::ssh_key::LineEnding;
use russh::keys::{Algorithm, PrivateKey};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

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

fn collector() -> (TerminalSink, Captured, Flag) {
    let bytes = Arc::new(Mutex::new(Vec::new()));
    let exited = Arc::new(Mutex::new(false));
    let (b, e) = (bytes.clone(), exited.clone());
    let sink: TerminalSink = Arc::new(move |_, event| match event {
        TerminalEvent::Data(data) => b.lock().unwrap().extend_from_slice(&data),
        TerminalEvent::Exit => *e.lock().unwrap() = true,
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
        last = drover.sessions_list(machine).await.unwrap();
        if let Some(session) = last.iter().find(|session| ready(session)) {
            return session.clone();
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the session never got there: {last:?}");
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
    let drover = drover_in(dir.path());
    let key = drover.key_create(Some("integration passphrase")).unwrap();
    std::fs::write(
        &target.authorized_keys,
        format!("{}\n", key.public_key.unwrap()),
    )
    .unwrap();

    let host_key = drover
        .machine_probe(&target.host, target.port)
        .await
        .unwrap();
    assert!(host_key.fingerprint.starts_with("SHA256:"));
    let machine = drover
        .machine_add(NewMachine {
            label: "container".to_string(),
            host: target.host.clone(),
            port: target.port,
            user: target.user.clone(),
            host_key: host_key.public_key.clone(),
            key: String::new(),
        })
        .unwrap();

    assert!(drover.sessions_list(&machine.id).await.unwrap().is_empty());
    let created = drover.session_create(&machine.id, 80, 24).await.unwrap();
    assert_eq!(created.name, "auto--1");
    let automatic_tab = created.tabs[0].tmux_name.clone();
    assert_eq!(automatic_tab, "drv_auto--1_bash_1");

    let (sink, _, _) = collector();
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
        .terminal_write(
            shell,
            b"printf '#!/bin/bash\\nsleep 60\\n' > /tmp/claude && chmod +x /tmp/claude && /tmp/claude\n"
                .to_vec(),
        )
        .await
        .unwrap();
    wait_session(&drover, &machine.id, |s| s.tabs[0].kind == TabKind::Claude).await;

    drover
        .session_rename(&machine.id, "auto--1", "demo")
        .await
        .unwrap();
    let renamed = drover.sessions_list(&machine.id).await.unwrap();
    assert_eq!(renamed.len(), 1);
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
    wait_session(&drover, &machine.id, |s| s.tabs[0].kind == TabKind::Bash).await;
    drover
        .terminal_write(
            shell,
            "cd /tmp && rm -f /tmp/claude && rmdir '/tmp/été dir'\n"
                .as_bytes()
                .to_vec(),
        )
        .await
        .unwrap();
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
        let sessions = drover.sessions_list(&machine.id).await.unwrap();
        if sessions[0].tabs.iter().all(|t| !t.attached) {
            detached = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(detached, "the tmux client stayed attached after close");

    let fresh = drover_in(dir.path());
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
    let wanted = ["demo".to_string(), other.name.clone()];
    fresh.sessions_order(&machine.id, &wanted).await.unwrap();
    let reader = drover_in(dir.path());
    reader.key_unlock("integration passphrase").unwrap();
    let placed = |sessions: Vec<Session>| -> Vec<(String, Option<u32>)> {
        sessions
            .into_iter()
            .map(|session| (session.name, session.order))
            .collect()
    };
    assert_eq!(
        placed(reader.sessions_list(&machine.id).await.unwrap()),
        [("demo".to_string(), Some(1)), (other.name.clone(), Some(2))]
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
        placed(reader.sessions_list(&machine.id).await.unwrap()),
        [
            ("demo".to_string(), Some(1)),
            ("alpha".to_string(), Some(2))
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
        let sessions = reader.sessions_list(&machine.id).await.unwrap();
        let alpha = sessions
            .iter()
            .find(|session| session.name == "alpha")
            .unwrap();
        assert_eq!(alpha.tabs[0].title, title);
        assert_eq!(alpha.order, Some(2));
    }
    fresh.tab_kill(&machine.id, &added.tmux_name).await.unwrap();

    fresh.tab_kill(&machine.id, &tab_name).await.unwrap();
    fresh.tab_kill(&machine.id, &second_name).await.unwrap();
    assert!(fresh.sessions_list(&machine.id).await.unwrap().is_empty());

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
    assert!(fresh.sessions_list(&machine.id).await.unwrap().is_empty());

    let own = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let own_file = dir.path().join("id_own");
    std::fs::write(&own_file, &*own.to_openssh(LineEnding::LF).unwrap()).unwrap();
    let shelved = drover_in(dir.path()).with_shelf(Box::new(MemoryShelf::default()));
    let added = shelved
        .key_add(dir.path(), own_file.to_str().unwrap(), None)
        .unwrap();
    shelved
        .machine_set_key(&machine.id, &added.name)
        .await
        .unwrap();
    assert!(matches!(
        shelved.sessions_list(&machine.id).await,
        Err(CoreError::AuthFailed)
    ));
    let mut authorized = std::fs::read_to_string(&target.authorized_keys).unwrap();
    authorized.push_str(&format!("{}\n", added.public_key));
    std::fs::write(&target.authorized_keys, authorized).unwrap();
    assert!(shelved.sessions_list(&machine.id).await.unwrap().is_empty());

    let direct_vault = DeviceKeyVault::new(Box::new(PassphraseFileStore::new(
        dir.path().join("device_key"),
    )));
    direct_vault.unlock("integration passphrase").unwrap();
    let direct = Connection::open(
        &target.host,
        target.port,
        &target.user,
        &parse_host_key(&host_key.public_key).unwrap(),
        direct_vault.private_key().unwrap(),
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
        .key_create(Some("another passphrase"))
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
        })
        .unwrap();
    assert!(matches!(
        stranger.sessions_list(&unknown.id).await,
        Err(CoreError::AuthFailed)
    ));

    let forged = stranger
        .machine_add(NewMachine {
            label: "forged".to_string(),
            host: target.host,
            port: target.port,
            user: target.user,
            host_key: stranger_key,
            key: String::new(),
        })
        .unwrap();
    match stranger.sessions_list(&forged.id).await {
        Err(CoreError::HostKeyChanged(fingerprint)) => {
            assert_eq!(fingerprint, host_key.fingerprint)
        }
        other => panic!(
            "expected a host key refusal, got {:?}",
            other.map(|s| s.len())
        ),
    }
}
