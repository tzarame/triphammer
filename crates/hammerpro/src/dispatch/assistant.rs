//! A chat about the open map. It runs the AI program the user already has and is signed in to (Claude Code or Codex),
//! so it works with a subscription, and gives it the MCP tools of this window only.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};

use egui::{Key, KeyboardShortcut, Modifiers, RichText, vec2};
use hp_app::i18n::TrTable;
use hp_app::settings::{AssistantProgram, AssistantSettings, Settings};
use hp_app::{Action, t, tf, theme};
use hp_mcp::install::{Env, find_cli};
use hp_mcp::{BRIDGE_ARG, DIR_ENV, INSTANCE_ENV, SERVER_NAME};
use serde_json::{Value, json};

use super::Package;
use super::mcp::window::this_exe;
use crate::app::HammerProApp;

const MAX_LINE: u64 = 16 * 1024 * 1024;

const RULES: &str = "You are the assistant inside the Triphammer map editor. Work on the open map with the triphammer \
     tools. Answer briefly, in the language of the user, as plain text without Markdown. Publishing, installing, \
     deleting files and starting the game are off here: tell the user which button to press instead.";

pub(crate) struct Assistant;

#[derive(Clone, Debug, PartialEq)]
enum Event {
    Session(String),
    Text(String),
    Tool(String),
    Failed(String),
    Ended,
}

#[derive(Clone, Debug, PartialEq)]
enum Line {
    User(String),
    Answer(String),
    Tool(String, usize),
    Failed(String),
}

struct Running {
    rx: Receiver<Event>,
    child: Arc<Mutex<Child>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        let mut child = self.child.lock().unwrap_or_else(PoisonError::into_inner);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            // The program may be a .cmd that started another one: end both.
            let _ = Command::new("taskkill")
                .args(["/T", "/F", "/PID", &child.id().to_string()])
                .creation_flags(0x0800_0000)
                .output();
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[derive(Default)]
pub(crate) struct State {
    open: bool,
    input: String,
    lines: Vec<Line>,
    session: Option<(AssistantProgram, String)>,
    running: Option<Running>,
    waiting: Option<String>,
}

struct Launch {
    program: PathBuf,
    args: Vec<String>,
    env: Vec<(&'static str, String)>,
    dir: PathBuf,
}

fn label(program: AssistantProgram) -> &'static str {
    match program {
        AssistantProgram::ClaudeCode => "Claude Code",
        AssistantProgram::Codex => "Codex",
    }
}

/// Tools without such a switch that start or stop programs, install or delete files outside the map, share it with
/// other people, or press buttons and shortcuts that do one of these.
const USER_ONLY: &[&str] = &[
    "blender_setup",
    "compile_map",
    "live_link_start",
    "live_link_stop",
    "send_to_blender",
    "sniffer_set_settings",
    "sniffer_start",
    "team_mapping_host",
    "team_mapping_join",
    "ui_click",
    "ui_double_click",
    "ui_drag",
    "ui_key",
    "ui_type",
    "use_instance",
];

/// Tools with a `confirm` switch publish, install, delete or start programs. In this chat nobody is asked before a
/// tool runs, so they are off: the user does these with the buttons of the editor.
fn blocked_tools() -> Vec<&'static str> {
    let specs = super::mcp::tool_specs();
    let confirms = |t: &hp_mcp::tools::ToolSpec| (t.schema)()["properties"].get("confirm").is_some();
    let mut names: Vec<_> = specs.iter().filter(|t| confirms(t)).map(|t| t.name).collect();
    names.extend(USER_ONLY.iter().filter(|name| !names.contains(*name)).collect::<Vec<_>>());
    names
}

