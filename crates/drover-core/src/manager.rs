use crate::error::CoreError;
use crate::keys::{DeviceKeyVault, KeyStatus};
use crate::machines::{validate_host, validate_user, Machine, MachineStore, NewMachine};
use crate::names::{tmux_name, validate_session_name, TabKind};
use crate::ssh::{
    next_output, parse_host_key, probe_host_key, Connection, HostKeyInfo, TerminalOutput,
    TerminalWriter,
};
use crate::tmux::{self, Session, Tab};
use rand::RngExt;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::sync::{Mutex, Notify};

pub enum TerminalEvent {
    Data(Vec<u8>),
    Exit,
}

pub type TerminalSink = Arc<dyn Fn(u64, TerminalEvent) + Send + Sync>;

const LABEL_MAX: usize = 64;

type MachineLink = Arc<Mutex<Option<Arc<Connection>>>>;

struct OpenTerminal {
    writer: TerminalWriter,
    closing: Notify,
}

pub struct Drover {
    vault: DeviceKeyVault,
    machines: MachineStore,
    connections: Mutex<HashMap<String, MachineLink>>,
    terminals: Arc<Mutex<HashMap<u64, Arc<OpenTerminal>>>>,
    next_terminal: AtomicU64,
}

impl Drover {
    pub fn new(vault: DeviceKeyVault, machines: MachineStore) -> Self {
        Self {
            vault,
            machines,
            connections: Mutex::new(HashMap::new()),
            terminals: Arc::new(Mutex::new(HashMap::new())),
            next_terminal: AtomicU64::new(1),
        }
    }

    pub fn key_status(&self) -> Result<KeyStatus, CoreError> {
        self.vault.status()
    }

    pub fn key_create(&self, passphrase: Option<&str>) -> Result<KeyStatus, CoreError> {
        self.vault.create(passphrase)
    }

    pub fn key_unlock(&self, passphrase: &str) -> Result<KeyStatus, CoreError> {
        self.vault.unlock(passphrase)
    }

    pub fn machines_list(&self) -> Result<Vec<Machine>, CoreError> {
        self.machines.list()
    }

    pub async fn machine_probe(&self, host: &str, port: u16) -> Result<HostKeyInfo, CoreError> {
        validate_host(host)?;
        probe_host_key(host, port).await
    }

    pub fn machine_add(&self, new: NewMachine) -> Result<Machine, CoreError> {
        let label = new.label.trim();
        if label.is_empty() || label.chars().count() > LABEL_MAX {
            return Err(CoreError::InvalidInput("label".to_string()));
        }
        validate_host(&new.host)?;
        validate_user(&new.user)?;
        let host_key = HostKeyInfo::from_public_key(&parse_host_key(&new.host_key)?)?;
        let id: u64 = rand::rng().random();
        let machine = Machine {
            id: format!("{id:016x}"),
            label: label.to_string(),
            host: new.host,
            port: new.port,
            user: new.user,
            host_key: host_key.public_key,
            host_key_fingerprint: host_key.fingerprint,
        };
        self.machines.add(machine.clone())?;
        Ok(machine)
    }

    pub async fn machine_remove(&self, id: &str) -> Result<(), CoreError> {
        self.machines.remove(id)?;
        self.drop_connection(id).await;
        self.connections.lock().await.remove(id);
        Ok(())
    }

    pub async fn machine_trust_host_key(
        &self,
        id: &str,
        host_key: &str,
    ) -> Result<Machine, CoreError> {
        let info = HostKeyInfo::from_public_key(&parse_host_key(host_key)?)?;
        let machine = self
            .machines
            .replace_host_key(id, &info.public_key, &info.fingerprint)?;
        self.drop_connection(id).await;
        Ok(machine)
    }

    async fn link(&self, id: &str) -> MachineLink {
        self.connections
            .lock()
            .await
            .entry(id.to_string())
            .or_default()
            .clone()
    }

    async fn drop_connection(&self, id: &str) {
        let link = self.link(id).await;
        let previous = link.lock().await.take();
        if let Some(connection) = previous {
            connection.close().await;
        }
    }

    async fn connection(&self, machine_id: &str) -> Result<Arc<Connection>, CoreError> {
        let link = self.link(machine_id).await;
        let mut current = link.lock().await;
        if let Some(existing) = current.as_ref() {
            if !existing.is_closed() {
                return Ok(existing.clone());
            }
        }
        let machine = self.machines.get(machine_id)?;
        let device_key = self.vault.private_key()?;
        let host_key = parse_host_key(&machine.host_key)?;
        let connection = Arc::new(
            Connection::open(
                &machine.host,
                machine.port,
                &machine.user,
                &host_key,
                device_key,
            )
            .await?,
        );
        *current = Some(connection.clone());
        Ok(connection)
    }

    async fn run(&self, machine_id: &str, command: &str) -> Result<String, CoreError> {
        let connection = self.connection(machine_id).await?;
        let output = match connection.exec(command).await {
            Ok(output) => output,
            Err(CoreError::Ssh(_)) => {
                self.drop_connection(machine_id).await;
                self.connection(machine_id).await?.exec(command).await?
            }
            Err(err) => return Err(err),
        };
        if output
            .stdout
            .lines()
            .any(|line| line.trim() == tmux::NO_TMUX_MARKER)
        {
            return Err(CoreError::TmuxMissing);
        }
        match output.status {
            Some(0) => Ok(output.stdout),
            _ => Err(CoreError::RemoteCommand(output.stderr.trim().to_string())),
        }
    }

