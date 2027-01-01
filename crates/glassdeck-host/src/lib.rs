//! A package's host half: its options (from `config.luau`) and its `host.luau`, which talks to the
//! keyboard half over `bridge`. Each half hears the options in its own `script.on_options`, and only
//! `host.luau` gets the secrets. glassdeckd runs these for the active setup and sends what they make over
//! the Link; the desktop app runs one in each preview.

mod api;
mod audio;
mod net;
mod store;
mod websocket;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Instant;

use anyhow::{Context, Result};
use glassdeck_luau::events::{Event, install_events};
use glassdeck_luau::json::json_api;
use glassdeck_luau::waiting::Waits;
use glassdeck_luau::options::{OptionsScript, Panel, Secrets, Values, any_function, changed_table, current_changed_table, options_table};
use glassdeck_luau::messages::{ScriptMessages, Sending, Sent, read_messages};
use glassdeck_luau::{LuaResultExt, PackageResources, Print, Vm, encode, system_api};
use glassdeck_messages::Half;
use glassdeck_platform::audio as platform;
use glassdeck_package::{QualifiedId, ResourceKind};
use mlua::{Function, Lua, Table, Value};

use api::{LiveOutbox, MediaRefusals, image_api, live_api, media_api};
use audio::Audio;
pub use glassdeck_platform::media::Media;
pub use store::{DamagedStore, MAX_STORE_BYTES, Stores};
pub use net::{Internet, Wake};
use net::{Net, net_api};

/// What every host side on one thread shares.
pub struct Services {
    pub media: Media,
    audio: Audio,
    /// Each package's `store`, shared by its copies
    pub stores: Stores,
    internet: Internet,
}

impl Services {
    pub fn new(media: Media, stores: Stores) -> Self {
        Self { media, audio: Audio::speakers(), stores, internet: Internet::On }
    }

    /// Nothing plays, and no script changes the PC's sound or keeps anything.
    pub fn silent(internet: Internet) -> Self {
        Self { media: Media::nothing(), audio: Audio::Silent, stores: Stores::in_memory(), internet }
    }
}

/// The keyboard half's latest options, waiting to be taken; newer ones replace them.
type Slot = RefCell<Option<Vec<u8>>>;

/// A running `host.luau`.
struct HostVm {
    messages: ScriptMessages,
    net: Rc<Net>,
    sockets: Rc<websocket::Sockets>,
    refusals: MediaRefusals,
    print: Print,
    waits: Waits,
    vm: Vm,
    live: LiveOutbox,
    on_options: Event,
    /// What `keyboard.connected()` answers; every script starts as if the keyboard were there.
    keyboard: Rc<Cell<bool>>,
    on_keyboard: Event,
    on_focused_app: Event,
}

/// A package's host side: what it declares the user can set, and who turns that into data.
pub struct HostSide {
    pub label: String,
    options: Option<PackageOptions>,
    host: Option<HostVm>,
    scrub: Scrub,
}

/// The secrets `host.luau` was last handed. Its errors and prints show each one as `***`, so a
/// failed request with a token in its address doesn't put the token in a log.
#[derive(Clone, Default)]
struct Scrub(Rc<RefCell<Vec<String>>>);

impl Scrub {
    fn hide(&self, secrets: &Secrets) {
        let mut values: Vec<String> = secrets.values().map(|secret| secret.expose().to_owned()).collect();
        values.sort_by_key(|value| std::cmp::Reverse(value.len()));
        *self.0.borrow_mut() = values;
    }

    fn text(&self, text: &str) -> String {
        self.0.borrow().iter().fold(text.to_owned(), |text, secret| text.replace(secret.as_str(), "***"))
    }

    fn result<T>(&self, result: Result<T>) -> Result<T> {
        result.map_err(|error| if self.0.borrow().is_empty() { error } else { anyhow::anyhow!(self.text(&format!("{error:#}"))) })
    }

