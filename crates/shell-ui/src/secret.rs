//! The Secret portal's backend (M7.18): a Flatpak app that keeps its
//! passwords with libsecret asks `org.freedesktop.portal.Secret` for a key
//! of its own, and xdg-desktop-portal asks us. The key is an item in the
//! person's default keyring, which the keyring feature's oo7 keeps and
//! opens at login: found by the app's id, or made once with 64 random
//! bytes, and written to the file descriptor the app handed over (a pipe,
//! as libsecret hands, or a socket). Served on the portal's connection
//! (`portal.rs`), so it has no process or thread of its own and nothing
//! runs while no app asks.
//!
//! It replaces oo7-portal, which came from Alpine edge: edge's 0.7.3 (the
//! ashpd crate's 0.14.2) refused every request that lacked the optional
//! `token`, which libsecret never sends, so every such app lost its
//! passwords; the branch's 0.6.0 could not write to a pipe. The items are
//! the ones oo7-portal made (`LABEL`, the `app_id` attribute), so apps keep
//! the keys they already have.

use std::collections::HashMap;
use std::io::Write;

use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

/// The Secret Service, which the keyring feature's oo7 serves.
const SERVICE: &str = "org.freedesktop.secrets";
const SERVICE_PATH: &str = "/org/freedesktop/secrets";
const SERVICE_IFACE: &str = "org.freedesktop.Secret.Service";
const COLLECTION_IFACE: &str = "org.freedesktop.Secret.Collection";
const ITEM_IFACE: &str = "org.freedesktop.Secret.Item";
const SESSION_IFACE: &str = "org.freedesktop.Secret.Session";
/// The attribute an app's key is found by, as oo7-portal wrote it.
const APP_ID: &str = "app_id";
/// The key's length in bytes, as oo7-portal made them.
const KEY_LEN: usize = 64;
/// D-Bus's empty object path: no prompt, no collection.
const NONE: &str = "/";

/// A secret as the Secret Service sends it: its session, parameters,
/// value and content type.
type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

/// The portal's answers: 0 for done, 2 for failed.
const DONE: u32 = 0;
const FAILED: u32 = 2;

/// The `org.freedesktop.impl.portal.Secret` interface.
pub struct Keys;

#[zbus::interface(name = "org.freedesktop.impl.portal.Secret")]
impl Keys {
    /// Writes `app_id`'s key to `fd` and answers 0, or answers 2 and logs
    /// why. `handle` and `options` are not used: nothing is asked of the
    /// person, as the keyring opened at login, and `token` (which
    /// libsecret never sends) names no other key.
    async fn retrieve_secret(
        &self,
        handle: OwnedObjectPath,
        app_id: String,
        fd: zbus::zvariant::OwnedFd,
        options: HashMap<String, OwnedValue>,
        #[zbus(connection)] connection: &zbus::Connection,
    ) -> (u32, HashMap<String, OwnedValue>) {
        let _ = (&handle, &options);
        let answer = match key(connection, &app_id).await {
            Ok(key) => {
                let mut file = std::fs::File::from(std::os::fd::OwnedFd::from(fd));
                match file.write_all(&key) {
                    Ok(()) => DONE,
                    Err(e) => {
                        eprintln!(
                            "edel-shell-ui: {}",
                            crate::messages::secret_not_given(&app_id, e)
                        );
                        FAILED
                    }
                }
            }
            Err(e) => {
                eprintln!(
                    "edel-shell-ui: {}",
                    crate::messages::secret_not_given(&app_id, e)
                );
                FAILED
            }
        };
        (answer, HashMap::new())
    }

    /// The interface's version, lowercase as the spec names it.
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        1
    }
}

/// `app_id`'s key from the default keyring, made there when it has none.
async fn key(connection: &zbus::Connection, app_id: &str) -> zbus::Result<Vec<u8>> {
    let (_, session): (OwnedValue, OwnedObjectPath) = call(
        connection,
        SERVICE_PATH,
        SERVICE_IFACE,
        "OpenSession",
        &("plain", Value::from("")),
    )
    .await?;
    let found = key_in(connection, &session, app_id).await;
    // A session left open ends with the connection anyway.
    let _: zbus::Result<()> = call(connection, session.as_str(), SESSION_IFACE, "Close", &()).await;
    found
}

