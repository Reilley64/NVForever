//! Linux Tracy builds only. Never use the unattended test aids for a player session.
//! The collector owns disk I/O and capture processes. Drop a sample rather than
//! stalling the game if it falls behind. See tools/htpc/session_profile.py.

use bevy::{diagnostic::FrameCount, prelude::*};
use nvf_play::{loading::Loading, pause::Paused, PlayState};
use std::{
    io::{self, Write},
    os::{fd::OwnedFd, unix::net::UnixStream},
    process::{Child, Command, Stdio},
};

#[derive(Resource)]
struct Sink {
    socket: Option<UnixStream>,
    child: Child,
}

fn connect() -> io::Result<Sink> {
    let script = std::env::current_exe()?.with_file_name("session_profile.py");
    let (socket, reader) = UnixStream::pair()?;
    socket.set_nonblocking(true)?;
    let child = Command::new("/usr/bin/python3")
        .args(["-I", "-S", "-B"])
        .arg(script)
        .arg(std::process::id().to_string())
        .stdin(Stdio::from(OwnedFd::from(reader)))
        .stdout(Stdio::null())
        .spawn()?;
    Ok(Sink { socket: Some(socket), child })
}

pub fn install(app: &mut App) {
    if std::env::var("NVF_SESSION_PROFILE").as_deref() != Ok("1") {
        return;
    }
    match connect() {
        Ok(sink) => {
            info!("session profile: sending frame times to local collector");
            app.insert_resource(sink).add_systems(Last, record.before(crate::frame_pace::cap_rate));
        }
        Err(e) => warn!("session profile: collector unavailable: {e}"),
    }
}

fn record(
    mut sink: ResMut<Sink>,
    frame: Res<FrameCount>,
    time: Res<Time<Real>>,
    state: Res<State<PlayState>>,
    loading: Option<Res<Loading>>,
    paused: Option<Res<Paused>>,
    world: Res<crate::world::WorldData>,
    cells: Res<crate::world::Streamer>,
) {
    let Some(socket) = sink.socket.as_mut() else { return };
    let phase = if !cells.settled || loading.is_some_and(|l| l.active()) {
        0
    } else if paused.is_some_and(|p| p.0) {
        2
    } else {
        match state.get() {
            PlayState::Loading => 0,
            PlayState::Playing => 1,
            PlayState::Menu => 2,
            PlayState::Dialogue => 3,
        }
    };
    let (x, y) = cells.centre.unwrap_or_default();
    let fields = [
        frame.0, time.delta().as_micros().min(u32::MAX as u128) as u32,
        phase, world.world, cells.interior.unwrap_or_default(), x as u32, y as u32,
        u32::from(tracy_client::Client::is_connected()),
    ];
    let mut packet = [0; 32];
    for (dst, field) in packet.chunks_exact_mut(4).zip(fields) {
        dst.copy_from_slice(&field.to_le_bytes());
    }
    match socket.write(&packet) {
        Ok(32) => return,
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => return,
        _ => {}
    }
    // Never continue a partially written record. The receiver discards
    // any trailing fragment at EOF.
    sink.socket = None;
    warn!("session profile: collector stopped ({:?})", sink.child.try_wait());
}