    fn print(&self, to: Print) -> Print {
        let scrub = self.clone();
        Rc::new(move |line: String| to(scrub.text(&line)))
    }
}

/// A package's `config.luau`, and what it last sent the keyboard half.
pub struct PackageOptions {
    script: OptionsScript,
    first: Panel,
    /// Encodes the keyboard half's options, which never pass through `host.luau`
    encoder: Vm,
    for_keyboard: Slot,
}

impl PackageOptions {
    pub fn new(source: &str) -> Result<Self> {
        let script = OptionsScript::new(source);
        let first = script.first_pass().context("config.luau")?;
        Ok(Self { script, first, encoder: Vm::new()?, for_keyboard: Slot::default() })
    }

    pub fn first(&self) -> &Panel {
        &self.first
    }

    /// Runs `config.luau` on `values` (resolved by `first`), and gives `keyboard.luau` its
    /// `{ options, changed }` without the secrets. A change to secrets alone gives it nothing.
    pub fn apply(&self, values: &Values, changed: Option<&BTreeSet<String>>) -> Result<()> {
        self.script.run(&self.first, values)?;
        if changed.is_some_and(|changed| changed.iter().all(|path| self.first.is_secret(path))) {
            return Ok(());
        }
        let lua = self.encoder.lua();
        let sent = lua.create_table().lua_context("creating the keyboard's options")?;
        sent.raw_set("options", options_table(lua, &self.first, values, &Secrets::new())?).lua_context("filling the keyboard's options")?;
        sent.raw_set("changed", current_changed_table(lua, &self.first, changed)?).lua_context("filling the keyboard's options")?;
        *self.for_keyboard.borrow_mut() = Some(encode(Value::Table(sent))?);
        Ok(())
    }

    /// The keyboard half's options since the last call, the latest only.
    pub fn take_for_keyboard(&self) -> Option<Vec<u8>> {
        self.for_keyboard.borrow_mut().take()
    }
}

/// What a host side is made from.
pub struct Sources {
    pub label: String,
    pub options: Option<String>,
    pub host: Option<String>,
    /// The package's files, for `script.resources` and `keyboard.resources`
    pub resources: Option<PackageResources>,
    /// Whether `host.luau` has `live`, for pictures its keyboard half shows
    pub live: bool,
    /// The most one message's packed values may be
    pub message_limit: Option<usize>,
    pub print: Print,
    /// `bridge.luau`: what `host.luau` and the keyboard half send each other
    pub messages: Option<String>,
    /// Called from another thread when a `net` answer is ready for `run_answers`
    pub wake: Option<Wake>,
    /// The package's qualified id, whose `store` host.luau gets. Without one, it gets a store of its own.
    pub package: Option<QualifiedId>,
}

static NO_OPTIONS: Panel = Panel { items: Vec::new() };

impl HostSide {
    /// `None` when there's nothing to run: no options and no `host.luau`.
    pub fn start(sources: Sources, services: &Services) -> Result<Option<Self>> {
        let Sources { label, options, host, resources, live, message_limit, print, messages, wake, package } = sources;
        if options.is_none() && host.is_none() {
            return Ok(None);
        }
        let options = options.as_deref().map(PackageOptions::new).transpose()?;
        if let Some(options) = &options {
            options.first().check_secrets_have_a_host(host.is_some())?;
        }
        let scrub = Scrub::default();
        let host = match host {
            Some(script) => {
                let sockets = websocket::Sockets::new(services.internet, wake.clone());
                let print = scrub.print(print);
                let refusals = MediaRefusals::new(wake.clone());
                let net = Net::new(services.internet, wake, Some(Rc::clone(&print)));
                let package = HostPackage { messages: messages.as_deref(), resources, live, message_limit, print, id: package.as_ref() };
                Some(HostVm::start(&script, package, Inbound { net, sockets, refusals }, services)?)
            }
            None => None,
        };
        Ok(Some(Self { label, options, host, scrub }))
    }

