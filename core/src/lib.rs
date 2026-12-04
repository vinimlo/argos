//! argos rules, with no IO: how a session is named and born, the registry of the rail, state
//! from Janus, the name from the title, where the reading lives, and the protocol of the socket.

pub mod answer;
pub mod asks;
pub mod background;
pub mod board;
pub mod caller;
pub mod command;
pub mod company;
pub mod confirm;
pub mod context;
pub mod conversation;
pub mod document;
pub mod drain;
pub mod drop;
pub mod end;
pub mod ended;
pub mod front;
pub mod groups;
pub mod history;
pub mod input_box;
pub mod install;
pub mod janus;
pub mod launch;
pub mod link;
// The Linux rules write POSIX paths into text (a PATH, a systemd unit, a menu entry), which a
// Windows `Path` would join with `\`; everything that uses them is Linux-only (the Windows run on
// ecb6a71 failed on `base_path`).
#[cfg(unix)]
pub mod linux;
pub mod list;
pub mod mail;
pub mod morning;
pub mod name;
pub mod note;
pub mod outbox;
pub mod page_stats;
pub mod pages;
pub mod panorama;
pub mod parity;
pub mod pause;
pub mod pending;
pub mod picture;
pub mod pid;
pub mod plugin_contract;
pub mod profile;
pub mod proof;
pub mod proto;
pub mod queue;
pub mod reading;
pub mod registry;
pub mod remote;
pub mod renderer;
pub mod repeats;
pub mod round;
pub mod sleep;
pub mod state;
pub mod talk;
pub mod terminal;
pub mod title;
pub mod today;
pub mod watch;
pub mod waves;
pub mod wiki;
pub mod windows;
