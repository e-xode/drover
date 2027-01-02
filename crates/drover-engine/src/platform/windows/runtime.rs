use crate::failure::{report, Failure};
use crate::machine::Files;
use crate::windows_text::{namespace, pipe_leaf};
use drover_winsys::{build_number, Identity, Level, Listener, Pipe};
use std::env;
use std::path::{Path, PathBuf};

pub const BASE_VARIABLE: &str = "DROVER_ENGINE_NAMESPACE";
pub const GENERATION: &str = "2";
const DATA_VARIABLE: &str = "LOCALAPPDATA";
const ENGINE_FOLDER: &str = "drover-engine";
const COMPUTER_VARIABLE: &str = "COMPUTERNAME";

pub struct Runtime {
    identity: Identity,
    leaf: String,
    kept: Option<PathBuf>,
    above: Option<(String, PathBuf)>,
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

fn engine_folder() -> Option<PathBuf> {
    let folder = PathBuf::from(env::var_os(DATA_VARIABLE)?).join(ENGINE_FOLDER);
    folder.is_absolute().then_some(folder)
}

fn kept_of(level: &str, namespace: Option<&str>) -> Option<PathBuf> {
    let suffix = namespace.map_or_else(String::new, |namespace| format!("-{namespace}"));
    engine_folder().map(|folder| folder.join(format!("sessions-{level}{suffix}.tabs")))
}

pub fn machine_files() -> Option<Files> {
    let namespace = own_namespace().map_err(report).ok()?;
    let computer = env::var(COMPUTER_VARIABLE).ok();
    engine_folder()
        .map(|folder| Files::in_folder(&folder, namespace.as_deref(), computer.as_deref()))
}

impl Runtime {
    pub fn locate() -> Result<Self, Failure> {
        Ok(Self::of(Identity::current()?, own_namespace()?.as_deref()))
    }

    fn of(identity: Identity, namespace: Option<&str>) -> Self {
        let leaf_of = |level: Level| pipe_leaf(&identity.sid, level.word(), GENERATION, namespace);
        let leaf = leaf_of(identity.level);
        let kept = kept_of(identity.level.word(), namespace);
        let above = (identity.level == Level::Medium)
            .then(|| kept_of(Level::High.word(), namespace))
            .flatten()
            .map(|path| (leaf_of(Level::High), path));
        Self {
            identity,
            leaf,
            kept,
            above,
        }
    }

    pub fn kept(&self) -> Option<&Path> {
        self.kept.as_deref()
    }

    pub fn left_above(&self) -> Option<&Path> {
        let (leaf, path) = self.above.as_ref()?;
        let unheld = path.symlink_metadata().is_ok() && matches!(Pipe::connect(leaf), Ok(None));
        unheld.then_some(path)
    }

    pub fn steps_down(&self) -> Result<bool, Failure> {
        Ok(self.identity.steps_down()?)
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn the_list_left_above_is_taken_only_while_no_engine_up_there_holds_its_pipe() {
        let own = Identity::current().unwrap();
        let namespace = format!("above-{}", std::process::id());
        let of = |level: Level| {
            let identity = Identity {
                sid: own.sid.clone(),
                level,
            };
            Runtime::of(identity, Some(&namespace))
        };
        assert_eq!(of(Level::High).left_above(), None);
        assert_eq!(of(Level::System).left_above(), None);
        let medium = of(Level::Medium);
        assert_eq!(medium.left_above(), None);
        let high = of(Level::High).kept().unwrap().to_path_buf();
        fs::create_dir_all(high.parent().unwrap()).unwrap();
        fs::write(&high, "drover-tabs 1 0\n").unwrap();
        assert_eq!(medium.left_above(), Some(high.as_path()));
        let leaf = pipe_leaf(&own.sid, "high", GENERATION, Some(&namespace));
        let up_there = Identity {
            sid: own.sid.clone(),
            level: own.level,
        };
        let listener = Listener::create(&leaf, &up_there).unwrap().unwrap();
        assert_eq!(medium.left_above(), None);
        drop(listener);
        assert_eq!(medium.left_above(), Some(high.as_path()));
        fs::remove_file(&high).unwrap();
    }
}