    /// The keyboard came or went: `keyboard.connected()` follows it, and `script.on_keyboard` hears
    /// each change. A host side without `host.luau` has nobody to tell.
    pub fn set_keyboard(&self, connected: bool) -> Result<()> {
        let Some(host) = &self.host else { return Ok(()) };
        let Some(connected) = keyboard_change(host.keyboard.get(), connected) else { return Ok(()) };
        host.keyboard.set(connected);
        let Some(on_keyboard) = host.on_keyboard.callback() else { return Ok(()) };
        self.scrub.result(host.vm.run(&on_keyboard, connected).context("in script.on_keyboard"))
    }

    /// A different app came to the front of the PC, for `script.on_focused_app`.
    pub fn set_focused_app(&self, app: Option<&str>) -> Result<()> {
        let Some(host) = &self.host else { return Ok(()) };
        let Some(on_focused_app) = host.on_focused_app.callback() else { return Ok(()) };
        self.scrub.result(host.vm.run(&on_focused_app, app).context("in script.on_focused_app"))
    }

    pub fn first(&self) -> &Panel {
        self.options.as_ref().map_or(&NO_OPTIONS, PackageOptions::first)
    }

    /// Each half's `script.on_options(options, changed)`. Only `host.luau` gets `secrets`; the keyboard
    /// half's options wait in `take_options`, and a change to secrets alone leaves them be. `values` are
    /// resolved by `first`.
    pub fn apply_options(&self, values: &Values, secrets: &Secrets, changed: Option<&BTreeSet<String>>) -> Result<()> {
        let first = self.first();
        if let Some(options) = &self.options {
            options.apply(values, changed)?;
        }
        let Some(host) = &self.host else { return Ok(()) };
        self.scrub.hide(secrets);
        let Some(on_options) = host.on_options.callback() else { return Ok(()) };
        let lua = host.vm.lua();
        let args = (options_table(lua, first, values, secrets)?, changed_table(lua, first, changed)?);
        self.scrub.result(host.vm.run(&on_options, args).context("in script.on_options"))
    }

    /// The keyboard half's options since the last call, the latest only.
    pub fn take_options(&self) -> Option<Vec<u8>> {
        self.options.as_ref().and_then(PackageOptions::take_for_keyboard)
    }

    /// What `host.luau` sent the keyboard half since the last call.
    pub fn take_messages(&self) -> Vec<Sent> {
        self.host.as_ref().map_or_else(Vec::new, |host| host.messages.take_sent())
    }

    /// A message from the keyboard half, to `host.luau`'s `bridge.on_<message>` callback.
    pub fn deliver_message(&self, message: u16, payload: &[u8]) -> Result<()> {
        let Some(host) = &self.host else { return Ok(()) };
        self.scrub.result(host.messages.deliver(&host.vm, message, payload))
    }

    pub fn take_live(&self) -> BTreeMap<String, Vec<u8>> {
        self.host.as_ref().map_or_else(BTreeMap::new, |host| std::mem::take(&mut *host.live.borrow_mut()))
    }

    /// Resumes the callbacks whose `net` answers have arrived; an error means the script failed and should stop.
    pub fn run_answers(&self) -> Result<()> {
        let Some(host) = &self.host else { return Ok(()) };
        self.scrub.result(host.run_answers())
    }

    /// Runs due timers; an error means the script failed and should stop.
    pub fn run_timers(&self, now: Instant) -> Result<()> {
        let Some(host) = &self.host else { return Ok(()) };
        self.scrub.result(host.vm.run_due_timers(now))
    }

    pub fn next_timer(&self) -> Option<Instant> {
        self.host.as_ref().and_then(|host| host.vm.next_timer())
    }
}

/// What `host.luau` gets from the package it's in.
struct HostPackage<'a> {
    /// `bridge.luau`
    messages: Option<&'a str>,
    /// Gives `script.resources` and `keyboard.resources`
    resources: Option<PackageResources>,
    live: bool,
    /// The most bytes one message holds
    message_limit: Option<usize>,
    print: Print,
    id: Option<&'a QualifiedId>,
}

