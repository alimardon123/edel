//! Passwords of servers, in the keyring all apps share, which opens with the
//! login. Written as GVfs writes them, so other files apps find them too.

use std::collections::HashMap;

use edel::i18n::tr;
use zbus::blocking::Connection;
use zbus::zvariant::{DynamicType, OwnedObjectPath, OwnedValue, Value};

use crate::servers::Address;

const BUS: &str = "org.freedesktop.secrets";
const TOP: &str = "/org/freedesktop/secrets";
const USUAL: &str = "/org/freedesktop/secrets/aliases/default";
const NONE: &str = "/";

type Facts = HashMap<&'static str, String>;
/// The session, nothing of it as nothing is hidden on the way, the password
/// and what kind of text it is.
type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

fn facts(address: &Address) -> Facts {
    let (domain, user) = address.user.split_once('\\').unwrap_or(("", &address.user));
    let mut facts = Facts::from([
        ("xdg:schema", "org.gnome.keyring.NetworkPassword".into()),
        ("protocol", address.scheme().into()),
        ("server", address.host.clone()),
        ("user", user.into()),
    ]);
    if address.scheme() == "sftp" {
        facts.insert("authtype", "password".into());
    }
    if !domain.is_empty() {
        facts.insert("domain", domain.into());
    }
    if let Some(port) = address.port {
        facts.insert("port", port.to_string());
    }
    facts
}

fn call<B, R>(bus: &Connection, path: &str, kind: &str, what: &str, body: &B) -> zbus::Result<R>
where
    B: serde::Serialize + DynamicType,
    R: for<'d> zbus::zvariant::DynamicDeserialize<'d>,
{
    let kind = format!("org.freedesktop.Secret.{kind}");
    let answer = bus.call_method(Some(BUS), path, Some(&*kind), what, body)?;
    answer.body().deserialize()
}

fn session(bus: &Connection) -> zbus::Result<OwnedObjectPath> {
    let plain = ("plain", Value::from(""));
    let (_, session): (OwnedValue, _) = call(bus, TOP, "Service", "OpenSession", &plain)?;
    Ok(session)
}

/// Its items in open keyrings: a locked one would ask in a window that the
/// desktop does not draw.
fn items(bus: &Connection, facts: Facts) -> zbus::Result<Vec<OwnedObjectPath>> {
    let wanted = (facts,);
    let (open, _): (_, Vec<OwnedObjectPath>) = call(bus, TOP, "Service", "SearchItems", &wanted)?;
    Ok(open)
}

pub fn find(address: &Address) -> Option<String> {
    read(facts(address)).unwrap_or_else(|error| {
        eprintln!("edel-files: the keyring: {error}");
        None
    })
}

fn read(facts: Facts) -> zbus::Result<Option<String>> {
    let bus = Connection::session()?;
    let all = items(&bus, facts)?;
    let Some(item) = all.first() else {
        return Ok(None);
    };
    let session = (session(&bus)?,);
    let (secret,): (Secret,) = call(&bus, item, "Item", "GetSecret", &session)?;
    Ok(String::from_utf8(secret.2).ok())
}

/// The key that locks what `clouds` keeps.
pub fn clouds_key() -> zbus::Result<Option<String>> {
    read(of_clouds())
}

pub fn keep_clouds_key(key: &str) -> zbus::Result<()> {
    write(of_clouds(), tr("Files: the clouds").into(), key)
}

fn of_clouds() -> Facts {
    Facts::from([("xdg:schema", "org.edel.Files.Clouds".into())])
}

/// Keeps it in place of an earlier one.
pub fn keep(address: &Address, password: &str) -> zbus::Result<()> {
    write(facts(address), address.name(), password)
}

fn write(facts: Facts, label: String, password: &str) -> zbus::Result<()> {
    let bus = Connection::session()?;
    let secret: Secret = (
        session(&bus)?,
        Vec::new(),
        password.into(),
        "text/plain".into(),
    );
    let about = HashMap::from([
        ("org.freedesktop.Secret.Item.Label", Value::from(label)),
        ("org.freedesktop.Secret.Item.Attributes", Value::from(facts)),
    ]);
    let new = (about, secret, true);
    let (_, asks): (OwnedObjectPath, OwnedObjectPath) =
        call(&bus, USUAL, "Collection", "CreateItem", &new)?;
    match asks.as_str() {
        NONE => Ok(()),
        _ => Err(zbus::Error::Failure("the keyring is locked".into())),
    }
}

pub fn forget(address: &Address) -> zbus::Result<()> {
    let bus = Connection::session()?;
    for item in items(&bus, facts(address))? {
        let _: OwnedObjectPath = call(&bus, &item, "Item", "Delete", &())?;
    }
    Ok(())
}
