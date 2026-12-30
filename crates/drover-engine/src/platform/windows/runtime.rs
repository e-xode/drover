use crate::failure::Failure;
use crate::windows_text::{namespace, pipe_leaf};
use drover_winsys::{build_number, Identity, Listener, Pipe};
use std::env;
use std::path::{Path, PathBuf};

pub const BASE_VARIABLE: &str = "DROVER_ENGINE_NAMESPACE";
pub const GENERATION: &str = "2";
const DATA_VARIABLE: &str = "LOCALAPPDATA";
const ENGINE_FOLDER: &str = "drover-engine";

pub struct Runtime {
    identity: Identity,
    leaf: String,
    kept: Option<PathBuf>,
}

pub fn system_build() -> u32 {
    build_number()
}

fn own_namespace() -> Result<Option<String>, Failure> {
    let Some(value) = env::var_os(BASE_VARIABLE) else {
        return Ok(None);
    };
    let word = value.to_str().and_then(namespace);
    word.map(|word| Some(word.to_string()))
        .ok_or(Failure::UnsafeRuntime)
}

fn kept_of(level: &str, namespace: Option<&str>) -> Option<PathBuf> {
    let folder = PathBuf::from(env::var_os(DATA_VARIABLE)?).join(ENGINE_FOLDER);
    let suffix = namespace.map_or_else(String::new, |namespace| format!("-{namespace}"));
    folder
        .is_absolute()
        .then(|| folder.join(format!("sessions-{level}{suffix}.tabs")))
}

impl Runtime {
    pub fn locate() -> Result<Self, Failure> {
        let identity = Identity::current()?;
        let namespace = own_namespace()?;
        let leaf = pipe_leaf(
            &identity.sid,
            identity.level.word(),
            GENERATION,
            namespace.as_deref(),
        );
        let kept = kept_of(identity.level.word(), namespace.as_deref());
        Ok(Self {
            identity,
            leaf,
            kept,
        })
    }

    pub fn kept(&self) -> Option<&Path> {
        self.kept.as_deref()
    }

    pub fn connect(&self) -> Result<Option<Pipe>, Failure> {
        let Some(pipe) = Pipe::connect(&self.leaf)? else {
            return Ok(None);
        };
        if pipe.reserved_for(&self.identity)? && self.identity.trusts(&pipe.server()?) {
            Ok(Some(pipe))
        } else {
            Err(Failure::UnsafeRuntime)
        }
    }

    pub fn listen(&self) -> Result<Option<Listener>, Failure> {
        if let Some(listener) = Listener::create(&self.leaf, &self.identity)? {
            return Ok(Some(listener));
        }
        match self.connect()? {
            Some(_) => Ok(None),
            None => Err(Failure::UnsafeRuntime),
        }
    }

    pub fn admits(&self, pipe: &Pipe) -> bool {
        pipe.client()
            .is_ok_and(|client| self.identity.trusts(&client))
    }
}
