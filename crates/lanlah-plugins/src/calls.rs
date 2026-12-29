//! Everything that a plugin or another program can ask for, once for both doors.
//!
//! Plugins call functions of the component model, and other programs send JSON. Both end up in
//! the same place, a [`Visitor`]. `wit/` explains every single call, and a test makes sure that
//! nothing is missing here, or called differently.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use wasmtime::StoreContextMut;
use wasmtime::component::Linker;

use crate::guest::Guest;
use crate::types::{
    Card, Conversation, Fault, FileState, GroupKind, Note, NoteTone, Presence, Proposal, Request,
    Response, Show, Someone, Talker, VoiceState,
};
use crate::types::{LogLevel, base64};
use crate::visitor::{Answer, Visitor};
use crate::voices::Voice;

/// The version of the interface, as it stands behind every name.
pub(crate) const VERSION: &str = "0.8.0";

/// The full name of an interface.
pub(crate) fn interface(name: &str) -> String {
    format!("lanlah:plugin/{name}@{VERSION}")
}

fn json(result: impl Serialize) -> Answer<Value> {
    serde_json::to_value(result).map_err(Fault::failed)
}

/// Takes one of the arguments of a call out of what somebody has sent.
fn take<T: DeserializeOwned>(arguments: &mut Map<String, Value>, name: &str) -> Answer<T> {
    // What can be left out is nothing then.
    let value = arguments.remove(name).unwrap_or(Value::Null);
    serde_json::from_value(value).map_err(|error| Fault::wrong(format!("{name}: {error}")))
}

fn take_bytes(arguments: &mut Map<String, Value>, name: &str) -> Answer<Vec<u8>> {
    let text: String = take(arguments, name)?;
    base64::decode(&text).map_err(|error| Fault::wrong(format!("{name}: {error}")))
}

/// Defines calls for both doors. Behind the name of a call stand its arguments, as they are
/// called in `wit/`, then what does the work, and how that ends: it `can` fail, it always `gives`
/// something, it `reads` bytes, or it just `does` something.
macro_rules! calls {
    ($link:ident, $answer:ident, $names:ident; $($interface:literal { $(
        $name:literal ( $($label:literal $argument:ident: $type:tt $(<$inside:ty>)?),* )
            $method:ident $how:ident $(<$result:ty>)?;
    )* })*) => {
        /// Offers all of them to plugins.
        pub(crate) fn $link(linker: &mut Linker<Guest>) -> wasmtime::Result<()> {
            $(
                let mut place = linker.instance(&interface($interface))?;
                $( calls!(@link place $interface $name $method $how $(<$result>)?
                    ($($argument: $type $(<$inside>)?),*)); )*
            )*
            Ok(())
        }

        /// Does what somebody asks for in JSON. Nothing if that does not exist.
        #[allow(dead_code, unused_mut, reason = "it is the same for all kinds of calls")]
        fn $answer(
            visitor: &Visitor,
            method: &str,
            mut arguments: Map<String, Value>,
        ) -> Option<Answer<Value>> {
            $( $(
                if method == concat!($interface, ".", $name) {
                    let mut answer = || {
                        visitor.status.count(concat!($interface, ".", $name));
                        $( let $argument = calls!(@take arguments $label $type $(<$inside>)?); )*
                        if let Some(odd) = arguments.keys().next() {
                            return Err(Fault::wrong(format!("there is no argument {odd}")));
                        }
                        calls!(@json $how visitor.$method($($argument),*))
                    };
                    return Some(answer());
                }
            )* )*
            None
        }

        /// Their names, and those of their arguments.
        #[cfg(test)]
        const $names: &[(&str, &str, &[&str])] = &[
            $( $( ($interface, $name, &[$($label),*]), )* )*
        ];
    };

    (@take $arguments:ident $label:literal Data) => { take_bytes(&mut $arguments, $label)? };
    (@take $arguments:ident $label:literal $type:tt $(<$inside:ty>)?) => {
        take::<$type $(<$inside>)?>(&mut $arguments, $label)?
    };

    (@link $place:ident $interface:literal $name:literal $method:ident reads $arguments:tt) => {
        calls!(@link $place $interface $name $method can<Vec<u8>> $arguments)
    };
    (@link $place:ident $interface:literal $name:literal $method:ident can<$result:ty>
        ($($argument:ident: $type:tt $(<$inside:ty>)?),*)) => {
        calls!(@link $place $interface $name $method gives<Answer<$result>>
            ($($argument: $type $(<$inside>)?),*))
    };
    (@link $place:ident $interface:literal $name:literal $method:ident gives<$result:ty>
        ($($argument:ident: $type:tt $(<$inside:ty>)?),*)) => {
        $place.func_wrap(
            $name,
            |store: StoreContextMut<'_, Guest>, ($($argument,)*): ($($type $(<$inside>)?,)*)| {
                let call = concat!($interface, ".", $name);
                let result: $result =
                    store.data().ask(call, |visitor| visitor.$method($($argument),*));
                Ok((result,))
            },
        )?
    };
    (@link $place:ident $interface:literal $name:literal $method:ident does
        ($($argument:ident: $type:tt $(<$inside:ty>)?),*)) => {
        $place.func_wrap(
            $name,
            |store: StoreContextMut<'_, Guest>, ($($argument,)*): ($($type $(<$inside>)?,)*)| {
                let call = concat!($interface, ".", $name);
                store.data().ask(call, |visitor| visitor.$method($($argument),*));
                Ok(())
            },
        )?
    };

    (@json can $call:expr) => { json($call?) };
    (@json gives $call:expr) => { json($call) };
    (@json reads $call:expr) => { json(base64::encode(&$call?)) };
    (@json does $call:expr) => {{
        $call;
        Ok(Value::Null)
    }};
}

