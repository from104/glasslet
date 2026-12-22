//! A fake Drive app data folder in memory, for every engine's tests: it
//! can cut a run short at any call (`fail_at`), and is shared between
//! "PCs" by cloning.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use glasslet_google::hash::md5_hex;
use glasslet_google::http::NetError;

use crate::remote::{RFile, Remote};

#[derive(Default)]
pub struct Drive {
    pub files: BTreeMap<String, (RFile, String)>,
    pub next: u32,
    /// Fail every call from this one on (counting calls), to cut a run short.
    pub fail_at: Option<usize>,
    pub calls: usize,
}

#[derive(Clone, Default)]
pub struct Fake(pub Rc<RefCell<Drive>>);

impl Fake {
    #[must_use]
    pub fn new() -> Fake {
        Fake(Rc::new(RefCell::new(Drive::default())))
    }
    /// Counts a call and fails it once the set number of calls is reached.
    ///
    /// # Errors
    ///
    /// `Net` once the cut-off call count is reached.
    pub fn tick(&self) -> Result<(), NetError> {
        let mut d = self.0.borrow_mut();
        d.calls += 1;
        if d.fail_at.is_some_and(|k| d.calls >= k) {
            return Err(NetError::Net("cut".into()));
        }
        Ok(())
    }
    /// Every text on Drive (live or tombstoned).
    #[must_use]
    pub fn texts(&self) -> Vec<String> {
        self.0
            .borrow()
            .files
            .values()
            .map(|(_, t)| t.clone())
            .collect()
    }
    #[must_use]
    pub fn live_names(&self) -> BTreeSet<String> {
        self.0
            .borrow()
            .files
            .values()
            .filter(|(f, _)| {
                !f.props.contains_key("gone")
                    && f.props.get("k").map(String::as_str) == Some("memo")
            })
            .map(|(f, _)| f.name.clone())
            .collect()
    }
}

impl Remote for Fake {
    fn list(&mut self) -> Result<Vec<RFile>, NetError> {
        self.tick()?;
        Ok(self
            .0
            .borrow()
            .files
            .values()
            .map(|(f, _)| f.clone())
            .collect())
    }
    fn get(&mut self, id: &str) -> Result<Option<RFile>, NetError> {
        self.tick()?;
        Ok(self.0.borrow().files.get(id).map(|(f, _)| f.clone()))
    }
    fn download(&mut self, id: &str) -> Result<String, NetError> {
        self.tick()?;
        self.0
            .borrow()
            .files
            .get(id)
            .map(|(_, t)| t.clone())
            .ok_or(NetError::Status(404, "no".into()))
    }
    fn create(
        &mut self,
        name: &str,
        props: &BTreeMap<String, String>,
        content: &str,
    ) -> Result<RFile, NetError> {
        self.tick()?;
        let mut d = self.0.borrow_mut();
        d.next += 1;
        let f = RFile {
            id: format!("id{:04}", d.next),
            name: name.into(),
            md5: md5_hex(content.as_bytes()),
            props: props.clone(),
            ..RFile::default()
        };
        d.files.insert(f.id.clone(), (f.clone(), content.into()));
        Ok(f)
    }
    fn update(
        &mut self,
        id: &str,
        name: Option<&str>,
        props: &BTreeMap<String, Option<String>>,
        content: Option<&str>,
    ) -> Result<RFile, NetError> {
        self.tick()?;
        let mut d = self.0.borrow_mut();
        let (f, t) = d
            .files
            .get_mut(id)
            .ok_or(NetError::Status(404, "no".into()))?;
        if let Some(n) = name {
            f.name = n.into();
        }
        for (k, v) in props {
            match v {
                Some(v) => f.props.insert(k.clone(), v.clone()),
                None => f.props.remove(k),
            };
        }
        if let Some(c) = content {
            *t = c.into();
            f.md5 = md5_hex(c.as_bytes());
        }
        Ok(f.clone())
    }
    fn delete(&mut self, id: &str) -> Result<(), NetError> {
        self.tick()?;
        self.0.borrow_mut().files.remove(id);
        Ok(())
    }
}
