//! PTY sessions. Each chat is a real terminal running the agent CLI. Output is kept
//! in a capped ring buffer with a running byte offset so a UI can re-attach exactly.
use crate::{CoreEvent, Sink};
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{mpsc, Arc, Mutex};

const CAP: usize = 2 * 1024 * 1024;

struct Buf {
    data: VecDeque<u8>,
    total: u64,
    /// The terminal's sizes, each with the offset it started at.
    sizes: Vec<(u64, u16, u16)>,
}

struct Session {
    master: Box<dyn MasterPty + Send>,
    /// Typed input, in order. Its own thread writes it, so a program that stops reading blocks only that.
    input: mpsc::Sender<Vec<u8>>,
    child: Box<dyn Child + Send + Sync>,
    buf: Arc<Mutex<Buf>>,
}

#[derive(Default, Clone)]
pub struct Sessions {
    map: Arc<Mutex<HashMap<String, Session>>>,
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }
}

impl Sessions {
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        &self,
        id: &str,
        program: &Path,
        args: &[String],
        cwd: &Path,
        env: &[(String, String)],
        cols: u16,
        rows: u16,
        sink: Sink,
    ) -> Result<(), String> {
        // Hold the lock from check to insert: two starts can't both spawn.
        let mut map_guard = self.map.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if map_guard.contains_key(id) {
            return Ok(());
        }
        let pair = native_pty_system().openpty(size(cols, rows)).map_err(|e| e.to_string())?;
        let mut cmd = CommandBuilder::new(program);
        cmd.args(args);
        cmd.cwd(cwd);
        cmd.env_clear();
        for (k, v) in env {
            cmd.env(k, v);
        }
        let child = pair.slave.spawn_command(cmd).map_err(|e| format!("Couldn't start: {e}"))?;
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let mut writer = pair.master.take_writer().map_err(|e| e.to_string())?;
        let (input, typed) = mpsc::channel::<Vec<u8>>();
        std::thread::spawn(move || {
            for data in typed {
                if writer.write_all(&data).and_then(|_| writer.flush()).is_err() {
                    break;
                }
            }
        });
        let buf = Arc::new(Mutex::new(Buf { data: VecDeque::new(), total: 0, sizes: vec![(0, cols, rows)] }));
        map_guard.insert(
            id.to_string(),
            Session { master: pair.master, input, child, buf: buf.clone() },
        );
        drop(map_guard);

        let map = self.map.clone();
        let id = id.to_string();
        std::thread::spawn(move || {
            let mut chunk = [0u8; 16384];
            loop {
                match reader.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let offset = {
                            let mut b = buf.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                            let off = b.total;
                            b.data.extend(&chunk[..n]);
                            b.total += n as u64;
                            let over = b.data.len().saturating_sub(CAP);
                            if over > 0 {
                                b.data.drain(..over);
                            }
                            off
                        };
                        sink(CoreEvent::Output { id: id.clone(), offset, data: chunk[..n].to_vec() });
                    }
                }
            }
            // Only clear our own session: after Stop and a quick restart the id already belongs to a new process.
            let removed = {
                let mut m = map.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                match m.get(&id) {
                    Some(s) if Arc::ptr_eq(&s.buf, &buf) => m.remove(&id),
                    Some(_) => return, // restarted: the new process owns this chat now
                    None => None,      // stopped: stop() already reaped it
                }
            };
            let code = removed.and_then(|mut s| s.child.wait().ok()).map(|st| st.exit_code());
            sink(CoreEvent::Exit { id, code });
        });
        Ok(())
    }

    pub fn is_running(&self, id: &str) -> bool {
        self.map.lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains_key(id)
    }

    pub fn running(&self) -> Vec<String> {
        self.map.lock().unwrap_or_else(std::sync::PoisonError::into_inner).keys().cloned().collect()
    }

    /// Queues input for the program. Never blocks, even when it isn't reading.
    pub fn write(&self, id: &str, data: &[u8]) -> Result<(), String> {
        let map = self.map.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        map.get(id).ok_or("This chat isn't running.")?.input.send(data.to_vec()).map_err(|_| "This chat isn't running.".into())
    }

    /// How much output the chat has made so far (the offset `buffer` ends at).
    pub fn end(&self, id: &str) -> u64 {
        let map = self.map.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        map.get(id).map(|s| s.buf.lock().unwrap_or_else(std::sync::PoisonError::into_inner).total).unwrap_or(0)
    }

    pub fn resize(&self, id: &str, cols: u16, rows: u16) -> Result<(), String> {
        let map = self.map.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let s = map.get(id).ok_or("This chat isn't running.")?;
        let (cols, rows) = (cols.max(2), rows.max(2));
        s.master.resize(size(cols, rows)).map_err(|e| e.to_string())?;
        let mut b = s.buf.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if b.sizes.last().is_none_or(|l| (l.1, l.2) != (cols, rows)) {
            let at = b.total;
            b.sizes.push((at, cols, rows));
            // Sizes from before the kept output no longer matter, except the one in force there.
            let start = b.total - b.data.len() as u64;
            let old = b.sizes.iter().rposition(|l| l.0 <= start).unwrap_or(0);
            b.sizes.drain(..old);
        }
        Ok(())
    }

    /// The kept output with what's needed to replay it.
    pub fn output(&self, id: &str) -> Option<crate::screen::Output> {
        let map = self.map.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let b = map.get(id)?.buf.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        Some(crate::screen::Output { data: b.data.iter().copied().collect(), start: b.total - b.data.len() as u64, sizes: b.sizes.clone() })
    }

    pub fn buffer(&self, id: &str) -> (Vec<u8>, u64) {
        let map = self.map.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match map.get(id) {
            Some(s) => {
                let b = s.buf.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                (b.data.iter().copied().collect(), b.total)
            }
            None => (vec![], 0),
        }
    }

    pub fn stop(&self, id: &str) {
        let removed = self.map.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(id);
        if let Some(mut s) = removed {
            let _ = s.child.kill();
            std::thread::spawn(move || {
                let _ = s.child.wait();
            });
        }
    }

    pub fn stop_all(&self) {
        for id in self.running() {
            self.stop(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn concurrent_starts_spawn_once() {
        let s = Sessions::default();
        let sink: Sink = Arc::new(|_| {});
        let env = vec![("PATH".to_string(), "/usr/bin:/bin".to_string())];
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let (s, sink, env) = (s.clone(), sink.clone(), env.clone());
                std::thread::spawn(move || {
                    s.spawn("same", Path::new("/bin/sh"), &["-c".into(), "sleep 2".into()], Path::new("/tmp"), &env, 80, 24, sink).unwrap();
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        // Eight simultaneous starts → one tracked session (the rest returned early).
        assert_eq!(s.running(), vec!["same".to_string()]);
        s.stop("same");
    }

    #[test]
    fn typing_never_blocks_and_keeps_its_order() {
        let s = Sessions::default();
        let sink: Sink = Arc::new(|_| {});
        let env = vec![("PATH".to_string(), "/usr/bin:/bin".to_string())];
        let run = |id: &str, cmd: &str| s.spawn(id, Path::new("/bin/sh"), &["-c".into(), cmd.into()], Path::new("/tmp"), &env, 80, 24, sink.clone()).unwrap();
        run("deaf", "stty raw -echo; sleep 30");
        run("cat", "cat");
        let start = std::time::Instant::now();
        s.write("deaf", "a line\n".repeat(50_000).as_bytes()).unwrap();
        s.write("deaf", b"more").unwrap();
        for i in 0..200 {
            s.write("cat", format!("n{i:03}\n").as_bytes()).unwrap();
        }
        assert!(start.elapsed() < Duration::from_secs(2), "a program that isn't reading blocked the caller");
        let out = || String::from_utf8_lossy(&s.buffer("cat").0).into_owned();
        while !out().contains("n199") {
            assert!(start.elapsed() < Duration::from_secs(10), "{}", out());
            std::thread::sleep(Duration::from_millis(20));
        }
        // The terminal echoes each line as it arrives, so first sightings show the order.
        let text = out();
        let at: Vec<usize> = (0..200).map(|i| text.find(&format!("n{i:03}")).unwrap()).collect();
        assert!(at.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(s.end("cat"), s.buffer("cat").1);
        s.stop_all();
        assert!(s.write("cat", b"x").is_err());
    }

    #[test]
    fn runs_a_program_and_reports_output_and_exit() {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let sink: Sink = Arc::new(move |e| {
            let _ = tx.lock().unwrap_or_else(std::sync::PoisonError::into_inner).send(match e {
                CoreEvent::Output { data, .. } => Ok(data),
                CoreEvent::Exit { code, .. } => Err(code),
                _ => return,
            });
        });
        let s = Sessions::default();
        let env = vec![("PATH".to_string(), "/usr/bin:/bin".to_string())];
        s.spawn("t", Path::new("/bin/sh"), &["-c".into(), "printf corral-ok".into()], Path::new("/tmp"), &env, 80, 24, sink)
            .unwrap();
        let mut out = Vec::new();
        let code = loop {
            match rx.recv_timeout(Duration::from_secs(5)).expect("no event") {
                Ok(d) => out.extend(d),
                Err(c) => break c,
            }
        };
        assert!(String::from_utf8_lossy(&out).contains("corral-ok"));
        assert_eq!(code, Some(0));
        assert!(!s.is_running("t"));
    }
}
