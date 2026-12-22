//! The other side of a sync: Google Drive's app data folder, or a fake in
//! tests. Everything a sync needs and nothing more.

use std::collections::BTreeMap;

use glasslet_google::drive::{Drive, File};
use glasslet_google::http::NetError;

pub use glasslet_google::drive::File as RFile;

pub trait Remote {
    /// Every item, or an error: never a partial list.
    ///
    /// # Errors
    ///
    /// `NetError` on a failed request; never a partial list.
    fn list(&mut self) -> Result<Vec<File>, NetError>;
    /// One item's metadata now (`Ok(None)` when it is gone).
    ///
    /// # Errors
    ///
    /// `NetError` on a failed request.
    fn get(&mut self, id: &str) -> Result<Option<File>, NetError>;
    /// One item's text.
    ///
    /// # Errors
    ///
    /// `NetError` on a failed request or a missing item.
    fn download(&mut self, id: &str) -> Result<String, NetError>;
    /// Creates an item with its properties and content.
    ///
    /// # Errors
    ///
    /// `NetError` on a failed request.
    fn create(
        &mut self,
        name: &str,
        props: &BTreeMap<String, String>,
        content: &str,
    ) -> Result<File, NetError>;
    /// Changes an item's name, properties or content.
    ///
    /// # Errors
    ///
    /// `NetError` on a failed request or a missing item.
    fn update(
        &mut self,
        id: &str,
        name: Option<&str>,
        props: &BTreeMap<String, Option<String>>,
        content: Option<&str>,
    ) -> Result<File, NetError>;
    /// Deletes an item; one that is gone already is no failure.
    ///
    /// # Errors
    ///
    /// `NetError` on a failed request.
    fn delete(&mut self, id: &str) -> Result<(), NetError>;
    /// Google's clock (ms) as its last answer gave it, when known (the
    /// HTTP `Date`): a sync checks this PC's clock by it.
    fn server_now(&self) -> Option<i64> {
        None
    }
}

impl Remote for Drive<'_> {
    fn list(&mut self) -> Result<Vec<File>, NetError> {
        Drive::list(self)
    }
    fn get(&mut self, id: &str) -> Result<Option<File>, NetError> {
        match Drive::get(self, id) {
            Ok(f) => Ok(Some(f)),
            Err(e) if glasslet_google::drive::not_found(&e) => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn download(&mut self, id: &str) -> Result<String, NetError> {
        Drive::download(self, id)
    }
    fn create(
        &mut self,
        name: &str,
        props: &BTreeMap<String, String>,
        content: &str,
    ) -> Result<File, NetError> {
        Drive::create(self, name, props, content)
    }
    fn update(
        &mut self,
        id: &str,
        name: Option<&str>,
        props: &BTreeMap<String, Option<String>>,
        content: Option<&str>,
    ) -> Result<File, NetError> {
        Drive::update(self, id, name, props, content)
    }
    fn delete(&mut self, id: &str) -> Result<(), NetError> {
        Drive::delete(self, id)
    }
}
