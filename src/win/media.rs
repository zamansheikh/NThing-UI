//! What is playing, from the same source as the Windows media flyout. It works
//! for Spotify, browsers and most players, without anything extra installed.

use super::{Courier, Update};
use nthing::widgets::Track;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::Result;

#[derive(Clone, Copy, PartialEq)]
pub enum Message {
    PlayPause,
    Next,
    Previous,
    /// Another program became the current player.
    PlayerChanged,
    /// The same player has a new song or was paused.
    TrackChanged,
}

pub fn start(courier: Courier) -> Sender<Message> {
    let (sender, receiver) = channel();
    let events = sender.clone();
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if let Some(manager) = connect() {
            let _ = watch(&manager, &events, &receiver, courier);
        }
    });
    sender
}

/// Right after signing in, the media service may need a moment.
fn connect() -> Option<Manager> {
    for _ in 0..12 {
        if let Ok(manager) = Manager::RequestAsync().and_then(|r| r.join()) {
            return Some(manager);
        }
        std::thread::sleep(Duration::from_secs(5));
    }
    None
}

fn watch(manager: &Manager, events: &Sender<Message>, inbox: &Receiver<Message>, courier: Courier) -> Result<()> {
    let sender = events.clone();
    manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
        let _ = sender.send(Message::PlayerChanged);
        Ok(())
    }))?;
    let mut player = Player::current(manager, events);
    courier.send(Update::Track(player.as_ref().and_then(Player::track)));

    while let Ok(message) = inbox.recv() {
        let session = player.as_ref().map(|p| &p.session);
        // The result shows up as an event, so there is no need to wait for it.
        match (message, session) {
            (Message::PlayPause, Some(s)) => drop(s.TryTogglePlayPauseAsync()),
            (Message::Next, Some(s)) => drop(s.TrySkipNextAsync()),
            (Message::Previous, Some(s)) => drop(s.TrySkipPreviousAsync()),
            (Message::PlayerChanged | Message::TrackChanged, _) => {
                // Players announce a new song in several steps. Let them finish.
                std::thread::sleep(Duration::from_millis(200));
                let mut new_player = message == Message::PlayerChanged;
                let mut buttons = vec![];
                for m in inbox.try_iter() {
                    match m {
                        Message::PlayerChanged => new_player = true,
                        Message::TrackChanged => {}
                        button => buttons.push(button),
                    }
                }
                if new_player {
                    player = Player::current(manager, events);
                }
                courier.send(Update::Track(player.as_ref().and_then(Player::track)));
                for button in buttons {
                    let _ = events.send(button);
                }
            }
            (_, None) => {}
        }
    }
    Ok(())
}

/// The current player and its event subscriptions.
struct Player {
    session: Session,
    song: Option<i64>,
    playback: Option<i64>,
}

impl Player {
    fn current(manager: &Manager, events: &Sender<Message>) -> Option<Player> {
        let session = manager.GetCurrentSession().ok()?;
        let (a, b) = (events.clone(), events.clone());
        let song = session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
            let _ = a.send(Message::TrackChanged);
            Ok(())
        }));
        let playback = session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            let _ = b.send(Message::TrackChanged);
            Ok(())
        }));
        Some(Player { session, song: song.ok(), playback: playback.ok() })
    }

    fn track(&self) -> Option<Track> {
        let info = self.session.GetPlaybackInfo().ok()?;
        let status = info.PlaybackStatus().ok()?;
        if status == Status::Closed {
            return None;
        }
        let song = self.session.TryGetMediaPropertiesAsync().and_then(|r| r.join()).ok()?;
        let title = song.Title().ok()?.to_string_lossy();
        let controls = info.Controls().ok();
        let can = |ask: fn(&_) -> Result<bool>| controls.as_ref().is_some_and(|c| ask(c).unwrap_or(false));
        (!title.trim().is_empty()).then(|| Track {
            title,
            artist: song.Artist().map(|a| a.to_string_lossy()).unwrap_or_default(),
            playing: status == Status::Playing,
            can_go_back: can(|c| c.IsPreviousEnabled()),
            can_go_on: can(|c| c.IsNextEnabled()),
        })
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        if let Some(token) = self.song {
            let _ = self.session.RemoveMediaPropertiesChanged(token);
        }
        if let Some(token) = self.playback {
            let _ = self.session.RemovePlaybackInfoChanged(token);
        }
    }
}