fn launch(program: PathBuf, exe: &Path, dir: &Path, s: &AssistantSettings, session: Option<&str>) -> Launch {
    let exe = exe.to_string_lossy().into_owned();
    let window = std::process::id().to_string();
    // Codex starts its tools with few variables, so a changed XDG folder would be lost and the window not found.
    let records = hp_mcp::registry::instances_dir().to_string_lossy().into_owned();
    let mut env = Vec::new();
    let mut args: Vec<String> = Vec::new();
    let mut add = |list: &[&str]| args.extend(list.iter().map(|a| (*a).to_owned()));
    let model = s.model.trim();
    match s.program {
        AssistantProgram::ClaudeCode => {
            let config = json!({ "mcpServers": { SERVER_NAME: {
                "command": exe, "args": [BRIDGE_ARG], "env": { INSTANCE_ENV: window, DIR_ENV: records }
            } } });
            let file = dir.join("mcp.json");
            if let Err(e) = std::fs::write(&file, config.to_string()) {
                log::warn!("assistant: {}: {e}", file.display());
            }
            let prefix = format!("mcp__{SERVER_NAME}");
            let blocked: Vec<String> = blocked_tools().iter().map(|t| format!("{prefix}__{t}")).collect();
            add(&["-p", "--output-format", "stream-json", "--verbose", "--setting-sources", ""]);
            add(&["--strict-mcp-config", "--mcp-config", &file.to_string_lossy()]);
            // ToolSearch loads the many tools of the editor when they are needed, not all at once.
            add(&["--tools", "ToolSearch", "--allowedTools", &prefix, "--disallowedTools", &blocked.join(",")]);
            add(&["--append-system-prompt", RULES]);
            if !model.is_empty() {
                add(&["--model", model]);
            }
            if let Some(id) = session {
                add(&["--resume", id]);
            }
            let local = s.local_url.trim().trim_end_matches('/');
            if !local.is_empty() {
                env.push(("ANTHROPIC_BASE_URL", local.to_owned()));
                env.push(("ANTHROPIC_AUTH_TOKEN", "local".to_owned()));
                env.push(("ANTHROPIC_API_KEY", String::new()));
                env.push(("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1".to_owned()));
            }
        }
        AssistantProgram::Codex => {
            let server = format!("mcp_servers.{SERVER_NAME}");
            let text = |v: &str| Value::from(v).to_string();
            let blocked: Vec<String> = blocked_tools().iter().map(|t| text(t)).collect();
            add(&["exec"]);
            if let Some(id) = session {
                add(&["resume", id]);
            }
            add(&["--json", "--skip-git-repo-check", "-c", "sandbox_mode=\"read-only\""]);
            add(&["-c", &format!("{server}.command={}", text(&exe))]);
            add(&["-c", &format!("{server}.args=[{}]", text(BRIDGE_ARG))]);
            add(&["-c", &format!("{server}.env={{{INSTANCE_ENV}={},{DIR_ENV}={}}}", text(&window), text(&records))]);
            add(&["-c", &format!("{server}.disabled_tools=[{}]", blocked.join(","))]);
            add(&["-c", &format!("{server}.default_tools_approval_mode=\"approve\"")]);
            add(&["-c", &format!("developer_instructions={}", text(RULES))]);
            if !model.is_empty() {
                add(&["-m", model]);
            }
            add(&["-"]);
        }
    }
    Launch { program, args, env, dir: dir.to_path_buf() }
}

fn tool_name(name: &str) -> String {
    name.rsplit("__").next().unwrap_or(name).replace('_', " ")
}