    pub async fn sessions_list(&self, machine_id: &str) -> Result<Vec<Session>, CoreError> {
        let output = self.run(machine_id, &tmux::list_command()).await?;
        tmux::parse_list(&output)
    }

    pub async fn tab_create(
        &self,
        machine_id: &str,
        session: &str,
        kind: TabKind,
        directory: Option<&str>,
        cols: u32,
        rows: u32,
    ) -> Result<Tab, CoreError> {
        validate_session_name(session)?;
        let existing = self.sessions_list(machine_id).await?;
        let inherited = existing
            .iter()
            .find(|s| s.name == session)
            .map(|s| s.directory.clone());
        let directory = directory
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .map(str::to_string)
            .or(inherited);
        let index = tmux::next_index(&existing, session);
        let name = tmux_name(session, kind, index)?;
        let command = tmux::create_command(&name, directory.as_deref(), cols, rows)?;
        let output = self.run(machine_id, &command).await?;
        if output
            .lines()
            .any(|line| line.trim() == tmux::NO_DIRECTORY_MARKER)
        {
            return Err(CoreError::DirectoryMissing(directory.unwrap_or_default()));
        }
        Ok(Tab {
            tmux_name: name,
            kind,
            index,
            attached: false,
            idle_seconds: 0,
        })
    }

    pub async fn tab_kill(&self, machine_id: &str, tmux_name: &str) -> Result<(), CoreError> {
        self.run(machine_id, &tmux::kill_command(tmux_name)?)
            .await?;
        Ok(())
    }

    pub async fn terminal_open(
        &self,
        machine_id: &str,
        tmux_name: &str,
        cols: u32,
        rows: u32,
        sink: TerminalSink,
    ) -> Result<u64, CoreError> {
        let command = tmux::attach_command(tmux_name)?;
        let connection = self.connection(machine_id).await?;
        let (writer, mut reader) = match connection.open_terminal(&command, cols, rows).await {
            Ok(pair) => pair,
            Err(CoreError::Ssh(_)) => {
                self.drop_connection(machine_id).await;
                self.connection(machine_id)
                    .await?
                    .open_terminal(&command, cols, rows)
                    .await?
            }
            Err(err) => return Err(err),
        };
        let id = self.next_terminal.fetch_add(1, Ordering::Relaxed);
        let open = Arc::new(OpenTerminal {
            writer,
            closing: Notify::new(),
        });
        self.terminals.lock().await.insert(id, open.clone());
        let terminals = self.terminals.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = open.closing.notified() => break,
                    output = next_output(&mut reader) => match output {
                        TerminalOutput::Data(data) => sink(id, TerminalEvent::Data(data)),
                        TerminalOutput::Closed => break,
                    },
                }
            }
            terminals.lock().await.remove(&id);
            sink(id, TerminalEvent::Exit);
        });
        Ok(id)
    }

    async fn terminal(&self, id: u64) -> Result<Arc<OpenTerminal>, CoreError> {
        self.terminals
            .lock()
            .await
            .get(&id)
            .cloned()
            .ok_or(CoreError::TerminalNotFound)
    }

    pub async fn terminal_write(&self, id: u64, data: Vec<u8>) -> Result<(), CoreError> {
        self.terminal(id).await?.writer.write(data).await
    }

    pub async fn terminal_resize(&self, id: u64, cols: u32, rows: u32) -> Result<(), CoreError> {
        self.terminal(id).await?.writer.resize(cols, rows).await
    }

    pub async fn terminal_close(&self, id: u64) -> Result<(), CoreError> {
        if let Some(open) = self.terminals.lock().await.remove(&id) {
            open.writer.close().await;
            open.closing.notify_one();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::SelectedStore;
    use std::time::{Duration, Instant};
    use tokio::net::TcpListener;

    async fn silent_port() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((socket, _)) = listener.accept().await {
                held.push(socket);
            }
        });
        port
    }

    async fn closed_port() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        listener.local_addr().unwrap().port()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_machine_that_does_not_answer_does_not_block_the_others() {
        let dir = tempfile::tempdir().unwrap();
        let drover = Arc::new(Drover::new(
            DeviceKeyVault::new(Box::new(SelectedStore::new(dir.path(), None))),
            MachineStore::new(dir.path().join("machines.json")),
        ));
        let any_key = drover
            .key_create(Some("a long passphrase"))
            .unwrap()
            .public_key
            .unwrap();
        let mut ids = Vec::new();
        for (label, port) in [
            ("silent", silent_port().await),
            ("closed", closed_port().await),
        ] {
            let machine = drover
                .machine_add(NewMachine {
                    label: label.to_string(),
                    host: "127.0.0.1".to_string(),
                    port,
                    user: "dev".to_string(),
                    host_key: any_key.clone(),
                })
                .unwrap();
            ids.push(machine.id);
        }

        let waiting = {
            let drover = drover.clone();
            let silent = ids[0].clone();
            tokio::spawn(async move { drover.sessions_list(&silent).await })
        };
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!waiting.is_finished());

        let started = Instant::now();
        let answer = drover.sessions_list(&ids[1]).await;
        assert!(matches!(answer, Err(CoreError::Unreachable(_))));
        assert!(started.elapsed() < Duration::from_secs(3));
        waiting.abort();
    }
}