/// What reaches `host.luau` from other threads.
struct Inbound {
    net: Rc<Net>,
    sockets: Rc<websocket::Sockets>,
    refusals: MediaRefusals,
}

impl HostVm {
    fn run_answers(&self) -> Result<()> {
        self.refusals.print_arrived(&self.print);
        self.net.deliver(self.vm.lua(), &self.waits)?;
        self.sockets.deliver(&self.vm)?;
        self.vm.resume_answered()
    }

    fn start(script: &str, package: HostPackage, inbound: Inbound, services: &Services) -> Result<Self> {
        let HostPackage { messages, resources, live: has_live, message_limit, print, id } = package;
        let Inbound { net, sockets, refusals } = inbound;
        let mut vm = Vm::new()?;
        vm.install_print(Rc::clone(&print))?;
        let (waits, wait) = vm.allow_waiting()?;
        let lua = vm.lua();
        globals_set_net(lua, &net, &sockets, &waits, wait)?;
        let globals = lua.globals();
        globals.set("system", system_api(lua, Rc::clone(&print))?).lua_context("installing system")?;
        globals.set("store", store::store_api(lua, services.stores.open(id)?)?).lua_context("installing store")?;
        let live: LiveOutbox = Rc::default();
        if has_live {
            globals.set("live", live_api(lua, &live)?).lua_context("installing live")?;
        }
        globals.set("image", image_api(lua)?).lua_context("installing image")?;
        globals.set("media", media_api(lua, &services.media, &refusals, Rc::clone(&print))?).lua_context("installing media")?;
        globals.set("audio", audio_api(lua, &services.audio)?).lua_context("installing audio")?;
        glassdeck_luau::install_shared(lua)?;
        globals.set("any", any_function(lua)?).lua_context("installing any")?;
        let api = global_table(lua, "script")?;
        api.raw_set("every", vm.every_function()?).lua_context("creating script.every")?;
        if let Some(resources) = &resources {
            vm.install_resources(&api, ResourceKind::Host, &[ResourceKind::Keyboard], resources)?;
        }
        let (on_options, on_keyboard, on_focused_app) = (Event::new("options"), Event::new("keyboard"), Event::new("focused_app"));
        install_events(lua, &api, &[&on_options, &on_keyboard, &on_focused_app])?;
        let messages = ScriptMessages::install(lua, read_messages(messages)?, Half::Host, Sending::Messages { limit: message_limit })?;
        let keyboard = Rc::new(Cell::new(true));
        install_connected(lua, &keyboard)?;
        vm.seal()?;
        vm.load::<()>(script, "host.luau")?;
        Ok(Self { messages, net, sockets, refusals, print, waits, vm, live, on_options, keyboard, on_keyboard, on_focused_app })
    }
}

fn globals_set_net(lua: &Lua, net: &Rc<Net>, sockets: &Rc<websocket::Sockets>, waits: &Waits, wait: Function) -> Result<()> {
    let globals = lua.globals();
    globals.set("net", net_api(lua, net, sockets, waits, wait)?).lua_context("installing net")?;
    globals.set("json", json_api(lua)?).lua_context("installing json")
}

/// `keyboard.connected()`: whether the keyboard is there now.
fn install_connected(lua: &Lua, keyboard: &Rc<Cell<bool>>) -> Result<()> {
    let state = Rc::clone(keyboard);
    let connected = lua.create_function(move |_, ()| Ok(state.get())).lua_context("creating keyboard.connected")?;
    global_table(lua, "keyboard")?.set("connected", connected).lua_context("installing keyboard.connected")
}

fn global_table(lua: &Lua, name: &str) -> Result<Table> {
    let globals = lua.globals();
    match globals.get::<Value>(name).lua_context(&format!("reading {name}"))? {
        Value::Table(table) => Ok(table),
        _ => {
            let table = lua.create_table().lua_context(&format!("creating {name}"))?;
            globals.set(name, &table).lua_context(&format!("installing {name}"))?;
            Ok(table)
        }
    }
}