fn read_event(program: AssistantProgram, line: &str) -> Vec<Event> {
    let Ok(v) = serde_json::from_str::<Value>(line) else { return Vec::new() };
    let text = |v: &Value| v.as_str().unwrap_or("").trim().to_owned();
    let some = |make: fn(String) -> Event, v: &Value| Some(text(v)).filter(|t| !t.is_empty()).map(make);
    match program {
        AssistantProgram::ClaudeCode => match v["type"].as_str() {
            Some("system") if v["subtype"] == "init" => some(Event::Session, &v["session_id"]).into_iter().collect(),
            Some("assistant") => {
                let parts = v["message"]["content"].as_array().map(Vec::as_slice).unwrap_or_default();
                parts
                    .iter()
                    .filter_map(|part| match part["type"].as_str() {
                        Some("text") => some(Event::Text, &part["text"]),
                        Some("tool_use") if part["name"] != "ToolSearch" => {
                            Some(Event::Tool(tool_name(&text(&part["name"]))))
                        }
                        _ => None,
                    })
                    .collect()
            }
            Some("result") if v["is_error"] == true => {
                let reason = if v["result"].is_string() { &v["result"] } else { &v["subtype"] };
                vec![Event::Failed(text(reason))]
            }
            _ => Vec::new(),
        },
        AssistantProgram::Codex => match v["type"].as_str() {
            Some("thread.started") => some(Event::Session, &v["thread_id"]).into_iter().collect(),
            Some("item.started") if v["item"]["type"] == "mcp_tool_call" => {
                vec![Event::Tool(tool_name(&text(&v["item"]["tool"])))]
            }
            Some("item.completed") if v["item"]["type"] == "agent_message" => {
                some(Event::Text, &v["item"]["text"]).into_iter().collect()
            }
            Some("turn.failed") => vec![Event::Failed(text(&v["error"]["message"]))],
            _ => Vec::new(),
        },
    }
}

fn start(launch: &Launch, kind: AssistantProgram, prompt: String, wake: egui::Context) -> std::io::Result<Running> {
    let mut cmd = Command::new(&launch.program);
    cmd.args(&launch.args).envs(launch.env.iter().map(|(k, v)| (k, v))).current_dir(&launch.dir);
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn()?;
    let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let (tx, rx) = std::sync::mpsc::channel();
    let running = Running { rx, child: Arc::new(Mutex::new(child)) };
    std::thread::Builder::new().name("hp-assistant".to_owned()).spawn(move || {
        let complaints = std::thread::spawn(move || {
            let mut text = String::new();
            if let Some(err) = stderr {
                let _ = err.take(64 * 1024).read_to_string(&mut text);
            }
            text
        });
        if let Some(mut pipe) = stdin {
            let _ = pipe.write_all(prompt.as_bytes());
        }
        let mut answered = false;
        if let Some(out) = stdout {
            read_all(BufReader::new(out), kind, &tx, &mut answered, &wake);
        }
        if !answered {
            let text = complaints.join().unwrap_or_default();
            let last = text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or(t!("assistant.ended"));
            let _ = tx.send(Event::Failed(last.trim().to_owned()));
        }
        let _ = tx.send(Event::Ended);
        wake.request_repaint();
    })?;
    Ok(running)
}

fn read_all(
    mut out: impl std::io::BufRead,
    kind: AssistantProgram,
    tx: &Sender<Event>,
    answered: &mut bool,
    wake: &egui::Context,
) {
    let mut line = Vec::new();
    loop {
        line.clear();
        match (&mut out).take(MAX_LINE).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        for event in read_event(kind, &String::from_utf8_lossy(&line)) {
            *answered |= matches!(event, Event::Text(_) | Event::Failed(_));
            if tx.send(event).is_err() {
                return;
            }
        }
        wake.request_repaint();
    }
}

impl State {
    fn push_tool(&mut self, name: String) {
        if let Some(Line::Tool(last, times)) = self.lines.last_mut()
            && *last == name
        {
            *times += 1;
        } else {
            self.lines.push(Line::Tool(name, 1));
        }
    }

    fn poll(&mut self, program: AssistantProgram) {
        while let Some(running) = &self.running {
            match running.rx.try_recv() {
                Ok(Event::Session(id)) => self.session = Some((program, id)),
                Ok(Event::Text(text)) => self.lines.push(Line::Answer(text)),
                Ok(Event::Tool(name)) => self.push_tool(name),
                Ok(Event::Failed(why)) => self.lines.push(Line::Failed(why)),
                Err(TryRecvError::Empty) => return,
                Ok(Event::Ended) | Err(TryRecvError::Disconnected) => self.running = None,
            }
        }
    }

