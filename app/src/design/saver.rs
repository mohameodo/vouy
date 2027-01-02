
use std::collections::HashMap;
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

use super::model::DesignDocument;

struct Queue {
    waiting: Mutex<HashMap<String, DesignDocument>>,
    writing: Mutex<()>,
    bell: Condvar,
}

fn queue() -> &'static Queue {
    static QUEUE: OnceLock<Queue> = OnceLock::new();
    QUEUE.get_or_init(|| {
        std::thread::spawn(|| {
            loop {
                let q = queue();
                let mut waiting = q.waiting.lock().unwrap_or_else(|e| e.into_inner());
                while waiting.is_empty() {
                    waiting = q.bell.wait(waiting).unwrap_or_else(|e| e.into_inner());
                }
                drop(waiting);
                std::thread::sleep(Duration::from_millis(300));
                flush();
            }
        });
        Queue { waiting: Mutex::default(), writing: Mutex::default(), bell: Condvar::new() }
    })
}

pub fn save(doc: DesignDocument) {
    let q = queue();
    q.waiting.lock().unwrap_or_else(|e| e.into_inner()).insert(doc.id.clone(), doc);
    q.bell.notify_one();
}

pub fn flush() {
    let q = queue();
    let _busy = q.writing.lock().unwrap_or_else(|e| e.into_inner());
    let docs = std::mem::take(&mut *q.waiting.lock().unwrap_or_else(|e| e.into_inner()));
    for doc in docs.into_values() {
        let _ = doc.save_to_disk();
    }
}

pub fn forget(id: &str) {
    let q = queue();
    let _busy = q.writing.lock().unwrap_or_else(|e| e.into_inner());
    q.waiting.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
}