/// The news for a script that knew `known` when the keyboard is now `now`: only a change.
fn keyboard_change(known: bool, now: bool) -> Option<bool> {
    (known != now).then_some(now)
}

fn audio_api(lua: &Lua, audio: &Audio) -> Result<Table> {
    let api = lua.create_table().lua_context("creating audio")?;
    let heard = audio.clone();
    let bands = lua
        .create_function(move |_, count: usize| heard.bands(count).map_err(|e| mlua::Error::runtime(format!("audio.bands: {e:#}"))))
        .lua_context("creating audio.bands")?;
    api.set("bands", bands).lua_context("installing audio.bands")?;
    let volume = lua.create_function(|_, ()| platform::volume().map_err(|e| failed("audio.volume", e))).lua_context("creating audio.volume")?;
    api.set("volume", volume).lua_context("installing audio.volume")?;
    let set = audio.clone();
    let set_volume = lua.create_function(move |_, level: f64| set.set_volume(level).map_err(|e| failed("audio.set_volume", e))).lua_context("creating audio.set_volume")?;
    api.set("set_volume", set_volume).lua_context("installing audio.set_volume")?;
    let muted = lua.create_function(|_, ()| platform::muted().map_err(|e| failed("audio.muted", e))).lua_context("creating audio.muted")?;
    api.set("muted", muted).lua_context("installing audio.muted")?;
    let mute = audio.clone();
    let set_muted = lua.create_function(move |_, muted: bool| mute.set_muted(muted).map_err(|e| failed("audio.set_muted", e))).lua_context("creating audio.set_muted")?;
    api.set("set_muted", set_muted).lua_context("installing audio.set_muted")?;
    Ok(api)
}

fn failed(call: &str, e: anyhow::Error) -> mlua::Error {
    mlua::Error::runtime(format!("{call}: {e:#}"))
}

#[cfg(test)]
mod tests {
    use glassdeck_luau::no_print;

    use super::*;

    #[test]
    fn a_script_hears_only_when_the_keyboard_comes_or_goes() {
        assert_eq!(keyboard_change(true, true), None);
        assert_eq!(keyboard_change(true, false), Some(false));
        assert_eq!(keyboard_change(false, true), Some(true));
        assert_eq!(keyboard_change(false, false), None);
    }

    fn host(script: &str) -> HostSide {
        host_with(script, &Services::new(Media::nothing(), Stores::in_memory()))
    }

    const WEATHER_OPTIONS: &str = r#"option("city", field.text("London")) secret("token")"#;

    fn weather(host: Option<&str>, print: Print) -> Result<Option<HostSide>> {
        let sources = Sources {
            label: "weather".into(),
            options: Some(WEATHER_OPTIONS.into()),
            host: host.map(str::to_owned),
            resources: None,
            live: true,
            message_limit: None,
            print,
            messages: None,
            wake: None,
            package: Some(QualifiedId::parse("widget.local.user.weather").unwrap()),
        };
        HostSide::start(sources, &Services::new(Media::nothing(), Stores::in_memory()))
    }

    fn defaults(side: &HostSide) -> Values {
        side.first().resolve(&Values::new()).values
    }

    fn token(value: &str) -> Secrets {
        Secrets::from([("token".to_owned(), glassdeck_platform::secrets::Secret::new(value.into()).unwrap())])
    }

    #[test]
    fn host_luau_gets_its_secrets_and_hears_when_one_changes() {
        let side = weather(Some("script.on_options(function(options, changed) heard, token_changed, city_changed = options.token, changed.token, changed.city end)"), no_print()).unwrap().unwrap();
        side.apply_options(&defaults(&side), &Secrets::new(), None).unwrap();
        assert_eq!(global::<Option<String>>(&side, "heard"), None);
        side.apply_options(&defaults(&side), &token("hunter2"), Some(&BTreeSet::from(["token".to_owned()]))).unwrap();
        assert_eq!(global::<Option<String>>(&side, "heard").as_deref(), Some("hunter2"));
        assert!(global::<bool>(&side, "token_changed") && !global::<bool>(&side, "city_changed"));
    }