    fn send(&mut self, prompt: String, s: &AssistantSettings, ctx: &egui::Context) {
        let env = Env::detect(this_exe());
        let name = match s.program {
            AssistantProgram::ClaudeCode => "claude",
            AssistantProgram::Codex => "codex",
        };
        let Some(program) = find_cli(&env, name) else {
            self.lines.push(Line::Failed(tf!("assistant.missing", label(s.program))));
            return;
        };
        // Its own empty folder: the program must not pick up the files of another project.
        let dir = Settings::autosave_dir().with_file_name("assistant");
        let session = self.session.as_ref().filter(|(of, _)| *of == s.program).map(|(_, id)| id.as_str());
        let started = std::fs::create_dir_all(&dir)
            .and_then(|()| start(&launch(program, &env.exe, &dir, s, session), s.program, prompt, ctx.clone()));
        match started {
            Ok(running) => self.running = Some(running),
            Err(e) => self.lines.push(Line::Failed(e.to_string())),
        }
    }
}

const HANDLED: &[Action] = &[Action::Assistant];

impl Package for Assistant {
    fn handled(&self) -> &'static [Action] {
        HANDLED
    }

    fn handle(&self, app: &mut HammerProApp, _ctx: &egui::Context, action: Action) -> bool {
        if action != Action::Assistant {
            return false;
        }
        app.pkg.assistant.open = true;
        true
    }

    fn dialogs(&self, app: &mut HammerProApp, ctx: &egui::Context) {
        let program = app.state.settings.assistant.program;
        app.pkg.assistant.poll(program);
        // The tools need the server of this window: it starts with the first message.
        if app.pkg.assistant.waiting.is_some() && !app.state.runtime.mcp.running {
            app.start_mcp(ctx);
        }
        if let Some(prompt) = app.pkg.assistant.waiting.take() {
            let settings = app.state.settings.assistant.clone();
            app.pkg.assistant.send(prompt, &settings, ctx);
        }
        if !app.pkg.assistant.open {
            return;
        }
        let mut open = true;
        let mut settings = app.state.settings.assistant.clone();
        hp_app::chrome::Window::new(t!("assistant.title"))
            .id(egui::Id::unique("hp_assistant"))
            .open(&mut open)
            .default_size(vec2(400.0, 520.0))
            .default_pos(ctx.content_rect().right_top() + vec2(-780.0, 110.0))
            .show(ctx, |ui| app.pkg.assistant.ui(ui, &mut settings));
        app.pkg.assistant.open = open;
        if settings != app.state.settings.assistant {
            app.state.settings.assistant = settings;
            app.state.settings_dirty = true;
        }
    }

    fn translations(&self) -> TrTable {
        TR
    }
}