/// `key`'s work, on the open Secret Service `session`.
async fn key_in(
    connection: &zbus::Connection,
    session: &OwnedObjectPath,
    app_id: &str,
) -> zbus::Result<Vec<u8>> {
    let collection: OwnedObjectPath = call(
        connection,
        SERVICE_PATH,
        SERVICE_IFACE,
        "ReadAlias",
        &("default",),
    )
    .await?;
    if collection.as_str() == NONE {
        return Err(zbus::Error::Failure(
            "the keyring has no default collection".into(),
        ));
    }
    let attributes = HashMap::from([(APP_ID, app_id)]);
    let items: Vec<OwnedObjectPath> = call(
        connection,
        collection.as_str(),
        COLLECTION_IFACE,
        "SearchItems",
        &(&attributes,),
    )
    .await?;
    if let Some(item) = items.first() {
        let (_, _, value, _): Secret = call(
            connection,
            item.as_str(),
            ITEM_IFACE,
            "GetSecret",
            &(session,),
        )
        .await?;
        return Ok(value);
    }
    let mut key = vec![0u8; KEY_LEN];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut key))
        .map_err(|e| zbus::Error::Failure(format!("could not read random numbers: {e}")))?;
    let label = label(app_id);
    let properties = HashMap::from([
        (
            "org.freedesktop.Secret.Item.Label",
            Value::from(label.as_str()),
        ),
        (
            "org.freedesktop.Secret.Item.Attributes",
            Value::from(attributes),
        ),
    ]);
    let secret = (session, Vec::<u8>::new(), &key, "text/plain");
    let (_, prompt): (OwnedObjectPath, OwnedObjectPath) = call(
        connection,
        collection.as_str(),
        COLLECTION_IFACE,
        "CreateItem",
        &(properties, secret, true),
    )
    .await?;
    if prompt.as_str() != NONE {
        // A locked keyring asks for its password, which nothing draws.
        return Err(zbus::Error::Failure("the keyring is locked".into()));
    }
    Ok(key)
}

/// The label of an app's key, as oo7-portal wrote it.
fn label(app_id: &str) -> String {
    format!("Secret Portal token for {app_id}")
}

/// Calls `method` on the Secret Service's object at `path` and reads the
/// reply's body.
async fn call<B, R>(
    connection: &zbus::Connection,
    path: &str,
    interface: &str,
    method: &str,
    body: &B,
) -> zbus::Result<R>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
    R: for<'d> zbus::zvariant::DynamicDeserialize<'d>,
{
    let reply = connection
        .call_method(Some(SERVICE), path, Some(interface), method, body)
        .await?;
    reply.body().deserialize()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_apps_key_is_labelled_as_oo7_portal_labelled_it() {
        assert_eq!(
            label("org.edel.TestA"),
            "Secret Portal token for org.edel.TestA"
        );
    }

    /// Asks the backend twice for one app's key over a socket, as an app
    /// asks through the portal, and gets the same 64 bytes. Runs only where
    /// a session bus has a Secret Service (`dbus-run-session` with oo7's
    /// daemon), and passes without one.
    #[test]
    fn an_app_gets_the_same_key_each_time_it_asks() {
        use std::io::Read;
        use std::os::fd::AsFd;

        let Ok(client) = zbus::blocking::Connection::session() else {
            return;
        };
        let dbus = zbus::blocking::fdo::DBusProxy::new(&client).expect("the bus has its own proxy");
        let service = zbus::names::BusName::try_from(SERVICE).expect("a valid bus name");
        if !dbus.name_has_owner(service).unwrap_or(false) {
            return;
        }
        let server = zbus::blocking::connection::Builder::session()
            .and_then(|b| b.serve_at("/test", Keys))
            .and_then(|b| b.build())
            .expect("a second connection to the same bus");
        let to = server
            .unique_name()
            .expect("a connection has its own name")
            .to_owned();
        let app = format!("org.edel.SecretTest{}", std::process::id());
        let mut keys = Vec::new();
        for _ in 0..2 {
            let (mut ours, theirs) = std::os::unix::net::UnixStream::pair().unwrap();
            let handle = OwnedObjectPath::try_from("/test/request").unwrap();
            let options: HashMap<String, OwnedValue> = HashMap::new();
            let reply = client
                .call_method(
                    Some(to.clone()),
                    "/test",
                    Some("org.freedesktop.impl.portal.Secret"),
                    "RetrieveSecret",
                    &(
                        handle,
                        app.as_str(),
                        zbus::zvariant::Fd::from(theirs.as_fd()),
                        options,
                    ),
                )
                .unwrap();
            let (answer, _): (u32, HashMap<String, OwnedValue>) =
                reply.body().deserialize().unwrap();
            assert_eq!(answer, DONE);
            drop(theirs);
            let mut key = Vec::new();
            ours.read_to_end(&mut key).unwrap();
            assert_eq!(key.len(), KEY_LEN);
            keys.push(key);
        }
        assert_eq!(keys[0], keys[1]);
    }
}