    #[test]
    fn the_keyboard_half_gets_the_options_without_secrets_even_with_a_host_luau() {
        let side = weather(Some("script.on_options(function() end)"), no_print()).unwrap().unwrap();
        side.apply_options(&defaults(&side), &token("hunter2"), None).unwrap();
        let vm = Vm::new().unwrap();
        let Value::Table(sent) = glassdeck_luau::decode(vm.lua(), &side.take_options().expect("the keyboard's options")).unwrap() else { panic!("a table") };
        let (options, changed): (Table, Table) = (sent.get("options").unwrap(), sent.get("changed").unwrap());
        assert_eq!(options.get::<String>("city").unwrap(), "London");
        assert!(changed.get::<bool>("city").unwrap());
        assert!(options.get::<Value>("token").unwrap().is_nil() && changed.get::<Value>("token").unwrap().is_nil(), "no secret reaches the keyboard");
        assert!(side.take_options().is_none(), "taken once");

        side.apply_options(&defaults(&side), &token("swordfish"), Some(&BTreeSet::from(["token".to_owned()]))).unwrap();
        assert!(side.take_options().is_none(), "a new secret alone sends the keyboard nothing");
        side.apply_options(&side.first().resolve(&Values::from([("city".to_owned(), glassdeck_luau::options::OptionValue::Text("Lagos".into()))])).values, &token("swordfish"), Some(&BTreeSet::from(["city".to_owned()]))).unwrap();
        assert!(side.take_options().is_some());
    }

    #[test]
    fn a_secret_without_a_host_luau_is_refused() {
        let error = weather(None, no_print()).err().expect("refused").to_string();
        assert!(error.contains("only host.luau can read secrets"), "{error}");
    }

    #[test]
    fn errors_and_prints_show_a_secret_as_stars() {
        let printed = Rc::new(RefCell::new(Vec::new()));
        let lines = Rc::clone(&printed);
        let print: Print = Rc::new(move |line| lines.borrow_mut().push(line));
        let side = weather(Some("script.on_options(function(options) print('asking with ' .. options.token) error('refused: ' .. options.token) end)"), print).unwrap().unwrap();
        let error = format!("{:#}", side.apply_options(&defaults(&side), &token("hunter2"), None).unwrap_err());
        assert!(error.contains("refused: ***") && !error.contains("hunter2"), "{error}");
        assert_eq!(printed.borrow().as_slice(), ["asking with ***"]);
    }

    fn host_with(script: &str, services: &Services) -> HostSide {
        let sources = Sources {
            label: "test".into(),
            options: None,
            host: Some(script.into()),
            resources: None,
            live: true,
            message_limit: None,
            print: no_print(),
            messages: None,
            wake: None,
            package: Some(QualifiedId::parse("widget.local.user.test").unwrap()),
        };
        HostSide::start(sources, services).unwrap().unwrap()
    }

    #[test]
    fn copies_of_a_package_share_its_store() {
        let services = Services::new(Media::nothing(), Stores::in_memory());
        let _first = host_with("store.set('visits', { count = 2, last = 'Tuesday' })", &services);
        let second = host_with("local visits = store.get('visits')\ncount, last, nothing = visits.count, visits.last, store.get('missing')", &services);
        assert_eq!(global::<i64>(&second, "count"), 2);
        assert_eq!(global::<String>(&second, "last"), "Tuesday");
        assert_eq!(global::<Option<String>>(&second, "nothing"), None);
        let refused = host_with("local _, e = pcall(store.set, 'f', print)\nrefused = tostring(e)", &services);
        assert!(global::<String>(&refused, "refused").contains("store.set: a function can't be written as JSON"));
    }