impl State {
    fn ui(&mut self, ui: &mut egui::Ui, s: &mut AssistantSettings) {
        let busy = self.running.is_some();
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!busy, |ui| {
                egui::ComboBox::from_id_salt("hp_assistant_program").selected_text(label(s.program)).show_ui(
                    ui,
                    |ui| {
                        for program in [AssistantProgram::ClaudeCode, AssistantProgram::Codex] {
                            if ui.selectable_value(&mut s.program, program, label(program)).changed() {
                                s.model.clear();
                            }
                        }
                    },
                );
                if ui.add_enabled(!self.lines.is_empty(), egui::Button::new(t!("assistant.new"))).clicked() {
                    self.lines.clear();
                    self.session = None;
                }
            });
            egui::Popup::menu(&ui.button("⚙")).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(
                |ui| {
                    ui.set_width(300.0);
                    ui.label(t!("assistant.model"));
                    ui.text_edit_singleline(&mut s.model).on_hover_text(t!("assistant.model_tip"));
                    if s.program == AssistantProgram::ClaudeCode {
                        ui.label(t!("assistant.local"));
                        ui.text_edit_singleline(&mut s.local_url).on_hover_text(t!("assistant.local_tip"));
                        ui.label(RichText::new(t!("assistant.local_tip")).small().weak());
                    }
                },
            );
        });
        ui.separator();
        let input_height = 64.0;
        let height = (ui.available_height() - input_height - 44.0).max(80.0);
        egui::ScrollArea::vertical()
            .id_salt("hp_assistant_lines")
            .auto_shrink([false, false])
            .max_height(height)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                if self.lines.is_empty() {
                    ui.add(egui::Label::new(t!("assistant.empty")).wrap());
                    ui.add(egui::Label::new(RichText::new(t!("assistant.privacy")).small().weak()).wrap());
                }
                for line in &self.lines {
                    line_ui(ui, line);
                }
                if busy {
                    hp_app::widgets::spinner(ui);
                }
            });
        let id = egui::Id::unique("hp_assistant_input");
        // Taken before the field sees it. Shift+Enter stays: it makes a new line.
        let enter = !busy
            && ui.memory(|m| m.has_focus(id))
            && ui.input_mut(|i| {
                let before = i.events.len();
                i.events.retain(|e| {
                    !matches!(e, egui::Event::Key { key: Key::Enter, pressed: true, modifiers, .. } if modifiers.is_none())
                });
                i.events.len() != before
            });
        let edit = egui::TextEdit::multiline(&mut self.input)
            .id(id)
            .hint_text(t!("assistant.hint"))
            .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
            .desired_rows(2)
            .desired_width(f32::INFINITY);
        ui.add_sized(vec2(ui.available_width(), input_height), edit);
        if busy {
            if ui.button(t!("assistant.stop")).clicked() {
                self.running = None;
            }
            return;
        }
        let ready = !self.input.trim().is_empty();
        let size = vec2(ui.available_width(), 28.0);
        let go = ui
            .add_enabled_ui(ready, |ui| hp_app::widgets::accent_button_sized(ui, t!("assistant.send"), size).clicked())
            .inner;
        if ready && (go || enter) {
            let prompt = std::mem::take(&mut self.input).trim().to_owned();
            self.lines.push(Line::User(prompt.clone()));
            self.waiting = Some(prompt);
            ui.ctx().request_repaint();
        }
    }
}

fn line_ui(ui: &mut egui::Ui, line: &Line) {
    match line {
        Line::User(text) => {
            egui::Frame::new().fill(theme::palette().bg3).corner_radius(6.0).inner_margin(6.0).show(ui, |ui| {
                ui.add(egui::Label::new(text).wrap());
            });
        }
        Line::Answer(text) => {
            ui.add(egui::Label::new(text).wrap());
        }
        Line::Tool(name, times) => {
            let times = if *times > 1 { format!(" × {times}") } else { String::new() };
            ui.label(RichText::new(format!("🔧 {name}{times}")).small().weak());
        }
        Line::Failed(why) => {
            ui.add(egui::Label::new(RichText::new(tf!("assistant.failed", why)).color(theme::error())).wrap());
        }
    }
    ui.add_space(4.0);
}