/// A list of bytes in an argument.
type Data = Vec<u8>;

calls! { link_all, answer, NAMES;
    "people" {
        "me"() people_me can<Someone>;
        "all"() people_all can<Vec<Someone>>;
        "get"("id" person: String) people_get can<Someone>;
        "set-presence"("presence" presence: Presence) people_set_presence can<()>;
    }
    "chats" {
        "all"() chats_all can<Vec<Conversation>>;
        "get"("id" chat: String) chats_get can<Conversation>;
        "current"() chats_current can<Option<String>>;
        "show"("id" chat: String) chats_show can<()>;
        "with-person"("id" person: String) chats_with_person can<String>;
        "create"("name" name: String, "emblem" emblem: String, "kind" kind: GroupKind,
            "members" members: Vec<String>) chats_create can<()>;
        "rename"("id" chat: String, "name" name: String) chats_rename can<()>;
        "add"("id" chat: String, "members" members: Vec<String>) chats_add can<()>;
        "remove"("id" chat: String, "member" member: String) chats_remove can<()>;
        "leave"("id" chat: String) chats_leave can<()>;
        "mute"("id" chat: String, "is-muted" is_muted: bool) chats_mute can<()>;
    }
    "messages" {
        "before"("chat" chat: String, "place" place: Option<u64>, "count" count: u32)
            messages_before can<Vec<Note>>;
        "after"("chat" chat: String, "place" place: u64, "count" count: u32)
            messages_after can<Vec<Note>>;
        "get"("id" message: String) messages_get can<Note>;
        "find"("words" words: String, "chat" chat: Option<String>, "count" count: u32)
            messages_find can<Vec<Note>>;
        "send"("chat" chat: String, "text" text: String, "answers" answers: Option<String>)
            messages_send can<()>;
        "deal"("chat" chat: String, "text" text: String, "card" card: Card) messages_deal can<()>;
        "add-step"("chat" chat: String, "id" message: String, "data" data: Data)
            messages_add_step can<()>;
        "edit"("chat" chat: String, "id" message: String, "text" text: String)
            messages_edit can<()>;
        "delete"("chat" chat: String, "id" message: String) messages_delete can<()>;
        "react"("chat" chat: String, "id" message: String, "emoji" emoji: String,
            "is-on" is_on: bool) messages_react can<()>;
        "pin"("chat" chat: String, "id" message: String, "is-on" is_on: bool)
            messages_pin can<()>;
    }
    "votes" {
        "open"("chat" chat: String) votes_open can<Vec<Proposal>>;
        "vote"("chat" chat: String, "id" message: String, "agrees" agrees: bool)
            votes_vote can<()>;
    }
    "voice" {
        "now"() voice_now can<VoiceState>;
        "talkers"() voice_talkers can<Vec<Talker>>;
        "join"("chat" chat: String) voice_join can<()>;
        "leave"() voice_leave can<()>;
        "mute"("is-muted" is_muted: bool) voice_mute can<()>;
        "deafen"("is-deafened" is_deafened: bool) voice_deafen can<()>;
        "set-volume"("who" who: String, "percent" percent: u32) voice_set_volume can<()>;
        "renew"() voice_renew can<()>;
    }
    "shows" {
        "all"() shows_all can<Vec<Show>>;
        "choose"() shows_choose can<()>;
        "end"() shows_end can<()>;
        "watch"("who" who: String) shows_watch can<()>;
        "leave"("who" who: String) shows_leave can<()>;
    }
    "files" {
        "find"("id" message: String, "position" position: u8) files_find can<FileState>;
        "fetch"("id" message: String, "position" position: u8) files_fetch can<()>;
        "read"("id" message: String, "position" position: u8, "offset" offset: u64,
            "length" length: u32) files_read reads;
        "send"("chat" chat: String, "name" name: String, "content" content: Data,
            "text" text: String) files_send can<()>;
    }
    "settings" {
        "names"() settings_names can<Vec<String>>;
        "get"("name" name: String) settings_get can<String>;
        "set"("name" name: String, "value" value: String) settings_set can<()>;
    }
}

// The window is there for both, but other programs have no panels in it.
calls! { link_window, answer_window, WINDOW_NAMES;
    "window" {
        "say"("text" text: String, "tone" tone: NoteTone) window_say does;
        "notify"("title" title: String, "text" text: String) window_notify can<()>;
        "open"("panel" panel: String) window_open can<()>;
        "close"() window_close does;
        "redraw"() window_redraw does;
        "insert"("text" text: String) window_insert does;
        "copy"("text" text: String) window_copy can<()>;
        "visit"("address" address: String) window_visit can<()>;
        "language"() window_language gives<String>;
        "is-dark"() window_is_dark gives<bool>;
    }
}

