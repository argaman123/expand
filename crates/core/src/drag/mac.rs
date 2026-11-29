//! The Mac's drag runner: takes the files the PC drags onto the display window, drives the
//! pointer and the button for the helper's real drag, and moves the files to the Desktop when
//! there is none. The decisions are in [`super::machine`]; this file only does them.

use super::machine::{Act, MacDrop};
use super::{on_display, unique_in, DragMsg, MacEvent};
use crate::clipboard::{ClipMsg, Content, Unpacker};
use crate::share::geometry::Area;
use core_graphics::display::{CGDisplay, CGPoint, CGRect};
use core_graphics::event::{CGEvent, CGEventTapLocation, CGEventType, CGMouseButton, EventField};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

/// Runs for the app's life. `helper_up`: the menu-bar helper is there to drag; `order` sends
/// it one line (with its newline). Only the first call runs; the others return at once.
pub async fn run(helper_up: impl Fn() -> bool, order: impl Fn(String)) {
    let Some(mut inbox) = super::take_inbox() else { return };
    let folder = super::drag_folder();
    let mut drags: HashMap<u64, (MacDrop, Unpacker)> = HashMap::new();
    // Only while a drag is under way: nothing runs while nothing is dragged.
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    // After a long idle, one tick, not every one missed.
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        let acts = tokio::select! {
            event = inbox.recv() => match event {
                Some(event) => handle(event, &mut drags, &folder, &helper_up),
                None => return,
            },
            _ = tick.tick(), if !drags.is_empty() => {
                let now = Instant::now();
                drags.values_mut().flat_map(|(drag, _)| drag.tick(now)).collect()
            }
        };
        for act in acts {
            perform(act, &folder, &order);
        }
        drags.retain(|_, (drag, _)| !drag.finished());
    }
}

fn handle(
    event: MacEvent,
    drags: &mut HashMap<u64, (MacDrop, Unpacker)>,
    folder: &Path,
    helper_up: &impl Fn() -> bool,
) -> Vec<Act> {
    let now = Instant::now();
    let display = virtual_display();
    let mut acts = Vec::new();
    match event {
        MacEvent::Pc(DragMsg::Enter { id, names, sizes, x, y }) => {
            // One button: a drag still holding it is over.
            for (drag, _) in drags.values_mut().filter(|(d, _)| d.holds_the_button()) {
                acts.extend(drag.cancelled());
            }
            let (mut drag, first) = MacDrop::new(id, names.clone(), on_display(display, (x, y)), helper_up(), now);
            acts.extend(first);
            let mut unpacker = Unpacker::new(folder.to_path_buf());
            // Empty files are whole from the start.
            if let Some(Content::Files(paths)) = unpacker.feed(ClipMsg::FilesStart { id, names, sizes }) {
                acts.extend(drag.files_ready(paths));
            }
            drags.insert(id, (drag, unpacker));
        }
        MacEvent::Pc(DragMsg::Piece { id, file, data }) => {
            if let Some((drag, unpacker)) = drags.get_mut(&id) {
                if let Some(Content::Files(paths)) = unpacker.feed(ClipMsg::FilePiece { id, file, data }) {
                    acts.extend(drag.files_ready(paths));
                }
            }
        }
        MacEvent::Pc(DragMsg::Move { id, x, y }) => acts.extend(with(drags, id, |d| d.moved(on_display(display, (x, y))))),
        MacEvent::Pc(DragMsg::Drop { id, x, y }) => acts.extend(with(drags, id, |d| d.dropped(on_display(display, (x, y))))),
        MacEvent::Pc(DragMsg::Cancel { id }) => acts.extend(with(drags, id, |d| d.cancelled())),
        MacEvent::Shown(id) => acts.extend(with(drags, id, |d| d.shown(now))),
        MacEvent::Started(id) => acts.extend(with(drags, id, |d| d.started())),
        MacEvent::Ended { id, taken } => acts.extend(with(drags, id, |d| d.ended(taken))),
        MacEvent::PcGone => {
            for (drag, _) in drags.values_mut() {
                acts.extend(drag.cancelled());
            }
        }
    }
    acts
}