const TR: TrTable = &[
    ("assistant.title", "Assistant", "Assistant"),
    ("assistant.hint", "What should be done on the map?", "Que faire sur la map ?"),
    (
        "assistant.empty",
        "Write what to do on the map. The assistant sees the map and edits it, and Ctrl+Z undoes each change.",
        "Écrivez quoi faire sur la map. L'assistant voit la map et la modifie, et Ctrl+Z annule chaque changement.",
    ),
    ("assistant.send", "Send", "Envoyer"),
    ("assistant.stop", "Stop", "Arrêter"),
    ("assistant.new", "New chat", "Nouvelle discussion"),
    (
        "assistant.missing",
        "{0} is not installed. Install it, sign in once with your account, then try again.",
        "{0} n'est pas installé. Installez-le, connectez-vous une fois à votre compte, puis réessayez.",
    ),
    ("assistant.local", "Local server", "Serveur local"),
    (
        "assistant.local_tip",
        "Empty: your subscription. Or the address of a model server on this computer that speaks the Anthropic API, like llama-server of llama.cpp: http://127.0.0.1:8080",
        "Vide : votre abonnement. Ou l'adresse d'un serveur de modèles sur cet ordinateur qui parle l'API Anthropic, comme llama-server de llama.cpp : http://127.0.0.1:8080",
    ),
    ("assistant.model", "Model", "Modèle"),
    (
        "assistant.model_tip",
        "Empty: the model chosen in the program itself",
        "Vide : le modèle choisi dans le programme",
    ),
    (
        "assistant.privacy",
        "Your messages and what the assistant reads from the map go to the chosen service and use up your subscription. With a local server nothing leaves.",
        "Vos messages et ce que l'assistant lit de la map vont au service choisi et consomment votre abonnement. Avec un serveur local, rien ne sort.",
    ),
    ("assistant.failed", "Error: {0}", "Erreur : {0}"),
    ("assistant.ended", "the program ended without an answer", "le programme s'est terminé sans réponse"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_of_both_programs() {
        let claude = |l: &str| read_event(AssistantProgram::ClaudeCode, l);
        assert_eq!(
            claude(r#"{"type":"system","subtype":"init","session_id":"s1"}"#),
            [Event::Session("s1".to_owned())]
        );
        assert_eq!(
            claude(
                r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Hi "},{"type":"tool_use","name":"ToolSearch"},{"type":"tool_use","name":"mcp__triphammer__get_map_info"}]}}"#
            ),
            [Event::Text("Hi".to_owned()), Event::Tool("get map info".to_owned())]
        );
        assert_eq!(
            claude(r#"{"type":"result","is_error":true,"result":"Please log in"}"#),
            [Event::Failed("Please log in".to_owned())]
        );
        assert!(claude(r#"{"type":"result","is_error":false,"result":"Hi"}"#).is_empty());
        assert!(claude("not json").is_empty());
        let codex = |l: &str| read_event(AssistantProgram::Codex, l);
        assert_eq!(codex(r#"{"type":"thread.started","thread_id":"t"}"#), [Event::Session("t".to_owned())]);
        assert_eq!(
            codex(r#"{"type":"item.completed","item":{"type":"agent_message","text":"Done"}}"#),
            [Event::Text("Done".to_owned())]
        );
        assert_eq!(
            codex(r#"{"type":"item.started","item":{"type":"mcp_tool_call","tool":"create_brush"}}"#),
            [Event::Tool("create brush".to_owned())]
        );
    }

    #[test]
    fn risky_tools_are_off_and_a_local_server_is_used_alone() {
        let blocked = blocked_tools();
        for name in ["delete_storage", "reset_compilers", "run_action"] {
            assert!(blocked.contains(&name), "{name}: {blocked:?}");
        }
        for name in USER_ONLY {
            let known = super::super::mcp::tool_specs().iter().any(|t| t.name == *name);
            // The bridge answers this one itself.
            assert!(known || *name == "use_instance", "{name} does not exist");
            assert_eq!(blocked.iter().filter(|b| *b == name).count(), 1, "{name}");
        }
        assert!(!blocked.contains(&"create_brush") && !blocked.contains(&"get_map_info"));
        let dir = std::env::temp_dir().join(format!("hp_assistant_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = AssistantSettings { local_url: "http://127.0.0.1:8080/".to_owned(), ..Default::default() };
        let l = launch("claude".into(), Path::new("/x/triphammer"), &dir, &s, Some("s1"));
        assert!(l.env.contains(&("ANTHROPIC_BASE_URL", "http://127.0.0.1:8080".to_owned())));
        assert!(l.args.windows(2).any(|w| w == ["--resume", "s1"]));
        s.program = AssistantProgram::Codex;
        let l = launch("codex".into(), Path::new("C:\\Program Files\\t.exe"), &dir, &s, None);
        assert!(l.env.is_empty(), "the local address is for Claude Code only");
        assert!(l.args.iter().any(|a| a.contains(r#".command="C:\\Program Files\\t.exe""#)), "{:?}", l.args);
        let _ = std::fs::remove_dir_all(dir);
    }
}
