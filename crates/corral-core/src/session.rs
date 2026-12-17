//! PTY sessions. Each chat is a real terminal running the agent CLI. Output is kept
//! in a capped ring buffer with a running byte offset so a UI can re-attach exactly.
use crate::{CoreEvent, Sink};
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

const CAP: usize = 2 * 1024 * 1024;

struct Buf {
    data: VecDeque<u8>,
    total: u64,
}

struct Session {
    master: Box<dyn MasterPty + Send>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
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
        let writer = pair.master.take_writer().map_err(|e| e.to_string())?;
        let buf = Arc::new(Mutex::new(Buf { data: VecDeque::new(), total: 0 }));
        map_guard.insert(
            id.to_string(),
            Session { master: pair.master, writer: Arc::new(Mutex::new(writer)), child, buf: buf.clone() },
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

    pub fn write(&self, id: &str, data: &[u8]) -> Result<(), String> {
        // Write outside the sessions lock, so an agent that stops reading can't freeze every other chat.
        let w = self.map.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(id).ok_or("This chat isn't running.")?.writer.clone();
        let mut w = w.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        w.write_all(data).and_then(|_| w.flush()).map_err(|e| e.to_string())
    }

    pub fn resize(&self, id: &str, cols: u16, rows: u16) -> Result<(), String> {
        let map = self.map.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let s = map.get(id).ok_or("This chat isn't running.")?;
        s.master.resize(size(cols.max(2), rows.max(2))).map_err(|e| e.to_string())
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
    use std::sync::mpsc;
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