    #[test]
    fn controls_say_why_they_cant_act() {
        let side = host("local _, a = pcall(media.next)\nlocal _, b = pcall(audio.set_volume, 2)\nnext_error, volume_error = tostring(a), tostring(b)");
        assert!(global::<String>(&side, "next_error").contains("media.next: nothing is playing"));
        assert!(global::<String>(&side, "volume_error").contains("audio.set_volume: the volume must be between 0 and 1, not 2"));
    }

    #[test]
    fn a_script_with_silent_services_hears_nothing_and_leaves_the_volume_alone() {
        let before = platform::volume().ok();
        let side = host_with(
            "local now = 0.5\npcall(function() now = audio.volume() end)\naudio.set_volume(if now > 0.5 then now - 0.01 else now + 0.01)\n\
             bands = audio.bands(2)\nlocal _, e = pcall(audio.set_volume, 2)\nerror_text = tostring(e)",
            &Services::silent(Internet::On),
        );
        assert_eq!(platform::volume().ok(), before, "the script changed the PC's volume");
        assert_eq!(global::<Vec<f32>>(&side, "bands"), [0.0, 0.0]);
        assert!(global::<String>(&side, "error_text").contains("the volume must be between 0 and 1, not 2"));
    }

    #[test]
    fn with_the_internet_off_requests_and_sockets_fail_and_say_so() {
        let printed = Rc::new(RefCell::new(Vec::new()));
        let heard = Rc::clone(&printed);
        let sources = Sources {
            label: "test".into(),
            options: None,
            host: Some(
                "script.on_keyboard(function() local answer = net.get('http://127.0.0.1:9/x'); print(answer.error) end)
                 local socket = net.websocket('ws://127.0.0.1:9')
                 socket.on_close(function(code, reason) print(reason) end)"
                    .into(),
            ),
            resources: None,
            live: true,
            message_limit: None,
            print: Rc::new(move |line| heard.borrow_mut().push(line)),
            messages: None,
            wake: None,
            package: None,
        };
        let side = HostSide::start(sources, &Services::silent(Internet::Off)).unwrap().unwrap();
        side.set_keyboard(false).unwrap();
        side.run_answers().unwrap();
        assert_eq!(*printed.borrow(), ["net: GET 127.0.0.1 failed: the internet is off", "the internet is off", "the internet is off"]);
    }

    fn global<T: mlua::FromLua>(side: &HostSide, name: &str) -> T {
        let host = side.host.as_ref().expect("a script runs");
        host.vm.lua().globals().get(name).unwrap()
    }

    #[test]
    fn on_keyboard_follows_the_keyboard_and_connected_answers_now() {
        let side = host(
            "heard = {}\nscript.on_keyboard(function(connected) table.insert(heard, connected); seen = keyboard.connected() end)\nat_start = keyboard.connected()",
        );
        for connected in [true, false, false, true] {
            side.set_keyboard(connected).unwrap();
        }
        assert!(global::<bool>(&side, "at_start"));
        let heard: Vec<bool> = global::<Table>(&side, "heard").sequence_values().map(|v| v.unwrap()).collect();
        assert_eq!(heard, [false, true]);
        assert!(global::<bool>(&side, "seen"));
    }

    #[test]
    fn on_focused_app_hears_each_app_that_comes_to_the_front() {
        let side = host("heard = {}\nscript.on_focused_app(function(app) table.insert(heard, app or 'none') end)");
        for app in [Some("Spotify"), None, Some("Code")] {
            side.set_focused_app(app).unwrap();
        }
        let heard: Vec<String> = global::<Table>(&side, "heard").sequence_values().map(|v| v.unwrap()).collect();
        assert_eq!(heard, ["Spotify", "none", "Code"]);
    }

    #[test]
    fn a_failing_on_keyboard_is_reported() {
        let side = host("script.on_keyboard(function() error('boom') end)");
        let error = side.set_keyboard(false).unwrap_err();
        assert!(format!("{error:#}").contains("script.on_keyboard"), "{error:#}");
    }
}