fn with(drags: &mut HashMap<u64, (MacDrop, Unpacker)>, id: u64, f: impl FnOnce(&mut MacDrop) -> Vec<Act>) -> Vec<Act> {
    drags.get_mut(&id).map(|(drag, _)| f(drag)).unwrap_or_default()
}

fn line(value: serde_json::Value) -> String {
    let mut line = value.to_string();
    line.push('\n');
    line
}

fn perform(act: Act, folder: &Path, order: &impl Fn(String)) {
    match &act {
        Act::Move { .. } => {}
        Act::Show { at, .. } => crate::sharelog::line(format!("drag: show the catch window at {:.0},{:.0}", at.0, at.1)),
        Act::Press { at } => crate::sharelog::line(format!("drag: press at {:.0},{:.0}", at.0, at.1)),
        Act::Release { at } => crate::sharelog::line(format!("drag: release at {:.0},{:.0}", at.0, at.1)),
        Act::Hand { paths, .. } => crate::sharelog::line(format!("drag: {} files handed to the helper", paths.len())),
        Act::Desktop { paths, .. } => crate::sharelog::line(format!("drag: {} files to the Desktop", paths.len())),
        Act::Hide { .. } => crate::sharelog::line("drag: hide the catch window"),
        #[allow(unreachable_patterns)]
        _ => {}
    }
    match act {
        Act::Show { id, names, at } => order(line(serde_json::json!({"drag": "show", "id": id, "names": names, "x": at.0, "y": at.1}))),
        Act::Hand { id, paths } => {
            let paths: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
            order(line(serde_json::json!({"drag": "files", "id": id, "paths": paths})));
        }
        Act::Hide { id } => order(line(serde_json::json!({"drag": "hide", "id": id}))),
        Act::Press { at } => {
            post(CGEventType::MouseMoved, at);
            post(CGEventType::LeftMouseDown, at);
        }
        Act::Move { at } => post(CGEventType::LeftMouseDragged, at),
        Act::Release { at } => {
            post(CGEventType::LeftMouseDragged, at);
            post(CGEventType::LeftMouseUp, at);
        }
        Act::Desktop { id, paths } => {
            let desktop = dirs::desktop_dir().unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join("Desktop"));
            for path in paths {
                let name = super::name_of(&path);
                let to = unique_in(&desktop, &name, |p| p.exists());
                if std::fs::rename(&path, &to).is_err() && std::fs::copy(&path, &to).is_err() {
                    crate::sharelog::line(format!("drag: could not put {name} on the Desktop"));
                }
            }
            let _ = std::fs::remove_dir_all(folder.join(id.to_string()));
            crate::sharelog::line("drag: the files went to the Desktop");
        }
        Act::Discard { id } => {
            let _ = std::fs::remove_dir_all(folder.join(id.to_string()));
        }
    }
}

/// Posts a left-button mouse event at `at` (global, top-left origin), as the hardware would.
/// Needs Accessibility, as mouse sharing does; without it nothing happens and the helper never
/// begins its drag, so the drop goes to the Desktop.
fn post(kind: CGEventType, at: (f64, f64)) {
    let Ok(source) = CGEventSource::new(CGEventSourceStateID::HIDSystemState) else { return };
    if let Ok(event) = CGEvent::new_mouse_event(source, kind, CGPoint::new(at.0, at.1), CGMouseButton::Left) {
        if matches!(kind, CGEventType::LeftMouseDown | CGEventType::LeftMouseUp) {
            event.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, 1);
        }
        event.post(CGEventTapLocation::HID);
    }
}

fn area(b: CGRect) -> Area {
    Area { left: b.origin.x, top: b.origin.y, right: b.origin.x + b.size.width, bottom: b.origin.y + b.size.height }
}

/// The display the PC shows in its window: Expand's virtual display, else the main one.
fn virtual_display() -> Area {
    CGDisplay::active_displays()
        .unwrap_or_default()
        .into_iter()
        .map(CGDisplay::new)
        .find(|d| d.vendor_number() == crate::macdisplay::VENDOR_ID)
        .map(|d| area(d.bounds()))
        .unwrap_or_else(|| area(CGDisplay::main().bounds()))
}