// Other programs have all of this themselves.
calls! { link_own, answer_own, OWN_NAMES;
    "keep" {
        "get"("key" key: String) keep_get can<Option<Vec<u8>>>;
        "set"("key" key: String, "value" value: Data) keep_set can<()>;
        "remove"("key" key: String) keep_remove can<()>;
        "keys"("prefix" prefix: String) keep_keys can<Vec<String>>;
    }
    "clock" {
        "now"() clock_now gives<u64>;
        "offset"() clock_offset gives<i32>;
        "after"("milliseconds" milliseconds: u64, "name" name: String) clock_after can<()>;
        "cancel"("name" name: String) clock_cancel does;
    }
    "web" {
        "fetch"("request" request: Request) web_fetch can<Response>;
    }
    "log" {
        "write"("level" level: LogLevel, "text" text: String) log_write does;
    }
}

/// Offers everything to a plugin.
pub(crate) fn link(linker: &mut Linker<Guest>) -> wasmtime::Result<()> {
    link_all(linker)?;
    link_window(linker)?;
    link_own(linker)
}

/// Offers the little that something needs which works on voices.
pub(crate) fn link_voices(linker: &mut Linker<Voice>) -> wasmtime::Result<()> {
    type Store<'a> = StoreContextMut<'a, Voice>;
    let mut place = linker.instance(&interface("log"))?;
    place.func_wrap(
        "write",
        |store: Store<'_>, (level, text): (LogLevel, String)| {
            store.data().note(level, &text);
            Ok(())
        },
    )?;
    let mut place = linker.instance(&interface("keep"))?;
    place.func_wrap("get", |store: Store<'_>, (key,): (String,)| {
        Ok((store.data().keep_get(&key),))
    })?;
    place.func_wrap("keys", |store: Store<'_>, (prefix,): (String,)| {
        Ok((store.data().keep_keys(&prefix),))
    })?;
    let only_read = || Fault::failed("a voice can only read this");
    place.func_wrap("set", move |_: Store<'_>, _: (String, Vec<u8>)| {
        Ok((Answer::<()>::Err(only_read()),))
    })?;
    place.func_wrap("remove", move |_: Store<'_>, _: (String,)| {
        Ok((Answer::<()>::Err(only_read()),))
    })
}

/// Does what another program asks for. Nothing if that does not exist.
pub(crate) fn ask(
    visitor: &Visitor,
    method: &str,
    arguments: Map<String, Value>,
) -> Option<Answer<Value>> {
    match method {
        // They have no window of their own in here.
        "window.open" | "window.close" | "window.redraw" | "messages.deal"
        | "messages.add-step" | "voice.renew" => None,
        method if method.starts_with("window.") => answer_window(visitor, method, arguments),
        method => answer(visitor, method, arguments),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::Path;

    use wit_parser::{Resolve, WorldItem};

    use super::*;

    /// Whoever writes a plugin reads that first.
    #[test]
    fn the_documents_know_every_call() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(folder.join("../../docs/plugins.md")).unwrap();
        for (interface, name, _) in NAMES.iter().chain(WINDOW_NAMES).chain(OWN_NAMES) {
            let call = format!("`{interface}.{name}`");
            assert!(text.contains(&call), "{call} is missing");
        }
        for need in crate::needs::Need::ALL {
            assert!(
                text.contains(&format!("\n| `{need}` |")),
                "{need} is missing"
            );
        }
    }

    /// What stands in `wit/` is what others go by, so it has to be there, and be called the same.
    #[test]
    fn everything_is_there_that_the_interface_promises() {
        let mut resolve = Resolve::default();
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("wit");
        let (package, _) = resolve.push_dir(folder).unwrap();
        assert_eq!(
            resolve.packages[package].name.to_string(),
            format!("lanlah:plugin@{VERSION}")
        );
        let base = resolve.packages[package].worlds["base"];
        let mut promised = BTreeMap::new();
        for item in resolve.worlds[base].imports.values() {
            let WorldItem::Interface { id, .. } = item else {
                continue;
            };
            let interface = &resolve.interfaces[*id];
            let name = interface.name.clone().unwrap();
            for (function, about) in &interface.functions {
                let arguments = about.params.iter().map(|param| param.name.clone());
                promised.insert(
                    (name.clone(), function.clone()),
                    arguments.collect::<Vec<_>>(),
                );
            }
        }
        let offered: BTreeMap<_, _> = [NAMES, WINDOW_NAMES, OWN_NAMES]
            .concat()
            .into_iter()
            .map(|(interface, name, arguments)| {
                let arguments = arguments.iter().map(ToString::to_string);
                (
                    (interface.to_owned(), name.to_owned()),
                    arguments.collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(offered, promised);
        assert!(promised.len() > 60, "{}", promised.len());
    }
}
